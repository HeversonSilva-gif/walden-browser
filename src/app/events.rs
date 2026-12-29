use super::*;

impl Browser {
    pub(crate) fn shortcut(
        &mut self,
        events: &ActiveEventLoop,
        key: Key<&str>,
        modifiers: ModifiersState,
        repeat: bool,
    ) -> bool {
        let ctrl = modifiers.control_key();
        let alt = modifiers.alt_key();
        let shift = modifiers.shift_key();
        let id = self.ui.model.active();
        let cmd = match key {
            Key::Character(s) if ctrl => match s.to_ascii_lowercase().as_str() {
                "l" => {
                    self.ui.begin_address();
                    desktop::focus(&self.shell.window);
                    self.shell.window.request_redraw();
                    return true;
                }
                "k" if shift => Command::Act(Action::Panel(Panel::Search)),
                "k" => {
                    desktop::focus(&self.shell.window);
                    if self.ui.home() {
                        self.ui.home_focus = true;
                        self.ui.address_editing = false;
                    } else {
                        self.ui.begin_address()
                    }
                    self.shell.window.request_redraw();
                    return true;
                }
                "t" if shift => Command::UndoClose,
                "t" => Command::Act(Action::New),
                "w" => Command::Act(Action::Close(id)),
                "b" => Command::Act(Action::Expand(self.ui.model.session.expanded == 0)),
                "n" if shift => Command::Act(Action::Panel(Panel::Notes)),
                "a" if shift => Command::Act(Action::Panel(Panel::Agent)),
                "d" => Command::Favorite,
                "r" => Command::Reload,
                "+" | "=" => Command::Zoom(0.1),
                "-" => Command::Zoom(-0.1),
                "0" => Command::Zoom(0.),
                _ => return false,
            },
            Key::Named(NamedKey::Tab) if ctrl => Command::Act(Action::Cycle(shift)),
            Key::Named(NamedKey::Enter) if ctrl && self.ui.model.show(Panel::Notes) => {
                Command::SaveNote
            }
            Key::Named(NamedKey::ArrowLeft) if alt => Command::History(-1),
            Key::Named(NamedKey::ArrowRight) if alt => Command::History(1),
            Key::Named(NamedKey::F5) => Command::Reload,
            Key::Named(NamedKey::F11) => Command::Act(Action::Focus),
            Key::Named(NamedKey::Escape) if modifiers == ModifiersState::SHIFT => {
                if repeat {
                    return true;
                }
                Command::Act(Action::Panel(Panel::Resources))
            }
            Key::Named(NamedKey::Escape) if self.ui.model.session.focus == 1 => {
                Command::Act(Action::Focus)
            }
            Key::Named(NamedKey::Escape) if self.ui.address_editing => {
                self.ui.address_editing = false;
                self.ui.address_focus = false;
                self.shell.window.request_redraw();
                return true;
            }
            Key::Named(NamedKey::Escape) if !self.ui.model.show(Panel::None) => {
                Command::Act(Action::Panel(Panel::None))
            }
            Key::Named(NamedKey::Escape) if self.ui.model.session.presentation == 1 => {
                Command::Act(Action::Present)
            }
            _ => return false,
        };
        self.perform(events, cmd);
        true
    }

    pub fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let main = id == self.shell.window.id();
        if let WindowEvent::ModifiersChanged(m) = &event {
            self.modifiers = m.state();
        }
        let pip = self
            .views
            .iter()
            .find(|(_, p)| p.pip.as_ref().is_some_and(|w| w.id() == id))
            .map(|(k, _)| *k);
        if let Some(tab) = pip {
            match event {
                WindowEvent::CloseRequested => self.return_pip(tab),
                WindowEvent::Occluded(hidden) => {
                    self.views.get_mut(&tab).unwrap().pip_hidden = hidden;
                    self.sync();
                }
                WindowEvent::Resized(size) => {
                    self.views.get_mut(&tab).unwrap().pip_hidden =
                        size.width == 0 || size.height == 0;
                    self.sync();
                }
                WindowEvent::ScaleFactorChanged { .. } => self.sync(),
                WindowEvent::RedrawRequested => self.views[&tab].repaint(),
                _ => (),
            }
            return;
        }
        let target = if main {
            None
        } else {
            self.views
                .iter()
                .find(|(_, p)| p.window.id() == id)
                .map(|(k, _)| *k)
        };
        if !main && target.is_none() {
            return;
        }
        if let WindowEvent::KeyboardInput {
            event: key,
            is_synthetic: false,
            ..
        } = &event
            && key.state == ElementState::Pressed
        {
            if let Some(tab) = target
                && self.views[&tab].pip.is_some()
            {
                match key.logical_key.as_ref() {
                    Key::Named(NamedKey::Escape) => {
                        self.return_pip(tab);
                        return;
                    }
                    Key::Named(NamedKey::Space) => {
                        self.views[&tab].script(media::control(0, false));
                        return;
                    }
                    _ => (),
                }
            } else if self.shortcut(events, key.logical_key.as_ref(), self.modifiers, key.repeat) {
                return;
            }
        }
        if main {
            match event {
                WindowEvent::CloseRequested => {
                    events.exit();
                    return;
                }
                WindowEvent::RedrawRequested => {
                    self.render(events);
                    return;
                }
                WindowEvent::Occluded(hidden) => {
                    self.main_hidden = hidden;
                    self.sync();
                    if !hidden {
                        self.shell.window.request_redraw();
                    }
                }
                WindowEvent::Resized(size) => {
                    let hidden = size.width == 0
                        || size.height == 0
                        || self.shell.window.is_minimized() == Some(true);
                    if self.main_hidden != hidden {
                        self.main_hidden = hidden;
                        self.sync();
                    }
                    if !hidden {
                        self.shell.window.request_redraw()
                    }
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    ..
                } => desktop::focus(&self.shell.window),
                _ => (),
            }
            self.shell.event(&event);
        } else if let Some(tab) = target {
            let page = self.views.get_mut(&tab).unwrap();
            match event {
                WindowEvent::RedrawRequested => page.repaint(),
                WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                    let _ = page.gfx.make_current();
                    if size != page.gfx.size() {
                        page.view.resize(size)
                    }
                }
                WindowEvent::MouseInput {
                    button: MouseButton::Right,
                    state: ElementState::Released,
                    ..
                } => page.context(page.cursor),
                WindowEvent::MouseInput {
                    button: MouseButton::Left,
                    state: ElementState::Pressed,
                    ..
                } => {
                    desktop::focus(&page.window);
                    input::forward(page, &event, self.modifiers);
                }
                _ => input::forward(page, &event, self.modifiers),
            }
            self.spin();
        }
    }

    pub fn user_event(&mut self, events: &ActiveEventLoop, wake: Wake) {
        let latest = |tab: &Id, generation| {
            self.views
                .get(tab)
                .is_some_and(|p| p.generation() == generation)
        };
        match wake {
            Wake::Updated(report, manual) => {
                self.ui.updates.busy = false;
                let checked = crate::updates::now();
                if report.kind != "error" {
                    self.ui.storage.profile.last_update_check = checked;
                    self.ui.save();
                }
                if self.ui.model.session.presentation == 0
                    && (report.kind == "ready" || (manual && !self.ui.model.show(Panel::Updates)))
                {
                    self.ui.toast(report.detail.clone());
                }
                self.ui.updates.report = Some(report);
                self.ui
                    .updates
                    .schedule(!self.ui.storage.profile.manual_updates, checked);
            }
            Wake::Servo => {
                self.waker.1.store(false, Ordering::Release);
                self.spin();
                return;
            }
            Wake::Repaint(at) => {
                self.shell.schedule(at);
                return;
            }
            Wake::Navigation(id) => {
                self.revoke(id);
                if let Some(info) = self.ui.pages.get_mut(&id) {
                    info.icon = None;
                }
                if self.views.get(&id).is_some_and(|p| p.pip.is_some()) {
                    self.return_pip(id)
                }
                self.changed(id);
            }
            Wake::Failed(id) => {
                self.remove_view(id);
                self.ui.model.apply(Action::Return(id));
                if let Some(info) = self.ui.pages.get_mut(&id) {
                    info.failed = true;
                    info.loading = false;
                }
            }
            Wake::Changed(id) => {
                if let Some(page) = self.views.get(&id) {
                    page.acknowledge();
                }
                self.changed(id);
            }
            Wake::Context(id, g, p, ix) if latest(&id, g) => self.show_context(events, id, p, ix),
            Wake::Float(id, g, ok) if latest(&id, g) => self.float(events, id, ok),
            Wake::Captured(id, g, kind, link) => self.captured(id, g, kind, link),
            Wake::Selection(id, g, rev, s)
                if rev == self.rev
                    && latest(&id, g)
                    && self.ui.model.active() == id
                    && self.ui.model.show(Panel::Agent) =>
            {
                if s.is_empty() {
                    self.ui
                        .toast("Selecione um trecho da página antes de permitir a leitura.")
                }
                self.ui.selection = s;
            }
            Wake::Answer(id, rev, s)
                if self.rev == rev
                    && self.ui.model.active() == id
                    && self.ui.model.show(Panel::Agent) =>
            {
                self.ui.busy = false;
                self.ui.answer = s
            }
            _ => return,
        }
        self.shell.window.request_redraw();
    }

    pub fn wait(&mut self, events: &ActiveEventLoop) {
        if self.test.is_some() {
            self.tick_check(events);
        }
        if events.exiting() {
            events.set_control_flow(ControlFlow::Poll);
            return;
        }
        let now = Instant::now();
        if self.shell.next.is_some_and(|due| due <= now) {
            self.shell.next = None;
            self.shell.window.request_redraw()
        }
        let mut deadline = self.shell.next;
        if let Some(due) = self.ui.updates.next {
            if due <= now {
                self.ui.updates.check(&self.waker.0, false);
                if self.ui.model.show(Panel::Updates) {
                    self.shell.window.request_redraw();
                }
            } else {
                deadline = Some(deadline.map_or(due, |t| t.min(due)));
            }
        }
        if self.test.is_some() {
            deadline = Some(now + std::time::Duration::from_millis(32))
        }
        let videos = 25 - self.ui.model.slots();
        for page in self.views.values() {
            if let Some(at) = page.draw_due(now, videos) {
                deadline = Some(deadline.map_or(at, |d| d.min(at)));
            }
        }
        events.set_control_flow(deadline.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}
