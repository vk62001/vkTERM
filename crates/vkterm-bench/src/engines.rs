//! Los motores que compara el arnés, construidos igual.

use vkterm_engine_alacritty::AlacrittyEngine;
use vkterm_term::encode::EncoderModes;
use vkterm_term::{KeyEvent, TerminalEngine};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Alacritty,
    #[cfg(feature = "ghostty")]
    Ghostty,
}

impl Which {
    pub fn all() -> Vec<Which> {
        vec![
            Which::Alacritty,
            #[cfg(feature = "ghostty")]
            Which::Ghostty,
        ]
    }

    pub fn key(self) -> &'static str {
        match self {
            Which::Alacritty => "alacritty",
            #[cfg(feature = "ghostty")]
            Which::Ghostty => "ghostty",
        }
    }

    pub fn parse(s: &str) -> Option<Which> {
        Which::all().into_iter().find(|w| w.key() == s)
    }

    pub fn make(self, cols: u16, rows: u16, scrollback: usize) -> Box<dyn TerminalEngine> {
        match self {
            Which::Alacritty => Box::new(AlacrittyEngine::new(cols, rows, scrollback)),
            #[cfg(feature = "ghostty")]
            Which::Ghostty => Box::new(vkterm_engine_ghostty::GhosttyEngine::new(cols, rows, scrollback)),
        }
    }
}

/// El codificador de teclas de cada ruta, con modos dados.
pub struct KeyEncoder {
    which: Which,
    #[cfg(feature = "ghostty")]
    ghostty: Option<vkterm_engine_ghostty::GhosttyEngine>,
}

impl KeyEncoder {
    pub fn new(which: Which) -> Self {
        KeyEncoder {
            which,
            #[cfg(feature = "ghostty")]
            ghostty: (which == Which::Ghostty).then(|| vkterm_engine_ghostty::GhosttyEngine::new(80, 24, 0)),
        }
    }

    pub fn encode(&mut self, ev: &KeyEvent, modes: &EncoderModes) -> Vec<u8> {
        match self.which {
            Which::Alacritty => vkterm_term::encode::encode(ev, modes),
            #[cfg(feature = "ghostty")]
            Which::Ghostty => self.ghostty.as_mut().unwrap().encode_key_with(ev, modes.app_cursor, modes.kitty_flags),
        }
    }
}
