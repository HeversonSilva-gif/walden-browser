"""Local supplementary Walden tests, separate from the five-browser speed series."""
import argparse
import json
import os
from pathlib import Path
import re
from statistics import median
import tempfile
import time

from fixtures import Lab, PAGE
from gpu import Gpu
from winjob import (api, Desktop, free_mib, Job, post, user, w)

iconic = api(user, "IsIconic", w.BOOL, w.HWND)
CLOCK = time.perf_counter

TASK = r"""
 function profile(){
   const now=()=>performance.now();
   const result={sort:0,build:0,attach:0,style:0,geometry:0,height:0,signature:0};
   const data=[];
   for(let i=0;i<3600;i++) data.push((i*257+17)%15991);
   const begin=now();
   for(let k=0;k<20;k++){
     const t0=now();
     const arr=data.map(function(x){return ((x+k+7)*151)%7919;});
     arr.sort(function(a,b){return a-b;});
     result.signature+=arr[k+100];
     const t1=now();
     const nodes=build(arr[0],192);
     const t2=now();
     tiles.textContent="";tiles.appendChild(nodes);
     const t3=now();
     tiles.className=k%2 ? "alt":"";
     result.color=getComputedStyle(tiles.firstElementChild).backgroundColor;
     const t4=now();
     result.height+=tiles.offsetHeight;
     const t5=now();
     result.sort+=t1-t0;result.build+=t2-t1;result.attach+=t3-t2;
     result.style+=t4-t3;result.geometry+=t5-t4;
   }
   result.total=now()-begin;
   send("task",result);
 }
 draw(0,192);
 window.addEventListener("load",function(){
   void tiles.offsetHeight;
   setTimeout(profile,200);
 });
"""

ACTIVE = r"""
 draw(0,192);
 let frames=0,ticks=0;
 function frame(){frames++;requestAnimationFrame(frame);}
 function report(reason){
    send("clock",{reason,state:document.visibilityState,frames,ticks});
 }
 document.addEventListener("visibilitychange",()=>report("change"));
 window.addEventListener("load",function(){
    void tiles.offsetHeight;
    report("load");
    requestAnimationFrame(frame);
    setInterval(function(){
        ticks++;
        tiles.firstElementChild.lastElementChild.textContent=String(ticks);
        if(ticks%5===0) report("tick");
    },200);
 });
"""


def prepare(lab, case):
    if case == "video":
        return lab.prepare("video")
    urls = lab.prepare("five" if case == "active" else "single")
    # Keep the original measured workload untouched. Only these additional
    # test pages separate creating nodes from placing them in the live DOM.
    start = PAGE.split(" function task()")[0]
    create = start[start.index(" function draw("):].replace("function draw(", "function build(")
    start += create.replace('tiles.textContent="";tiles.appendChild(f);', 'return f;')
    html = start + (ACTIVE if case == "active" else TASK) + "})();</script></html>"
    html = html.replace("@MEDIA@", "").replace("@BASE@", lab.work["base"])
    lab.work["pages"] = {
        f"page{i}": html.replace("@INDEX@", str(i)).encode() for i in range(1, len(urls) + 1)
    }
    return urls


def until(job, condition, timeout=45):
    start = CLOCK()
    while CLOCK()-start < timeout:
        if condition():
            return
        if not job.ids():
            raise RuntimeError("O navegador encerrou antes da resposta")
        if free_mib() < 600:
            raise RuntimeError("Pouca memória para executar o teste")
        time.sleep(.08)
    raise TimeoutError("O navegador não respondeu ao ensaio")


def script(job, events):
    until(job, lambda: any(e[1]=="task" for e in events))
    result = next(e[3] for e in events if e[1]=="task")
    if result["height"] != 128320 or result["signature"] != 4838 or not result["color"]:
        raise RuntimeError("O resultado do trabalho foi diferente do esperado")
    return {k:round(v, 3) for k,v in result.items() if k != "color"}


def workload(job, events, seconds):
    def latest():
        return {n:data for _,kind,n,data in list(events) if kind == "clock"}
    def states():
        return "".join("V" if value["state"]=="visible" else "H"
                       for _,value in sorted(latest().items()))
    until(job, lambda: len(latest()) == 5 and len(job.windows())==1)
    job.resize()
    time.sleep(2)
    main = job.windows()[0][0]
    results = {}
    for phase, duration in (("normal", seconds), ("minimized", 6), ("restored", 6)):
        if phase != "normal":
            minimize = phase == "minimized"
            # Only the test desktop's own window receives this system command.
            if not post(main, 0x112, 0xF020 if minimize else 0xF120, 0):
                raise RuntimeError("Falha ao mudar o estado da janela")
            until(job, lambda: bool(iconic(main)) == minimize, 8)
            time.sleep(1.5)
        before = latest()
        start, cpu = CLOCK(), job.cpu()
        samples = []
        while CLOCK()-start < duration:
            if free_mib() < 600:
                raise RuntimeError("Pouca memória livre")
            samples.append(round(job.memory()["private_ws"], 2))
            time.sleep(1)
        cpu_s = job.cpu()-cpu
        after = latest()
        results[phase] = {
            "seconds":round(CLOCK()-start, 2), "states":states(),
            "frames_reported":[after[i]["frames"]-before[i]["frames"] for i in range(1,6)],
            "cpu_pct":round(100*cpu_s/(CLOCK()-start)/os.cpu_count(), 3),
            "private_mib":median(samples), "first_mib":samples[0], "last_mib":samples[-1],
        }
    results["changes"] = sum(e[3].get("reason")=="change" for e in events)
    return results


def video_logs(directory):
    decoded, dropped = 0, 0
    decoder = None
    for log in directory.glob("media-*.log"):
        text = log.read_text(encoding="utf-8",errors="replace")
        for rendered, skip in re.findall(r"<appsink\d+> rendered: (\d+), dropped: (\d+)", text):
            decoded += int(rendered)
            dropped += int(skip)
        match = re.search(r"gst_video_decoder_setcaps:<([a-z0-9_]+)> setcaps video/x-vp9", text)
        if match:
            decoder = match[1]
    return {"decoder":decoder, "sink_rendered":decoded or None, "sink_dropped":dropped if decoded else None}


def video(job, events):
    def clocks():
        return [e[3] for e in list(events) if e[1] == "clock"]
    until(job,lambda: len(clocks()) >= 3)
    job.resize()
    start = clocks()[-1]
    with Gpu() as gpu:
        for _ in range(12):
            time.sleep(.5)
            gpu.sample(job.ids())
    last = clocks()[-1]
    delta = (last["seconds"] - start["seconds"]) % 12
    elapsed = (last["ts"] - start["ts"])/1000
    if delta < 4.5 or abs(elapsed-delta)>1.25 or last["paused"]:
        raise RuntimeError("O relógio do vídeo não acompanhou a coleta")
    return {"clock_s":round(delta, 3), "elapsed_s":round(elapsed, 3), "gpu":gpu.stats()}


def run(lab, desktop, exe, home, case, seconds):
    urls=prepare(lab, case)
    env={**os.environ,"LOCALAPPDATA":str(home),"GST_REGISTRY_1_0":str(home/"gst.bin")}
    with tempfile.TemporaryDirectory(dir=home) as temp:
        if case == "video":
            env.update(GST_DEBUG_NO_COLOR="1", GST_DEBUG="basesink:5,videodecoder:5",
                       GST_DEBUG_FILE=str(Path(temp)/"media-%p.log"))
        job=Job(desktop,[str(exe),*urls],env)
        try:
            events=lab.work["events"]
            if case == "script":
                data=script(job,events)
            elif case == "video":
                data=video(job,events)
            else:
                data=workload(job,events,seconds)
        finally:
            graceful = job.finish()
            lab.work = None
        if case == "video":
            data.update(video_logs(Path(temp)))
        return {"case":case, "graceful":graceful, **data}


if __name__ == "__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--seconds", type=int, default=45)
    parser.add_argument("--cases",nargs="+",choices=("script","active","video"),
                        default=["script","active","video"])
    parser.add_argument("--rounds",type=int,default=1)
    opt=parser.parse_args()
    executable=opt.exe.resolve(strict=True)
    if opt.seconds < 2 or opt.rounds < 1:
        parser.error("Use ao menos dois segundos e uma rodada.")
    with Desktop() as desktop, Lab() as lab, tempfile.TemporaryDirectory() as home, \
            opt.out.open("x",encoding="utf-8") as out:
        for n in range(1,opt.rounds+1):
            for case in opt.cases:
                metrics=run(lab,desktop,executable,Path(home),case,opt.seconds)
                line=json.dumps({"round":n,**metrics},ensure_ascii=False)
                print(line,flush=True)
                print(line,file=out,flush=True)
