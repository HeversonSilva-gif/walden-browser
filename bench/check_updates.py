"""Test the deployed launcher's IPC and the real Blood schedule on a disposable copy."""
import argparse
import json
import os
from pathlib import Path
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


def automatic(exe, env, profile, desktop, first):
    job = Job(desktop, [str(exe)], env)
    prior = profile.stat().st_mtime_ns if profile.exists() else None
    start = time.monotonic()
    try:
        # A normal window with no user actions saves only when the check
        # completed. Never read the actual profile or decrypt a user record.
        while time.monotonic() - start < 42:
            if not job.ids():
                raise RuntimeError("O aplicativo encerrou durante o teste.")
            if profile.exists() and profile.stat().st_mtime_ns != prior:
                elapsed = time.monotonic()-start
                if not first or elapsed < 29:
                    raise RuntimeError("Consulta repetida ou antes do intervalo")
                print(f"Primeira consulta automática em {elapsed:.1f} segundos.", flush=True)
                return
            if not first and time.monotonic()-start >= 35:
                print("A reabertura não repetiu a consulta dentro de 35 segundos.", flush=True)
                return
            time.sleep(.1)
        raise TimeoutError("O teste não confirmou a consulta automática.")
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


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--github-empty", action="store_true",
                        help="Consultar o canal oficial quando ainda não houver releases.")
    args=parser.parse_args()
    check(args.source.resolve(strict=True), args.github_empty)
