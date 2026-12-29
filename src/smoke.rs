//! Explicit integration run. Only the disposable instance's own render
//! targets are read. No access to the desktop or the regular profile.
use crate::{
    app::Browser,
    desktop::{Menu, Result},
    model::{Action, Panel},
    network,
    ui::Command,
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use winit::{
    dpi::PhysicalPosition,
    event_loop::ActiveEventLoop,
    keyboard::{Key, ModifiersState, NamedKey},
};

pub struct Smoke {
    pub folder: PathBuf,
    pub stage: u8,
    pub since: Instant,
    pub network: bool,
    players: usize,
    hold: u64,
    pub install: bool,
    pub samples: std::collections::HashMap<u32, f64>,
    baseline: std::collections::HashMap<u32, f64>,
    painted: std::collections::HashMap<u32, u64>,
    paused_seek: u8,
    seek_pending: bool,
    late_probe: bool,
    launched: bool,
    resumed: bool,
}

fn stress_options(flags: &[String]) -> Result<(usize, u64)> {
    let mut players = 0;
    let mut hold = 6;
    for arg in flags {
        if arg == "--stress" {
            players = 25;
        } else if let Some(count) = arg.strip_prefix("--stress=") {
            players = count
                .parse()
                .ok()
                .filter(|n| (1..=25).contains(n))
                .ok_or("O teste aceita de 1 a 25 vídeos")?;
        } else if let Some(seconds) = arg.strip_prefix("--hold=") {
            hold = seconds
                .parse()
                .ok()
                .filter(|n| (6..=180).contains(n))
                .ok_or("O teste aceita de 6 a 180 segundos")?;
        }
    }
    Ok((players, hold))
}

// The two bundled VP9 clips both loop every twelve seconds. Compare the
// final two seconds of playback even if the full run spans whole loops.
fn playback_step(before: f64, after: f64) -> f64 {
    (after - before).rem_euclid(12.)
}

#[test]
fn video_check_compares_a_short_window_across_the_loop_boundary() {
    assert_eq!(playback_step(0., 2.), 2.);
    assert_eq!(playback_step(11.25, 1.25), 2.);
    assert_eq!(playback_step(8., 8.), 0.);
    assert_eq!(playback_step(9., 8.), 11.);
}

#[test]
fn video_check_never_exceeds_the_capacity_or_shortens_the_observation() {
    assert_eq!(stress_options(&[]).unwrap(), (0, 6));
    assert_eq!(stress_options(&["--stress".into()]).unwrap(), (25, 6));
    assert_eq!(
        stress_options(&["--stress=4".into(), "--hold=20".into()]).unwrap(),
        (4, 20)
    );
    for bad in [
        "--stress=0",
        "--stress=26",
        "--stress=x",
        "--hold=5",
        "--hold=181",
    ] {
        assert!(stress_options(&[bad.into()]).is_err());
    }
}

impl Smoke {
    pub fn from_args() -> Result<Option<Self>> {
        let mut args = std::env::args().skip(1);
        let mode = args.next();
        let install = mode.as_deref() == Some("--check-install");
        if !install && mode.as_deref() != Some("--check") {
            return Ok(None);
        }
        let folder = if install {
            PathBuf::new()
        } else if let Some(dir) = std::env::var_os("WALDEN_QA_DIR") {
            PathBuf::from(dir)
        } else {
            std::env::current_exe()
                .map_err(|e| e.to_string())?
                .parent()
                .unwrap()
                .join("walden-qa")
        };
        if !install {
            std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        }
        let flags = args.collect::<Vec<_>>();
        let network = flags.iter().any(|a| a == "--network");
        let (players, hold) = stress_options(&flags)?;
        Ok(Some(Self {
            folder,
            stage: 0,
            since: Instant::now(),
            network,
            players,
            hold,
            install,
            samples: Default::default(),
            baseline: Default::default(),
            painted: Default::default(),
            paused_seek: 0,
            seek_pending: false,
            late_probe: false,
            launched: false,
            resumed: false,
        }))
    }
    pub fn context(&mut self, index: Option<u32>) -> Option<Menu> {
        println!("hit-test video {index:?}");
        index.map(|_| Menu::Pip)
    }
    // Both frames come from Walden's own hidden PiP render target. Clock
    // progress alone cannot distinguish playback from a frozen image.
    fn verify_paused_seek(&mut self, browser: &Browser) -> Result<bool> {
        let video = browser.views.get(&1).ok_or("Vídeo de teste ausente")?;
        if self.paused_seek > 0 && self.since.elapsed() < Duration::from_millis(900) {
            return Ok(false);
        }
        if self.paused_seek > 0 {
            let Some(t) = self.samples.remove(&1) else {
                if !self.seek_pending {
                    self.seek_pending = true;
                    browser.capture(1, crate::page::Capture::Sample, None);
                }
                return Ok(false);
            };
            self.seek_pending = false;
            let target = if self.paused_seek == 1 { 1.0 } else { 8.0 };
            if (t - target).abs() > 0.45 {
                return Err(format!(
                    "Busca com o vídeo pausado em {t:.2}s, esperado {target:.2}s"
                ));
            }
            let file = self.folder.join(format!("paused-{}.png", self.paused_seek));
            video.paint(Some(&file));
            if self.paused_seek == 2 {
                let pixels = |file: PathBuf| -> Result<image::RgbImage> {
                    let image = image::open(file).map_err(|e| e.to_string())?;
                    let (w, h) = (image.width(), image.height());
                    Ok(image.crop_imm(w / 4, h / 4, w / 2, h / 2).into_rgb8())
                };
                let first = pixels(self.folder.join("paused-1.png"))?;
                let last = pixels(file)?;
                if first.dimensions() != last.dimensions() || first == last {
                    return Err("A imagem do vídeo não mudou após a busca".into());
                }
                println!("paused seek 1s to 8s: clock and center pixels changed");
                return Ok(true);
            }
        }
        video.script(if self.paused_seek == 0 {
            "(() => { const v=document.querySelector('video'); v.controls=false; v.pause(); v.currentTime=1; })()"
        } else {
            "document.querySelector('video').currentTime=8"
        });
        self.since = Instant::now();
        self.paused_seek += 1;
        Ok(false)
    }

    fn next(&mut self) {
        let memory = crate::resources::measure();
        println!(
            "stage {} ok in {:.2}s · {} MiB · {} processes",
            self.stage,
            self.since.elapsed().as_secs_f32(),
            memory.mib,
            memory.processes
        );
        self.since = Instant::now();
        self.stage += 1;
    }

    // Servo paints its own child window. Save both of Walden's render targets
    // at their actual physical coordinates, without capturing the desktop.
    fn notes_snapshot(&self, browser: &mut Browser, id: u32) -> Result<()> {
        let shell = self.folder.join("notes-shell.png");
        let content = self.folder.join("notes-page.png");
        let target = browser
            .shell
            .paint(&mut browser.ui, Some(&shell))
            .ok_or("Sem interface")?;
        let page = browser.views.get(&id).ok_or("Sem página")?;
        if !page.visible || page.pip.is_some() || page.area != target {
            return Err(format!(
                "Área da página {:?}, painel {:?}, visível {}.",
                page.area, target, page.visible
            ));
        }
        page.paint(Some(&content));
        let image = |path| {
            image::open(path)
                .map(|i| i.into_rgba8())
                .map_err(|e| e.to_string())
        };
        let mut frame = image(&shell)?;
        let layer = image(&content)?;
        if layer.dimensions() != (target.w, target.h) {
            return Err("A página tem um tamanho diferente da janela.".into());
        }
        image::imageops::replace(&mut frame, &layer, target.x.into(), target.y.into());
        frame
            .save(self.folder.join("notes.png"))
            .map_err(|e| e.to_string())
    }
}

impl Browser {
    // Only the normal --check path reaches this point. Use the same Blood
    // actions as the resources panel, with five local pages and no real forms.
    fn check_suspension(&mut self, check: &mut Smoke, e: &ActiveEventLoop) {
        if matches!(check.stage, 14 | 15 | 17) && check.since.elapsed() < Duration::from_secs(3) {
            return;
        }
        let tabs: Vec<_> = self
            .ui
            .model
            .current()
            .rev()
            .take(5)
            .map(|t| t.id)
            .collect();
        let [last, _, _, _, first] = tabs[..] else {
            panic!("As cinco abas do teste precisam continuar na barra");
        };
        for (i, tab) in tabs.iter().enumerate() {
            assert_eq!(
                self.ui.pages[tab].url,
                format!("{}?aba-{}", network::PROBE, 5 - i)
            );
        }
        let loaded = |id: &u32| {
            self.views.get(id).is_some_and(|p| p.ready) && self.ui.pages[id].label() == "carregado"
        };
        let record = |phase: &str| {
            let reading = crate::resources::measure();
            assert!(!reading.partial && reading.processes > 1);
            println!(
                "suspension {phase}: {} MiB, {} processes",
                reading.mib, reading.processes
            );
        };
        match check.stage {
            13 if tabs.iter().all(loaded) => assert_eq!(self.ui.model.active(), last),
            14 => {
                record("loaded");
                for &tab in &tabs[1..] {
                    self.act(e, Action::Sleep(tab));
                    assert!(!self.views.contains_key(&tab));
                }
                assert_eq!(self.ui.model.active(), last);
                assert!(self.views.contains_key(&last));
            }
            15 => {
                assert_eq!(self.views.len(), 1);
                record("sleeping");
                self.act(e, Action::Select(first));
                assert_eq!(self.ui.model.active(), first);
            }
            16 if loaded(&first) && self.views[&first].frames() > 0 => {
                assert_eq!(self.views.len(), 2);
                assert!(loaded(&last));
            }
            17 => {
                assert_eq!(self.views.len(), 2);
                record("restored");
                e.exit();
            }
            _ => return,
        }
        check.next();
    }

    pub fn tick_check(&mut self, e: &ActiveEventLoop) {
        let mut check = self.test.take().unwrap();
        let time = check.since.elapsed();
        let id = self.ui.model.active();
        let mut advance = true;
        let page = self.views.get(&id);
        let ready = page.is_some_and(|p| p.frames() > 0 && p.ready);
        if check.install {
            if !check.launched {
                check.launched = true;
                self.perform(e, Command::Go(network::PROBE.into()));
            } else if ready && time > Duration::from_millis(350) {
                if self.ui.active().label() == "protegido" && page.unwrap().blocked() > 0 {
                    println!("WALDEN_READY/1 {}", crate::updates::VERSION);
                } else {
                    self.failure = Some("O teste do motor da nova versão falhou.".into());
                }
                e.exit();
                return;
            } else if time > Duration::from_secs(38) {
                self.failure = Some("Tempo de verificação da nova versão excedido.".into());
                e.exit();
                return;
            }
            self.test = Some(check);
            return;
        }
        let snap = |file: &str| check.folder.join(format!("{file}.png"));
        if check.stage >= 13 && crate::resources::recent().mib > 3400 {
            self.failure = Some("Teste interrompido pelo limite de memória".into());
            e.exit();
            return;
        }
        if time > Duration::from_secs(27 + if check.stage == 14 { check.hold } else { 0 }) {
            if let Some(p) = page {
                p.paint(Some(&snap("timeout")));
            }
            self.failure = Some(format!(
                "Etapa {} sem resposta, título {:?}, frames {}",
                check.stage,
                self.ui.active().label(),
                page.map_or(0, |p| p.frames())
            ));
            e.exit();
            return;
        }
        if check.players == 0 && check.stage >= 13 {
            self.check_suspension(&mut check, e);
            self.test = Some(check);
            return;
        }
        match check.stage {
            0 => {
                self.shell.paint(&mut self.ui, Some(&snap("nevoa")));
                self.act(e, Action::Panel(Panel::Updates));
                self.shell.paint(&mut self.ui, Some(&snap("atualizacoes")));
                for repeat in [false, true] {
                    assert!(self.shortcut(
                        e,
                        Key::Named(NamedKey::Escape),
                        ModifiersState::SHIFT,
                        repeat
                    ));
                    assert!(self.ui.model.show(Panel::Resources));
                }
                self.shell.paint(&mut self.ui, None);
            }
            1 if time.as_millis() > 1100 => {
                let reading = crate::resources::recent();
                assert!(reading.cpu.is_some_and(|pct| (0.0..=100.0).contains(&pct)));
                assert!(reading.available_mib.is_some());
                assert!(
                    reading
                        .system_cpu
                        .is_some_and(|pct| (0.0..=100.0).contains(&pct))
                );
                self.shell.paint(&mut self.ui, Some(&snap("recursos")));
                assert!(self.shortcut(
                    e,
                    Key::Named(NamedKey::Escape),
                    ModifiersState::empty(),
                    false
                ));
                assert!(self.ui.model.show(Panel::None));
                self.act(e, Action::Expand(true));
                self.shell.paint(&mut self.ui, Some(&snap("expanded")));
                self.act(e, Action::Expand(false));
                self.perform(e, Command::Go(network::ORBIT.into()));
            }
            2 | 4 if ready && time.as_millis() > 1350 => {
                let p = page.unwrap();
                p.paint(Some(&snap(if check.stage == 2 {
                    "orbita"
                } else {
                    "saturno"
                })));
                println!(
                    "site {:?} frames {} viewport {:?}",
                    self.ui.active().label(),
                    p.frames(),
                    p.area
                );
                p.context(PhysicalPosition::new(
                    (p.area.w / 2) as f64,
                    (p.area.h / 3) as f64,
                ));
            }
            3 if page.is_some_and(|p| p.pip.is_some()) && time.as_millis() > 700 => {
                let page = page.unwrap();
                page.paint(Some(&snap("pip1")));
                let _ = page
                    .pip
                    .as_ref()
                    .unwrap()
                    .request_inner_size(winit::dpi::LogicalSize::new(512., 288.));
                self.perform(e, Command::Open(network::SATURN.into()));
            }
            5 if page.is_some_and(|p| p.pip.is_some()) && time.as_millis() > 800 => {
                let page = page.unwrap();
                page.paint(Some(&snap("pip2")));
                assert_eq!(self.views.values().filter(|p| p.pip.is_some()).count(), 2);
                assert_eq!(self.ui.model.slots(), 23);
                println!(
                    "two native PiP windows, first size {:?}",
                    self.views[&1].area
                );
                self.perform(e, Command::ReturnVideo(id));
                self.act(e, Action::Panel(Panel::Notes));
                // A hidden test window can miss WM_PAINT. Use the normal layout
                // path before waiting for the resized Servo surface to render.
                self.render(e);
            }
            6 if self.ui.note_request.is_none()
                && self.ui.note_source.is_some()
                && time.as_millis() > 450 =>
            {
                let mark = self.ui.note_source.as_ref().unwrap();
                println!("note at {:?}", mark.seconds);
                if !mark.seconds.is_some_and(|s| s > 0.) {
                    self.failure = Some("O tempo do vídeo não avançou.".into());
                    e.exit();
                    return;
                }

                self.ui.note = "A sombra do planeta atravessa os anéis.".into();
                self.perform(e, Command::SaveNote);
            }
            7 if self.ui.note_request.is_none() && !self.ui.storage.profile.notes.is_empty() => {
                if let Err(error) = check.notes_snapshot(self, id) {
                    self.failure = Some(error);
                    e.exit();
                    return;
                }
                self.perform(e, Command::Favorite);
                self.perform(e, Command::SaveSession);
            }
            8 if !self.ui.storage.profile.sessions.is_empty() && self.ui.favorite() => {
                if !check.resumed {
                    check.resumed = true;
                    let link = self.ui.storage.profile.notes[0].page.clone().unwrap();
                    self.perform(e, Command::Follow(link));
                    self.ui.pages.get_mut(&id).unwrap().seconds = None;
                    self.capture(id, crate::page::Capture::Sample, None);
                    self.test = Some(check);
                    return;
                }
                if check.paused_seek == 0
                    && let Some(seconds) = check.samples.get(&id)
                {
                    let target = self.ui.storage.profile.notes[0]
                        .page
                        .as_ref()
                        .unwrap()
                        .seconds
                        .unwrap();
                    println!("seek requested {target:.2}s, reported {seconds:.2}s");
                    if (target - seconds).abs() > 1.0 {
                        self.failure = Some("Posição incorreta ao retomar".into());
                        e.exit();
                        return;
                    }
                } else if check.paused_seek == 0 {
                    self.test = Some(check);
                    return;
                }
                match check.verify_paused_seek(self) {
                    Ok(false) => {
                        self.test = Some(check);
                        return;
                    }
                    Err(reason) => {
                        self.failure = Some(reason);
                        e.exit();
                        return;
                    }
                    Ok(true) => {}
                }
                check.samples.clear();
                assert_eq!(self.ui.storage.profile.notes.len(), 1);
                assert_eq!(self.ui.storage.profile.sessions[0].pages.len(), 2);
                self.act(e, Action::Close(1));
                self.act(e, Action::New);
                assert_eq!(self.ui.model.slots(), 25);
                self.act(e, Action::Sleep(id));
                assert!(!self.views.contains_key(&id));
                let saved = &self.ui.storage.profile.sessions[0];
                assert_eq!(saved.selected, 1);
                assert_eq!(saved.pages[0].url, network::ORBIT);
                assert_eq!(saved.pages[1].url, network::SATURN);
                self.perform(e, Command::Restore(0));
                assert_eq!(self.views.len(), 1);
                assert_eq!(self.ui.active().url, network::SATURN);
                assert_eq!(
                    self.ui.model.current().filter(|t| t.sleeping == 1).count(),
                    2
                );
                self.act(e, Action::Panel(Panel::Agent));
            }
            9 if ready && time.as_millis() > 600 => {
                if !check.launched {
                    check.launched = true;
                    page.unwrap().script(
                        "window.getSelection().selectAllChildren(document.querySelector('h1'))",
                    );
                    self.perform(e, Command::Read);
                    self.test = Some(check);
                    return;
                }
                if self.ui.selection.is_empty() {
                    self.test = Some(check);
                    return;
                }
                assert_eq!(self.ui.selection, "Os anéis de Saturno");
                self.act(e, Action::Present);
                assert!(self.ui.selection.is_empty());
                assert!(self.shortcut(
                    e,
                    Key::Named(NamedKey::Escape),
                    ModifiersState::SHIFT,
                    false
                ));
                assert!(self.ui.model.show(Panel::None));
                assert_eq!(self.ui.model.session.presentation, 1);
                self.act(e, Action::Panel(Panel::Notes));
                assert!(self.ui.model.show(Panel::None));
                self.act(e, Action::Present);
                println!(
                    "session restored in order, local selection granted once, presentation cleared it"
                );
                if check.network {
                    self.perform(e, Command::Go("https://example.org/".into()));
                }
            }
            10 if !check.network
                || (ready
                    && self.ui.active().label().contains("Example Domain")
                    && self.ui.active().url.starts_with("https://example.org/")
                    && time.as_secs_f32() > 1.0) =>
            {
                if check.network {
                    page.unwrap().paint(Some(&snap("web")));
                    let title = self.ui.active().label();
                    println!("HTTPS {title:?}");
                }
                self.perform(e, Command::Go(network::PROBE.into()));
            }
            11 if ready && time.as_millis() > 450 => {
                let page = page.unwrap();
                let blocked = page.blocked();
                let visible = self.ui.active().blocked;
                let expected = if check.late_probe { 2 } else { 1 };
                if blocked != expected
                    || visible != expected
                    || self.ui.active().label() != "protegido"
                {
                    if time.as_secs() < 5 && blocked <= expected && visible <= expected {
                        self.test = Some(check);
                        return;
                    }
                    self.failure = Some(format!(
                        "Falha na proteção local. Esperado {expected}, motor {blocked}, painel {visible}"
                    ));
                    e.exit();
                    return;
                }
                println!("synthetic ad: {blocked} blocked, panel {visible}");
                if check.late_probe {
                    self.perform(e, Command::Shield);
                } else {
                    // The second request is made after load, without a title
                    // change or navigation to wake up the shield's counter.
                    page.script("(() => {const s=document.createElement('script'); s.src='https://ads.walden.invalid/tarde.js'; document.head.appendChild(s)})()");
                    check.late_probe = true;
                    check.since = Instant::now();
                    advance = false;
                }
            }
            12 if ready && time.as_millis() > 450 => {
                let blocked = page.unwrap().blocked();
                println!(
                    "site exception: {} blocked, page {:?}",
                    blocked,
                    self.ui.active().label()
                );
                if blocked != 0
                    || self.ui.active().blocked != 0
                    || self.ui.active().label() != "carregado"
                {
                    self.failure = Some("Falha na exceção local".into());
                    e.exit();
                    return;
                }
                if check.players > 0 {
                    self.act(e, Action::New);
                    self.act(e, Action::Close(id));
                } else {
                    let before = self.ui.model.tabs.len();
                    self.open_arguments(e, (1..=5).map(|n| format!("{}?aba-{n}", network::PROBE)));
                    let urls = self
                        .ui
                        .model
                        .current()
                        .rev()
                        .take(5)
                        .map(|t| self.ui.pages[&t.id].url.as_str())
                        .collect::<Vec<_>>();
                    assert_eq!(self.ui.model.tabs.len(), before + 4);
                    assert!(
                        urls.iter()
                            .enumerate()
                            .all(|(i, s)| s.ends_with(&format!("?aba-{}", 5 - i)))
                    );
                    println!("opened five ordered arguments");
                }
            }
            13 => {
                advance = false;
                let count = self.views.values().filter(|p| p.pip.is_some()).count();
                if count == check.players {
                    page.unwrap().paint(Some(&snap(&format!("pip{count}"))));
                    assert_eq!(self.ui.model.slots() as usize, 25 - count);
                    assert_eq!(
                        self.views
                            .values()
                            .filter_map(|p| p.pip.as_ref().map(|w| w.id()))
                            .collect::<std::collections::HashSet<_>>()
                            .len(),
                        count
                    );
                    check.samples.clear();
                    for (id, p) in &self.views {
                        check.painted.insert(*id, p.draws.get());
                    }
                    advance = true;
                } else if page.is_none() || page.is_some_and(|p| p.pip.is_some()) {
                    check.launched = false;
                    check.since = Instant::now();
                    println!(
                        "native windows {count}, {} MiB, draws {}",
                        crate::resources::recent().mib,
                        self.views.values().map(|p| p.draws.get()).sum::<u64>()
                    );
                    self.perform(
                        e,
                        Command::Open(
                            if count % 2 == 0 {
                                network::ORBIT
                            } else {
                                network::SATURN
                            }
                            .into(),
                        ),
                    );
                } else if !check.launched && ready && time.as_millis() > 285 {
                    check.launched = true;
                    let p = page.unwrap();
                    p.context(PhysicalPosition::new(
                        (p.area.w / 2) as f64,
                        (p.area.h / 3) as f64,
                    ));
                }
            }
            14 if time.as_secs() >= 3 => {
                let marker = check.folder.join("memory.txt");
                if !marker.exists() {
                    let reading = crate::resources::measure();
                    assert!(!reading.partial && reading.processes > 1);
                    std::fs::write(marker, format!("{} {}", reading.processes, reading.mib))
                        .unwrap();
                }
                advance = time.as_secs() >= check.hold - 2;
                if advance {
                    for id in self.views.keys() {
                        self.capture(*id, crate::page::Capture::Sample, None)
                    }
                }
            }
            15 if check.samples.len() == check.players && time.as_secs() >= 2 => {
                check.baseline = std::mem::take(&mut check.samples);
                for id in self.views.keys() {
                    self.capture(*id, crate::page::Capture::Sample, None)
                }
            }
            16 if check.samples.len() == check.players => {
                let steps = check
                    .samples
                    .iter()
                    .map(|(id, t)| playback_step(check.baseline[id], *t))
                    .collect::<Vec<_>>();
                let moving = steps
                    .iter()
                    .copied()
                    .filter(|t| (1.0..=3.0).contains(t))
                    .count();
                let min = steps.iter().copied().fold(f64::INFINITY, f64::min);
                let max = steps.iter().copied().fold(0., f64::max);
                println!("last 2s of playback: min {min:.3}s, max {max:.3}s");
                let min_draws = self
                    .views
                    .iter()
                    .map(|(id, p)| p.draws.get() - check.painted[id])
                    .min()
                    .unwrap_or(0);
                let target = check.players;
                println!("advancing players {moving}/{target}, min repaints {min_draws}");
                page.unwrap()
                    .paint(Some(&snap(&format!("pip{target}-late"))));
                if moving != target || min_draws == 0 {
                    self.failure = Some(format!(
                        "{moving}/{target} avançaram, mínimo de {min_draws} quadros"
                    ))
                }
                e.exit();
            }
            _ => advance = false,
        }
        if advance {
            check.next()
        }
        self.test = Some(check);
    }
}
