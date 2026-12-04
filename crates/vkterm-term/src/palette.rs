//! Paleta común. Los dos adaptadores resuelven los colores con ella, para que las
//! instantáneas sean comparables y las dos interfaces dibujen lo mismo.

use crate::screen::Rgb;

pub const DEFAULT_FG: Rgb = Rgb(0xd4, 0xd4, 0xd4);
pub const DEFAULT_BG: Rgb = Rgb(0x1e, 0x1e, 0x1e);
pub const CURSOR: Rgb = Rgb(0xae, 0xaf, 0xad);

/// Los 16 colores ANSI (los de xterm).
const ANSI16: [Rgb; 16] = [
    Rgb(0x00, 0x00, 0x00),
    Rgb(0xcd, 0x00, 0x00),
    Rgb(0x00, 0xcd, 0x00),
    Rgb(0xcd, 0xcd, 0x00),
    Rgb(0x00, 0x00, 0xee),
    Rgb(0xcd, 0x00, 0xcd),
    Rgb(0x00, 0xcd, 0xcd),
    Rgb(0xe5, 0xe5, 0xe5),
    Rgb(0x7f, 0x7f, 0x7f),
    Rgb(0xff, 0x00, 0x00),
    Rgb(0x00, 0xff, 0x00),
    Rgb(0xff, 0xff, 0x00),
    Rgb(0x5c, 0x5c, 0xff),
    Rgb(0xff, 0x00, 0xff),
    Rgb(0x00, 0xff, 0xff),
    Rgb(0xff, 0xff, 0xff),
];

/// Colores de un tema para el motor: los de por defecto, el cursor y los 16 ANSI (el resto
/// de la paleta de 256 es la de xterm).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    pub fg: Rgb,
    pub bg: Rgb,
    pub cursor: Rgb,
    pub ansi: [Rgb; 16],
}

impl Default for Colors {
    fn default() -> Colors {
        Colors { fg: DEFAULT_FG, bg: DEFAULT_BG, cursor: CURSOR, ansi: ANSI16 }
    }
}

impl Colors {
    pub fn indexed(&self, i: u8) -> Rgb {
        if i < 16 { self.ansi[i as usize] } else { indexed(i) }
    }
}

/// Color de la paleta de 256 de xterm.
pub fn indexed(i: u8) -> Rgb {
    match i {
        0..=15 => ANSI16[i as usize],
        16..=231 => {
            let n = i - 16;
            let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            Rgb(level(n / 36), level((n / 6) % 6), level(n % 6))
        }
        232..=255 => {
            let v = 8 + (i - 232) * 10;
            Rgb(v, v, v)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paleta_xterm() {
        assert_eq!(indexed(16), Rgb(0, 0, 0));
        assert_eq!(indexed(196), Rgb(255, 0, 0));
        assert_eq!(indexed(231), Rgb(255, 255, 255));
        assert_eq!(indexed(232), Rgb(8, 8, 8));
        assert_eq!(indexed(255), Rgb(238, 238, 238));
    }
}
