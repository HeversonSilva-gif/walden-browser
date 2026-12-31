"""Rebuild the comparison from the raw Windows measurements, without a browser."""
import argparse
import csv
import itertools
import json
from pathlib import Path
from statistics import median

from config import BROWSERS, PAGES_PER_SCENARIO, VIDEO_SCENARIOS, check_visibility, one_visible_page

KINDS = {"single":"1 aba", "five":"5 abas", "twenty":"20 abas", "fifty":"50 abas", "video":"Vídeo"}
FIELDS = ("load_ms","first_ms","private_ws","private_commit","cpu","processes","other_cpu")
ROUNDS = range(1,6)

# O p95 com significância estatística exige amostras suficientes; abaixo do
# mínimo, a saída marca a coluna em vez de imprimir um número enganoso.
P95_MIN_SAMPLES = 10

# Critério de aceitação de CPU em repouso formalizado a partir das medições
# já registradas (0,0 % com 1 e 5 abas em página estática; 0,174 % minimizado):
# até 0,5 % da máquina após a estabilização. O valor dá folga honesta e pode
# ser revisado pelo mantenedor.
RESTING_CPU_LIMIT = 0.5


def percentile(values, fraction):
    """Percentil pelo método de interpolação linear: na série ordenada, a
    posição é (n-1)*fração e o resultado é interpolado entre os dois vizinhos
    (o mesmo método padrão de numpy.percentile). Método definido e fixo para
    servir de cálculo de referência aos testes."""
    ordered = sorted(values)
    if not ordered:
        raise ValueError("Percentil de série vazia.")
    position = (len(ordered)-1)*fraction
    lower = int(position)
    if lower+1 < len(ordered):
        return ordered[lower]+(ordered[lower+1]-ordered[lower])*(position-lower)
    return ordered[lower]


def p95_of(values):
    """p95 da série ou a marca honesta quando não há amostras suficientes."""
    if len(values) < P95_MIN_SAMPLES:
        return "amostras insuficientes"
    return round(percentile(values, .95), 3)


def resting_cpu_verdict(kind, cpu_median):
    """Pass/fail do critério de CPU em repouso; só cenário estático é julgado.
    O tipo de página vem de config (cenários de vídeo tocam decodificador); os
    estáticos — presentes ou futuros — são julgados automaticamente."""
    if kind in VIDEO_SCENARIOS:
        return ""
    return "aprovado" if cpu_median <= RESTING_CPU_LIMIT else "reprovado"


def labels_for(cold):
    """Rótulos de cenário marcando a série fria, para distinguir as saídas."""
    return {k:(v+" (fria)" if cold else v) for k,v in KINDS.items()}


def read_sources(paths):
    rows = []
    for path in paths:
        rows.extend(json.loads(s) for s in path.read_text(encoding="utf-8").splitlines() if s)
    return rows


def validate(rows, *, startup=False, legacy_visibility=False):
    accepted = {}
    cold = None
    for r in rows:
        if bool(r.get("startup"))!=startup:
            raise ValueError("Mistura de séries de abertura e de recursos.")
        if cold is None:
            cold = bool(r.get("cold"))
        elif bool(r.get("cold"))!=cold:
            raise ValueError("Mistura de séries frias e aquecidas.")
        if not r.get("accepted"):
            continue
        key = (r["browser"],r["scenario"],r["round"])
        if key in accepted:
            raise ValueError(f"Mais de uma observação aceita no mesmo slot {key}")
        if key[1] not in PAGES_PER_SCENARIO:
            raise ValueError(f"Cenário desconhecido {key}")
        valid = (r["ok"] and 0<=r["baseline_cpu"]<=25 and r["min_free"]>=1000
                 and 0<r["first_ms"]<=r["load_ms"] and r["windows"]==[[1240,800]]
                 and len(r["docs"])==PAGES_PER_SCENARIO[key[1]]
                 and (legacy_visibility or one_visible_page(r))
                 and all(d["layout"]==5664 and d["scale"]==1 for d in r["docs"]))
        if startup:
            snapshots = [r["at_load"], r["at_end"]]
            valid &= (all(0<=p["other"]<=25 and p["cpu_ms"]>0 for p in snapshots)
                      and r["other_cpu"]==max(p["other"] for p in snapshots)
                      and r["min_free"]==min(p["free"] for p in snapshots)
                      and r["load_ms"]<=snapshots[0]["elapsed_ms"]<=snapshots[1]["elapsed_ms"])
        else:
            valid &= (0<=r["other_cpu"]<=35 and r["private_ws"]>0 and r["sample_s"]>=4.95
                      and len(r["samples_mib"])==11)
        if key[1]=="single":
            t=r["task"]
            valid &= (t["signature"]==4838 and t["height"]==128320 and t["items"]==192 and t["ms"]>0)
        if key[1]=="video":
            t=r["video"]
            valid &= (t["width"]==800 and t["height"]==450 and min(t["delta"],t["elapsed"])>=3
                      and abs(t["delta"]-t["elapsed"])<=1.25)
        if not valid:
            raise ValueError(f"Observação inválida {key}")
        accepted[key]=r
    if not rows:
        raise ValueError("Nenhuma observação para validar.")
    # Sem nenhuma medição aceita, a bateria é recusada com o motivo explícito,
    # antes de virar uma contagem de lacunas.
    if not accepted:
        raise ValueError("Nenhuma medição foi aceita: todas as tentativas foram rejeitadas ou excluídas.")
    # Os cenários exigidos vêm das observações informadas, aceitas ou não: um
    # cenário inteiro recusado não pode sumir do relatório sem aviso. Assim a
    # bateria padrão continua válida sem 20/50 abas, e uma série de muitas
    # abas vale sozinha.
    kinds = ("single","five") if startup else tuple(dict.fromkeys(r["scenario"] for r in rows))
    # O mínimo de rodadas é o do protocolo (ROUNDS), não o que os dados trazem;
    # rodadas extras (decisão de quem executa) formam o retângulo completo de 1
    # até a maior rodada presente.
    rounds = range(1, max(ROUNDS[-1], *(r["round"] for r in rows))+1)
    expected=set(itertools.product(BROWSERS,kinds,rounds))
    missing=expected.difference(accepted)
    if missing or len(accepted)!=len(expected):
        raise ValueError(f"Faltam {len(missing)} das {len(expected)} amostras. Primeiras lacunas {sorted(missing)[:6]}")
    return accepted


def aggregate(accepted, *, startup=False):
    series={}
    for name in BROWSERS:
        series[name]={}
        kinds = (("single","five") if startup else
                 tuple(dict.fromkeys(k for _,k,_ in accepted)))
        for kind in kinds:
            rounds = sorted(i for b,k,i in accepted if b==name and k==kind)
            records = [accepted[name,kind,i] for i in rounds]
            fields = ("load_ms","first_ms","other_cpu") if startup else FIELDS
            values = {k:[record[k] for record in records] for k in fields}
            if startup:
                values["work_ms"]=[r["at_load"]["cpu_ms"] for r in records]
            if kind=="single":
                values["task_ms"]=[round(r["task"]["ms"],3) for r in records]
            series[name][kind]=values
    return series


def first_completed(rows, *, legacy_visibility=False):
    """One observation per slot, independent of the number of load-based retries."""
    first={}
    for row in sorted(rows,key=lambda r:r["date"]):
        if row["ok"] and row["min_free"]>=1000 and (legacy_visibility or one_visible_page(row)):
            key=row["browser"],row["scenario"],row["round"]
            first.setdefault(key,row)
    return aggregate(first,startup=True)


def csv_pt(path, header, records):
    with path.open("w",newline="",encoding="utf-8-sig") as f:
        out = csv.writer(f,delimiter=";")
        out.writerow(header)
        for row in records:
            out.writerow(str(v).replace(".",",") if isinstance(v,float) else v for v in row)


def regular(r,labels=KINDS):
    return [r["browser"],labels[r["scenario"]],r["round"],r["attempt"],r["date"],
            "sim" if r["accepted"] else "não",*[(r.get(key,"")) for key in FIELDS],
            round(r["task"]["ms"],3) if r.get("task") else "",
            r.get("video",{}).get("delta",""),r.get("video",{}).get("elapsed",""),
            r["baseline_cpu"],r.get("min_free",""),r.get("error","")]


def save_raw(path,rows):
    normalized="\n".join(json.dumps(row,ensure_ascii=False,separators=(",",":")) for row in rows)
    if not path.exists() or path.read_text(encoding="utf-8").strip()!=normalized:
        path.write_text(normalized+"\n",encoding="utf-8")


def startup_rows(rows,labels=KINDS):
    for r in rows:
        at=r.get("at_load",{})
        end=r.get("at_end",{})
        yield [r["browser"],labels[r["scenario"]],r["round"],r["attempt"],r["date"],
               "sim" if r["accepted"] else "não",r.get("load_ms",""),r.get("first_ms",""),
               round(r["task"]["ms"],3) if r.get("task") else "",at.get("cpu_ms",""),
               r["baseline_cpu"],at.get("other",""),end.get("other",""),r.get("min_free",""),
               r.get("error","")]


def export(rows,dest,startup=None, *, legacy_visibility=False):
    if not legacy_visibility:
        rows = [check_visibility(r) for r in rows]
        if startup is not None:
            startup = [check_visibility(r) for r in startup]
    accepted = validate(rows, legacy_visibility=legacy_visibility)
    series = aggregate(accepted)
    speed = None
    startup_accepted = None
    cold = any(bool(r.get("cold")) for r in rows)
    if startup is not None:
        startup_accepted = validate(startup, startup=True, legacy_visibility=legacy_visibility)
        speed = aggregate(startup_accepted, startup=True)
        if any(bool(r.get("cold")) for r in startup)!=cold:
            raise ValueError("A bateria principal e a confirmação de abertura pertencem a séries frias diferentes.")
    labels=labels_for(cold)
    dest.mkdir(parents=True,exist_ok=True)
    metrics=["Até carregar (ms)","Primeira página (ms)","RAM privada (MiB)",
             "Compromisso privado (MiB)","CPU (%)","Processos","Outros processos (% CPU)","JS e layout (ms)"]
    summary=[]
    for browser, groups in series.items():
        for kind,fields in groups.items():
            values = [median(fields[key]) for key in FIELDS]
            values.append(median(fields["task_ms"]) if "task_ms" in fields else "")
            values.append(p95_of(fields["load_ms"]))
            values.append(resting_cpu_verdict(kind,median(fields["cpu"])))
            summary.append([browser,labels[kind],*values])
    csv_pt(dest/"resumo.csv",["Navegador","Cenário",*metrics,
           "p95 até carregar (ms)","CPU em repouso (critério: até 0,5%)"],summary)
    csv_pt(dest/"medicoes.csv",["Navegador","Cenário","Rodada","Tentativa no bloco","Início","Aceita",
            *metrics,"Avanço do vídeo (s)","Intervalo do vídeo (s)","CPU prévia (%)","Menor RAM livre (MiB)","Erro"],
            (regular(r,labels) for r in rows))
    save_raw(dest/"medicoes.jsonl",rows)
    if speed:
        initial=first_completed(startup, legacy_visibility=legacy_visibility)
        for name,by_kind in speed.items():
            for kind,stats in by_kind.items():
                series[name]["startup_"+kind]=stats
                series[name]["initial_"+kind]=initial[name][kind]
        csv_pt(dest/"sensibilidade.csv",["Navegador","Cenário","Rodada","Abertura com filtro (ms)",
               "Abertura na primeira tentativa (ms)","CPU externa na primeira tentativa (%)"],
               ([name,labels[kind],i,stats["load_ms"][i-1],initial[name][kind]["load_ms"][i-1],
                 initial[name][kind]["other_cpu"][i-1]]
                for name,groups in speed.items() for kind,stats in groups.items()
                for i in range(1,len(stats["load_ms"])+1)))
        save_raw(dest/"abertura.jsonl",startup)
        csv_pt(dest/"abertura.csv",["Navegador","Cenário","Rodada","Tentativa no bloco","Início","Aceita",
               "Até carregar (ms)","Primeira página (ms)","JS e layout (ms)","CPU acumulada até a carga (ms)",
               "CPU prévia (%)","CPU externa até a carga (%)","CPU externa até o fim (%)","Menor RAM livre (MiB)","Erro"],
               startup_rows(startup,labels))
        csv_pt(dest/"resumo-abertura.csv",["Navegador","Cenário","Até carregar (ms)","Primeira página (ms)",
               "JS e layout (ms)","CPU acumulada até a carga (ms)","Maior média de CPU externa (%)",
               "p95 até carregar (ms)"],
               ([name,labels[kind],median(v["load_ms"]),median(v["first_ms"]),
                 median(v["task_ms"]) if kind=="single" else "",median(v["work_ms"]),median(v["other_cpu"]),
                 p95_of(v["load_ms"])]
                 for name,groups in speed.items() for kind,v in groups.items()))
        print(f"Abertura controlada, {len(startup_accepted)} medições aceitas, "
              f"{len(startup)-len(startup_accepted)} excluídas.")
    template=Path(__file__).with_name("chart.html").read_text(encoding="utf-8")
    if cold:
        # Marca a série fria no relatório sem alterar o gabarito do gráfico.
        template=template.replace("<title>Walden · Desempenho no Windows</title>",
                                  "<title>Walden · Desempenho no Windows — partida fria</title>")
    payload=json.dumps(series,ensure_ascii=False,separators=(",",":"),allow_nan=False)
    html=template.replace("__SERIES__",payload.replace("<",r"\u003c"))
    (dest/"Comparativo.html").write_text(html,encoding="utf-8")
    print(f"{len(accepted)} medições aceitas, {len(rows)-len(accepted)} excluídas.")
    if cold:
        print("Série a frio: perfil recriado a cada tentativa.")
    for row in summary:
        print(*row)


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("files",type=Path,nargs="+")
    p.add_argument("--startup-files",type=Path,nargs="+")
    p.add_argument("--out",type=Path,default=Path("resultados-locais"))
    p.add_argument("--legacy-0-1",action="store_true",
                   help="Reproduzir somente a série 0.1.0, anterior ao controle de visibilidade.")
    args=p.parse_args()
    export(read_sources(args.files),args.out,read_sources(args.startup_files) if args.startup_files else None,
           legacy_visibility=args.legacy_0_1)
