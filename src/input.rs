//! Map winit events to Servo. Reserved shortcuts are handled by the shell first.
use crate::page::Page;
use servo::{
    Code, InputEvent, Key, KeyState, KeyboardEvent, Location, Modifiers, MouseButton,
    MouseButtonAction, MouseButtonEvent, MouseMoveEvent, NamedKey, WheelDelta, WheelEvent,
    WheelMode,
};
use webrender_api::units::DevicePoint;
use winit::{
    event::{ElementState, MouseButton as Button, MouseScrollDelta, WindowEvent},
    keyboard::{Key as WKey, ModifiersState, NamedKey as WK, PhysicalKey},
};

fn modifiers(m: ModifiersState) -> Modifiers {
    let mut out = Modifiers::default();
    out.set(Modifiers::CONTROL, m.control_key());
    out.set(Modifiers::SHIFT, m.shift_key());
    out.set(Modifiers::ALT, m.alt_key());
    out.set(Modifiers::META, m.super_key());
    out
}

pub fn forward(page: &mut Page, event: &WindowEvent, mods: ModifiersState) {
    let point =
        |p: winit::dpi::PhysicalPosition<f64>| DevicePoint::new(p.x as f32, p.y as f32).into();
    let input = match event {
        WindowEvent::CursorMoved { position, .. } => {
            page.cursor = *position;
            InputEvent::MouseMove(MouseMoveEvent::new(point(*position)))
        }
        WindowEvent::MouseInput { state, button, .. } => {
            let btn = match button {
                Button::Left => MouseButton::Primary,
                Button::Middle => MouseButton::Auxiliary,
                Button::Right => return,
                Button::Back => {
                    if state.is_pressed() {
                        page.view.go_back(1);
                    }
                    return;
                }
                Button::Forward => {
                    if state.is_pressed() {
                        page.view.go_forward(1);
                    }
                    return;
                }
                Button::Other(id) => MouseButton::Other(*id),
            };
            let action = if state.is_pressed() {
                MouseButtonAction::Down
            } else {
                MouseButtonAction::Up
            };
            InputEvent::MouseButton(MouseButtonEvent::new(action, btn, point(page.cursor)))
        }
        WindowEvent::MouseWheel { delta, .. } => {
            let (x, y) = match delta {
                MouseScrollDelta::LineDelta(x, y) => (*x as f64 * 62., *y as f64 * 62.),
                MouseScrollDelta::PixelDelta(d) => (d.x, d.y),
            };
            InputEvent::Wheel(WheelEvent::new(
                WheelDelta {
                    x,
                    y,
                    z: 0.,
                    mode: WheelMode::DeltaPixel,
                },
                point(page.cursor),
                modifiers(mods),
            ))
        }
        WindowEvent::KeyboardInput {
            event,
            is_synthetic: false,
            ..
        } => {
            let key = match event.logical_key.as_ref() {
                WKey::Character(s) => Key::Character(s.into()),
                WKey::Named(name) => Key::Named(match name {
                    WK::Space => return send_space(page, mods, event.state),
                    WK::Backspace => NamedKey::Backspace,
                    WK::Enter => NamedKey::Enter,
                    WK::Tab => NamedKey::Tab,
                    WK::Escape => NamedKey::Escape,
                    WK::Delete => NamedKey::Delete,
                    WK::ArrowDown => NamedKey::ArrowDown,
                    WK::ArrowUp => NamedKey::ArrowUp,
                    WK::ArrowRight => NamedKey::ArrowRight,
                    WK::ArrowLeft => NamedKey::ArrowLeft,
                    WK::Home => NamedKey::Home,
                    WK::End => NamedKey::End,
                    WK::PageDown => NamedKey::PageDown,
                    WK::PageUp => NamedKey::PageUp,
                    WK::Control => NamedKey::Control,
                    WK::Alt => NamedKey::Alt,
                    WK::Shift => NamedKey::Shift,
                    _ => NamedKey::Unidentified,
                }),
                _ => return,
            };
            let code = match event.physical_key {
                PhysicalKey::Code(c) => format!("{c:?}").parse().unwrap_or(Code::Unidentified),
                _ => Code::Unidentified,
            };
            let state = if event.state.is_pressed() {
                KeyState::Down
            } else {
                KeyState::Up
            };
            InputEvent::Keyboard(KeyboardEvent::new_without_event(
                state,
                key,
                code,
                Location::Standard,
                modifiers(mods),
                event.repeat,
                false,
            ))
        }
        WindowEvent::Ime(winit::event::Ime::Commit(s)) => {
            InputEvent::Ime(servo::ImeEvent::Commit(s.clone()))
        }
        WindowEvent::Focused(yes) => {
            page.view.set_focused(*yes);
            return;
        }
        _ => return,
    };
    page.view.notify_input_event(input);
}

fn send_space(page: &Page, mods: ModifiersState, state: ElementState) {
    let key = KeyboardEvent::new_without_event(
        if state.is_pressed() {
            KeyState::Down
        } else {
            KeyState::Up
        },
        Key::Character(" ".into()),
        Code::Space,
        Location::Standard,
        modifiers(mods),
        false,
        false,
    );
    page.view.notify_input_event(InputEvent::Keyboard(key));
}
