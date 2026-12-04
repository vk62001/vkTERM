//! Motor B: libghostty-vt 1.0.1 (MIT), por su ABI C estable.
//!
//! A diferencia de alacritty_terminal, trae sus propios codificadores de teclado y ratón.
//! El de ratón se usa aquí. Las teclas que van al PTY las codifica el codificador propio
//! de `vkterm-term` con los modos de este motor; el de libghostty-vt queda para el arnés
//! diferencial (`encode_key_with`).

#[allow(non_upper_case_globals, non_camel_case_types, non_snake_case, dead_code, clippy::all)]
pub mod ffi {
    include!(concat!(env!("OUT_DIR"), "/ghostty_vt.rs"));
}

use std::ffi::c_void;
use std::ptr;

use ffi::*;
use vkterm_term::encode::{EncoderModes, encode};
use vkterm_term::mouse::{MouseAction, MouseButton, MouseEvent, MouseFormat, MouseModes, MouseTracking};
use vkterm_term::screen::{self, Cell, CursorState, Rgb, Screen};
use vkterm_term::palette::Colors;
use vkterm_term::{Action, Code, Find, KeyEvent, Modes, Mods, Scrollbar, Span, TerminalEngine};

#[derive(Default)]
struct Shared {
    responses: Vec<u8>,
    /// Texto que el programa quiere en el portapapeles (OSC 52); la app decide.
    clipboard: Vec<String>,
}

/// OSC 52 (y los equivalentes de iTerm2 y Kitty): solo el portapapeles normal y el texto.
unsafe extern "C" fn on_clipboard_write(_t: GhosttyTerminal, userdata: *mut c_void, w: *const GhosttyClipboardWrite) {
    if userdata.is_null() || w.is_null() {
        return;
    }
    let shared = unsafe { &mut *(userdata as *mut Shared) };
    let w = unsafe { &*w };
    let mut result = GHOSTTY_CLIPBOARD_WRITE_RESULT_UNSUPPORTED;
    if w.location == GHOSTTY_CLIPBOARD_LOCATION_STANDARD && !w.contents.is_null() {
        let contents = unsafe { std::slice::from_raw_parts(w.contents, w.contents_len) };
        let text = contents.iter().find(|c| {
            let mime = unsafe { std::slice::from_raw_parts(c.mime.ptr, c.mime.len) };
            mime.is_empty() || mime.starts_with(b"text/plain")
        });
        if let Some(c) = text {
            let data = if c.data.ptr.is_null() { &[][..] } else { unsafe { std::slice::from_raw_parts(c.data.ptr, c.data.len) } };
            shared.clipboard.push(String::from_utf8_lossy(data).into_owned());
            result = GHOSTTY_CLIPBOARD_WRITE_RESULT_SUCCESS;
        }
    }
    if let Some(reply) = w.reply {
        let r = GhosttyClipboardWriteReply { size: std::mem::size_of::<GhosttyClipboardWriteReply>(), result, remember: false };
        unsafe { reply(w, &r) };
    }
}

unsafe extern "C" fn on_write_pty(_t: GhosttyTerminal, userdata: *mut c_void, data: *const u8, len: usize) {
    if userdata.is_null() || data.is_null() {
        return;
    }
    let shared = unsafe { &mut *(userdata as *mut Shared) };
    shared.responses.extend_from_slice(unsafe { std::slice::from_raw_parts(data, len) });
}

fn check(r: GhosttyResult, what: &str) {
    assert!(r == GHOSTTY_SUCCESS, "libghostty-vt: {what} devolvió {r}");
}

pub struct GhosttyEngine {
    term: GhosttyTerminal,
    render: GhosttyRenderState,
    rows_it: GhosttyRenderStateRowIterator,
    cells: GhosttyRenderStateRowCells,
    key_enc: GhosttyKeyEncoder,
    key_ev: GhosttyKeyEvent,
    /// `GHOSTTY_KEY_ENCODER_OPT_MACOS_OPTION_AS_ALT` del codificador de libghostty-vt.
    option_as_alt: GhosttyOptionAsAlt,
    mouse_enc: GhosttyMouseEncoder,
    mouse_ev: GhosttyMouseEvent,
    shared: Box<Shared>,
    cols: u16,
    rows: u16,
    cell_w: u32,
    cell_h: u32,
    colors: Colors,
    search: GhosttySearch,
}

// Todos los handles son propiedad exclusiva de este valor y la biblioteca no los comparte
// entre hilos; el acceso concurrente lo impide `&mut self` (la sesión lo guarda tras un
// Mutex).
unsafe impl Send for GhosttyEngine {}

impl GhosttyEngine {
    pub fn new(cols: u16, rows: u16, scrollback: usize) -> Self {
        unsafe {
            let mut term: GhosttyTerminal = ptr::null_mut();
            check(ghostty_terminal_new(ptr::null(), &mut term, cols, rows), "terminal_new");
            let mut shared = Box::new(Shared::default());
            let ud: *mut Shared = &mut *shared;
            check(ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_USERDATA, ud as *const c_void), "USERDATA");
            let cb: GhosttyTerminalWritePtyFn = Some(on_write_pty);
            check(ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_WRITE_PTY, cb.map_or(ptr::null(), |f| f as *const c_void)), "WRITE_PTY");
            // Sin función de lectura: OSC 52 «?» (leer el portapapeles) se ignora siempre.
            let clip: GhosttyTerminalClipboardWriteFn = Some(on_clipboard_write);
            check(ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_CLIPBOARD_WRITE, clip.map_or(ptr::null(), |f| f as *const c_void)), "CLIPBOARD_WRITE");
            // La misma paleta y los mismos colores por defecto que el motor A.
            apply_colors(term, &Colors::default());
            // Por defecto hay además un límite de 10 000 bytes (≈ una página); se quita para
            // que mande el de líneas, igual que en el motor A.
            let unlimited: usize = usize::MAX;
            check(ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES, &unlimited as *const _ as *const c_void), "SCROLLBACK_MAX_BYTES");
            let sb: usize = scrollback;
            check(ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES, &sb as *const _ as *const c_void), "SCROLLBACK_MAX_LINES");

            let mut render = ptr::null_mut();
            check(ghostty_render_state_new(ptr::null(), &mut render), "render_state_new");
            let mut rows_it = ptr::null_mut();
            check(ghostty_render_state_row_iterator_new(ptr::null(), &mut rows_it), "row_iterator_new");
            let mut cells = ptr::null_mut();
            check(ghostty_render_state_row_cells_new(ptr::null(), &mut cells), "row_cells_new");
            let mut key_enc = ptr::null_mut();
            check(ghostty_key_encoder_new(ptr::null(), &mut key_enc), "key_encoder_new");
            let mut key_ev = ptr::null_mut();
            check(ghostty_key_event_new(ptr::null(), &mut key_ev), "key_event_new");
            let mut mouse_enc = ptr::null_mut();
            check(ghostty_mouse_encoder_new(ptr::null(), &mut mouse_enc), "mouse_encoder_new");
            let mut mouse_ev = ptr::null_mut();
            check(ghostty_mouse_event_new(ptr::null(), &mut mouse_ev), "mouse_event_new");
            GhosttyEngine {
                term,
                render,
                rows_it,
                cells,
                key_enc,
                key_ev,
                option_as_alt: GHOSTTY_OPTION_AS_ALT_TRUE,
                mouse_enc,
                mouse_ev,
                shared,
                cols,
                rows,
                cell_w: 8,
                cell_h: 16,
                colors: Colors::default(),
                search: ptr::null_mut(),
            }
        }
    }

    /// Una selección de libghostty-vt como tramos por fila en la vista (vacío si no se ve).
    fn spans(&self, sel: &GhosttySelection) -> Vec<Span> {
        let point = |r: &GhosttyGridRef| unsafe {
            let mut out = GhosttyPointCoordinate { x: 0, y: 0 };
            (ghostty_terminal_point_from_grid_ref(self.term, r, GHOSTTY_POINT_TAG_VIEWPORT, &mut out) == GHOSTTY_SUCCESS).then_some(out)
        };
        let (Some(a), Some(b)) = (point(&sel.start), point(&sel.end)) else { return Vec::new() };
        let mut v = Vec::new();
        for y in a.y..=b.y.min(self.rows as u32 - 1) {
            let from = if y == a.y { a.x } else { 0 };
            let to = if y == b.y { b.x } else { self.cols - 1 };
            v.push(Span { row: y as u16, from, to });
        }
        v
    }

    fn get_string(&self, data: GhosttyTerminalData) -> Option<String> {
        let s: GhosttyString = unsafe {
            let mut s = GhosttyString { ptr: ptr::null(), len: 0 };
            ghostty_terminal_get(self.term, data, &mut s as *mut _ as *mut c_void);
            s
        };
        if s.ptr.is_null() || s.len == 0 {
            return None;
        }
        Some(String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(s.ptr, s.len) }).into_owned())
    }

    fn scroll(&mut self, tag: GhosttyTerminalScrollViewportTag, delta: isize) {
        unsafe {
            let mut value: GhosttyTerminalScrollViewportValue = std::mem::zeroed();
            value.delta = delta;
            ghostty_terminal_scroll_viewport(self.term, GhosttyTerminalScrollViewport { tag, value });
        }
    }

    fn mode(&self, value: u16, ansi: bool) -> bool {
        let mut cfg = GhosttyTerminalModeConfig { mode: (value & 0x7fff) | ((ansi as u16) << 15), value: false };
        let r = unsafe { ghostty_terminal_get(self.term, GHOSTTY_TERMINAL_DATA_MODE, &mut cfg as *mut _ as *mut c_void) };
        r == GHOSTTY_SUCCESS && cfg.value
    }

    fn get<T: Default>(&self, data: GhosttyTerminalData) -> T {
        let mut v = T::default();
        unsafe { ghostty_terminal_get(self.term, data, &mut v as *mut T as *mut c_void) };
        v
    }

    /// ⌥ como Alt en el codificador de libghostty-vt (TRUE o FALSE; su valor por defecto
    /// es FALSE). Solo afecta a `encode_key_with`.
    pub fn set_option_as_alt(&mut self, on: bool) {
        self.option_as_alt = if on { GHOSTTY_OPTION_AS_ALT_TRUE } else { GHOSTTY_OPTION_AS_ALT_FALSE };
    }

    /// Configura el codificador de teclas de libghostty-vt: los modos salen del terminal y
    /// ⌥ se trata según `option_as_alt`.
    fn prepare_key_encoder(&mut self) {
        unsafe {
            ghostty_key_encoder_set_from_terminal(self.key_enc, self.term);
            let alt: GhosttyOptionAsAlt = self.option_as_alt;
            ghostty_key_encoder_set(self.key_enc, GHOSTTY_KEY_ENCODER_OPT_MACOS_OPTION_AS_ALT, &alt as *const _ as *const c_void);
            let esc = true;
            ghostty_key_encoder_set(self.key_enc, GHOSTTY_KEY_ENCODER_OPT_ALT_ESC_PREFIX, &esc as *const _ as *const c_void);
        }
    }

    /// Codifica con modos dados en vez de los del terminal (para los vectores de M1).
    pub fn encode_key_with(&mut self, ev: &KeyEvent, app_cursor: bool, kitty_flags: u8) -> Vec<u8> {
        unsafe {
            self.prepare_key_encoder();
            ghostty_key_encoder_set(self.key_enc, GHOSTTY_KEY_ENCODER_OPT_CURSOR_KEY_APPLICATION, &app_cursor as *const _ as *const c_void);
            let f: GhosttyKittyKeyFlags = kitty_flags;
            ghostty_key_encoder_set(self.key_enc, GHOSTTY_KEY_ENCODER_OPT_KITTY_FLAGS, &f as *const _ as *const c_void);
        }
        self.encode_prepared(ev)
    }

    fn encode_prepared(&mut self, ev: &KeyEvent) -> Vec<u8> {
        unsafe {
            let e = self.key_ev;
            ghostty_key_event_set_action(
                e,
                match ev.action {
                    Action::Press => GHOSTTY_KEY_ACTION_PRESS,
                    Action::Repeat => GHOSTTY_KEY_ACTION_REPEAT,
                    Action::Release => GHOSTTY_KEY_ACTION_RELEASE,
                },
            );
            ghostty_key_event_set_key(e, ghostty_key(ev.code));
            let (text, consumed) = ghostty_text(ev);
            ghostty_key_event_set_mods(e, ghostty_mods(ev.mods));
            ghostty_key_event_set_consumed_mods(e, ghostty_mods(consumed));
            ghostty_key_event_set_composing(e, ev.composing);
            ghostty_key_event_set_utf8(e, GhosttyString { ptr: text.as_ptr(), len: text.len() });
            ghostty_key_event_set_unshifted_codepoint(e, ev.unshifted.or(ev.code.base_layout_char()).map_or(0, |c| c as u32));
            let mut buf = [0u8; 256];
            let mut n = 0usize;
            let r = ghostty_key_encoder_encode(self.key_enc, e, buf.as_mut_ptr(), buf.len(), &mut n);
            // El texto se pasa prestado: se borra antes de que `text` deje de existir.
            ghostty_key_event_set_utf8(e, GhosttyString { ptr: ptr::null(), len: 0 });
            if r != GHOSTTY_SUCCESS {
                return Vec::new();
            }
            buf[..n].to_vec()
        }
    }
}

/// Paleta de 256, color de texto, de fondo y del cursor del terminal.
fn apply_colors(term: GhosttyTerminal, c: &Colors) {
    let rgb = |c: Rgb| GhosttyColorRgb { r: c.0, g: c.1, b: c.2 };
    let pal: Vec<GhosttyColorRgb> = (0..=255u8).map(|i| rgb(c.indexed(i))).collect();
    let (fg, bg, cur) = (rgb(c.fg), rgb(c.bg), rgb(c.cursor));
    unsafe {
        check(ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_COLOR_PALETTE, pal.as_ptr() as *const c_void), "COLOR_PALETTE");
        check(ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_COLOR_FOREGROUND, &fg as *const _ as *const c_void), "COLOR_FOREGROUND");
        check(ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_COLOR_BACKGROUND, &bg as *const _ as *const c_void), "COLOR_BACKGROUND");
        check(ghostty_terminal_set(term, GHOSTTY_TERMINAL_OPT_COLOR_CURSOR, &cur as *const _ as *const c_void), "COLOR_CURSOR");
    }
}

/// La ruta de una URI `file://host/ruta` de OSC 7 (con los `%xx` decodificados).
fn path_from_uri(uri: &str) -> Option<String> {
    let rest = match uri.strip_prefix("file://") {
        Some(r) => &r[r.find('/')?..],
        None => uri,
    };
    if !rest.starts_with('/') {
        return None;
    }
    let b = rest.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&rest[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

impl Drop for GhosttyEngine {
    fn drop(&mut self) {
        unsafe {
            ghostty_search_free(self.search);
            ghostty_mouse_event_free(self.mouse_ev);
            ghostty_mouse_encoder_free(self.mouse_enc);
            ghostty_key_event_free(self.key_ev);
            ghostty_key_encoder_free(self.key_enc);
            ghostty_render_state_row_cells_free(self.cells);
            ghostty_render_state_row_iterator_free(self.rows_it);
            ghostty_render_state_free(self.render);
            ghostty_terminal_free(self.term);
        }
    }
}

/// El texto y los modificadores consumidos como los espera libghostty-vt.
///
/// `ghostty_key_event_set_utf8` pide «el carácter sin modificar, antes de cualquier
/// transformación de Ctrl/Meta» y nunca un control C0. Nuestro `KeyEvent::text` es lo que
/// escribió el sistema, que no existe con Ctrl o Alt; aquí se reconstruye el carácter con
/// ⇧ y la distribución. Los modificadores consumidos no están documentados en la 1.0.1: se
/// marca ⇧ como consumido cuando produjo el texto que se enviará como tal (lo que hace la
/// app Ghostty en macOS).
fn ghostty_text(ev: &KeyEvent) -> (String, Mods) {
    let shift = ev.mods.contains(Mods::SHIFT);
    let effective = ev.effective_mods().minus(Mods::LOCKS);
    let as_text = effective.minus(Mods::SHIFT).is_empty();
    if let Some(t) = ev.printable_text() {
        let mut consumed = ev.consumed;
        if shift && as_text {
            consumed = consumed | Mods::SHIFT;
        }
        return (t.to_string(), consumed);
    }
    if let Some(u) = ev.unshifted.or(ev.code.base_layout_char()) {
        let c = if shift { ev.shifted.unwrap_or_else(|| vkterm_term::key::us_shift(u)) } else { u };
        if !vkterm_term::key::is_control(c) {
            return (c.to_string(), ev.consumed);
        }
    }
    (String::new(), ev.consumed)
}

fn ghostty_mods(m: Mods) -> GhosttyMods {
    let mut g = 0;
    for (ours, theirs) in [
        (Mods::SHIFT, GHOSTTY_MODS_SHIFT),
        (Mods::CTRL, GHOSTTY_MODS_CTRL),
        (Mods::ALT, GHOSTTY_MODS_ALT),
        (Mods::SUPER, GHOSTTY_MODS_SUPER),
        (Mods::CAPS_LOCK, GHOSTTY_MODS_CAPS_LOCK),
        (Mods::NUM_LOCK, GHOSTTY_MODS_NUM_LOCK),
    ] {
        if m.contains(ours) {
            g |= theirs as GhosttyMods;
        }
    }
    g
}

fn ghostty_key(code: Code) -> GhosttyKey {
    match code {
        Code::Backquote => GHOSTTY_KEY_BACKQUOTE,
        Code::Backslash => GHOSTTY_KEY_BACKSLASH,
        Code::BracketLeft => GHOSTTY_KEY_BRACKET_LEFT,
        Code::BracketRight => GHOSTTY_KEY_BRACKET_RIGHT,
        Code::Comma => GHOSTTY_KEY_COMMA,
        Code::Digit(d) => GHOSTTY_KEY_DIGIT_0 + d as GhosttyKey,
        Code::Equal => GHOSTTY_KEY_EQUAL,
        Code::IntlBackslash => GHOSTTY_KEY_INTL_BACKSLASH,
        Code::IntlRo => GHOSTTY_KEY_INTL_RO,
        Code::IntlYen => GHOSTTY_KEY_INTL_YEN,
        Code::Key(c) => GHOSTTY_KEY_A + (c as u8 - b'a') as GhosttyKey,
        Code::Minus => GHOSTTY_KEY_MINUS,
        Code::Period => GHOSTTY_KEY_PERIOD,
        Code::Quote => GHOSTTY_KEY_QUOTE,
        Code::Semicolon => GHOSTTY_KEY_SEMICOLON,
        Code::Slash => GHOSTTY_KEY_SLASH,
        Code::Space => GHOSTTY_KEY_SPACE,
        Code::AltLeft => GHOSTTY_KEY_ALT_LEFT,
        Code::AltRight => GHOSTTY_KEY_ALT_RIGHT,
        Code::ControlLeft => GHOSTTY_KEY_CONTROL_LEFT,
        Code::ControlRight => GHOSTTY_KEY_CONTROL_RIGHT,
        Code::MetaLeft => GHOSTTY_KEY_META_LEFT,
        Code::MetaRight => GHOSTTY_KEY_META_RIGHT,
        Code::ShiftLeft => GHOSTTY_KEY_SHIFT_LEFT,
        Code::ShiftRight => GHOSTTY_KEY_SHIFT_RIGHT,
        Code::CapsLock => GHOSTTY_KEY_CAPS_LOCK,
        Code::NumLock => GHOSTTY_KEY_NUM_LOCK,
        Code::ScrollLock => GHOSTTY_KEY_SCROLL_LOCK,
        Code::ContextMenu => GHOSTTY_KEY_CONTEXT_MENU,
        Code::Backspace => GHOSTTY_KEY_BACKSPACE,
        Code::Enter => GHOSTTY_KEY_ENTER,
        Code::Tab => GHOSTTY_KEY_TAB,
        Code::Escape => GHOSTTY_KEY_ESCAPE,
        Code::Insert => GHOSTTY_KEY_INSERT,
        Code::Delete => GHOSTTY_KEY_DELETE,
        Code::Home => GHOSTTY_KEY_HOME,
        Code::End => GHOSTTY_KEY_END,
        Code::PageUp => GHOSTTY_KEY_PAGE_UP,
        Code::PageDown => GHOSTTY_KEY_PAGE_DOWN,
        Code::ArrowUp => GHOSTTY_KEY_ARROW_UP,
        Code::ArrowDown => GHOSTTY_KEY_ARROW_DOWN,
        Code::ArrowLeft => GHOSTTY_KEY_ARROW_LEFT,
        Code::ArrowRight => GHOSTTY_KEY_ARROW_RIGHT,
        Code::F(n @ 1..=25) => GHOSTTY_KEY_F1 + (n as GhosttyKey - 1),
        Code::F(_) => GHOSTTY_KEY_UNIDENTIFIED,
        Code::PrintScreen => GHOSTTY_KEY_PRINT_SCREEN,
        Code::Pause => GHOSTTY_KEY_PAUSE,
        Code::Numpad(d) => GHOSTTY_KEY_NUMPAD_0 + d as GhosttyKey,
        Code::NumpadDecimal => GHOSTTY_KEY_NUMPAD_DECIMAL,
        Code::NumpadDivide => GHOSTTY_KEY_NUMPAD_DIVIDE,
        Code::NumpadMultiply => GHOSTTY_KEY_NUMPAD_MULTIPLY,
        Code::NumpadSubtract => GHOSTTY_KEY_NUMPAD_SUBTRACT,
        Code::NumpadAdd => GHOSTTY_KEY_NUMPAD_ADD,
        Code::NumpadEnter => GHOSTTY_KEY_NUMPAD_ENTER,
        Code::NumpadEqual => GHOSTTY_KEY_NUMPAD_EQUAL,
        Code::NumpadSeparator => GHOSTTY_KEY_NUMPAD_SEPARATOR,
        Code::Unidentified => GHOSTTY_KEY_UNIDENTIFIED,
    }
}

impl TerminalEngine for GhosttyEngine {
    fn name(&self) -> &'static str {
        "libghostty-vt 1.0.1"
    }

    fn feed(&mut self, bytes: &[u8]) {
        unsafe { ghostty_terminal_vt_write(self.term, bytes.as_ptr(), bytes.len()) }
    }

    fn take_responses(&mut self, out: &mut Vec<u8>) {
        out.append(&mut self.shared.responses);
    }

    fn resize(&mut self, cols: u16, rows: u16, cell_w_px: u32, cell_h_px: u32) {
        self.cols = cols.max(1);
        self.rows = rows.max(1);
        self.cell_w = cell_w_px.max(1);
        self.cell_h = cell_h_px.max(1);
        unsafe { check(ghostty_terminal_resize(self.term, self.cols, self.rows, self.cell_w, self.cell_h), "resize") }
    }

    fn size(&self) -> (u16, u16) {
        (self.cols, self.rows)
    }

    fn modes(&self) -> Modes {
        let tracking = if self.mode(1003, false) {
            MouseTracking::Any
        } else if self.mode(1002, false) {
            MouseTracking::Button
        } else if self.mode(1000, false) {
            MouseTracking::Normal
        } else if self.mode(9, false) {
            MouseTracking::X10
        } else {
            MouseTracking::None
        };
        let format = if self.mode(1006, false) {
            MouseFormat::Sgr
        } else if self.mode(1005, false) {
            MouseFormat::Utf8
        } else {
            MouseFormat::X10
        };
        let screen: GhosttyTerminalScreen = self.get(GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN);
        Modes {
            bracketed_paste: self.mode(2004, false),
            app_cursor: self.mode(1, false),
            app_keypad: self.mode(66, false),
            kitty_flags: self.get::<u8>(GHOSTTY_TERMINAL_DATA_KITTY_KEYBOARD_FLAGS),
            mouse: MouseModes { tracking, format },
            alt_screen: screen == GHOSTTY_TERMINAL_SCREEN_ALTERNATE,
            focus_events: self.mode(1004, false),
            cursor_visible: self.get::<bool>(GHOSTTY_TERMINAL_DATA_CURSOR_VISIBLE),
        }
    }

    fn cursor(&self) -> CursorState {
        CursorState {
            col: self.get::<u16>(GHOSTTY_TERMINAL_DATA_CURSOR_X),
            row: self.get::<u16>(GHOSTTY_TERMINAL_DATA_CURSOR_Y),
            visible: self.get::<bool>(GHOSTTY_TERMINAL_DATA_CURSOR_VISIBLE),
        }
    }

    fn snapshot(&mut self, out: &mut Screen) {
        out.reset(self.cols, self.rows);
        unsafe {
            check(ghostty_render_state_update(self.render, self.term), "render_state_update");
            let mut it = self.rows_it;
            check(ghostty_render_state_get(self.render, GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR, &mut it as *mut _ as *mut c_void), "ROW_ITERATOR");
            let mut row: u16 = 0;
            while row < self.rows && ghostty_render_state_row_iterator_next(it) {
                let mut cells = self.cells;
                check(ghostty_render_state_row_get(it, GHOSTTY_RENDER_STATE_ROW_DATA_CELLS, &mut cells as *mut _ as *mut c_void), "ROW_DATA_CELLS");
                let mut col: u16 = 0;
                while col < self.cols && ghostty_render_state_row_cells_next(cells) {
                    let mut raw: GhosttyCell = 0;
                    ghostty_render_state_row_cells_get(cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_RAW, &mut raw as *mut _ as *mut c_void);
                    let mut wide: GhosttyCellWide = GHOSTTY_CELL_WIDE_NARROW;
                    ghostty_cell_get(raw, GHOSTTY_CELL_DATA_WIDE, &mut wide as *mut _ as *mut c_void);
                    let mut bytes = [0u8; 96];
                    let mut buf = GhosttyBuffer { ptr: bytes.as_mut_ptr(), cap: bytes.len(), len: 0 };
                    let gr = ghostty_render_state_row_cells_get(cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8, &mut buf as *mut _ as *mut c_void);
                    let text = if gr == GHOSTTY_SUCCESS { std::str::from_utf8(&bytes[..buf.len]).unwrap_or("\u{fffd}") } else { "\u{fffd}" };
                    let mut style: GhosttyStyle = std::mem::zeroed();
                    ghostty_render_state_row_cells_get(cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_STYLE, &mut style as *mut _ as *mut c_void);
                    let mut fg = GhosttyColorRgb { r: 0, g: 0, b: 0 };
                    let fg = if ghostty_render_state_row_cells_get(cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_FG_COLOR, &mut fg as *mut _ as *mut c_void) == GHOSTTY_SUCCESS {
                        Rgb(fg.r, fg.g, fg.b)
                    } else {
                        self.colors.fg
                    };
                    let mut bg = GhosttyColorRgb { r: 0, g: 0, b: 0 };
                    let bg = if ghostty_render_state_row_cells_get(cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_BG_COLOR, &mut bg as *mut _ as *mut c_void) == GHOSTTY_SUCCESS {
                        Rgb(bg.r, bg.g, bg.b)
                    } else {
                        self.colors.bg
                    };
                    let sf = style.flags as u32;
                    let mut flags = 0;
                    for (theirs, ours) in [
                        (GHOSTTY_STYLE_FLAG_BOLD_U32, screen::FLAG_BOLD),
                        (GHOSTTY_STYLE_FLAG_ITALIC_U32, screen::FLAG_ITALIC),
                        (GHOSTTY_STYLE_FLAG_FAINT_U32, screen::FLAG_DIM),
                        (GHOSTTY_STYLE_FLAG_INVERSE_U32, screen::FLAG_INVERSE),
                        (GHOSTTY_STYLE_FLAG_INVISIBLE_U32, screen::FLAG_INVISIBLE),
                        (GHOSTTY_STYLE_FLAG_STRIKETHROUGH_U32, screen::FLAG_STRIKE),
                    ] {
                        if sf & theirs != 0 {
                            flags |= ours;
                        }
                    }
                    if (sf >> 8) & 0x7 != 0 {
                        flags |= screen::FLAG_UNDERLINE;
                    }
                    let (text, width) = match wide {
                        GHOSTTY_CELL_WIDE_SPACER_TAIL => (Default::default(), 0),
                        GHOSTTY_CELL_WIDE_SPACER_HEAD => (Default::default(), 1),
                        GHOSTTY_CELL_WIDE_WIDE => (text.into(), 2),
                        _ => (if text == " " { Default::default() } else { text.into() }, 1),
                    };
                    *out.cell_mut(row, col) = Cell { text, width, fg, bg, flags };
                    col += 1;
                }
                row += 1;
            }
            ghostty_render_state_clean(self.render);
        }
        out.cursor = self.cursor();
        out.alt_screen = self.modes().alt_screen;
    }

    fn encode_key(&mut self, ev: &KeyEvent) -> Vec<u8> {
        let m = self.modes();
        encode(ev, &EncoderModes { app_cursor: m.app_cursor, app_keypad: m.app_keypad, kitty_flags: m.kitty_flags })
    }

    fn encode_mouse(&mut self, ev: &MouseEvent) -> Vec<u8> {
        unsafe {
            ghostty_mouse_encoder_set_from_terminal(self.mouse_enc, self.term);
            let mut size: GhosttyMouseEncoderSize = std::mem::zeroed();
            size.size = std::mem::size_of::<GhosttyMouseEncoderSize>();
            size.screen_width = self.cell_w * self.cols as u32;
            size.screen_height = self.cell_h * self.rows as u32;
            size.cell_width = self.cell_w;
            size.cell_height = self.cell_h;
            ghostty_mouse_encoder_set(self.mouse_enc, GHOSTTY_MOUSE_ENCODER_OPT_SIZE, &size as *const _ as *const c_void);
            let pressed = ev.action == MouseAction::Motion && ev.button != MouseButton::None;
            ghostty_mouse_encoder_set(self.mouse_enc, GHOSTTY_MOUSE_ENCODER_OPT_ANY_BUTTON_PRESSED, &pressed as *const _ as *const c_void);
            let e = self.mouse_ev;
            ghostty_mouse_event_set_action(
                e,
                match ev.action {
                    MouseAction::Press => GHOSTTY_MOUSE_ACTION_PRESS,
                    MouseAction::Release => GHOSTTY_MOUSE_ACTION_RELEASE,
                    MouseAction::Motion => GHOSTTY_MOUSE_ACTION_MOTION,
                },
            );
            match ev.button {
                MouseButton::None => {
                    ghostty_mouse_event_clear_button(e);
                }
                b => {
                    ghostty_mouse_event_set_button(
                        e,
                        match b {
                            MouseButton::Left => GHOSTTY_MOUSE_BUTTON_LEFT,
                            MouseButton::Right => GHOSTTY_MOUSE_BUTTON_RIGHT,
                            MouseButton::Middle => GHOSTTY_MOUSE_BUTTON_MIDDLE,
                            MouseButton::WheelUp => GHOSTTY_MOUSE_BUTTON_FOUR,
                            _ => GHOSTTY_MOUSE_BUTTON_FIVE,
                        },
                    );
                }
            }
            ghostty_mouse_event_set_mods(e, ghostty_mods(ev.mods));
            let pos = GhosttyMousePosition {
                x: (ev.col as f32 + 0.5) * self.cell_w as f32,
                y: (ev.row as f32 + 0.5) * self.cell_h as f32,
            };
            ghostty_mouse_event_set_position(e, pos);
            let mut buf = [0u8; 64];
            let mut n = 0usize;
            if ghostty_mouse_encoder_encode(self.mouse_enc, e, buf.as_mut_ptr(), buf.len(), &mut n) != GHOSTTY_SUCCESS {
                return Vec::new();
            }
            buf[..n].to_vec()
        }
    }

    fn title(&self) -> Option<String> {
        self.get_string(GHOSTTY_TERMINAL_DATA_TITLE)
    }

    fn scrollback_rows(&self) -> usize {
        self.get::<usize>(GHOSTTY_TERMINAL_DATA_SCROLLBACK_ROWS)
    }

    fn set_scrollback_limit(&mut self, lines: usize) {
        unsafe {
            ghostty_terminal_set(self.term, GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES, &lines as *const _ as *const c_void);
        }
    }

    fn scroll_viewport(&mut self, delta: isize) {
        self.scroll(GHOSTTY_TERMINAL_SCROLL_VIEWPORT_DELTA, delta);
    }

    fn scroll_to_bottom(&mut self) {
        self.scroll(GHOSTTY_TERMINAL_SCROLL_VIEWPORT_BOTTOM, 0);
    }

    fn scrollbar(&self) -> Option<Scrollbar> {
        let mut sb = GhosttyTerminalScrollbar { total: 0, offset: 0, len: 0 };
        let r = unsafe { ghostty_terminal_get(self.term, GHOSTTY_TERMINAL_DATA_SCROLLBAR, &mut sb as *mut _ as *mut c_void) };
        (r == GHOSTTY_SUCCESS).then_some(Scrollbar { total: sb.total, offset: sb.offset, len: sb.len })
    }

    fn pwd(&self) -> Option<String> {
        path_from_uri(&self.get_string(GHOSTTY_TERMINAL_DATA_PWD)?)
    }

    fn set_colors(&mut self, colors: &Colors) {
        self.colors = *colors;
        apply_colors(self.term, colors);
    }

    fn hyperlink_at(&mut self, row: u16, col: u16) -> Option<String> {
        unsafe {
            let point = GhosttyPoint { tag: GHOSTTY_POINT_TAG_VIEWPORT, value: GhosttyPointValue { coordinate: GhosttyPointCoordinate { x: col, y: row as u32 } } };
            let mut r: GhosttyGridRef = std::mem::zeroed();
            if ghostty_terminal_grid_ref(self.term, point, &mut r) != GHOSTTY_SUCCESS {
                return None;
            }
            let mut len = 0usize;
            if ghostty_grid_ref_hyperlink_uri(&r, ptr::null_mut(), 0, &mut len) != GHOSTTY_OUT_OF_SPACE || len == 0 {
                return None;
            }
            let mut buf = vec![0u8; len];
            (ghostty_grid_ref_hyperlink_uri(&r, buf.as_mut_ptr(), len, &mut len) == GHOSTTY_SUCCESS).then(|| String::from_utf8_lossy(&buf[..len]).into_owned())
        }
    }

    fn all_text(&mut self) -> String {
        unsafe {
            let mut f: GhosttyFormatter = ptr::null_mut();
            if ghostty_formatter_terminal_new(ptr::null(), &mut f, self.term) != GHOSTTY_SUCCESS {
                return String::new();
            }
            let unwrap = true;
            ghostty_formatter_set(f, GHOSTTY_FORMATTER_OPT_UNWRAP, &unwrap as *const _ as *const c_void);
            let (mut out, mut len): (*mut u8, usize) = (ptr::null_mut(), 0);
            let text = if ghostty_formatter_format_alloc(f, ptr::null(), &mut out, &mut len) == GHOSTTY_SUCCESS && !out.is_null() {
                let t = String::from_utf8_lossy(std::slice::from_raw_parts(out, len)).into_owned();
                ghostty_free(ptr::null(), out, len);
                t
            } else {
                String::new()
            };
            ghostty_formatter_free(f);
            text
        }
    }

    fn take_clipboard_writes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.shared.clipboard)
    }

    fn find(&mut self, needle: &str, step: i32) -> Find {
        unsafe {
            if self.search.is_null() {
                let mut s = ptr::null_mut();
                if ghostty_search_new(ptr::null(), &mut s, self.term) != GHOSTTY_SUCCESS {
                    return Find::default();
                }
                self.search = s;
            }
            let s = self.search;
            let n = GhosttyString { ptr: needle.as_ptr(), len: needle.len() };
            ghostty_search_set(s, GHOSTTY_SEARCH_OPT_NEEDLE, &n as *const _ as *const c_void);
            if needle.is_empty() {
                return Find::default();
            }
            ghostty_search_run(s);
            match step {
                1 => {
                    ghostty_search_select_next(s);
                }
                -1 => {
                    ghostty_search_select_prev(s);
                }
                _ => {}
            }
            let mut total: usize = 0;
            ghostty_search_get(s, GHOSTTY_SEARCH_DATA_TOTAL_MATCHES, &mut total as *mut _ as *mut c_void);
            let mut idx: usize = 0;
            let selected = (ghostty_search_get(s, GHOSTTY_SEARCH_DATA_SELECTED_INDEX, &mut idx as *mut _ as *mut c_void) == GHOSTTY_SUCCESS).then_some(idx + 1);
            let mut current = Vec::new();
            let mut sel: GhosttySelection = std::mem::zeroed();
            if ghostty_search_get(s, GHOSTTY_SEARCH_DATA_SELECTED_MATCH, &mut sel as *mut _ as *mut c_void) == GHOSTTY_SUCCESS {
                current = self.spans(&sel);
            }
            let mut buf = GhosttySelectionBuffer { ptr: ptr::null_mut(), cap: 0, len: 0 };
            ghostty_search_get(s, GHOSTTY_SEARCH_DATA_VIEWPORT_MATCHES, &mut buf as *mut _ as *mut c_void);
            let mut items: Vec<GhosttySelection> = vec![std::mem::zeroed(); buf.len.min(4096)];
            let mut visible = Vec::new();
            if !items.is_empty() {
                buf = GhosttySelectionBuffer { ptr: items.as_mut_ptr(), cap: items.len(), len: 0 };
                if ghostty_search_get(s, GHOSTTY_SEARCH_DATA_VIEWPORT_MATCHES, &mut buf as *mut _ as *mut c_void) == GHOSTTY_SUCCESS {
                    for m in &items[..buf.len.min(items.len())] {
                        visible.extend(self.spans(m));
                    }
                }
            }
            Find { total, selected, visible, current }
        }
    }

    fn find_clear(&mut self) {
        unsafe {
            ghostty_search_free(self.search);
        }
        self.search = ptr::null_mut();
    }
}

const GHOSTTY_STYLE_FLAG_BOLD_U32: u32 = 1 << 0;
const GHOSTTY_STYLE_FLAG_ITALIC_U32: u32 = 1 << 1;
const GHOSTTY_STYLE_FLAG_FAINT_U32: u32 = 1 << 2;
const GHOSTTY_STYLE_FLAG_INVERSE_U32: u32 = 1 << 4;
const GHOSTTY_STYLE_FLAG_INVISIBLE_U32: u32 = 1 << 5;
const GHOSTTY_STYLE_FLAG_STRIKETHROUGH_U32: u32 = 1 << 6;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texto_colores_y_cursor() {
        let mut e = GhosttyEngine::new(20, 5, 100);
        e.feed(b"hola \x1b[31mrojo\x1b[0m\r\n\xe4\xb8\xad!");
        let mut s = Screen::default();
        e.snapshot(&mut s);
        assert_eq!(s.row_text(0), "hola rojo");
        assert_eq!(s.cell(0, 5).fg, vkterm_term::palette::indexed(1));
        assert_eq!(s.cell(1, 0).text, "中");
        assert_eq!(s.cell(1, 0).width, 2);
        assert_eq!(s.cell(1, 1).width, 0);
        assert_eq!(s.cursor, CursorState { col: 3, row: 1, visible: true });
    }

    #[test]
    fn responde_a_da1_y_a_la_consulta_kitty() {
        let mut e = GhosttyEngine::new(20, 5, 100);
        e.feed(b"\x1b[c\x1b[>1u\x1b[?u");
        let mut r = Vec::new();
        e.take_responses(&mut r);
        let r = String::from_utf8_lossy(&r);
        assert!(r.contains("\x1b[?"), "{r:?}");
        assert!(r.contains("\x1b[?1u"), "{r:?}");
        assert_eq!(e.modes().kitty_flags, 1);
    }

    #[test]
    fn enlaces_osc8_y_portapapeles_osc52() {
        let mut e = GhosttyEngine::new(30, 5, 100);
        e.feed(b"ver \x1b]8;;https://example.com/a\x1b\\aqui\x1b]8;;\x1b\\ fin");
        assert_eq!(e.hyperlink_at(0, 5).as_deref(), Some("https://example.com/a"));
        assert_eq!(e.hyperlink_at(0, 1), None);
        assert_eq!(e.hyperlink_at(0, 9), None);
        // «hola» en base64, al portapapeles normal; la lectura («?») se ignora.
        e.feed(b"\x1b]52;c;aG9sYQ==\x07\x1b]52;c;?\x07");
        assert_eq!(e.take_clipboard_writes(), vec!["hola".to_string()]);
        let mut r = Vec::new();
        e.take_responses(&mut r);
        assert!(r.is_empty(), "no se contesta con el portapapeles: {r:?}");
        assert!(e.take_clipboard_writes().is_empty());
    }

    #[test]
    fn todo_el_texto_con_el_historial() {
        let mut e = GhosttyEngine::new(10, 3, 100);
        for i in 0..8 {
            e.feed(format!("linea {i}\r\n").as_bytes());
        }
        e.feed(b"0123456789abc");
        let t = e.all_text();
        assert!(t.starts_with("linea 0\nlinea 1"), "{t:?}");
        assert!(t.trim_end().ends_with("0123456789abc"), "la línea partida va unida: {t:?}");
    }

    #[test]
    fn modo_de_pegado() {
        let mut e = GhosttyEngine::new(20, 5, 100);
        assert!(!e.modes().bracketed_paste);
        e.feed(b"\x1b[?2004h");
        assert!(e.modes().bracketed_paste);
        e.feed(b"\x1b[?2004l");
        assert!(!e.modes().bracketed_paste);
    }

    #[test]
    fn historial_navegable() {
        let mut e = GhosttyEngine::new(10, 3, 100);
        for i in 0..10 {
            e.feed(format!("l{i}\r\n").as_bytes());
        }
        let sb = e.scrollbar().unwrap();
        assert!(sb.at_bottom(), "{sb:?}");
        e.scroll_viewport(-3);
        let mut s = Screen::default();
        e.snapshot(&mut s);
        assert_eq!(s.row_text(0), "l5");
        assert!(!e.scrollbar().unwrap().at_bottom());
        e.scroll_to_bottom();
        e.snapshot(&mut s);
        assert_eq!(s.row_text(0), "l8");
    }

    #[test]
    fn carpeta_actual_y_colores() {
        let mut e = GhosttyEngine::new(10, 3, 100);
        assert_eq!(e.pwd(), None);
        e.feed(b"\x1b]7;file://mac.local/Users/yo/mi%20carpeta\x07");
        assert_eq!(e.pwd().as_deref(), Some("/Users/yo/mi carpeta"));
        let mut c = Colors::default();
        c.bg = Rgb(1, 2, 3);
        c.ansi[1] = Rgb(9, 9, 9);
        e.set_colors(&c);
        e.feed(b"\x1b[31mx");
        let mut s = Screen::default();
        e.snapshot(&mut s);
        assert_eq!(s.cell(0, 0).fg, Rgb(9, 9, 9));
        assert_eq!(s.cell(0, 1).bg, Rgb(1, 2, 3));
    }

    #[test]
    fn buscar_en_pantalla_e_historial() {
        let mut e = GhosttyEngine::new(20, 3, 100);
        for i in 0..8 {
            e.feed(format!("linea {i} gato\r\n").as_bytes());
        }
        let f = e.find("GATO", 0);
        assert_eq!(f.total, 8, "{f:?}");
        let f = e.find("gato", 1);
        assert_eq!(f.selected, Some(1));
        assert_eq!(f.current.len(), 1);
        let f = e.find("gato", 1);
        assert_eq!(f.selected, Some(2));
        let f = e.find("perro", 0);
        assert_eq!(f.total, 0);
        e.find_clear();
    }

    /// Regresión de la 1A-V: ⌥2 = @ en el español ISO de macOS, con Kitty 8 + 16. La
    /// sesión codificaba con libghostty-vt y OPTION_AS_ALT = TRUE, que pierde el «@»; ahora
    /// `encode_key` usa el codificador propio, que lo envía como texto asociado.
    #[test]
    fn opcion_consumida_llega_al_pty() {
        let mut e = GhosttyEngine::new(20, 5, 100);
        e.feed(b"\x1b[>24u");
        let mut ev = KeyEvent::us(Code::Digit(2), Mods::ALT);
        ev.consumed = Mods::ALT;
        ev.text = Some("@".into());
        assert_eq!(e.encode_key(&ev), b"\x1b[50;;64u");
        e.set_option_as_alt(true);
        assert_eq!(e.encode_key_with(&ev, false, 24), b"\x1b[50;3u", "antes: el «@» (64) se perdía");
    }
}
