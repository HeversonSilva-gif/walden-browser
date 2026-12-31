"""Linux checks for cosmetic hiding and fail-closed list updates."""
import ctypes
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FIXTURE_SELECTOR = ".walden-ad-fixture"
PUBLIC_KEY = bytes.fromhex((ROOT / "updater" / "chave-publica.hex").read_text().strip())
SPKI_PREFIX = bytes.fromhex("302a300506032b6570032100")


def cosmetic_selectors(text):
    selectors = []
    for raw in text.splitlines():
        line = raw.strip()
        if not line or line.startswith("!") or "##" not in line:
            continue
        if "#@#" in line or "#?#" in line or "#$#" in line:
            continue
        _, _, selector = line.partition("##")
        selector = selector.strip()
        if selector and not selector.startswith("+js"):
            selectors.append(selector)
    return selectors


def find_blood():
    env = os.environ.get("BLOOD")
    if env and Path(env).is_file():
        return env
    found = shutil.which("blood")
    if found:
        return found
    local = Path("/tmp/blood-0.0.25/blood")
    if local.is_file():
        return str(local)
    raise unittest.SkipTest("Blood 0.0.25 não está neste PATH")


class FilterListInput(ctypes.Structure):
    _fields_ = [
        ("current_generation", ctypes.c_uint32),
        ("candidate_generation", ctypes.c_uint32),
        ("present", ctypes.c_uint32),
        ("signature_ok", ctypes.c_uint32),
        ("parse_ok", ctypes.c_uint32),
        ("size_ok", ctypes.c_uint32),
    ]


class FilterListDecision(ctypes.Structure):
    _fields_ = [
        ("replace", ctypes.c_uint32),
        ("keep", ctypes.c_uint32),
        ("generation", ctypes.c_uint32),
        ("reason", ctypes.c_uint32),
    ]


class FilterScan(ctypes.Structure):
    _fields_ = [
        ("parse_ok", ctypes.c_uint32),
        ("size_ok", ctypes.c_uint32),
        ("generation", ctypes.c_uint32),
        ("rules", ctypes.c_uint32),
        ("selectors", ctypes.c_uint32),
        ("bytes", ctypes.c_uint32),
    ]


def build_core(directory):
    blood = find_blood()
    library = Path(directory) / "libwalden_core.so"
    header = Path(directory) / "walden.h"
    built = subprocess.run(
        [blood, "build", "walden", "--emit", "cdylib", "--emit-header", str(header), "-o", str(library)],
        cwd=ROOT / "core",
        check=False,
        capture_output=True,
        text=True,
    )
    if built.returncode != 0:
        raise AssertionError(built.stderr or built.stdout)
    core = ctypes.CDLL(str(library))
    core.walden_filter_list_v1.argtypes = [ctypes.POINTER(FilterListInput)]
    core.walden_filter_list_v1.restype = FilterListDecision
    core.walden_cosmetic_v1.argtypes = [ctypes.c_uint32, ctypes.c_uint32]
    core.walden_cosmetic_v1.restype = ctypes.c_uint32
    core.walden_filter_scan_v1.argtypes = [
        ctypes.c_void_p,
        ctypes.c_size_t,
        ctypes.c_void_p,
        ctypes.c_size_t,
    ]
    core.walden_filter_scan_v1.restype = FilterScan
    return core


def decide(core, **facts):
    incoming = FilterListInput(**facts)
    return core.walden_filter_list_v1(ctypes.byref(incoming))


def scan_list(core, payload):
    out = (ctypes.c_uint8 * 65536)()
    incoming = payload or b""
    scanned = core.walden_filter_scan_v1(incoming, len(incoming), out, len(out))
    return scanned


def verify_signature(payload, signature):
    if len(PUBLIC_KEY) != 32 or len(signature) != 64:
        return False
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        (folder / "pub.der").write_bytes(SPKI_PREFIX + PUBLIC_KEY)
        (folder / "payload").write_bytes(payload)
        (folder / "sig").write_bytes(signature)
        checked = subprocess.run(
            [
                "openssl", "pkeyutl", "-verify", "-pubin",
                "-inkey", str(folder / "pub.der"), "-keyform", "DER",
                "-rawin", "-in", str(folder / "payload"), "-sigfile", str(folder / "sig"),
            ],
            check=False,
            capture_output=True,
        )
        return checked.returncode == 0


def apply_candidate(core, active_path, candidate, signature):
    previous = active_path.read_bytes()
    present = 1 if candidate is not None else 0
    payload = candidate or b""
    signature_ok = 1 if present and verify_signature(payload, signature or b"") else 0
    current = scan_list(core, previous)
    scanned = scan_list(core, payload)
    decision = decide(
        core,
        current_generation=current.generation,
        candidate_generation=scanned.generation,
        present=present,
        signature_ok=signature_ok,
        parse_ok=scanned.parse_ok,
        size_ok=scanned.size_ok,
    )
    if decision.replace == 1:
        active_path.write_bytes(payload)
    return decision, active_path.read_bytes()


def chrome_hidden(html):
    chrome = next(
        (
            path
            for path in (
                "/opt/google/chrome/chrome",
                shutil.which("google-chrome-stable"),
                shutil.which("google-chrome"),
                shutil.which("chrome"),
            )
            if path and Path(path).is_file()
        ),
        None,
    )
    if not chrome:
        raise unittest.SkipTest("Chrome não está neste PATH")
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        page = folder / "prova.html"
        profile = folder / "perfil"
        page.write_text(html, encoding="utf-8")
        dumped = subprocess.run(
            [
                chrome,
                "--headless=new",
                "--disable-gpu",
                "--no-sandbox",
                "--no-first-run",
                "--disable-dev-shm-usage",
                f"--user-data-dir={profile}",
                "--virtual-time-budget=3000",
                "--dump-dom",
                page.as_uri(),
            ],
            check=False,
            capture_output=True,
            text=True,
            timeout=30,
        )
        if dumped.returncode != 0:
            raise AssertionError(dumped.stderr or dumped.stdout)
        return dumped.stdout


class CosmeticAndListTests(unittest.TestCase):
    def test_known_cosmetic_rule_hides_fixture_element(self):
        listing = (ROOT / "assets" / "filtros.txt").read_text(encoding="utf-8")
        selectors = cosmetic_selectors(listing)
        self.assertIn(FIXTURE_SELECTOR, selectors)
        css = ", ".join(selectors) + "{display:none!important;}"
        html = f"""<!doctype html><meta charset="utf-8">
<style>{css}</style>
<div id="alvo" class="walden-ad-fixture">anuncio</div>
<div id="conteudo">texto visivel</div>
<script>
const alvo = getComputedStyle(document.getElementById('alvo')).display;
const conteudo = getComputedStyle(document.getElementById('conteudo')).display;
document.documentElement.setAttribute('data-alvo', alvo);
document.documentElement.setAttribute('data-conteudo', conteudo);
</script>
"""
        dumped = chrome_hidden(html)
        self.assertIn('data-alvo="none"', dumped)
        self.assertIn('data-conteudo="block"', dumped)

    def test_broken_update_leaves_previous_list(self):
        previous = (ROOT / "assets" / "filtros.txt").read_bytes()
        with tempfile.TemporaryDirectory() as tmp:
            core = build_core(tmp)
            active = Path(tmp) / "filtros-ativos.txt"
            active.write_bytes(previous)
            broken = [
                (b"! walden-generation: 9\n||ads.example^\n", None),
                (b"! walden-generation: 9\n||ads.example^\n", b"\x00" * 64),
                (b"", b"\x00" * 64),
                (b"\xff\xfe not utf-8", b"\x00" * 64),
                (b"! so comentarios\n", b"\x00" * 64),
            ]
            for candidate, signature in broken:
                decision, kept = apply_candidate(core, active, candidate, signature)
                self.assertEqual(decision.replace, 0)
                self.assertEqual(decision.keep, 1)
                self.assertEqual(kept, previous)
            self.assertEqual(core.walden_cosmetic_v1(1, 1), 1)
            self.assertEqual(core.walden_cosmetic_v1(0, 1), 0)


if __name__ == "__main__":
    unittest.main()
