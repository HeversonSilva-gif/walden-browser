//! Native winit to Servo translation. The browser has already consumed its
//! shortcuts, side buttons and context gestures before forwarding an event.
use crate::page::Page;
use servo::{
    Code, InputEvent, Key, KeyState, KeyboardEvent, Location, Modifiers, MouseButton,
    MouseButtonAction, MouseButtonEvent, MouseMoveEvent, NamedKey, WheelDelta, WheelEvent,
    WheelMode,
};
use webrender_api::units::DevicePoint;
use winit::{
    dpi::PhysicalPosition,
    event::{Ime, MouseButton as Button, MouseScrollDelta, WindowEvent},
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

fn servo_key(logical: WKey<&str>, physical: PhysicalKey) -> Option<(Key, Code)> {
    let key = match logical {
        WKey::Character(s) => Key::Character(s.into()),
        WKey::Named(WK::Space) => return Some((Key::Character(" ".into()), Code::Space)),
        WKey::Named(name) => Key::Named(match name {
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
        _ => return None,
    };
    let code = match physical {
        PhysicalKey::Code(c) => format!("{c:?}").parse().unwrap_or(Code::Unidentified),
        _ => Code::Unidentified,
    };
    Some((key, code))
}

fn translate(
    cursor: &mut PhysicalPosition<f64>,
    event: &WindowEvent,
    mods: ModifiersState,
) -> Option<InputEvent> {
    let point = |p: PhysicalPosition<f64>| DevicePoint::new(p.x as f32, p.y as f32).into();
    Some(match event {
        WindowEvent::CursorMoved { position, .. } => {
            *cursor = *position;
            InputEvent::MouseMove(MouseMoveEvent::new(point(*position)))
        }
        WindowEvent::MouseInput { state, button, .. } => {
            let button = match button {
                Button::Left => MouseButton::Primary,
                Button::Middle => MouseButton::Auxiliary,
                Button::Other(id) => MouseButton::Other(*id),
                Button::Right | Button::Back | Button::Forward => return None,
            };
            let action = if state.is_pressed() {
                MouseButtonAction::Down
            } else {
                MouseButtonAction::Up
            };
            InputEvent::MouseButton(MouseButtonEvent::new(action, button, point(*cursor)))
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
                point(*cursor),
                modifiers(mods),
            ))
        }
        WindowEvent::KeyboardInput {
            event,
            is_synthetic: false,
            ..
        } => {
            let (key, code) = servo_key(event.logical_key.as_ref(), event.physical_key)?;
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
        WindowEvent::Ime(Ime::Commit(text)) => {
            InputEvent::Ime(servo::ImeEvent::Commit(text.clone()))
        }
        _ => return None,
    })
}

pub fn forward(page: &mut Page, event: &WindowEvent, mods: ModifiersState) {
    if let WindowEvent::Focused(yes) = event {
        page.view.set_focused(*yes);
    } else if let Some(input) = translate(&mut page.cursor, event, mods) {
        page.view.notify_input_event(input);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::keyboard::KeyCode;

    #[test]
    fn space_and_layout_characters_keep_their_servo_identity() {
        let physical = PhysicalKey::Code(KeyCode::Space);
        assert!(matches!(servo_key(WKey::Named(WK::Space), physical),
            Some((Key::Character(s), Code::Space)) if s == " "));
        let key = servo_key(WKey::Character("ç"), PhysicalKey::Code(KeyCode::Semicolon));
        assert!(matches!(key, Some((Key::Character(s), _)) if s == "ç"));
        let all = modifiers(
            ModifiersState::CONTROL
                | ModifiersState::ALT
                | ModifiersState::SHIFT
                | ModifiersState::SUPER,
        );
        assert!(
            all.contains(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SHIFT | Modifiers::META)
        );
    }

    #[test]
    fn only_committed_ime_text_is_sent_to_servo_without_shortcut_interpretation() {
        let mut cursor = PhysicalPosition::new(2., 3.);
        let mut ime = |event| {
            translate(
                &mut cursor,
                &WindowEvent::Ime(event),
                ModifiersState::CONTROL,
            )
        };
        assert!(ime(Ime::Enabled).is_none());
        assert!(ime(Ime::Preedit("ação".into(), None)).is_none());
        let text = "ação 日本語 🦉 Escape";
        assert!(
            matches!(ime(Ime::Commit(text.into())), Some(InputEvent::Ime(servo::ImeEvent::Commit(s))) if s == text)
        );
        assert!(ime(Ime::Disabled).is_none());
    }
}
