"""Run Walden's integration check on a private desktop, including descendants."""
import argparse
import ctypes as c
import json
import os
from pathlib import Path
import time

from winjob import (api, checked, close, commit_headroom_mib, Desktop, DWORD, free_mib, HANDLE, Job, k32,
                    open_process, PTR, SIZE, w, wait)

mitigation = api(k32, "GetProcessMitigationPolicy", w.BOOL, HANDLE, c.c_int, PTR, SIZE)
exit_code = api(k32, "GetExitCodeProcess", w.BOOL, HANDLE, c.POINTER(DWORD))


def policies(pid):
    handle = open_process(0x400, False, pid)
    if not handle:
        return None
    try:
        result = {}
        for name, policy in (("child", 13), ("extension", 6), ("image", 10)):
            value = DWORD()
            if not mitigation(handle, policy, c.byref(value), c.sizeof(value)):
                return None
            result[name] = value.value
        return result
    finally:
        close(handle)


def restricted(flags):
    return flags and flags["child"] & 1 and flags["extension"] & 1 and flags["image"] & 3 == 3


def check(exe, output, args, timeout):
    exe, output = exe.resolve(strict=True), output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    profile = output / "perfil"
    profile.mkdir()
    env = {**os.environ, "LOCALAPPDATA": str(profile), "WALDEN_QA_DIR": str(output),
           "GST_REGISTRY_1_0": str(profile / "media-registry.bin"), "RUST_BACKTRACE": "1"}
    log_path = output / "check.log"
    maximum = {}
    panel = {}
    marker = output / "memory.txt"
    observed = {}
    started = time.monotonic()
    with Desktop() as desktop, log_path.open("wb") as log:
        job = Job(desktop, [str(exe), *args], env, log)
        try:
            while wait(job.process.proc, 180) == 258:  # WAIT_TIMEOUT
                if time.monotonic() - started > timeout:
                    raise TimeoutError("Walden excedeu o tempo do teste.")
                if free_mib() < 500 or commit_headroom_mib() < 600:
                    raise RuntimeError("Pouca memoria livre para o ensaio")
                for pid in job.ids():
                    if not restricted(observed.get(pid)):
                        observed[pid] = policies(pid)
                if job.ids():
                    try:
                        reading = job.memory()
                        if not panel and marker.is_file():
                            values=marker.read_text().split()
                            if len(values)==2:
                                count, usage=map(int,values)
                                panel=dict(panel_mib=usage, panel_processes=count,
                                           job_mib=round(reading["private_ws"], 2),
                                           job_processes=reading["processes"])
                        for k, value in reading.items():
                            maximum[k] = max(maximum.get(k, 0), round(value, 2))
                    except RuntimeError:
                        if job.ids():
                            raise
            code = DWORD()
            checked(exit_code(job.process.proc, c.byref(code)))
        finally:
            graceful = job.finish()
    summary = dict(exit=code.value, graceful=graceful, peak=maximum, comparison=panel,
                   restricted=sum(bool(restricted(x)) for x in observed.values()),
                   seconds=round(time.monotonic() - started, 2))
    (output / "check.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    print(log_path.read_text(encoding="utf-8", errors="replace")[-1500:])
    print(summary)
    if code.value or not graceful or ("--check" in args and not summary["restricted"]):
        raise RuntimeError("Falha no ensaio. Consulte check.log e check.json.")
    return summary


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("exe", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--timeout", type=int, default=120)
    p.add_argument("--install", action="store_true")
    p.add_argument("--stress", action="store_true")
    p.add_argument("--network", action="store_true")
    a = p.parse_args()
    flags = ["--check-install" if a.install else "--check"]
    if a.stress:
        flags.append("--stress")
    if a.network:
        flags.append("--network")
    check(a.exe, a.output, flags, a.timeout)
