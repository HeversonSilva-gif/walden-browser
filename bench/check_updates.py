"""Test the deployed launcher's IPC and the real Blood schedule on a disposable copy."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

from winjob import Desktop, Job


def status(exe, env, expected):
    completed = subprocess.run([str(exe), "--walden-update"], cwd=exe.parent, env=env,
                               capture_output=True, check=True, timeout=65,
                               creationflags=subprocess.CREATE_NO_WINDOW)
    report = json.loads(completed.stdout)
    print(report["source"], report["kind"], report["detail"], flush=True)
    if report["kind"] != expected:
        raise RuntimeError(f"Esperado {expected}")
    return report


def package_version(root):
    # Only use the number for local paths. The signed native launcher handles
    # authentication of both manifests, their inventory and the archive.
    doc = json.loads((root / "base.json").read_bytes())
    version = json.loads(doc["payload"])["version"]
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError("Número de versão inválido.")
    return version


def upgrade(previous, source):
    old, new = package_version(previous), package_version(source)
    if tuple(map(int, old.split("."))) >= tuple(map(int, new.split("."))):
        raise ValueError("A base do teste deve ser anterior à candidata.")
    package = source.parent / "github-releases" / f"v{new}-alpha"
    with tempfile.TemporaryDirectory() as tmp:
        home = Path(tmp)
        root = home / "Walden"
        # Copy only the previous base. Never launch or modify the original
        # installation, its channel, its state file or the user's profile.
        feed = root / "atualizacoes"
        feed.mkdir(parents=True)
        exe = root / "Walden.exe"
        for name in ("Walden.exe", "base.json"):
            shutil.copyfile(previous / name, root / name)
        shutil.copytree(previous / "versoes" / old, root / "versoes" / old)
        for name in ("walden-windows-x64.json", f"Walden-{new}-windows-x64.tar.gz"):
            shutil.copyfile(package / name, feed / name)
        env = {**os.environ, "LOCALAPPDATA": str(home / "local"),
               "GST_REGISTRY_1_0": str(home / "media-registry.bin")}

        def verify_state(active, *, pending=None, previous=None, failed=None):
            expected = dict(active=active, pending=pending, previous=previous, failed=failed)
            if json.loads((root / "instalacao.json").read_bytes()) != expected:
                raise RuntimeError("Estado da atualização divergente.")

        def launch(version):
            result = subprocess.run([str(exe), "--check-install"], cwd=root, env=env,
                                    capture_output=True, check=True, timeout=140,
                                    creationflags=subprocess.CREATE_NO_WINDOW)
            if f"WALDEN_READY/1 {version}".encode() not in result.stdout.splitlines():
                raise RuntimeError("O programa iniciado não confirmou a versão esperada.")

        launch(old)
        status(exe, env, "ready")
        verify_state(old, pending=new)
        launch(new)
        verify_state(new, previous=old)
        status(exe, env, "current")
        # Simulate losing a file after activation, inside the temporary copy.
        app = root / "versoes" / new / "WaldenApp.exe"
        app.rename(app.with_suffix(".indisponivel"))
        launch(old)
        verify_state(old, failed=new)
        status(exe, env, "recovered")
        verify_state(old, failed=new)
        print(f"Ativação e recuperação confirmadas. {old} → {new} → {old}")


def automatic(exe, env, profile, desktop, first):
    prior = profile.stat().st_mtime_ns if profile.exists() else None
    lock = profile.with_suffix(".lock")
    started = time.monotonic()
    opened = visible = None
    job = Job(desktop, [str(exe)], env)
    try:
        # The launcher can spend several seconds starting a freshly copied
        # binary. The Blood schedule is armed only after Storage::open.
        while True:
            now = time.monotonic()
            if not job.ids():
                raise RuntimeError("O aplicativo encerrou durante o teste.")
            if opened is None and lock.exists():
                opened = now
            if visible is None:
                if opened is not None and job.windows():
                    visible = now
                elif now - started > 55:
                    raise TimeoutError("A janela e o perfil de teste não abriram.")
            # With no navigation or user actions only a successful check saves
            # the test profile. Do not read or decrypt the contents.
            if profile.exists() and profile.stat().st_mtime_ns != prior:
                if not first or opened is None or now - opened < 29:
                    raise RuntimeError("Consulta repetida ou antes do intervalo")
                print(f"Primeira consulta automática {now-opened:.1f} s após abrir o perfil.", flush=True)
                return
            if not first and visible is not None and now - visible >= 35:
                print("A reabertura não repetiu a consulta dentro de 35 segundos.", flush=True)
                return
            if visible is not None and now - visible > 50:
                raise TimeoutError("O teste não confirmou a consulta automática.")
            time.sleep(.1)
    finally:
        if not job.finish():
            raise RuntimeError("A janela do ensaio não encerrou normalmente.")


def check(source, online):
    if not (source/"base.json").is_file() or (source/"instalacao.json").exists():
        raise ValueError("Use uma cópia inicial do portátil, sem atualizações pendentes.")
    with tempfile.TemporaryDirectory() as tmp, Desktop() as desktop:
        home = Path(tmp)
        test = home/"Walden"
        shutil.copytree(source, test, ignore=shutil.ignore_patterns(
            "canal.json","instalacao.lock","atualizacoes","walden-qa"))
        exe = test/"Walden.exe"
        profile = home/"local/Walden/Nevoa/perfil-v1.dat"
        env = {**os.environ, "LOCALAPPDATA": str(home/"local")}
        status(exe, env, "empty")
        feed = test/"atualizacoes"
        feed.mkdir()
        shutil.copyfile(test/"base.json", feed/"walden-windows-x64.json")
        status(exe, env, "current")
        (test/"canal.json").write_text("{}", encoding="utf-8")
        status(exe, env, "error")
        (test/"canal.json").unlink()
        automatic(exe, env, profile, desktop, True)
        automatic(exe, env, profile, desktop, False)
        if online:
            shutil.copyfile(source/"canal.json", test/"canal.json")
            # Read-only API call. No release needs to exist to test this path.
            result = status(exe, env, "empty")
            if not result["source"].startswith("GitHub · "):
                raise RuntimeError("Canal do GitHub não utilizado.")
        # A text document is safe to change even when diagnosing an old
        # launcher. Change a single byte, leaving the original size intact.
        version = package_version(test)
        marker = test / "versoes" / version / "LEIA-ME.txt"
        before = marker.read_bytes()
        if not before:
            raise RuntimeError("Documento de teste vazio.")
        marker.write_bytes(b"?" + before[1:] if before[0] != 63 else b"!" + before[1:])
        refused = subprocess.run([str(exe), "--check-install"], cwd=test, env=env,
                                 capture_output=True, timeout=65,
                                 creationflags=subprocess.CREATE_NO_WINDOW)
        if (refused.returncode != 1 or b"WALDEN_READY/" in refused.stdout
                or b"sem vers" not in refused.stderr):
            raise RuntimeError("O iniciador não confirmou a recusa de um arquivo modificado.")
        print("Abertura recusada após alterar um byte de uma cópia descartável.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--github-empty", action="store_true",
                        help="Consultar o canal oficial quando ainda não houver releases.")
    mode.add_argument("--upgrade-from", type=Path,
                      help="Validar a atualização de um portátil anterior e a recuperação.")
    args = parser.parse_args()
    source = args.source.resolve(strict=True)
    if args.upgrade_from:
        upgrade(args.upgrade_from.resolve(strict=True), source)
    else:
        check(source, args.github_empty)
