//! Plan de dibujo común: de la pantalla del motor a rectángulos y tramos de texto.
//!
//! Las dos interfaces dibujan este mismo plan, así comparan el mismo trabajo. Cada tramo
//! empieza en su celda (no se fía del avance de la fuente), y los grafemas no ASCII o
//! anchos van solos, en la celda que les asignó el motor.

use vkterm_core::Selection;
use vkterm_term::palette;
use vkterm_term::screen::{self, Rgb, Screen};

#[derive(Clone, Debug, PartialEq)]
pub struct Rect {
    pub col: u16,
    pub row: u16,
    pub cells: u16,
    pub color: Rgb,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub col: u16,
    pub row: u16,
    /// Celdas que ocupa (para recortar y comprobar U2).
    pub cells: u16,
    pub text: String,
    pub fg: Rgb,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// Solo ASCII: la interfaz puede usar el formado simple.
    pub ascii: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub backgrounds: Vec<Rect>,
    pub selection: Vec<Rect>,
    pub runs: Vec<Run>,
    /// Celda del cursor, si se ve, y si es un bloque lleno (panel con el foco).
    pub cursor: Option<(u16, u16, bool)>,
}

fn colors(c: &screen::Cell) -> (Rgb, Rgb) {
    let (mut fg, mut bg) = (c.fg, c.bg);
    if c.flags & screen::FLAG_INVERSE != 0 {
        std::mem::swap(&mut fg, &mut bg);
    }
    if c.flags & screen::FLAG_DIM != 0 {
        fg = Rgb(fg.0 / 2 + bg.0 / 2, fg.1 / 2 + bg.1 / 2, fg.2 / 2 + bg.2 / 2);
    }
    if c.flags & screen::FLAG_INVISIBLE != 0 {
        fg = bg;
    }
    (fg, bg)
}

pub fn plan(s: &Screen, focused: bool, selection: Option<&Selection>, out: &mut Frame) {
    out.backgrounds.clear();
    out.selection.clear();
    out.runs.clear();
    let cursor_cell = (s.cursor.visible).then_some((s.cursor.row, s.cursor.col));
    out.cursor = cursor_cell.map(|(r, c)| (r, c, focused));
    for row in 0..s.rows {
        // Fondos: tramos del mismo color distinto del de por defecto.
        let mut col = 0;
        while col < s.cols {
            let (_, bg) = colors(s.cell(row, col));
            let start = col;
            while col < s.cols && colors(s.cell(row, col)).1 == bg {
                col += 1;
            }
            if bg != palette::DEFAULT_BG {
                out.backgrounds.push(Rect { col: start, row, cells: col - start, color: bg });
            }
        }
        // Texto.
        let mut run: Option<Run> = None;
        let flush = |run: &mut Option<Run>, out: &mut Frame| {
            if let Some(r) = run.take() {
                if !r.text.trim_end().is_empty() {
                    out.runs.push(r);
                }
            }
        };
        for col in 0..s.cols {
            let c = s.cell(row, col);
            if c.width == 0 {
                continue;
            }
            let (mut fg, _) = colors(c);
            if focused && cursor_cell == Some((row, col)) {
                fg = palette::DEFAULT_BG;
            }
            let bold = c.flags & screen::FLAG_BOLD != 0;
            let italic = c.flags & screen::FLAG_ITALIC != 0;
            let underline = c.flags & screen::FLAG_UNDERLINE != 0;
            let text: &str = if c.text.is_empty() { " " } else { &c.text };
            let simple = c.width == 1 && text.len() == 1 && text.is_ascii();
            let joinable = run.as_ref().is_some_and(|r| r.ascii && simple && r.fg == fg && r.bold == bold && r.italic == italic && r.underline == underline && r.col + r.cells == col);
            if joinable {
                let r = run.as_mut().unwrap();
                r.text.push_str(text);
                r.cells += 1;
                continue;
            }
            flush(&mut run, out);
            if text == " " && !underline {
                continue;
            }
            let r = Run { col, row, cells: c.width as u16, text: text.to_string(), fg, bold, italic, underline, ascii: simple };
            if simple {
                run = Some(r);
            } else {
                out.runs.push(r);
            }
        }
        flush(&mut run, out);
    }
    if let Some(sel) = selection {
        let (a, b) = sel.ordered();
        for row in a.row..=b.row.min(s.rows.saturating_sub(1)) {
            let from = if row == a.row { a.col } else { 0 };
            let to = if row == b.row { b.col } else { s.cols.saturating_sub(1) };
            if to >= from {
                out.selection.push(Rect { col: from, row, cells: to - from + 1, color: Rgb(0x26, 0x4f, 0x78) });
            }
        }
    }
}
