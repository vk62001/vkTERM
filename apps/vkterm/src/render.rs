//! Plan de dibujo de un terminal: de la pantalla del motor a rectángulos y tramos de texto.
//! Es el de la Fase 1A (`vkterm-session::render`) con los colores del tema: cada tramo
//! empieza en su celda (no se fía del avance de la fuente) y los grafemas no ASCII o
//! anchos van solos, en la celda que les asignó el motor.

use vkterm_term::palette::Colors;
use vkterm_term::screen::{self, Rgb, Screen};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellPos {
    pub row: u16,
    pub col: u16,
}

/// Selección sobre la rejilla visible (inicio y fin en cualquier orden).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: CellPos,
    pub head: CellPos,
}

impl Selection {
    pub fn ordered(&self) -> (CellPos, CellPos) {
        let (a, b) = (self.anchor, self.head);
        if (a.row, a.col) <= (b.row, b.col) { (a, b) } else { (b, a) }
    }
}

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
    pub cells: u16,
    pub text: String,
    pub fg: Rgb,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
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

pub fn plan(s: &Screen, focused: bool, show_cursor: bool, selection: Option<&Selection>, theme: &Colors, sel_color: Rgb, out: &mut Frame) {
    out.backgrounds.clear();
    out.selection.clear();
    out.runs.clear();
    let cursor_cell = (s.cursor.visible && show_cursor).then_some((s.cursor.row, s.cursor.col));
    out.cursor = cursor_cell.map(|(r, c)| (r, c, focused));
    for row in 0..s.rows {
        let mut col = 0;
        while col < s.cols {
            let (_, bg) = colors(s.cell(row, col));
            let start = col;
            while col < s.cols && colors(s.cell(row, col)).1 == bg {
                col += 1;
            }
            if bg != theme.bg {
                out.backgrounds.push(Rect { col: start, row, cells: col - start, color: bg });
            }
        }
        let mut run: Option<Run> = None;
        let flush = |run: &mut Option<Run>, out: &mut Frame| {
            if let Some(r) = run.take() {
                if !r.text.trim_end().is_empty() || r.underline || r.strike {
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
                fg = theme.bg;
            }
            let bold = c.flags & screen::FLAG_BOLD != 0;
            let italic = c.flags & screen::FLAG_ITALIC != 0;
            let underline = c.flags & screen::FLAG_UNDERLINE != 0;
            let strike = c.flags & screen::FLAG_STRIKE != 0;
            let text: &str = if c.text.is_empty() { " " } else { &c.text };
            let simple = c.width == 1 && text.len() == 1 && text.is_ascii();
            let joinable = run
                .as_ref()
                .is_some_and(|r| r.ascii && simple && r.fg == fg && r.bold == bold && r.italic == italic && r.underline == underline && r.strike == strike && r.col + r.cells == col);
            if joinable {
                let r = run.as_mut().unwrap();
                r.text.push_str(text);
                r.cells += 1;
                continue;
            }
            flush(&mut run, out);
            if text == " " && !underline && !strike {
                continue;
            }
            let r = Run { col, row, cells: c.width as u16, text: text.to_string(), fg, bold, italic, underline, strike, ascii: simple };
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
                out.selection.push(Rect { col: from, row, cells: to - from + 1, color: sel_color });
            }
        }
    }
}

/// Texto de una selección: grafemas completos, sin los espacios del final de cada fila.
pub fn selection_text(s: &Screen, sel: &Selection) -> String {
    let (a, b) = sel.ordered();
    let mut lines = Vec::new();
    for row in a.row..=b.row.min(s.rows.saturating_sub(1)) {
        let from = if row == a.row { a.col } else { 0 };
        let to = if row == b.row { b.col } else { s.cols.saturating_sub(1) };
        let mut line = String::new();
        let mut col = from;
        if col > 0 && col < s.cols && s.cell(row, col).width == 0 {
            col -= 1;
        }
        while col <= to.min(s.cols.saturating_sub(1)) {
            let c = s.cell(row, col);
            if c.width != 0 {
                line.push_str(if c.text.is_empty() { " " } else { &c.text });
            }
            col += 1;
        }
        lines.push(line.trim_end().to_string());
    }
    lines.join("\n")
}

/// La palabra (o ruta, o URL) bajo una celda, para el doble clic.
pub fn word_at(s: &Screen, pos: CellPos) -> Selection {
    let is_word = |row: u16, col: u16| {
        let t = &s.cell(row, col).text;
        !t.is_empty() && t.chars().all(|ch| ch.is_alphanumeric() || "-_./~:@%+#=?&".contains(ch) || !ch.is_ascii())
    };
    let row = pos.row.min(s.rows.saturating_sub(1));
    let col = pos.col.min(s.cols.saturating_sub(1));
    if !is_word(row, col) {
        return Selection { anchor: CellPos { row, col }, head: CellPos { row, col } };
    }
    let mut a = col;
    while a > 0 && (is_word(row, a - 1) || s.cell(row, a - 1).width == 0) {
        a -= 1;
    }
    let mut b = col;
    while b + 1 < s.cols && (is_word(row, b + 1) || s.cell(row, b + 1).width == 0) {
        b += 1;
    }
    Selection { anchor: CellPos { row, col: a }, head: CellPos { row, col: b } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vkterm_term::screen::Cell;

    fn screen(lines: &[&str]) -> Screen {
        let mut s = Screen::default();
        s.reset(20, lines.len() as u16);
        for (r, l) in lines.iter().enumerate() {
            for (c, ch) in l.chars().enumerate() {
                *s.cell_mut(r as u16, c as u16) = Cell { text: ch.to_string().into(), width: 1, ..Default::default() };
            }
        }
        s
    }

    #[test]
    fn doble_clic_selecciona_la_palabra_o_la_ruta() {
        let s = screen(&["ls ~/src/main.rs ok"]);
        let w = word_at(&s, CellPos { row: 0, col: 6 });
        assert_eq!(selection_text(&s, &w), "~/src/main.rs");
        let w = word_at(&s, CellPos { row: 0, col: 2 });
        assert_eq!(w.anchor, w.head);
    }
}
