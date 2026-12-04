//! `text` y `text_input` con la fuente de la interfaz: iced fija la fuente por defecto al
//! arrancar, así que cada texto lleva la actual y «Fuente…» cambia pestañas, explorador y
//! barras al momento.

use std::sync::Mutex;

use iced::Font;

static FONT: Mutex<Font> = Mutex::new(Font::MONOSPACE);

/// La fuente de la interfaz (la del terminal).
pub fn font() -> Font {
    *FONT.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_font(f: Font) {
    *FONT.lock().unwrap_or_else(|e| e.into_inner()) = f;
}

pub mod text {
    pub use iced::widget::text::*;
}

pub mod text_input {
    pub use iced::widget::text_input::*;
}

pub fn text<'a>(fragment: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    iced::widget::text(fragment).font(font())
}

pub fn text_input<'a, Message: Clone>(placeholder: &str, value: &str) -> iced::widget::TextInput<'a, Message> {
    iced::widget::text_input(placeholder, value).font(font())
}
