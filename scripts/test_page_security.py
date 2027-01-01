"""Host and Blood checks for page permission and certificate interruption.

Runs on Linux: Blood unit tests, a Linux cdylib of the same rules, and the
Rust sources that apply those decisions. Does not start Servo or a window.
"""
import ctypes
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

if sys.platform == "win32":
    import _ctypes

ROOT = Path(__file__).resolve().parents[1]
CORE = ROOT / "core"


def blood():
    found = os.environ.get("BLOOD") or shutil.which("blood")
    if found:
        return found
    local = Path("/tmp/blood-0.0.25/blood")
    if local.is_file():
        return str(local)
    raise unittest.SkipTest("Blood 0.0.25 não está neste PATH")


def run_blood(*args, cwd=CORE):
    result = subprocess.run(
        [blood(), *args],
        cwd=cwd,
        check=False,
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        raise AssertionError(result.stdout + result.stderr)
    return result.stdout + result.stderr


class Decision(ctypes.Structure):
    _fields_ = [
        ("action", ctypes.c_uint32),
        ("keep_origin", ctypes.c_uint32),
        ("hide_page", ctypes.c_uint32),
        ("bypass", ctypes.c_uint32),
    ]


class Grant(ctypes.Structure):
    _fields_ = [
        ("feature", ctypes.c_uint32),
        ("allowed", ctypes.c_uint32),
        ("start", ctypes.c_uint32),
        ("len", ctypes.c_uint32),
    ]


class Core:
    def __init__(self, library):
        self.lib = ctypes.CDLL(str(library))
        self.lib.blood_last_trap_code.restype = ctypes.c_uint32
        self.lib.walden_permission_v1.restype = Decision
        self.lib.walden_permission_v1.argtypes = [
            ctypes.c_char_p,
            ctypes.c_size_t,
            ctypes.c_uint32,
            ctypes.POINTER(Grant),
            ctypes.c_size_t,
            ctypes.c_char_p,
            ctypes.c_size_t,
        ]
        self.lib.walden_permission_answer_v1.restype = Decision
        self.lib.walden_permission_answer_v1.argtypes = [
            ctypes.c_char_p,
            ctypes.c_size_t,
            ctypes.c_uint32,
            ctypes.c_uint32,
        ]
        self.lib.walden_tls_v1.restype = Decision
        self.lib.walden_tls_v1.argtypes = [
            ctypes.c_uint32,
            ctypes.c_uint32,
            ctypes.c_uint32,
        ]
        self.lib.walden_cert_block_v1.restype = ctypes.c_uint32
        self.lib.walden_cert_block_v1.argtypes = [ctypes.c_char_p, ctypes.c_size_t]
        self.lib.walden_page_cover_v1.restype = ctypes.c_uint32
        self.lib.walden_page_cover_v1.argtypes = [ctypes.c_uint32, ctypes.c_uint32]
        self.lib.walden_permission_gate_v1.restype = ctypes.c_uint32
        self.lib.walden_permission_gate_v1.argtypes = [
            ctypes.c_uint32,
            ctypes.c_uint32,
            ctypes.c_uint32,
        ]
        self.lib.walden_cert_seen_v1.restype = ctypes.c_uint32
        self.lib.walden_cert_seen_v1.argtypes = [
            ctypes.c_uint32,
            ctypes.c_char_p,
            ctypes.c_size_t,
            ctypes.c_uint32,
        ]
        self.lib.walden_cert_wait_v1.restype = ctypes.c_uint32
        self.lib.walden_cert_wait_v1.argtypes = [ctypes.c_uint32] * 4
        self.lib.walden_cert_finished_v1.restype = ctypes.c_uint32
        self.lib.walden_cert_finished_v1.argtypes = [
            ctypes.c_uint64,
            ctypes.c_uint64,
            ctypes.c_uint32,
            ctypes.c_uint32,
            ctypes.c_uint32,
        ]
        self.lib.walden_cert_loaded_v1.restype = ctypes.c_uint32
        self.lib.walden_cert_loaded_v1.argtypes = [
            ctypes.c_uint32,
            ctypes.c_uint64,
            ctypes.c_uint64,
            ctypes.c_uint64,
        ]
        self.lib.walden_cert_restored_v1.restype = ctypes.c_uint32
        self.lib.walden_cert_restored_v1.argtypes = [
            ctypes.c_uint32,
            ctypes.c_uint32,
            ctypes.c_uint64,
            ctypes.c_uint64,
        ]
        self.lib.walden_cert_adopt_v1.restype = ctypes.c_uint64
        self.lib.walden_cert_adopt_v1.argtypes = [
            ctypes.c_uint64,
            ctypes.c_uint64,
            ctypes.c_uint32,
        ]
        self.lib.walden_permission_requester_v1.restype = Decision
        self.lib.walden_permission_requester_v1.argtypes = [ctypes.c_uint32]

    def trap(self):
        self.assert_trap = self.lib.blood_last_trap_code()
        if self.assert_trap:
            raise AssertionError(f"Blood trap {self.assert_trap}")

    def permission(self, origin, feature, grants=()):
        blob = bytearray()
        rows = (Grant * len(grants))()
        for index, (name, kind, allowed) in enumerate(grants):
            encoded = name.encode()
            rows[index] = Grant(kind, int(allowed), len(blob), len(encoded))
            blob.extend(encoded)
        origin_b = origin.encode()
        decision = self.lib.walden_permission_v1(
            origin_b,
            len(origin_b),
            feature,
            rows if grants else None,
            len(grants),
            bytes(blob) if blob else None,
            len(blob),
        )
        self.trap()
        return decision

    def answer(self, origin, feature, allow):
        encoded = origin.encode()
        decision = self.lib.walden_permission_answer_v1(
            encoded, len(encoded), feature, int(allow)
        )
        self.trap()
        return decision

    def tls(self, https, cert_ok, ignore_errors):
        decision = self.lib.walden_tls_v1(int(https), int(cert_ok), int(ignore_errors))
        self.trap()
        return decision


class PageSecurityTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmpdir = tempfile.TemporaryDirectory()
        library = Path(cls.tmpdir.name) / "libwalden_core.so"
        header = Path(cls.tmpdir.name) / "walden.h"
        run_blood(
            "build",
            "walden",
            "--emit",
            "cdylib",
            "--emit-header",
            str(header),
            "-o",
            str(library),
        )
        cls.core = Core(library)
        cls.header = header.read_text(encoding="utf-8")

    @classmethod
    def tearDownClass(cls):
        # Windows keeps the DLL mapped until the handle is released.
        if sys.platform == "win32":
            _ctypes.FreeLibrary(cls.core.lib._handle)
            cls.core.lib._handle = 0
        cls.core = None
        cls.tmpdir.cleanup()

    def test_blood_suite_covers_permission_and_tls_rules(self):
        output = run_blood("test", "-k", "permission")
        self.assertIn("passed", output)
        listed = run_blood("test", "--list")
        self.assertIn("a first camera request asks and names no other origin", listed)
        self.assertIn(
            "invalid certificates interrupt, keep the origin and never offer a bypass",
            listed,
        )
        run_blood("check")
        run_blood("lint")

    def test_ffi_asks_per_origin_and_keeps_grants_apart(self):
        first = self.core.permission("https://camera.test", 5)
        self.assertEqual((first.action, first.keep_origin, first.hide_page), (2, 1, 1))
        allowed = self.core.permission(
            "https://camera.test", 5, [("https://camera.test", 5, True)]
        )
        self.assertEqual(allowed.action, 1)
        other = self.core.permission(
            "https://outro.test", 5, [("https://camera.test", 5, True)]
        )
        self.assertEqual(other.action, 2)
        self.assertEqual(self.core.permission("http://exemplo.test", 5).action, 0)
        self.assertEqual(self.core.answer("https://camera.test", 5, True).action, 1)
        self.assertEqual(self.core.answer("http://exemplo.test", 6, True).action, 0)
        self.assertEqual(self.core.permission("https://exemplo.test/path", 5).action, 0)

    def test_ffi_interrupts_tls_without_a_bypass(self):
        failed = self.core.tls(True, False, False)
        self.assertEqual(
            (failed.action, failed.keep_origin, failed.hide_page, failed.bypass),
            (1, 1, 1, 0),
        )
        ignored = self.core.tls(True, True, True)
        self.assertEqual((ignored.action, ignored.bypass), (1, 0))
        self.assertEqual(self.core.tls(True, True, False).action, 0)
        block = b"chrome:allowcert"
        self.assertEqual(self.core.lib.walden_cert_block_v1(block, len(block)), 1)
        query = b"https://exemplo.test/busca?q=chrome:allowcert"
        self.assertEqual(self.core.lib.walden_cert_block_v1(query, len(query)), 0)
        self.assertEqual(self.core.lib.walden_cert_wait_v1(1, 1, 0, 0), 1)
        self.assertEqual(self.core.lib.walden_cert_wait_v1(1, 1, 0, 1), 0)
        self.assertEqual(self.core.lib.walden_cert_finished_v1(4, 4, 1, 0, 0), 0)
        self.assertEqual(self.core.lib.walden_cert_finished_v1(4, 5, 1, 1, 0), 0)
        self.assertEqual(self.core.lib.walden_cert_finished_v1(4, 4, 1, 1, 0), 1)
        self.assertEqual(self.core.lib.walden_cert_finished_v1(7, 7, 1, 0, 1), 1)
        self.assertEqual(self.core.lib.walden_cert_loaded_v1(1, 3, 3, 3), 0)
        self.assertEqual(self.core.lib.walden_cert_loaded_v1(1, 4, 4, 3), 1)
        self.assertEqual(self.core.lib.walden_cert_restored_v1(0, 1, 4, 3), 1)
        self.assertEqual(self.core.lib.walden_cert_restored_v1(0, 1, 3, 3), 0)
        self.assertEqual(self.core.lib.walden_cert_adopt_v1(3, 4, 1), 4)
        self.assertEqual(self.core.lib.walden_cert_adopt_v1(3, 4, 0), 3)
        unknown = self.core.lib.walden_permission_requester_v1(0)
        self.core.trap()
        self.assertEqual(unknown.action, 0)
        self.assertEqual(self.core.lib.walden_page_cover_v1(1, 0), 1)
        self.assertEqual(self.core.lib.walden_permission_gate_v1(1, 0, 0), 1)
        seen_url = b"https://exemplo.test/"
        self.assertEqual(
            self.core.lib.walden_cert_seen_v1(0, seen_url, len(seen_url), 0),
            0,
        )
        self.assertEqual(
            self.core.lib.walden_cert_seen_v1(1, seen_url, len(seen_url), 0),
            1,
        )
        self.assertIn("walden_permission_v1", self.header)
        self.assertIn("walden_tls_v1", self.header)

    def test_host_applies_blood_and_denies_an_unknown_requester(self):
        page = (ROOT / "src/page.rs").read_text(encoding="utf-8")
        app = (ROOT / "src/app.rs").read_text(encoding="utf-8")
        chrome = (ROOT / "src/chrome.rs").read_text(encoding="utf-8")
        ui = (ROOT / "src/ui.rs").read_text(encoding="utf-8")
        adapter = (ROOT / "src/model/page_security.rs").read_text(encoding="utf-8")
        self.assertIn("page_security::permission_requester", page)
        self.assertIn("request.deny()", page)
        self.assertNotIn("view.url().as_ref().and_then(page_security::origin_of)", page)
        self.assertNotIn("Wake::Permission", page)
        self.assertIn("ignore_certificate_errors: false", app)
        self.assertIn("page_security::tls", app)
        self.assertNotIn("answer_permission", app)
        self.assertNotIn("permission_origin", ui)
        self.assertNotIn("permission_feature", ui)
        scene = (ROOT / "core/visual_scene.blood").read_text(encoding="utf-8")
        self.assertNotIn("Este site pede a câmera", scene)
        self.assertNotIn("pending_permission", app)
        self.assertIn("walden_permission_requester_v1", adapter)
        self.assertIn("cert_latch", app)
        self.assertIn("pip_hidden || self.delegate.cover.get()", page)
        self.assertIn("page_security::cert_wait", app)
        self.assertIn("let finished = !info.cert_wait;", app)
        self.assertIn("cert_nav", app)
        self.assertIn("cert_finished", app)
        self.assertNotIn("cert_began", app)
        self.assertNotIn("icon_changed", app)
        self.assertNotIn("load_began", page)
        self.assertIn("notify_traversal_complete", page)
        self.assertIn("notify_status_text_changed", page)
        self.assertIn("walden-certificate-failure", page)
        self.assertNotIn("page_title", page[page.find("fn cert_seen"):page.find("fn load_generation")])
        self.assertIn("LoadStatus::Stopped", app)
        self.assertIn("cert_page_ready", app)
        self.assertIn("cert_restore_ready", app)
        self.assertIn("cert_latch(info.cert, finished)", app)
        self.assertIn("info.cert_from_gen = 0", app)
        self.assertIn("self.pending.layout = true", app)
        leaving = (ROOT / "src/app/leaving.rs").read_text(encoding="utf-8")
        self.assertIn("page_security::cert_wait", leaving)
        self.assertIn("item.interrupted", leaving)
        self.assertIn("walden_cert_wait_v1", adapter)
        self.assertIn("walden_cert_page_ready_v1", adapter)
        self.assertIn("walden_cert_restore_ready_v1", adapter)
        self.assertIn("walden_cert_finished_v1", adapter)
        self.assertIn("walden_cert_loaded_v1", adapter)
        self.assertIn("walden_cert_restored_v1", adapter)
        self.assertIn("walden_cert_adopt_v1", adapter)
        self.assertNotIn("walden_cert_published_v1", adapter)
        self.assertNotIn("walden_cert_title_v1", adapter)
        self.assertNotIn("info.cert_from =", leaving)
        self.assertNotIn("info.cert_title", leaving)
        self.assertIn("cert_from_gen", app)
        visual = (ROOT / "core/visual.blood").read_text(encoding="utf-8")
        self.assertNotIn("input.asking", visual)
        self.assertIn("cert: page.cert", ui)
        self.assertNotIn("permission_origin", chrome)
        self.assertNotIn("170 | 171", chrome)
        self.assertIn("walden_permission_v1", adapter)
        self.assertIn("walden_tls_v1", adapter)
        security = (ROOT / "SECURITY.md").read_text(encoding="utf-8")
        self.assertIn("Pedidos de permissão de páginas são negados nesta versão", security)
        self.assertNotIn("pedem consentimento explícito", security)
        motor = (ROOT / "scripts/motor.py").read_text(encoding="utf-8")
        self.assertIn("walden-certificate-failure", motor)
        self.assertIn("SslValidation", motor)
        cleared = motor.find("EmbedderMsg::Status(window.webview_id(), None)")
        signaled = motor.find("walden-certificate-failure")
        self.assertGreater(cleared, 0)
        self.assertLess(cleared, signaled)


if __name__ == "__main__":
    unittest.main()
