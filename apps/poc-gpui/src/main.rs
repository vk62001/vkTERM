//! Prototipo de la Fase 1A con GPUI (gpui-pre 0.3.13): dos paneles de terminal sobre el
//! mismo núcleo, la misma sesión y el mismo plan de dibujo que `poc-iced`.
//!
//! Variables: `VKTERM_POC_ENGINE=alacritty|ghostty`, `VKTERM_POC_EVENTLOG=archivo.jsonl`,
//! `VKTERM_POC_SELFTEST=idle|bulk` y `VKTERM_POC_SELFTEST_OUT=archivo.json`.

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, ClipboardItem, Context, ElementInputHandler, Entity, EntityInputHandler, FocusHandle, Font, FontStyle, FontWeight, Hsla, KeyDownEvent, KeyUpEvent, ModifiersChangedEvent,
    MouseButton as GMouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, ScrollDelta, ScrollEvent, SharedString, TextAlign, TextRun, UTF16Selection,
    UnderlineStyle, Window, WindowBounds, WindowOptions, canvas, div, fill, font, point, prelude::*, px, rgb, size,
};
use vkterm_core::{ImeEvent, InputEvent, PANES, PointerKind, Rect as CoreRect, Source};
use vkterm_session::render::{Frame, plan};
use vkterm_session::selftest::{Scenario, SelfTest};
use vkterm_session::{Session, SessionConfig, UiAction};
use vkterm_term::key::{Action, Code, KeyEvent, Mods};
use vkterm_term::mouse::MouseButton;
use vkterm_term::palette;
use vkterm_term::screen::{Rgb, Screen};

const FONT_SIZE: f32 = 14.0;
const STATUS_H: f32 = 22.0;

struct Poc {
    session: Option<Session>,
    screens: [Screen; PANES],
    frames: [Frame; PANES],
    focus: FocusHandle,
    cell: Option<(f32, f32)>,
    area: (f32, f32),
    grids: [(u16, u16); PANES],
    selftest: Option<SelfTest>,
    frame_started: Instant,
}

fn rgb_of(c: Rgb) -> Hsla {
    rgb(((c.0 as u32) << 16) | ((c.1 as u32) << 8) | c.2 as u32).into()
}

fn menlo() -> Font {
    font("Menlo")
}

impl Poc {
    fn new(scenario: Option<Scenario>, waker: Arc<dyn Fn() + Send + Sync>, cx: &mut Context<Self>) -> Poc {
        let mut cfg = SessionConfig::default_shells();
        if let Some(s) = scenario {
            cfg.commands = s.commands();
        }
        let session = Session::new(cfg, waker).expect("no se pudo abrir la sesión");
        Poc {
            session: Some(session),
            screens: Default::default(),
            frames: Default::default(),
            focus: cx.focus_handle(),
            cell: None,
            area: (0.0, 0.0),
            grids: [(0, 0); PANES],
            selftest: scenario.map(|s| SelfTest::new(s, "gpui-pre 0.3.13")),
            frame_started: Instant::now(),
        }
    }

    fn pane_rects(&self) -> [CoreRect; PANES] {
        let (w, h) = self.area;
        let half = (w - 1.0) / 2.0;
        [CoreRect { x: 0.0, y: 0.0, w: half, h }, CoreRect { x: half + 1.0, y: 0.0, w: half, h }]
    }

    /// Nueva geometría: rejillas, motor, PTY y núcleo.
    fn relayout(&mut self, area: (f32, f32)) {
        let Some((cw, ch)) = self.cell else { return };
        if self.area == area {
            return;
        }
        self.area = area;
        let rects = self.pane_rects();
        let Some(s) = self.session.as_mut() else { return };
        for (i, r) in rects.iter().enumerate() {
            let g = (((r.w - 8.0) / cw).floor().max(2.0) as u16, ((r.h - 6.0) / ch).floor().max(1.0) as u16);
            self.grids[i] = g;
            s.resize(i, g.0, g.1, cw.round() as u32, ch.round() as u32);
        }
        let core = rects.map(|r| CoreRect { x: r.x + 4.0, y: r.y + 3.0, w: r.w - 8.0, h: r.h - 6.0 });
        s.handle(InputEvent::Layout { panes: core, cell_w: cw, cell_h: ch });
    }

    /// Registro de U1: el evento de GPUI tal cual. Sin `forwarded` no llega al núcleo.
    fn log_raw(&mut self, raw: impl FnOnce() -> serde_json::Value, forwarded: bool) {
        if let Some(s) = self.session.as_mut().filter(|s| s.event_log_enabled()) {
            s.log_platform(raw(), forwarded);
        }
    }

    fn input(&mut self, ev: InputEvent, cx: &mut Context<Self>) {
        let Some(s) = self.session.as_mut() else { return };
        let actions = s.handle(ev);
        self.run_actions(actions, cx);
        cx.notify();
    }

    fn run_actions(&mut self, actions: Vec<UiAction>, cx: &mut Context<Self>) {
        for a in actions {
            match a {
                UiAction::Redraw => cx.notify(),
                UiAction::ReadClipboard => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                        if let Some(s) = self.session.as_mut() {
                            let more = s.handle(InputEvent::Paste(text));
                            self.run_actions(more, cx);
                        }
                    }
                }
                UiAction::WriteClipboard(t) => cx.write_to_clipboard(ClipboardItem::new_string(t)),
                UiAction::Quit => {
                    self.finish();
                    cx.quit();
                }
            }
        }
    }

    fn finish(&mut self) {
        let Some(session) = self.session.take() else { return };
        if let Some(t) = self.selftest.as_mut() {
            for (p, g) in self.grids.iter().enumerate() {
                t.check_geometry(&session, p, *g);
            }
            let report = t.report(&session);
            let path = std::env::var("VKTERM_POC_SELFTEST_OUT").unwrap_or_else(|_| "results/tmp/selftest-gpui.json".into());
            if let Some(dir) = std::path::Path::new(&path).parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&path, serde_json::to_string_pretty(&report).unwrap());
        }
        let _ = session.shutdown();
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let actions = match (self.selftest.as_mut(), self.session.as_mut()) {
            (Some(t), Some(s)) => t.tick(s),
            _ => return,
        };
        if !actions.is_empty() {
            self.run_actions(actions, cx);
            cx.notify();
        }
    }

    fn pointer(&mut self, kind: PointerKind, button: MouseButton, pos: gpui::Point<Pixels>, m: &gpui::Modifiers, cx: &mut Context<Self>) {
        let (x, y) = (f32::from(pos.x), f32::from(pos.y));
        self.input(InputEvent::Pointer { kind, button, x, y, mods: mods(m), source: Source::Platform }, cx);
    }

    fn cursor_bounds(&self, origin: gpui::Point<Pixels>) -> Option<Bounds<Pixels>> {
        let (cw, ch) = self.cell?;
        let s = self.session.as_ref()?;
        let f = s.focus();
        let r = self.pane_rects()[f];
        let c = self.screens[f].cursor;
        Some(Bounds::new(point(origin.x + px(r.x + 4.0 + c.col as f32 * cw), origin.y + px(r.y + 3.0 + c.row as f32 * ch)), size(px(cw), px(ch))))
    }
}

// ------------------------------------------------------------------ teclado

fn mods(m: &gpui::Modifiers) -> Mods {
    let mut out = Mods::NONE;
    if m.shift {
        out = out | Mods::SHIFT;
    }
    if m.alt {
        out = out | Mods::ALT;
    }
    if m.control {
        out = out | Mods::CTRL;
    }
    if m.platform {
        out = out | Mods::SUPER;
    }
    out
}

/// GPUI no da la tecla física: se deduce del nombre (posiciones de EE. UU.).
fn code(key: &str) -> Code {
    match key {
        "enter" => Code::Enter,
        "tab" => Code::Tab,
        "space" => Code::Space,
        "backspace" => Code::Backspace,
        "escape" => Code::Escape,
        "up" => Code::ArrowUp,
        "down" => Code::ArrowDown,
        "left" => Code::ArrowLeft,
        "right" => Code::ArrowRight,
        "pageup" => Code::PageUp,
        "pagedown" => Code::PageDown,
        "home" => Code::Home,
        "end" => Code::End,
        "delete" => Code::Delete,
        "insert" => Code::Insert,
        "`" => Code::Backquote,
        "-" => Code::Minus,
        "=" => Code::Equal,
        "[" => Code::BracketLeft,
        "]" => Code::BracketRight,
        "\\" => Code::Backslash,
        ";" => Code::Semicolon,
        "'" => Code::Quote,
        "," => Code::Comma,
        "." => Code::Period,
        "/" => Code::Slash,
        k if k.len() > 1 && k.starts_with('f') && k[1..].parse::<u8>().is_ok() => Code::F(k[1..].parse().unwrap()),
        k => {
            let mut it = k.chars();
            match (it.next(), it.next()) {
                (Some(c @ 'a'..='z'), None) => Code::Key(c),
                (Some(c @ '0'..='9'), None) => Code::Digit(c as u8 - b'0'),
                _ => Code::Unidentified,
            }
        }
    }
}

fn single(s: &str) -> Option<char> {
    let mut it = s.chars();
    match (it.next(), it.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

/// Un `Keystroke` de GPUI para el registro de U1. GPUI no entrega la tecla física: el
/// código se infiere del nombre de la tecla.
fn raw_keystroke(kind: &str, ks: &gpui::Keystroke, held: Option<bool>) -> serde_json::Value {
    serde_json::json!({
        "framework": "gpui-pre 0.3.13", "tipo": kind, "tecla_fisica": null, "tecla": ks.key, "key_char": ks.key_char,
        "codigo_inferido": format!("{:?}", code(&ks.key)), "modificadores": format!("{:?}", ks.modifiers), "repeticion": held,
    })
}

/// Del `Keystroke` de GPUI al `KeyEvent` común.
fn key_event(ks: &gpui::Keystroke, action: Action) -> KeyEvent {
    let m = &ks.modifiers;
    let code = code(&ks.key);
    let unshifted = if code == Code::Space { Some(' ') } else { single(&ks.key) };
    let text = ks.key_char.as_deref().filter(|t| !t.is_empty() && !t.chars().any(vkterm_term::key::is_control)).filter(|_| action != Action::Release);
    let shifted = if m.shift { text.and_then(single) } else { None };
    let consumed = match (text, unshifted) {
        (Some(t), u) if m.alt && !m.control && !m.platform && u.map(|u| u.to_string()).as_deref() != Some(t) && shifted.map(|s| s.to_string()).as_deref() != Some(t) => Mods::ALT,
        _ => Mods::NONE,
    };
    KeyEvent { code, mods: mods(m), consumed, text: text.map(Into::into), unshifted, shifted, action, composing: false }
}

// ------------------------------------------------------------------ IME

impl EntityInputHandler for Poc {
    fn text_for_range(&mut self, _r: Range<usize>, actual: &mut Option<Range<usize>>, _w: &mut Window, _cx: &mut Context<Self>) -> Option<String> {
        let pre = self.session.as_ref().map(|s| s.core.preedit(s.focus()).to_string()).unwrap_or_default();
        actual.replace(0..pre.encode_utf16().count());
        Some(pre)
    }

    fn selected_text_range(&mut self, _ignore: bool, _w: &mut Window, _cx: &mut Context<Self>) -> Option<UTF16Selection> {
        let n = self.session.as_ref().map(|s| s.core.preedit(s.focus()).encode_utf16().count()).unwrap_or(0);
        Some(UTF16Selection { range: n..n, reversed: false })
    }

    fn marked_text_range(&self, _w: &mut Window, _cx: &mut Context<Self>) -> Option<Range<usize>> {
        let s = self.session.as_ref()?;
        let pre = s.core.preedit(s.focus());
        (!pre.is_empty()).then(|| 0..pre.encode_utf16().count())
    }

    fn unmark_text(&mut self, _w: &mut Window, cx: &mut Context<Self>) {
        self.input(InputEvent::Ime(ImeEvent::Preedit(String::new()), Source::Platform), cx);
    }

    fn replace_text_in_range(&mut self, _r: Option<Range<usize>>, text: &str, _w: &mut Window, cx: &mut Context<Self>) {
        self.input(InputEvent::Ime(ImeEvent::Commit(text.to_string()), Source::Platform), cx);
    }

    fn replace_and_mark_text_in_range(&mut self, _r: Option<Range<usize>>, text: &str, _sel: Option<Range<usize>>, _w: &mut Window, cx: &mut Context<Self>) {
        self.input(InputEvent::Ime(ImeEvent::Preedit(text.to_string()), Source::Platform), cx);
    }

    fn bounds_for_range(&mut self, _r: Range<usize>, bounds: Bounds<Pixels>, _w: &mut Window, _cx: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        self.cursor_bounds(bounds.origin)
    }

    fn character_index_for_point(&mut self, _p: gpui::Point<Pixels>, _w: &mut Window, _cx: &mut Context<Self>) -> Option<usize> {
        None
    }
}

// ------------------------------------------------------------------ dibujo

impl Render for Poc {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.frame_started = Instant::now();
        if self.cell.is_none() {
            let ts = window.text_system();
            let id = ts.resolve_font(&menlo());
            let w = ts.advance(id, px(FONT_SIZE), 'M').map(|s| f32::from(s.width)).unwrap_or(8.4);
            self.cell = Some((w, (FONT_SIZE * 1.3).ceil()));
        }
        let vp = window.viewport_size();
        self.relayout((f32::from(vp.width), f32::from(vp.height) - STATUS_H));
        let (cw, ch) = self.cell.unwrap();
        let rects = self.pane_rects();
        let window_active = window.is_window_active();
        let mut status = String::from("cerrando…");
        let mut prompts: [Option<usize>; PANES] = [None; PANES];
        let mut preedits: [String; PANES] = Default::default();
        let mut focus = 0;
        if let Some(s) = self.session.as_ref() {
            if s.core.window_focused() != window_active {
                // Se corrige en el próximo evento; aquí solo se dibuja.
            }
            focus = s.focus();
            for p in 0..PANES {
                s.snapshot(p, &mut self.screens[p]);
                let sel = s.core.selection().filter(|x| x.pane == p);
                plan(&self.screens[p], focus == p && window_active, sel.as_ref(), &mut self.frames[p]);
                preedits[p] = s.core.preedit(p).to_string();
            }
            if let Some((p, text)) = s.core.pending_paste() {
                prompts[*p] = Some(text.lines().count().max(1));
            }
            let last = s.log.last().map(|e| format!("{} → {}", e.event.chars().take(90).collect::<String>(), e.output)).unwrap_or_default();
            status = format!("gpui-pre 0.3.13 · {:?} · foco {} · {}", s.engine, if focus == 0 { "A" } else { "B" }, last);
        }
        let frames = self.frames.clone();
        let cursors: [_; PANES] = std::array::from_fn(|p| self.screens[p].cursor);
        let entity = cx.entity();
        let focus_handle = self.focus.clone();

        let term = canvas(
            move |_bounds, _window, _cx| (),
            move |bounds, (), window, cx| {
                window.handle_input(&focus_handle, ElementInputHandler::new(bounds, entity.clone()), cx);
                let o = bounds.origin;
                window.paint_quad(fill(bounds, rgb(0x333333)));
                let base = menlo();
                for p in 0..PANES {
                    let r = rects[p];
                    let pane = Bounds::new(point(o.x + px(r.x), o.y + px(r.y)), size(px(r.w), px(r.h)));
                    let (ox, oy) = (o.x + px(r.x + 4.0), o.y + px(r.y + 3.0));
                    let cell = |col: u16, row: u16, cells: u16| Bounds::new(point(ox + px(col as f32 * cw), oy + px(row as f32 * ch)), size(px(cells as f32 * cw), px(ch)));
                    window.paint_quad(fill(pane, rgb_of(palette::DEFAULT_BG)));
                    let f = &frames[p];
                    for b in f.backgrounds.iter().chain(f.selection.iter()) {
                        window.paint_quad(fill(cell(b.col, b.row, b.cells), rgb_of(b.color)));
                    }
                    if let Some((row, col, true)) = f.cursor {
                        window.paint_quad(fill(cell(col, row, 1), rgb_of(palette::CURSOR)));
                    }
                    for run in &f.runs {
                        let font = Font {
                            weight: if run.bold { FontWeight::BOLD } else { FontWeight::NORMAL },
                            style: if run.italic { FontStyle::Italic } else { FontStyle::Normal },
                            ..base.clone()
                        };
                        let color = rgb_of(run.fg);
                        let tr = TextRun {
                            len: run.text.len(),
                            font,
                            color,
                            background_color: None,
                            underline: run.underline.then(|| UnderlineStyle { color: Some(color), thickness: px(1.0), wavy: false }),
                            strikethrough: None,
                        };
                        // Los tramos ASCII llevan avance fijo de celda; los grafemas sueltos, el suyo.
                        let force = run.ascii.then(|| px(cw));
                        let line = window.text_system().shape_line(SharedString::from(run.text.clone()), px(FONT_SIZE), &[tr], force);
                        let b = cell(run.col, run.row, run.cells);
                        let _ = line.paint(b.origin, px(ch), TextAlign::Left, None, window, cx);
                    }
                    if let Some((row, col, false)) = f.cursor {
                        let b = cell(col, row, 1);
                        let c = rgb_of(palette::CURSOR);
                        window.paint_quad(fill(Bounds::new(b.origin, size(b.size.width, px(1.0))), c));
                        window.paint_quad(fill(Bounds::new(point(b.origin.x, b.origin.y + b.size.height - px(1.0)), size(b.size.width, px(1.0))), c));
                        window.paint_quad(fill(Bounds::new(b.origin, size(px(1.0), b.size.height)), c));
                        window.paint_quad(fill(Bounds::new(point(b.origin.x + b.size.width - px(1.0), b.origin.y), size(px(1.0), b.size.height)), c));
                    }
                    if !preedits[p].is_empty() {
                        let cur = cursors[p];
                        let w = vkterm_term::width::str_width(&preedits[p]).max(1) as u16;
                        let b = cell(cur.col, cur.row, w);
                        window.paint_quad(fill(b, rgb_of(palette::DEFAULT_BG)));
                        let white: Hsla = rgb(0xffffff).into();
                        let tr = TextRun { len: preedits[p].len(), font: base.clone(), color: white, background_color: None, underline: Some(UnderlineStyle { color: Some(white), thickness: px(1.0), wavy: false }), strikethrough: None };
                        let line = window.text_system().shape_line(SharedString::from(preedits[p].clone()), px(FONT_SIZE), &[tr], None);
                        let _ = line.paint(b.origin, px(ch), TextAlign::Left, None, window, cx);
                    }
                    if focus == p {
                        window.paint_quad(fill(Bounds::new(pane.origin, size(pane.size.width, px(2.0))), rgb(0x007acc)));
                    }
                    if let Some(lines) = prompts[p] {
                        let banner = Bounds::new(point(pane.origin.x, pane.origin.y + px(2.0)), size(pane.size.width, px(ch + 6.0)));
                        window.paint_quad(fill(banner, rgb(0x8a5a00)));
                        let msg = format!("Pegado sin corchetes de {lines} línea(s): ⏎ pegar · Esc cancelar");
                        let tr = TextRun { len: msg.len(), font: base.clone(), color: rgb(0xffffff).into(), background_color: None, underline: None, strikethrough: None };
                        let line = window.text_system().shape_line(SharedString::from(msg), px(FONT_SIZE), &[tr], None);
                        let _ = line.paint(point(banner.origin.x + px(6.0), banner.origin.y + px(3.0)), px(ch), TextAlign::Left, None, window, cx);
                    }
                }
                entity.update(cx, |v, _| {
                    let started = v.frame_started;
                    if let Some(t) = v.selftest.as_mut() {
                        t.on_frame(&v.screens[0], started);
                    }
                });
            },
        )
        .size_full();

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x1e1e1e))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _w, cx| {
                let action = if ev.is_held { Action::Repeat } else { Action::Press };
                this.log_raw(|| raw_keystroke("KeyDown", &ev.keystroke, Some(ev.is_held)), true);
                this.input(InputEvent::Key(key_event(&ev.keystroke, action), Source::Platform), cx);
                cx.stop_propagation();
            }))
            .on_key_up(cx.listener(|this, ev: &KeyUpEvent, _w, cx| {
                this.log_raw(|| raw_keystroke("KeyUp", &ev.keystroke, None), true);
                this.input(InputEvent::Key(key_event(&ev.keystroke, Action::Release), Source::Platform), cx);
                cx.stop_propagation();
            }))
            .on_modifiers_changed(cx.listener(|this, ev: &ModifiersChangedEvent, _w, _cx| {
                this.log_raw(
                    || serde_json::json!({"framework": "gpui-pre 0.3.13", "tipo": "ModifiersChanged", "modificadores": format!("{:?}", ev.modifiers), "bloq_mayus": format!("{:?}", ev.capslock)}),
                    false,
                );
            }))
            .on_mouse_down(GMouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, _w, cx| this.pointer(PointerKind::Down, MouseButton::Left, ev.position, &ev.modifiers, cx)))
            .on_mouse_down(GMouseButton::Right, cx.listener(|this, ev: &MouseDownEvent, _w, cx| this.pointer(PointerKind::Down, MouseButton::Right, ev.position, &ev.modifiers, cx)))
            .on_mouse_up(GMouseButton::Left, cx.listener(|this, ev: &MouseUpEvent, _w, cx| this.pointer(PointerKind::Up, MouseButton::Left, ev.position, &ev.modifiers, cx)))
            .on_mouse_up(GMouseButton::Right, cx.listener(|this, ev: &MouseUpEvent, _w, cx| this.pointer(PointerKind::Up, MouseButton::Right, ev.position, &ev.modifiers, cx)))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _w, cx| {
                let b = if ev.pressed_button.is_some() { MouseButton::Left } else { MouseButton::None };
                this.pointer(PointerKind::Move, b, ev.position, &ev.modifiers, cx)
            }))
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _w, cx| {
                let y = match ev.delta {
                    ScrollDelta::Lines(l) => l.y,
                    ScrollDelta::Pixels(p) => f32::from(p.y) / 16.0,
                };
                if y > 0.0 {
                    this.pointer(PointerKind::ScrollUp, MouseButton::WheelUp, ev.position, &ev.modifiers, cx)
                } else if y < 0.0 {
                    this.pointer(PointerKind::ScrollDown, MouseButton::WheelDown, ev.position, &ev.modifiers, cx)
                }
            }))
            .child(div().flex_grow(1.0).child(term))
            .child(div().h(px(STATUS_H)).px(px(8.0)).text_size(px(12.0)).text_color(rgb(0xcccccc)).font_family("Menlo").child(status))
    }
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        let scenario = Scenario::from_env();
        let (tx, rx) = async_channel::bounded::<()>(1);
        let waker: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = tx.try_send(());
        });
        let bounds = Bounds::centered(None, size(px(1200.0), px(720.0)), cx);
        let window = cx
            .open_window(WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() }, |window, cx| {
                let view = cx.new(|cx| Poc::new(scenario, waker, cx));
                let fh = view.read(cx).focus.clone();
                window.focus(&fh, cx);
                view
            })
            .expect("ventana");
        let view: Entity<Poc> = window.update(cx, |_, _, cx| cx.entity()).expect("vista");
        // Salida nueva de un PTY → repintar.
        let v = view.clone();
        cx.spawn(async move |cx| {
            while rx.recv().await.is_ok() {
                v.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
        // Foco de la ventana → núcleo. Visibilidad (si macOS presenta la ventana) → autoprueba.
        window
            .update(cx, |this, window, cx| {
                cx.observe_window_activation(window, move |this: &mut Poc, window, cx| {
                    let active = window.is_window_active();
                    this.input(InputEvent::WindowFocus(active), cx);
                })
                .detach();
                if let Some(t) = this.selftest.as_mut() {
                    t.on_visibility(window.is_visible());
                }
                cx.observe_window_visibility(window, move |this: &mut Poc, visibility, _window, _cx| {
                    if let Some(t) = this.selftest.as_mut() {
                        t.on_visibility(visibility.is_visible());
                    }
                })
                .detach();
            })
            .ok();
        if scenario.is_some() {
            let v = view.clone();
            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(4)).await;
                    if !v.update(cx, |this, cx| {
                        this.tick(cx);
                        this.session.is_some()
                    }) {
                        break;
                    }
                }
            })
            .detach();
        }
        let _ = Entity::entity_id(&view);
        cx.activate(true);
    });
}
