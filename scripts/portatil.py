"""Zip a fresh portable build that passed the native launcher check.

This step checks the file set and content, not the signature. Only the native
launcher establishes trust. Never use a user installation as an input.
"""
import argparse
from hashlib import file_digest, sha256
import json
from pathlib import Path
import re
import shutil
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

import revisar


def fingerprint(name, chunks, markers):
    digest = sha256()
    size = 0

    def contents():
        nonlocal size
        for block in chunks:
            digest.update(block)
            size += len(block)
            yield block

    alert = revisar.inspect(name, contents(), markers)
    if alert:
        raise ValueError(f"Pacote recusado. {alert}.")
    return size, digest.hexdigest()


def inventory(source):
    markers = revisar.indicators()
    actual = {name: fingerprint(name, data, markers) for name, data in revisar.files([source])}
    required = {"base.json", "Walden.exe", "LICENSE", "LEIA-ME.txt", "ATUALIZACOES.md"}
    if "canal.json" in actual:
        required.add("canal.json")
    if not required <= actual.keys():
        raise ValueError("Faltam componentes do portátil.")
    manifest = json.loads(json.loads((source/"base.json").read_bytes())["payload"])
    version = manifest["version"]
    if (not re.fullmatch(r"\d+\.\d+\.\d+", version)
            or (manifest["app"], manifest["channel"], manifest["target"], manifest["schema"])
            != ("walden-nevoa", "alpha", "windows-x64", 1)):
        raise ValueError("Produto, formato ou versão diferente do esperado.")
    prefix = f"versoes/{version}/"
    index = prefix + "walden-windows-x64.json"
    expected = {prefix + f["name"]: (f["size"], f["hash"]) for f in manifest["files"]}
    if (len(expected) != len(manifest["files"]) or index in expected
            or not {prefix+"WaldenApp.exe", prefix+"walden_core.dll"} <= expected.keys()):
        raise ValueError("Inventário inconsistente.")
    expected[index] = actual["base.json"]
    if (actual.keys() != required | expected.keys()
            or any(actual[name] != info for name, info in expected.items())):
        raise ValueError("Arquivo ausente, extra ou diferente do inventário.")
    return version, actual


def package(source):
    version, hashes = inventory(source)
    target = source.parent / f"Walden-{version}-alpha-windows-x64.zip"
    checksum = target.with_suffix(".zip.sha256")
    if target.exists() or checksum.exists():
        raise FileExistsError("ZIP ou soma já existente. Use uma pasta nova.")

    with TemporaryDirectory(dir=target.parent) as tmp:
        working = Path(tmp) / target.name
        # Explicit entries avoid storing absolute paths, timestamps or local file attributes.
        with ZipFile(working, "x") as archive:
            folder = ZipInfo("Walden/atualizacoes/")
            folder.external_attr = (0o40755 << 16) | 0x10
            archive.writestr(folder, b"")
            for name in sorted(hashes):
                entry = ZipInfo("Walden/" + name)
                entry.compress_type = ZIP_DEFLATED
                with (source/name).open("rb") as data, archive.open(entry, "w") as output:
                    shutil.copyfileobj(data, output, 1024*1024)
        with ZipFile(working, "r") as archive:
            for name, (_, expected) in hashes.items():
                with archive.open("Walden/" + name) as data:
                    if file_digest(data, "sha256").hexdigest() != expected:
                        raise ValueError("A cópia compactada mudou durante a preparação.")
        with working.open("rb") as data:
            digest = file_digest(data, "sha256").hexdigest()
        # Windows rename refuses to replace an existing file.
        working.rename(target)
    with checksum.open("x", encoding="ascii", newline="\n") as output:
        output.write(f"{digest}  {target.name}\n")
    return target


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    print(package(args.directory.absolute()))
