"""Packaging tests use inert files and no signing material."""
from hashlib import sha256
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from zipfile import ZipFile

from portatil import package


class PortableTests(TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / "sample"
        self.version = self.root / "versoes/1.2.3"
        self.version.mkdir(parents=True)
        for name in ("Walden.exe", "LICENSE", "LEIA-ME.txt", "ATUALIZACOES.md"):
            (self.root/name).write_bytes(b"test")
        items = []
        for name in ("WaldenApp.exe", "walden_core.dll"):
            (self.version/name).write_bytes(b"test")
            items.append(dict(name=name, size=4, hash=sha256(b"test").hexdigest()))
        data = dict(version="1.2.3", schema=1, app="walden-nevoa", target="windows-x64",
                    channel="alpha", files=items)
        sample = json.dumps({"payload": json.dumps(data)}).encode()
        (self.root/"base.json").write_bytes(sample)
        (self.version/"walden-windows-x64.json").write_bytes(sample)

    def test_fresh_archive_excludes_local_metadata_and_cannot_be_overwritten(self):
        (self.root/"canal.json").write_bytes(b"sample")
        target = package(self.root)
        self.assertEqual(target.name, "Walden-1.2.3-alpha-windows-x64.zip")
        with ZipFile(target) as archive:
            self.assertIsNone(archive.testzip())
            self.assertTrue(archive.getinfo("Walden/atualizacoes/").is_dir())
            self.assertIn("Walden/canal.json", archive.namelist())
            self.assertTrue(all(i.date_time[0] == 1980 for i in archive.infolist()))
        digest = target.with_suffix(".zip.sha256").read_text().split()[0]
        self.assertEqual(digest, sha256(target.read_bytes()).hexdigest())
        with self.assertRaises(FileExistsError):
            package(self.root)

    def test_rejects_extra_files_at_root_or_in_runtime(self):
        for directory in (self.root, self.version):
            extra = directory/"unexpected.txt"
            extra.write_bytes(b"example")
            with self.assertRaises(ValueError):
                package(self.root)
            extra.unlink()

    def test_rejects_same_size_changes_and_missing_files(self):
        app = self.version/"WaldenApp.exe"
        app.write_bytes(b"xxxx")
        with self.assertRaises(ValueError):
            package(self.root)
        app.unlink()
        with self.assertRaises(ValueError):
            package(self.root)
