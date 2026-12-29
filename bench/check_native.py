"""Run Walden's integration check on a private desktop, including descendants."""
import argparse
from contextlib import nullcontext
import ctypes as c
import json
import os
from pathlib import Path
import re
from statistics import median
import time

from gpu import Gpu
from winjob import (api, checked, close, Desktop, DWORD, HANDLE, Job, k32,
                    open_process, PTR, reserves_mib, SIZE, w, wait)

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


def enough_memory(stress, free, headroom):
    return free >= (1050 if stress else 500) and headroom >= (1550 if stress else 600)


def player_result(args, contents):
    goal = next((25 if arg == "--stress" else int(arg.split("=")[1])
                 for arg in args if arg == "--stress" or arg.startswith("--stress=")), None)
    if goal is None:
        return None
    match = re.search(r"advancing players (\d+)/(\d+), min repaints (\d+)", contents)
    if not match:
        return {"expected": goal, "ok": False}
    moving, opened, repaints = map(int, match.groups())
    return dict(expected=goal, opened=opened, advancing=moving, minimum_repaints=repaints,
                ok=moving == opened == goal and repaints > 0)


def steady_window(history, marker_time, hold, cores):
    # The app writes memory.txt three seconds after opening all the players.
    # Omit the final second to avoid counting screenshot capture and exit.
    if marker_time is None or not cores:
        return None
    rows = [row for row in history if marker_time <= row["seconds"] < marker_time + hold - 4]
    if len(rows) < 2:
        return None
    elapsed = rows[-1]["seconds"] - rows[0]["seconds"]
    used = rows[-1]["cpu_time"] - rows[0]["cpu_time"]
    if elapsed < 1 or used < 0 or used > cores * elapsed:
        return None
    result = dict(seconds=round(elapsed, 2), cpu_pct=round(100 * used / (cores * elapsed), 2),
                  private_ws_mib=round(median(r["private_ws"] for r in rows), 2),
                  private_commit_mib=round(median(r["private_commit"] for r in rows), 2))
    # Compare equal time windows only while the group size stays constant.
    # A shared mapping may be counted by several processes. These variations
    # diagnose resource lifetime and must never be added to resident memory.
    if (elapsed >= 2 and rows[0].get("processes")
            and all(r.get("processes") == rows[0]["processes"] for r in rows)):
        first = [r for r in rows if r["seconds"] < rows[0]["seconds"] + 1]
        last = [r for r in rows if r["seconds"] > rows[-1]["seconds"] - 1]
        for key, field in (("shared_commit_sum", "shared_sum_delta_mib"),
                           ("handles", "handle_delta")):
            if all(key in r for r in first + last):
                result[field] = round(median(r[key] for r in last) -
                                      median(r[key] for r in first), 2)
    return result


def sample_playback(gpu, job, elapsed, hold, previous):
    """Keep the slow PDH setup outside the job and sample only steady playback."""
    if not 0 <= elapsed < hold - 4:
        return previous
    if previous is None:
        gpu.begin_interval()
    elif elapsed - previous >= .5:
        gpu.sample(job.ids())
    else:
        return previous
    return elapsed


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
    stress = any(arg == "--stress" or arg.startswith("--stress=") for arg in args)
    hold = next((int(s.split("=")[1]) for s in args if s.startswith("--hold=")), 6)
    emergency = False
    history = []
    marker_time = None
    previous_gpu = None
    with (Desktop() as desktop, log_path.open("wb") as log,
          (Gpu() if stress else nullcontext()) as gpu):
        started = time.monotonic()
        job = Job(desktop, [str(exe), *args], env, log)
        try:
            while wait(job.process.proc, 50 if stress else 180) == 258:  # WAIT_TIMEOUT
                if time.monotonic() - started > timeout:
                    raise TimeoutError("Walden excedeu o tempo do teste.")
                free, headroom, limit = reserves_mib()
                if not enough_memory(stress, free, headroom):
                    emergency = True
                    raise RuntimeError(f"Margem insuficiente. RAM livre {free} MiB, "
                                       f"comprometimento disponível {headroom} MiB.")
                for pid in job.ids():
                    if not restricted(observed.get(pid)):
                        observed[pid] = policies(pid)
                if job.ids():
                    try:
                        reading = job.memory(details=stress)
                        if stress:
                            history.append(dict(seconds=round(time.monotonic() - started, 3),
                                                cpu_time=round(job.cpu(), 4),
                                                free_mib=free, headroom_mib=headroom, limit_mib=limit,
                                                **{k: round(v, 2) for k, v in reading.items()}))
                        if not panel and marker.is_file():
                            values = marker.read_text().split()
                            if len(values) == 2:
                                count, usage = map(int, values)
                                marker_time = time.monotonic() - started
                                panel = dict(panel_mib=usage, panel_processes=count,
                                             job_mib=round(reading["private_ws"], 2),
                                             job_processes=reading["processes"])
                        for k, value in reading.items():
                            maximum[k] = max(maximum.get(k, 0), round(value, 2))
                        if stress and marker_time is not None:
                            elapsed = time.monotonic() - started - marker_time
                            previous_gpu = sample_playback(gpu, job, elapsed, hold, previous_gpu)
                    except RuntimeError:
                        if job.ids():
                            raise
            code = DWORD()
            checked(exit_code(job.process.proc, c.byref(code)))
        finally:
            graceful = job.finish(emergency=emergency)
            if history:
                (output / "memory.jsonl").write_text(
                    "".join(json.dumps(entry) + "\n" for entry in history), encoding="utf-8")
    # A content process can panic on shutdown without affecting the launcher's
    # exit code. Read the complete redirected log, including early closures.
    contents = log_path.read_text(encoding="utf-8", errors="replace")
    panic = any(marker in contents for marker in ("panicked at ", "fatal runtime error:"))
    summary = dict(exit=code.value, graceful=graceful, panic=panic, peak=maximum, comparison=panel,
                   restricted=sum(bool(restricted(x)) for x in observed.values()),
                   seconds=round(time.monotonic() - started, 2))
    if stress:
        summary["players"] = player_result(args, contents)
        summary["steady"] = steady_window(history, marker_time, hold, os.cpu_count())
        summary["gpu"] = gpu.stats()
    (output / "check.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    print(contents[-1500:])
    print(summary)
    if (code.value or panic or not graceful or ("--check" in args and not summary["restricted"])
            or (stress and not summary["players"]["ok"])):
        raise RuntimeError("Falha no ensaio. Consulte check.log e check.json.")
    return summary


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("exe", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--timeout", type=int, default=120)
    p.add_argument("--install", action="store_true")
    p.add_argument("--stress", type=int, nargs="?", const=25, metavar="N", choices=range(1, 26),
                   help="1 a 25 janelas de vídeo. Sem número testa 25.")
    p.add_argument("--hold", type=int, choices=range(6, 181), metavar="SECONDS",
                   help="Observar as janelas por 6 a 180 segundos.")
    p.add_argument("--network", action="store_true")
    a = p.parse_args()
    if a.install and a.stress:
        p.error("--install e --stress são testes distintos")
    flags = ["--check-install" if a.install else "--check"]
    if a.stress:
        flags.append("--stress" if a.stress == 25 else f"--stress={a.stress}")
    if a.hold:
        if not a.stress:
            p.error("--hold requer --stress")
        flags.append(f"--hold={a.hold}")
    if a.network:
        flags.append("--network")
    check(a.exe, a.output, flags, a.timeout)
