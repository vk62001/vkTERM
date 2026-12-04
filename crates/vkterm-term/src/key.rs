//! Eventos de teclado tal como los entrega la interfaz al motor.
//!
//! El modelo separa la tecla física (`Code`, nombres de W3C UI Events), el texto que
//! produjo el sistema (distribución + modificadores + IME) y los modificadores que el
//! sistema consumió para producir ese texto. En macOS, ⌥2 en un teclado español ISO llega
//! como `code: Digit2, mods: ALT, consumed: ALT, text: "@"`: el ⌥ ya se usó y no debe
//! viajar al programa como Alt.

use compact_str::CompactString;

/// Modificadores con los bits del protocolo de teclado Kitty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mods(pub u8);

impl Mods {
    pub const NONE: Mods = Mods(0);
    pub const SHIFT: Mods = Mods(1);
    pub const ALT: Mods = Mods(2);
    pub const CTRL: Mods = Mods(4);
    pub const SUPER: Mods = Mods(8);
    pub const CAPS_LOCK: Mods = Mods(64);
    pub const NUM_LOCK: Mods = Mods(128);
    pub const LOCKS: Mods = Mods(64 | 128);

    pub fn contains(self, other: Mods) -> bool {
        self.0 & other.0 == other.0
    }
    pub fn intersects(self, other: Mods) -> bool {
        self.0 & other.0 != 0
    }
    pub fn minus(self, other: Mods) -> Mods {
        Mods(self.0 & !other.0)
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl std::ops::BitOr for Mods {
    type Output = Mods;
    fn bitor(self, rhs: Mods) -> Mods {
        Mods(self.0 | rhs.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Press,
    Repeat,
    Release,
}

/// Tecla física, con los nombres de `KeyboardEvent.code` de W3C.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Code {
    Backquote,
    Backslash,
    BracketLeft,
    BracketRight,
    Comma,
    Digit(u8),
    Equal,
    IntlBackslash,
    IntlRo,
    IntlYen,
    /// `KeyA`..`KeyZ`, guardada como la letra minúscula de la posición PC-101.
    Key(char),
    Minus,
    Period,
    Quote,
    Semicolon,
    Slash,
    Space,
    AltLeft,
    AltRight,
    ControlLeft,
    ControlRight,
    MetaLeft,
    MetaRight,
    ShiftLeft,
    ShiftRight,
    CapsLock,
    NumLock,
    ScrollLock,
    ContextMenu,
    Backspace,
    Enter,
    Tab,
    Escape,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    /// F1..F35.
    F(u8),
    PrintScreen,
    Pause,
    Numpad(u8),
    NumpadDecimal,
    NumpadDivide,
    NumpadMultiply,
    NumpadSubtract,
    NumpadAdd,
    NumpadEnter,
    NumpadEqual,
    NumpadSeparator,
    Unidentified,
}

impl Code {
    /// La tecla en la distribución estándar PC-101 (la «base layout key» de Kitty).
    pub fn base_layout_char(self) -> Option<char> {
        Some(match self {
            Code::Backquote => '`',
            Code::Backslash => '\\',
            Code::BracketLeft => '[',
            Code::BracketRight => ']',
            Code::Comma => ',',
            Code::Digit(d) => (b'0' + d) as char,
            Code::Equal => '=',
            Code::Key(c) => c,
            Code::Minus => '-',
            Code::Period => '.',
            Code::Quote => '\'',
            Code::Semicolon => ';',
            Code::Slash => '/',
            Code::Space => ' ',
            _ => return None,
        })
    }

    pub fn is_modifier(self) -> bool {
        matches!(
            self,
            Code::AltLeft
                | Code::AltRight
                | Code::ControlLeft
                | Code::ControlRight
                | Code::MetaLeft
                | Code::MetaRight
                | Code::ShiftLeft
                | Code::ShiftRight
        )
    }

    /// El bit que representa una tecla modificadora.
    pub fn modifier_bit(self) -> Mods {
        match self {
            Code::ShiftLeft | Code::ShiftRight => Mods::SHIFT,
            Code::AltLeft | Code::AltRight => Mods::ALT,
            Code::ControlLeft | Code::ControlRight => Mods::CTRL,
            Code::MetaLeft | Code::MetaRight => Mods::SUPER,
            _ => Mods::NONE,
        }
    }

    pub fn is_keypad(self) -> bool {
        matches!(
            self,
            Code::Numpad(_)
                | Code::NumpadDecimal
                | Code::NumpadDivide
                | Code::NumpadMultiply
                | Code::NumpadSubtract
                | Code::NumpadAdd
                | Code::NumpadEnter
                | Code::NumpadEqual
                | Code::NumpadSeparator
        )
    }
}

/// Un evento de tecla.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub code: Code,
    /// Modificadores pulsados (incluidos los bloqueos activos).
    pub mods: Mods,
    /// Modificadores que el sistema usó para producir `text` (⌥ en macOS, AltGr).
    pub consumed: Mods,
    /// Texto producido por el sistema. Los caracteres de control no cuentan como texto.
    pub text: Option<CompactString>,
    /// Lo que produce la tecla sin modificadores en la distribución activa.
    pub unshifted: Option<char>,
    /// Lo que produce con ⇧ en la distribución activa.
    pub shifted: Option<char>,
    pub action: Action,
    /// La tecla forma parte de una composición del IME en curso.
    pub composing: bool,
}

impl KeyEvent {
    /// Atajo para pruebas: tecla de escritura con la distribución de EE. UU.
    pub fn us(code: Code, mods: Mods) -> KeyEvent {
        let unshifted = code.base_layout_char();
        let shifted = unshifted.map(us_shift);
        let text = match unshifted {
            Some(c) if !mods.intersects(Mods::CTRL | Mods::ALT | Mods::SUPER) => {
                let shift = mods.contains(Mods::SHIFT) != (mods.contains(Mods::CAPS_LOCK) && c.is_ascii_alphabetic());
                let ch = if shift { us_shift(c) } else { c };
                Some(CompactString::from(ch.to_string()))
            }
            _ => None,
        };
        KeyEvent { code, mods, consumed: Mods::NONE, text, unshifted, shifted, action: Action::Press, composing: false }
    }

    /// Atajo para pruebas: tecla funcional (sin texto).
    pub fn named(code: Code, mods: Mods) -> KeyEvent {
        KeyEvent { code, mods, consumed: Mods::NONE, text: None, unshifted: None, shifted: None, action: Action::Press, composing: false }
    }

    pub fn with_action(mut self, action: Action) -> KeyEvent {
        self.action = action;
        self
    }

    /// Modificadores que viajan al programa.
    pub fn effective_mods(&self) -> Mods {
        self.mods.minus(self.consumed)
    }

    /// El texto, si es imprimible (sin C0, DEL ni C1).
    pub fn printable_text(&self) -> Option<&str> {
        let t = self.text.as_deref()?;
        if t.is_empty() || t.chars().any(is_control) {
            None
        } else {
            Some(t)
        }
    }
}

pub fn is_control(c: char) -> bool {
    (c as u32) < 0x20 || c == '\u{7f}' || ('\u{80}'..='\u{9f}').contains(&c)
}

/// ⇧ en la distribución de EE. UU.
pub fn us_shift(c: char) -> char {
    match c {
        'a'..='z' => c.to_ascii_uppercase(),
        '1' => '!',
        '2' => '@',
        '3' => '#',
        '4' => '$',
        '5' => '%',
        '6' => '^',
        '7' => '&',
        '8' => '*',
        '9' => '(',
        '0' => ')',
        '`' => '~',
        '-' => '_',
        '=' => '+',
        '[' => '{',
        ']' => '}',
        '\\' => '|',
        ';' => ':',
        '\'' => '"',
        ',' => '<',
        '.' => '>',
        '/' => '?',
        other => other,
    }
}
