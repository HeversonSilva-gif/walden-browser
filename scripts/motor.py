"""Prepare pinned engine sources locally, leaving Cargo's registry untouched.
Only modified files need the Walden changes. The source archive is verified
before extraction on both cache hits and downloads.
"""
from hashlib import sha256
import os
from pathlib import Path
import tarfile
from tempfile import TemporaryDirectory
from urllib.request import urlopen

if __package__:
    from . import quadros
else:
    import quadros

ROOT = Path(__file__).resolve().parents[1]
MOTOR = ROOT / ".tools" / "motor"
CARGO = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))

SCRIPT = "servo-script-0.9.0"
HASH = "3fc8f877264cb7ff9371003223bbca36fee826d06a0c5937c930af57f3c95208"

# Servo's cache, web storage and query adapter must use the same rusqlite.
# Only their manifest version constraints change. Retain the upstream
# feature flags and build the supported bundled SQLite (RUSTSEC-2026-0459).
SQLITE_CONSUMERS = {
    "servo-net-0.9.0": "4e4a81cdfd98a2462d0aa61223048c4a33cced3839b14f63034b988c8173456f",
    "servo-storage-0.9.0": "2fc6c232d334f194f9f0bfbea355182a8c0b38348feee0ffdf6f526aeb8982df",
    "sea-query-rusqlite-0.8.0": "1ec6038023c8517c623e5bf9606b3c54d40bc8296bb6b2986040428dd84deddd",
}
SQLITE_PATCH = {"Cargo.toml": [
    ('[dependencies.rusqlite]\nversion = "0.38"',
     '[dependencies.rusqlite]\nversion = "=0.43.0"'),
]}

# An early cancellation can arrive after publishing the response channel but
# before spawning the body reader. Signal that channel as the reader would.
# Otherwise wait_for_response waits forever on a sender it owns itself.
NET_PATCH = SQLITE_PATCH | {"http_loader.rs": [
    ("""    if cancellation_listener.cancelled() {
        return Response::network_error(NetworkError::LoadCancelled);
    }""",
     """    if cancellation_listener.cancelled() {
        let _ = done_sender.send(Data::Cancelled);
        return Response::network_error(NetworkError::LoadCancelled);
    }"""),
]}

# ipc-channel (MIT OR Apache-2.0). A completed overlapped read may still have
# its packet in the completion port when CancelIoEx returns ERROR_NOT_FOUND.
# A receiver set owns its reads until its existing drain loop consumes those
# packets. Leave the separate, non-IOCP reader path unchanged.
IPC = "ipc-channel-0.23.2"
IPC_HASH = "65bc10d8e621bb8225c07c04b8e650c4a1b35fff5de8f5ede8facc6c795e5fcc"
NOT_FOUND = "                assert!(error.code() == ERROR_NOT_FOUND.to_hresult());"
RECOVER_HANDLES = "    fn recover_handles(&mut self) -> Result<(), WinError> {"
IPC_PATCH = {
    "src/platform/windows/mod.rs": [
        (RECOVER_HANDLES, RECOVER_HANDLES + """
        // Walden: the sender has already transferred these handles into
        // this process. Wrap them exactly once in get_message, otherwise
        // the extra copies keep whole video mappings alive until exit.
        // Only a receiver moved to another process requires recovery.
        if self.target_process_id == *CURRENT_PROCESS_ID {
            return Ok(());
        }
"""),
        (NOT_FOUND, NOT_FOUND + """

                // Walden: a completed IOCP operation can already be queued.
                // Keep the reader until OsIpcReceiverSet::drop drains it.
                if self.entry_id.is_some() {
                    return;
                }"""),
    ],
}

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
    # Each XHR controller owns a separate IPC sender on Windows. Forget the
    # completed operation and drop its sender before dispatching any events
    # that can reopen the same XHR. Keep response data and generation checks.
    "dom/xmlhttprequest/xmlhttprequest.rs": [
        ("self.controller.safe_borrow_mut(cx.no_gc()).ignore();\n\n                " + tail,
         "std::mem::take(&mut *self.controller.safe_borrow_mut(cx.no_gc())).ignore();\n\n                " + tail)
        for tail in ("// Part of step 11, send()", "self.discard_subsequent_responses();")
    ] + [
        ("self.controller.safe_borrow_mut(no_gc).abort();",
         "std::mem::take(&mut *self.controller.safe_borrow_mut(no_gc)).abort();"),
    ],
    "dom/document/document.rs": [
        ("document.update_visibility_state(cx, DocumentVisibilityState::Visible);",
         "document.sync_page_visibility(cx);"),
        (ANCHOR, VISIBILITY + ANCHOR),
    ],
    # The bad-certificate document title can be copied by any page. Report the
    # TLS failure itself. The status string starts with U+0001, which a link
    # hover cannot produce. The error document is not restored from the cache,
    # so Back loads it again and repeats this signal.
    "dom/servoparser/mod.rs": [
        (
            "use embedder_traits::resources::{self, Resource};",
            "use embedder_traits::{resources::{self, Resource}, EmbedderMsg};",
        ),
        (
            """                NetworkError::SslValidation(reason, bytes) => {
                    let bytes_resource = resources::read_bytes(Resource::BadCertHTML);""",
            """                NetworkError::SslValidation(reason, bytes) => {
                    if window.is_top_level() {
                        document.make_document_unsalvageable();
                        document.send_to_embedder(EmbedderMsg::Status(window.webview_id(), None));
                        document.send_to_embedder(EmbedderMsg::Status(
                            window.webview_id(),
                            Some("\u0001walden-certificate-failure".to_owned()),
                        ));
                    }
                    let bytes_resource = resources::read_bytes(Resource::BadCertHTML);""",
        ),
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
    for name, checksum in SQLITE_CONSUMERS.items():
        prepare(name, checksum, NET_PATCH if name == "servo-net-0.9.0" else SQLITE_PATCH)
    prepare(quadros.PAINT_PROTOCOL_CRATE, quadros.PAINT_PROTOCOL_SHA256, quadros.API_PATCH)
    prepare(quadros.PAINT, quadros.PAINT_HASH, quadros.PAINT_PATCH)
    prepare(SCRIPT, HASH, PATCH | quadros.SCRIPT_PATCH)
    prepare(IPC, IPC_HASH, IPC_PATCH)
