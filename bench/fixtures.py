"""Private, short-lived HTTP fixtures for the benchmark. No directory serving."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import secrets
import threading
import time
from urllib.parse import urlsplit

from config import PAGES_PER_SCENARIO, VIDEO_SCENARIOS

ASSETS = Path(__file__).resolve().parents[1] / "assets"

PAGE = r"""<!doctype html>
<html lang="pt-BR"><meta charset="utf-8"><title>Leitura · @INDEX@</title>
<style>
body{font:16px/1.55 "Segoe UI",sans-serif;background:#fff;color:#162d36;margin:0}
main{width:920px;margin:0 auto}h1{font:36px Georgia}p{margin:0}
article{display:inline-block;vertical-align:top;box-sizing:border-box;width:222px;height:108px;
margin:0 8px 10px 0;border:1px solid #ccd8e0;padding:10px}
article:nth-child(3n){background:#eee}b,small{display:block}
#tiles.alt article{width:295px;height:102px;background:#e3f0f7}
img,video{display:block;object-fit:cover;margin:0 auto 16px}
</style>
<main><h1>Caderno de campo · @INDEX@</h1>@MEDIA@<section id="tiles"></section></main>
<script>
(function(){
 "use strict";
 const kind="@KIND@", tiles=document.getElementById("tiles");
 function send(phase, params, then){
   const x=new XMLHttpRequest();
   x.open("POST","@BASE@/data/"+phase+"/@INDEX@",true);
   if(then) x.onload=then;
   x.send(JSON.stringify(params));
 }
 function draw(offset,count){
   const f=document.createDocumentFragment();
   for(let i=0;i<count;i++){
     const num=(i+offset)%count, a=document.createElement("article");
     const b=document.createElement("b"), p=document.createElement("p"), t=document.createElement("small");
     b.textContent="Registro "+num;p.textContent="Chuva leve na serra";t.textContent=(num%30+1)+" de dezembro";
     a.appendChild(b);a.appendChild(p);a.appendChild(t);f.appendChild(a);
   }
   tiles.textContent="";tiles.appendChild(f);
 }
 function task(){
   const t0=performance.now();
   let sig=0,h=0;
   const data=[];
   for(let i=0;i<3600;i++){data.push((i*257+17)%15991);}
   for(let k=0;k<20;k++){
     const arr=data.map(function(x){return ((x+k+7)*151)%7919;});
     arr.sort(function(a,b){return a-b;});
     sig+=arr[k+100];
     draw(arr[0],192);
     tiles.className=k%2 ? "alt":"";
     h+=tiles.offsetHeight;
   }
   const duration=performance.now()-t0;
   send("task",{ms:duration,items:tiles.childElementCount,signature:sig,height:h});
 }
 function play(){
   const v=document.querySelector("video");
   let last=-1;
   function sample(){
     if(v.currentTime!==last){
       last=v.currentTime;
       send("clock",{seconds:last,paused:v.paused,w:v.videoWidth,h:v.videoHeight,ts:performance.now()});
     }
   }
   v.addEventListener("playing",sample);
   v.play().catch(function(){send("error",{cause:"play()"});});
   setInterval(sample,400);
 }
 draw(0,192);
 window.addEventListener("load",function(){
   const height=tiles.offsetHeight;
   send("load",{layout:height,ms:performance.now(),width:innerWidth,height:innerHeight,
     visible:document.visibilityState,scale:devicePixelRatio},kind==="single"?task:kind==="video"?play:null);
 });
 window.addEventListener("error",function(){send("error",{cause:"script"});});
})();
</script></html>"""


class Handler(BaseHTTPRequestHandler):
    def log_message(self,*_):
        pass

    def setup(self):
        super().setup()
        self.connection.settimeout(6)

    def reply(self, code, mime="text/plain", body=b"", extra=()):
        self.send_response(code)
        self.send_header("Content-Type",mime)
        self.send_header("Content-Length",str(len(body)))
        self.send_header("Cache-Control","no-store")
        self.send_header("Connection","close")
        self.send_header("Referrer-Policy","no-referrer")
        for key, value in extra:
            self.send_header(key,value)
        self.end_headers()
        if self.command!="HEAD":
            try:
                self.wfile.write(body)
            except (BrokenPipeError,ConnectionResetError,ConnectionAbortedError):
                pass

    def route(self):
        context=self.server.work
        if not context or self.headers.get("Host") != self.server.host_header:
            return None,None
        prefix=context["base"]+"/"
        path=urlsplit(self.path).path
        return (context,path[len(prefix):]) if path.startswith(prefix) else (None,None)

    def do_GET(self):
        context,path=self.route()
        if context and path in context["pages"]:
            self.reply(200, "text/html; charset=utf-8", context["pages"][path])
        elif path=="scene.webp":
            self.reply(200, "image/webp", self.server.scene)
        elif path=="clip.webm":
            clip=self.server.clip
            extra=[("Accept-Ranges","bytes")]
            header=self.headers.get("Range","")
            if header.startswith("bytes="):
                try:
                    l,r=header[6:].split("-")
                    start,end=int(l),min(int(r) if r else len(clip)-1,len(clip)-1)
                    if not 0<=start<=end<len(clip):
                        raise ValueError()
                except ValueError:
                    return self.reply(416)
                extra.append(("Content-Range",f"bytes {start}-{end}/{len(clip)}"))
                self.reply(206,"video/webm",clip[start:end+1],extra)
            else:
                self.reply(200,"video/webm",clip,extra)
        else:
            self.reply(404)

    do_HEAD=do_GET

    def do_POST(self):
        at=time.perf_counter()
        context,path=self.route()
        parts=(path or "").split("/")
        # O índice da página vem do caminho e precisa coincidir com uma página
        # preparada para a sessão atual, sem lista fixa de 1 a 5.
        if (len(parts)!=3 or parts[0]!="data" or parts[1] not in ("load","task","clock","error")
            or not context or f"page{parts[2]}" not in context["pages"]):
            return self.reply(404)
        try:
            size=int(self.headers["Content-Length"])
            if not 0<size<1500:
                raise ValueError()
            event=json.loads(self.rfile.read(size))
            if not isinstance(event,dict):
                raise ValueError()
        except (TypeError,ValueError):
            return self.reply(400)
        context["events"].append((at,parts[1],int(parts[2]),event))
        self.reply(200,"text/plain",b"ok")


class Lab(ThreadingHTTPServer):
    daemon_threads=True
    request_queue_size=32
    def __init__(self):
        super().__init__(("127.0.0.1",0),Handler)
        self.host_header=f"127.0.0.1:{self.server_port}"
        self.clip=(ASSETS/"orbita.webm").read_bytes()
        self.scene=(ASSETS/"nevoa.webp").read_bytes()
        self.work=None
        self.thread=threading.Thread(target=self.serve_forever,daemon=True)

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self,*_):
        self.shutdown()
        self.server_close()
        self.thread.join()

    def prepare(self,kind):
        base="/"+secrets.token_hex(12)
        media=('<video muted playsinline preload="auto" loop width="800" height="450" src="@BASE@/clip.webm"></video>'
               if kind in VIDEO_SCENARIOS else '<img alt="Montanhas" width="920" height="185" src="@BASE@/scene.webp">')
        html=PAGE.replace("@MEDIA@",media).replace("@BASE@",base).replace("@KIND@",kind)
        pages={f"page{i}":html.replace("@INDEX@",str(i)).encode()
               for i in range(1,PAGES_PER_SCENARIO[kind]+1)}
        self.work={"base":base,"pages":pages,"events":[]}
        return [f"http://{self.host_header}{base}/{p}" for p in pages]
