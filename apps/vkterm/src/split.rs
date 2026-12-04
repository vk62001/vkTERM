//! División en dos con un divisor que se arrastra. La proporción no la guarda el widget:
//! viene del modelo y el arrastre la devuelve con `on_resize`.

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::{self, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, overlay};
use iced::{Color, Element, Event, Length, Point, Rectangle, Size, Vector, mouse};
use vkterm_model::Axis;

pub const GAP: f32 = 1.0;
/// Zona sensible al ratón alrededor del divisor.
const GRAB: f32 = 4.0;

pub struct Split<'a, Message> {
    axis: Axis,
    ratio: f32,
    a: Element<'a, Message>,
    b: Element<'a, Message>,
    color: Color,
    on_resize: Box<dyn Fn(f32) -> Message + 'a>,
}

impl<'a, Message> Split<'a, Message> {
    pub fn new(axis: Axis, ratio: f32, a: impl Into<Element<'a, Message>>, b: impl Into<Element<'a, Message>>, color: Color, on_resize: impl Fn(f32) -> Message + 'a) -> Self {
        Split { axis, ratio, a: a.into(), b: b.into(), color, on_resize: Box::new(on_resize) }
    }

    fn parts(&self, b: Rectangle) -> (Rectangle, Rectangle, Rectangle) {
        match self.axis {
            Axis::Row => {
                let w = ((b.width - GAP) * self.ratio).round().max(0.0);
                (
                    Rectangle { width: w, ..b },
                    Rectangle { x: b.x + w, width: GAP, ..b },
                    Rectangle { x: b.x + w + GAP, width: (b.width - w - GAP).max(0.0), ..b },
                )
            }
            Axis::Column => {
                let h = ((b.height - GAP) * self.ratio).round().max(0.0);
                (
                    Rectangle { height: h, ..b },
                    Rectangle { y: b.y + h, height: GAP, ..b },
                    Rectangle { y: b.y + h + GAP, height: (b.height - h - GAP).max(0.0), ..b },
                )
            }
        }
    }

    fn grab_zone(&self, divider: Rectangle) -> Rectangle {
        match self.axis {
            Axis::Row => Rectangle { x: divider.x - GRAB, width: divider.width + 2.0 * GRAB, ..divider },
            Axis::Column => Rectangle { y: divider.y - GRAB, height: divider.height + 2.0 * GRAB, ..divider },
        }
    }
}

#[derive(Default)]
struct State {
    dragging: bool,
}

impl<'a, Message> Widget<Message, iced::Theme, iced::Renderer> for Split<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.a), Tree::new(&self.b)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.a, &self.b]);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        let size = limits.max();
        let (ra, _, rb) = self.parts(Rectangle { x: 0.0, y: 0.0, width: size.width, height: size.height });
        let na = self.a.as_widget_mut().layout(&mut tree.children[0], renderer, &layout::Limits::new(Size::ZERO, ra.size())).move_to(Point::new(ra.x, ra.y));
        let nb = self.b.as_widget_mut().layout(&mut tree.children[1], renderer, &layout::Limits::new(Size::ZERO, rb.size())).move_to(Point::new(rb.x, rb.y));
        layout::Node::with_children(size, vec![na, nb])
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &iced::Renderer, operation: &mut dyn widget::Operation) {
        let mut ch = layout.children();
        let (la, lb) = (ch.next().unwrap(), ch.next().unwrap());
        self.a.as_widget_mut().operate(&mut tree.children[0], la, renderer, operation);
        self.b.as_widget_mut().operate(&mut tree.children[1], lb, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let (_, divider, _) = self.parts(bounds);
        let zone = self.grab_zone(divider);
        let state = tree.state.downcast_mut::<State>();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if cursor.is_over(zone) => {
                state.dragging = true;
                shell.capture_event();
                return;
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) if state.dragging => {
                let r = match self.axis {
                    Axis::Row => (position.x - bounds.x) / bounds.width.max(1.0),
                    Axis::Column => (position.y - bounds.y) / bounds.height.max(1.0),
                };
                shell.publish((self.on_resize)(r.clamp(0.05, 0.95)));
                shell.capture_event();
                return;
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.dragging => {
                state.dragging = false;
                shell.capture_event();
                return;
            }
            _ => {}
        }
        let mut ch = layout.children();
        let (la, lb) = (ch.next().unwrap(), ch.next().unwrap());
        self.a.as_widget_mut().update(&mut tree.children[0], event, la, cursor, renderer, clipboard, shell, viewport);
        self.b.as_widget_mut().update(&mut tree.children[1], event, lb, cursor, renderer, clipboard, shell, viewport);
    }

    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &iced::Renderer) -> mouse::Interaction {
        let (_, divider, _) = self.parts(layout.bounds());
        if tree.state.downcast_ref::<State>().dragging || cursor.is_over(self.grab_zone(divider)) {
            return match self.axis {
                Axis::Row => mouse::Interaction::ResizingHorizontally,
                Axis::Column => mouse::Interaction::ResizingVertically,
            };
        }
        let mut ch = layout.children();
        let (la, lb) = (ch.next().unwrap(), ch.next().unwrap());
        let a = self.a.as_widget().mouse_interaction(&tree.children[0], la, cursor, viewport, renderer);
        if a != mouse::Interaction::None {
            return a;
        }
        self.b.as_widget().mouse_interaction(&tree.children[1], lb, cursor, viewport, renderer)
    }

    fn draw(&self, tree: &Tree, renderer: &mut iced::Renderer, theme: &iced::Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        use iced::advanced::Renderer as _;
        let mut ch = layout.children();
        let (la, lb) = (ch.next().unwrap(), ch.next().unwrap());
        self.a.as_widget().draw(&tree.children[0], renderer, theme, style, la, cursor, viewport);
        self.b.as_widget().draw(&tree.children[1], renderer, theme, style, lb, cursor, viewport);
        let (_, divider, _) = self.parts(layout.bounds());
        renderer.fill_quad(Quad { bounds: divider, ..Quad::default() }, self.color);
    }

    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, renderer: &iced::Renderer, viewport: &Rectangle, translation: Vector) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        let mut ch = layout.children();
        let (la, lb) = (ch.next().unwrap(), ch.next().unwrap());
        let (ta, tb) = tree.children.split_at_mut(1);
        let a = self.a.as_widget_mut().overlay(&mut ta[0], la, renderer, viewport, translation);
        let b = self.b.as_widget_mut().overlay(&mut tb[0], lb, renderer, viewport, translation);
        let v: Vec<_> = a.into_iter().chain(b).collect();
        (!v.is_empty()).then(|| overlay::Group::with_children(v).overlay())
    }
}

impl<'a, Message: 'a> From<Split<'a, Message>> for Element<'a, Message> {
    fn from(s: Split<'a, Message>) -> Self {
        Element::new(s)
    }
}
