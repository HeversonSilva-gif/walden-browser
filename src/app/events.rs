use super::*;

#[derive(Clone, Copy)]
enum Target {
    Main,
    Player(Id),
    Page(Id),
}

// Only named application keys and single ASCII control chords cross the
// boundary. Text, AltGr, dead keys and committed IME stay with their owner.
fn key_route(
    session: &model::Session,
    logical: Key<&str>,
    mods: ModifiersState,
    mut key: domain::KeyFacts,
) -> domain::WindowPlan {
    let native = domain::WindowPlan {
        forward: 1,
        ..Default::default()
    };
    let name: &[u8] = match logical {
        _ if key.synthetic != 0 => &[],
        _ if key.released != 0 && key.floating == 0 => return native,
        Key::Named(NamedKey::Escape) => b"Escape",
        Key::Named(NamedKey::Space) if key.floating != 0 => b"Space",
        _ if key.floating != 0 => return native,
        Key::Character(s) if mods.control_key() && !mods.alt_key() && s.len() == 1 => s.as_bytes(),
        Key::Named(NamedKey::Tab) if mods.control_key() => b"Tab",
        Key::Named(NamedKey::PageUp) if mods.control_key() => b"PageUp",
        Key::Named(NamedKey::PageDown) if mods.control_key() => b"PageDown",
        Key::Named(NamedKey::Enter) if mods.control_key() => b"Enter",
        Key::Named(NamedKey::ArrowLeft) if mods.alt_key() => b"Left",
        Key::Named(NamedKey::ArrowRight) if mods.alt_key() => b"Right",
        Key::Named(NamedKey::F3) => b"F3",
        Key::Named(NamedKey::F5) => b"F5",
        Key::Named(NamedKey::F11) => b"F11",
        _ => return native,
    };
    key.control = mods.control_key().into();
    key.alt = mods.alt_key().into();
    key.shift = mods.shift_key().into();
    key.shift_only = (mods == ModifiersState::SHIFT).into();
    domain::window(
        session,
        domain::WindowFacts {
            target: if key.floating != 0 { 2 } else { 1 },
            event: 11,
            key,
            ..Default::default()
        },
        name,
    )
}

fn mouse_gesture(button: MouseButton, state: ElementState) -> u32 {
    match (button, state) {
        (MouseButton::Left, ElementState::Pressed) => 6,
        (MouseButton::Right, ElementState::Pressed) => 8,
        (MouseButton::Right, ElementState::Released) => 7,
        (MouseButton::Back, ElementState::Pressed) => 9,
        (MouseButton::Forward, ElementState::Pressed) => 10,
        (_, ElementState::Pressed) => 5,
        _ => 0,
    }
}

impl Browser {
    pub(crate) fn dispatch_key(
        &mut self,
        events: &ActiveEventLoop,
        logical: Key<&str>,
        modifiers: ModifiersState,
        mut key: domain::KeyFacts,
    ) -> bool {
        key.editing = self.ui.editor.address;
        key.home = self.ui.home().into();
        let route = key_route(&self.ui.model.session, logical, modifiers, key);
        if route.forward != 0 {
            return false;
        }
        let binding = route.binding;
        match binding.code {
            0 | 25 => return true,
            30 if key.floating == binding.arg && binding.arg != 0 => {
                if let Some(page) = self.views.get(&binding.arg) {
                    page.script(media::control(None, false));
                }
            }
            _ => {
                if let Some(cmd) = self.ui.route(binding, egui::Pos2::ZERO) {
                    self.perform(events, cmd);
                } else {
                    if route.focus != 0 && !self.testing {
                        desktop::focus(&self.shell.window);
                    }
                    self.pending.redraw = true;
                }
            }
        }
        true
    }

    fn event_target(&self, id: WindowId) -> Option<Target> {
        if id == self.shell.window.id() {
            return Some(Target::Main);
        }
        self.views.iter().find_map(|(&tab, page)| {
            if page.window.id() == id {
                Some(Target::Page(tab))
            } else if page.pip.as_ref().is_some_and(|window| window.id() == id) {
                Some(Target::Player(tab))
            } else {
                None
            }
        })
    }

    pub fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(target) = self.event_target(id) else {
            return;
        };
        let (kind, hidden) = match &event {
            WindowEvent::RedrawRequested => {
                return match target {
                    Target::Main => self.render(events),
                    Target::Player(tab) | Target::Page(tab) => self.views[&tab].repaint(),
                };
            }
            WindowEvent::ModifiersChanged(m) => {
                self.modifiers = m.state();
                (0, false)
            }
            WindowEvent::KeyboardInput {
                event: key,
                is_synthetic,
                ..
            } => {
                let floating = match target {
                    Target::Main => None,
                    Target::Player(tab) => Some(tab),
                    Target::Page(tab) => self.views[&tab].pip.as_ref().map(|_| tab),
                };
                let facts = domain::KeyFacts {
                    released: (!key.state.is_pressed()).into(),
                    synthetic: (*is_synthetic).into(),
                    floating: floating.unwrap_or_default(),
                    repeated: key.repeat.into(),
                    ..Default::default()
                };
                if self.dispatch_key(events, key.logical_key.as_ref(), self.modifiers, facts) {
                    return;
                }
                (0, false)
            }
            WindowEvent::CloseRequested => (1, false),
            WindowEvent::Occluded(hidden) => (2, *hidden),
            WindowEvent::Resized(size) => (3, size.width == 0 || size.height == 0),
            WindowEvent::ScaleFactorChanged { .. } => (4, false),
            WindowEvent::MouseInput { button, state, .. } => {
                (mouse_gesture(*button, *state), false)
            }
            _ => (0, false),
        };

        // Movement, wheel, IME and unreserved keys need no window-policy call.
        let route = if kind == 0 {
            Default::default()
        } else {
            let (window, was_hidden) = match target {
                Target::Main => (1, self.main_hidden),
                Target::Player(tab) => (2, self.views[&tab].pip_hidden),
                Target::Page(_) => (3, false),
            };
            domain::window(
                &self.ui.model.session,
                domain::WindowFacts {
                    target: window,
                    event: kind,
                    hidden: hidden.into(),
                    minimized: (matches!(target, Target::Main)
                        && kind == 3
                        && !hidden
                        && self.shell.window.is_minimized() == Some(true))
                    .into(),
                    was_hidden: was_hidden.into(),
                    ..Default::default()
                },
                &[],
            )
        };
        let forward = kind == 0 || route.forward != 0;
        match target {
            Target::Player(tab) => {
                if route.return_video != 0 {
                    self.return_pip(tab);
                } else if route.sync != 0 {
                    self.views.get_mut(&tab).unwrap().pip_hidden = route.hidden != 0;
                    self.pending.layout = true;
                }
            }
            Target::Main => {
                if route.exit_app != 0 {
                    self.before_leaving(events, 97, self.ui.model.active(), None);
                    return;
                }
                if route.sync != 0 {
                    self.main_hidden = route.hidden != 0;
                    self.pending.layout = true;
                }
                if route.redraw != 0 {
                    self.pending.redraw = true;
                }
                if route.focus != 0 && !self.testing {
                    desktop::focus(&self.shell.window);
                }
                if forward {
                    self.shell.event(&event);
                }
            }
            Target::Page(tab) => {
                if route.travel != 0 {
                    self.before_leaving(events, route.travel, tab, None);
                    self.pending.spin = true;
                    return;
                }
                let page = self.views.get_mut(&tab).unwrap();
                if route.resize != 0
                    && let WindowEvent::Resized(size) = &event
                {
                    if !page.visible || *size == page.gfx.size() {
                        return;
                    }
                    let _ = page.gfx.make_current();
                    page.view.resize(*size);
                    page.repaint();
                }
                if route.context != 0 {
                    page.context(page.cursor);
                }
                if route.focus != 0 && !self.testing {
                    desktop::focus(&page.window);
                }
                if forward {
                    input::forward(page, &event, self.modifiers);
                }
                self.pending.spin = true;
            }
        }
    }

    pub fn user_event(&mut self, events: &ActiveEventLoop, wake: Wake) {
        match wake {
            Wake::Updated(report, manual) => {
                let Some(done) = self.ui.updates.finish(
                    &self.ui.model.session,
                    report,
                    manual,
                    crate::updates::now(),
                ) else {
                    return;
                };
                if let Some(checked) = done.checked {
                    self.ui.storage.profile.last_update_check = checked;
                    self.ui.save();
                }
                if let Some(notice) = done.notice {
                    self.ui.toast(notice);
                }
            }
            Wake::Servo => {
                self.waker.1.store(false, Ordering::Release);
                self.pending.spin = true;
                return;
            }
            Wake::Repaint(at) => {
                self.shell.schedule(at);
                return;
            }
            Wake::Document(id, instance) => {
                self.changed(id, instance);
                return;
            }
            Wake::Permission(id, instance, feature, origin) => {
                self.record_permission_denial(id, instance, feature, origin);
            }
            Wake::Refused(id, instance, text) => {
                if self
                    .views
                    .get(&id)
                    .is_some_and(|page| page.instance() == instance)
                {
                    self.ui.toast(text);
                }
            }
            Wake::Context(id, generation, ticket, p, ix) => {
                let Some(elapsed_ns) = self
                    .views
                    .get(&id)
                    .and_then(|page| page.take_context(ticket))
                else {
                    return;
                };
                let now_ns = self.ui.model.clock();
                if self
                    .ui
                    .model
                    .player_event(domain::PlayerEvent {
                        kind: 1,
                        reply: self.reply(id, generation),
                        elapsed_ns,
                        // A hora veio do pedido (o menu guarda o Instant da
                        // abertura; take_context devolve o decorrido): a
                        // janela do gate mede a demora real.
                        now_ns: now_ns.saturating_sub(elapsed_ns),
                        ..Default::default()
                    })
                    .menu
                    == 0
                {
                    return;
                }
                self.show_context(events, id, p, ix, ticket);
            }
            Wake::Float(id, g, ticket, pedido_ns, ok) => {
                self.float(events, id, g, ticket, pedido_ns, ok)
            }
            Wake::Located(event, text) => self.locate_event(event, text),
            Wake::Exported(text) => {
                // Sucesso e falha aparecem na tela (a release não tem
                // console); cancelar não emite evento nenhum.
                self.ui.toast(text)
            }
            Wake::Captured(id, g, kind, link) => self.captured(events, id, g, kind, link),
            Wake::Selection(id, generation, ticket, pedido_ns, text) => self.exchange(
                model::LocalEvent {
                    id,
                    generation,
                    ticket,
                    kind: op::CONSUME,
                    empty: text.trim().is_empty().into(),
                    // A hora veio do pedido (carimbada na emissão, junto do
                    // ticket): a janela do gate mede a demora real.
                    now_ns: pedido_ns,
                    ..Default::default()
                },
                Some(text),
            ),
            Wake::Answer(id, ticket, pedido_ns, text) => self.exchange(
                model::LocalEvent {
                    id,
                    ticket,
                    kind: 2,
                    // Mesma regra: a hora do pedido, não a da chegada.
                    now_ns: pedido_ns,
                    ..Default::default()
                },
                Some(text),
            ),
        }
        self.pending.redraw = true;
    }

    pub fn wait(&mut self, events: &ActiveEventLoop) {
        if self.test.is_some() {
            self.tick_check(events);
            self.flush();
        }
        if events.exiting() {
            events.set_control_flow(ControlFlow::Poll);
            return;
        }
        let now = Instant::now();
        self.pending_frames.clear();
        self.pending_frames.extend(
            self.surfaces
                .iter()
                .filter_map(|row| self.views.get(&row.id)?.pending_frame(now)),
        );
        let plan = self.ui.model.deadline(
            now,
            self.shell.next,
            self.ui.updates.next,
            self.pending_session
                .as_ref()
                .map(|save| (save.started, save.plan.space)),
            &mut self.pending_frames,
        );
        if plan.journal != 0 {
            self.ui.journal_action(167, 0);
            self.pending.redraw = true;
        }
        if plan.locate != 0 {
            self.find_action(120);
        }
        if plan.leave != 0 {
            self.gesture(events, 100, 0, 0);
            if events.exiting() {
                return;
            }
        }
        if plan.sweep != 0 {
            self.gesture(events, 65, 0, self.ui.model.batch.series);
        }
        if plan.review != 0 {
            self.act(events, Action::panel(Panel::Resources));
        }
        if plan.retire_players != 0 {
            self.release_players();
        }
        if plan.player_notice != 0 {
            self.ui
                .toast("A página demorou para destacar o vídeo. Tente novamente.");
        }
        if plan.stop_chat != 0 {
            self.ui.stop_job();
        }
        if plan.finish_save != 0 {
            self.finish_session(plan.clear_label != 0);
        }
        if plan.redraw != 0 {
            if self.shell.next.is_some_and(|t| t <= now) {
                self.shell.next = None;
            }
            self.pending.redraw = true;
        }
        if plan.check != 0 {
            self.ui
                .updates
                .check(&self.ui.model.session, &self.waker.0, false);
        }
        self.flush();
        let recorder = &mut self.ui.model.timing.active;
        for frame in &self.pending_frames {
            if (frame.paint != 0 || (frame.probe.refresh != 0 && recorder.is_some()))
                && let Some(page) = self.views.get_mut(&frame.id)
            {
                page.observed_paint(frame, now, recorder.as_deref_mut());
            }
        }
        if let Some(rec) = recorder {
            rec.flush();
        }
        let ns = if self.test.is_some() {
            plan.next_ns.min(32_000_000)
        } else {
            plan.next_ns
        };
        let deadline = (ns != u64::MAX).then(|| now + std::time::Duration::from_nanos(ns));
        events.set_control_flow(deadline.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ElementState::{Pressed, Released};
    fn key(
        key: Key<&str>,
        mods: ModifiersState,
        state: ElementState,
        synthetic: bool,
        floating: bool,
    ) -> (u32, u32, u32) {
        let session = model::Session {
            active: 3,
            panel: 1,
            ..Default::default()
        };
        let result = key_route(
            &session,
            key,
            mods,
            domain::KeyFacts {
                released: (!state.is_pressed()).into(),
                synthetic: synthetic.into(),
                floating: if floating { 3 } else { 0 },
                ..Default::default()
            },
        );
        (result.forward, result.binding.code, result.binding.arg)
    }
    const NATIVE: (u32, u32, u32) = (1, 0, 0);
    const CONSUMED: (u32, u32, u32) = (0, 0, 0);

    #[test]
    fn typing_altgr_and_unmodified_navigation_stay_in_the_native_window() {
        let plain = ModifiersState::empty();
        let ctrl = ModifiersState::CONTROL;
        let altgr = ctrl | ModifiersState::ALT;
        for text in ["a", "ç", "t", "+", "日本語", "Escape", " "] {
            for mods in [plain, altgr] {
                assert_eq!(
                    key(Key::Character(text), mods, Pressed, false, false),
                    NATIVE
                );
            }
        }
        for text in ["é", "Space", "Escape", "🦉"] {
            assert_eq!(
                key(Key::Character(text), ctrl, Pressed, false, false),
                NATIVE
            );
        }
        for name in [
            NamedKey::Tab,
            NamedKey::Space,
            NamedKey::Enter,
            NamedKey::ArrowLeft,
            NamedKey::ArrowRight,
        ] {
            assert_eq!(key(Key::Named(name), plain, Pressed, false, false), NATIVE);
        }
        assert_eq!(
            key(Key::Character("t"), ctrl, Pressed, false, false),
            (0, 1, 0)
        );
        assert_eq!(
            key(Key::Named(NamedKey::Enter), ctrl, Pressed, false, false),
            (0, 29, 0)
        );
        assert_eq!(
            key(Key::Named(NamedKey::Tab), ctrl, Released, false, false),
            NATIVE
        );
        assert_eq!(
            key(Key::Named(NamedKey::PageDown), altgr, Pressed, false, false),
            NATIVE
        );
    }

    #[test]
    fn player_key_ups_and_synthetic_presses_do_not_escape_to_servo_or_the_shell() {
        let ctrl = ModifiersState::CONTROL;
        for floating in [true, false] {
            for state in [Pressed, Released] {
                assert_eq!(
                    key(Key::Character("w"), ctrl, state, true, floating),
                    CONSUMED
                );
                assert_eq!(
                    key(Key::Named(NamedKey::Escape), ctrl, state, true, floating),
                    CONSUMED
                );
            }
        }
        for (name, code) in [(NamedKey::Space, 30), (NamedKey::Escape, 20)] {
            assert_eq!(
                key(Key::Named(name), ctrl, Pressed, false, true),
                (0, code, 3)
            );
            assert_eq!(key(Key::Named(name), ctrl, Released, false, true), CONSUMED);
        }
        assert_eq!(key(Key::Character("w"), ctrl, Pressed, false, true), NATIVE);
        assert_eq!(
            key(Key::Named(NamedKey::F5), ctrl, Pressed, false, true),
            NATIVE
        );
    }

    #[test]
    fn mouse_gestures_reach_the_existing_window_and_history_abis_once_per_click() {
        let page = |button, state| {
            domain::window(
                &model::Session::default(),
                domain::WindowFacts {
                    target: 3,
                    event: mouse_gesture(button, state),
                    ..Default::default()
                },
                &[],
            )
        };
        for (button, verb) in [(MouseButton::Back, 94), (MouseButton::Forward, 95)] {
            assert_eq!(page(button, Pressed).travel, verb);
            assert_eq!(mouse_gesture(button, Released), 0);

            let mut m = model::Model::new(false);
            let mut target = model::leaving::Snapshot {
                id: m.active(),
                back: 1,
                forward: 1,
                generation: 13,
                ready: 1,
                ..Default::default()
            };
            let request = model::leaving::Event {
                kind: verb,
                id: m.active(),
                ..Default::default()
            };
            assert_eq!(m.inspect(&[target], &[target], request).probe, target.id);
            let reply = model::leaving::Event {
                kind: 2,
                current: 13,
                id: target.id,
                generation: 13,
                ticket: m.leaving.ticket,
                ..Default::default()
            };
            assert_eq!(m.inspect(&[target], &[target], reply).run, verb);
            target.floating = 1;
            assert_eq!(m.inspect(&[target], &[target], request).run, 0);
        }
        let press = page(MouseButton::Right, Pressed);
        assert_eq!((press.focus, press.context, press.forward), (0, 0, 0));
        let release = page(MouseButton::Right, Released);
        assert_eq!((release.context, release.forward), (1, 0));
        let left = page(MouseButton::Left, Pressed);
        assert_eq!((left.focus, left.forward), (1, 1));
        let middle = page(MouseButton::Middle, Pressed);
        assert_eq!((middle.focus, middle.forward), (0, 1));
    }
}
