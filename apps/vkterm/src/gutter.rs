//! Margen de números de línea del editor. El `text_editor` de iced no lo tiene: se dibuja
//! al lado y, al dibujar, lee del editor interno dónde quedó cada línea (desplazamiento y
//! líneas partidas incluidos), así nunca se desfasa del texto. Lo mismo para los
//! subrayados de los errores y avisos del servidor de lenguaje ([`Squiggles`]).

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::text::{self, Text};
use iced::advanced::widget::Tree;
use iced::advanced::Widget;
use iced::widget::text_editor::Content;
use iced::{Color, Element, Font, Length, Pixels, Point, Rectangle, Size, mouse};

use crate::Message;

pub struct Gutter<'a> {
    content: &'a Content,
    font: Font,
    size: f32,
    /// Ancho de un carácter de la fuente monoespaciada.
    cw: f32,
    /// Lo mismo que el relleno superior del editor, para que las líneas coincidan.
    top: f32,
    color: Color,
    current: Color,
    background: Color,
    /// Líneas con problemas y su color (el del más grave).
    marks: Vec<(usize, Color)>,
}

impl<'a> Gutter<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(content: &'a Content, font: Font, size: f32, cw: f32, top: f32, color: Color, current: Color, background: Color) -> Self {
        Gutter { content, font, size, cw, top, color, current, background, marks: Vec::new() }
    }

    pub fn marks(mut self, marks: Vec<(usize, Color)>) -> Self {
        self.marks = marks;
        self
    }

    fn digits(&self) -> usize {
        self.content.line_count().max(1).to_string().len().max(2)
    }
}

impl<'a> Widget<Message, iced::Theme, iced::Renderer> for Gutter<'a> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Fill)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        let width = (self.digits() as f32 + 2.0) * self.cw;
        layout::Node::new(Size::new(width, limits.max().height))
    }

    fn draw(&self, _tree: &Tree, renderer: &mut iced::Renderer, _theme: &iced::Theme, _style: &renderer::Style, layout: Layout<'_>, _cursor: mouse::Cursor, _viewport: &Rectangle) {
        use iced::advanced::Renderer as _;
        use iced::advanced::text::Renderer as _;
        let bounds = layout.bounds();
        renderer.fill_quad(renderer::Quad { bounds, ..Default::default() }, self.background);
        let digits = self.digits();
        let current = self.content.cursor().position.line;
        let mut rows = Vec::new();
        self.content.with_editor(|e| {
            for run in e.buffer().layout_runs() {
                // Solo la primera fila de cada línea: las partidas no llevan número.
                if run.glyphs.first().is_none_or(|g| g.start == 0) && rows.last().is_none_or(|&(l, _, _)| l != run.line_i) {
                    rows.push((run.line_i, run.line_top, run.line_height));
                }
            }
        });
        for (line, top, height) in rows {
            let y = bounds.y + self.top + top;
            if y > bounds.y + bounds.height {
                break;
            }
            if let Some((_, c)) = self.marks.iter().find(|(l, _)| *l == line) {
                renderer.fill_quad(renderer::Quad { bounds: Rectangle { x: bounds.x + 2.0, y, width: 3.0, height }, ..Default::default() }, *c);
            }
            let label = format!("{:>digits$} ", line + 1);
            let t = Text {
                content: label,
                bounds: Size::new(bounds.width, height),
                size: Pixels(self.size),
                line_height: text::LineHeight::Absolute(Pixels(height)),
                font: self.font,
                align_x: text::Alignment::Left,
                align_y: iced::alignment::Vertical::Top,
                shaping: text::Shaping::Basic,
                wrapping: text::Wrapping::None,
            };
            renderer.fill_text(t, Point::new(bounds.x + self.cw, y), if line == current { self.current } else { self.color }, bounds);
        }
    }
}

impl<'a> From<Gutter<'a>> for Element<'a, Message> {
    fn from(g: Gutter<'a>) -> Self {
        Element::new(g)
    }
}

/// Subrayado ondulado de los problemas, encima del editor (no recibe el ratón).
pub struct Squiggles<'a> {
    content: &'a Content,
    /// Inicio y fin (línea, byte) y color.
    spans: Vec<((usize, usize), (usize, usize), Color)>,
    /// El relleno del editor: dónde empieza el texto.
    left: f32,
    top: f32,
    /// Aquí se apunta, al dibujar, dónde empieza el texto en la ventana.
    origin: Option<&'a std::cell::Cell<Point>>,
}

impl<'a> Squiggles<'a> {
    pub fn new(content: &'a Content, spans: Vec<((usize, usize), (usize, usize), Color)>, left: f32, top: f32) -> Self {
        Squiggles { content, spans, left, top, origin: None }
    }

    pub fn origin(mut self, cell: &'a std::cell::Cell<Point>) -> Self {
        self.origin = Some(cell);
        self
    }
}

impl<'a> Widget<Message, iced::Theme, iced::Renderer> for Squiggles<'a> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(&self, _tree: &Tree, renderer: &mut iced::Renderer, _theme: &iced::Theme, _style: &renderer::Style, layout: Layout<'_>, _cursor: mouse::Cursor, _viewport: &Rectangle) {
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        if let Some(o) = self.origin {
            o.set(Point::new(bounds.x + self.left, bounds.y + self.top));
        }
        if self.spans.is_empty() {
            return;
        }
        let mut lines: Vec<(f32, f32, f32, Color)> = Vec::new();
        self.content.with_editor(|e| {
            for run in e.buffer().layout_runs() {
                for &((sl, sb), (el, eb), color) in &self.spans {
                    if run.line_i < sl || run.line_i > el {
                        continue;
                    }
                    let from = if run.line_i == sl { sb } else { 0 };
                    let to = if run.line_i == el { eb } else { usize::MAX };
                    let mut x0 = f32::MAX;
                    let mut x1 = f32::MIN;
                    for g in run.glyphs {
                        // Un problema sin anchura subraya el carácter donde está.
                        let hit = if from == to { g.start <= from && from < g.end.max(g.start + 1) } else { g.end > from && g.start < to };
                        if hit {
                            x0 = x0.min(g.x);
                            x1 = x1.max(g.x + g.w);
                        }
                    }
                    if x0 > x1 && from == to && run.glyphs.last().is_none_or(|g| g.end <= from) {
                        // Al final de la línea: una marca corta detrás del último carácter.
                        let x = run.line_w;
                        x0 = x;
                        x1 = x + 6.0;
                    }
                    if x0 <= x1 {
                        lines.push((x0, x1, run.line_top + run.line_height - 2.0, color));
                    }
                }
            }
        });
        for (x0, x1, y, color) in lines {
            let (x0, x1, y) = (bounds.x + self.left + x0, bounds.x + self.left + x1, bounds.y + self.top + y);
            if y > bounds.y + bounds.height {
                continue;
            }
            // Onda de 4 px: tramos de 2 px arriba y abajo.
            let mut x = x0;
            let mut up = false;
            while x < x1 {
                let w = (x1 - x).min(2.0);
                renderer.fill_quad(renderer::Quad { bounds: Rectangle { x, y: if up { y - 1.0 } else { y }, width: w, height: 1.0 }, ..Default::default() }, color);
                x += 2.0;
                up = !up;
            }
        }
    }
}

impl<'a> From<Squiggles<'a>> for Element<'a, Message> {
    fn from(s: Squiggles<'a>) -> Self {
        Element::new(s)
    }
}

/// Los cursores de más del multicursor (el `text_editor` de iced solo dibuja uno): su
/// selección y una barra donde escriben.
pub struct Carets<'a> {
    content: &'a Content,
    cursors: &'a [iced::widget::text_editor::Cursor],
    left: f32,
    top: f32,
    caret: Color,
    selection: Color,
}

impl<'a> Carets<'a> {
    pub fn new(content: &'a Content, cursors: &'a [iced::widget::text_editor::Cursor], left: f32, top: f32, caret: Color, selection: Color) -> Self {
        Carets { content, cursors, left, top, caret, selection }
    }
}

impl<'a> Widget<Message, iced::Theme, iced::Renderer> for Carets<'a> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(&self, _tree: &Tree, renderer: &mut iced::Renderer, _theme: &iced::Theme, _style: &renderer::Style, layout: Layout<'_>, _cursor: mouse::Cursor, _viewport: &Rectangle) {
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        let mut quads: Vec<(Rectangle, Color)> = Vec::new();
        self.content.with_editor(|e| {
            for run in e.buffer().layout_runs() {
                let line = run.line_i;
                let first = run.glyphs.first().map_or(0, |g| g.start);
                let last = run.glyphs.last().map_or(0, |g| g.end);
                let x_of = |b: usize| run.glyphs.iter().find(|g| g.start <= b && b < g.end).map(|g| g.x);
                for c in self.cursors {
                    let p = c.position;
                    // La barra, en la fila que tiene ese byte (o al final de la última).
                    if p.line == line {
                        let x = x_of(p.column).or_else(|| (p.column >= last && p.column >= first).then_some(run.line_w));
                        if let Some(x) = x {
                            quads.push((Rectangle { x, y: run.line_top, width: 2.0, height: run.line_height }, self.caret));
                        }
                    }
                    let Some(a) = c.selection.filter(|a| *a != p) else { continue };
                    let (s, e) = if (a.line, a.column) < (p.line, p.column) { (a, p) } else { (p, a) };
                    if line < s.line || line > e.line {
                        continue;
                    }
                    let from = if line == s.line { s.column } else { 0 };
                    let to = if line == e.line { e.column } else { usize::MAX };
                    let mut x0 = f32::MAX;
                    let mut x1 = f32::MIN;
                    for g in run.glyphs {
                        if g.end > from && g.start < to {
                            x0 = x0.min(g.x);
                            x1 = x1.max(g.x + g.w);
                        }
                    }
                    if line < e.line && from >= last {
                        // Línea vacía o el salto de línea: un trocito.
                        x0 = x0.min(run.line_w);
                        x1 = x1.max(run.line_w + 6.0);
                    }
                    if x0 < x1 {
                        quads.push((Rectangle { x: x0, y: run.line_top, width: x1 - x0, height: run.line_height }, self.selection));
                    }
                }
            }
        });
        for (r, color) in quads {
            let r = Rectangle { x: bounds.x + self.left + r.x, y: bounds.y + self.top + r.y, ..r };
            if r.y > bounds.y + bounds.height || r.y + r.height < bounds.y {
                continue;
            }
            renderer.fill_quad(renderer::Quad { bounds: r, ..Default::default() }, color);
        }
    }
}

impl<'a> From<Carets<'a>> for Element<'a, Message> {
    fn from(c: Carets<'a>) -> Self {
        Element::new(c)
    }
}

/// Guías de sangría: una raya fina en cada nivel (cuatro columnas o un tabulador). Las
/// líneas vacías toman la sangría menor de las de alrededor, así las guías no se cortan.
pub struct Guides<'a> {
    content: &'a Content,
    left: f32,
    top: f32,
    cw: f32,
    color: Color,
}

impl<'a> Guides<'a> {
    pub fn new(content: &'a Content, left: f32, top: f32, cw: f32, color: Color) -> Self {
        Guides { content, left, top, cw, color }
    }
}

/// Columnas de sangría de una línea (un tabulador son cuatro); `None` si está en blanco.
pub fn indent_of(line: &str) -> Option<usize> {
    if line.trim().is_empty() {
        return None;
    }
    Some(line.chars().take_while(|c| *c == ' ' || *c == '\t').map(|c| if c == '\t' { 4 } else { 1 }).sum())
}

impl<'a> Widget<Message, iced::Theme, iced::Renderer> for Guides<'a> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(&self, _tree: &Tree, renderer: &mut iced::Renderer, _theme: &iced::Theme, _style: &renderer::Style, layout: Layout<'_>, _cursor: mouse::Cursor, _viewport: &Rectangle) {
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        let count = self.content.line_count();
        let near = |from: usize, up: bool| {
            let mut i = from;
            for _ in 0..200 {
                if (up && i == 0) || (!up && i + 1 >= count) {
                    return 0;
                }
                i = if up { i - 1 } else { i + 1 };
                if let Some(n) = self.content.line(i).and_then(|l| indent_of(&l.text)) {
                    return n;
                }
            }
            0
        };
        let mut rows = Vec::new();
        self.content.with_editor(|e| {
            for run in e.buffer().layout_runs() {
                if run.glyphs.first().is_none_or(|g| g.start == 0) && rows.last().is_none_or(|&(l, _, _, _)| l != run.line_i) {
                    rows.push((run.line_i, run.line_top, run.line_height, indent_of(run.text)));
                }
            }
        });
        for (line, top, height, indent) in rows {
            let indent = indent.unwrap_or_else(|| near(line, true).min(near(line, false)));
            let y = bounds.y + self.top + top;
            if y > bounds.y + bounds.height {
                break;
            }
            for col in (0..indent).step_by(4) {
                let x = bounds.x + self.left + col as f32 * self.cw;
                renderer.fill_quad(renderer::Quad { bounds: Rectangle { x: x.round(), y, width: 1.0, height }, ..Default::default() }, self.color);
            }
        }
    }
}

impl<'a> From<Guides<'a>> for Element<'a, Message> {
    fn from(g: Guides<'a>) -> Self {
        Element::new(g)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sangria() {
        assert_eq!(super::indent_of("        x"), Some(8));
        assert_eq!(super::indent_of("\tx"), Some(4));
        assert_eq!(super::indent_of("   "), None);
        assert_eq!(super::indent_of("x"), Some(0));
    }
}
