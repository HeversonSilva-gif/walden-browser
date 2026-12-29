"""Privacy checks use synthetic records in a disposable repository."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
from unittest import TestCase
from unittest.mock import patch

import revisar


class ReviewTests(TestCase):
    def test_paths_in_binary_or_json_across_blocks(self):
        profile = r"X:\Example\SampleProfile"
        with patch.dict(os.environ, USERPROFILE=profile):
            markers = revisar.indicators()
        for text in (profile, profile.replace("\\", "/"), json.dumps(profile)):
            for encoding in ("utf-8", "utf-16le"):
                data = text.upper().encode(encoding)
                parts = [b"start" + data[:8], data[8:15], data[15:] + b"end"]
                self.assertIsNotNone(revisar.inspect("test.data", parts, markers))

    def test_machine_in_file_name_and_private_file_types(self):
        with patch.dict(os.environ, COMPUTERNAME="SampleHost-0001"):
            markers = revisar.indicators()
        for name in ("d/SampleHost-0001.txt", "keys/file.DPAPI", "dir/.Env.Prod",
                     "id_ed25519", "test.pfx", "a/target/t", "f.db", "f.log",
                     "portable/instalacao.json", "a/credentials.json", "tools/f.exe"):
            self.assertIsNotNone(revisar.inspect(name, [], markers, source=True), name)
        for name in ("updater/chave-publica.hex", "Cargo.lock", "assets/walden.svg"):
            self.assertIsNone(revisar.inspect(name, [b"sample"], markers, source=True))
        self.assertIsNone(revisar.inspect("Walden.exe", [b"sample"], markers))

    def test_secret_alerts_do_not_echo_contents(self):
        material = (b"-----BEGIN " + b"PRIVATE KEY-----", b"gh" + b"p_" + b"x"*36,
                    b"Bearer sk-" + b"x"*32, b"adjacent" + b"sk-proj-" + b"z"*64)
        for blob in material:
            result = revisar.inspect("doc.txt", [blob[:10], blob[10:]], set())
            self.assertEqual(result, "possível segredo")

    def test_css_and_language_tables_are_not_api_credentials(self):
        for table in (b"mask-imagemask-repeatmask-positionmask-clip",
                      b"pt-BRro-ROsk-SKsl-SIsr-Cyrl-RSsv-SEen-GB"):
            self.assertIsNone(revisar.inspect("WaldenApp.exe", [table], set()))

    def test_gio_filename_or_a_changed_binary_cannot_bypass_the_review(self):
        test_data = b"-----BEGIN " + b"PRIVATE KEY-----\0"
        name = "gio-2.0-0.dll"
        self.assertEqual(revisar.inspect(name, [test_data], set()), "possível segredo")
        with patch.object(revisar, "GIO_12810", revisar.sha256(test_data).hexdigest()):
            self.assertIsNone(revisar.inspect(name, [test_data[:17], test_data[17:]], set()))
            self.assertEqual(revisar.inspect(name, [test_data, b"x"], set()), "possível segredo")
            self.assertIsNotNone(revisar.inspect(name, [test_data], set(), source=True))
            self.assertIsNotNone(revisar.inspect(name, [test_data], {b"begin"}))

    def test_reads_staged_content_even_when_worktree_is_cleaned(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
            with patch.dict(os.environ, env, clear=True), patch.object(revisar, "ROOT", root):
                subprocess.run(["git", "init", "--quiet"], cwd=root, check=True)
                path = root / "entry.txt"
                path.write_bytes(b"staged-sample")
                subprocess.run(["git", "add", "--", path.name], cwd=root, check=True)
                path.write_bytes(b"clean")
                self.assertEqual(list(revisar.index()), [(path.name, [b"staged-sample"])])
