"""Local supplementary Walden tests, separate from the five-browser speed series."""
import argparse
import ctypes as c
import json
import os
from pathlib import Path
import re
from statistics import median
import tempfile
import time

from fixtures import Lab, PAGE
from gpu import Gpu
from report import p95_of
from winjob import (ENUM_FN, PSTR, api, commit_headroom_mib, Desktop, enum_windows, free_mib,
                    Job, post, user, w)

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
    if case == "resume":
        return lab.prepare("five")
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
        if free_mib() < 600 or commit_headroom_mib() < 600:
            raise RuntimeError("Pouca memória para executar o teste")
        time.sleep(.08)
    raise TimeoutError("O navegador não respondeu ao ensaio")


def script(job, events):
    until(job, lambda: any(e[1]=="task" for e in events))
    result = next(e[3] for e in events if e[1]=="task")
    if result["height"] != 128320 or result["signature"] != 4838 or not result["color"]:
        raise RuntimeError("O resultado do trabalho foi diferente do esperado")
    return {k:round(v, 3) for k,v in result.items() if k != "color"}


def resources(elapsed, cpu_seconds, samples):
    if elapsed <= 0 or cpu_seconds < 0 or not samples:
        raise ValueError("Intervalo de coleta inválido.")
    return {
        "seconds": round(elapsed, 2),
        "cpu_pct": round(100 * cpu_seconds / elapsed / os.cpu_count(), 3),
        "private_mib": round(median(row["private_ws"] for row in samples), 2),
        "commit_mib": round(median(row["private_commit"] for row in samples), 2),
        "first_mib": round(samples[0]["private_ws"], 2),
        "last_mib": round(samples[-1]["private_ws"], 2),
    }


def sample(job):
    if free_mib() < 600 or commit_headroom_mib() < 600:
        raise RuntimeError("Pouca memória para continuar o diagnóstico.")
    return job.memory()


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
            samples.append(sample(job))
            time.sleep(1)
        usage = resources(CLOCK()-start, job.cpu()-cpu, samples)
        after = latest()
        results[phase] = {
            **usage, "states":states(),
            "frames_reported":[after[i]["frames"]-before[i]["frames"] for i in range(1,6)],
            "ticks_reported":[after[i]["ticks"]-before[i]["ticks"] for i in range(1,6)],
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
        samples = []
        begin, cpu = CLOCK(), job.cpu()
        for _ in range(12):
            time.sleep(.5)
            gpu.sample(job.ids())
            samples.append(sample(job))
        usage = resources(CLOCK()-begin, job.cpu()-cpu, samples)
    last = clocks()[-1]
    delta = (last["seconds"] - start["seconds"]) % 12
    elapsed = (last["ts"] - start["ts"])/1000
    if delta < 4.5 or abs(elapsed-delta)>1.25 or last["paused"]:
        raise RuntimeError("O relógio do vídeo não acompanhou a coleta")
    return {**usage, "clock_s":round(delta, 3), "elapsed_s":round(elapsed, 3), "gpu":gpu.stats()}


# Geometria do trilho estreito de abas (core/visual_rail.blood): coluna única
# de áreas de clique de 34 px, passada de 36 px, a partir de (5, 50). O centro
# só vale com escala de tela de 100%, como no ensaio principal.
RAIL_CENTER_X, FIRST_TAB_CENTER_Y, TAB_STRIDE = 22, 67, 36
# Mensagens postadas para dirigir a interface real do Walden na área de teste.
WM_KEYDOWN, WM_KEYUP = 0x100, 0x101
WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP = 0x200, 0x201, 0x202, 0x204, 0x205
MK_LBUTTON, MK_RBUTTON = 1, 2
VK_RETURN, VK_UP = 0x0D, 0x26
MENU_CLASS = "#32768"
# Layout esperado das páginas locais do ensaio (o mesmo critério do report).
LAYOUT = 5664


def tab_point(row):
    """Centro da área de clique da aba na linha dada do trilho estreito."""
    return RAIL_CENTER_X, FIRST_TAB_CENTER_Y + TAB_STRIDE * row


def resume_state(events, target=1):
    """Contagens de load por página e o instante do segundo load da aba alvo."""
    counts = {}
    resumed = None
    for at, kind, index, _ in events:
        if kind != "load":
            continue
        counts[index] = counts.get(index, 0) + 1
        if index == target and counts[index] == 2 and resumed is None:
            resumed = at
    return counts, resumed


def confirm_resume(events, count, target=1):
    """Mesmas confirmações do ensaio nativo de suspensão: título e layout
    esperados nas cinco páginas, aba ativa contínua (a última aberta) e as
    demais em espera. Retorna o instante monotônico do load da retomada."""
    counts, resumed = resume_state(events, target)
    expected = {i: (2 if i == target else 1) for i in range(1, count + 1)}
    if counts != expected:
        raise RuntimeError(f"Cargas registradas diferentes do esperado: {counts}")
    problems = [data for _, kind, _, data in events if kind == "error"]
    if problems:
        raise RuntimeError(f"A página reportou erro: {problems[0]}")
    visible = [index for _, kind, index, data in events
               if kind == "load" and data.get("visible") == "visible"]
    if visible != [count, target]:
        raise RuntimeError(f"Páginas visíveis inesperadas: {visible}")
    restored = next(data for at, kind, index, data in events
                    if kind == "load" and index == target and at == resumed)
    if restored.get("layout") != LAYOUT:
        raise RuntimeError("A retomada recarregou com layout inesperado.")
    return resumed


def resume_summary(values):
    """Mediana e p95 das retomadas de uma série completa. Abaixo do mínimo de
    amostras do relatório, o p95 fica marcado em vez de imprimir um número."""
    if not values:
        raise ValueError("Nenhuma retomada medida.")
    return {"median_ms": round(median(values), 3), "p95_ms": p95_of(values)}


get_class_name = api(user, "GetClassNameW", c.c_int, w.HWND, PSTR, c.c_int)


def desktop_menus(job):
    """Janelas de menu nativo (#32768) existentes na área de teste."""
    found = []
    @ENUM_FN
    def match(hwnd, _):
        name = c.create_unicode_buffer(16)
        if get_class_name(hwnd, name, 16) and name.value == MENU_CLASS:
            found.append(hwnd)
        return True
    enum_windows(job.desktop.handle, match, 0)
    return found


def post_click(hwnd, point, down, flag):
    """Move o ponteiro e pressiona e solta o botão dado no ponto cliente,
    devolvendo o instante do clique — o relógio da retomada começa aí, não
    depois das esperas de simulação."""
    x, y = point
    param = (y << 16) | x
    post(hwnd, WM_MOUSEMOVE, 0, param)
    time.sleep(.05)
    clicked = CLOCK()
    post(hwnd, down, flag, param)
    post(hwnd, WM_LBUTTONUP if down == WM_LBUTTONDOWN else WM_RBUTTONUP, 0, param)
    time.sleep(.05)
    return clicked


def wait_for_menu(job, timeout=5):
    start = CLOCK()
    while CLOCK() - start < timeout:
        menus = desktop_menus(job)
        if menus:
            return menus[0]
        if not job.ids():
            raise RuntimeError("O navegador encerrou antes do menu da aba.")
        time.sleep(.05)
    raise RuntimeError("O menu nativo da aba não apareceu.")


def wait_menu_closed(job, timeout=5):
    start = CLOCK()
    while desktop_menus(job):
        if CLOCK() - start > timeout:
            raise RuntimeError("O menu nativo da aba não fechou.")
        if not job.ids():
            raise RuntimeError("O navegador encerrou antes da suspensão.")
        time.sleep(.05)


def suspend_tab(job, hwnd, row):
    """Suspende a aba da linha dada pelo menu nativo dela: o clique secundário
    abre o menu com 'Fechar aba' e 'Suspender e recarregar ao voltar'; sem
    seleção prévia, VK_UP destaca a última e VK_RETURN a escolhe. Nada é
    fechado enquanto o menu tiver exatamente essas duas opções, válidas para
    uma aba de fundo suspenderável em uma rodada sem abas fechadas."""
    post_click(hwnd, tab_point(row), WM_RBUTTONDOWN, MK_RBUTTON)
    menu = wait_for_menu(job)
    for key in (VK_UP, VK_RETURN):
        post(menu, WM_KEYDOWN, key, 0)
        post(menu, WM_KEYUP, key, 0)
        time.sleep(.05)
    wait_menu_closed(job)


def active_is_last(events, count):
    """A única página visível na abertura é a última (a aba ativa)."""
    visible = [index for _, kind, index, data in events
               if kind == "load" and data.get("visible") == "visible"]
    return visible == [count]


def resume_tab(job, hwnd, events, count):
    """Seleciona a aba suspensa da primeira linha e mede a retomada até o load.
    O relógio começa no instante do clique (post_click), não depois das
    esperas que simulam o clique: o número não as inclui."""
    started = post_click(hwnd, tab_point(0), WM_LBUTTONDOWN, MK_LBUTTON)
    until(job, lambda: resume_state(events)[1] is not None, 60)
    resumed = confirm_resume(events, count)
    return round((resumed - started) * 1000, 3)


def resume_case(job, events, count=5):
    """Cronometra a retomada de uma aba suspensa. Abre cinco páginas locais,
    suspende as quatro de fundo pelo menu nativo de cada uma e seleciona a
    primeira suspensa. Não muda a regra de descartar o conteúdo: mede o custo
    real da retomada, que hoje é uma recarga completa."""
    def loaded():
        counts, _ = resume_state(events)
        return all(counts.get(i) == 1 for i in range(1, count + 1))
    until(job, lambda: loaded() and len(job.windows()) == 1)
    job.resize()
    time.sleep(2)
    if not active_is_last(events, count):
        raise RuntimeError("A aba ativa não é a última aberta.")
    hwnd = job.windows()[0][0]
    before = sample(job)
    for row in range(count - 1):
        suspend_tab(job, hwnd, row)
        # A leitura nativa de memória acontece três segundos após cada mudança.
        time.sleep(3)
        counts, _ = resume_state(events)
        if len(counts) != count or any(value != 1 for value in counts.values()):
            raise RuntimeError(f"A suspensão alterou as cargas registradas: {counts}")
    suspended = sample(job)
    resume_ms = resume_tab(job, hwnd, events, count)
    after = sample(job)
    return {"resume_ms": resume_ms, "suspended": count - 1,
            "processes": dict(antes=before["processes"], suspensas=suspended["processes"],
                              apos=after["processes"]),
            "private_mib": dict(antes=round(before["private_ws"], 2),
                                suspensas=round(suspended["private_ws"], 2),
                                apos=round(after["private_ws"], 2))}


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
            elif case == "resume":
                data=resume_case(job,events)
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
    parser.add_argument("--cases",nargs="+",choices=("script","active","video","resume"),
                        default=["script","active","video"])
    parser.add_argument("--rounds",type=int,default=1)
    opt=parser.parse_args()
    executable=opt.exe.resolve(strict=True)
    if opt.seconds < 2 or opt.rounds < 1:
        parser.error("Use ao menos dois segundos e uma rodada.")
    with Desktop() as desktop, Lab() as lab, tempfile.TemporaryDirectory() as home, \
            opt.out.open("x",encoding="utf-8") as out:
        resumes = []
        for n in range(1,opt.rounds+1):
            for case in opt.cases:
                metrics=run(lab,desktop,executable,Path(home),case,opt.seconds)
                line=json.dumps({"round":n,**metrics},ensure_ascii=False)
                print(line,flush=True)
                print(line,file=out,flush=True)
                if case == "resume":
                    resumes.append(metrics["resume_ms"])
        if resumes:
            line=json.dumps({"case":"resume","summary":True,"rounds":len(resumes),
                             **resume_summary(resumes)},ensure_ascii=False)
            print(line,flush=True)
            print(line,file=out,flush=True)
