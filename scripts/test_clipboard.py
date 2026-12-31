"""Host and Blood checks for clipboard consent.

Runs on Linux: Blood unit tests and the Rust sources that apply those
decisions. Does not start Servo or a window.
"""
import os
import shutil
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CORE = ROOT / "core"


def blood():
    found = os.environ.get("BLOOD") or shutil.which("blood")
    if found:
        return found
    local = Path("/tmp/blood-dl/blood")
    if local.is_file():
        return str(local)
    raise unittest.SkipTest("Blood 0.0.25 não está neste PATH")


def run_blood(*args):
    result = subprocess.run(
        [blood(), *args],
        cwd=CORE,
        check=False,
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        raise AssertionError(result.stdout + result.stderr)
    return result.stdout


class ClipboardConsent(unittest.TestCase):
    def test_blood_clipboard_rules(self):
        listed = run_blood("test", "--list")
        self.assertIn("an unknown requester is denied even when a tab URL is supplied", listed)
        self.assertIn("a first clipboard request asks only for the named origin", listed)
        run_blood("check")
        run_blood("lint")
        run_blood("test")

    def test_host_does_not_key_consent_on_the_tab_url(self):
        page = (ROOT / "src/page.rs").read_text(encoding="utf-8")
        host = (ROOT / "src/clipboard.rs").read_text(encoding="utf-8")
        adapter = (ROOT / "src/model/clipboard.rs").read_text(encoding="utf-8")
        app = (ROOT / "src/app.rs").read_text(encoding="utf-8")
        self.assertIn(".clipboard_delegate(", page)
        self.assertIn("clipboard::requester_origin()", host)
        self.assertNotIn("view.url()", host)
        self.assertNotIn("webview.url()", host)
        self.assertIn("fn requester_origin() -> Option<String>", adapter)
        self.assertIn("None", adapter)
        self.assertNotIn("page_security", adapter)
        self.assertIn("walden_clipboard_v1", adapter)
        self.assertIn("walden_clipboard_match_v1", adapter)
        self.assertIn("172", app)
        self.assertIn("173", app)
        store = (ROOT / "src/store.rs").read_text(encoding="utf-8")
        self.assertNotIn("clipboard", store.lower())


if __name__ == "__main__":
    unittest.main()
