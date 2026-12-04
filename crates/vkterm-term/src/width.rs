//! Función de ancho común para la interfaz (cuántas celdas ocupa un grafema).
//!
//! La rejilla la decide el motor; la interfaz usa esta función para comprobar que dibuja
//! cada grafema en las celdas que el motor le asignó (M3 y U2 del plan).

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthChar;

fn is_regional_indicator(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

/// Celdas de un grafema: 0 (combinante suelto), 1 o 2.
///
/// VS15 (U+FE0E) no cambia el ancho: el grafema ocupa lo que su base (especificación del
/// modo 2027: «will NOT change the underlying width»).
pub fn grapheme_width(g: &str) -> u8 {
    let mut chars = g.chars();
    let Some(first) = chars.next() else { return 0 };
    if g.contains('\u{FE0F}') {
        return 2;
    }
    if is_regional_indicator(first) && g.chars().filter(|c| is_regional_indicator(*c)).count() == 2 {
        return 2;
    }
    UnicodeWidthChar::width(first).unwrap_or(0).min(2) as u8
}

/// Celdas de un texto, grafema a grafema.
pub fn str_width(s: &str) -> usize {
    s.graphemes(true).map(|g| grapheme_width(g) as usize).sum()
}

pub fn graphemes(s: &str) -> impl Iterator<Item = &str> {
    s.graphemes(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchos_basicos() {
        assert_eq!(grapheme_width("a"), 1);
        assert_eq!(grapheme_width("中"), 2);
        assert_eq!(grapheme_width("e\u{301}"), 1);
        assert_eq!(grapheme_width("👍🏽"), 2);
        assert_eq!(grapheme_width("👨\u{200d}👩\u{200d}👧"), 2);
        assert_eq!(grapheme_width("❤\u{FE0F}"), 2);
        // VS15 conserva el ancho de la base (antes daba 1 a 😀︎).
        assert_eq!(grapheme_width("😀\u{FE0E}"), 2);
        assert_eq!(grapheme_width("❤\u{FE0E}"), 1);
        assert_eq!(grapheme_width("🇲🇽"), 2);
        assert_eq!(grapheme_width("─"), 1);
        assert_eq!(str_width("añö中"), 5);
    }
}
