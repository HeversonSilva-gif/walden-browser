"""Windows regression test for retained XMLHttpRequest objects and cancellation."""
import argparse
import json
import os
from pathlib import Path
from statistics import median
import tempfile
import time

from diagnostics import until
from fixtures import Lab
from winjob import Desktop, Job, reserves_mib

COUNT = 128
PHASES = ("reuse", "retained", "cancelled", "reopened")
# Allow incidental runtime changes, but not one handle per completed request.
MAX_GROWTH = COUNT // 4
PAGE = r"""<!doctype html><meta charset="utf-8"><title>Requisições locais</title>
<script>
"use strict";
const stages = @STAGES@, count = @COUNT@, root = "@BASE@";
const held = window.retained = [], shared = new XMLHttpRequest();
function report(phase, n) {
    const marker = new XMLHttpRequest();
    marker.open("POST", root + "/data/task/1");
    marker.send(JSON.stringify({phase, n}));
}
function next() {
    const phase = stages.shift();
    if (!phase) return;
    let n = 0;
    function ask() {
        if (n === count) {
            // Keep every result reachable, independently of the GC schedule.
            if (!held.every((x, i) => i < count ?
                x.readyState === 4 && x.status === 200 && x.responseText === "ok" :
                x.readyState === 0 && x.status === 0))
                return report("lost", n);
            report(phase, n);
            setTimeout(next, 2600);
            return;
        }
        const cancel = phase === "cancelled";
        const x = cancel || phase === "retained" ? new XMLHttpRequest() : shared;
        if (x !== shared) held.push(x);
        let event;
        x.onload = () => event = "load";
        x.onabort = () => event = "abort";
        x.onloadend = () => {
            if (cancel ? event !== "abort" || x.status !== 0 :
                event !== "load" || x.status !== 200 || x.responseText !== "ok")
                return report("unexpected", n);
            n++;
            setTimeout(ask, 0);
        };
        if (phase === "reopened") {
            x.open("GET", root + "/old");
            x.send();
        }
        x.open("GET", root + "/ok");
        x.send();
        if (cancel) x.abort();
    }
    ask();
}
window.onload = () => {
    report("ready", 0);
    setTimeout(next, 6200);
};
</script>"""


def measure(job, events):
    readings = []
    members = None
    for index, stage in enumerate(("ready", *PHASES)):
        until(job, lambda: len(events) > index)
        at, kind, page, record = events[index]
        if (kind != "task" or page != 1 or
                record != {"phase": stage, "n": COUNT if index else 0}):
            raise RuntimeError(f"Resposta incorreta na etapa {stage}")
        time.sleep(.9 if index else 4)
        if members is None:
            # The portable launcher may have exited during startup.
            members = job.ids()
        values = []
        for _ in range(5):
            ram, commit, _ = reserves_mib()
            if ram < 1300 or commit < 1800:
                raise RuntimeError("Pouca memória disponível")
            values.append(job.memory(details=True)["handles"])
            time.sleep(.1)
        if (time.perf_counter() - at >= (2.6 if index else 6.2) or
                len(events) != index + 1 or job.ids() != members):
            raise RuntimeError("Intervalos sobrepostos ou processos alterados")
        readings.append(median(values))
    return {stage: end - start
            for stage, start, end in zip(PHASES, readings[:-1], readings[1:], strict=True)}


def run(exe):
    if (exe.parent/"canal.json").exists():
        raise ValueError("Use uma cópia de teste sem canal de atualização")
    with Desktop() as desktop, Lab() as lab, tempfile.TemporaryDirectory() as home:
        urls = lab.prepare("single")
        html = (PAGE.replace("@STAGES@", json.dumps(PHASES))
                .replace("@COUNT@", str(COUNT)).replace("@BASE@", lab.work["base"]))
        lab.work["pages"] = {"page1": html.encode(), "ok": b"ok", "old": b"old"}
        env = {**os.environ, "LOCALAPPDATA": home, "GST_REGISTRY_1_0": str(Path(home)/"gst.bin")}
        env.pop("WALDEN_QA_DIR", None)
        job = Job(desktop, [str(exe), *urls], env)
        try:
            events = lab.work["events"]
            until(job, lambda: events and len(job.windows()) == 1)
            delta = measure(job, events)
        finally:
            graceful = job.finish()
            lab.work = None
    return {"count": COUNT, "handle_delta": delta, "graceful": graceful}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    result = run(parser.parse_args().exe.resolve(strict=True))
    print(json.dumps(result))
    if any(delta > MAX_GROWTH for delta in result["handle_delta"].values()):
        raise SystemExit("O grupo reteve recursos de requisições finalizadas.")
    if not result["graceful"]:
        raise SystemExit("O navegador não encerrou normalmente.")
