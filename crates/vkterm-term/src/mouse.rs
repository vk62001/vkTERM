//! Ratón: tipos comunes y codificador propio (X10, normal y SGR) para el motor que no
//! trae uno. Según «Mouse Tracking» de xterm ctlseqs.

use crate::key::Mods;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAction {
    Press,
    Release,
    Motion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseEvent {
    pub action: MouseAction,
    pub button: MouseButton,
    /// Celda, desde 0.
    pub col: u16,
    pub row: u16,
    pub mods: Mods,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MouseTracking {
    #[default]
    None,
    /// Modo 9: solo pulsaciones.
    X10,
    /// Modo 1000: pulsar y soltar.
    Normal,
    /// Modo 1002: además, arrastre con botón.
    Button,
    /// Modo 1003: además, cualquier movimiento.
    Any,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MouseFormat {
    #[default]
    X10,
    Utf8,
    Sgr,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MouseModes {
    pub tracking: MouseTracking,
    pub format: MouseFormat,
}

pub fn encode_mouse(ev: &MouseEvent, modes: &MouseModes) -> Vec<u8> {
    let tracking = modes.tracking;
    let wheel = matches!(ev.button, MouseButton::WheelUp | MouseButton::WheelDown);
    let send = match (tracking, ev.action) {
        (MouseTracking::None, _) => false,
        (MouseTracking::X10, MouseAction::Press) => true,
        (MouseTracking::X10, _) => false,
        (_, MouseAction::Press | MouseAction::Release) => true,
        (MouseTracking::Button, MouseAction::Motion) => ev.button != MouseButton::None,
        (MouseTracking::Any, MouseAction::Motion) => true,
        _ => false,
    };
    if !send || (wheel && ev.action == MouseAction::Release) {
        return Vec::new();
    }
    let mut cb: u32 = match ev.button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
        MouseButton::None => 3,
        MouseButton::WheelUp => 64,
        MouseButton::WheelDown => 65,
    };
    if tracking != MouseTracking::X10 {
        if ev.mods.contains(Mods::SHIFT) {
            cb += 4;
        }
        if ev.mods.contains(Mods::ALT) {
            cb += 8;
        }
        if ev.mods.contains(Mods::CTRL) {
            cb += 16;
        }
    }
    if ev.action == MouseAction::Motion {
        cb += 32;
    }
    let (x, y) = (ev.col as u32 + 1, ev.row as u32 + 1);
    let mut out = Vec::new();
    match modes.format {
        MouseFormat::Sgr => {
            out.extend_from_slice(format!("\x1b[<{cb};{x};{y}").as_bytes());
            out.push(if ev.action == MouseAction::Release { b'm' } else { b'M' });
        }
        MouseFormat::X10 | MouseFormat::Utf8 => {
            if ev.action == MouseAction::Release {
                cb = (cb & !3) | 3;
            }
            let limit = if modes.format == MouseFormat::Utf8 { 2015 } else { 223 };
            if x > limit || y > limit {
                return Vec::new();
            }
            out.extend_from_slice(b"\x1b[M");
            for v in [cb + 32, x + 32, y + 32] {
                if modes.format == MouseFormat::Utf8 {
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(char::from_u32(v).unwrap_or(' ').encode_utf8(&mut buf).as_bytes());
                } else {
                    out.push(v as u8);
                }
            }
        }
    }
    out
}
