"""Prepare pinned MPL-2.0 sources locally, leaving Cargo's registry untouched.
Only modified files need the Walden changes. The source archive is verified
before extraction on both cache hits and downloads.
"""
from hashlib import sha256
import os
from pathlib import Path
import tarfile
from tempfile import TemporaryDirectory
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parents[1]
MOTOR = ROOT / ".tools" / "motor"
CARGO = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))

SCRIPT = "servo-script-0.9.0"
HASH = "3fc8f877264cb7ff9371003223bbca36fee826d06a0c5937c930af57f3c95208"

# Servo 0.9 already sends SetThrottled when WebView.hide/show is called, even
# to a pending load. Feed that same state to the Document visibility algorithm.
# Retain Servo's original timing entries, deduplication and trusted DOM events.
VISIBILITY = """    pub(crate) fn sync_page_visibility(&self, cx: &mut JSContext) {
        let visibility = if self.window.throttled() || !self.is_fully_active() {
            DocumentVisibilityState::Hidden
        } else {
            DocumentVisibilityState::Visible
        };
        self.update_visibility_state(cx, visibility);
    }

"""
ANCHOR = "    /// <https://html.spec.whatwg.org/multipage/#visibility-state>\n    fn update_visibility_state("
PATCH = {
    "dom/document/document.rs": [
        ("document.update_visibility_state(cx, DocumentVisibilityState::Visible);",
         "document.sync_page_visibility(cx);"),
        (ANCHOR, VISIBILITY + ANCHOR),
    ],
    "event_loop/script_thread.rs": [
        ("self.handle_set_throttled_msg(pipeline_id, throttled)",
         "self.handle_set_throttled_msg(cx, pipeline_id, throttled)"),
        ("fn handle_set_throttled_msg(&self, pipeline_id: PipelineId, throttled: bool)",
         "fn handle_set_throttled_msg(&self, cx: &mut JSContext, pipeline_id: PipelineId, throttled: bool)"),
        ("window.set_throttled(throttled);",
         "window.set_throttled(throttled);\n                window.Document().sync_page_visibility(cx);"),
        ("window.set_throttled(true);",
         "window.set_throttled(true);\n            document.sync_page_visibility(cx);"),
    ],
}


def archive(crate, checksum):
    filename = crate + ".crate"
    local = MOTOR / filename
    paths = [local, *(CARGO / "registry/cache").glob("*/" + filename)]
    for path in paths:
        if path.is_file() and sha256(path.read_bytes()).hexdigest() == checksum:
            return path
    name = crate.rsplit("-", 1)[0]
    url = f"https://static.crates.io/crates/{name}/{filename}"
    with urlopen(url, timeout=90) as response:
        data = response.read(16 * 1024 * 1024)
    if sha256(data).hexdigest() != checksum:
        raise ValueError(f"SHA-256 incorreto em {filename}")
    local.write_bytes(data)
    return local


def prepare(crate, checksum, changes):
    MOTOR.mkdir(parents=True, exist_ok=True)
    dest = MOTOR / crate
    if dest.is_symlink() or dest.is_junction():
        raise ValueError("Pasta inesperada para o motor")
    with tarfile.open(archive(crate, checksum), "r:gz") as package:
        if not dest.exists():
            with TemporaryDirectory(dir=MOTOR) as temp:
                package.extractall(temp, filter="data")
                (Path(temp) / crate).rename(dest)
        for rel, replacements in changes.items():
            original = package.extractfile(f"{crate}/{rel}").read().decode("utf-8")
            text = original
            for old, new in replacements:
                if text.count(old) != 1:
                    raise ValueError(f"Trecho ausente ou ambiguo em {rel}: {old}")
                text = text.replace(old, new)
            path = dest / rel
            if not path.resolve().is_relative_to(dest):
                raise ValueError(f"Caminho inesperado em {rel}")
            if path.read_bytes() != text.encode("utf-8"):
                path.write_bytes(text.encode("utf-8"))
    print(f"{crate} pronto em {dest}")


if __name__ == "__main__":
    prepare(SCRIPT, HASH, PATCH)
