//! Motor A: alacritty_terminal 0.26 (Apache-2.0).
//!
//! alacritty_terminal interpreta la salida y guarda la rejilla y los modos (incluidas las
//! banderas Kitty), pero no codifica teclas ni ratón: eso lo hace el codificador propio de
//! `vkterm-term`.

use std::sync::{Arc, Mutex};

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::{Color, NamedColor, Processor};
use vkterm_term::encode::{EncoderModes, encode};
use vkterm_term::mouse::{MouseEvent, MouseFormat, MouseModes, MouseTracking, encode_mouse};
use vkterm_term::screen::{self, Cell, CursorState, Rgb, Screen};
use vkterm_term::{KeyEvent, Modes, TerminalEngine, palette};

#[derive(Default)]
struct Shared {
    responses: Vec<u8>,
    title: Option<String>,
}

/// Recoge lo que el terminal quiere devolver al programa.
#[derive(Clone, Default)]
struct Listener(Arc<Mutex<Shared>>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let mut s = self.0.lock().unwrap();
        match event {
            Event::PtyWrite(text) => s.responses.extend_from_slice(text.as_bytes()),
            Event::Title(t) => s.title = Some(t),
            Event::ResetTitle => s.title = None,
            // OSC 52: la lectura del portapapeles se deniega; la escritura no se aplica en
            // la 1A (política pendiente de la Fase 2).
            _ => {}
        }
    }
}

struct Size {
    cols: usize,
    rows: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

pub struct AlacrittyEngine {
    term: Term<Listener>,
    parser: Processor,
    shared: Listener,
    cols: u16,
    rows: u16,
}

impl AlacrittyEngine {
    pub fn new(cols: u16, rows: u16, scrollback: usize) -> Self {
        let shared = Listener::default();
        let config = Config { scrolling_history: scrollback, kitty_keyboard: true, ..Config::default() };
        let term = Term::new(config, &Size { cols: cols as usize, rows: rows as usize }, shared.clone());
        AlacrittyEngine { term, parser: Processor::new(), shared, cols, rows }
    }

    fn resolve(&self, color: Color, fg: bool) -> Rgb {
        let colors = self.term.colors();
        match color {
            Color::Spec(rgb) => Rgb(rgb.r, rgb.g, rgb.b),
            Color::Indexed(i) => match colors[i as usize] {
                Some(rgb) => Rgb(rgb.r, rgb.g, rgb.b),
                None => palette::indexed(i),
            },
            Color::Named(named) => {
                if let Some(rgb) = colors[named] {
                    return Rgb(rgb.r, rgb.g, rgb.b);
                }
                match named {
                    NamedColor::Foreground | NamedColor::BrightForeground | NamedColor::DimForeground => palette::DEFAULT_FG,
                    NamedColor::Background => palette::DEFAULT_BG,
                    NamedColor::Cursor => palette::CURSOR,
                    n if (n as usize) < 16 => palette::indexed(n as u8),
                    // Las variantes «dim» se dibujan con la bandera DIM sobre el color base.
                    n => {
                        let base = (n as usize).saturating_sub(NamedColor::DimBlack as usize);
                        if base < 8 {
                            palette::indexed(base as u8)
                        } else if fg {
                            palette::DEFAULT_FG
                        } else {
                            palette::DEFAULT_BG
                        }
                    }
                }
            }
        }
    }
}

impl TerminalEngine for AlacrittyEngine {
    fn name(&self) -> &'static str {
        "alacritty_terminal 0.26.0"
    }

    fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.term, bytes);
    }

    fn take_responses(&mut self, out: &mut Vec<u8>) {
        out.append(&mut self.shared.0.lock().unwrap().responses);
    }

    fn resize(&mut self, cols: u16, rows: u16, _cell_w_px: u32, _cell_h_px: u32) {
        self.cols = cols.max(1);
        self.rows = rows.max(1);
        self.term.resize(Size { cols: self.cols as usize, rows: self.rows as usize });
    }

    fn size(&self) -> (u16, u16) {
        (self.cols, self.rows)
    }

    fn modes(&self) -> Modes {
        let m = *self.term.mode();
        let tracking = if m.contains(TermMode::MOUSE_MOTION) {
            MouseTracking::Any
        } else if m.contains(TermMode::MOUSE_DRAG) {
            MouseTracking::Button
        } else if m.contains(TermMode::MOUSE_REPORT_CLICK) {
            MouseTracking::Normal
        } else {
            MouseTracking::None
        };
        let format = if m.contains(TermMode::SGR_MOUSE) {
            MouseFormat::Sgr
        } else if m.contains(TermMode::UTF8_MOUSE) {
            MouseFormat::Utf8
        } else {
            MouseFormat::X10
        };
        Modes {
            bracketed_paste: m.contains(TermMode::BRACKETED_PASTE),
            app_cursor: m.contains(TermMode::APP_CURSOR),
            app_keypad: m.contains(TermMode::APP_KEYPAD),
            kitty_flags: ((m.bits() >> 18) & 0x1f) as u8,
            mouse: MouseModes { tracking, format },
            alt_screen: m.contains(TermMode::ALT_SCREEN),
            focus_events: m.contains(TermMode::FOCUS_IN_OUT),
            cursor_visible: m.contains(TermMode::SHOW_CURSOR),
        }
    }

    fn cursor(&self) -> CursorState {
        let p = self.term.grid().cursor.point;
        CursorState { col: p.column.0 as u16, row: p.line.0.max(0) as u16, visible: self.term.mode().contains(TermMode::SHOW_CURSOR) }
    }

    fn snapshot(&mut self, out: &mut Screen) {
        out.reset(self.cols, self.rows);
        let grid = self.term.grid();
        for row in 0..self.rows {
            let line = &grid[Line(row as i32)];
            for col in 0..self.cols {
                let c = &line[Column(col as usize)];
                let mut flags = 0;
                for (f, bit) in [
                    (Flags::BOLD, screen::FLAG_BOLD),
                    (Flags::ITALIC, screen::FLAG_ITALIC),
                    (Flags::ALL_UNDERLINES, screen::FLAG_UNDERLINE),
                    (Flags::INVERSE, screen::FLAG_INVERSE),
                    (Flags::DIM, screen::FLAG_DIM),
                    (Flags::STRIKEOUT, screen::FLAG_STRIKE),
                    (Flags::HIDDEN, screen::FLAG_INVISIBLE),
                ] {
                    if c.flags.intersects(f) {
                        flags |= bit;
                    }
                }
                let (text, width) = if c.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    (Default::default(), 0)
                } else if c.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) || ((c.c == ' ' || c.c == '\t') && c.zerowidth().is_none()) {
                    // alacritty_terminal guarda '\t' en la celda donde empezó un tabulador
                    // (para copiarlo); en pantalla es un blanco.
                    (Default::default(), 1)
                } else {
                    let mut t = compact_str::CompactString::default();
                    t.push(c.c);
                    for z in c.zerowidth().into_iter().flatten() {
                        t.push(*z);
                    }
                    (t, if c.flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 })
                };
                let cell = Cell { text, width, fg: self.resolve(c.fg, true), bg: self.resolve(c.bg, false), flags };
                *out.cell_mut(row, col) = cell;
            }
        }
        out.cursor = self.cursor();
        out.alt_screen = self.term.mode().contains(TermMode::ALT_SCREEN);
    }

    fn encode_key(&mut self, ev: &KeyEvent) -> Vec<u8> {
        let m = self.modes();
        encode(ev, &EncoderModes { app_cursor: m.app_cursor, app_keypad: m.app_keypad, kitty_flags: m.kitty_flags })
    }

    fn encode_mouse(&mut self, ev: &MouseEvent) -> Vec<u8> {
        encode_mouse(ev, &self.modes().mouse)
    }

    fn title(&self) -> Option<String> {
        self.shared.0.lock().unwrap().title.clone()
    }

    fn scrollback_rows(&self) -> usize {
        self.term.grid().history_size()
    }

    fn set_scrollback_limit(&mut self, lines: usize) {
        let config = Config { scrolling_history: lines, kitty_keyboard: true, ..Config::default() };
        self.term.set_options(config);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texto_colores_y_cursor() {
        let mut e = AlacrittyEngine::new(20, 5, 100);
        e.feed(b"hola \x1b[31mrojo\x1b[0m\r\n\xe4\xb8\xad!");
        let mut s = Screen::default();
        e.snapshot(&mut s);
        assert_eq!(s.row_text(0), "hola rojo");
        assert_eq!(s.cell(0, 5).fg, palette::indexed(1));
        assert_eq!(s.cell(1, 0).text, "中");
        assert_eq!(s.cell(1, 0).width, 2);
        assert_eq!(s.cell(1, 1).width, 0);
        assert_eq!(s.cursor, CursorState { col: 3, row: 1, visible: true });
    }

    #[test]
    fn responde_a_da1_y_a_la_consulta_kitty() {
        let mut e = AlacrittyEngine::new(20, 5, 100);
        e.feed(b"\x1b[c\x1b[>1u\x1b[?u");
        let mut r = Vec::new();
        e.take_responses(&mut r);
        let r = String::from_utf8_lossy(&r);
        assert!(r.contains("\x1b[?"), "{r:?}");
        assert!(r.contains("\x1b[?1u"), "{r:?}");
        assert_eq!(e.modes().kitty_flags, 1);
    }

    #[test]
    fn modo_de_pegado() {
        let mut e = AlacrittyEngine::new(20, 5, 100);
        assert!(!e.modes().bracketed_paste);
        e.feed(b"\x1b[?2004h");
        assert!(e.modes().bracketed_paste);
        e.feed(b"\x1b[?2004l");
        assert!(!e.modes().bracketed_paste);
    }
}
