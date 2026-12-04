//! Instantánea de la pantalla visible, igual para los dos motores.

use compact_str::CompactString;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

pub const FLAG_BOLD: u8 = 1;
pub const FLAG_ITALIC: u8 = 2;
pub const FLAG_UNDERLINE: u8 = 4;
pub const FLAG_INVERSE: u8 = 8;
pub const FLAG_DIM: u8 = 16;
pub const FLAG_STRIKE: u8 = 32;
pub const FLAG_INVISIBLE: u8 = 64;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    /// El grafema; vacío si la celda está en blanco o es la cola de un carácter ancho.
    pub text: CompactString,
    /// 1 normal, 2 cabeza de un carácter ancho, 0 cola de un carácter ancho.
    pub width: u8,
    pub fg: Rgb,
    pub bg: Rgb,
    pub flags: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorState {
    pub col: u16,
    pub row: u16,
    pub visible: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Screen {
    pub cols: u16,
    pub rows: u16,
    /// `rows * cols` celdas, fila a fila.
    pub cells: Vec<Cell>,
    pub cursor: CursorState,
    pub alt_screen: bool,
}

impl Screen {
    pub fn reset(&mut self, cols: u16, rows: u16) {
        self.cols = cols;
        self.rows = rows;
        self.cells.clear();
        self.cells.resize(cols as usize * rows as usize, Cell::default());
    }

    pub fn cell(&self, row: u16, col: u16) -> &Cell {
        &self.cells[row as usize * self.cols as usize + col as usize]
    }

    pub fn cell_mut(&mut self, row: u16, col: u16) -> &mut Cell {
        let cols = self.cols as usize;
        &mut self.cells[row as usize * cols + col as usize]
    }

    /// El texto de una fila, sin los espacios del final.
    pub fn row_text(&self, row: u16) -> String {
        let mut s = String::new();
        for col in 0..self.cols {
            let c = self.cell(row, col);
            if c.width == 0 {
                continue;
            }
            if c.text.is_empty() {
                s.push(' ');
            } else {
                s.push_str(&c.text);
            }
        }
        s.truncate(s.trim_end().len());
        s
    }

    /// Todas las filas, separadas por `\n`, sin las filas vacías del final.
    pub fn text(&self) -> String {
        let mut lines: Vec<String> = (0..self.rows).map(|r| self.row_text(r)).collect();
        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        lines.join("\n")
    }
}
