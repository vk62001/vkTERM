//! Margen de números de línea del editor. El `text_editor` de iced no lo tiene: se dibuja
//! al lado y, al dibujar, lee del editor interno dónde quedó cada línea (desplazamiento y
//! líneas partidas incluidos), así nunca se desfasa del texto.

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
}

impl<'a> Gutter<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(content: &'a Content, font: Font, size: f32, cw: f32, top: f32, color: Color, current: Color, background: Color) -> Self {
        Gutter { content, font, size, cw, top, color, current, background }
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
