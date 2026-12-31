"""Host and Blood checks for file choice and page dialogs.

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
    local = Path("/tmp/blood-dl/extract/blood")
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


class FileAndDialogs(unittest.TestCase):
    def test_blood_file_and_dialog_rules(self):
        listed = run_blood("test", "--list")
        self.assertIn(
            "an unknown file requester is denied even when a tab URL is supplied",
            listed,
        )
        self.assertIn(
            "an unknown dialog origin is denied even when a tab URL is supplied",
            listed,
        )
        run_blood("check")
        run_blood("lint")
        run_blood("test")

    def test_host_does_not_key_consent_on_the_tab_url(self):
        page = (ROOT / "src/page.rs").read_text(encoding="utf-8")
        app = (ROOT / "src/app.rs").read_text(encoding="utf-8")
        chrome = (ROOT / "src/chrome.rs").read_text(encoding="utf-8")
        file_choice = (ROOT / "src/model/file_choice.rs").read_text(encoding="utf-8")
        dialog = (ROOT / "src/model/page_dialog.rs").read_text(encoding="utf-8")
        self.assertIn("fn show_embedder_control", page)
        self.assertIn("walden_file_choice_v1", file_choice)
        self.assertIn("walden_page_dialog_v1", dialog)
        self.assertIn("fn engine_origin(_picker: &servo::FilePicker) -> Option<String>", file_choice)
        self.assertIn("fn engine_origin(_dialog: &servo::SimpleDialog) -> Option<String>", dialog)
        self.assertIn("None", file_choice)
        self.assertNotIn("view.url()", file_choice)
        self.assertNotIn("view.url()", dialog)
        show = page.split("fn show_embedder_control", 1)[1].split("fn hide_embedder_control", 1)[0]
        self.assertNotIn("view.url()", show)
        self.assertNotIn(".url()", show)
        self.assertIn("file_choice::engine_origin", show)
        self.assertIn("page_dialog::engine_origin", show)
        self.assertIn("picker.dismiss()", page)
        self.assertIn("dialog.dismiss()", page)
        self.assertIn("desktop::pick_files", app)
        self.assertIn("decision.hand == 0", app)
        self.assertIn("Origem:", chrome)
        self.assertIn("covered", app)
        self.assertIn("pip.set_visible(false)", app)


if __name__ == "__main__":
    unittest.main()
