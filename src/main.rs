#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod agent;
mod app;
mod art;
mod chrome;
mod desktop;
mod dpapi;
mod input;
#[cfg(test)]
mod interaction_tests;
mod isolation;
mod media;
mod model;
mod network;
mod page;
mod panels;
mod permissions;
mod resources;
mod smoke;
mod store;
mod ui;
mod updates;
mod window;

use app::Browser;
use model::Id;
use page::Capture;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalPosition,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    window::WindowId,
};

#[derive(Debug)]
enum Wake {
    Servo,
    Repaint(Instant),
    Document(Id, u64),
    // A first permission denial from a live page: the delegate already
    // denied it; the host records the decision so the panel can show it.
    Permission(Id, u64, u32, String),
    // The engine refused a navigation the rule flagged as a probable
    // download: the delegate already cancelled the load; the host shows
    // why nothing happened, in the user's language.
    // A recusa da navegação suspeita de download (e a dispensa da segunda
    // tentativa, que passa com aviso): a mensagem sai na tela — a release
    // não tem console.
    Refused(Id, u64, String),
    Context(Id, u64, u64, PhysicalPosition<f64>, Option<u32>),
    Float(Id, u64, u64, u64, bool),
    Selection(Id, u64, u64, u64, String),
    Answer(Id, u64, u64, String),
    Captured(Id, u64, Capture, store::Link),
    Located(model::locate::Event, String),
    Updated(updates::Report, bool),
    // O resultado da exportação da página como imagem (diálogo gravou em
    // thread própria): o aviso sai na tela quando o laço da interface
    // recebe o evento — a release não tem console.
    Exported(String),
}

#[derive(Clone)]
struct Waker(EventLoopProxy<Wake>, Arc<AtomicBool>);
impl servo::EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn servo::EventLoopWaker> {
        Box::new(self.clone())
    }
    fn wake(&self) {
        if !self.1.swap(true, Ordering::AcqRel) {
            let _ = self.0.send_event(Wake::Servo);
        }
    }
}

struct App {
    proxy: EventLoopProxy<Wake>,
    browser: Option<Browser>,
    error: Option<String>,
    restart: Option<std::path::PathBuf>,
}
impl ApplicationHandler<Wake> for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.browser.is_none() {
            match Browser::new(events, self.proxy.clone()) {
                Ok(browser) => self.browser = Some(browser),
                Err(e) => {
                    self.error = Some(e);
                    events.exit()
                }
            }
        }
    }
    fn window_event(&mut self, e: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let Some(b) = self.browser.as_mut() {
            b.window_event(e, id, event);
            b.flush();
        }
    }
    fn user_event(&mut self, e: &ActiveEventLoop, event: Wake) {
        if let Some(b) = self.browser.as_mut() {
            b.user_event(e, event);
            b.flush();
        }
    }
    fn about_to_wait(&mut self, e: &ActiveEventLoop) {
        if let Some(b) = self.browser.as_mut() {
            b.wait(e)
        }
    }
    fn exiting(&mut self, _: &ActiveEventLoop) {
        if let Some(mut b) = self.browser.take() {
            self.error = b.failure.take();
            self.restart = b.restart.take();
            b.close();
        }
    }
}

fn main() -> Result<(), String> {
    isolation::configure_libraries()
        .map_err(|e| format!("Falha ao configurar bibliotecas. {e}"))?;
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .map_err(|_| "Falha em TLS")?;
    // Servo launches the same binary for script/layout. A renderer must never
    // open the UI profile, start an update or treat its IPC token as a URL.
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--content-process")) {
        let mut args = std::env::args_os().skip(2);
        let token = args
            .next()
            .and_then(|a| a.into_string().ok())
            .filter(|t| !t.is_empty() && t.len() <= 512 && args.next().is_none())
            .ok_or("Parâmetros do processo de conteúdo inválidos")?;
        isolation::restrict_content().map_err(|e| format!("Falha na proteção do processo. {e}"))?;
        // Provas da PoC AppContainer (Entrega 1): inofensivas fora do caminho
        // experimental e inofensivas mesmo dentro dele.
        isolation::poc_provas_conteudo();
        servo::run_content_process(token);
        return Ok(());
    }
    // Interface: garante ao AppContainer do conteúdo a leitura/execução da
    // pasta de instalação (Frente A, Entrega 2) antes de qualquer lançamento.
    // A falha fica registrada e segue: em C:\Program Files a concessão nem é
    // necessária ("Todos os pacotes de aplicativos" já lê por herança); se o
    // conteúdo não subir, o tempo limite do canal de bootstrap mostra o erro.
    isolation::conceder_leitura_instalacao();
    // Publica o descritor de segurança do canal de bootstrap (IpcOneShotServer
    // do ipc-channel remendado): dá ao contêiner do conteúdo leitura/gravação
    // no pipe, sem o que o canal responde 0x80070005 ao conteúdo.
    isolation::publicar_sdl_do_canal();
    let event_loop = EventLoop::<Wake>::with_user_event()
        .build()
        .map_err(|e| e.to_string())?;
    let mut app = App {
        proxy: event_loop.create_proxy(),
        browser: None,
        error: None,
        restart: None,
    };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
    if let Some(error) = app.error {
        return Err(error);
    }
    if let Some(exe) = app.restart {
        std::process::Command::new(&exe)
            .current_dir(exe.parent().unwrap())
            .spawn()
            .map_err(|e| format!("Falha ao reabrir o Walden. {e}"))?;
    }
    Ok(())
}
