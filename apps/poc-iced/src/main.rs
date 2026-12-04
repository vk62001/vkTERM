//! Prototipo de la Fase 1A con iced 0.14: dos paneles de terminal sobre el mismo núcleo,
//! la misma sesión y el mismo plan de dibujo que `poc-gpui`.
//!
//! Variables: `VKTERM_POC_ENGINE=alacritty|ghostty`, `VKTERM_POC_EVENTLOG=archivo.jsonl`,
//! `VKTERM_POC_SELFTEST=idle|bulk` y `VKTERM_POC_SELFTEST_OUT=archivo.json`.

use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iced::advanced::input_method::{self, InputMethod};
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::text::{self, Paragraph as _, Text};
use iced::advanced::widget::Tree;
use iced::advanced::{Clipboard, Shell, Widget};
use iced::futures::channel::mpsc;
use iced::futures::{SinkExt, StreamExt};
use iced::keyboard::key::{Code as K, Named, Physical};
use iced::keyboard::{self, Key, Modifiers};
use iced::widget::{column, container, text as label};
use iced::{Border, Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Size, Subscription, Task, Theme, mouse, window};
use vkterm_core::{ImeEvent, InputEvent, PANES, PointerKind, Rect as CoreRect, Source};
use vkterm_session::render::{Frame, plan};
use vkterm_session::selftest::{Scenario, SelfTest};
use vkterm_session::{Session, SessionConfig, UiAction};
use vkterm_term::key::{Action, Code, KeyEvent, Mods};
use vkterm_term::mouse::MouseButton;
use vkterm_term::palette;
use vkterm_term::screen::{Rgb, Screen};

const FONT_SIZE: f32 = 14.0;
const FONT: Font = Font::with_name("Menlo");
const STATUS_H: f32 = 22.0;

static WAKE: Mutex<Option<mpsc::Sender<()>>> = Mutex::new(None);

#[derive(Debug, Clone)]
enum Message {
    Wake,
    Tick,
    Actions(Vec<UiAction>),
    Clipboard(Option<String>),
}

struct App {
    session: RefCell<Option<Session>>,
    screens: RefCell<[Screen; PANES]>,
    frames: RefCell<[Frame; PANES]>,
    cell: Cell<Option<(f32, f32)>>,
    bounds: Cell<Rectangle>,
    grids: Cell<[(u16, u16); PANES]>,
    mods: Cell<Mods>,
    selftest: RefCell<Option<SelfTest>>,
}

fn main() -> iced::Result {
    iced::application(App::new, App::update, App::view)
        .title(|_: &App| "vkterm2 · poc-iced".to_string())
        .subscription(App::subscription)
        .window_size(Size::new(1200.0, 720.0))
        .theme(|_: &App| Theme::Dark)
        .default_font(FONT)
        .run()
}

impl App {
    fn new() -> App {
        let waker: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {
            if let Some(tx) = WAKE.lock().unwrap().as_mut() {
                let _ = tx.try_send(());
            }
        });
        let scenario = Scenario::from_env();
        let mut cfg = SessionConfig::default_shells();
        if let Some(s) = scenario {
            cfg.commands = s.commands();
        }
        let session = Session::new(cfg, waker).expect("no se pudo abrir la sesión");
        App {
            session: RefCell::new(Some(session)),
            screens: RefCell::new(Default::default()),
            frames: RefCell::new(Default::default()),
            cell: Cell::new(None),
            bounds: Cell::new(Rectangle::default()),
            grids: Cell::new([(0, 0); PANES]),
            mods: Cell::new(Mods::NONE),
            selftest: RefCell::new(scenario.map(|s| SelfTest::new(s, "iced 0.14.0"))),
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let wake = Subscription::run(|| {
            iced::stream::channel(8, async |mut out: mpsc::Sender<Message>| {
                let (tx, mut rx) = mpsc::channel::<()>(1);
                *WAKE.lock().unwrap() = Some(tx);
                while rx.next().await.is_some() {
                    let _ = out.send(Message::Wake).await;
                }
            })
        });
        if self.selftest.borrow().is_some() {
            Subscription::batch([wake, iced::time::every(Duration::from_millis(4)).map(|_| Message::Tick)])
        } else {
            wake
        }
    }

    fn update(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::Wake => Task::none(),
            Message::Tick => {
                let actions = {
                    let mut st = self.selftest.borrow_mut();
                    let mut se = self.session.borrow_mut();
                    match (st.as_mut(), se.as_mut()) {
                        (Some(t), Some(s)) => t.tick(s),
                        _ => Vec::new(),
                    }
                };
                self.run_actions(actions)
            }
            Message::Actions(a) => self.run_actions(a),
            Message::Clipboard(Some(text)) => {
                let a = self.session.borrow_mut().as_mut().map(|s| s.handle(InputEvent::Paste(text))).unwrap_or_default();
                self.run_actions(a)
            }
            Message::Clipboard(None) => Task::none(),
        }
    }

    fn run_actions(&mut self, actions: Vec<UiAction>) -> Task<Message> {
        let mut tasks = Vec::new();
        for a in actions {
            match a {
                UiAction::Redraw => {}
                UiAction::ReadClipboard => tasks.push(iced::clipboard::read().map(Message::Clipboard)),
                UiAction::WriteClipboard(t) => tasks.push(iced::clipboard::write(t)),
                UiAction::Quit => {
                    self.finish();
                    tasks.push(iced::exit());
                }
            }
        }
        Task::batch(tasks)
    }

    /// Cierre ordenado y, si hubo autoprueba, su informe.
    fn finish(&self) {
        let Some(session) = self.session.borrow_mut().take() else { return };
        if let Some(t) = self.selftest.borrow_mut().as_mut() {
            let grids = self.grids.get();
            for (p, g) in grids.iter().enumerate() {
                t.check_geometry(&session, p, *g);
            }
            let report = t.report(&session);
            let path = std::env::var("VKTERM_POC_SELFTEST_OUT").unwrap_or_else(|_| "results/tmp/selftest-iced.json".into());
            if let Some(dir) = std::path::Path::new(&path).parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&path, serde_json::to_string_pretty(&report).unwrap());
        }
        let _ = session.shutdown();
    }

    fn view(&self) -> Element<'_, Message> {
        let status = {
            let se = self.session.borrow();
            match se.as_ref() {
                Some(s) => {
                    let last = s.log.last().map(|e| format!("{} → {}", short(&e.event), e.output)).unwrap_or_default();
                    format!("iced 0.14 · {:?} · foco {} · {}", s.engine, if s.focus() == 0 { "A" } else { "B" }, last)
                }
                None => "cerrando…".into(),
            }
        };
        column![
            TermArea { app: self },
            container(label(status).size(12).font(Font::MONOSPACE)).height(STATUS_H).padding([3, 8]).width(Length::Fill),
        ]
        .into()
    }

    fn pane_rects(&self, b: Rectangle) -> [Rectangle; PANES] {
        let w = (b.width - 1.0) / 2.0;
        [Rectangle { x: b.x, y: b.y, width: w, height: b.height }, Rectangle { x: b.x + w + 1.0, y: b.y, width: w, height: b.height }]
    }

    /// Nueva geometría: rejillas, motor, PTY y núcleo.
    fn relayout(&self, b: Rectangle) {
        let Some((cw, ch)) = self.cell.get() else { return };
        if self.bounds.get() == b {
            return;
        }
        self.bounds.set(b);
        let rects = self.pane_rects(b);
        let mut grids = [(0, 0); PANES];
        let mut se = self.session.borrow_mut();
        let Some(s) = se.as_mut() else { return };
        for (i, r) in rects.iter().enumerate() {
            let g = (((r.width - 8.0) / cw).floor().max(2.0) as u16, ((r.height - 6.0) / ch).floor().max(1.0) as u16);
            grids[i] = g;
            s.resize(i, g.0, g.1, cw.round() as u32, ch.round() as u32);
        }
        self.grids.set(grids);
        let core_rects = rects.map(|r| CoreRect { x: r.x + 4.0, y: r.y + 3.0, w: r.width - 8.0, h: r.height - 6.0 });
        s.handle(InputEvent::Layout { panes: core_rects, cell_w: cw, cell_h: ch });
    }
}

fn short(s: &str) -> String {
    s.chars().take(90).collect()
}

fn color(c: Rgb) -> Color {
    Color::from_rgb8(c.0, c.1, c.2)
}

// ------------------------------------------------------------------ teclado

fn code(p: &Physical) -> Code {
    let Physical::Code(c) = p else { return Code::Unidentified };
    use Code as C;
    match c {
        K::Backquote => C::Backquote,
        K::Backslash => C::Backslash,
        K::BracketLeft => C::BracketLeft,
        K::BracketRight => C::BracketRight,
        K::Comma => C::Comma,
        K::Digit0 => C::Digit(0),
        K::Digit1 => C::Digit(1),
        K::Digit2 => C::Digit(2),
        K::Digit3 => C::Digit(3),
        K::Digit4 => C::Digit(4),
        K::Digit5 => C::Digit(5),
        K::Digit6 => C::Digit(6),
        K::Digit7 => C::Digit(7),
        K::Digit8 => C::Digit(8),
        K::Digit9 => C::Digit(9),
        K::Equal => C::Equal,
        K::IntlBackslash => C::IntlBackslash,
        K::IntlRo => C::IntlRo,
        K::IntlYen => C::IntlYen,
        K::KeyA => C::Key('a'),
        K::KeyB => C::Key('b'),
        K::KeyC => C::Key('c'),
        K::KeyD => C::Key('d'),
        K::KeyE => C::Key('e'),
        K::KeyF => C::Key('f'),
        K::KeyG => C::Key('g'),
        K::KeyH => C::Key('h'),
        K::KeyI => C::Key('i'),
        K::KeyJ => C::Key('j'),
        K::KeyK => C::Key('k'),
        K::KeyL => C::Key('l'),
        K::KeyM => C::Key('m'),
        K::KeyN => C::Key('n'),
        K::KeyO => C::Key('o'),
        K::KeyP => C::Key('p'),
        K::KeyQ => C::Key('q'),
        K::KeyR => C::Key('r'),
        K::KeyS => C::Key('s'),
        K::KeyT => C::Key('t'),
        K::KeyU => C::Key('u'),
        K::KeyV => C::Key('v'),
        K::KeyW => C::Key('w'),
        K::KeyX => C::Key('x'),
        K::KeyY => C::Key('y'),
        K::KeyZ => C::Key('z'),
        K::Minus => C::Minus,
        K::Period => C::Period,
        K::Quote => C::Quote,
        K::Semicolon => C::Semicolon,
        K::Slash => C::Slash,
        K::AltLeft => C::AltLeft,
        K::AltRight => C::AltRight,
        K::Backspace => C::Backspace,
        K::CapsLock => C::CapsLock,
        K::ContextMenu => C::ContextMenu,
        K::ControlLeft => C::ControlLeft,
        K::ControlRight => C::ControlRight,
        K::Enter => C::Enter,
        K::SuperLeft | K::Meta => C::MetaLeft,
        K::SuperRight => C::MetaRight,
        K::ShiftLeft => C::ShiftLeft,
        K::ShiftRight => C::ShiftRight,
        K::Space => C::Space,
        K::Tab => C::Tab,
        K::Delete => C::Delete,
        K::End => C::End,
        K::Home => C::Home,
        K::Insert => C::Insert,
        K::PageDown => C::PageDown,
        K::PageUp => C::PageUp,
        K::ArrowDown => C::ArrowDown,
        K::ArrowLeft => C::ArrowLeft,
        K::ArrowRight => C::ArrowRight,
        K::ArrowUp => C::ArrowUp,
        K::NumLock => C::NumLock,
        K::Numpad0 => C::Numpad(0),
        K::Numpad1 => C::Numpad(1),
        K::Numpad2 => C::Numpad(2),
        K::Numpad3 => C::Numpad(3),
        K::Numpad4 => C::Numpad(4),
        K::Numpad5 => C::Numpad(5),
        K::Numpad6 => C::Numpad(6),
        K::Numpad7 => C::Numpad(7),
        K::Numpad8 => C::Numpad(8),
        K::Numpad9 => C::Numpad(9),
        K::NumpadAdd => C::NumpadAdd,
        K::NumpadDecimal => C::NumpadDecimal,
        K::NumpadDivide => C::NumpadDivide,
        K::NumpadEnter => C::NumpadEnter,
        K::NumpadEqual => C::NumpadEqual,
        K::NumpadMultiply => C::NumpadMultiply,
        K::NumpadSubtract => C::NumpadSubtract,
        K::Escape => C::Escape,
        K::F1 => C::F(1),
        K::F2 => C::F(2),
        K::F3 => C::F(3),
        K::F4 => C::F(4),
        K::F5 => C::F(5),
        K::F6 => C::F(6),
        K::F7 => C::F(7),
        K::F8 => C::F(8),
        K::F9 => C::F(9),
        K::F10 => C::F(10),
        K::F11 => C::F(11),
        K::F12 => C::F(12),
        K::F13 => C::F(13),
        K::F14 => C::F(14),
        K::F15 => C::F(15),
        K::F16 => C::F(16),
        K::F17 => C::F(17),
        K::F18 => C::F(18),
        K::F19 => C::F(19),
        K::F20 => C::F(20),
        K::PrintScreen => C::PrintScreen,
        K::ScrollLock => C::ScrollLock,
        K::Pause => C::Pause,
        _ => C::Unidentified,
    }
}

fn mods(m: Modifiers) -> Mods {
    let mut out = Mods::NONE;
    if m.shift() {
        out = out | Mods::SHIFT;
    }
    if m.alt() {
        out = out | Mods::ALT;
    }
    if m.control() {
        out = out | Mods::CTRL;
    }
    if m.logo() {
        out = out | Mods::SUPER;
    }
    out
}

fn single_char(k: &Key) -> Option<char> {
    match k {
        Key::Character(s) => {
            let mut it = s.chars();
            match (it.next(), it.next()) {
                (Some(c), None) => Some(c),
                _ => None,
            }
        }
        Key::Named(Named::Space) => Some(' '),
        _ => None,
    }
}

/// Del evento de iced (winit) al `KeyEvent` común.
fn key_event(key: &Key, modified: &Key, physical: &Physical, m: Modifiers, text: Option<&str>, action: Action) -> KeyEvent {
    let mods = mods(m);
    let unshifted = single_char(key);
    let shifted = if m.shift() { single_char(modified) } else { None };
    let text = text.filter(|t| !t.is_empty() && !t.chars().any(vkterm_term::key::is_control));
    // ⌥ produjo un carácter distinto del de la tecla: el sistema lo consumió.
    let shifted_s = shifted.map(|s| s.to_string());
    let consumed = match (text, unshifted) {
        (Some(t), Some(u)) if m.alt() && !m.control() && !m.logo() && t != u.to_string() && Some(t) != shifted_s.as_deref() => Mods::ALT,
        (Some(_), None) if m.alt() && !m.control() && !m.logo() => Mods::ALT,
        _ => Mods::NONE,
    };
    KeyEvent { code: code(physical), mods, consumed, text: text.map(Into::into), unshifted, shifted, action, composing: false }
}

/// El evento de teclado o del IME de iced para el registro de U1.
fn raw_event(event: &Event) -> Option<serde_json::Value> {
    const FW: &str = "iced 0.14 (winit)";
    Some(match event {
        Event::Keyboard(keyboard::Event::KeyPressed { key, modified_key, physical_key, location, modifiers, text, repeat }) => serde_json::json!({
            "framework": FW, "tipo": "KeyPressed", "tecla_fisica": format!("{physical_key:?}"), "tecla_logica": format!("{key:?}"),
            "tecla_modificada": format!("{modified_key:?}"), "ubicacion": format!("{location:?}"), "texto": text.as_deref(),
            "modificadores": format!("{modifiers:?}"), "repeticion": repeat,
        }),
        Event::Keyboard(keyboard::Event::KeyReleased { key, modified_key, physical_key, location, modifiers }) => serde_json::json!({
            "framework": FW, "tipo": "KeyReleased", "tecla_fisica": format!("{physical_key:?}"), "tecla_logica": format!("{key:?}"),
            "tecla_modificada": format!("{modified_key:?}"), "ubicacion": format!("{location:?}"), "modificadores": format!("{modifiers:?}"),
        }),
        Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => serde_json::json!({"framework": FW, "tipo": "ModifiersChanged", "modificadores": format!("{m:?}")}),
        Event::InputMethod(e) => serde_json::json!({"framework": FW, "tipo": "InputMethod", "evento": format!("{e:?}")}),
        _ => return None,
    })
}

fn button(b: mouse::Button) -> MouseButton {
    match b {
        mouse::Button::Left => MouseButton::Left,
        mouse::Button::Right => MouseButton::Right,
        mouse::Button::Middle => MouseButton::Middle,
        _ => MouseButton::None,
    }
}

// ------------------------------------------------------------------ widget

struct TermArea<'a> {
    app: &'a App,
}

fn text_spec(content: String, width: f32, ch: f32, font: Font, shaping: text::Shaping) -> Text<String, Font> {
    Text {
        content,
        bounds: Size::new(width, ch),
        size: Pixels(FONT_SIZE),
        line_height: text::LineHeight::Absolute(Pixels(ch)),
        font,
        align_x: text::Alignment::Left,
        align_y: iced::alignment::Vertical::Top,
        shaping,
        wrapping: text::Wrapping::None,
    }
}

impl<'a> Widget<Message, Theme, iced::Renderer> for TermArea<'a> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        if self.app.cell.get().is_none() {
            let ch = (FONT_SIZE * 1.3).ceil();
            let p = <iced::Renderer as text::Renderer>::Paragraph::with_text(Text {
                content: "MMMMMMMMMM",
                bounds: Size::INFINITE,
                size: Pixels(FONT_SIZE),
                line_height: text::LineHeight::Absolute(Pixels(ch)),
                font: FONT,
                align_x: text::Alignment::Left,
                align_y: iced::alignment::Vertical::Top,
                shaping: text::Shaping::Basic,
                wrapping: text::Wrapping::None,
            });
            self.app.cell.set(Some((p.min_bounds().width / 10.0, ch)));
        }
        layout::Node::new(limits.max())
    }

    fn update(
        &mut self,
        _tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let app = self.app;
        let bounds = layout.bounds();
        app.relayout(bounds);
        // Registro de U1: el evento de teclado tal como lo entrega iced, antes de traducirlo.
        let raw = if app.session.borrow().as_ref().is_some_and(|s| s.event_log_enabled()) { raw_event(event) } else { None };
        let ev: Option<InputEvent> = match event {
            Event::Keyboard(keyboard::Event::KeyPressed { key, modified_key, physical_key, modifiers, text, repeat, .. }) => {
                let action = if *repeat { Action::Repeat } else { Action::Press };
                Some(InputEvent::Key(key_event(key, modified_key, physical_key, *modifiers, text.as_deref(), action), Source::Platform))
            }
            Event::Keyboard(keyboard::Event::KeyReleased { key, modified_key, physical_key, modifiers, .. }) => {
                Some(InputEvent::Key(key_event(key, modified_key, physical_key, *modifiers, None, Action::Release), Source::Platform))
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
                app.mods.set(mods(*m));
                None
            }
            Event::InputMethod(input_method::Event::Preedit(t, _)) => Some(InputEvent::Ime(ImeEvent::Preedit(t.clone()), Source::Platform)),
            Event::InputMethod(input_method::Event::Commit(t)) => Some(InputEvent::Ime(ImeEvent::Commit(t.clone()), Source::Platform)),
            Event::Mouse(m) => {
                let pos = cursor.position().unwrap_or(Point::ORIGIN);
                let p = |kind, button| Some(InputEvent::Pointer { kind, button, x: pos.x, y: pos.y, mods: app.mods.get(), source: Source::Platform });
                match m {
                    mouse::Event::ButtonPressed(b) => p(PointerKind::Down, button(*b)),
                    mouse::Event::ButtonReleased(b) => p(PointerKind::Up, button(*b)),
                    mouse::Event::CursorMoved { .. } => p(PointerKind::Move, MouseButton::Left),
                    mouse::Event::WheelScrolled { delta } => {
                        let y = match delta {
                            mouse::ScrollDelta::Lines { y, .. } => *y,
                            mouse::ScrollDelta::Pixels { y, .. } => *y / 16.0,
                        };
                        if y > 0.0 {
                            p(PointerKind::ScrollUp, MouseButton::WheelUp)
                        } else if y < 0.0 {
                            p(PointerKind::ScrollDown, MouseButton::WheelDown)
                        } else {
                            None
                        }
                    }
                    _ => None,
                }
            }
            Event::Window(window::Event::Focused) => Some(InputEvent::WindowFocus(true)),
            Event::Window(window::Event::Unfocused) => Some(InputEvent::WindowFocus(false)),
            Event::Window(window::Event::RedrawRequested(_)) => {
                // El IME se pide en cada fotograma, con el cursor del panel con el foco.
                if let Some(s) = app.session.borrow().as_ref() {
                    let (cw, ch) = app.cell.get().unwrap_or((8.0, 18.0));
                    let f = s.focus();
                    let r = app.pane_rects(bounds)[f];
                    let cur = app.screens.borrow()[f].cursor;
                    let pre = s.core.preedit(f).to_string();
                    let rect = Rectangle { x: r.x + 4.0 + cur.col as f32 * cw, y: r.y + 3.0 + cur.row as f32 * ch, width: cw, height: ch };
                    shell.request_input_method(&InputMethod::Enabled {
                        cursor: rect,
                        purpose: input_method::Purpose::Normal,
                        preedit: (!pre.is_empty()).then(|| input_method::Preedit { content: pre, selection: None, text_size: Some(Pixels(FONT_SIZE)) }),
                    });
                }
                None
            }
            _ => None,
        };
        if let Some(raw) = raw {
            if let Some(s) = app.session.borrow_mut().as_mut() {
                s.log_platform(raw, ev.is_some());
            }
        }
        if let Some(ev) = ev {
            let is_move = matches!(ev, InputEvent::Pointer { kind: PointerKind::Move, .. });
            if is_move && !cursor.is_over(bounds) {
                return;
            }
            let actions = app.session.borrow_mut().as_mut().map(|s| s.handle(ev)).unwrap_or_default();
            if !is_move || !actions.is_empty() {
                shell.request_redraw();
            }
            if actions.iter().any(|a| !matches!(a, UiAction::Redraw)) {
                shell.publish(Message::Actions(actions));
            }
        }
    }

    fn draw(&self, _tree: &Tree, renderer: &mut iced::Renderer, _theme: &Theme, _style: &renderer::Style, layout: Layout<'_>, _cursor: mouse::Cursor, _viewport: &Rectangle) {
        use iced::advanced::Renderer as _;
        use iced::advanced::text::Renderer as _;
        let started = Instant::now();
        let app = self.app;
        let Some((cw, ch)) = app.cell.get() else { return };
        let bounds = layout.bounds();
        let se = app.session.borrow();
        let Some(s) = se.as_ref() else { return };
        let mut screens = app.screens.borrow_mut();
        let mut frames = app.frames.borrow_mut();
        let rects = app.pane_rects(bounds);
        renderer.fill_quad(Quad { bounds, ..Quad::default() }, Color::from_rgb8(0x33, 0x33, 0x33));
        for p in 0..PANES {
            s.snapshot(p, &mut screens[p]);
            let focused = s.focus() == p && s.core.window_focused();
            let sel = s.core.selection().filter(|x| x.pane == p);
            plan(&screens[p], focused, sel.as_ref(), &mut frames[p]);
            let r = rects[p];
            let (ox, oy) = (r.x + 4.0, r.y + 3.0);
            let cell_rect = |col: u16, row: u16, cells: u16| Rectangle { x: ox + col as f32 * cw, y: oy + row as f32 * ch, width: cells as f32 * cw, height: ch };
            renderer.fill_quad(Quad { bounds: r, ..Quad::default() }, color(palette::DEFAULT_BG));
            let f = &frames[p];
            for b in f.backgrounds.iter().chain(f.selection.iter()) {
                renderer.fill_quad(Quad { bounds: cell_rect(b.col, b.row, b.cells), ..Quad::default() }, color(b.color));
            }
            if let Some((row, col, true)) = f.cursor {
                renderer.fill_quad(Quad { bounds: cell_rect(col, row, 1), ..Quad::default() }, color(palette::CURSOR));
            }
            for run in &f.runs {
                let font = Font {
                    weight: if run.bold { iced::font::Weight::Bold } else { iced::font::Weight::Normal },
                    style: if run.italic { iced::font::Style::Italic } else { iced::font::Style::Normal },
                    ..FONT
                };
                let pos = cell_rect(run.col, run.row, run.cells);
                let shaping = if run.ascii { text::Shaping::Basic } else { text::Shaping::Advanced };
                renderer.fill_text(text_spec(run.text.clone(), pos.width + cw, ch, font, shaping), Point::new(pos.x, pos.y), color(run.fg), r);
                if run.underline {
                    renderer.fill_quad(Quad { bounds: Rectangle { y: pos.y + ch - 2.0, height: 1.0, ..pos }, ..Quad::default() }, color(run.fg));
                }
            }
            if let Some((row, col, false)) = f.cursor {
                let b = cell_rect(col, row, 1);
                renderer.fill_quad(Quad { bounds: b, border: Border { color: color(palette::CURSOR), width: 1.0, radius: 0.0.into() }, ..Quad::default() }, Color::TRANSPARENT);
            }
            // Composición del IME en curso, sobre el cursor.
            let pre = s.core.preedit(p);
            if !pre.is_empty() {
                let cur = screens[p].cursor;
                let b = cell_rect(cur.col, cur.row, vkterm_term::width::str_width(pre).max(1) as u16);
                renderer.fill_quad(Quad { bounds: b, ..Quad::default() }, color(palette::DEFAULT_BG));
                renderer.fill_text(text_spec(pre.to_string(), b.width + cw, ch, FONT, text::Shaping::Advanced), Point::new(b.x, b.y), Color::WHITE, r);
                renderer.fill_quad(Quad { bounds: Rectangle { y: b.y + ch - 2.0, height: 1.0, ..b }, ..Quad::default() }, Color::WHITE);
            }
            if s.focus() == p {
                renderer.fill_quad(Quad { bounds: Rectangle { height: 2.0, ..r }, ..Quad::default() }, Color::from_rgb8(0x00, 0x7a, 0xcc));
            }
            if let Some((_, text)) = s.core.pending_paste().filter(|(pp, _)| *pp == p) {
                let banner = Rectangle { x: r.x, y: r.y + 2.0, width: r.width, height: ch + 6.0 };
                renderer.fill_quad(Quad { bounds: banner, ..Quad::default() }, Color::from_rgb8(0x8a, 0x5a, 0x00));
                let msg = format!("Pegado sin corchetes de {} línea(s): ⏎ pegar · Esc cancelar", text.lines().count().max(1));
                renderer.fill_text(text_spec(msg, banner.width, ch, FONT, text::Shaping::Advanced), Point::new(banner.x + 6.0, banner.y + 3.0), Color::WHITE, banner);
            }
        }
        drop(se);
        if let Some(t) = app.selftest.borrow_mut().as_mut() {
            t.on_frame(&screens[0], started);
        }
    }
}

impl<'a> From<TermArea<'a>> for Element<'a, Message> {
    fn from(w: TermArea<'a>) -> Self {
        Element::new(w)
    }
}
