"""Host and Blood checks for a real download with folder choice.

Runs on Linux: Blood unit tests and the Rust sources that apply those
decisions. Does not start Servo, a window or a Windows save dialog.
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


class DownloadConsent(unittest.TestCase):
    def test_blood_download_rules(self):
        listed = run_blood("test", "--list")
        self.assertIn("an unknown origin is denied even when a tab URL could be guessed", listed)
        self.assertIn("accept with a chosen folder saves and still does not execute", listed)
        self.assertIn("accept without a folder fails closed", listed)
        run_blood("check")
        run_blood("lint")
        run_blood("test")

    def test_host_saves_only_after_blood_and_never_executes(self):
        page = (ROOT / "src/page.rs").read_text(encoding="utf-8")
        host = (ROOT / "src/download.rs").read_text(encoding="utf-8")
        adapter = (ROOT / "src/model/download.rs").read_text(encoding="utf-8")
        app = (ROOT / "src/app.rs").read_text(encoding="utf-8")
        desktop = (ROOT / "src/desktop.rs").read_text(encoding="utf-8")
        self.assertIn("crate::download::hold", page)
        self.assertIn("request.method.as_str()", page)
        self.assertIn("request_origin", adapter)
        self.assertIn("url.origin()", adapter)
        self.assertNotIn("view.url()", adapter)
        self.assertIn("now == origin", host)
        self.assertIn("walden_download_v1", adapter)
        self.assertIn("walden_download_candidate_v1", adapter)
        self.assertIn("walden_download_folder_v1", adapter)
        self.assertIn("walden_download_name_v1", adapter)
        self.assertIn("pick_folder", desktop)
        self.assertIn("desktop::pick_folder", app)
        self.assertIn("download::decide", app)
        self.assertIn("decision.execute != 0", host)
        self.assertIn("decision.execute != 0", app)
        for source in (host, app, desktop, page):
            lowered = source.lower()
            self.assertNotIn("shellexecute", lowered)
            self.assertNotIn("createprocess", lowered)
            self.assertNotIn("command::new", source)


if __name__ == "__main__":
    unittest.main()
