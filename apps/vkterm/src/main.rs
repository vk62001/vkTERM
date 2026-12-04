//! vkTERM 2: terminal diario con pestañas y divisiones que, con `vkterm2 CARPETA`, convierte
//! una pestaña en un IDE como VS Code (explorador, editor, Shell, Claude Code y Codex).
//!
//! Piezas: `vkterm-model` es la única autoridad (pestañas, disposición, foco, atajos);
//! `vkterm-mux` tiene los terminales vivos (PTY + libghostty-vt); esta app dibuja con
//! iced 0.14 y aplica los efectos del modelo.

mod actions;
mod config;
mod editor;
mod explorer;
mod files;
mod focus_area;
mod fuzzy;
mod gutter;
mod ipc;
mod keys;
mod links;
mod lsp;
#[cfg(target_os = "macos")]
mod macos;
mod palette;
mod render;
mod router;
mod scm;
mod scm_view;
mod script;
mod search;
mod session;
mod split;
mod syntax;
mod term_view;
mod theme;
mod ui;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use iced::advanced::input_method;
use iced::futures::channel::mpsc;
use iced::futures::{SinkExt, StreamExt};
use iced::keyboard;
use iced::widget::{Space, button, column, container, mouse_area, row, scrollable, stack, text_editor};
use ui::{text, text_input};
use iced::{Alignment, Border, Color, Element, Font, Length, Padding, Point, Subscription, Task, window};
use vkterm_model::{Command, Cwd, Effect, KeyResult, Keymap, Layout, Model, PaneId, Role, Tab, WinId};
use vkterm_mux::{Mux, TermId, TermSpec};
use vkterm_term::key::{Action, Code, KeyEvent, Mods};
use vkterm_term::mouse::{MouseEvent, MouseTracking};
use vkterm_term::screen::{CursorState, Screen};
use vkterm_term::Scrollbar;

use crate::config::{Settings, State};
use crate::editor::Editor;
use crate::explorer::{Explorer, Git};
use crate::focus_area::FocusArea;
use crate::palette::{Item, Kind, Palette, Pick};
use crate::render::{CellPos, Frame, Selection};
use crate::router::Router;
use crate::split::Split;
use crate::term_view::TermView;
use crate::theme::Theme;

static WAKE: Mutex<Option<mpsc::Sender<()>>> = Mutex::new(None);
static INITIAL_FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();

fn wake() {
    if let Some(tx) = WAKE.lock().unwrap().as_mut() {
        let _ = tx.try_send(());
    }
}

fn waker() -> Arc<dyn Fn() + Send + Sync> {
    Arc::new(wake)
}

/// Lo que se ve en cada panel.
pub enum View {
    Terminal(TermId),
    /// Terminal del IDE sin programa (agente sin lanzar o que terminó).
    Stopped,
    Explorer(Explorer),
    Editor(Editor),
}

/// Resultado del enrutador de teclado.
pub enum Routed {
    Forward,
    Capture(Vec<Message>),
}

#[derive(Debug, Clone)]
pub enum Message {
    Wake,
    Tick,
    Run(Command),
    Focus(PaneId),
    SetRatio(Vec<bool>, f32),
    Clipboard(Option<String>),
    PasteConfirm(bool),
    SelectTab(usize),
    CloseTab(usize),
    ExplorerClick(PaneId, PathBuf),
    ExplorerKey(PaneId, KeyEvent),
    /// ⌘B ⌘J ⌘P en el prompt del modo terminal: la pestaña pasa a ser el IDE de la carpeta.
    IdeHere(PaneId, char),
    EditorAction(PaneId, text_editor::Action),
    EditorTab(PaneId, usize),
    EditorCloseTab(PaneId, usize),
    PaletteQuery(String),
    PaletteMove(i32),
    PaletteAccept,
    PaletteClick(usize),
    PaletteClose,
    Dialog(bool),
    /// Uno de los otros botones del diálogo.
    DialogOther(usize),
    /// ⌘⇧H en «Buscar en los archivos»: reemplazar lo buscado.
    SearchReplace,
    ContextMenu(PaneId, Point),
    /// Clic derecho en el editor.
    EditorMenu(PaneId),
    /// Algo en la otra mitad del editor dividido.
    EditorSplitAction(PaneId, text_editor::Action),
    MenuMove(i32),
    Autosave,
    Start(PaneId),
    CloseRequested(window::Id),
    WindowFocused(window::Id),
    ScriptTick,
    Shot(String, window::Screenshot),
    FindQuery(String),
    FindStep(i32),
    FindClose,
    ExplorerMenu(PaneId, PathBuf),
    MenuPick(actions::MenuAction),
    MenuClose,
    MenuNothing,
    PromptInput(String),
    PromptSubmit,
    PromptClose,
    /// La ventana se abrió (ya existe el menú de la app).
    WindowOpened,
    HoverClose,
    /// ⌘clic en un enlace o una ruta del terminal.
    OpenLink(PaneId, CellPos),
    ScmInput(PaneId, String),
    /// Entrar en el mensaje del commit (o volver a la lista).
    ScmEdit(PaneId, bool),
    ScmSelect(PaneId, usize),
    ScmAct(PaneId, usize, scm_view::Act),
    ScmCommit(PaneId),
}

#[derive(Clone, Debug)]
enum DialogAction {
    CloseDoc(PaneId, usize),
    CloseFolder,
    CloseTab,
    CloseWindow(WinId),
    Quit,
    /// Control de código fuente: marcar como resueltos, descartar, preparar todo y
    /// confirmar, abortar la fusión.
    ScmResolve(PathBuf, Vec<String>),
    ScmDiscard(PathBuf, Vec<scm::Change>),
    ScmCommitAll(PaneId),
    ScmAbort(PathBuf, String),
    /// Buscar, reemplazo y los archivos donde aparece.
    ReplaceInFiles(String, String, Vec<PathBuf>),
    /// ⌥⌘F: reemplazar todas en el archivo, o empezar una a una.
    ReplaceRest(PaneId, String, String, usize),
    ReplaceStart(PaneId, String, String, usize),
    /// Una a una: reemplazar la seleccionada o saltarla (y cuántas quedan por ver).
    ReplaceOne(PaneId, String, String, usize),
    ReplaceSkip(PaneId, String, String, usize),
}

struct Dialog {
    text: String,
    confirm: String,
    action: DialogAction,
    /// Más botones, con su tecla (una letra): «Una a una», «Saltar», «Todas»…
    others: Vec<(String, char, DialogAction)>,
}

/// Barra de búsqueda (⌘F) de un terminal o del editor.
struct FindBar {
    pane: PaneId,
    query: String,
    input: iced::widget::Id,
    /// Terminal: resultado del motor.
    result: RefCell<vkterm_term::Find>,
    /// Editor: coincidencias (línea, columna inicial y final en bytes) y la actual.
    hits: Vec<(usize, usize, usize)>,
    current: Option<usize>,
}

pub struct App {
    pub model: RefCell<Model>,
    pub mux: RefCell<Mux>,
    views: HashMap<PaneId, View>,
    pub theme: Theme,
    settings: Settings,
    state: State,
    pub font: Font,
    pub font_size: f32,
    cell: Cell<Option<(f32, f32)>>,
    pub mods: Cell<Mods>,
    pub window_focused: Cell<bool>,
    pub preedit: RefCell<String>,
    screens: RefCell<HashMap<PaneId, Screen>>,
    selections: RefCell<HashMap<PaneId, Selection>>,
    grids: RefCell<HashMap<PaneId, (u16, u16)>>,
    pending_paste: Option<(PaneId, String)>,
    palette: Option<Palette>,
    dialog: Option<Dialog>,
    find: Option<FindBar>,
    /// Lo último que se buscó con ⌘F (⌘G lo vuelve a buscar con la barra cerrada).
    last_find: String,
    menu: Option<actions::Menu>,
    prompt: Option<actions::Prompt>,
    cursor_pos: Cell<Point>,
    pub window_size: Cell<iced::Size>,
    bg_notices: Arc<Mutex<Vec<String>>>,
    pending_open: Option<PathBuf>,
    notice: Option<(String, Instant)>,
    ipc: ipc::Queue,
    socket: Option<PathBuf>,
    script: Option<script::Script>,
    /// IDE de la sesión anterior cuya carpeta aún no existe.
    pending_ide: Vec<session::PendingIde>,
    /// Lo último que se guardó del estado (para no reescribirlo si no cambió).
    saved_state: String,
    /// «Salir» del menú de macOS ya pasa por la app.
    menu_ready: bool,
    /// Un guion espera una captura (sus pasos se detienen).
    shooting: bool,
    /// Servidores de lenguaje y la versión de cada archivo que ya tienen.
    lsp: lsp::Lsp,
    lsp_revs: HashMap<PathBuf, u64>,
    /// Información del símbolo (⌘K ⌘I) que se muestra sobre el editor.
    hover: Option<(PaneId, String)>,
    /// Las ventanas del sistema y la ventana del modelo que muestra cada una.
    windows: HashMap<window::Id, WinId>,
    /// ⌘K Z: el panel que ocupa toda su pestaña.
    zoomed: Option<PaneId>,
}

/// `Font::with_name` pide un nombre `'static`: uno por familia (la lista de fuentes las va
/// probando al moverse, no hay que perder memoria en cada paso).
fn leak_font(name: &str) -> Font {
    static NAMES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    let n = match names.iter().find(|n| **n == name) {
        Some(n) => *n,
        None => {
            let n: &'static str = Box::leak(name.to_string().into_boxed_str());
            names.push(n);
            n
        }
    };
    Font::with_name(n)
}

fn main() -> iced::Result {
    let args: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with("-psn")).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("vkTERM 2 {}\n\nUso:\n  vkterm2            abre la app\n  vkterm2 CARPETA    abre la carpeta como IDE (desde un panel de vkTERM 2, en esa pestaña)", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("vkTERM 2 {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }
    let folder = args.first().map(|a| {
        let p = PathBuf::from(a);
        let p = if p.is_absolute() { p } else { std::env::current_dir().unwrap_or_default().join(p) };
        p.canonicalize().unwrap_or(p)
    });
    if let Some(f) = &folder {
        if !f.is_dir() {
            eprintln!("vkterm2: {} no es una carpeta", f.display());
            std::process::exit(1);
        }
        let pane = std::env::var("VKTERM2_PANE").ok().and_then(|p| p.parse().ok());
        let sock = std::env::var_os("VKTERM2_SOCKET").map(PathBuf::from).unwrap_or_else(config::socket_path);
        if ipc::send(&sock, &ipc::Request { pane, path: f.clone() }).is_ok() {
            return Ok(());
        }
        if pane.is_some() {
            eprintln!("vkterm2: no se pudo hablar con la app ({})", sock.display());
            std::process::exit(1);
        }
    }
    let _ = INITIAL_FOLDER.set(folder);
    let settings = Settings::load();
    // Un «daemon» de iced: varias ventanas (⌘⇧N), cada una con sus pestañas.
    iced::daemon(App::new, App::update, App::view)
        .title(App::title)
        .subscription(App::subscription)
        .theme(App::iced_theme)
        .default_font(leak_font(&settings.font_family))
        .run()
}

/// Tamaño y posición de la ventana; `VKTERM2_WINDOW=x,y,ancho,alto` la coloca (pruebas).
fn window_settings() -> window::Settings {
    let mut w = window::Settings { size: iced::Size::new(1280.0, 800.0), min_size: Some(iced::Size::new(480.0, 300.0)), exit_on_close_request: false, ..Default::default() };
    if let Some(v) = std::env::var("VKTERM2_WINDOW").ok().map(|s| s.split(',').filter_map(|x| x.trim().parse::<f32>().ok()).collect::<Vec<_>>()) {
        if v.len() == 4 {
            w.position = window::Position::Specific(Point::new(v[0], v[1]));
            w.size = iced::Size::new(v[2], v[3]);
        }
    }
    w
}

impl App {
    fn new() -> (App, Task<Message>) {
        let settings = Settings::load();
        ui::set_font(leak_font(&settings.font_family));
        let state = State::load();
        let theme = Theme::load(&settings.theme);
        let reaper = std::env::current_exe().ok().map(|e| e.with_file_name("vkterm-reaper")).filter(|p| p.exists());
        let mux = Mux::new(reaper.as_deref(), waker());
        let queue: ipc::Queue = Default::default();
        let sock = config::socket_path();
        let socket = ipc::serve(&sock, queue.clone(), waker()).ok().map(|_| sock);
        let mut app = App {
            model: RefCell::new(Model::new(Keymap::default_for(cfg!(target_os = "macos")))),
            mux: RefCell::new(mux),
            views: HashMap::new(),
            font: leak_font(&settings.font_family),
            font_size: settings.font_size,
            theme,
            settings,
            state,
            cell: Cell::new(None),
            mods: Cell::new(Mods::NONE),
            window_focused: Cell::new(true),
            preedit: RefCell::new(String::new()),
            screens: Default::default(),
            selections: Default::default(),
            grids: Default::default(),
            pending_paste: None,
            palette: None,
            dialog: None,
            find: None,
            menu: None,
            last_find: String::new(),
            prompt: None,
            cursor_pos: Cell::new(Point::ORIGIN),
            window_size: Cell::new(iced::Size::new(1280.0, 800.0)),
            bg_notices: Default::default(),
            pending_open: None,
            notice: None,
            ipc: queue,
            socket,
            script: None,
            pending_ide: Vec::new(),
            saved_state: String::new(),
            menu_ready: false,
            shooting: false,
            lsp: lsp::Lsp::new(waker()),
            lsp_revs: HashMap::new(),
            hover: None,
            windows: HashMap::new(),
            zoomed: None,
        };
        app.patch_menu();
        if let Some(path) = std::env::var_os("VKTERM2_SCRIPT") {
            match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| script::parse(&t)) {
                Ok(steps) => app.script = Some(script::Script { steps, next: 0, at: Instant::now() + Duration::from_millis(800) }),
                Err(e) => eprintln!("[guion] {e}"),
            }
        }
        if app.socket.is_none() {
            app.note("Ya hay otro vkTERM 2 abierto: «vkterm2 CARPETA» irá a ese");
        }
        // La primera ventana; la sesión puede abrir más.
        let first = app.open_window(0);
        let restored = app.restore_session();
        let had_session = restored.is_some();
        let mut tasks = match restored {
            Some(t) => vec![first, t],
            None => {
                let fx = app.model.get_mut().start(Cwd::Home);
                vec![first, app.apply(fx)]
            }
        };
        if let Some(Some(folder)) = INITIAL_FOLDER.get() {
            // Sin sesión, la primera pestaña pasa a ser el IDE; con sesión, una nueva.
            let origin = if had_session { None } else { app.model.get_mut().focus() };
            tasks.push(app.open_folder_from(origin, folder));
        }
        (app, Task::batch(tasks))
    }

    fn title(&self, id: window::Id) -> String {
        let m = self.model.borrow();
        match self.windows.get(&id).and_then(|w| m.active_of(*w)).and_then(|i| m.tabs.get(i)) {
            Some(t) => format!("{} — vkTERM", self.tab_title(t)),
            None => "vkTERM".into(),
        }
    }

    fn iced_theme(&self, _window: window::Id) -> iced::Theme {
        self.theme.iced()
    }

    fn subscription(&self) -> Subscription<Message> {
        let wake = Subscription::run(|| {
            iced::stream::channel(16, async |mut out: mpsc::Sender<Message>| {
                let (tx, mut rx) = mpsc::channel::<()>(1);
                *WAKE.lock().unwrap() = Some(tx);
                while rx.next().await.is_some() {
                    let _ = out.send(Message::Wake).await;
                }
            })
        });
        let focus = window::events().filter_map(|(id, e)| matches!(e, window::Event::Focused).then_some(Message::WindowFocused(id)));
        let mut subs = vec![wake, window::open_events().map(|_| Message::WindowOpened), window::close_requests().map(Message::CloseRequested), focus, iced::time::every(Duration::from_secs(3)).map(|_| Message::Tick)];
        if self.settings.autosave {
            subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Message::Autosave));
        }
        if self.script.is_some() && !self.shooting {
            subs.push(iced::time::every(Duration::from_millis(50)).map(|_| Message::ScriptTick));
        }
        Subscription::batch(subs)
    }

    fn patch_menu(&mut self) {
        #[cfg(target_os = "macos")]
        if !self.menu_ready {
            self.menu_ready = macos::quit_through_app();
        }
    }

    /// Guarda los archivos de todos los editores que llevan un segundo sin cambios.
    fn autosave(&mut self) {
        let mut saved = Vec::new();
        let mut errors = Vec::new();
        for v in self.views.values_mut() {
            if let View::Editor(ed) = v {
                for r in ed.autosave(Duration::from_secs(1)) {
                    match r {
                        Ok(p) => saved.push(p),
                        Err(e) => errors.push(e),
                    }
                }
            }
        }
        for p in &saved {
            self.lsp.saved(p);
        }
        if let Some(e) = errors.pop() {
            self.note(e);
        }
    }

    fn note(&mut self, s: impl Into<String>) {
        self.notice = Some((s.into(), Instant::now()));
    }

    // ------------------------------------------------------------------ lo que usan los widgets

    pub fn cell(&self) -> (f32, f32) {
        if let Some(c) = self.cell.get() {
            return c;
        }
        let c = term_view::measure_cell(self.font, self.font_size);
        self.cell.set(Some(c));
        c
    }

    pub fn grid(&self, pane: PaneId) -> (u16, u16) {
        self.grids.borrow().get(&pane).copied().unwrap_or((80, 24))
    }

    pub fn term_of(&self, pane: PaneId) -> Option<TermId> {
        match self.views.get(&pane) {
            Some(View::Terminal(t)) => Some(*t),
            _ => None,
        }
    }

    pub fn resize_pane(&self, pane: PaneId, cols: u16, rows: u16) {
        self.grids.borrow_mut().insert(pane, (cols, rows));
        if let Some(t) = self.term_of(pane) {
            let (cw, ch) = self.cell();
            if let Some(term) = self.mux.borrow_mut().get_mut(t) {
                term.resize(cols, rows, cw.round() as u32, ch.round() as u32);
            }
        }
    }

    pub fn focused_pane(&self) -> Option<PaneId> {
        self.model.borrow().focus()
    }

    pub fn overlay_closed(&self) -> bool {
        self.palette.is_none() && self.dialog.is_none() && self.menu.is_none() && self.prompt.is_none()
    }

    pub fn cursor_of(&self, pane: PaneId) -> Option<CursorState> {
        self.screens.borrow().get(&pane).map(|s| s.cursor)
    }

    fn with_term<R>(&self, pane: PaneId, f: impl FnOnce(&vkterm_mux::Terminal) -> R) -> Option<R> {
        let t = self.term_of(pane)?;
        let mux = self.mux.borrow();
        mux.get(t).map(f)
    }

    pub fn mouse_reporting(&self, pane: PaneId) -> bool {
        self.with_term(pane, |t| t.modes().mouse.tracking != MouseTracking::None).unwrap_or(false)
    }

    pub fn alt_screen(&self, pane: PaneId) -> bool {
        self.with_term(pane, |t| t.modes().alt_screen).unwrap_or(false)
    }

    pub fn send_mouse(&self, pane: PaneId, ev: MouseEvent) {
        self.with_term(pane, |t| {
            let bytes = t.with_engine(|e| e.encode_mouse(&ev));
            t.write(bytes);
        });
    }

    pub fn send_key(&self, pane: PaneId, ev: &KeyEvent) {
        self.with_term(pane, |t| {
            let bytes = t.with_engine(|e| e.encode_key(ev));
            t.write(bytes);
        });
    }

    /// Escribir en un terminal: fuera la selección y la vista vuelve abajo.
    fn on_terminal_input(&self, pane: PaneId) {
        self.selections.borrow_mut().remove(&pane);
        self.with_term(pane, |t| {
            if t.with_engine(|e| e.scrollbar()).is_some_and(|s| !s.at_bottom()) {
                t.with_engine(|e| e.scroll_to_bottom());
                t.touch();
            }
        });
    }

    /// El enlace bajo una celda: el OSC 8 del programa o la URL o ruta escrita ahí.
    pub fn link_at(&self, pane: PaneId, cell: CellPos) -> Option<links::Link> {
        if let Some(uri) = self.with_term(pane, |t| t.with_engine(|e| e.hyperlink_at(cell.row, cell.col))).flatten() {
            return links::classify(&uri, None).or(Some(links::Link::Url(uri)));
        }
        let (line, col) = self.with_screen(pane, |s| {
            let row = cell.row as usize;
            if row >= s.rows as usize {
                return (Vec::new(), 0);
            }
            // Una letra por columna (la cola de un carácter ancho cuenta como parte de él).
            let mut line = Vec::new();
            let mut col = 0;
            for (i, c) in s.cells[row * s.cols as usize..(row + 1) * s.cols as usize].iter().enumerate() {
                if i == cell.col as usize {
                    col = line.len().saturating_sub(usize::from(c.width == 0));
                }
                if c.width == 0 {
                    continue;
                }
                line.push(c.text.chars().next().unwrap_or(' '));
            }
            (line, col)
        })?;
        let token = links::token_at(&line, col)?;
        let cwd = self.with_term(pane, |t| t.cwd()).flatten();
        links::classify(&token, cwd.as_deref())
    }

    /// ⌘V sin texto en el portapapeles: si hay una imagen y el panel es Claude Code o Codex,
    /// se le manda ⌃V para que la adjunte (como en vkTERM 0.6).
    fn paste_image(&mut self) {
        let Some(p) = self.focused_pane() else { return };
        let role = self.model.borrow().role(p);
        let agent = matches!(role, Some(Role::Claude | Role::Codex))
            || self.with_term(p, |t| t.foreground_name()).flatten().is_some_and(|n| matches!(n.as_str(), "claude" | "codex"));
        #[cfg(target_os = "macos")]
        let image = macos::clipboard_only_image();
        #[cfg(not(target_os = "macos"))]
        let image = false;
        if agent && image {
            self.on_terminal_input(p);
            self.with_term(p, |t| t.write(vec![0x16]));
        }
    }

    pub fn with_screen<R>(&self, pane: PaneId, f: impl FnOnce(&Screen) -> R) -> Option<R> {
        self.screens.borrow().get(&pane).map(f)
    }

    pub fn selection(&self, pane: PaneId) -> Option<Selection> {
        self.selections.borrow().get(&pane).copied()
    }

    pub fn set_selection(&self, pane: PaneId, sel: Option<Selection>) {
        match sel {
            Some(s) => self.selections.borrow_mut().insert(pane, s),
            None => self.selections.borrow_mut().remove(&pane),
        };
    }

    pub fn scroll(&self, pane: PaneId, delta: isize) {
        self.with_term(pane, |t| {
            t.with_engine(|e| e.scroll_viewport(delta));
            t.touch();
        });
        self.selections.borrow_mut().remove(&pane);
    }

    /// Instantánea y plan de dibujo de un terminal.
    pub fn frame_of(&self, pane: PaneId, focused: bool) -> Option<(Frame, Option<CursorState>, Option<Scrollbar>)> {
        let t = self.term_of(pane)?;
        let mux = self.mux.borrow();
        let term = mux.get(t)?;
        let mut screens = self.screens.borrow_mut();
        let screen = screens.entry(pane).or_default();
        term.snapshot(screen);
        let scrollbar = term.with_engine(|e| e.scrollbar());
        let at_bottom = scrollbar.is_none_or(|s| s.at_bottom());
        let mut frame = Frame::default();
        let sel = self.selections.borrow().get(&pane).copied();
        render::plan(screen, focused, at_bottom, sel.as_ref(), &self.theme.term, self.theme.selection, &mut frame);
        Some((frame, at_bottom.then_some(screen.cursor), scrollbar))
    }

    pub fn pending_paste_lines(&self, pane: PaneId) -> Option<usize> {
        self.pending_paste.as_ref().filter(|(p, _)| *p == pane).map(|(_, t)| t.lines().count().max(1))
    }

    /// Atenuar los paneles sin foco cuando hay más de uno a la vista.
    pub fn dim_unfocused(&self) -> bool {
        self.theme.dim && self.model.borrow().tab().is_some_and(|t| t.layout().panes().len() > 1)
    }

    pub fn route_key(&self, k: &keyboard::Event) -> Routed {
        // Con un guion en marcha, el teclado real no cuenta (la ventana de prueba puede
        // quedar delante de lo que la persona está usando).
        if self.script.is_some() {
            return Routed::Capture(vec![]);
        }
        let ev = match k {
            keyboard::Event::KeyPressed { key, modified_key, physical_key, modifiers, text, repeat, .. } => {
                keys::key_event(key, modified_key, physical_key, *modifiers, text.as_deref(), if *repeat { Action::Repeat } else { Action::Press })
            }
            keyboard::Event::KeyReleased { key, modified_key, physical_key, modifiers, .. } => keys::key_event(key, modified_key, physical_key, *modifiers, None, Action::Release),
            keyboard::Event::ModifiersChanged(m) => {
                self.mods.set(keys::mods(*m));
                return Routed::Forward;
            }
        };
        self.route_key_event(ev)
    }

    /// La misma ruta para las teclas reales y las del guion.
    pub fn route_key_event(&self, ev: KeyEvent) -> Routed {
        let press = ev.action != Action::Release;
        if let Some(d) = &self.dialog {
            let letter = ev.printable_text().and_then(|t| t.chars().next()).or(ev.unshifted).map(|c| c.to_lowercase().next().unwrap_or(c));
            return Routed::Capture(match ev.code {
                Code::Enter if press => vec![Message::Dialog(true)],
                Code::Escape if press => vec![Message::Dialog(false)],
                _ if press => d.others.iter().position(|o| Some(o.1) == letter).map(|i| vec![Message::DialogOther(i)]).unwrap_or_default(),
                _ => vec![],
            });
        }
        if self.prompt.is_some() {
            if press {
                match ev.code {
                    Code::Escape => return Routed::Capture(vec![Message::PromptClose]),
                    Code::Enter => return Routed::Capture(vec![Message::PromptSubmit]),
                    _ => {}
                }
            }
            return Routed::Forward;
        }
        if let Some(m) = &self.menu {
            return Routed::Capture(match ev.code {
                Code::Escape if press => vec![Message::MenuClose],
                Code::ArrowUp | Code::ArrowDown if press => vec![Message::MenuMove(if ev.code == Code::ArrowUp { -1 } else { 1 })],
                Code::Enter if press => m.sel.and_then(|i| m.items.get(i)).map(|(_, a)| vec![Message::MenuPick(a.clone())]).unwrap_or_default(),
                _ => vec![],
            });
        }
        if self.palette.is_some() {
            if press {
                match ev.code {
                    Code::Escape => return Routed::Capture(vec![Message::PaletteClose]),
                    Code::ArrowUp => return Routed::Capture(vec![Message::PaletteMove(-1)]),
                    Code::ArrowDown => return Routed::Capture(vec![Message::PaletteMove(1)]),
                    // En «Fuente…», ← → cambian el tamaño (como en la 0.6).
                    Code::ArrowLeft | Code::ArrowRight if self.palette.as_ref().is_some_and(|p| p.kind == Kind::Fonts) => {
                        return Routed::Capture(vec![Message::Run(if ev.code == Code::ArrowLeft { Command::FontSmaller } else { Command::FontBigger })]);
                    }
                    Code::Enter => return Routed::Capture(vec![Message::PaletteAccept]),
                    // En «Buscar en los archivos», ⌘⇧H reemplaza lo buscado en todos.
                    Code::Key('h') if ev.mods == Mods::SUPER | Mods::SHIFT && self.palette.as_ref().is_some_and(|p| p.kind == Kind::Search) => {
                        return Routed::Capture(vec![Message::SearchReplace]);
                    }
                    _ => {}
                }
            }
            return Routed::Forward;
        }
        let focus = self.focused_pane();
        // Barra de búsqueda abierta: lo que se escribe es la búsqueda. El panel conserva el
        // foco, así el editor sigue mostrando la coincidencia seleccionada.
        if let Some(f) = self.find.as_ref().filter(|f| Some(f.pane) == focus) {
            if !ev.mods.intersects(Mods::SUPER | Mods::CTRL) {
                if !press || ev.composing {
                    return Routed::Capture(vec![]);
                }
                return Routed::Capture(match ev.code {
                    Code::Enter => vec![Message::FindStep(if ev.mods.contains(Mods::SHIFT) { -1 } else { 1 })],
                    Code::Escape => vec![Message::FindClose],
                    Code::Backspace => {
                        let mut q = f.query.clone();
                        q.pop();
                        vec![Message::FindQuery(q)]
                    }
                    _ => match ev.printable_text() {
                        Some(t) => vec![Message::FindQuery(format!("{}{t}", f.query))],
                        None => vec![],
                    },
                });
            }
        }
        if press && ev.code == Code::Escape && self.hover.as_ref().is_some_and(|(p, _)| Some(*p) == focus) {
            return Routed::Capture(vec![Message::HoverClose]);
        }
        if let Some(r) = focus.and_then(|p| self.scm_route(p, &ev)) {
            return r;
        }
        // Atajos que solo valen en el editor (⌘] y ⌘↑ son otra cosa fuera de él).
        if press && matches!(focus.and_then(|p| self.views.get(&p)), Some(View::Editor(_))) && !self.model.borrow().pending_sequence() {
            if let Some(cmd) = editor_shortcut(&ev) {
                return Routed::Capture(vec![Message::Run(cmd)]);
            }
            let several = match focus.and_then(|p| self.views.get(&p)) {
                Some(View::Editor(ed)) => ed.doc().is_some_and(|d| !d.extra.is_empty()),
                _ => false,
            };
            if several && ev.code == Code::Escape && ev.mods.minus(Mods::LOCKS).is_empty() {
                return Routed::Capture(vec![Message::Run(Command::EditorSingleCursor)]);
            }
            // ⌘X: lo hace vkTERM (con varios cursores, el de iced solo cortaría uno).
            let x = ev.mods.minus(Mods::LOCKS) == Mods::SUPER && ev.unshifted.or(ev.code.base_layout_char()) == Some('x');
            if x {
                return Routed::Capture(vec![Message::Run(Command::EditorCutLine)]);
            }
        }
        if let Some((p, _)) = &self.pending_paste {
            if Some(*p) == focus {
                return Routed::Capture(match ev.code {
                    Code::Enter if press => vec![Message::PasteConfirm(true)],
                    Code::Escape if press => vec![Message::PasteConfirm(false)],
                    _ => vec![],
                });
            }
        }
        // ⌘B ⌘J ⌘P en el prompt de un terminal (modo terminal): el IDE de su carpeta, como en la 0.6.
        if press && ev.mods.minus(Mods::LOCKS) == Mods::SUPER && !self.model.borrow().pending_sequence() && self.model.borrow().tab().is_some_and(|t| t.ide().is_none()) {
            let c = ev.unshifted.or(ev.code.base_layout_char());
            if let (Some(c @ ('b' | 'j' | 'p')), Some(p)) = (c, focus) {
                let idle = matches!(self.views.get(&p), Some(View::Terminal(_))) && self.with_term(p, |t| !t.has_foreground_program()).unwrap_or(false);
                if idle {
                    return Routed::Capture(vec![Message::IdeHere(p, c)]);
                }
            }
        }
        let result = self.model.borrow_mut().key(&ev);
        let view = focus.and_then(|p| self.views.get(&p));
        match result {
            KeyResult::Run(cmd) => Routed::Capture(vec![Message::Run(cmd)]),
            KeyResult::Swallow => Routed::Capture(vec![]),
            KeyResult::Unbound => {
                if matches!(view, Some(View::Editor(_))) {
                    Routed::Forward
                } else {
                    Routed::Capture(vec![])
                }
            }
            KeyResult::Pass => match (focus, view) {
                // Una tecla muerta no llega al programa: el IME confirma el carácter compuesto.
                (Some(_), Some(View::Terminal(_))) if ev.composing => Routed::Capture(vec![]),
                (Some(p), Some(View::Terminal(_))) => {
                    if press && !ev.code.is_modifier() {
                        self.on_terminal_input(p);
                    }
                    self.send_key(p, &ev);
                    Routed::Capture(vec![])
                }
                (Some(p), Some(View::Explorer(_))) => Routed::Capture(if press { vec![Message::ExplorerKey(p, ev.clone())] } else { vec![] }),
                (_, Some(View::Editor(_))) => Routed::Forward,
                _ => Routed::Capture(vec![]),
            },
        }
    }

    pub fn route_ime(&self, e: &input_method::Event) -> Routed {
        if self.script.is_some() {
            return Routed::Capture(vec![]);
        }
        let Some(p) = self.focused_pane() else { return Routed::Forward };
        if let Some(f) = self.find.as_ref().filter(|f| f.pane == p) {
            return Routed::Capture(match e {
                input_method::Event::Commit(t) if !t.is_empty() => vec![Message::FindQuery(format!("{}{t}", f.query))],
                _ => vec![],
            });
        }
        if !self.overlay_closed() || !matches!(self.views.get(&p), Some(View::Terminal(_))) {
            return Routed::Forward;
        }
        match e {
            input_method::Event::Preedit(t, _) => {
                *self.preedit.borrow_mut() = t.clone();
                Routed::Capture(vec![])
            }
            input_method::Event::Commit(t) => {
                self.preedit.borrow_mut().clear();
                if !t.is_empty() {
                    self.on_terminal_input(p);
                    self.with_term(p, |term| term.write(t.as_bytes().to_vec()));
                }
                Routed::Capture(vec![])
            }
            _ => Routed::Forward,
        }
    }

    // ------------------------------------------------------------------ actualización

    fn update(&mut self, msg: Message) -> Task<Message> {
        let task = self.update_inner(msg);
        self.lsp_sync();
        // La otra mitad de un editor dividido sigue a su archivo.
        for v in self.views.values_mut() {
            if let View::Editor(ed) = v {
                ed.sync_split();
            }
        }
        task
    }

    fn update_inner(&mut self, msg: Message) -> Task<Message> {
        // Lo antes posible: un ⌘Q justo al abrir la app iba a cerrarla sin preguntar.
        self.patch_menu();
        match msg {
            Message::Wake => self.on_wake(),
            Message::Tick => {
                for v in self.views.values_mut() {
                    if let View::Explorer(e) = v {
                        e.refresh();
                        e.refresh_git(waker());
                    }
                }
                if self.notice.as_ref().is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(6)) {
                    self.notice = None;
                }
                self.patch_menu();
                self.scm_refresh_all();
                let task = self.open_pending_ides();
                self.save_session();
                task
            }
            Message::Run(cmd) => self.run(cmd),
            Message::Focus(p) => {
                let fx = self.model.get_mut().focus_pane(p);
                self.apply(fx)
            }
            Message::SetRatio(path, r) => {
                self.model.get_mut().set_ratio(&path, r);
                Task::none()
            }
            Message::Clipboard(Some(t)) => self.paste(t),
            Message::Clipboard(None) => {
                self.paste_image();
                Task::none()
            }
            Message::OpenLink(p, cell) => match self.link_at(p, cell) {
                Some(links::Link::Url(u)) => {
                    links::open_outside(&u);
                    Task::none()
                }
                Some(links::Link::Path(path, line)) => {
                    let ide = self.model.borrow().tab().is_some_and(|t| t.ide().is_some());
                    if ide && path.is_file() {
                        self.open_file_at(&path, line.unwrap_or(1))
                    } else {
                        links::open_outside(&path.to_string_lossy());
                        Task::none()
                    }
                }
                None => Task::none(),
            },
            Message::PasteConfirm(yes) => {
                if let Some((p, t)) = self.pending_paste.take() {
                    if yes {
                        self.paste_into(p, &t, true);
                    }
                }
                Task::none()
            }
            Message::SelectTab(i) => {
                let fx = self.model.get_mut().select_tab(i);
                self.apply(fx)
            }
            Message::CloseTab(i) => {
                self.model.get_mut().set_active(i);
                self.request_close_tab()
            }
            Message::ExplorerClick(p, path) => {
                let fx = self.model.get_mut().focus_pane(p);
                let mut open = None;
                if let Some(View::Explorer(e)) = self.views.get_mut(&p) {
                    e.selected = Some(path.clone());
                    if path.is_dir() {
                        e.toggle(&path);
                    } else {
                        open = Some(path);
                    }
                }
                match open {
                    Some(f) => self.open_file(&f),
                    None => self.apply(fx),
                }
            }
            Message::ExplorerKey(p, ev) => {
                let outcome = match self.views.get_mut(&p) {
                    Some(View::Explorer(e)) => e.key(&ev),
                    _ => explorer::KeyOutcome::Nothing,
                };
                match outcome {
                    explorer::KeyOutcome::Open(f) => self.open_file(&f),
                    explorer::KeyOutcome::Peek(f) => {
                        let task = self.open_file(&f);
                        let fx = self.model.get_mut().focus_pane(p);
                        Task::batch([task, self.apply(fx)])
                    }
                    explorer::KeyOutcome::Menu(path) => self.explorer_menu_keyboard(p, path),
                    explorer::KeyOutcome::Nothing => Task::none(),
                }
            }
            Message::IdeHere(p, c) => {
                let Some(cwd) = self.with_term(p, |t| t.cwd()).flatten() else { return Task::none() };
                let task = self.open_folder_from(Some(p), &cwd);
                let then = match c {
                    'j' => self.run(Command::FocusZone(5)),
                    'p' => self.run(Command::QuickOpen),
                    _ => Task::none(),
                };
                Task::batch([task, then])
            }
            Message::EditorAction(p, a) => {
                if self.hover.as_ref().is_some_and(|(hp, _)| *hp == p) && !matches!(a, text_editor::Action::Scroll { .. }) {
                    self.hover = None;
                }
                let focus = if self.focused_pane() != Some(p) { self.model.get_mut().focus_pane(p) } else { Vec::new() };
                if let Some(View::Editor(ed)) = self.views.get_mut(&p) {
                    ed.perform(a);
                }
                self.apply(focus)
            }
            Message::ScmInput(p, t) => {
                if let Some(View::Explorer(e)) = self.views.get_mut(&p) {
                    e.scm.message = t;
                    e.scm.editing = true;
                }
                Task::none()
            }
            Message::ScmEdit(p, on) => self.scm_edit(p, on),
            Message::ScmSelect(p, i) => self.scm_select(p, i),
            Message::ScmAct(p, i, a) => self.scm_act(p, i, a),
            Message::ScmCommit(p) => self.scm_commit(p),
            Message::HoverClose => {
                self.hover = None;
                Task::none()
            }
            Message::EditorTab(p, i) => {
                if let Some(View::Editor(ed)) = self.views.get_mut(&p) {
                    ed.active = i.min(ed.docs.len().saturating_sub(1));
                }
                let fx = self.model.get_mut().focus_pane(p);
                self.apply(fx)
            }
            Message::EditorCloseTab(p, i) => self.request_close_doc(p, i),
            Message::PaletteQuery(q) => {
                if self.palette.as_ref().is_some_and(|p| actions::is_live_search(p.kind)) {
                    let items = self.search_items(&q);
                    if let Some(pal) = self.palette.as_mut() {
                        pal.items = items;
                    }
                }
                if let Some(pal) = self.palette.as_mut() {
                    pal.set_query(q);
                }
                self.preview_theme();
                self.preview_font();
                Task::none()
            }
            Message::PaletteMove(d) => {
                if let Some(pal) = self.palette.as_mut() {
                    pal.move_by(d);
                }
                self.preview_theme();
                self.preview_font();
                Task::none()
            }
            Message::PaletteClick(i) => {
                if let Some(pal) = self.palette.as_mut() {
                    pal.selected = i;
                }
                self.accept_palette()
            }
            Message::PaletteAccept => self.accept_palette(),
            Message::PaletteClose => {
                if let Some(p) = self.palette.take() {
                    if let Some(id) = p.revert_theme {
                        self.set_theme(&id, false);
                    }
                    if let Some(f) = p.revert_font {
                        self.set_font(&f, false);
                    }
                }
                self.refocus()
            }
            Message::SearchReplace => {
                let Some(p) = self.palette.take() else { return Task::none() };
                if p.query.is_empty() {
                    return self.replace_in_files_prompt();
                }
                self.replace_in_files_with(p.query)
            }
            Message::DialogOther(i) => {
                let Some(mut d) = self.dialog.take() else { return Task::none() };
                if i >= d.others.len() {
                    return Task::none();
                }
                d.action = d.others.swap_remove(i).2;
                self.dialog = Some(d);
                self.update(Message::Dialog(true))
            }
            Message::Dialog(yes) => {
                let Some(d) = self.dialog.take() else { return Task::none() };
                if !yes {
                    return Task::none();
                }
                match d.action {
                    DialogAction::CloseDoc(p, i) => {
                        if let Some(View::Editor(ed)) = self.views.get_mut(&p) {
                            ed.close(i);
                        }
                        Task::none()
                    }
                    DialogAction::CloseFolder => {
                        self.remember_folder();
                        let fx = self.model.get_mut().run(Command::CloseFolder);
                        self.apply(fx)
                    }
                    DialogAction::CloseTab => {
                        let fx = self.model.get_mut().run(Command::CloseTab);
                        self.apply(fx)
                    }
                    DialogAction::Quit => self.quit(),
                    DialogAction::ReplaceInFiles(find, with, files) => {
                        self.replace_in_files(&find, &with, &files);
                        self.refocus()
                    }
                    DialogAction::ReplaceRest(p, find, with, left) => self.replace_rest(p, &find, &with, left),
                    DialogAction::ReplaceStart(p, find, with, left) => self.replace_step(p, find, with, left, None),
                    DialogAction::ReplaceOne(p, find, with, left) => self.replace_step(p, find, with, left, Some(true)),
                    DialogAction::ReplaceSkip(p, find, with, left) => self.replace_step(p, find, with, left, Some(false)),
                    DialogAction::CloseWindow(w) => {
                        let fx = self.model.get_mut().close_window(w);
                        self.apply(fx)
                    }
                    a => {
                        self.scm_dialog(a);
                        Task::none()
                    }
                }
            }
            Message::EditorSplitAction(p, a) => {
                let focus = if self.focused_pane() != Some(p) { self.model.get_mut().focus_pane(p) } else { Vec::new() };
                let mut task = Task::none();
                if let Some(View::Editor(ed)) = self.views.get_mut(&p) {
                    match a {
                        text_editor::Action::Scroll { .. } => {
                            if let Some(s) = ed.split.as_mut() {
                                s.content.perform(a);
                            }
                        }
                        a => {
                            ed.focus_split();
                            ed.perform(a);
                            task = iced::widget::operation::focus(ed.id.clone());
                        }
                    }
                }
                self.hover = None;
                Task::batch([self.apply(focus), task])
            }
            Message::Autosave => {
                self.autosave();
                Task::none()
            }
            Message::EditorMenu(p) => {
                let fx = self.model.get_mut().focus_pane(p);
                let at = self.cursor_pos.get();
                let mut focus = Task::none();
                if let Some(View::Editor(ed)) = self.views.get_mut(&p) {
                    focus = iced::widget::operation::focus(ed.id.clone());
                    // Sin selección, el cursor va antes al sitio del clic (como en la 0.6).
                    let empty = ed.selected_text().is_none();
                    if empty {
                        let o = ed.origin.get();
                        ed.perform(text_editor::Action::Click(Point::new(at.x - o.x, at.y - o.y)));
                    }
                }
                self.open_editor_menu(at);
                Task::batch([self.apply(fx), focus])
            }
            Message::ContextMenu(p, at) => {
                let fx = self.model.get_mut().focus_pane(p);
                self.open_terminal_menu(at);
                self.apply(fx)
            }
            Message::Start(p) => {
                let mut fx = self.model.get_mut().focus_pane(p);
                fx.extend(self.model.get_mut().run(Command::StartProgram));
                self.apply(fx)
            }
            Message::CloseRequested(id) => {
                let Some(&w) = self.windows.get(&id) else { return window::close(id) };
                if self.model.borrow().windows().len() <= 1 {
                    return self.request_quit();
                }
                let m = self.model.borrow();
                let panes: Vec<PaneId> = m.tabs_of(w).iter().flat_map(|&i| m.tabs[i].all_panes()).collect();
                drop(m);
                let text = if self.panes_busy(&panes) { "Hay programas en marcha o archivos sin guardar en esta ventana. ¿Cerrarla igualmente?" } else { "¿Cerrar esta ventana y sus pestañas?" };
                self.dialog = Some(Dialog { others: Vec::new(), text: text.into(), confirm: "Cerrar la ventana".into(), action: DialogAction::CloseWindow(w) });
                let fx = self.model.get_mut().set_window(w);
                self.apply(fx)
            }
            Message::WindowFocused(id) => match self.windows.get(&id) {
                Some(&w) => {
                    let fx = self.model.get_mut().set_window(w);
                    self.apply(fx)
                }
                None => Task::none(),
            },
            Message::ScriptTick => self.script_tick(),
            Message::FindQuery(q) => {
                if let Some(f) = self.find.as_mut() {
                    f.query = q;
                }
                self.find_update(0)
            }
            Message::FindStep(d) => self.find_update(d),
            Message::ExplorerMenu(p, path) => {
                let fx = self.model.get_mut().focus_pane(p);
                if let Some(View::Explorer(e)) = self.views.get_mut(&p) {
                    e.selected = Some(path.clone());
                }
                self.open_explorer_menu(path);
                self.apply(fx)
            }
            Message::MenuPick(a) => self.menu_pick(a),
            Message::MenuMove(d) => {
                if let Some(m) = self.menu.as_mut() {
                    let n = m.items.len() as i32;
                    m.sel = Some(match m.sel {
                        None if d > 0 => 0,
                        None => (n - 1) as usize,
                        Some(i) => (i as i32 + d).rem_euclid(n) as usize,
                    });
                }
                Task::none()
            }
            Message::MenuClose => {
                self.menu = None;
                Task::none()
            }
            Message::MenuNothing | Message::WindowOpened => Task::none(),
            Message::PromptInput(v) => {
                if let Some(p) = self.prompt.as_mut() {
                    p.value = v;
                }
                Task::none()
            }
            Message::PromptSubmit => self.prompt_submit(),
            Message::PromptClose => {
                self.prompt = None;
                self.refocus()
            }
            Message::FindClose => {
                if let Some(f) = self.find.take() {
                    if !f.query.is_empty() {
                        self.last_find = f.query.clone();
                    }
                    self.with_term(f.pane, |t| {
                        t.with_engine(|e| e.find_clear());
                        t.touch();
                    });
                }
                self.refocus()
            }
            Message::Shot(path, shot) => {
                self.shooting = false;
                match script::save_png(&path, &shot.rgba, shot.size.width, shot.size.height) {
                    Ok(()) => eprintln!("[guion] captura {path} ({}x{})", shot.size.width, shot.size.height),
                    Err(e) => eprintln!("[guion] captura {path}: {e}"),
                }
                Task::none()
            }
        }
    }

    fn script_tick(&mut self) -> Task<Message> {
        let Some(s) = self.script.as_mut() else { return Task::none() };
        if Instant::now() < s.at {
            return Task::none();
        }
        let Some(step) = s.steps.get(s.next).cloned() else {
            self.script = None;
            return Task::none();
        };
        s.next += 1;
        eprintln!("[guion] {step:?}");
        match step {
            script::Step::Wait(ms) => {
                s.at = Instant::now() + Duration::from_millis(ms);
                Task::none()
            }
            script::Step::Key(ev) => match self.route_key_event(ev.clone()) {
                Routed::Capture(msgs) => Task::batch(msgs.into_iter().map(|m| self.update(m)).collect::<Vec<_>>()),
                Routed::Forward => self.script_forward(&ev),
            },
            script::Step::Type(t) => self.script_type(&t),
            script::Step::Run(c) => self.run(c),
            script::Step::Open(f) => {
                let origin = self.focused_pane();
                self.open_folder_from(origin, &f)
            }
            script::Step::File(f) => self.open_file(&f),
            script::Step::Theme(id) => {
                self.set_theme(&id, false);
                Task::none()
            }
            // iced cambia el editor interno en cada recolocación: una captura tomada entre
            // una recolocación y el dibujo siguiente sale sin el texto del editor. Se captura
            // tras un rato sin mensajes del guion, cuando ya se ha dibujado todo.
            script::Step::Shot(path) => {
                self.shooting = true;
                // La ventana activa.
                let w = self.model.get_mut().window;
                let target = self.window_id(w);
                Task::future(tokio::time::sleep(Duration::from_millis(250)))
                    .then(move |_| match target {
                        Some(id) => window::screenshot(id),
                        None => window::latest().and_then(window::screenshot),
                    })
                    .map(move |shot| Message::Shot(path.clone(), shot))
            }
            script::Step::ExplorerMenu(path) => {
                // Sin ratón real, el menú sale donde estaría el puntero sobre el explorador.
                self.cursor_pos.set(Point::new(60.0, 70.0));
                let p = self.model.borrow().tab().and_then(|t| t.ide()).map(|i| i.explorer);
                match p {
                    Some(p) => self.update(Message::ExplorerMenu(p, path)),
                    None => Task::none(),
                }
            }
            script::Step::SplitClick(x, y) => match self.ide_editor_pane() {
                Some(p) => self.update(Message::EditorSplitAction(p, text_editor::Action::Click(Point::new(x, y)))),
                None => Task::none(),
            },
            script::Step::EditorMenu(x, y) => {
                self.cursor_pos.set(Point::new(x, y));
                match self.ide_editor_pane() {
                    Some(p) => self.update(Message::EditorMenu(p)),
                    None => Task::none(),
                }
            }
            script::Step::MenuPick(n) => match self.menu.as_ref().and_then(|m| m.items.get(n)).map(|(_, a)| a.clone()) {
                Some(a) => self.update(Message::MenuPick(a)),
                None => Task::none(),
            },
            script::Step::Link(row, col) => match self.focused_pane() {
                Some(p) if self.link_at(p, CellPos { row, col }).is_some() => self.update(Message::OpenLink(p, CellPos { row, col })),
                _ => {
                    eprintln!("[guion] no hay enlace en {row},{col}");
                    Task::none()
                }
            },
            script::Step::Quit => self.quit(),
            script::Step::MenuQuit => {
                #[cfg(target_os = "macos")]
                macos::choose_quit();
                Task::none()
            }
        }
    }

    /// Lo que haría un widget con la tecla que el enrutador le pasa (editor o paleta).
    fn script_forward(&mut self, ev: &KeyEvent) -> Task<Message> {
        use text_editor::{Action as A, Edit, Motion};
        if self.palette.is_some() {
            return Task::none();
        }
        let p = self.focused_pane();
        if let Some(View::Editor(ed)) = p.and_then(|p| self.views.get_mut(&p)) {
            let action = match (ev.code, ev.mods.contains(Mods::SUPER)) {
                (Code::Enter, _) => Some(A::Edit(Edit::Enter)),
                (Code::Backspace, _) => Some(A::Edit(Edit::Backspace)),
                (Code::ArrowLeft, true) => Some(A::Move(Motion::Home)),
                (Code::ArrowRight, true) => Some(A::Move(Motion::End)),
                (Code::ArrowUp, true) => Some(A::Move(Motion::DocumentStart)),
                (Code::ArrowDown, true) => Some(A::Move(Motion::DocumentEnd)),
                (Code::PageUp, _) => Some(A::Move(Motion::PageUp)),
                (Code::PageDown, _) => Some(A::Move(Motion::PageDown)),
                (Code::ArrowUp, _) => Some(A::Move(Motion::Up)),
                (Code::ArrowDown, _) => Some(A::Move(Motion::Down)),
                (Code::ArrowLeft, _) => Some(A::Move(Motion::Left)),
                (Code::ArrowRight, _) => Some(A::Move(Motion::Right)),
                _ => ev.text.as_ref().and_then(|t| t.chars().next()).map(|c| A::Edit(Edit::Insert(c))),
            };
            if let Some(a) = action {
                ed.perform(a);
            }
        }
        Task::none()
    }

    fn script_type(&mut self, t: &str) -> Task<Message> {
        if let Some(p) = self.prompt.as_mut() {
            p.value.push_str(t);
            return Task::none();
        }
        if let Some(pal) = self.palette.as_mut() {
            let q = format!("{}{t}", pal.query);
            return self.update(Message::PaletteQuery(q));
        }
        if let Some(f) = self.find.as_ref().filter(|f| Some(f.pane) == self.focused_pane()) {
            let q = format!("{}{t}", f.query);
            return self.update(Message::FindQuery(q));
        }
        let Some(p) = self.focused_pane() else { return Task::none() };
        match self.views.get_mut(&p) {
            Some(View::Explorer(e)) if e.scm.editing => e.scm.message.push_str(t),
            Some(View::Editor(ed)) => {
                for c in t.chars() {
                    ed.perform(text_editor::Action::Edit(if c == '\n' { text_editor::Edit::Enter } else { text_editor::Edit::Insert(c) }));
                }
            }
            Some(View::Terminal(_)) => {
                self.on_terminal_input(p);
                let bytes = t.replace('\n', "\r").into_bytes();
                self.with_term(p, |term| term.write(bytes));
            }
            _ => {}
        }
        Task::none()
    }

    /// Lo que los programas copiaron con OSC 52 (si se permite en los ajustes).
    fn clipboard_writes(&mut self) -> Task<Message> {
        let mut last = None;
        let panes: Vec<PaneId> = self.views.iter().filter(|(_, v)| matches!(v, View::Terminal(_))).map(|(p, _)| *p).collect();
        for p in panes {
            if let Some(w) = self.with_term(p, |t| t.with_engine(|e| e.take_clipboard_writes())) {
                if let Some(t) = w.into_iter().last() {
                    last = Some(t);
                }
            }
        }
        let Some(text) = last else { return Task::none() };
        if !self.settings.clipboard_write {
            self.note("Un programa intentó copiar al portapapeles (desactivado en los ajustes: clipboard_write)");
            return Task::none();
        }
        let n = text.chars().count();
        self.note(format!("Copiado al portapapeles desde el terminal ({n} caracteres)"));
        iced::clipboard::write(text)
    }

    fn on_wake(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        #[cfg(target_os = "macos")]
        if macos::QUIT_REQUESTED.swap(false, std::sync::atomic::Ordering::SeqCst) {
            tasks.push(self.request_quit());
        }
        let requests: Vec<ipc::Request> = std::mem::take(&mut *self.ipc.lock().unwrap());
        for r in requests {
            tasks.push(self.open_folder_from(r.pane, &r.path));
        }
        let exited: Vec<TermId> = self.mux.get_mut().exited();
        for t in exited {
            if let Some(p) = self.views.iter().find(|(_, v)| matches!(v, View::Terminal(x) if *x == t)).map(|(p, _)| *p) {
                let fx = self.model.get_mut().exited(p);
                tasks.push(self.apply(fx));
            } else {
                self.mux.get_mut().close(t);
            }
        }
        for v in self.views.values_mut() {
            if let View::Explorer(e) = v {
                e.take_git();
            }
        }
        tasks.push(self.lsp_events());
        self.scm_take_all();
        tasks.push(self.clipboard_writes());
        let notices: Vec<String> = std::mem::take(&mut *self.bg_notices.lock().unwrap());
        if !notices.is_empty() {
            for n in notices {
                self.note(n);
            }
            self.refresh_explorers();
        }
        Task::batch(tasks)
    }

    fn run(&mut self, cmd: Command) -> Task<Message> {
        match cmd {
            Command::CloseFolder if self.folder_needs_confirmation() => {
                self.dialog = Some(Dialog {
                    others: Vec::new(),
                    text: "Hay archivos sin guardar o programas en marcha en este IDE. ¿Cerrar la carpeta igualmente?".into(),
                    confirm: "Cerrar la carpeta".into(),
                    action: DialogAction::CloseFolder,
                });
                Task::none()
            }
            Command::CloseTab => self.request_close_tab(),
            Command::Quit => self.request_quit(),
            Command::CloseFolder => {
                self.remember_folder();
                let fx = self.model.get_mut().run(Command::CloseFolder);
                self.apply(fx)
            }
            Command::GitChanges
            | Command::GitStageAll
            | Command::GitCommit
            | Command::GitPush
            | Command::GitPull
            | Command::GitUnstageAll
            | Command::GitSync
            | Command::GitFetch
            | Command::GitCompareBranch
            | Command::GitAbortMerge
            | Command::GitRefresh
            | Command::GitFileHistory
            | Command::GitBlame
            | Command::GitInit
            | Command::ShowExplorer => self.git_command(cmd),
            Command::SearchFiles => {
                if self.ide_folder().is_none() {
                    self.note("⌘⇧F busca en la carpeta abierta: abre una con «vkterm2 CARPETA»");
                    return Task::none();
                }
                self.open_palette(Kind::Search, Vec::new())
            }
            cmd => {
                let fx = self.model.get_mut().run(cmd);
                self.apply(fx)
            }
        }
    }

    /// Hay que preguntar antes de cerrar estos paneles.
    fn panes_busy(&self, panes: &[PaneId]) -> bool {
        let mux = self.mux.borrow();
        panes.iter().any(|p| match self.views.get(p) {
            Some(View::Terminal(t)) => mux.get(*t).is_some_and(|t| t.has_foreground_program()),
            Some(View::Editor(e)) => e.any_dirty(),
            _ => false,
        })
    }

    fn folder_needs_confirmation(&self) -> bool {
        let m = self.model.borrow();
        let Some(ide) = m.tab().and_then(|t| t.ide()) else { return false };
        self.panes_busy(&[ide.editor, ide.shell, ide.claude, ide.codex])
    }

    fn request_close_tab(&mut self) -> Task<Message> {
        let panes = self.model.borrow().tab().map(|t| t.all_panes()).unwrap_or_default();
        if self.panes_busy(&panes) {
            self.dialog = Some(Dialog { others: Vec::new(), text: "Esta pestaña tiene programas en marcha o archivos sin guardar. ¿Cerrarla igualmente?".into(), confirm: "Cerrar la pestaña".into(), action: DialogAction::CloseTab });
            return Task::none();
        }
        let fx = self.model.get_mut().run(Command::CloseTab);
        self.apply(fx)
    }

    /// ⌘Q, «Salir» del menú y el botón de cerrar: siempre se pregunta.
    fn request_quit(&mut self) -> Task<Message> {
        let panes: Vec<PaneId> = self.views.keys().copied().collect();
        let text = if self.panes_busy(&panes) {
            "Hay programas en marcha o archivos sin guardar. ¿Salir de vkTERM igualmente?"
        } else {
            "¿Salir de vkTERM? Tus pestañas se reabrirán la próxima vez."
        };
        self.dialog = Some(Dialog { others: Vec::new(), text: text.into(), confirm: "Salir".into(), action: DialogAction::Quit });
        Task::none()
    }

    fn quit(&mut self) -> Task<Message> {
        self.save_session();
        let mux = std::mem::replace(self.mux.get_mut(), Mux::new(None, waker()));
        mux.shutdown();
        if let Some(s) = &self.socket {
            let _ = std::fs::remove_file(s);
        }
        iced::exit()
    }

    fn request_close_doc(&mut self, pane: PaneId, i: usize) -> Task<Message> {
        if let Some(View::Editor(ed)) = self.views.get_mut(&pane) {
            match ed.docs.get(i) {
                Some(d) if d.dirty => {
                    self.dialog = Some(Dialog { others: Vec::new(), text: format!("{} tiene cambios sin guardar. ¿Cerrarlo y perderlos?", d.name()), confirm: "Cerrar sin guardar".into(), action: DialogAction::CloseDoc(pane, i) });
                }
                Some(_) => ed.close(i),
                None => {}
            }
        }
        Task::none()
    }

    fn spawn_spec(&self, pane: PaneId, role: Role, cwd: Cwd) -> TermSpec {
        let cwd = match cwd {
            Cwd::Home => None,
            Cwd::SameAs(p) => self.with_term(p, |t| t.cwd()).flatten(),
            Cwd::Folder(f) => Some(f),
        };
        let (cols, rows) = self.grids.borrow().get(&pane).copied().or_else(|| self.focused_pane().and_then(|p| self.grids.borrow().get(&p).copied())).unwrap_or((100, 30));
        let mut env = vec![("VKTERM2_PANE".to_string(), pane.to_string())];
        if let Some(s) = &self.socket {
            env.push(("VKTERM2_SOCKET".into(), s.display().to_string()));
        }
        if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
            let path = std::env::var("PATH").unwrap_or_default();
            env.push(("PATH".into(), format!("{}:{path}", dir.display())));
        }
        TermSpec { command: role.command().map(|c| vec![c.to_string()]), cwd, env, cols, rows, colors: self.theme.term, scrollback: self.settings.scrollback_lines }
    }

    fn apply(&mut self, fx: Vec<Effect>) -> Task<Message> {
        let mut tasks = Vec::new();
        let window_before = self.model.get_mut().window;
        for e in fx {
            match e {
                Effect::OpenWindow(w) => tasks.push(self.open_window(w)),
                Effect::CloseWindow(w) => {
                    if let Some(id) = self.window_id(w) {
                        self.windows.remove(&id);
                        tasks.push(window::close(id));
                    }
                }
                Effect::Spawn { pane, role, cwd } => {
                    let spec = self.spawn_spec(pane, role, cwd);
                    match self.mux.get_mut().spawn(&spec) {
                        Ok(t) => {
                            self.views.insert(pane, View::Terminal(t));
                        }
                        Err(err) => {
                            self.note(format!("No se pudo lanzar {}: {err}", role.command().unwrap_or("la shell")));
                            self.views.insert(pane, View::Stopped);
                            let more = self.model.get_mut().exited(pane);
                            tasks.push(self.apply(more));
                        }
                    }
                }
                Effect::Close { pane } => {
                    if let Some(View::Terminal(t)) = self.views.get(&pane) {
                        self.mux.get_mut().close(*t);
                    }
                    self.screens.get_mut().remove(&pane);
                    self.selections.get_mut().remove(&pane);
                    if self.model.get_mut().role(pane).is_some() {
                        self.views.insert(pane, View::Stopped);
                    } else {
                        self.views.remove(&pane);
                        self.grids.get_mut().remove(&pane);
                    }
                    if self.pending_paste.as_ref().is_some_and(|(p, _)| *p == pane) {
                        self.pending_paste = None;
                    }
                }
                Effect::Open { pane, role: Role::Explorer, folder } => {
                    let e = Explorer::new(folder);
                    e.refresh_git(waker());
                    self.views.insert(pane, View::Explorer(e));
                }
                Effect::Open { pane, .. } => {
                    self.views.insert(pane, View::Editor(Editor::new()));
                }
                Effect::FocusChanged { pane } => {
                    self.preedit.get_mut().clear();
                    // El foco a otro panel deshace el ⌘K Z.
                    if self.zoomed.is_some_and(|z| z != pane) {
                        self.zoomed = None;
                    }
                    if let Some(View::Editor(ed)) = self.views.get(&pane) {
                        tasks.push(iced::widget::operation::focus(ed.id.clone()));
                    }
                }
                Effect::Ui(cmd) => tasks.push(self.ui(cmd)),
                Effect::Notice(s) => self.note(s),
                Effect::Quit => tasks.push(self.quit()),
            }
        }
        // La ventana activa cambió (p. ej. «ya está abierta en otra pestaña»): al frente.
        let w = self.model.get_mut().window;
        if w != window_before {
            if let Some(id) = self.window_id(w) {
                tasks.push(window::gain_focus(id));
            }
        }
        Task::batch(tasks)
    }

    /// Abre la ventana del sistema de una ventana del modelo, un poco desplazada de la anterior.
    fn open_window(&mut self, w: WinId) -> Task<Message> {
        let mut settings = window_settings();
        if !self.windows.is_empty() {
            let n = self.windows.len() as f32;
            settings.position = match settings.position {
                window::Position::Specific(p) => window::Position::Specific(Point::new(p.x + 30.0 * n, p.y + 30.0 * n)),
                _ => window::Position::Default,
            };
        }
        let (id, open) = window::open(settings);
        self.windows.insert(id, w);
        open.map(|_| Message::WindowOpened)
    }

    fn window_id(&self, w: WinId) -> Option<window::Id> {
        self.windows.iter().find(|(_, x)| **x == w).map(|(id, _)| *id)
    }

    fn focused_view(&mut self) -> Option<(PaneId, &mut View)> {
        let p = self.model.get_mut().focus()?;
        self.views.get_mut(&p).map(|v| (p, v))
    }

    /// El menú del explorador abierto con el teclado (⌘. ⇧F10): bajo la entrada seleccionada.
    fn explorer_menu_keyboard(&mut self, p: PaneId, path: PathBuf) -> Task<Message> {
        let row = match self.views.get_mut(&p) {
            Some(View::Explorer(e)) => {
                e.selected = Some(path.clone());
                e.selected_row().unwrap_or(0)
            }
            _ => 0,
        };
        // La lista empieza bajo el título del explorador; cada fila mide unos 21 px.
        self.cursor_pos.set(Point::new(40.0, 50.0 + (row as f32 + 1.0) * 21.0));
        self.open_explorer_menu(path);
        if let Some(m) = self.menu.as_mut() {
            m.sel = Some(0);
        }
        Task::none()
    }

    fn ide_editor_pane(&self) -> Option<PaneId> {
        self.model.borrow().tab().and_then(|t| t.ide()).map(|i| i.editor)
    }

    fn ui(&mut self, cmd: Command) -> Task<Message> {
        match cmd {
            Command::Copy => {
                let focus = self.focused_pane();
                let text = match focus.and_then(|p| self.views.get(&p)) {
                    // Sin selección, la línea (como VS Code).
                    Some(View::Editor(ed)) => ed.selected_text().or_else(|| ed.current_line()),
                    Some(View::Terminal(_)) => {
                        let p = focus.unwrap();
                        let sel = self.selection(p);
                        sel.and_then(|s| self.with_screen(p, |scr| render::selection_text(scr, &s)))
                    }
                    _ => None,
                };
                match text.filter(|t| !t.is_empty()) {
                    Some(t) => iced::clipboard::write(t),
                    None => Task::none(),
                }
            }
            Command::Paste => iced::clipboard::read().map(Message::Clipboard),
            Command::SelectAll => {
                let focus = self.focused_pane();
                match focus.and_then(|p| self.views.get_mut(&p)) {
                    Some(View::Editor(ed)) => ed.perform(text_editor::Action::SelectAll),
                    Some(View::Terminal(_)) => {
                        let p = focus.unwrap();
                        let (cols, rows) = self.grid(p);
                        self.set_selection(p, Some(Selection { anchor: CellPos { row: 0, col: 0 }, head: CellPos { row: rows.saturating_sub(1), col: cols.saturating_sub(1) } }));
                    }
                    _ => {}
                }
                Task::none()
            }
            Command::ClearScreen => {
                if let Some(p) = self.focused_pane() {
                    self.with_term(p, |t| t.write(b"\x0c".to_vec()));
                }
                Task::none()
            }
            Command::FontBigger | Command::FontSmaller | Command::FontReset => {
                self.font_size = match cmd {
                    Command::FontBigger => (self.font_size + 1.0).min(48.0),
                    Command::FontSmaller => (self.font_size - 1.0).max(6.0),
                    _ => Settings::default().font_size,
                };
                self.cell.set(None);
                self.settings.font_size = self.font_size;
                self.settings.save();
                Task::none()
            }
            Command::Find => {
                let Some(p) = self.focused_pane() else { return Task::none() };
                let pane = match self.views.get(&p) {
                    Some(View::Terminal(_)) => p,
                    Some(View::Editor(_)) => p,
                    _ => match self.ide_editor_pane() {
                        Some(e) => e,
                        None => return Task::none(),
                    },
                };
                let id = match self.find.as_ref().filter(|f| f.pane == pane) {
                    Some(f) => f.input.clone(),
                    None => {
                        // La selección actual del editor es la búsqueda inicial.
                        let query = match self.views.get(&pane) {
                            Some(View::Editor(ed)) => ed.doc().and_then(|d| d.content.selection()).filter(|s| !s.contains('\n')).unwrap_or_default(),
                            _ => String::new(),
                        };
                        let input = iced::widget::Id::unique();
                        self.find = Some(FindBar { pane, query, input: input.clone(), result: Default::default(), hits: Vec::new(), current: None });
                        input
                    }
                };
                let _ = id;
                Task::batch([self.find_update(0), self.refocus()])
            }
            Command::FindNext | Command::FindPrev => {
                let step = if cmd == Command::FindNext { 1 } else { -1 };
                let open = self.find.as_ref().is_some_and(|f| Some(f.pane) == self.focused_pane() && !f.query.is_empty());
                if open {
                    return self.find_update(step);
                }
                let task = self.run(Command::Find);
                // Se abre con la selección; si no hay, con lo último que se buscó.
                let mut first = Task::none();
                if let Some(f) = self.find.as_mut().filter(|f| f.query.is_empty()) {
                    f.query = self.last_find.clone();
                    first = self.find_update(0);
                }
                // Al abrir, find_update(0) ya va a la primera: hacia atrás hay que retroceder.
                let back = if step < 0 { self.find_update(-1) } else { Task::none() };
                Task::batch([task, first, back])
            }
            Command::CommandPalette | Command::ShowShortcuts => {
                let ide = self.model.borrow().tab().is_some_and(|t| t.ide().is_some());
                let km = self.model.borrow().keymap.clone();
                let mut items = Vec::new();
                for c in all_commands() {
                    let shortcut = km.label_for(&c, ide).unwrap_or_default();
                    if cmd == Command::ShowShortcuts && shortcut.is_empty() {
                        continue;
                    }
                    items.push(Item { label: c.label(), detail: shortcut, pick: Pick::Run(c) });
                }
                self.open_palette(if cmd == Command::ShowShortcuts { Kind::Shortcuts } else { Kind::Commands }, items)
            }
            Command::QuickOpen => {
                let Some(folder) = self.model.borrow().tab().and_then(|t| t.ide()).map(|i| i.folder.clone()) else {
                    self.note("⌘P busca archivos de la carpeta abierta: abre una con «vkterm2 CARPETA»");
                    return Task::none();
                };
                let items = palette::project_files(&folder, 20_000)
                    .into_iter()
                    .map(|p| {
                        let rel = p.strip_prefix(&folder).unwrap_or(&p).display().to_string();
                        Item { label: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), detail: rel, pick: Pick::OpenFile(p) }
                    })
                    .collect();
                self.open_palette(Kind::Files, items)
            }
            Command::OpenRecent => {
                let items: Vec<Item> = self
                    .state
                    .recent
                    .iter()
                    .filter(|p| p.is_dir())
                    .map(|p| Item { label: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), detail: p.display().to_string(), pick: Pick::OpenFolder(p.clone()) })
                    .collect();
                if items.is_empty() {
                    self.note("Aún no hay carpetas recientes: abre una con «vkterm2 CARPETA»");
                    return Task::none();
                }
                self.open_palette(Kind::Recent, items)
            }
            Command::PickTheme => {
                let items = theme::all().iter().map(|t| Item { label: t.name.clone(), detail: if t.id == self.theme.id { "actual".into() } else { String::new() }, pick: Pick::Theme(t.id.clone()) }).collect();
                let current = self.theme.id.clone();
                let task = self.open_palette(Kind::Themes, items);
                if let Some(p) = self.palette.as_mut() {
                    p.revert_theme = Some(current.clone());
                    if let Some(i) = p.shown.iter().position(|(i, _)| p.items[*i].pick == Pick::Theme(current.clone())) {
                        p.selected = i;
                    }
                }
                task
            }
            Command::PickFont => {
                let items = palette::installed_monospace_fonts()
                    .into_iter()
                    .map(|f| Item { detail: if f == self.settings.font_family { "actual".into() } else { String::new() }, label: f.clone(), pick: Pick::Font(f) })
                    .collect();
                let task = self.open_palette(Kind::Fonts, items);
                let current = self.settings.font_family.clone();
                if let Some(p) = self.palette.as_mut() {
                    p.revert_font = Some(current.clone());
                    if let Some(i) = p.shown.iter().position(|(i, _)| p.items[*i].pick == Pick::Font(current.clone())) {
                        p.selected = i;
                    }
                }
                task
            }
            Command::ToggleAutosave => {
                self.settings.autosave = !self.settings.autosave;
                self.settings.save();
                self.note(if self.settings.autosave { "Autoguardado activado: los archivos se guardan solos al dejar de escribir" } else { "Autoguardado desactivado" });
                if self.settings.autosave {
                    self.autosave();
                }
                Task::none()
            }
            Command::Save => {
                if let Some(p) = self.ide_editor_pane() {
                    let r = match self.views.get_mut(&p) {
                        Some(View::Editor(ed)) => {
                            let r = ed.save();
                            if r.is_ok() {
                                if let Some(path) = ed.doc().map(|d| d.path.clone()) {
                                    self.lsp.saved(&path);
                                }
                            }
                            Some(r)
                        }
                        _ => None,
                    };
                    match r {
                        Some(Ok(m)) | Some(Err(m)) => self.note(m),
                        None => {}
                    }
                }
                Task::none()
            }
            Command::FindReferences | Command::TriggerSuggest | Command::GoToSymbol | Command::FormatDocument => {
                let Some((root, path, line, col)) = self.lsp_position() else { return Task::none() };
                let sent = match cmd {
                    Command::FindReferences => self.lsp.references(&root, &path, line, col),
                    Command::TriggerSuggest => self.lsp.completion(&root, &path, line, col),
                    Command::GoToSymbol => self.lsp.symbols(&root, &path),
                    _ => {
                        let tabs = self.ide_editor_pane().and_then(|p| match self.views.get(&p) {
                            Some(View::Editor(ed)) => ed.doc().map(|d| d.content.lines().any(|l| l.text.starts_with('\t'))),
                            _ => None,
                        });
                        self.lsp.format(&root, &path, 4, !tabs.unwrap_or(false))
                    }
                };
                if !sent {
                    self.note("No hay servidor de lenguaje para este archivo");
                }
                Task::none()
            }
            Command::RenameSymbol => {
                let Some((_, path, line, col)) = self.lsp_position() else { return Task::none() };
                let word = self.ide_editor_pane().and_then(|p| match self.views.get(&p) {
                    Some(View::Editor(ed)) => ed.doc().and_then(|d| d.content.line(line).map(|l| l.text.into_owned())),
                    _ => None,
                });
                let word = word.map(|l| {
                    let b = lsp::byte_col(&l, col);
                    let is_id = |c: char| c.is_alphanumeric() || c == '_';
                    let start = l[..b].char_indices().rev().take_while(|(_, c)| is_id(*c)).last().map_or(b, |(i, _)| i);
                    let end = l[b..].char_indices().find(|(_, c)| !is_id(*c)).map_or(l.len(), |(i, _)| b + i);
                    l[start..end].to_string()
                });
                self.prompt_rename_symbol(path, line, col, word.unwrap_or_default())
            }
            Command::GoToDefinition | Command::ShowHover => {
                let Some((root, path, line, col)) = self.lsp_position() else { return Task::none() };
                let sent = if cmd == Command::GoToDefinition { self.lsp.definition(&root, &path, line, col) } else { self.lsp.hover(&root, &path, line, col) };
                if !sent {
                    self.note("No hay servidor de lenguaje para este archivo");
                }
                Task::none()
            }
            Command::ZoomPane => {
                let f = self.focused_pane();
                self.zoomed = if self.zoomed.is_some() { None } else { f };
                Task::none()
            }
            Command::CopyHistory => {
                let Some(p) = self.focused_pane() else { return Task::none() };
                let text = match self.views.get(&p) {
                    Some(View::Editor(ed)) => ed.doc().map(|d| d.content.text()),
                    _ => self.with_term(p, |t| t.with_engine(|e| e.all_text())),
                };
                match text.filter(|t| !t.trim().is_empty()) {
                    Some(t) => {
                        self.note(format!("Copiado todo el historial ({} líneas)", t.lines().count()));
                        iced::clipboard::write(t)
                    }
                    None => Task::none(),
                }
            }
            Command::EditorPrevTab | Command::EditorNextTab => {
                let Some(p) = self.ide_editor_pane() else { return Task::none() };
                if let Some(View::Editor(ed)) = self.views.get_mut(&p) {
                    let n = ed.docs.len();
                    if n > 0 {
                        ed.active = if cmd == Command::EditorNextTab { (ed.active + 1) % n } else { (ed.active + n - 1) % n };
                    }
                }
                let fx = self.model.get_mut().focus_pane(p);
                self.apply(fx)
            }
            Command::EditorReplace => self.replace_prompt(),
            Command::ReplaceInFiles => self.replace_in_files_prompt(),
            Command::ExplorerMenu => {
                // Desde cualquier panel: muestra el explorador, le da el foco y abre el menú.
                let Some(ide) = self.model.borrow().tab().and_then(|t| t.ide()).cloned() else { return Task::none() };
                let mut fx = Vec::new();
                if !ide.show_explorer {
                    fx.extend(self.model.get_mut().run(Command::ToggleExplorer));
                }
                fx.extend(self.model.get_mut().focus_pane(ide.explorer));
                let shown = self.apply(fx);
                let path = match self.views.get(&ide.explorer) {
                    Some(View::Explorer(e)) => e.selected.clone().unwrap_or_else(|| e.root.clone()),
                    _ => return shown,
                };
                Task::batch([shown, self.explorer_menu_keyboard(ide.explorer, path)])
            }
            Command::EditorGotoLine => {
                if self.ide_editor_pane().and_then(|p| match self.views.get(&p) {
                    Some(View::Editor(ed)) => ed.doc().map(|d| d.path.clone()),
                    _ => None,
                }).is_none() {
                    return Task::none();
                }
                self.goto_line_prompt()
            }
            Command::EditorToggleComment
            | Command::EditorIndent
            | Command::EditorOutdent
            | Command::EditorSelectLine
            | Command::EditorDeleteLine
            | Command::EditorCutLine
            | Command::EditorMoveLineUp
            | Command::EditorMoveLineDown
            | Command::EditorCopyLineUp
            | Command::EditorCopyLineDown
            | Command::EditorDocStart
            | Command::EditorDocEnd
            | Command::EditorSplitRight
            | Command::EditorSplitDown
            | Command::EditorUnsplit
            | Command::EditorAddNextOccurrence
            | Command::EditorSelectAllOccurrences
            | Command::EditorSingleCursor => {
                let Some(p) = self.ide_editor_pane() else { return Task::none() };
                let Some(View::Editor(ed)) = self.views.get_mut(&p) else { return Task::none() };
                let mut task = Task::none();
                match cmd {
                    Command::EditorToggleComment => ed.toggle_comment(),
                    Command::EditorIndent => ed.indent(true),
                    Command::EditorOutdent => ed.indent(false),
                    Command::EditorSelectLine => ed.select_line(),
                    Command::EditorDeleteLine => ed.delete_lines(),
                    Command::EditorCutLine => {
                        if let Some(t) = ed.cut() {
                            task = iced::clipboard::write(t);
                        }
                    }
                    Command::EditorMoveLineUp => ed.move_lines(true),
                    Command::EditorMoveLineDown => ed.move_lines(false),
                    Command::EditorCopyLineUp => ed.duplicate_lines(false),
                    Command::EditorCopyLineDown => ed.duplicate_lines(true),
                    Command::EditorDocStart => ed.perform(text_editor::Action::Move(text_editor::Motion::DocumentStart)),
                    Command::EditorAddNextOccurrence => ed.add_next_occurrence(),
                    Command::EditorSplitRight => ed.split(false),
                    Command::EditorSplitDown => ed.split(true),
                    Command::EditorUnsplit => ed.split = None,
                    Command::EditorSelectAllOccurrences => ed.select_all_occurrences(),
                    Command::EditorSingleCursor => {
                        ed.single_cursor();
                    }
                    _ => ed.perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd)),
                }
                let fx = self.model.get_mut().focus_pane(p);
                Task::batch([task, self.apply(fx)])
            }
            Command::NextProblem | Command::PrevProblem => {
                self.goto_problem(cmd == Command::NextProblem);
                Task::none()
            }
            Command::NewFile => {
                let folder = self.model.borrow().tab().and_then(|t| t.ide()).map(|i| i.folder.clone());
                if let (Some(p), Some(f)) = (self.ide_editor_pane(), folder) {
                    if let Some(View::Editor(ed)) = self.views.get_mut(&p) {
                        ed.new_file(&f);
                    }
                    let fx = self.model.get_mut().focus_pane(p);
                    return self.apply(fx);
                }
                Task::none()
            }
            Command::Undo | Command::Redo => {
                if let Some((_, View::Editor(ed))) = self.focused_view() {
                    if cmd == Command::Undo { ed.undo() } else { ed.redo() }
                }
                Task::none()
            }
            Command::Close => {
                if let Some(p) = self.ide_editor_pane() {
                    let active = match self.views.get(&p) {
                        Some(View::Editor(ed)) if !ed.docs.is_empty() => Some(ed.active),
                        _ => None,
                    };
                    if let Some(i) = active {
                        return self.request_close_doc(p, i);
                    }
                }
                Task::none()
            }
            Command::ScrollPageUp | Command::ScrollPageDown | Command::ScrollTop | Command::ScrollBottom => {
                if let Some(p) = self.focused_pane() {
                    let (_, rows) = self.grid(p);
                    match cmd {
                        Command::ScrollPageUp => self.scroll(p, -(rows as isize - 1)),
                        Command::ScrollPageDown => self.scroll(p, rows as isize - 1),
                        Command::ScrollTop => self.scroll(p, -1_000_000),
                        _ => {
                            self.with_term(p, |t| {
                                t.with_engine(|e| e.scroll_to_bottom());
                                t.touch();
                            });
                        }
                    }
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    /// Rehace la búsqueda; `step` 1 o -1 va a la siguiente o a la anterior.
    fn find_update(&mut self, step: i32) -> Task<Message> {
        let Some(f) = self.find.as_mut() else { return Task::none() };
        let pane = f.pane;
        let query = f.query.clone();
        if let Some(t) = match self.views.get(&pane) {
            Some(View::Terminal(t)) => Some(*t),
            _ => None,
        } {
            let mux = self.mux.borrow();
            if let Some(term) = mux.get(t) {
                let first = f.result.borrow().selected.is_none();
                let mut r = term.with_engine(|e| e.find(&query, step));
                if step == 0 && first && r.total > 0 {
                    r = term.with_engine(|e| e.find(&query, 1));
                }
                *f.result.borrow_mut() = r;
                term.touch();
            }
            return Task::none();
        }
        if let Some(View::Editor(ed)) = self.views.get_mut(&pane) {
            let Some(doc) = ed.docs.get_mut(ed.active) else { return Task::none() };
            if step == 0 {
                f.hits.clear();
                f.current = None;
                if !query.is_empty() {
                    let needle = query.to_lowercase();
                    for (i, line) in doc.content.text().split('\n').enumerate() {
                        let low = line.to_lowercase();
                        if low.len() != line.len() {
                            continue;
                        }
                        let mut from = 0;
                        while let Some(k) = low[from..].find(&needle) {
                            f.hits.push((i, from + k, from + k + needle.len()));
                            from += k + needle.len().max(1);
                        }
                    }
                }
            }
            if f.hits.is_empty() {
                return Task::none();
            }
            let n = f.hits.len();
            let cur = match (f.current, step) {
                (None, _) => {
                    // La primera coincidencia a partir del cursor.
                    let c = doc.content.cursor().position;
                    f.hits.iter().position(|h| (h.0, h.1) >= (c.line, c.column)).unwrap_or(0)
                }
                (Some(c), 1) => (c + 1) % n,
                (Some(c), -1) => (c + n - 1) % n,
                (Some(c), _) => c,
            };
            f.current = Some(cur);
            let (line, a, b) = f.hits[cur];
            use iced::widget::text_editor::{Cursor, Position};
            doc.content.move_to(Cursor { position: Position { line, column: b }, selection: Some(Position { line, column: a }) });
        }
        Task::none()
    }

    /// Coincidencias de la búsqueda en un terminal (para dibujarlas).
    pub fn find_spans(&self, pane: PaneId) -> Option<(Vec<vkterm_term::Span>, Vec<vkterm_term::Span>)> {
        let f = self.find.as_ref().filter(|f| f.pane == pane && !f.query.is_empty())?;
        let t = self.term_of(pane)?;
        let mux = self.mux.borrow();
        let term = mux.get(t)?;
        // La salida nueva puede traer coincidencias nuevas: se pone al día al dibujar.
        let r = term.with_engine(|e| e.find(&f.query, 0));
        let out = (r.visible.clone(), r.current.clone());
        *f.result.borrow_mut() = r;
        Some(out)
    }

    fn view_find<'a>(&'a self, f: &'a FindBar) -> Element<'a, Message> {
        let ui = self.theme.ui;
        let count = match self.views.get(&f.pane) {
            Some(View::Terminal(_)) => {
                let r = f.result.borrow();
                match (r.selected, r.total) {
                    (_, 0) if !f.query.is_empty() => "sin resultados".to_string(),
                    (Some(i), n) => format!("{i} de {n}"),
                    (None, n) if n > 0 => format!("{n}"),
                    _ => String::new(),
                }
            }
            _ => match (f.current, f.hits.len()) {
                (_, 0) if !f.query.is_empty() => "sin resultados".to_string(),
                (Some(i), n) => format!("{} de {n}", i + 1),
                _ => String::new(),
            },
        };
        let small = |label: &'static str, msg: Message| button(text(label).size(12)).on_press(msg).padding([2, 6]).style(move |_, _| button::Style { background: None, text_color: ui.fg, ..Default::default() });
        let bar = row![
            text_input("Buscar", &format!("{}▏", f.query)).id(f.input.clone()).size(13).padding(5).width(Length::Fixed(220.0)).style(move |_, _| text_input::Style {
                background: ui.bg.into(),
                border: Border { color: ui.focus, width: 1.0, radius: 3.0.into() },
                icon: ui.fg,
                placeholder: ui.description,
                value: ui.fg,
                selection: ui.selection_bg,
            }),
            text(count).size(11).color(ui.description).width(Length::Fixed(90.0)),
            small("↑", Message::FindStep(-1)),
            small("↓", Message::FindStep(1)),
            small("×", Message::FindClose),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        container(container(bar).padding(6).style(move |_| container::Style {
            background: Some(ui.quick_bg.into()),
            border: Border { color: ui.border, width: 1.0, radius: 4.0.into() },
            shadow: iced::Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.35), offset: iced::Vector::new(0.0, 3.0), blur_radius: 10.0 },
            ..Default::default()
        }))
        .align_right(Length::Fill)
        .padding([6, 16])
        .into()
    }

    /// Abre una carpeta como IDE (desde la CLI, ⌘O o un guion) y recupera su memoria.
    fn open_folder_from(&mut self, origin: Option<PaneId>, folder: &Path) -> Task<Message> {
        let was_open = self.model.borrow().tabs.iter().any(|t| t.ide().is_some_and(|i| i.folder == folder));
        let fx = self.model.get_mut().open_folder(origin, folder);
        self.state.touch_recent(folder);
        self.state.save();
        let task = self.apply(fx);
        if !was_open {
            self.restore_folder();
        }
        task
    }

    fn open_palette(&mut self, kind: Kind, items: Vec<Item>) -> Task<Message> {
        let p = Palette::new(kind, items);
        let id = p.input.clone();
        self.palette = Some(p);
        iced::widget::operation::focus(id)
    }

    /// Con la lista de fuentes abierta, la elegida se ve al momento (terminal, editor, margen).
    fn preview_font(&mut self) {
        let pick = self.palette.as_ref().filter(|p| p.kind == Kind::Fonts).and_then(|p| p.current()).map(|i| i.pick.clone());
        if let Some(Pick::Font(f)) = pick {
            self.set_font(&f, false);
        }
    }

    /// Cambia la fuente monoespaciada. La celda del terminal se vuelve a medir y los
    /// terminales se recolocan con el ancho nuevo en el siguiente dibujo.
    fn set_font(&mut self, family: &str, save: bool) {
        self.font = leak_font(family);
        ui::set_font(self.font);
        self.cell.set(None);
        if save {
            self.settings.font_family = family.to_string();
            self.settings.save();
        }
    }

    fn preview_theme(&mut self) {
        let pick = self.palette.as_ref().filter(|p| p.kind == Kind::Themes).and_then(|p| p.current()).map(|i| i.pick.clone());
        if let Some(Pick::Theme(id)) = pick {
            self.set_theme(&id, false);
        }
    }

    fn set_theme(&mut self, id: &str, save: bool) {
        if self.theme.id != id {
            self.theme = Theme::load(id);
            let mux = self.mux.get_mut();
            let ids: Vec<TermId> = mux.ids().collect();
            for t in ids {
                if let Some(term) = mux.get(t) {
                    term.set_colors(&self.theme.term);
                }
            }
        }
        if save {
            self.settings.theme = id.to_string();
            self.settings.save();
        }
    }

    fn accept_palette(&mut self) -> Task<Message> {
        let Some(p) = self.palette.take() else { return Task::none() };
        let pick = p.current().map(|i| i.pick.clone());
        let refocus = self.refocus();
        let task = match pick {
            Some(Pick::Run(c)) => self.run(c),
            Some(Pick::Theme(id)) => {
                self.set_theme(&id, true);
                Task::none()
            }
            Some(Pick::Font(f)) => {
                self.set_font(&f, true);
                self.note(format!("Fuente: {f}"));
                Task::none()
            }
            Some(Pick::OpenFolder(f)) => {
                let origin = self.focused_pane().filter(|p| self.model.borrow().role(*p) == Some(Role::Terminal));
                self.open_folder_from(origin, &f)
            }
            Some(Pick::OpenFile(f)) => self.open_file(&f),
            Some(Pick::OpenAt(f, line)) => self.open_file_at(&f, line),
            Some(Pick::Insert(t)) => {
                if let Some(View::Editor(ed)) = self.ide_editor_pane().and_then(|p| self.views.get_mut(&p)) {
                    ed.complete(&t);
                }
                Task::none()
            }
            Some(Pick::Compare(b)) => {
                self.scm_set_target(b);
                Task::none()
            }
            None => {
                if let Some(id) = p.revert_theme {
                    self.set_theme(&id, false);
                }
                Task::none()
            }
        };
        Task::batch([refocus, task])
    }

    /// Devuelve el foco de iced al editor si es el panel con el foco.
    fn refocus(&self) -> Task<Message> {
        match self.focused_pane().and_then(|p| self.views.get(&p)) {
            Some(View::Editor(ed)) => iced::widget::operation::focus(ed.id.clone()),
            _ => Task::none(),
        }
    }

    // ------------------------------------------------------------------ servidores de lenguaje

    /// Pone al día los servidores: abre los archivos nuevos, manda los cambios y cierra lo
    /// que ya no está abierto (y los servidores de las carpetas cerradas).
    fn lsp_sync(&mut self) {
        let ides: Vec<(PathBuf, PaneId)> = self.model.borrow().tabs.iter().filter_map(|t| t.ide()).map(|i| (i.folder.clone(), i.editor)).collect();
        let mut live = HashSet::new();
        for (root, pane) in &ides {
            let Some(View::Editor(ed)) = self.views.get(pane) else { continue };
            for d in &ed.docs {
                if !self.lsp.can_open(root, &d.path) || !live.insert(d.path.clone()) {
                    continue;
                }
                match self.lsp_revs.get(&d.path) {
                    Some(&rev) if self.lsp.is_open(&d.path) => {
                        if rev != d.rev {
                            self.lsp.change(&d.path, &d.content.text());
                            self.lsp_revs.insert(d.path.clone(), d.rev);
                        }
                    }
                    _ => {
                        self.lsp.open(root, &d.path, &d.content.text());
                        self.lsp_revs.insert(d.path.clone(), d.rev);
                    }
                }
            }
        }
        for p in self.lsp.open_paths() {
            if !live.contains(&p) {
                self.lsp.close(&p);
            }
        }
        self.lsp_revs.retain(|p, _| live.contains(p));
        let roots: Vec<PathBuf> = ides.into_iter().map(|(r, _)| r).collect();
        self.lsp.retain_roots(&roots);
    }

    fn lsp_events(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        for ev in self.lsp.poll() {
            match ev {
                lsp::Event::Note(n) => self.note(n),
                lsp::Event::Hover(t) => self.hover = self.ide_editor_pane().map(|p| (p, t)),
                lsp::Event::Goto(path, line, col16) => {
                    self.hover = None;
                    tasks.push(self.open_file(&path));
                    self.editor_goto(&path, line, col16, None);
                }
                lsp::Event::References(locs) => {
                    let root = self.ide_folder().unwrap_or_default();
                    let items = locs
                        .into_iter()
                        .map(|(path, line, _)| {
                            let text = std::fs::read_to_string(&path).ok().and_then(|t| t.lines().nth(line).map(|l| l.trim().to_string())).unwrap_or_default();
                            let rel = path.strip_prefix(&root).unwrap_or(&path).display().to_string();
                            Item { label: text, detail: format!("{rel}:{}", line + 1), pick: Pick::OpenAt(path, line + 1) }
                        })
                        .collect();
                    tasks.push(self.open_palette(Kind::References, items));
                }
                lsp::Event::Symbols(path, syms) => {
                    let items = syms.into_iter().map(|(name, kind, line)| Item { label: name, detail: format!("{kind} · {}", line + 1), pick: Pick::OpenAt(path.clone(), line + 1) }).collect();
                    tasks.push(self.open_palette(Kind::Symbols, items));
                }
                lsp::Event::Completions(list) => {
                    let items = list.into_iter().map(|(label, insert, detail)| Item { label, detail, pick: Pick::Insert(insert) }).collect();
                    tasks.push(self.open_palette(Kind::Completions, items));
                }
                lsp::Event::Edits(changes, done) => {
                    let n = changes.len();
                    let mut failed = None;
                    for (path, edits) in changes {
                        let open = match self.ide_editor_pane().and_then(|p| self.views.get(&p)) {
                            Some(View::Editor(ed)) => ed.docs.iter().find(|d| d.path == path).map(|d| d.content.text()),
                            _ => None,
                        };
                        match open {
                            Some(text) => {
                                let new = lsp::apply_edits(&text, &edits);
                                if let Some(View::Editor(ed)) = self.ide_editor_pane().and_then(|p| self.views.get_mut(&p)) {
                                    ed.set_text_of(&path, &new);
                                }
                            }
                            // Los que no están abiertos se cambian en el disco.
                            None => match std::fs::read_to_string(&path) {
                                Ok(text) => {
                                    if let Err(e) = config::write_atomic(&path, &lsp::apply_edits(&text, &edits)) {
                                        failed = Some(format!("{}: {e}", path.display()));
                                    }
                                }
                                Err(e) => failed = Some(format!("{}: {e}", path.display())),
                            },
                        }
                    }
                    self.note(match failed {
                        Some(f) => format!("No se pudo cambiar {f}"),
                        None if n > 1 => format!("{done} en {n} archivos (los abiertos, sin guardar)"),
                        None => done.to_string(),
                    });
                }
            }
        }
        Task::batch(tasks)
    }

    /// Carpeta, archivo y posición del cursor (columna UTF-16) del editor del IDE.
    fn lsp_position(&self) -> Option<(PathBuf, PathBuf, usize, usize)> {
        let root = self.ide_folder()?;
        let Some(View::Editor(ed)) = self.views.get(&self.ide_editor_pane()?) else { return None };
        let d = ed.doc()?;
        let pos = d.content.cursor().position;
        let line = d.content.line(pos.line).map(|l| l.text.to_string()).unwrap_or_default();
        Some((root, d.path.clone(), pos.line, lsp::utf16_col(&line, pos.column)))
    }

    /// Lleva el cursor del editor a una posición (columna UTF-16) del archivo activo, si es `path`.
    fn editor_goto(&mut self, path: &Path, line: usize, col16: usize, until: Option<(usize, usize)>) {
        use iced::widget::text_editor::{Cursor, Position};
        let Some(p) = self.ide_editor_pane() else { return };
        let Some(View::Editor(ed)) = self.views.get_mut(&p) else { return };
        let Some(d) = ed.docs.get_mut(ed.active).filter(|d| d.path == path) else { return };
        let col = |l: usize, c16: usize| d.content.line(l).map(|t| lsp::byte_col(&t.text, c16)).unwrap_or(0);
        let start = Position { line, column: col(line, col16) };
        let selection = until.filter(|&(l, c)| (l, c) != (line, col16)).map(|(l, c)| Position { line: l, column: col(l, c) });
        // La selección va del ancla (`selection`) al cursor: el cursor queda al principio.
        editor::place(&mut d.content, Cursor { position: start, selection });
    }

    /// F8 / ⇧F8: el siguiente o anterior problema del archivo, con su mensaje.
    fn goto_problem(&mut self, forward: bool) {
        let Some((_, path, line, col)) = self.lsp_position() else { return };
        // Los mismos que se ven marcados: errores y avisos.
        let diags: Vec<lsp::Diag> = self.lsp.diagnostics(&path).iter().filter(|d| d.severity <= lsp::Severity::Warning).cloned().collect();
        if diags.is_empty() {
            self.note("Sin problemas en este archivo");
            return;
        }
        let here = (line, col);
        let d = if forward {
            diags.iter().find(|d| d.start > here).unwrap_or(&diags[0])
        } else {
            diags.iter().rev().find(|d| d.start < here).unwrap_or(&diags[diags.len() - 1])
        }
        .clone();
        let i = diags.iter().position(|x| *x == d).unwrap_or(0) + 1;
        let n = diags.len();
        self.editor_goto(&path, d.start.0, d.start.1, None);
        self.note(format!("{i}/{n} {}: {}", d.source, d.message.lines().next().unwrap_or("")));
    }

    fn severity_color(&self, s: lsp::Severity) -> Color {
        let syn = &self.theme.syntax;
        match s {
            lsp::Severity::Error => syntax::color(syn, "gutter-error").unwrap_or(self.theme.ui.error),
            lsp::Severity::Warning => syntax::color(syn, "gutter-warning").unwrap_or(self.theme.ui.warning),
            _ => syntax::color(syn, "gutter-info").unwrap_or(self.theme.ui.focus),
        }
    }

    fn open_file(&mut self, path: &Path) -> Task<Message> {
        let Some(p) = self.ide_editor_pane() else { return Task::none() };
        let mut err = None;
        if let Some(View::Editor(ed)) = self.views.get_mut(&p) {
            if let Err(e) = ed.open(path) {
                err = Some(e);
            }
        }
        if let Some(e) = err {
            self.note(e);
            return Task::none();
        }
        let fx = self.model.get_mut().focus_pane(p);
        self.apply(fx)
    }

    fn paste(&mut self, text: String) -> Task<Message> {
        let focus = self.focused_pane();
        match focus.and_then(|p| self.views.get_mut(&p)) {
            Some(View::Terminal(_)) => self.paste_into(focus.unwrap(), &text, false),
            Some(View::Editor(ed)) => ed.perform(text_editor::Action::Edit(text_editor::Edit::Paste(Arc::new(text)))),
            _ => {}
        }
        Task::none()
    }

    /// Pegado en un terminal: corchetes si el programa los pidió; si no, aviso antes de
    /// pegar varias líneas (cada una se ejecutaría).
    fn paste_into(&mut self, pane: PaneId, text: &str, confirmed: bool) {
        let bracketed = self.with_term(pane, |t| t.modes().bracketed_paste).unwrap_or(false);
        let plan = vkterm_term::paste::plan(text, bracketed);
        if plan.needs_confirmation() && !confirmed {
            self.pending_paste = Some((pane, text.to_string()));
            return;
        }
        self.on_terminal_input(pane);
        self.with_term(pane, |t| t.write(plan.bytes.clone()));
    }

    // ------------------------------------------------------------------ vistas

    fn tab_title(&self, t: &Tab) -> String {
        if let Some(ide) = t.ide() {
            return ide.folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| ide.folder.display().to_string());
        }
        let Some((title, program, cwd)) = self.with_term(t.focus, |term| (term.title(), term.has_foreground_program().then(|| term.foreground_name()).flatten(), term.cwd())) else {
            return "terminal".into();
        };
        if let Some(t) = title {
            return t;
        }
        let dir = cwd.map(|d| {
            let home = std::env::var_os("HOME").map(PathBuf::from);
            if home.as_deref() == Some(d.as_path()) { "~".to_string() } else { d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into()) }
        });
        match (program, dir) {
            (Some(p), Some(d)) => format!("{p} — {d}"),
            (Some(p), None) => p,
            (None, Some(d)) => d,
            (None, None) => "terminal".into(),
        }
    }

    /// Cada ventana muestra su pestaña activa. Para no pasar la ventana por todas las vistas,
    /// mientras se construye la de otra ventana se cambia un momento la pestaña activa.
    fn view(&self, id: window::Id) -> Element<'_, Message> {
        let Some(&w) = self.windows.get(&id) else { return container(text("")).into() };
        let (current, saved, own) = {
            let m = self.model.borrow();
            (m.window == w, m.active, m.active_of(w))
        };
        let Some(own) = own else { return container(text("")).into() };
        if !current {
            self.model.borrow_mut().active = own;
        }
        let el = self.view_window(current);
        if !current {
            self.model.borrow_mut().active = saved;
        }
        el
    }

    fn view_window(&self, current: bool) -> Element<'_, Message> {
        let ui = self.theme.ui;
        let layout = self.model.borrow().tab().map(|t| t.layout()).map(|l| match self.zoomed {
            Some(z) if l.contains(z) => Layout::Pane(z),
            _ => l,
        });
        let body: Element<'_, Message> = match layout {
            Some(l) => self.view_layout(&l, &mut Vec::new()),
            None => container(text("")).into(),
        };
        let main = column![self.view_tabs(), container(body).width(Length::Fill).height(Length::Fill).style(move |_| container::Style { background: Some(ui.border.into()), ..Default::default() }), self.view_status()];
        let mut layers: Vec<Element<'_, Message>> = vec![main.into()];
        if !current {
            return Router::new(self, stack(layers).width(Length::Fill).height(Length::Fill)).into();
        }
        if let Some(p) = &self.palette {
            layers.push(self.view_palette(p));
        }
        if let Some(m) = &self.menu {
            layers.push(self.view_menu(m));
        }
        if let Some(p) = &self.prompt {
            layers.push(self.view_prompt(p));
        }
        if let Some(d) = &self.dialog {
            layers.push(self.view_dialog(d));
        }
        Router::new(self, stack(layers).width(Length::Fill).height(Length::Fill)).into()
    }

    fn view_layout(&self, l: &Layout, path: &mut Vec<bool>) -> Element<'_, Message> {
        match l {
            Layout::Pane(p) => self.view_pane(*p),
            Layout::Split { axis, ratio, a, b, .. } => {
                path.push(false);
                let ea = self.view_layout(a, path);
                path.pop();
                path.push(true);
                let eb = self.view_layout(b, path);
                path.pop();
                let at = path.clone();
                Split::new(*axis, *ratio, ea, eb, self.theme.ui.border, move |r| Message::SetRatio(at.clone(), r)).into()
            }
        }
    }

    fn header<'a>(&self, title: String, focused: bool) -> Element<'a, Message> {
        let ui = self.theme.ui;
        container(text(title).size(11).color(if focused { ui.tab_active_fg } else { ui.tab_fg }))
            .padding([3, 10])
            .width(Length::Fill)
            .style(move |_| container::Style { background: Some(ui.sidebar_bg.into()), ..Default::default() })
            .into()
    }

    fn view_pane(&self, p: PaneId) -> Element<'_, Message> {
        let ui = self.theme.ui;
        let role = self.model.borrow().role(p);
        let focused = self.focused_pane() == Some(p);
        let ide = self.model.borrow().tab().is_some_and(|t| t.ide().is_some());
        let title = match role {
            Some(Role::Shell) => "TERMINAL",
            Some(Role::Claude) => "CLAUDE CODE",
            Some(Role::Codex) => "CODEX",
            _ => "",
        };
        let is_term = matches!(self.views.get(&p), Some(View::Terminal(_)));
        let content: Element<'_, Message> = match self.views.get(&p) {
            Some(View::Terminal(_)) => TermView::new(self, p).into(),
            Some(View::Explorer(e)) => self.view_explorer(p, e),
            Some(View::Editor(ed)) => self.view_editor(p, ed),
            Some(View::Stopped) | None => {
                let (name, cmd) = match role {
                    Some(Role::Claude) => ("Claude Code", "claude"),
                    Some(Role::Codex) => ("Codex", "codex"),
                    _ => ("La Shell", "la shell"),
                };
                let bg = theme::c(self.theme.term.bg);
                let body = column![
                    text(format!("{name} no está en marcha")).size(14).color(ui.fg),
                    text(format!("Pulsa Enter con el foco aquí, o el botón, para lanzar {cmd} en la carpeta.")).size(12).color(ui.description),
                    button(text("Iniciar").size(12)).on_press(Message::Start(p)).padding([4, 14]),
                ]
                .spacing(10)
                .align_x(Alignment::Center);
                container(body).center(Length::Fill).style(move |_| container::Style { background: Some(bg.into()), ..Default::default() }).into()
            }
        };
        let content = if is_term { content } else { FocusArea::new(content, Message::Focus(p)).into() };
        let content: Element<'_, Message> = match self.find.as_ref().filter(|f| f.pane == p) {
            Some(f) => stack![content, self.view_find(f)].into(),
            None => content,
        };
        if ide && !title.is_empty() {
            column![self.header(title.into(), focused), content].into()
        } else {
            content
        }
    }

    fn view_explorer<'a>(&'a self, p: PaneId, e: &'a Explorer) -> Element<'a, Message> {
        if e.side == scm_view::Side::Scm {
            return self.view_scm(p, &e.scm);
        }
        let ui = self.theme.ui;
        let focused = self.focused_pane() == Some(p);
        let mut list = column![].width(Length::Fill);
        for (depth, entry) in e.rows() {
            let color = match e.status(entry) {
                Some(Git::Modified) => ui.git_modified,
                Some(Git::Added) => ui.git_added,
                Some(Git::Deleted) => ui.git_deleted,
                Some(Git::Untracked) => ui.git_untracked,
                Some(Git::Conflict) => ui.git_conflicting,
                Some(Git::Ignored) => ui.git_ignored,
                None => ui.sidebar_fg,
            };
            let chevron = if entry.dir { if e.expanded.contains(&entry.path) { "▾" } else { "▸" } } else { " " };
            let selected = e.selected.as_ref() == Some(&entry.path);
            let line = row![
                Space::new().width(Length::Fixed(8.0 + depth as f32 * 12.0)),
                text(chevron).size(12).color(ui.description).width(Length::Fixed(12.0)),
                text(entry.name.clone()).size(13).color(color)
            ]
            .align_y(Alignment::Center);
            let bg = if selected { Some(if focused { ui.selection_bg } else { ui.inactive_bg }) } else { None };
            let b = button(line).on_press(Message::ExplorerClick(p, entry.path.clone())).padding([2, 0]).width(Length::Fill).style(move |_, status| button::Style {
                background: bg.or(matches!(status, button::Status::Hovered).then_some(ui.inactive_bg)).map(Into::into),
                text_color: ui.sidebar_fg,
                border: Border::default(),
                ..Default::default()
            });
            list = list.push(mouse_area(b).on_right_press(Message::ExplorerMenu(p, entry.path.clone())));
        }
        let name = e.root.file_name().map(|n| n.to_string_lossy().to_uppercase()).unwrap_or_default();
        column![
            self.header(format!("EXPLORADOR · {name}"), focused),
            container(scrollable(list).height(Length::Fill)).height(Length::Fill).style(move |_| container::Style { background: Some(ui.sidebar_bg.into()), ..Default::default() })
        ]
        .into()
    }

    /// Una mitad del editor: la activa (la que recibe el teclado) o la otra de la división.
    fn view_editor_half<'a>(&'a self, p: PaneId, ed: &'a Editor, content: &'a text_editor::Content, d: &'a editor::Doc, active: bool) -> Element<'a, Message> {
        const TOP: f32 = 6.0;
        const LEFT: f32 = 8.0;
        let ui = self.theme.ui;
        let syn = &self.theme.syntax;
        let line_no = syntax::color(syn, "line-number").unwrap_or(ui.description);
        let current_no = syntax::color(syn, "current-line-number").unwrap_or(ui.editor_fg);
        let settings = syntax::Settings { token: d.syntax(), theme: self.theme.id.clone(), font: self.font };
        let id = if active { ed.id.clone() } else { ed.split.as_ref().map_or_else(iced::widget::Id::unique, |s| s.id.clone()) };
        let editor = text_editor(content)
            .id(id)
            .on_action(move |a| if active { Message::EditorAction(p, a) } else { Message::EditorSplitAction(p, a) })
            .highlight_with::<syntax::Highlighter>(settings, |h, _| h.to_format())
            .font(self.font)
            .size(self.font_size)
            .height(Length::Fill)
            .padding(Padding { top: TOP, right: 8.0, bottom: 6.0, left: LEFT })
            .style(move |_, _| text_editor::Style { background: ui.editor_bg.into(), border: Border::default(), placeholder: ui.description, value: ui.editor_fg, selection: ui.selection_bg });
        // Problemas del servidor de lenguaje: marca en el margen y subrayado.
        let diags = self.lsp.diagnostics(&d.path);
        let mut marks: Vec<(usize, Color)> = Vec::new();
        let mut spans = Vec::new();
        let byte = |l: usize, c16: usize| content.line(l).map(|t| lsp::byte_col(&t.text, c16)).unwrap_or(0);
        for g in diags.iter().filter(|g| g.severity <= lsp::Severity::Warning) {
            let color = self.severity_color(g.severity);
            if !marks.iter().any(|(l, _)| *l == g.start.0) {
                marks.push((g.start.0, color));
            }
            spans.push(((g.start.0, byte(g.start.0, g.start.1)), (g.end.0, byte(g.end.0, g.end.1)), color));
        }
        // Los errores, por encima de los avisos.
        spans.sort_by_key(|s| s.2 == self.severity_color(lsp::Severity::Error));
        let numbers = gutter::Gutter::new(content, self.font, self.font_size, self.cell().0, TOP, line_no, current_no, ui.editor_bg).marks(marks);
        let guide = Color { a: 0.18, ..line_no };
        let mut squiggles = gutter::Squiggles::new(content, spans, LEFT, TOP);
        if active {
            squiggles = squiggles.origin(&ed.origin);
        }
        let mut layers = stack![editor, gutter::Guides::new(content, LEFT, TOP, self.cell().0, guide), squiggles];
        if active && !d.extra.is_empty() {
            let sel = Color { a: 0.55, ..ui.selection_bg };
            layers = layers.push(gutter::Carets::new(content, &d.extra, LEFT, TOP, ui.editor_fg, sel));
        }
        if let Some((_, h)) = self.hover.as_ref().filter(|(hp, _)| active && *hp == p) {
            let shown: String = h.lines().take(14).collect::<Vec<_>>().join("\n");
            let card = container(text(shown).size(self.font_size - 1.0).font(self.font).color(ui.quick_fg))
                .padding([6, 10])
                .max_width(720)
                .style(move |_| container::Style { background: Some(ui.quick_bg.into()), border: Border { color: ui.border, width: 1.0, radius: 4.0.into() }, ..Default::default() });
            layers = layers.push(container(card).align_bottom(Length::Fill).align_right(Length::Fill).padding(12));
        }
        let layers: Element<'a, Message> = if active { mouse_area(layers).on_right_press(Message::EditorMenu(p)).into() } else { layers.into() };
        row![numbers, layers].into()
    }

    fn view_editor<'a>(&'a self, p: PaneId, ed: &'a Editor) -> Element<'a, Message> {
        let ui = self.theme.ui;
        let mut tabs = row![].spacing(1);
        for (i, d) in ed.docs.iter().enumerate() {
            let active = i == ed.active;
            let label = row![
                text(d.name()).size(12).color(if active { ui.tab_active_fg } else { ui.tab_fg }),
                button(text(if d.dirty { "●" } else { "×" }).size(12)).on_press(Message::EditorCloseTab(p, i)).padding([0, 4]).style(move |_, _| button::Style { background: None, text_color: ui.tab_fg, ..Default::default() }),
            ]
            .spacing(6)
            .align_y(Alignment::Center);
            tabs = tabs.push(button(label).on_press(Message::EditorTab(p, i)).padding([4, 10]).style(move |_, _| button::Style {
                background: Some(if active { ui.tab_active_bg } else { ui.tab_bg }.into()),
                text_color: ui.tab_fg,
                ..Default::default()
            }));
        }
        let strip = container(scrollable(tabs).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(2).scroller_width(2))))
            .width(Length::Fill)
            .style(move |_| container::Style { background: Some(ui.tabs_bg.into()), ..Default::default() });
        let body: Element<'a, Message> = match ed.doc() {
            Some(d) => {
                let active = self.view_editor_half(p, ed, &d.content, d, true);
                let other = ed.split.as_ref().and_then(|s| ed.docs.iter().find(|x| x.path == s.path).map(|od| (s, od)));
                match other {
                    Some((s, od)) => {
                        let passive = self.view_editor_half(p, ed, &s.content, od, false);
                        let line = container(Space::new()).style(move |_| container::Style { background: Some(ui.border.into()), ..Default::default() });
                        let (first, second) = if s.active_first { (active, passive) } else { (passive, active) };
                        if s.vertical {
                            column![first, line.width(Length::Fill).height(1), second].into()
                        } else {
                            row![first, line.height(Length::Fill).width(1), second].into()
                        }
                    }
                    None => active,
                }
            }
            None => container(
                column![
                    text("vkTERM").size(28).color(ui.description),
                    text("⌘P abrir archivo · ⌘N archivo nuevo · ⌘⇧P órdenes").size(12).color(ui.description),
                    text("⌘B explorador · ⌘J Shell · ⌥⌘B agentes · ⌘K F cerrar la carpeta").size(12).color(ui.description),
                ]
                .spacing(8)
                .align_x(Alignment::Center),
            )
            .center(Length::Fill)
            .style(move |_| container::Style { background: Some(ui.editor_bg.into()), ..Default::default() })
            .into(),
        };
        column![strip, body].into()
    }

    fn view_tabs(&self) -> Element<'_, Message> {
        let ui = self.theme.ui;
        let m = self.model.borrow();
        let mut tabs = row![].spacing(1).align_y(Alignment::Center);
        let window = m.tabs.get(m.active).map_or(m.window, |t| t.window);
        for i in m.tabs_of(window) {
            let t = &m.tabs[i];
            let active = i == m.active;
            let icon = if t.ide().is_some() { "▣ " } else { "❯ " };
            let label = row![
                text(format!("{icon}{}", self.tab_title(t))).size(12).color(if active { ui.tab_active_fg } else { ui.tab_fg }),
                button(text("×").size(12)).on_press(Message::CloseTab(i)).padding([0, 4]).style(move |_, _| button::Style { background: None, text_color: ui.tab_fg, ..Default::default() }),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            tabs = tabs.push(button(label).on_press(Message::SelectTab(i)).padding([5, 12]).style(move |_, _| button::Style {
                background: Some(if active { ui.tab_active_bg } else { ui.tab_bg }.into()),
                text_color: ui.tab_fg,
                ..Default::default()
            }));
        }
        tabs = tabs.push(button(text("+").size(14)).on_press(Message::Run(Command::NewTab)).padding([3, 10]).style(move |_, _| button::Style { background: None, text_color: ui.tab_fg, ..Default::default() }));
        container(scrollable(tabs).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(2).scroller_width(2))))
            .width(Length::Fill)
            .style(move |_| container::Style { background: Some(ui.tabs_bg.into()), ..Default::default() })
            .into()
    }

    fn view_status(&self) -> Element<'_, Message> {
        let ui = self.theme.ui;
        let m = self.model.borrow();
        let mut left = row![container(text("⌨ vkTERM").size(11).color(ui.status_item_fg)).padding([2, 8]).style(move |_| container::Style { background: Some(ui.status_item_bg.into()), ..Default::default() })]
            .spacing(12)
            .align_y(Alignment::Center);
        if let Some(ide) = m.tab().and_then(|t| t.ide()) {
            let name = ide.folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| short_path(&ide.folder));
            left = left.push(text(format!("📁 {name}")).size(11).color(ui.status_fg).wrapping(iced::widget::text::Wrapping::None));
            if let Some(View::Explorer(e)) = self.views.get(&ide.explorer) {
                if let Some(b) = &e.git.branch {
                    let mut s = format!("⎇ {b}{}", if e.git.dirty { "*" } else { "" });
                    if e.git.behind > 0 {
                        s.push_str(&format!(" ↓{}", e.git.behind));
                    }
                    if e.git.ahead > 0 {
                        s.push_str(&format!(" ↑{}", e.git.ahead));
                    }
                    left = left.push(text(s).size(11).color(ui.status_fg).wrapping(iced::widget::text::Wrapping::None));
                }
                let conflicts = e.git.files.values().filter(|s| **s == Git::Conflict).count();
                if conflicts > 0 {
                    left = left.push(text(format!("⚠ fusión: {conflicts} conflicto{}", if conflicts == 1 { "" } else { "s" })).size(11).color(ui.warning));
                } else if let Some(c) = &e.scm.status.compare {
                    // El aviso de antes de fusionar, como en la 0.6.
                    let n = e.scm.status.count(scm::Group::Compare);
                    if n > 0 {
                        left = left.push(text(format!("⚠ {n} conflicto{} con {}", if n == 1 { "" } else { "s" }, c.target)).size(11).color(ui.warning));
                    }
                }
            }
        }
        if let Some(ide) = m.tab().and_then(|t| t.ide()) {
            if let Some(View::Editor(ed)) = self.views.get(&ide.editor) {
                if let Some(d) = ed.doc() {
                    let diags = self.lsp.diagnostics(&d.path);
                    let errors = diags.iter().filter(|g| g.severity == lsp::Severity::Error).count();
                    let warnings = diags.iter().filter(|g| g.severity == lsp::Severity::Warning).count();
                    if errors + warnings > 0 {
                        left = left.push(text(format!("⊗ {errors}  ⚠ {warnings}")).size(11).color(ui.status_fg).wrapping(iced::widget::text::Wrapping::None));
                    }
                    // El problema de la línea del cursor, como en Micro.
                    let line = d.content.cursor().position.line;
                    if let Some(g) = diags.iter().filter(|g| g.start.0 <= line && line <= g.end.0 && g.severity <= lsp::Severity::Warning).min_by_key(|g| g.severity) {
                        let msg: String = g.message.lines().next().unwrap_or("").chars().take(140).collect();
                        left = left.push(text(msg).size(11).color(self.severity_color(g.severity)).wrapping(iced::widget::text::Wrapping::None));
                    }
                }
            }
            if let Some(st) = self.lsp.status(&ide.folder) {
                left = left.push(text(st).size(11).color(ui.status_fg).wrapping(iced::widget::text::Wrapping::None));
            }
        }
        if m.pending_sequence() {
            left = left.push(text("⌘K…").size(11).color(ui.highlight));
        }
        let mut right = row![].spacing(14).align_y(Alignment::Center);
        let nowrap = iced::widget::text::Wrapping::None;
        if let Some((n, _)) = &self.notice {
            // Un aviso largo no debe tapar lo de la izquierda.
            let n: String = if n.chars().count() > 90 { n.chars().take(89).chain(['…']).collect() } else { n.clone() };
            right = right.push(text(n).size(11).color(ui.highlight).wrapping(nowrap));
        }
        right = right.push(text(format!("{} {}", self.settings.font_family, self.font_size)).size(11).color(ui.status_fg).wrapping(nowrap));
        right = right.push(text(self.theme.name.clone()).size(11).color(ui.status_fg).wrapping(nowrap));
        right = right.push(text("⌘⇧P órdenes").size(11).color(ui.status_fg).wrapping(nowrap));
        container(row![left, Space::new().width(Length::Fill), right].align_y(Alignment::Center))
            .padding([2, 8])
            .height(Length::Fixed(22.0))
            .clip(true)
            .width(Length::Fill)
            .style(move |_| container::Style { background: Some(ui.status_bg.into()), ..Default::default() })
            .into()
    }

    fn view_palette<'a>(&'a self, p: &'a Palette) -> Element<'a, Message> {
        let ui = self.theme.ui;
        let input = text_input(p.kind.placeholder(), &p.query).id(p.input.clone()).on_input(Message::PaletteQuery).on_submit(Message::PaletteAccept).padding(8).size(14).style(move |_, _| text_input::Style {
            background: ui.bg.into(),
            border: Border { color: ui.focus, width: 1.0, radius: 3.0.into() },
            icon: ui.fg,
            placeholder: ui.description,
            value: ui.quick_fg,
            selection: ui.selection_bg,
        });
        let start = p.selected.saturating_sub(11);
        let mut list = column![].spacing(0);
        for (pos, (i, _)) in p.shown.iter().enumerate().skip(start).take(14) {
            let item = &p.items[*i];
            let sel = pos == p.selected;
            let fg = if sel { ui.quick_selection_fg } else { ui.quick_fg };
            let line = row![text(item.label.clone()).size(13).color(fg), Space::new().width(Length::Fill), text(item.detail.clone()).size(11).color(ui.description)].align_y(Alignment::Center);
            list = list.push(button(line).on_press(Message::PaletteClick(pos)).padding([5, 10]).width(Length::Fill).style(move |_, _| button::Style {
                background: sel.then_some(ui.quick_selection_bg.into()),
                text_color: fg,
                ..Default::default()
            }));
        }
        if p.shown.is_empty() {
            list = list.push(container(text("Sin resultados").size(12).color(ui.description)).padding(10));
        }
        let panel = container(column![input, list].spacing(6)).padding(8).width(Length::Fixed(640.0)).style(move |_| container::Style {
            background: Some(ui.quick_bg.into()),
            border: Border { color: ui.border, width: 1.0, radius: 6.0.into() },
            shadow: iced::Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.45), offset: iced::Vector::new(0.0, 6.0), blur_radius: 18.0 },
            ..Default::default()
        });
        mouse_area(container(column![Space::new().height(Length::Fixed(60.0)), mouse_area(panel).on_press(Message::PaletteMove(0))]).center_x(Length::Fill).height(Length::Fill))
            .on_press(Message::PaletteClose)
            .into()
    }

    fn view_dialog<'a>(&'a self, d: &'a Dialog) -> Element<'a, Message> {
        let ui = self.theme.ui;
        let mut buttons = row![button(text("Cancelar").size(13)).on_press(Message::Dialog(false)).padding([5, 14])].spacing(10);
        for (i, (label, key, _)) in d.others.iter().enumerate() {
            buttons = buttons.push(button(text(format!("{label} ({})", key.to_uppercase())).size(13)).on_press(Message::DialogOther(i)).padding([5, 14]));
        }
        let buttons = buttons.push(
            button(text(d.confirm.clone()).size(13)).on_press(Message::Dialog(true)).padding([5, 14]).style(move |_, _| button::Style {
                background: Some(ui.error.into()),
                text_color: Color::WHITE,
                border: Border { radius: 3.0.into(), ..Border::default() },
                ..Default::default()
            }),
        );
        let hint = if d.others.is_empty() { "Enter confirmar · Esc cancelar" } else { "Enter el botón de color · la letra entre paréntesis · Esc cancelar" };
        // Una a una: abajo y sin oscurecer, para ver la coincidencia en el editor.
        let low = matches!(d.action, DialogAction::ReplaceOne(..));
        let panel = container(column![text(d.text.clone()).size(14).color(ui.fg), text(hint).size(11).color(ui.description), buttons].spacing(14))
            .padding(18)
            .width(Length::Fixed(if d.others.is_empty() { 460.0 } else { 600.0 }))
            .style(move |_| container::Style {
                background: Some(ui.quick_bg.into()),
                border: Border { color: ui.border, width: 1.0, radius: 6.0.into() },
                shadow: iced::Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.5), offset: iced::Vector::new(0.0, 6.0), blur_radius: 20.0 },
                ..Default::default()
            });
        if low {
            return container(panel).width(Length::Fill).height(Length::Fill).align_x(iced::alignment::Horizontal::Center).align_y(iced::alignment::Vertical::Bottom).padding(40).into();
        }
        container(panel).center(Length::Fill).style(|_| container::Style { background: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.35).into()), ..Default::default() }).into()
    }
}

/// La ruta con `~` en vez de la carpeta personal.
pub fn short_path(p: &Path) -> String {
    match std::env::var_os("HOME").map(PathBuf::from).and_then(|h| p.strip_prefix(&h).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => p.display().to_string(),
    }
}

/// Todas las órdenes, en el orden de la paleta.
fn all_commands() -> Vec<Command> {
    use vkterm_model::Dir;
    let mut v = vec![
        Command::NewTab,
        Command::CloseTab,
        Command::NextTab,
        Command::PrevTab,
        Command::SplitRight,
        Command::SplitDown,
        Command::Close,
        Command::FocusNext,
        Command::FocusPrev,
        Command::FocusDir(Dir::Left),
        Command::FocusDir(Dir::Right),
        Command::FocusDir(Dir::Up),
        Command::FocusDir(Dir::Down),
    ];
    v.extend((1..=5).map(Command::FocusZone));
    v.extend([
        Command::ToggleExplorer,
        Command::ToggleShell,
        Command::ToggleAgents,
        Command::QuickOpen,
        Command::SearchFiles,
        Command::OpenRecent,
        Command::GitChanges,
        Command::GitStageAll,
        Command::GitCommit,
        Command::GitPush,
        Command::GitPull,
        Command::GitSync,
        Command::GitFetch,
        Command::GitUnstageAll,
        Command::GitCompareBranch,
        Command::GitAbortMerge,
        Command::GitRefresh,
        Command::GitFileHistory,
        Command::GitBlame,
        Command::GitInit,
        Command::ShowExplorer,
        Command::GoToDefinition,
        Command::ShowHover,
        Command::FindReferences,
        Command::TriggerSuggest,
        Command::RenameSymbol,
        Command::FormatDocument,
        Command::GoToSymbol,
        Command::EditorGotoLine,
        Command::EditorReplace,
        Command::EditorSplitRight,
        Command::EditorSplitDown,
        Command::EditorUnsplit,
        Command::ReplaceInFiles,
        Command::ExplorerMenu,
        Command::FindNext,
        Command::FindPrev,
        Command::ToggleAutosave,
        Command::EditorAddNextOccurrence,
        Command::EditorSelectAllOccurrences,
        Command::EditorPrevTab,
        Command::EditorNextTab,
        Command::ZoomPane,
        Command::CopyHistory,
        Command::EditorToggleComment,
        Command::EditorSelectLine,
        Command::EditorDeleteLine,
        Command::EditorMoveLineUp,
        Command::EditorMoveLineDown,
        Command::EditorCopyLineUp,
        Command::EditorCopyLineDown,
        Command::EditorIndent,
        Command::EditorOutdent,
        Command::NextProblem,
        Command::PrevProblem,
        Command::NewFile,
        Command::Save,
        Command::Undo,
        Command::Redo,
        Command::CloseFolder,
        Command::Copy,
        Command::Paste,
        Command::SelectAll,
        Command::ClearScreen,
        Command::ScrollPageUp,
        Command::ScrollPageDown,
        Command::ScrollTop,
        Command::ScrollBottom,
        Command::PickTheme,
        Command::PickFont,
        Command::FontBigger,
        Command::FontSmaller,
        Command::FontReset,
        Command::ShowShortcuts,
        Command::Quit,
    ]);
    v
}

/// Los atajos de edición de líneas, con el foco en el editor.
fn editor_shortcut(ev: &KeyEvent) -> Option<Command> {
    let mods = ev.mods.minus(Mods::LOCKS);
    let ch = ev.unshifted.or(ev.code.base_layout_char()).and_then(|c| c.to_lowercase().next());
    let (cmd, alt, shift, ctrl) = (Mods::SUPER, Mods::ALT, Mods::SHIFT, Mods::CTRL);
    Some(match (mods, ev.code, ch) {
        (m, Code::ArrowUp, _) if m == alt => Command::EditorMoveLineUp,
        (m, Code::ArrowDown, _) if m == alt => Command::EditorMoveLineDown,
        (m, Code::ArrowUp, _) if m == alt | shift => Command::EditorCopyLineUp,
        (m, Code::ArrowDown, _) if m == alt | shift => Command::EditorCopyLineDown,
        (m, Code::ArrowUp, _) if m == cmd => Command::EditorDocStart,
        (m, Code::ArrowDown, _) if m == cmd => Command::EditorDocEnd,
        // ⌘/ (en el teclado español, ⌘⇧7).
        (m, _, Some('/')) if m == cmd => Command::EditorToggleComment,
        (m, _, Some('7')) if m == cmd | shift => Command::EditorToggleComment,
        (m, _, Some('l')) if m == cmd => Command::EditorSelectLine,
        (m, _, Some('k')) if m == cmd | shift => Command::EditorDeleteLine,
        (m, _, Some(']')) if m == cmd => Command::EditorIndent,
        (m, _, Some('[')) if m == cmd => Command::EditorOutdent,
        (m, _, Some('g')) if m == ctrl => Command::EditorGotoLine,
        (m, _, Some('f')) if m == cmd | alt => Command::EditorReplace,
        (m, _, Some('d')) if m == cmd => Command::EditorAddNextOccurrence,
        (m, _, Some('l')) if m == cmd | shift => Command::EditorSelectAllOccurrences,
        _ => return None,
    })
}
