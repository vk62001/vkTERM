//! `vkterm-core`: la única autoridad sobre el foco, los atajos y el destino de cada
//! evento. Es un reductor puro, `(estado, InputEvent) → efectos`, sin E/S: no sabe de
//! PTY, motores ni interfaces. Lo que necesita saber de un panel (si su programa pidió
//! el ratón) le llega como un evento más.

use vkterm_term::key::{Action, Code, KeyEvent, Mods};
use vkterm_term::mouse::{MouseAction, MouseButton, MouseEvent};

pub const PANES: usize = 2;

/// De dónde viene un evento. Lo sintetizado nunca se presenta como físico.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Platform,
    Synthetic,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ImeEvent {
    Preedit(String),
    Commit(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerKind {
    Down,
    Up,
    Move,
    ScrollUp,
    ScrollDown,
}

#[derive(Clone, Debug, PartialEq)]
pub enum InputEvent {
    Key(KeyEvent, Source),
    Ime(ImeEvent, Source),
    /// Coordenadas en píxeles lógicos de la ventana.
    Pointer { kind: PointerKind, button: MouseButton, x: f32, y: f32, mods: Mods, source: Source },
    /// Texto del portapapeles, en respuesta a `Effect::ReadClipboard`.
    Paste(String),
    /// La sesión pide confirmar un pegado arriesgado (sin DECSET 2004).
    PasteNeedsConfirmation { pane: usize, text: String, summary: String },
    /// Geometría actual de los paneles.
    Layout { panes: [Rect; PANES], cell_w: f32, cell_h: f32 },
    /// Estado de un panel que importa al núcleo.
    PaneState { pane: usize, mouse_reporting: bool },
    WindowFocus(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    FocusPane(usize),
    FocusNext,
    Copy,
    Paste,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CellPos {
    pub row: u16,
    pub col: u16,
}

/// Selección sobre la rejilla de un panel (inicio y fin en orden de lectura).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub pane: usize,
    pub anchor: CellPos,
    pub head: CellPos,
}

impl Selection {
    pub fn ordered(&self) -> (CellPos, CellPos) {
        let (a, b) = (self.anchor, self.head);
        if (a.row, a.col) <= (b.row, b.col) { (a, b) } else { (b, a) }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// La sesión la codifica con los modos actuales del motor del panel.
    SendKey { pane: usize, key: KeyEvent },
    SendText { pane: usize, text: String },
    SendMouse { pane: usize, event: MouseEvent },
    /// La sesión decide los corchetes con el DECSET 2004 del motor en ese momento.
    Paste { pane: usize, text: String, confirmed: bool },
    CopySelection { selection: Selection },
    ReadClipboard,
    FocusChanged { pane: usize },
    SelectionChanged,
    Preedit { pane: usize, text: String },
    AskPasteConfirmation { pane: usize, summary: String },
    Redraw,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub mods: Mods,
    pub code: Code,
}

#[derive(Clone, Debug)]
pub enum Binding {
    Single(Chord, Command),
    /// Secuencia de dos pasos (p. ej. ⌘K y luego F).
    Sequence(Chord, Chord, Command),
}

#[derive(Clone, Debug)]
pub struct Keymap {
    pub bindings: Vec<Binding>,
    /// El modificador de las acciones de la app: ⌘ en macOS, Ctrl+⇧ en Windows y Linux.
    pub action_mods: Mods,
}

impl Keymap {
    pub fn default_for(macos: bool) -> Keymap {
        let m = if macos { Mods::SUPER } else { Mods::CTRL | Mods::SHIFT };
        let c = |code| Chord { mods: m, code };
        Keymap {
            action_mods: m,
            bindings: vec![
                Binding::Single(c(Code::Digit(1)), Command::FocusPane(0)),
                Binding::Single(c(Code::Digit(2)), Command::FocusPane(1)),
                Binding::Single(c(Code::BracketRight), Command::FocusNext),
                Binding::Single(c(Code::Key('c')), Command::Copy),
                Binding::Single(c(Code::Key('v')), Command::Paste),
                Binding::Single(c(Code::Key('q')), Command::Quit),
                Binding::Sequence(c(Code::Key('k')), Chord { mods: Mods::NONE, code: Code::Key('f') }, Command::FocusNext),
            ],
        }
    }
}

pub struct Core {
    pub keymap: Keymap,
    focus: usize,
    rects: [Rect; PANES],
    cell: (f32, f32),
    mouse_reporting: [bool; PANES],
    selection: Option<Selection>,
    dragging: bool,
    pending_sequence: Option<Chord>,
    pending_paste: Option<(usize, String)>,
    preedit: [String; PANES],
    window_focused: bool,
}

impl Core {
    pub fn new(keymap: Keymap) -> Core {
        Core {
            keymap,
            focus: 0,
            rects: [Rect::default(); PANES],
            cell: (8.0, 16.0),
            mouse_reporting: [false; PANES],
            selection: None,
            dragging: false,
            pending_sequence: None,
            pending_paste: None,
            preedit: Default::default(),
            window_focused: true,
        }
    }

    pub fn focus(&self) -> usize {
        self.focus
    }
    pub fn selection(&self) -> Option<Selection> {
        self.selection
    }
    pub fn preedit(&self, pane: usize) -> &str {
        &self.preedit[pane]
    }
    pub fn pending_paste(&self) -> Option<&(usize, String)> {
        self.pending_paste.as_ref()
    }
    pub fn window_focused(&self) -> bool {
        self.window_focused
    }

    pub fn handle(&mut self, ev: InputEvent) -> Vec<Effect> {
        let mut fx = Vec::new();
        match ev {
            InputEvent::Key(key, _) => self.key(key, &mut fx),
            InputEvent::Ime(ImeEvent::Preedit(text), _) => {
                self.preedit[self.focus] = text.clone();
                fx.push(Effect::Preedit { pane: self.focus, text });
            }
            InputEvent::Ime(ImeEvent::Commit(text), _) => {
                self.preedit[self.focus].clear();
                fx.push(Effect::Preedit { pane: self.focus, text: String::new() });
                if !text.is_empty() {
                    fx.push(Effect::SendText { pane: self.focus, text });
                }
            }
            InputEvent::Pointer { kind, button, x, y, mods, .. } => self.pointer(kind, button, x, y, mods, &mut fx),
            InputEvent::Paste(text) => fx.push(Effect::Paste { pane: self.focus, text, confirmed: false }),
            InputEvent::PasteNeedsConfirmation { pane, text, summary } => {
                self.pending_paste = Some((pane, text));
                fx.push(Effect::AskPasteConfirmation { pane, summary });
                fx.push(Effect::Redraw);
            }
            InputEvent::Layout { panes, cell_w, cell_h } => {
                self.rects = panes;
                self.cell = (cell_w.max(1.0), cell_h.max(1.0));
            }
            InputEvent::PaneState { pane, mouse_reporting } => {
                if pane < PANES {
                    self.mouse_reporting[pane] = mouse_reporting;
                }
            }
            InputEvent::WindowFocus(f) => {
                self.window_focused = f;
                fx.push(Effect::Redraw);
            }
        }
        fx
    }

    fn set_focus(&mut self, pane: usize, fx: &mut Vec<Effect>) {
        if pane < PANES && pane != self.focus {
            self.preedit[self.focus].clear();
            self.focus = pane;
            fx.push(Effect::FocusChanged { pane });
            fx.push(Effect::Redraw);
        }
    }

    fn run(&mut self, cmd: Command, fx: &mut Vec<Effect>) {
        match cmd {
            Command::FocusPane(p) => self.set_focus(p, fx),
            Command::FocusNext => self.set_focus((self.focus + 1) % PANES, fx),
            Command::Copy => {
                if let Some(selection) = self.selection.filter(|s| s.pane == self.focus) {
                    fx.push(Effect::CopySelection { selection });
                }
            }
            Command::Paste => fx.push(Effect::ReadClipboard),
            Command::Quit => fx.push(Effect::Quit),
        }
    }

    fn key(&mut self, key: KeyEvent, fx: &mut Vec<Effect>) {
        // Una confirmación de pegado pendiente se queda con el teclado: ⏎ confirma, Esc cancela.
        if let Some((pane, text)) = self.pending_paste.clone() {
            if key.action == Action::Release {
                return;
            }
            match key.code {
                Code::Enter => {
                    self.pending_paste = None;
                    fx.push(Effect::Paste { pane, text, confirmed: true });
                    fx.push(Effect::Redraw);
                }
                Code::Escape => {
                    self.pending_paste = None;
                    fx.push(Effect::Redraw);
                }
                _ => {}
            }
            return;
        }
        let chord_mods = key.mods.minus(Mods::LOCKS);
        let chord = Chord { mods: chord_mods, code: key.code };
        if key.action != Action::Release {
            if let Some(first) = self.pending_sequence.take() {
                for b in &self.keymap.bindings {
                    if let Binding::Sequence(a, second, cmd) = b {
                        if *a == first && *second == chord {
                            let cmd = *cmd;
                            self.run(cmd, fx);
                            return;
                        }
                    }
                }
                // Segunda tecla sin correspondencia: la secuencia se cancela y la tecla se descarta.
                return;
            }
            for b in self.keymap.bindings.clone() {
                match b {
                    Binding::Single(c, cmd) if c == chord => {
                        self.run(cmd, fx);
                        return;
                    }
                    Binding::Sequence(a, _, _) if a == chord => {
                        self.pending_sequence = Some(chord);
                        return;
                    }
                    _ => {}
                }
            }
        }
        // Ninguna combinación con el modificador de acciones llega al PTY, esté o no asignada.
        if self.keymap.action_mods == Mods::SUPER && chord_mods.contains(Mods::SUPER) {
            return;
        }
        if self.selection.is_some_and(|s| s.pane == self.focus) && key.action == Action::Press && !key.code.is_modifier() {
            self.selection = None;
            fx.push(Effect::SelectionChanged);
        }
        fx.push(Effect::SendKey { pane: self.focus, key });
    }

    fn cell_at(&self, pane: usize, x: f32, y: f32) -> CellPos {
        let r = self.rects[pane];
        let col = ((x - r.x) / self.cell.0).floor().max(0.0) as u16;
        let row = ((y - r.y) / self.cell.1).floor().max(0.0) as u16;
        CellPos { row, col }
    }

    fn pointer(&mut self, kind: PointerKind, button: MouseButton, x: f32, y: f32, mods: Mods, fx: &mut Vec<Effect>) {
        let hit = (0..PANES).find(|p| self.rects[*p].contains(x, y));
        if kind == PointerKind::Down {
            // Un clic nuevo nunca continúa un arrastre anterior (p. ej. si se soltó fuera
            // de la ventana y no llegó el evento de soltar).
            self.dragging = false;
            if let Some(p) = hit {
                self.set_focus(p, fx);
            }
        }
        let target = if self.dragging { self.selection.map(|s| s.pane) } else { hit };
        let Some(pane) = target else { return };
        let pos = self.cell_at(pane, x, y);
        // El programa pidió el ratón y no se fuerza la selección con ⇧: el evento es suyo.
        if self.mouse_reporting[pane] && !mods.contains(Mods::SHIFT) {
            let (action, button) = match kind {
                PointerKind::Down => (MouseAction::Press, button),
                PointerKind::Up => (MouseAction::Release, button),
                PointerKind::Move => (MouseAction::Motion, button),
                PointerKind::ScrollUp => (MouseAction::Press, MouseButton::WheelUp),
                PointerKind::ScrollDown => (MouseAction::Press, MouseButton::WheelDown),
            };
            fx.push(Effect::SendMouse { pane, event: MouseEvent { action, button, col: pos.col, row: pos.row, mods } });
            return;
        }
        match kind {
            PointerKind::Down if button == MouseButton::Left => {
                self.selection = Some(Selection { pane, anchor: pos, head: pos });
                self.dragging = true;
                fx.push(Effect::SelectionChanged);
            }
            PointerKind::Move if self.dragging => {
                if let Some(s) = self.selection.as_mut() {
                    s.head = pos;
                    fx.push(Effect::SelectionChanged);
                }
            }
            PointerKind::Up if self.dragging => {
                self.dragging = false;
                if self.selection.is_some_and(|s| s.anchor == s.head) {
                    self.selection = None;
                }
                fx.push(Effect::SelectionChanged);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn core() -> Core {
        let mut c = Core::new(Keymap::default_for(true));
        c.handle(InputEvent::Layout {
            panes: [Rect { x: 0.0, y: 0.0, w: 400.0, h: 300.0 }, Rect { x: 400.0, y: 0.0, w: 400.0, h: 300.0 }],
            cell_w: 8.0,
            cell_h: 16.0,
        });
        c
    }

    fn key(code: Code, mods: Mods) -> InputEvent {
        InputEvent::Key(if code.base_layout_char().is_some() { KeyEvent::us(code, mods) } else { KeyEvent::named(code, mods) }, Source::Synthetic)
    }

    fn sent_to(fx: &[Effect]) -> Vec<usize> {
        fx.iter().filter_map(|e| if let Effect::SendKey { pane, .. } = e { Some(*pane) } else { None }).collect()
    }

    #[test]
    fn las_teclas_van_solo_al_panel_con_el_foco() {
        let mut c = core();
        assert_eq!(sent_to(&c.handle(key(Code::Key('a'), Mods::NONE))), vec![0]);
        c.handle(key(Code::Digit(2), Mods::SUPER));
        assert_eq!(c.focus(), 1);
        assert_eq!(sent_to(&c.handle(key(Code::Key('a'), Mods::NONE))), vec![1]);
    }

    #[test]
    fn ningun_atajo_ni_combinacion_con_cmd_llega_al_pty() {
        let mut c = core();
        for code in [Code::Digit(1), Code::Digit(2), Code::Key('c'), Code::Key('v'), Code::Key('x'), Code::Key('z'), Code::Enter] {
            let fx = c.handle(key(code, Mods::SUPER));
            assert!(sent_to(&fx).is_empty(), "{code:?} llegó al PTY: {fx:?}");
        }
    }

    #[test]
    fn secuencia_cmd_k_f() {
        let mut c = core();
        assert!(sent_to(&c.handle(key(Code::Key('k'), Mods::SUPER))).is_empty());
        let fx = c.handle(key(Code::Key('f'), Mods::NONE));
        assert!(sent_to(&fx).is_empty());
        assert_eq!(c.focus(), 1);
        // Segunda tecla sin correspondencia: se descarta, no llega al PTY.
        c.handle(key(Code::Key('k'), Mods::SUPER));
        assert!(sent_to(&c.handle(key(Code::Key('x'), Mods::NONE))).is_empty());
        assert_eq!(sent_to(&c.handle(key(Code::Key('x'), Mods::NONE))), vec![1]);
    }

    #[test]
    fn opcion_que_escribe_llega_como_texto() {
        let mut c = core();
        let mut ev = KeyEvent::us(Code::Digit(2), Mods::ALT);
        ev.consumed = Mods::ALT;
        ev.text = Some("@".into());
        let fx = c.handle(InputEvent::Key(ev.clone(), Source::Synthetic));
        assert_eq!(fx, vec![Effect::SendKey { pane: 0, key: ev }]);
    }

    #[test]
    fn clic_enfoca_y_selecciona_o_va_al_programa() {
        let mut c = core();
        let down = |x, y| InputEvent::Pointer { kind: PointerKind::Down, button: MouseButton::Left, x, y, mods: Mods::NONE, source: Source::Synthetic };
        let fx = c.handle(down(420.0, 20.0));
        assert_eq!(c.focus(), 1);
        assert!(fx.contains(&Effect::FocusChanged { pane: 1 }));
        assert_eq!(c.selection().unwrap().anchor, CellPos { row: 1, col: 2 });
        c.handle(InputEvent::PaneState { pane: 0, mouse_reporting: true });
        let fx = c.handle(down(17.0, 33.0));
        assert_eq!(c.focus(), 0);
        assert!(fx.iter().any(|e| matches!(e, Effect::SendMouse { pane: 0, event } if event.col == 2 && event.row == 2)), "{fx:?}");
    }

    #[test]
    fn pegado_con_confirmacion() {
        let mut c = core();
        let fx = c.handle(InputEvent::PasteNeedsConfirmation { pane: 0, text: "a\nb".into(), summary: "2 líneas".into() });
        assert!(matches!(fx[0], Effect::AskPasteConfirmation { pane: 0, .. }));
        // Mientras se pregunta, las teclas no llegan al PTY.
        assert!(sent_to(&c.handle(key(Code::Key('x'), Mods::NONE))).is_empty());
        let fx = c.handle(key(Code::Enter, Mods::NONE));
        assert!(fx.contains(&Effect::Paste { pane: 0, text: "a\nb".into(), confirmed: true }));
        c.handle(InputEvent::PasteNeedsConfirmation { pane: 0, text: "x".into(), summary: "s".into() });
        let fx = c.handle(key(Code::Escape, Mods::NONE));
        assert!(!fx.iter().any(|e| matches!(e, Effect::Paste { .. })));
        assert!(c.pending_paste().is_none());
    }

    #[test]
    fn ime_compone_en_el_panel_con_el_foco() {
        let mut c = core();
        c.handle(key(Code::Digit(2), Mods::SUPER));
        let fx = c.handle(InputEvent::Ime(ImeEvent::Preedit("´".into()), Source::Synthetic));
        assert_eq!(fx, vec![Effect::Preedit { pane: 1, text: "´".into() }]);
        let fx = c.handle(InputEvent::Ime(ImeEvent::Commit("á".into()), Source::Synthetic));
        assert!(fx.contains(&Effect::SendText { pane: 1, text: "á".into() }));
        assert_eq!(c.preedit(1), "");
    }
}
