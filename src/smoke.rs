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
use winit::{dpi::PhysicalPosition, event_loop::ActiveEventLoop};

pub struct Smoke {
    pub folder: PathBuf,
    pub stage: u8,
    pub since: Instant,
    pub network: bool,
    pub stress: bool,
    pub install: bool,
    pub samples: std::collections::HashMap<u32, f64>,
    baseline: std::collections::HashMap<u32, f64>,
    painted: std::collections::HashMap<u32, u64>,
    launched: bool,
    resumed: bool,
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
        let stress = flags.iter().any(|a| a == "--stress");
        Ok(Some(Self {
            folder,
            stage: 0,
            since: Instant::now(),
            network,
            stress,
            install,
            samples: Default::default(),
            baseline: Default::default(),
            painted: Default::default(),
            launched: false,
            resumed: false,
        }))
    }
    pub fn context(&mut self, index: Option<u32>) -> Option<Menu> {
        println!("hit-test video {index:?}");
        index.map(|_| Menu::Pip)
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
        if time > Duration::from_secs(27) {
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
        match check.stage {
            0 => {
                self.shell.paint(&mut self.ui, Some(&snap("nevoa")));
                self.act(e, Action::Panel(Panel::Updates));
                self.shell.paint(&mut self.ui, Some(&snap("atualizacoes")));
                self.act(e, Action::Panel(Panel::None));
                self.act(e, Action::Expand(true));
            }
            1 => {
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
                if let Some(seconds) = check.samples.get(&id) {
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
                } else {
                    self.test = Some(check);
                    return;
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
                let blocked = page.unwrap().blocked();
                println!(
                    "synthetic ad: {} blocked, page {:?}",
                    blocked,
                    self.ui.active().label()
                );
                if blocked == 0 || self.ui.active().label() != "protegido" {
                    self.failure = Some("Falha ao bloquear o recurso local".into());
                    e.exit();
                    return;
                }
                self.perform(e, Command::Shield);
            }
            12 if ready && time.as_millis() > 450 => {
                let blocked = page.unwrap().blocked();
                println!(
                    "site exception: {} blocked, page {:?}",
                    blocked,
                    self.ui.active().label()
                );
                if blocked != 0 || self.ui.active().label() != "carregado" {
                    self.failure = Some("Falha na exceção local".into());
                    e.exit();
                    return;
                }
                if check.stress {
                    self.act(e, Action::New);
                    self.act(e, Action::Close(id));
                } else {
                    let before = self.ui.model.tabs.len();
                    self.open_arguments(
                        e,
                        (1..=5).map(|n| format!("https://midia.walden.invalid/aba-{n}")),
                    );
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
                            .all(|(i, s)| s.ends_with(&format!("/aba-{}", 5 - i)))
                    );
                    println!("opened five ordered arguments");
                    e.exit();
                }
            }
            13 => {
                advance = false;
                let count = self.views.values().filter(|p| p.pip.is_some()).count();
                if count == 25 {
                    page.unwrap().paint(Some(&snap("pip25")));
                    assert_eq!(self.ui.model.slots(), 0);
                    assert_eq!(
                        self.views
                            .values()
                            .filter_map(|p| p.pip.as_ref().map(|w| w.id()))
                            .collect::<std::collections::HashSet<_>>()
                            .len(),
                        25
                    );
                    for (id, p) in &self.views {
                        check.painted.insert(*id, p.draws.get());
                        self.capture(*id, crate::page::Capture::Sample, None)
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
            14 if check.samples.len() == 25 && time.as_secs() >= 3 && time.as_secs() < 6 => {
                let marker = check.folder.join("memory.txt");
                if !marker.exists() {
                    let reading = crate::resources::measure();
                    assert!(!reading.partial && reading.processes > 1);
                    std::fs::write(marker, format!("{} {}", reading.processes, reading.mib))
                        .unwrap();
                }
                advance = false;
            }
            14 if check.samples.len() == 25 && time.as_secs() >= 6 => {
                check.baseline = std::mem::take(&mut check.samples);
                for id in self.views.keys() {
                    self.capture(*id, crate::page::Capture::Sample, None)
                }
            }
            15 if check.samples.len() == 25 => {
                let moving = check
                    .samples
                    .iter()
                    .filter(|(id, t)| (**t - check.baseline[*id]).abs() > 0.05)
                    .count();
                let min_draws = self
                    .views
                    .iter()
                    .map(|(id, p)| p.draws.get() - check.painted[id])
                    .min()
                    .unwrap_or(0);
                println!("advancing players {moving}/25, min repaints {min_draws}");
                page.unwrap().paint(Some(&snap("pip25-late")));
                if moving != 25 || min_draws == 0 {
                    self.failure = Some(format!(
                        "{moving}/25 avançaram, mínimo de {min_draws} quadros"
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
