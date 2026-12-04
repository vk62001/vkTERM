//! Del teclado y el ratón de iced (winit) a los eventos comunes de `vkterm-term`. Es la
//! traducción validada en la Fase 1A (`apps/poc-iced`).

use iced::keyboard::key::{Code as K, Named, Physical};
use iced::keyboard::{Key, Modifiers};
use iced::mouse;
use vkterm_term::key::{Action, Code, KeyEvent, Mods};
use vkterm_term::mouse::MouseButton;


pub fn code(p: &Physical) -> Code {
    let Physical::Code(c) = p else { return Code::Unidentified };
    use Code as C;
    match c {
        K::Backquote => C::Backquote,
        K::Backslash => C::Backslash,
        K::BracketLeft => C::BracketLeft,
        K::BracketRight => C::BracketRight,
        K::Comma => C::Comma,
        K::Digit0 => C::Digit(0),
        K::Digit1 => C::Digit(1),
        K::Digit2 => C::Digit(2),
        K::Digit3 => C::Digit(3),
        K::Digit4 => C::Digit(4),
        K::Digit5 => C::Digit(5),
        K::Digit6 => C::Digit(6),
        K::Digit7 => C::Digit(7),
        K::Digit8 => C::Digit(8),
        K::Digit9 => C::Digit(9),
        K::Equal => C::Equal,
        K::IntlBackslash => C::IntlBackslash,
        K::IntlRo => C::IntlRo,
        K::IntlYen => C::IntlYen,
        K::KeyA => C::Key('a'),
        K::KeyB => C::Key('b'),
        K::KeyC => C::Key('c'),
        K::KeyD => C::Key('d'),
        K::KeyE => C::Key('e'),
        K::KeyF => C::Key('f'),
        K::KeyG => C::Key('g'),
        K::KeyH => C::Key('h'),
        K::KeyI => C::Key('i'),
        K::KeyJ => C::Key('j'),
        K::KeyK => C::Key('k'),
        K::KeyL => C::Key('l'),
        K::KeyM => C::Key('m'),
        K::KeyN => C::Key('n'),
        K::KeyO => C::Key('o'),
        K::KeyP => C::Key('p'),
        K::KeyQ => C::Key('q'),
        K::KeyR => C::Key('r'),
        K::KeyS => C::Key('s'),
        K::KeyT => C::Key('t'),
        K::KeyU => C::Key('u'),
        K::KeyV => C::Key('v'),
        K::KeyW => C::Key('w'),
        K::KeyX => C::Key('x'),
        K::KeyY => C::Key('y'),
        K::KeyZ => C::Key('z'),
        K::Minus => C::Minus,
        K::Period => C::Period,
        K::Quote => C::Quote,
        K::Semicolon => C::Semicolon,
        K::Slash => C::Slash,
        K::AltLeft => C::AltLeft,
        K::AltRight => C::AltRight,
        K::Backspace => C::Backspace,
        K::CapsLock => C::CapsLock,
        K::ContextMenu => C::ContextMenu,
        K::ControlLeft => C::ControlLeft,
        K::ControlRight => C::ControlRight,
        K::Enter => C::Enter,
        K::SuperLeft | K::Meta => C::MetaLeft,
        K::SuperRight => C::MetaRight,
        K::ShiftLeft => C::ShiftLeft,
        K::ShiftRight => C::ShiftRight,
        K::Space => C::Space,
        K::Tab => C::Tab,
        K::Delete => C::Delete,
        K::End => C::End,
        K::Home => C::Home,
        K::Insert => C::Insert,
        K::PageDown => C::PageDown,
        K::PageUp => C::PageUp,
        K::ArrowDown => C::ArrowDown,
        K::ArrowLeft => C::ArrowLeft,
        K::ArrowRight => C::ArrowRight,
        K::ArrowUp => C::ArrowUp,
        K::NumLock => C::NumLock,
        K::Numpad0 => C::Numpad(0),
        K::Numpad1 => C::Numpad(1),
        K::Numpad2 => C::Numpad(2),
        K::Numpad3 => C::Numpad(3),
        K::Numpad4 => C::Numpad(4),
        K::Numpad5 => C::Numpad(5),
        K::Numpad6 => C::Numpad(6),
        K::Numpad7 => C::Numpad(7),
        K::Numpad8 => C::Numpad(8),
        K::Numpad9 => C::Numpad(9),
        K::NumpadAdd => C::NumpadAdd,
        K::NumpadDecimal => C::NumpadDecimal,
        K::NumpadDivide => C::NumpadDivide,
        K::NumpadEnter => C::NumpadEnter,
        K::NumpadEqual => C::NumpadEqual,
        K::NumpadMultiply => C::NumpadMultiply,
        K::NumpadSubtract => C::NumpadSubtract,
        K::Escape => C::Escape,
        K::F1 => C::F(1),
        K::F2 => C::F(2),
        K::F3 => C::F(3),
        K::F4 => C::F(4),
        K::F5 => C::F(5),
        K::F6 => C::F(6),
        K::F7 => C::F(7),
        K::F8 => C::F(8),
        K::F9 => C::F(9),
        K::F10 => C::F(10),
        K::F11 => C::F(11),
        K::F12 => C::F(12),
        K::F13 => C::F(13),
        K::F14 => C::F(14),
        K::F15 => C::F(15),
        K::F16 => C::F(16),
        K::F17 => C::F(17),
        K::F18 => C::F(18),
        K::F19 => C::F(19),
        K::F20 => C::F(20),
        K::PrintScreen => C::PrintScreen,
        K::ScrollLock => C::ScrollLock,
        K::Pause => C::Pause,
        _ => C::Unidentified,
    }
}

pub fn mods(m: Modifiers) -> Mods {
    let mut out = Mods::NONE;
    if m.shift() {
        out = out | Mods::SHIFT;
    }
    if m.alt() {
        out = out | Mods::ALT;
    }
    if m.control() {
        out = out | Mods::CTRL;
    }
    if m.logo() {
        out = out | Mods::SUPER;
    }
    out
}

fn single_char(k: &Key) -> Option<char> {
    match k {
        Key::Character(s) => {
            let mut it = s.chars();
            match (it.next(), it.next()) {
                (Some(c), None) => Some(c),
                _ => None,
            }
        }
        Key::Named(Named::Space) => Some(' '),
        _ => None,
    }
}

/// Del evento de iced (winit) al `KeyEvent` común.
pub fn key_event(key: &Key, modified: &Key, physical: &Physical, m: Modifiers, text: Option<&str>, action: Action) -> KeyEvent {
    let mods = mods(m);
    let unshifted = single_char(key);
    let shifted = if m.shift() { single_char(modified) } else { None };
    let text = text.filter(|t| !t.is_empty() && !t.chars().any(vkterm_term::key::is_control));
    // ⌥ produjo un carácter distinto del de la tecla: el sistema lo consumió.
    let shifted_s = shifted.map(|s| s.to_string());
    let consumed = match (text, unshifted) {
        (Some(t), Some(u)) if m.alt() && !m.control() && !m.logo() && t != u.to_string() && Some(t) != shifted_s.as_deref() => Mods::ALT,
        (Some(_), None) if m.alt() && !m.control() && !m.logo() => Mods::ALT,
        _ => Mods::NONE,
    };
    // Tecla muerta (´ ¨ ^ ` ~ en el teclado español): winit da su carácter sin modificar
    // pero ninguna tecla lógica ni texto. Empieza una composición; el texto llega luego
    // por el IME («á»), así que la tecla en sí no se envía.
    let dead = text.is_none() && matches!(modified, Key::Unidentified) && matches!(key, Key::Character(_)) && !m.control() && !m.logo();
    KeyEvent { code: code(physical), mods, consumed, text: text.map(Into::into), unshifted, shifted, action, composing: dead }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::keyboard::key::Code as K;

    #[test]
    fn la_tecla_muerta_es_composicion() {
        let ev = key_event(&Key::Character("´".into()), &Key::Unidentified, &Physical::Code(K::Quote), Modifiers::empty(), None, Action::Press);
        assert!(ev.composing);
        let ev = key_event(&Key::Character("a".into()), &Key::Character("á".into()), &Physical::Code(K::KeyA), Modifiers::empty(), Some("á"), Action::Press);
        assert!(!ev.composing);
        assert_eq!(ev.text.as_deref(), Some("á"));
    }
}

pub fn button(b: mouse::Button) -> MouseButton {
    match b {
        mouse::Button::Left => MouseButton::Left,
        mouse::Button::Right => MouseButton::Right,
        mouse::Button::Middle => MouseButton::Middle,
        _ => MouseButton::None,
    }
}
