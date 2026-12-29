"""Regression check for rendering work retained by four hidden Walden tabs."""
import argparse
import json
import os
from pathlib import Path
from statistics import median
import tempfile
import time

from diagnostics import CLOCK, prepare, resources, until
from fixtures import Lab
from winjob import Desktop, Job, reserves_mib

# This limit only applies to our five fixed local pages, not to arbitrary sites.
LIMIT = 0.65
HANDLE_LIMIT = 4


def growth(samples):
    """Compare three seconds at each end, discounting isolated allocation spikes."""
    if len(samples) < 24:
        raise ValueError("Amostras insuficientes")

    def delta(key):
        return median(row[key] for row in samples[-6:]) - median(row[key] for row in samples[:6])

    seconds = delta("t")
    if seconds < 20:
        raise ValueError("Intervalo insuficiente")
    ram, commit = delta("private_ws"), delta("private_commit")
    return {
        "interval_s": round(seconds, 2),
        "ram_delta_mib": round(ram, 2),
        "commit_delta_mib": round(commit, 2),
        "ram_mib_s": round(ram/seconds, 3),
        "commit_mib_s": round(commit/seconds, 3),
        "growing": min(ram, commit) > LIMIT * seconds,
    }


def handle_growth(samples):
    """Let startup handles settle before checking the fixed 60 s workload."""
    rows = [row for row in samples if row["t"] >= 30]
    if len(rows) < 12 or rows[-1]["t"] - rows[0]["t"] < 24:
        return {}
    if not all("handles" in row for row in rows):
        raise ValueError("Falta a contagem de identificadores")
    first, last = rows[:6], rows[-6:]
    seconds = median(r["t"] for r in last) - median(r["t"] for r in first)
    delta = median(r["handles"] for r in last) - median(r["handles"] for r in first)
    return {
        "handle_delta": delta,
        "handle_interval_s": round(seconds, 2),
        "handles_s": round(delta/seconds, 3),
        "retaining_handles": delta > HANDLE_LIMIT * seconds,
    }


def activity(before, after):
    if set(before) != set(range(1, 6)) or set(before) != set(after):
        raise ValueError("Faltam páginas")
    states = [before[i]["state"] for i in sorted(before)]
    if states.count("visible") != 1 or states.count("hidden") != 4:
        raise ValueError("A visibilidade das cinco abas está incorreta")
    ticks, frames = [], []
    for i in sorted(before):
        start, end = before[i], after[i]
        tick = end["ticks"] - start["ticks"]
        frame = end["frames"] - start["frames"]
        visible = start["state"] == "visible"
        if (tick <= 0 or start["state"] != end["state"] or
                (frame <= 0 if visible else frame != 0)):
            raise ValueError("A atividade de uma página mudou ou parou")
        ticks.append(tick)
        frames.append(frame)
    return {"ticks": ticks, "frames": frames}


def run(exe, seconds):
    if (exe.parent/"canal.json").exists():
        raise ValueError("Use uma cópia de teste sem canal de atualização")
    with Desktop() as desktop, Lab() as lab, tempfile.TemporaryDirectory() as home:
        urls = prepare(lab, "active")
        events = lab.work["events"]

        def latest():
            return {n: row for _, kind, n, row in list(events) if kind == "clock"}

        env = {**os.environ, "LOCALAPPDATA": home, "GST_REGISTRY_1_0": str(Path(home)/"gst.bin")}
        env.pop("WALDEN_QA_DIR", None)
        job = Job(desktop, [str(exe), *urls], env)
        emergency = False
        try:
            until(job, lambda: len(latest()) == 5 and len(job.windows()) == 1)
            job.resize()
            time.sleep(7)
            before = latest()
            start, cpu = CLOCK(), job.cpu()
            samples = []
            while CLOCK()-start < seconds:
                free, commit, _ = reserves_mib()
                metrics = job.memory(details=True)
                if (free < 1300 or commit < 1800 or metrics["private_ws"] > 1400 or
                        metrics["private_commit"] > 2350):
                    emergency = True
                    raise RuntimeError("Margem de memória insuficiente para continuar o ensaio")
                samples.append({"t": CLOCK()-start, **metrics})
                time.sleep(.5)
            usage = resources(CLOCK()-start, job.cpu()-cpu, samples)
            result = {**usage, **growth(samples), **handle_growth(samples),
                      **activity(before, latest())}
        finally:
            graceful = job.finish(emergency=emergency)
            lab.work = None
        return {**result, "graceful": graceful}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("--seconds", type=int, default=60)
    opt = parser.parse_args()
    if not 30 <= opt.seconds <= 600:
        parser.error("Use entre 30 e 600 segundos")
    result = run(opt.exe.resolve(strict=True), opt.seconds)
    print(json.dumps(result))
    if result["growing"]:
        raise SystemExit("Falha. RAM e memória comprometida cresceram acima de 0,65 MiB/s.")
    if result.get("retaining_handles"):
        raise SystemExit("Falha. O grupo acumulou mais de quatro identificadores por segundo.")
    if not result["graceful"]:
        raise SystemExit("O navegador não encerrou normalmente.")
