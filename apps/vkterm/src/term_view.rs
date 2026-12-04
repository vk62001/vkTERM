//! Un panel de terminal: dibuja la pantalla del motor y gestiona el ratón (foco,
//! selección, rueda e historial, o los informes SGR si el programa pidió el ratón).

use iced::advanced::input_method::{self, InputMethod};
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::text::{self, Paragraph as _, Text};
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget};
use iced::{Border, Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Size, mouse, window};
use vkterm_model::PaneId;
use vkterm_term::key::{Code, KeyEvent, Mods};
use vkterm_term::mouse::{MouseAction, MouseButton, MouseEvent};

use crate::render::{CellPos, Selection, word_at};
use crate::theme::c;
use crate::{App, Message};

pub const PAD_X: f32 = 6.0;
pub const PAD_Y: f32 = 4.0;

pub struct TermView<'a> {
    app: &'a App,
    pane: PaneId,
}

impl<'a> TermView<'a> {
    pub fn new(app: &'a App, pane: PaneId) -> Self {
        TermView { app, pane }
    }

    fn cell_at(&self, bounds: Rectangle, p: Point) -> CellPos {
        let (cw, ch) = self.app.cell();
        let (cols, rows) = self.app.grid(self.pane);
        let col = ((p.x - bounds.x - PAD_X) / cw).floor().max(0.0) as u16;
        let row = ((p.y - bounds.y - PAD_Y) / ch).floor().max(0.0) as u16;
        CellPos { row: row.min(rows.saturating_sub(1)), col: col.min(cols.saturating_sub(1)) }
    }
}

#[derive(Default)]
struct State {
    dragging: bool,
    last_click: Option<iced::advanced::mouse::Click>,
    /// Botón que se está informando al programa (SGR).
    reporting: Option<MouseButton>,
    /// Desplazamiento de la rueda pendiente (trackpad), en filas.
    wheel: f32,
}

/// Mide la celda de la fuente monoespaciada actual.
pub fn measure_cell(font: Font, size: f32) -> (f32, f32) {
    let ch = (size * 1.3).ceil();
    let p = <iced::Renderer as text::Renderer>::Paragraph::with_text(Text {
        content: "MMMMMMMMMMMMMMMMMMMM",
        bounds: Size::INFINITE,
        size: Pixels(size),
        line_height: text::LineHeight::Absolute(Pixels(ch)),
        font,
        align_x: text::Alignment::Left,
        align_y: iced::alignment::Vertical::Top,
        shaping: text::Shaping::Basic,
        wrapping: text::Wrapping::None,
    });
    ((p.min_bounds().width / 20.0).max(1.0), ch)
}

fn text_spec(content: String, width: f32, ch: f32, font: Font, size: f32, shaping: text::Shaping) -> Text<String, Font> {
    Text {
        content,
        bounds: Size::new(width, ch),
        size: Pixels(size),
        line_height: text::LineHeight::Absolute(Pixels(ch)),
        font,
        align_x: text::Alignment::Left,
        align_y: iced::alignment::Vertical::Top,
        shaping,
        wrapping: text::Wrapping::None,
    }
}

impl<'a> Widget<Message, iced::Theme, iced::Renderer> for TermView<'a> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        let size = limits.max();
        let (cw, ch) = self.app.cell();
        let cols = ((size.width - 2.0 * PAD_X) / cw).floor().max(2.0) as u16;
        let rows = ((size.height - 2.0 * PAD_Y) / ch).floor().max(1.0) as u16;
        self.app.resize_pane(self.pane, cols, rows);
        layout::Node::new(size)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let app = self.app;
        let pane = self.pane;
        let bounds = layout.bounds();
        let state = tree.state.downcast_mut::<State>();
        let focused = app.focused_pane() == Some(pane);
        match event {
            Event::Window(window::Event::RedrawRequested(_)) if focused && app.overlay_closed() => {
                // El IME se pide en cada fotograma, con el cursor del terminal.
                if let Some(cur) = app.cursor_of(pane) {
                    let (cw, ch) = app.cell();
                    let rect = Rectangle { x: bounds.x + PAD_X + cur.col as f32 * cw, y: bounds.y + PAD_Y + cur.row as f32 * ch, width: cw, height: ch };
                    let pre = app.preedit.borrow().clone();
                    shell.request_input_method(&InputMethod::Enabled {
                        cursor: rect,
                        purpose: input_method::Purpose::Terminal,
                        preedit: (!pre.is_empty()).then(|| input_method::Preedit { content: pre, selection: None, text_size: Some(Pixels(app.font_size)) }),
                    });
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(b)) => {
                let Some(pos) = cursor.position_over(bounds) else { return };
                if !focused {
                    shell.publish(Message::Focus(pane));
                }
                let cell = self.cell_at(bounds, pos);
                let mods = app.mods.get();
                let button = crate::keys::button(*b);
                // ⌘clic en un enlace o una ruta: se abre (también con un programa que usa el ratón).
                if *b == mouse::Button::Left && mods.contains(Mods::SUPER) && app.link_at(pane, cell).is_some() {
                    shell.publish(Message::OpenLink(pane, cell));
                    shell.capture_event();
                    return;
                }
                if app.mouse_reporting(pane) && !mods.contains(Mods::SHIFT) {
                    app.send_mouse(pane, MouseEvent { action: MouseAction::Press, button, col: cell.col, row: cell.row, mods });
                    state.reporting = Some(button);
                    shell.capture_event();
                    return;
                }
                match b {
                    mouse::Button::Left => {
                        let click = iced::advanced::mouse::Click::new(pos, mouse::Button::Left, state.last_click);
                        state.last_click = Some(click);
                        let sel = match click.kind() {
                            iced::advanced::mouse::click::Kind::Single => Selection { anchor: cell, head: cell },
                            iced::advanced::mouse::click::Kind::Double => app.with_screen(pane, |s| word_at(s, cell)).unwrap_or(Selection { anchor: cell, head: cell }),
                            iced::advanced::mouse::click::Kind::Triple => {
                                let (cols, _) = app.grid(pane);
                                Selection { anchor: CellPos { row: cell.row, col: 0 }, head: CellPos { row: cell.row, col: cols.saturating_sub(1) } }
                            }
                        };
                        app.set_selection(pane, Some(sel));
                        state.dragging = click.kind() == iced::advanced::mouse::click::Kind::Single;
                        shell.request_redraw();
                    }
                    mouse::Button::Right => shell.publish(Message::ContextMenu(pane, pos)),
                    _ => {}
                }
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if state.dragging {
                    let cell = self.cell_at(bounds, *position);
                    if let Some(mut sel) = app.selection(pane) {
                        if sel.head != cell {
                            sel.head = cell;
                            app.set_selection(pane, Some(sel));
                            shell.request_redraw();
                        }
                    }
                    shell.capture_event();
                } else if let Some(button) = state.reporting {
                    if cursor.is_over(bounds) {
                        let cell = self.cell_at(bounds, *position);
                        app.send_mouse(pane, MouseEvent { action: MouseAction::Motion, button, col: cell.col, row: cell.row, mods: app.mods.get() });
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(_)) => {
                if state.dragging {
                    state.dragging = false;
                    if app.selection(pane).is_some_and(|s| s.anchor == s.head) {
                        app.set_selection(pane, None);
                        shell.request_redraw();
                    }
                    shell.capture_event();
                } else if let Some(button) = state.reporting.take() {
                    let pos = cursor.position().unwrap_or(Point::ORIGIN);
                    let cell = self.cell_at(bounds, pos);
                    app.send_mouse(pane, MouseEvent { action: MouseAction::Release, button, col: cell.col, row: cell.row, mods: app.mods.get() });
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let Some(pos) = cursor.position_over(bounds) else { return };
                let (_, ch) = app.cell();
                let lines = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y * 3.0,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / ch,
                };
                state.wheel += lines;
                let n = state.wheel.trunc() as i32;
                if n == 0 {
                    shell.capture_event();
                    return;
                }
                state.wheel -= n as f32;
                let cell = self.cell_at(bounds, pos);
                if app.mouse_reporting(pane) {
                    let button = if n > 0 { MouseButton::WheelUp } else { MouseButton::WheelDown };
                    for _ in 0..n.unsigned_abs().min(10) {
                        app.send_mouse(pane, MouseEvent { action: MouseAction::Press, button, col: cell.col, row: cell.row, mods: app.mods.get() });
                    }
                } else if app.alt_screen(pane) {
                    // Pantalla alternativa sin ratón (less, man…): la rueda son flechas.
                    let code = if n > 0 { Code::ArrowUp } else { Code::ArrowDown };
                    for _ in 0..n.unsigned_abs().min(10) {
                        app.send_key(pane, &KeyEvent::named(code, Mods::NONE));
                    }
                } else {
                    app.scroll(pane, -(n as isize));
                }
                shell.request_redraw();
                shell.capture_event();
            }
            _ => {}
        }
    }

    fn mouse_interaction(&self, _tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, _viewport: &Rectangle, _renderer: &iced::Renderer) -> mouse::Interaction {
        let bounds = layout.bounds();
        let Some(pos) = cursor.position_over(bounds) else { return mouse::Interaction::None };
        if self.app.mods.get().contains(Mods::SUPER) && self.app.link_at(self.pane, self.cell_at(bounds, pos)).is_some() {
            return mouse::Interaction::Pointer;
        }
        if !self.app.mouse_reporting(self.pane) { mouse::Interaction::Text } else { mouse::Interaction::None }
    }

    fn draw(&self, _tree: &Tree, renderer: &mut iced::Renderer, _theme: &iced::Theme, _style: &renderer::Style, layout: Layout<'_>, _cursor: mouse::Cursor, _viewport: &Rectangle) {
        use iced::advanced::Renderer as _;
        use iced::advanced::text::Renderer as _;
        let app = self.app;
        let pane = self.pane;
        let bounds = layout.bounds();
        let theme = &app.theme;
        let (cw, ch) = app.cell();
        let font = app.font;
        let size = app.font_size;
        let focused = app.focused_pane() == Some(pane) && app.window_focused.get();
        renderer.fill_quad(Quad { bounds, ..Quad::default() }, c(theme.term.bg));
        let Some((frame, cursor_cell, scrollbar)) = app.frame_of(pane, focused) else { return };
        let (ox, oy) = (bounds.x + PAD_X, bounds.y + PAD_Y);
        let cell_rect = |col: u16, row: u16, cells: u16| Rectangle { x: ox + col as f32 * cw, y: oy + row as f32 * ch, width: cells as f32 * cw, height: ch };
        renderer.with_layer(bounds, |renderer| {
            for b in frame.backgrounds.iter().chain(frame.selection.iter()) {
                renderer.fill_quad(Quad { bounds: cell_rect(b.col, b.row, b.cells), ..Quad::default() }, c(b.color));
            }
            if let Some((visible, current)) = app.find_spans(pane) {
                let mut hl = theme.ui.warning;
                hl.a = 0.35;
                for s in &visible {
                    renderer.fill_quad(Quad { bounds: cell_rect(s.from, s.row, s.to - s.from + 1), ..Quad::default() }, hl);
                }
                for s in &current {
                    let b = cell_rect(s.from, s.row, s.to - s.from + 1);
                    renderer.fill_quad(Quad { bounds: b, border: Border { color: theme.ui.warning, width: 1.5, radius: 2.0.into() }, ..Quad::default() }, hl);
                }
            }
            if let Some((row, col, true)) = frame.cursor {
                renderer.fill_quad(Quad { bounds: cell_rect(col, row, 1), ..Quad::default() }, c(theme.term.cursor));
            }
            for run in &frame.runs {
                let f = Font {
                    weight: if run.bold { iced::font::Weight::Bold } else { iced::font::Weight::Normal },
                    style: if run.italic { iced::font::Style::Italic } else { iced::font::Style::Normal },
                    ..font
                };
                let pos = cell_rect(run.col, run.row, run.cells);
                let shaping = if run.ascii { text::Shaping::Basic } else { text::Shaping::Advanced };
                renderer.fill_text(text_spec(run.text.clone(), pos.width + cw, ch, f, size, shaping), Point::new(pos.x, pos.y), c(run.fg), bounds);
                if run.underline {
                    renderer.fill_quad(Quad { bounds: Rectangle { y: pos.y + ch - 2.0, height: 1.0, ..pos }, ..Quad::default() }, c(run.fg));
                }
                if run.strike {
                    renderer.fill_quad(Quad { bounds: Rectangle { y: pos.y + ch / 2.0, height: 1.0, ..pos }, ..Quad::default() }, c(run.fg));
                }
            }
            if let Some((row, col, false)) = frame.cursor {
                let b = cell_rect(col, row, 1);
                renderer.fill_quad(Quad { bounds: b, border: Border { color: c(theme.term.cursor), width: 1.0, radius: 0.0.into() }, ..Quad::default() }, Color::TRANSPARENT);
            }
            // Composición del IME en curso, sobre el cursor.
            if focused {
                let pre = app.preedit.borrow();
                if !pre.is_empty() {
                    if let Some(cur) = cursor_cell {
                        let b = cell_rect(cur.col, cur.row, vkterm_term::width::str_width(&pre).max(1) as u16);
                        renderer.fill_quad(Quad { bounds: b, ..Quad::default() }, c(theme.term.bg));
                        renderer.fill_text(text_spec(pre.clone(), b.width + cw, ch, font, size, text::Shaping::Advanced), Point::new(b.x, b.y), c(theme.term.fg), bounds);
                        renderer.fill_quad(Quad { bounds: Rectangle { y: b.y + ch - 2.0, height: 1.0, ..b }, ..Quad::default() }, c(theme.term.fg));
                    }
                }
            }
            // Posición en el historial cuando no se está abajo del todo.
            if let Some(sb) = scrollbar.filter(|s| !s.at_bottom() && s.total > 0) {
                let h = bounds.height * (sb.len as f32 / sb.total as f32).max(0.05);
                let y = bounds.y + (bounds.height - h) * (sb.offset as f32 / (sb.total - sb.len).max(1) as f32);
                let mut col = theme.ui.fg;
                col.a = 0.35;
                renderer.fill_quad(Quad { bounds: Rectangle { x: bounds.x + bounds.width - 5.0, y, width: 4.0, height: h }, border: Border { radius: 2.0.into(), ..Border::default() }, ..Quad::default() }, col);
            }
            // Pegado sin corchetes de varias líneas: se pregunta antes.
            if let Some(lines) = app.pending_paste_lines(pane) {
                let banner = Rectangle { x: bounds.x, y: bounds.y, width: bounds.width, height: ch + 8.0 };
                renderer.fill_quad(Quad { bounds: banner, ..Quad::default() }, theme.ui.warning);
                let msg = format!("Pegar {lines} línea(s) sin corchetes ejecuta cada una: Enter pegar · Esc cancelar");
                renderer.fill_text(text_spec(msg, banner.width, ch, font, size, text::Shaping::Advanced), Point::new(banner.x + 8.0, banner.y + 4.0), Color::BLACK, banner);
            }
            if !focused && app.dim_unfocused() {
                let mut dim = theme.ui.inactive_bg;
                dim.a = 0.35;
                renderer.fill_quad(Quad { bounds, ..Quad::default() }, dim);
            }
        });
    }
}

impl<'a> From<TermView<'a>> for Element<'a, Message> {
    fn from(w: TermView<'a>) -> Self {
        Element::new(w)
    }
}
