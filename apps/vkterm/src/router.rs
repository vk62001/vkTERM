//! El enrutador del teclado: envuelve toda la ventana y ve cada tecla antes que nadie.
//! Primero el mapa de atajos del modelo (la única autoridad); si la tecla no es un
//! atajo, va al panel con el foco: al terminal directamente (sin esperar a `update`) o,
//! si es el editor o un campo de texto, a sus widgets.

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{self, Tree};
use iced::advanced::{Clipboard, Shell, Widget, overlay};
use iced::keyboard;
use iced::{Element, Event, Length, Rectangle, Size, Vector, mouse};

use crate::{App, Message, Routed};

pub struct Router<'a> {
    app: &'a App,
    content: Element<'a, Message>,
}

impl<'a> Router<'a> {
    pub fn new(app: &'a App, content: impl Into<Element<'a, Message>>) -> Self {
        Router { app, content: content.into() }
    }
}

impl<'a> Widget<Message, iced::Theme, iced::Renderer> for Router<'a> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &iced::Renderer, operation: &mut dyn widget::Operation) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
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
        match event {
            Event::Mouse(mouse::Event::CursorMoved { position }) => self.app.cursor_pos.set(*position),
            Event::Window(iced::window::Event::Resized(size)) | Event::Window(iced::window::Event::Opened { size, .. }) => self.app.window_size.set(*size),
            _ => {}
        }
        let routed = match event {
            Event::Keyboard(k) => self.app.route_key(k),
            Event::InputMethod(e) => self.app.route_ime(e),
            Event::Window(iced::window::Event::Focused) => {
                self.app.window_focused.set(true);
                Routed::Forward
            }
            Event::Window(iced::window::Event::Unfocused) => {
                self.app.window_focused.set(false);
                Routed::Forward
            }
            _ => Routed::Forward,
        };
        match routed {
            Routed::Forward => {
                self.content.as_widget_mut().update(&mut tree.children[0], event, layout, cursor, renderer, clipboard, shell, viewport);
            }
            Routed::Capture(messages) => {
                shell.capture_event();
                shell.request_redraw();
                for m in messages {
                    shell.publish(m);
                }
            }
        }
        if matches!(event, Event::Keyboard(keyboard::Event::ModifiersChanged(_))) {
            shell.request_redraw();
        }
    }

    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &iced::Renderer) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn draw(&self, tree: &Tree, renderer: &mut iced::Renderer, theme: &iced::Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, renderer: &iced::Renderer, viewport: &Rectangle, translation: Vector) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout, renderer, viewport, translation)
    }
}

impl<'a> From<Router<'a>> for Element<'a, Message> {
    fn from(r: Router<'a>) -> Self {
        Element::new(r)
    }
}
