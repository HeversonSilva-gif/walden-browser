"""Repeat comparable native browser workloads, one isolated Windows process tree at a time."""
import argparse
import datetime as dt
import json
import os
from pathlib import Path
from statistics import median
import sys
import time

from config import BROWSERS, check_visibility, settings, workdir
from fixtures import Lab
from winjob import Desktop, Job, commit_headroom_mib, free_mib, session_display, system_cpu

CLOCK=time.perf_counter
NCPU=os.cpu_count() or 1
SCENARIOS=("single","five","video")
# Cenários de carga extra, aceitos apenas quando pedidos em --scenarios. O
# padrão da bateria permanece 1 aba, 5 abas e vídeo. Cinquenta abas segue a
# mesma mecânica e fica opcional: a máquina decide pelos limiares de memória.
EXTRA_SCENARIOS=("twenty","fifty")


def startup_sample(job, origin):
    t0, system0 = origin
    used = job.cpu()
    total = system_cpu() - system0
    elapsed = CLOCK() - t0
    capacity = NCPU * elapsed
    return {
        "elapsed_ms": round(elapsed * 1000, 2),
        "cpu_ms": round(used * 1000, 2),
        "other": round(100 * max(0, total - used) / capacity, 3),
        "free": free_mib(),
    }


def fetch_metrics(lab, job, kind, timeout, origin=None):
    target=len(lab.work["pages"])
    seen={}
    task=None
    clips=[]
    pos=0
    at_load=None
    end=job.started+timeout
    def consume():
        nonlocal pos,task
        records=lab.work["events"]
        while pos<len(records):
            at,key,index,obj=records[pos]
            pos+=1
            if key=="load":
                if obj["layout"]<=0:
                    raise RuntimeError("layout inválido")
                seen.setdefault(index,(at,obj))
            elif key=="clock":
                clips.append((at,obj))
            elif key=="task":
                task=obj
            elif key=="error":
                raise RuntimeError(f"erro de página {obj.get('cause')}")
    while CLOCK()<end:
        consume()
        if len(seen)==target:
            if origin and not at_load:
                at_load=startup_sample(job,origin)
            if kind not in ("single","video") or (kind=="single" and task) or (
                kind=="video" and clips and clips[-1][1]["seconds"]>.1):
                break
        if not job.ids():
            raise RuntimeError(f"processo saiu, {len(seen)}/{target} páginas")
        time.sleep(.005 if origin else .05)
    else:
        raise RuntimeError(f"limite de tempo, {len(seen)}/{target} páginas, JS {bool(task)}, vídeo {len(clips)}")
    if origin:
        at_end=startup_sample(job,origin) if kind=="single" else at_load
    if task and (task["items"]!=192 or task["height"]!=128320 or task["ms"]<=0 or task["signature"]!=4838):
        raise RuntimeError("tarefa DOM incompleta")
    result={
        "load_ms":round(1000*(max(t for t,_ in seen.values())-job.started),2),
        "first_ms":round(1000*(min(t for t,_ in seen.values())-job.started),2),
        "docs":[obj for _,(_,obj) in sorted(seen.items())],"task":task,
    }
    # The width of the fixture is fixed. Standardize outer windows for idle sampling.
    job.resize()
    time.sleep(2.8)
    result["windows"]=[(w,h) for _,w,h in job.windows() if w>=850 and h>=480]
    if len(result["windows"])!=1:
        raise RuntimeError("número de janelas principais diferente de um")
    if result["windows"][0]!=(1240,800) or any(d["layout"]!=5664 or d["scale"]!=1 for d in result["docs"]):
        raise RuntimeError("tamanho da janela, escala ou layout diferente do esperado")
    if origin:
        # The two snapshots cover launch until load, and launch until the JS task.
        # Both precede resizing and stabilization. A five-tab trial has no JS task.
        result.update(at_load=at_load,at_end=at_end,
                      other_cpu=max(at_load["other"],at_end["other"]),
                      min_free=min(at_load["free"],at_end["free"]))
        return result
    consume()
    first_video=clips[-1] if clips else None
    system0,job0,t0=system_cpu(),job.cpu(),CLOCK()
    readings=[]
    free=[]
    for n in range(11):
        time.sleep(max(0,t0+.5*n-CLOCK()))
        readings.append(job.memory())
        free.append(free_mib())
        if free[-1] < 450 or commit_headroom_mib() < 600:
            raise RuntimeError("pouca memória livre")
    t1,job1,system1=CLOCK(),job.cpu(),system_cpu()
    consume()
    if sum(w>=850 and h>=480 for _,w,h in job.windows())!=1:
        raise RuntimeError("a janela principal mudou durante a amostra")
    if kind=="video":
        at1,latest=clips[-1]
        at0,previous=first_video
        played=latest["seconds"]-previous["seconds"]
        if played<0:
            played+=12
        result["video"]={"delta":round(played,3),"elapsed":round(at1-at0,3),
                         "width":latest["w"],"height":latest["h"],"reports":len(clips)}
        if (latest["paused"] or latest["w"]!=800 or latest["h"]!=450 or
                played<3.0 or at1-at0<3.0 or abs(played-(at1-at0))>1.25):
            raise RuntimeError(f"vídeo não avançou normalmente {result['video']}")
    for key in readings[0]:
        result[key]=round(median(r[key] for r in readings),2)
    cpu=100*(job1-job0)/((t1-t0)*NCPU)
    system=100*(system1-system0)/((t1-t0)*NCPU)
    result.update(cpu=round(cpu,3),other_cpu=round(max(0,system-cpu),3),
                  sample_s=round(t1-t0,3),min_free=min(free),
                  samples_mib=[round(r["private_ws"],2) for r in readings])
    return result


def run(lab,desktop,folder,browser,kind,trial,timeout,startup=False,cold=False):
    row={"browser":browser,"scenario":kind,"round":trial,"date":dt.datetime.now().astimezone().isoformat(timespec="seconds")}
    if startup:
        row["startup"]=True
    if cold:
        row["cold"]=True
    urls=lab.prepare(kind)
    argv,env=settings(browser,folder,urls,cold=cold)
    if free_mib() < 1250 or commit_headroom_mib() < 1500:
        # Staging a new profile may take a while. Never launch a fresh process
        # tree under memory pressure just because the earlier check passed.
        baseline()
    origin=(CLOCK(),system_cpu()) if startup else None
    job=Job(desktop,argv,env)
    try:
        row.update(fetch_metrics(lab,job,kind,timeout,origin))
        row["ok"]=True
    except Exception as error:
        row.update(ok=False,error=str(error),last_windows=[(w,h) for _,w,h in job.windows()])
    finally:
        row["auxiliary"]=[(w,h) for _,w,h in job.windows() if w<850 or h<480]
        row["graceful"]=job.finish()
        lab.work=None
    return row


def schedule(browsers,kinds,rounds,first):
    # Each browser occupies each ordinal position once per block of five.
    for i in range(first,first+rounds):
        for j in range(len(kinds)):
            kind=kinds[(j+i-1)%len(kinds)]
            start=(i-1+2*kinds.index(kind))%len(browsers)
            yield from ((i,kind,b) for b in browsers[start:]+browsers[:start])


def baseline(display=None):
    # Use the same gate for all browsers. No decision depends on a browser's time or RAM.
    quiet=[]
    interrupted=None
    for _ in range(900):
        if display is not None:
            epoch = display.wait_until_on()
            if interrupted != epoch:
                quiet.clear()
            interrupted = epoch
        before,t=system_cpu(),CLOCK()
        time.sleep(1)
        load=100*(system_cpu()-before)/((CLOCK()-t)*NCPU)
        if display is not None and (not display.on.is_set() or interrupted != display.interruptions):
            quiet.clear()
            continue
        if load <= 25 and free_mib() >= 1500 and commit_headroom_mib() >= 2000:
            quiet.append(load)
            if len(quiet)==2:
                return round(max(quiet),2)
        else:
            quiet.clear()
    raise RuntimeError("Carga de fundo ou pressão de memória por 15 min. Use --resume com as rodadas gravadas.")


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--session",required=True)
    p.add_argument("--out",required=True,type=Path)
    p.add_argument("--browsers",nargs="+",choices=BROWSERS,default=list(BROWSERS))
    p.add_argument("--scenarios",nargs="+",choices=SCENARIOS+EXTRA_SCENARIOS)
    p.add_argument("--startup",action="store_true",help="Confirmação de velocidade com controle de CPU na abertura.")
    p.add_argument("--cold",action="store_true",
                   help="Recria o perfil antes de cada tentativa (partida a frio); série separada da aquecida.")
    p.add_argument("--rounds",type=int,default=1)
    p.add_argument("--start",type=int,default=1)
    p.add_argument("--timeout",type=int,default=32)
    p.add_argument("--wait-display", action="store_true",
                   help="Aguarda a tela ligada e descarta tentativas interrompidas pela tela.")
    p.add_argument("--resume",type=Path,nargs="*",default=[])
    args=p.parse_args()
    if not args.scenarios:
        args.scenarios=list(SCENARIOS[:2] if args.startup else SCENARIOS)
    if args.startup and set(args.scenarios)-{"single","five"}:
        p.error("A confirmação de abertura aceita apenas single e five.")
    accepted=set()
    for log in args.resume:
        for line in log.read_text(encoding="utf-8").splitlines():
            row=json.loads(line)
            if bool(row.get("startup"))!=args.startup:
                p.error("O arquivo informado em --resume pertence a outro tipo de ensaio.")
            if bool(row.get("cold"))!=args.cold:
                p.error("O arquivo informado em --resume pertence a outra série (fria ou aquecida).")
            if check_visibility(row)["accepted"]:
                accepted.add((row["round"],row["scenario"],row["browser"]))
    folder=workdir(args.session)
    args.out.parent.mkdir(exist_ok=True,parents=True)
    errors=0
    with (session_display(args.wait_display) as display, Desktop() as desktop,
          Lab() as lab, args.out.open("x",encoding="utf-8") as log):
        for i,kind,browser in schedule(args.browsers,args.scenarios,args.rounds,args.start):
            if (i,kind,browser) in accepted:
                continue
            for attempt in range(1,4):
                idle=baseline(display)
                if display is not None:
                    before = display.interruptions
                print(f"{i}.{attempt} {kind} {browser}",end=" ",flush=True)
                row=run(lab,desktop,folder,browser,kind,i,args.timeout,args.startup,args.cold)
                if display is not None:
                    row["display_interrupted"] = before != display.interruptions or not display.on.is_set()
                row.update(attempt=attempt,baseline_cpu=idle)
                row["accepted"]=row["ok"] and row["other_cpu"]<=(25 if args.startup else 35) and row["min_free"]>=1000
                row=check_visibility(row)
                log.write(json.dumps(row,ensure_ascii=False)+"\n")
                log.flush()
                if row.get("visibility_rejected"):
                    print(row["error"],flush=True)
                elif row["ok"] and args.startup:
                    print(f'{row["load_ms"]:.0f} ms, outras tarefas até carga {row["at_load"]["other"]:.1f}%, até fim {row["at_end"]["other"]:.1f}%, aceita {row["accepted"]}',flush=True)
                elif row["ok"]:
                    print(f'{row["load_ms"]:.0f} ms, {row["private_ws"]:.0f} MiB, CPU {row["cpu"]:.2f}%, outras tarefas {row["other_cpu"]:.1f}%, aceita {row["accepted"]}',flush=True)
                else:
                    print(row["error"],row["last_windows"],flush=True)
                if row["accepted"]:
                    break
            else:
                errors+=1
    sys.exit(1 if errors else 0)


if __name__=="__main__":
    main()
