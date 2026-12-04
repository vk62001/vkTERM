//! Codificador de teclado propio: legacy (xterm) y protocolo Kitty.
//!
//! Lo necesita el motor alacritty_terminal, que guarda los modos de Kitty pero no
//! codifica teclas. Escrito a partir de la especificación
//! <https://sw.kovidgoyal.net/kitty/keyboard-protocol/> (consultada el 22-11-2026); no
//! copia código de otro terminal.

use crate::key::{Action, Code, KeyEvent, Mods};

/// Bits del protocolo Kitty.
pub const KITTY_DISAMBIGUATE: u8 = 1;
pub const KITTY_EVENT_TYPES: u8 = 2;
pub const KITTY_ALTERNATE_KEYS: u8 = 4;
pub const KITTY_ALL_AS_ESCAPES: u8 = 8;
pub const KITTY_ASSOCIATED_TEXT: u8 = 16;

/// Los modos del terminal que cambian la codificación.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EncoderModes {
    /// DECCKM (`CSI ? 1 h`).
    pub app_cursor: bool,
    /// DECKPAM. Solo se registra: el teclado numérico se envía como su tecla equivalente.
    pub app_keypad: bool,
    /// Banderas Kitty activas en la pantalla actual.
    pub kitty_flags: u8,
}

/// Cómo se escribe una tecla funcional en forma de escape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Functional {
    /// `CSI n u`
    U(u32),
    /// `CSI n ~`
    Tilde(u32),
    /// `CSI 1 ; m X`, o `CSI X` sin modificadores.
    Letter(u8),
}

fn functional(code: Code) -> Option<Functional> {
    use Functional::*;
    Some(match code {
        Code::Escape => U(27),
        Code::Enter => U(13),
        Code::Tab => U(9),
        Code::Backspace => U(127),
        Code::Insert => Tilde(2),
        Code::Delete => Tilde(3),
        Code::ArrowLeft => Letter(b'D'),
        Code::ArrowRight => Letter(b'C'),
        Code::ArrowUp => Letter(b'A'),
        Code::ArrowDown => Letter(b'B'),
        Code::PageUp => Tilde(5),
        Code::PageDown => Tilde(6),
        Code::Home => Letter(b'H'),
        Code::End => Letter(b'F'),
        Code::CapsLock => U(57358),
        Code::ScrollLock => U(57359),
        Code::NumLock => U(57360),
        Code::PrintScreen => U(57361),
        Code::Pause => U(57362),
        Code::ContextMenu => U(57363),
        Code::F(1) => Letter(b'P'),
        Code::F(2) => Letter(b'Q'),
        Code::F(3) => Tilde(13),
        Code::F(4) => Letter(b'S'),
        Code::F(5) => Tilde(15),
        Code::F(6) => Tilde(17),
        Code::F(7) => Tilde(18),
        Code::F(8) => Tilde(19),
        Code::F(9) => Tilde(20),
        Code::F(10) => Tilde(21),
        Code::F(11) => Tilde(23),
        Code::F(12) => Tilde(24),
        Code::F(n @ 13..=35) => U(57376 + (n as u32 - 13)),
        Code::Numpad(d) => U(57399 + d as u32),
        Code::NumpadDecimal => U(57409),
        Code::NumpadDivide => U(57410),
        Code::NumpadMultiply => U(57411),
        Code::NumpadSubtract => U(57412),
        Code::NumpadAdd => U(57413),
        Code::NumpadEnter => U(57414),
        Code::NumpadEqual => U(57415),
        Code::NumpadSeparator => U(57416),
        Code::ShiftLeft => U(57441),
        Code::ControlLeft => U(57442),
        Code::AltLeft => U(57443),
        Code::MetaLeft => U(57444),
        Code::ShiftRight => U(57447),
        Code::ControlRight => U(57448),
        Code::AltRight => U(57449),
        Code::MetaRight => U(57450),
        _ => return None,
    })
}

/// La tecla equivalente fuera del teclado numérico, para el modo legacy.
fn keypad_equivalent(code: Code) -> Option<Code> {
    Some(match code {
        Code::Numpad(d) => Code::Digit(d),
        Code::NumpadEnter => Code::Enter,
        Code::NumpadDecimal => Code::Period,
        Code::NumpadDivide => Code::Slash,
        Code::NumpadSubtract => Code::Minus,
        Code::NumpadEqual => Code::Equal,
        _ => return None,
    })
}

/// El carácter de una tecla del teclado numérico que no tiene tecla equivalente propia.
fn keypad_char(code: Code) -> Option<char> {
    Some(match code {
        Code::NumpadMultiply => '*',
        Code::NumpadAdd => '+',
        Code::NumpadSeparator => ',',
        _ => return None,
    })
}

/// Codifica una tecla según los modos activos. Devuelve los bytes para el PTY (vacío si
/// la tecla no se envía).
pub fn encode(ev: &KeyEvent, modes: &EncoderModes) -> Vec<u8> {
    if ev.composing {
        return Vec::new();
    }
    if modes.kitty_flags == 0 {
        legacy(ev, modes)
    } else {
        kitty(ev, modes)
    }
}

// ---------------------------------------------------------------- legacy

fn legacy(ev: &KeyEvent, modes: &EncoderModes) -> Vec<u8> {
    if ev.action == Action::Release {
        return Vec::new();
    }
    let mods = ev.effective_mods().minus(Mods::LOCKS);
    let alt = mods.contains(Mods::ALT);
    let ctrl = mods.contains(Mods::CTRL);
    let shift = mods.contains(Mods::SHIFT);
    let mut out = Vec::new();

    let code = keypad_equivalent(ev.code).unwrap_or(ev.code);
    match code {
        Code::Enter => {
            if alt {
                out.push(0x1b);
            }
            out.push(b'\r');
            return out;
        }
        Code::Escape => {
            if alt {
                out.push(0x1b);
            }
            out.push(0x1b);
            return out;
        }
        Code::Backspace => {
            if alt {
                out.push(0x1b);
            }
            out.push(if ctrl { 0x08 } else { 0x7f });
            return out;
        }
        Code::Tab => {
            if alt {
                out.push(0x1b);
            }
            if shift {
                out.extend_from_slice(b"\x1b[Z");
            } else {
                out.push(b'\t');
            }
            return out;
        }
        Code::ContextMenu => {
            csi_tilde(&mut out, 29, mods, Action::Press, false);
            return out;
        }
        _ => {}
    }

    if code.is_modifier() || matches!(code, Code::CapsLock | Code::NumLock | Code::ScrollLock) {
        return out;
    }

    // «All keypad keys are reported as their equivalent non-keypad keys»: en legacy no hay
    // códigos propios del teclado numérico.
    if let Some(f) = functional(code).filter(|_| keypad_char(code).is_none()) {
        match f {
            Functional::Letter(x) => {
                if mods.is_empty() {
                    let ss3 = matches!(code, Code::F(1..=4))
                        || (modes.app_cursor
                            && matches!(code, Code::ArrowUp | Code::ArrowDown | Code::ArrowLeft | Code::ArrowRight | Code::Home | Code::End));
                    out.extend_from_slice(if ss3 { b"\x1bO" } else { b"\x1b[" });
                    out.push(x);
                } else {
                    csi_letter(&mut out, x, mods, Action::Press, false);
                }
            }
            Functional::Tilde(n) => {
                if code == Code::F(3) && mods.is_empty() {
                    out.extend_from_slice(b"\x1bOR");
                } else {
                    csi_tilde(&mut out, n, mods, Action::Press, false);
                }
            }
            Functional::U(n) => csi_u(&mut out, n, None, None, mods, Action::Press, false, None),
        }
        return out;
    }

    // Teclas de escritura.
    if let Some(text) = ev.printable_text() {
        if mods.minus(Mods::SHIFT).is_empty() {
            out.extend_from_slice(text.as_bytes());
            return out;
        }
    }
    let Some(key) = ev.unshifted.or(code.base_layout_char()).or(keypad_char(code)) else {
        // Texto sin tecla conocida (p. ej. una composición del IME).
        if let Some(text) = ev.printable_text() {
            out.extend_from_slice(text.as_bytes());
        }
        return out;
    };
    // Tabla «C0 controls»: Space solo tiene bytes sin ⌘ y sin ⌃⌥⇧ juntos; el resto, CSI u.
    if key == ' ' && mods.minus(Mods::SHIFT | Mods::ALT | Mods::CTRL).is_empty() && !(ctrl && alt && shift) {
        if alt {
            out.push(0x1b);
        }
        out.push(if ctrl { 0 } else { b' ' });
        return out;
    }
    let legacy_key = key.is_ascii() && (key.is_ascii_alphanumeric() || "`-=[]\\;',./".contains(key));
    let combo_ok = mods.minus(Mods::SHIFT | Mods::ALT | Mods::CTRL).is_empty() && !(ctrl && shift);
    if legacy_key && combo_ok {
        if alt {
            out.push(0x1b);
        }
        if ctrl {
            out.push(ctrl_map(key));
        } else if shift {
            let s = ev.shifted.unwrap_or_else(|| crate::key::us_shift(key));
            let mut buf = [0u8; 4];
            out.extend_from_slice(s.encode_utf8(&mut buf).as_bytes());
        } else {
            out.push(key as u8);
        }
        return out;
    }
    csi_u(&mut out, lower(key), None, None, mods, Action::Press, false, None);
    out
}

/// Tabla «Legacy ctrl mapping of ASCII keys» de la especificación.
fn ctrl_map(key: char) -> u8 {
    match key {
        ' ' | '2' | '@' => 0,
        'a'..='z' => key as u8 - b'a' + 1,
        '3' | '[' => 27,
        '4' | '\\' => 28,
        '5' | ']' => 29,
        '6' | '^' => 30,
        '7' | '/' | '_' => 31,
        '8' | '?' => 127,
        other => other as u8,
    }
}

fn lower(c: char) -> u32 {
    let mut l = c.to_lowercase();
    match (l.next(), l.next()) {
        (Some(x), None) => x as u32,
        _ => c as u32,
    }
}

// ---------------------------------------------------------------- Kitty

fn kitty(ev: &KeyEvent, _modes: &EncoderModes) -> Vec<u8> {
    let flags = _modes.kitty_flags;
    let all = flags & KITTY_ALL_AS_ESCAPES != 0;
    let events = flags & KITTY_EVENT_TYPES != 0;
    let alternates = flags & KITTY_ALTERNATE_KEYS != 0;
    let assoc = all && flags & KITTY_ASSOCIATED_TEXT != 0;
    let mut out = Vec::new();

    let action = match ev.action {
        Action::Release if !events => return out,
        Action::Repeat if !events => Action::Press,
        a => a,
    };

    let mut mods = ev.effective_mods();
    // Bloq Mayús y Bloq Num son modificadores para la especificación: solo con la bandera 8.
    if matches!(ev.code, Code::CapsLock | Code::NumLock) && !all {
        return out;
    }
    if ev.code.is_modifier() {
        if !all {
            return out;
        }
        let bit = ev.code.modifier_bit();
        mods = if action == Action::Release { mods.minus(bit) } else { mods | bit };
    }
    let no_locks = mods.minus(Mods::LOCKS);

    if !all {
        // Enter, Tab y Retroceso sin modificadores siguen como en legacy, y sin eventos
        // de soltar (para poder escribir `reset` si un programa deja el modo activado).
        if matches!(ev.code, Code::Enter | Code::Tab | Code::Backspace) {
            if action == Action::Release {
                return out;
            }
            if no_locks.is_empty() {
                out.push(match ev.code {
                    Code::Enter => b'\r',
                    Code::Tab => b'\t',
                    _ => 0x7f,
                });
                return out;
            }
        }
        // Las teclas que producen texto sin Ctrl/Alt/Super se envían como texto, y sin
        // eventos de soltar (también las del teclado numérico).
        if let Some(text) = ev.printable_text() {
            if no_locks.minus(Mods::SHIFT).is_empty() {
                if action == Action::Release {
                    return Vec::new();
                }
                out.extend_from_slice(text.as_bytes());
                return out;
            }
        }
    }

    // Forma de escape.
    let reported_mods = if all || ev.printable_text().is_none() { mods } else { no_locks };
    if let Some(f) = functional(ev.code) {
        match f {
            Functional::Letter(x) => csi_letter(&mut out, x, reported_mods, action, events),
            Functional::Tilde(n) => csi_tilde(&mut out, n, reported_mods, action, events),
            Functional::U(n) => {
                let text = if assoc && action != Action::Release { ev.printable_text() } else { None };
                csi_u(&mut out, n, None, None, reported_mods, action, events, text)
            }
        }
        return out;
    }

    let key = ev.unshifted.or(ev.code.base_layout_char());
    let text = if assoc && action != Action::Release { ev.printable_text() } else { None };
    let Some(key) = key else {
        // Texto sin tecla: número de tecla 0.
        if let Some(t) = ev.printable_text() {
            if all {
                csi_u(&mut out, 0, None, None, reported_mods, action, events, if assoc { Some(t) } else { None });
            } else {
                out.extend_from_slice(t.as_bytes());
            }
        }
        return out;
    };
    let code_point = lower(key);
    let (shifted, base) = if alternates {
        let shifted = ev
            .shifted
            .filter(|s| mods.contains(Mods::SHIFT) && *s as u32 != code_point)
            .map(|s| s as u32);
        let base = ev.code.base_layout_char().map(|b| b as u32).filter(|b| *b != code_point);
        (shifted, base)
    } else {
        (None, None)
    };
    csi_u(&mut out, code_point, shifted, base, reported_mods, action, events, text);
    out
}

// ---------------------------------------------------------------- escritura de CSI

fn push_num(out: &mut Vec<u8>, n: u32) {
    out.extend_from_slice(n.to_string().as_bytes());
}

fn event_suffix(out: &mut Vec<u8>, action: Action, events: bool) {
    if events {
        match action {
            Action::Press => {}
            Action::Repeat => out.extend_from_slice(b":2"),
            Action::Release => out.extend_from_slice(b":3"),
        }
    }
}

fn needs_mods(mods: Mods, action: Action, events: bool) -> bool {
    !mods.is_empty() || (events && action != Action::Press)
}

fn csi_letter(out: &mut Vec<u8>, x: u8, mods: Mods, action: Action, events: bool) {
    out.extend_from_slice(b"\x1b[");
    if needs_mods(mods, action, events) {
        out.extend_from_slice(b"1;");
        push_num(out, 1 + mods.0 as u32);
        event_suffix(out, action, events);
    }
    out.push(x);
}

fn csi_tilde(out: &mut Vec<u8>, n: u32, mods: Mods, action: Action, events: bool) {
    out.extend_from_slice(b"\x1b[");
    push_num(out, n);
    if needs_mods(mods, action, events) {
        out.push(b';');
        push_num(out, 1 + mods.0 as u32);
        event_suffix(out, action, events);
    }
    out.push(b'~');
}

#[allow(clippy::too_many_arguments)]
fn csi_u(out: &mut Vec<u8>, n: u32, shifted: Option<u32>, base: Option<u32>, mods: Mods, action: Action, events: bool, text: Option<&str>) {
    out.extend_from_slice(b"\x1b[");
    push_num(out, n);
    if shifted.is_some() || base.is_some() {
        out.push(b':');
        if let Some(s) = shifted {
            push_num(out, s);
        }
        if let Some(b) = base {
            out.push(b':');
            push_num(out, b);
        }
    }
    let with_mods = needs_mods(mods, action, events);
    if with_mods || text.is_some() {
        out.push(b';');
        if with_mods {
            push_num(out, 1 + mods.0 as u32);
            event_suffix(out, action, events);
        }
    }
    if let Some(t) = text {
        out.push(b';');
        for (i, c) in t.chars().enumerate() {
            if i > 0 {
                out.push(b':');
            }
            push_num(out, c as u32);
        }
    }
    out.push(b'u');
}
