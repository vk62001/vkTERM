//! El trait que implementan los dos motores.

use crate::key::KeyEvent;
use crate::mouse::{MouseEvent, MouseModes};
use crate::palette::Colors;
use crate::screen::{CursorState, Screen};

/// Los modos del terminal que importan fuera del motor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modes {
    /// DECSET 2004.
    pub bracketed_paste: bool,
    /// DECCKM.
    pub app_cursor: bool,
    pub app_keypad: bool,
    /// Banderas Kitty de la pantalla activa.
    pub kitty_flags: u8,
    pub mouse: MouseModes,
    pub alt_screen: bool,
    /// DECSET 1004.
    pub focus_events: bool,
    pub cursor_visible: bool,
}

pub trait TerminalEngine: Send {
    fn name(&self) -> &'static str;

    /// Bytes que escribió el programa.
    fn feed(&mut self, bytes: &[u8]);

    /// Respuestas que el terminal quiere devolver al programa (DA, DSR, consultas Kitty…).
    fn take_responses(&mut self, out: &mut Vec<u8>);

    fn resize(&mut self, cols: u16, rows: u16, cell_w_px: u32, cell_h_px: u32);

    fn size(&self) -> (u16, u16);

    fn modes(&self) -> Modes;

    fn cursor(&self) -> CursorState;

    /// Copia la pantalla visible en `out`.
    fn snapshot(&mut self, out: &mut Screen);

    /// Codifica una tecla con los modos actuales del motor.
    fn encode_key(&mut self, ev: &KeyEvent) -> Vec<u8>;

    fn encode_mouse(&mut self, ev: &MouseEvent) -> Vec<u8>;

    fn title(&self) -> Option<String>;

    /// Filas guardadas fuera de la pantalla.
    fn scrollback_rows(&self) -> usize;

    fn set_scrollback_limit(&mut self, lines: usize);

    /// Desplaza la vista por el historial (negativo: hacia arriba). Sin historial navegable,
    /// no hace nada.
    fn scroll_viewport(&mut self, _delta: isize) {}

    /// Vuelve a la zona activa (la de abajo).
    fn scroll_to_bottom(&mut self) {}

    /// Filas en total, desplazamiento de la vista y filas visibles.
    fn scrollbar(&self) -> Option<Scrollbar> {
        None
    }

    /// Carpeta actual que anunció el programa (OSC 7), como ruta.
    fn pwd(&self) -> Option<String> {
        None
    }

    /// Colores del tema.
    fn set_colors(&mut self, _colors: &Colors) {}

    /// El enlace (OSC 8) de una celda de la vista, si lo tiene.
    fn hyperlink_at(&mut self, _row: u16, _col: u16) -> Option<String> {
        None
    }

    /// Todo el texto del terminal (historial y pantalla), con las líneas partidas unidas.
    fn all_text(&mut self) -> String {
        String::new()
    }

    /// Lo que el programa pidió copiar al portapapeles (OSC 52) desde la última vez.
    fn take_clipboard_writes(&mut self) -> Vec<String> {
        Vec::new()
    }

    /// Busca `needle` en la pantalla y el historial. `step` 1 (siguiente) o -1 (anterior)
    /// mueve la coincidencia seleccionada y desplaza la vista hasta ella; 0 solo actualiza.
    fn find(&mut self, _needle: &str, _step: i32) -> Find {
        Find::default()
    }

    /// Termina la búsqueda.
    fn find_clear(&mut self) {}
}

/// Un tramo de una coincidencia en la vista: fila y columnas (inclusivas).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub row: u16,
    pub from: u16,
    pub to: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Find {
    pub total: usize,
    /// Posición de la seleccionada (1 = la más reciente).
    pub selected: Option<usize>,
    /// Coincidencias visibles.
    pub visible: Vec<Span>,
    /// La seleccionada, si está a la vista.
    pub current: Vec<Span>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Scrollbar {
    pub total: u64,
    pub offset: u64,
    pub len: u64,
}

impl Scrollbar {
    /// La vista está en la zona activa (abajo del todo).
    pub fn at_bottom(&self) -> bool {
        self.offset + self.len >= self.total
    }
}
