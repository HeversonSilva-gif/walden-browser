"""Check staged blobs or distribution files locally. Never print matched contents."""
import argparse
from hashlib import sha256
import os
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
PRIVATE = {".p8", ".dpapi", ".der", ".pem", ".pfx", ".p12", ".key", ".token",
           ".dmp", ".pdb", ".dat", ".sqlite", ".sqlite3", ".db", ".bak", ".log",
           ".kdbx", ".jks", ".ppk", ".ovpn"}
SOURCE_PRIVATE = {"id_ed25519", "id_rsa", ".npmrc", ".netrc", "_netrc", "credentials",
                  "credentials.json", "cookies", "login data", "canal.json",
                  "instalacao.json", "instalacao.lock", "perfil-v1.lock"}
LOCAL = {".git", ".tools", "target", "dist", "walden-qa", ".vscode", ".idea",
         "__pycache__", "node_modules"}
SIGNATURES = [
    rb"-----BEGIN (?:RSA |OPENSSH |EC |DSA |ENCRYPTED )?PRIVATE KEY-----",
    rb"(?:github_pat_|gh[pousr]_|xox[baprs]-|sk-(?:proj|svcacct|admin|ant|or-v1)-)[A-Za-z0-9_-]{24,}",
    # Packed CSS properties (mask-image) and locale tables (sk-SK) also
    # contain "sk-". A generic token must start at a word boundary. Known
    # provider prefixes above remain detectable even in concatenated strings.
    rb"(?<![A-Za-z0-9])sk-[A-Za-z0-9_-]{24,}",
    rb"AKIA[A-Z0-9]{16}",
]
TOKENS = re.compile(b"|".join(SIGNATURES))
# GIO's TLS parser contains a NUL-terminated PEM header constant. The only
# reviewed binary is the byte-for-byte DLL extracted from the pinned 1.28.10
# MSVC installer. A file name alone never exempts a different build.
GIO_12810 = "c36c06991c920c5a1a2a9ac439c6960af9215032fb0dedc1c4df9750f9fd0d71"


def indicators():
    names = {str(ROOT), os.environ.get("USERPROFILE", ""), str(Path.home())}
    labels = {text.replace("\\", sep) for text in names if len(text)>4
              for sep in ("\\", "/", "\\\\", "\\/")}
    computer = os.environ.get("COMPUTERNAME", "")
    if len(computer) > 6:
        labels.add(computer)
    return {s.encode(encoding).lower() for s in labels for encoding in ("utf-8","utf-16le")}


def inspect(name, chunks, markers, source=False):
    path = PurePosixPath(name)
    if (path.suffix.lower() in PRIVATE or path.name.casefold().startswith(".env")
            or set(part.casefold() for part in path.parts) & LOCAL
            or (source and path.name.casefold() in SOURCE_PRIVATE)
            or (source and path.suffix.lower() in {".dll", ".exe", ".zip", ".gz"})):
        return "arquivo local ou sensível"
    if any(token in name.encode().lower() for token in markers):
        return "identificação local no nome"
    overlap = max(1024, max(map(len, markers), default=0))
    tail = b""
    gio = sha256() if not source and path.name == "gio-2.0-0.dll" else None
    parser_header = False
    for chunk in chunks:
        if gio is not None:
            gio.update(chunk)
        block = tail + chunk
        match = TOKENS.search(block)
        if match:
            if gio is None or not match[0].startswith(b"-----BEGIN "):
                return "possível segredo"
            parser_header = True
        lower = block.lower()
        if any(token in lower for token in markers):
            return "caminho ou identificação local"
        tail = block[-overlap:]
    if parser_header and gio.hexdigest() != GIO_12810:
        return "possível segredo"
    return None


def index():
    # Read the index, including partial changes, without relying on the working copy.
    entries = subprocess.check_output(
        ["git","ls-files","--stage","-z"], cwd=ROOT).decode().rstrip("\0").split("\0")
    if not entries or not entries[0]:
        raise ValueError("Índice vazio")
    with subprocess.Popen(["git", "cat-file", "--batch"], cwd=ROOT,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as p:
        for item in entries:
            meta, name = item.split("\t",1)
            mode, oid, stage = meta.split()
            if stage != "0" or mode not in ("100644", "100755"):
                raise ValueError("O índice contém links, submódulos ou conflitos")
            p.stdin.write(oid.encode() + b"\n")
            p.stdin.flush()
            sha, kind, size = p.stdout.readline().split()
            if sha.decode() != oid or kind != b"blob" or int(size)>64*1024*1024:
                raise ValueError("Objeto inválido ou grande demais")
            data = p.stdout.read(int(size))
            if len(data)!=int(size) or p.stdout.read(1)!=b"\n":
                raise ValueError("Falha ao ler um arquivo do índice")
            yield name, [data]
        p.stdin.close()
        if p.wait():
            raise RuntimeError("Falha ao inspecionar o Git")


def files(paths):
    for base in paths:
        if not base.exists() or base.is_symlink() or base.is_junction():
            raise ValueError("Pasta ou arquivo indisponível")
        for path in base.rglob("*") if base.is_dir() else [base]:
            if path.is_symlink() or path.is_junction():
                raise ValueError("Link não permitido no pacote")
            if path.is_file():
                name = path.relative_to(base).as_posix() if base.is_dir() else path.name
                with path.open("rb") as data:
                    yield name, iter(lambda: data.read(1024*1024), b"")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--indice", action="store_true", help="Inspecionar o índice do Git")
    parser.add_argument("paths", type=Path, nargs="*")
    args=parser.parse_args()
    if args.indice == bool(args.paths):
        parser.error("Informe --indice ou uma lista de arquivos e pastas.")
    markers = indicators()
    problems = count = 0
    for name, chunks in index() if args.indice else files(args.paths):
        reason = inspect(name, chunks, markers, args.indice)
        count += 1
        if reason:
            problems += 1
            print(f"{name} · {reason}")
    print(f"{count} arquivos conferidos, {problems} alertas.")
    return int(problems > 0 or count == 0)


if __name__ == "__main__":
    sys.exit(main())
