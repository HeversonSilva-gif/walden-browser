"""Set up isolated profiles; stage non-installed builds beside installed browsers."""
import os
from pathlib import Path
import shutil
import tempfile
import re

ROOT=Path(__file__).resolve().parents[1]
BROWSERS=("Walden","Zen","Firefox","Brave","Chrome")

# Páginas por cenário. A verificação de visibilidade e a validação do relatório
# derivam a contagem esperada daqui, em vez de fixar 1 ou 5 páginas.
PAGES_PER_SCENARIO={"single":1,"five":5,"twenty":20,"fifty":50,"video":1}

# Cenários com mídia em movimento; todos os demais servem página estática
# (<img>) e por isso são julgados pelo critério de CPU em repouso.
VIDEO_SCENARIOS={"video"}


def one_visible_page(row):
    """Require one foreground document, regardless of which tab started first."""
    if row.get("display_interrupted"):
        return False
    states = [doc.get("visible") for doc in row.get("docs", ())]
    count = PAGES_PER_SCENARIO.get(row.get("scenario"), 1)
    return len(states) == count and states.count("visible") == 1 and states.count("hidden") == count - 1


def check_visibility(row):
    # Preserve all original readings, including the load and CPU measurements
    # from trials captured before the visibility check was added.
    if row.get("ok") and not one_visible_page(row):
        reason = ("O estado da tela mudou durante a tentativa" if row.get("display_interrupted")
                  else "Era necessária exatamente uma página visível")
        return dict(row, accepted=False, visibility_rejected=True,
                    error=reason)
    return row


def workdir(name):
    if not re.fullmatch(r"WaldenBenchmark-[a-z0-9]{6,28}",name):
        raise ValueError("Nome de ambiente de teste inválido.")
    folder=Path(tempfile.gettempdir())/name
    folder.mkdir(exist_ok=True)
    if folder.is_symlink() or folder.is_junction() or folder.resolve().parent!=Path(tempfile.gettempdir()).resolve():
        raise ValueError("A pasta do ensaio deve estar em TEMP.")
    return folder


def locate(name,folder):
    programs=Path(os.environ["ProgramFiles"])
    if name in ("Walden","Firefox"):
        source,exe=(
            (ROOT/"dist"/"Walden","Walden.exe") if name=="Walden"
            else (ROOT/".tools"/"fx162"/"core","firefox.exe")
        )
        if name=="Firefox" and not source.is_dir():
            source=programs/"Mozilla Firefox"
        target=folder/name
        if not (target/exe).is_file() or abs((source/exe).stat().st_mtime-(target/exe).stat().st_mtime)>.5:
            ignore = ["walden-qa"]
            if name=="Walden":
                if (source/"instalacao.json").exists():
                    raise ValueError("Use o portátil original, sem atualizações instaladas.")
                ignore += ["canal.json","atualizacoes","instalacao.lock"]
            else:
                ignore += ["licencas", "*.md"]
            shutil.copytree(source,target,dirs_exist_ok=True,ignore=shutil.ignore_patterns(*ignore))
        return target/exe
    return programs/{"Zen":"Zen Browser/zen.exe",
                     "Brave":"BraveSoftware/Brave-Browser/Application/brave.exe",
                     "Chrome":"Google/Chrome/Application/chrome.exe"}[name]


def reset_profile(folder,name,cold):
    """Perfil da série; a fria recria a pasta a cada chamada (por tentativa)."""
    profile=folder/"profiles"/(name+("-fria" if cold else "-clean"))
    if cold and profile.exists():
        # Um perfil parcialmente antigo invalidaria a partida a frio, então a
        # remoção falha visivelmente em vez de seguir com sobras de perfil.
        shutil.rmtree(profile)
    profile.mkdir(parents=True,exist_ok=True)
    return profile


def settings(name,folder,urls,cold=False):
    exe=locate(name,folder)
    if not exe.is_file():
        raise FileNotFoundError(exe)
    profile=reset_profile(folder,name,cold)
    env=os.environ.copy()
    argv=[str(exe)]
    if name=="Walden":
        env["LOCALAPPDATA"]=str(profile)
        env["GST_REGISTRY_1_0"]=str(profile/"media-registry.bin")
    elif name in ("Firefox","Zen"):
        # Applies only to this temporary, dedicated profile. Avoid a first-run landing page.
        prefs={'browser.shell.checkDefaultBrowser':False, 'browser.startup.page':0,
               'browser.startup.homepage_override.mstone':"ignore", 'browser.aboutwelcome.enabled':False,
               'browser.startup.homepage':"about:blank",
               'browser.sessionstore.resume_from_crash':False, 'browser.tabs.warnOnClose':False,
               'browser.warnOnQuitShortcut':False}
        if name=="Zen":
            prefs['zen.welcome-screen.seen']=True
            prefs['zen.welcome-screen.enabled']=False
            prefs['browser.startup.page']=1
            prefs['browser.startup.homepage']="|".join(urls)
            urls=[]
        import json
        (profile/"user.js").write_text("".join(f'user_pref("{k}", {json.dumps(v)});\n' for k,v in prefs.items()),encoding="utf-8")
        argv+=["-no-remote","-new-instance","-profile",str(profile),"-width","1240","-height","800"]
    else:
        argv += [f"--user-data-dir={profile}","--no-first-run","--no-default-browser-check","--disable-background-mode",
                 "--window-size=1240,800","--window-position=0,0"]
    return argv+urls,env
