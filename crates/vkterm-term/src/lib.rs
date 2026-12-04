//! Tipos comunes de vkTERM 2.0 (Fase 1A): lo que comparten los motores, la sesión y las
//! dos interfaces.

pub mod conformance;
pub mod encode;
pub mod engine;
pub mod key;
pub mod mouse;
pub mod palette;
pub mod paste;
pub mod screen;
pub mod width;

pub use engine::{Find, Modes, Scrollbar, Span, TerminalEngine};
pub use key::{Action, Code, KeyEvent, Mods};
pub use screen::{Cell, CursorState, Rgb, Screen};

#[cfg(test)]
mod tests {
    use crate::conformance::{key_vectors, mouse_vectors, show};
    use crate::encode::encode;
    use crate::mouse::encode_mouse;

    #[test]
    fn codificador_propio_cumple_los_vectores_normativos() {
        let mut fallos = Vec::new();
        for v in key_vectors() {
            let got = encode(&v.ev, &v.modes);
            if got != v.expect {
                fallos.push(format!(
                    "{}{}: esperado {} obtenido {}",
                    v.id,
                    if v.normative { "" } else { " (no normativo)" },
                    show(&v.expect),
                    show(&got)
                ));
            }
        }
        assert!(fallos.is_empty(), "{} fallos:\n{}", fallos.len(), fallos.join("\n"));
    }

    #[test]
    fn codificador_de_raton_cumple_los_vectores() {
        for v in mouse_vectors() {
            assert_eq!(show(&encode_mouse(&v.ev, &v.modes)), show(&v.expect), "{}", v.id);
        }
    }
}
