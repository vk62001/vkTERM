//! `vkterm-model`: la única autoridad de vkTERM 2 sobre las pestañas, la disposición de
//! los paneles, el foco, el modo de cada pestaña (terminal o IDE) y los atajos.
//!
//! Es puro: `(estado, entrada) → efectos`, sin E/S. No sabe de PTY, motores ni
//! interfaces; la app aplica los efectos (lanzar o cerrar un terminal, copiar…) y le
//! avisa de lo que pasa fuera (un programa terminó, se pidió abrir una carpeta).

pub mod keymap;
pub mod layout;

use std::path::{Path, PathBuf};

pub use keymap::{Binding, Chord, KeySpec, Keymap};
pub use layout::{Axis, Dir, Layout, Rect, Shape, SplitTag};
use vkterm_term::key::{Action, Code, KeyEvent, Mods};

pub type PaneId = u64;
pub type TabId = u64;
/// Ventana de la app (0 la primera). Cada pestaña es de una ventana.
pub type WinId = u32;

/// Qué es cada panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// Terminal del modo terminal.
    Terminal,
    Explorer,
    Editor,
    /// Shell del IDE (abajo).
    Shell,
    Claude,
    Codex,
}

impl Role {
    pub fn is_terminal(self) -> bool {
        matches!(self, Role::Terminal | Role::Shell | Role::Claude | Role::Codex)
    }

    /// Programa de los agentes; la shell y los terminales lanzan la del usuario.
    pub fn command(self) -> Option<&'static str> {
        match self {
            Role::Claude => Some("claude"),
            Role::Codex => Some("codex"),
            _ => None,
        }
    }
}

/// Todo lo que la app puede pedir con un atajo, la paleta o un menú.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    NewTab,
    CloseTab,
    NextTab,
    PrevTab,
    SelectTab(u8),
    SplitRight,
    SplitDown,
    /// ⌘W: cierra lo que tiene el foco (pestaña del editor, panel o zona del IDE).
    Close,
    FocusDir(Dir),
    FocusNext,
    FocusPrev,
    /// ⌘1–⌘5 en el IDE: explorador, editor, Shell, Claude, Codex.
    FocusZone(u8),
    ToggleExplorer,
    ToggleShell,
    ToggleAgents,
    /// ⌘K F: vuelve a dejar la pestaña como estaba antes del IDE.
    CloseFolder,
    Copy,
    Paste,
    SelectAll,
    ClearScreen,
    FontBigger,
    FontSmaller,
    FontReset,
    Find,
    CommandPalette,
    QuickOpen,
    OpenRecent,
    PickTheme,
    PickFont,
    ShowShortcuts,
    Save,
    NewFile,
    Undo,
    Redo,
    ScrollPageUp,
    ScrollPageDown,
    ScrollTop,
    ScrollBottom,
    /// Lanzar el programa parado del panel con el foco (agente o Shell del IDE).
    StartProgram,
    SearchFiles,
    GitChanges,
    GitStageAll,
    GitCommit,
    GitPush,
    GitPull,
    /// ⌘⇧N: una ventana nueva con un terminal.
    NewWindow,
    /// Edición de líneas en el editor (solo con el foco en él), como en VS Code.
    EditorToggleComment,
    EditorIndent,
    EditorOutdent,
    EditorSelectLine,
    EditorDeleteLine,
    /// ⌘X en el editor: lo seleccionado (en todos los cursores) o, sin selección, la línea.
    EditorCutLine,
    /// Guardar solos los archivos al dejar de escribir (se recuerda).
    ToggleAutosave,
    EditorMoveLineUp,
    EditorMoveLineDown,
    EditorCopyLineUp,
    EditorCopyLineDown,
    EditorGotoLine,
    EditorDocStart,
    EditorDocEnd,
    /// ⌘⌥← / ⌘⌥→ en el IDE: pestaña anterior o siguiente del editor.
    EditorPrevTab,
    EditorNextTab,
    /// ⌥⌘F: reemplazar en el archivo.
    EditorReplace,
    /// «Editor: dividir»: el archivo en dos mitades, lado a lado o una encima de otra.
    EditorSplitRight,
    EditorSplitDown,
    EditorUnsplit,
    /// ⌘.: el menú del clic derecho del explorador, con el teclado.
    ExplorerMenu,
    /// Reemplazar en todos los archivos de la carpeta (pregunta antes).
    ReplaceInFiles,
    /// ⌘G / ⌘⇧G: siguiente o anterior coincidencia de la búsqueda (la abre con la última).
    FindNext,
    FindPrev,
    /// ⌘D: un cursor más en la siguiente aparición de la selección.
    EditorAddNextOccurrence,
    /// ⌘⇧L: un cursor en cada aparición.
    EditorSelectAllOccurrences,
    /// Esc con varios cursores: solo el principal.
    EditorSingleCursor,
    /// ⌘K Z: el panel con el foco ocupa toda la pestaña (otra vez, vuelve).
    ZoomPane,
    /// ⌘K ⌘C: copiar todo el historial del terminal con el foco.
    CopyHistory,
    GitUnstageAll,
    /// Bajar y luego subir.
    GitSync,
    GitFetch,
    GitCompareBranch,
    GitAbortMerge,
    GitRefresh,
    GitFileHistory,
    GitBlame,
    GitInit,
    /// ⌘⇧E: la barra lateral vuelve al explorador (⌃⇧G la pone en control de código fuente).
    ShowExplorer,
    /// F12: ir a la definición (servidor de lenguaje).
    GoToDefinition,
    /// ⌘K ⌘I: información del símbolo bajo el cursor.
    ShowHover,
    /// ⇧F12 referencias, ⌘I sugerencias, ⌘K ⌘R cambiar el nombre, ⌘K ⌘F formato, ⌘⇧O
    /// símbolos del archivo.
    FindReferences,
    TriggerSuggest,
    RenameSymbol,
    FormatDocument,
    GoToSymbol,
    /// F8 / ⇧F8: siguiente o anterior error o aviso del archivo.
    NextProblem,
    PrevProblem,
    Quit,
}

impl Command {
    /// Nombre para la paleta de órdenes y la ventana de atajos.
    pub fn label(&self) -> String {
        use Command::*;
        match self {
            NewTab => "Nueva pestaña".into(),
            CloseTab => "Cerrar pestaña".into(),
            NextTab => "Pestaña siguiente".into(),
            PrevTab => "Pestaña anterior".into(),
            SelectTab(n) => format!("Ir a la pestaña {n}"),
            SplitRight => "Dividir a la derecha".into(),
            SplitDown => "Dividir hacia abajo".into(),
            Close => "Cerrar".into(),
            FocusDir(Dir::Left) => "Foco al panel de la izquierda".into(),
            FocusDir(Dir::Right) => "Foco al panel de la derecha".into(),
            FocusDir(Dir::Up) => "Foco al panel de arriba".into(),
            FocusDir(Dir::Down) => "Foco al panel de abajo".into(),
            FocusNext => "Panel siguiente".into(),
            FocusPrev => "Panel anterior".into(),
            FocusZone(1) => "Foco: explorador".into(),
            FocusZone(2) => "Foco: editor".into(),
            FocusZone(3) => "Foco: Shell".into(),
            FocusZone(4) => "Foco: Claude Code".into(),
            FocusZone(5) => "Foco: Codex".into(),
            FocusZone(n) => format!("Foco: zona {n}"),
            ToggleExplorer => "Mostrar u ocultar el explorador".into(),
            ToggleShell => "Mostrar u ocultar la Shell".into(),
            ToggleAgents => "Mostrar u ocultar los agentes".into(),
            CloseFolder => "Cerrar la carpeta".into(),
            Copy => "Copiar".into(),
            Paste => "Pegar".into(),
            SelectAll => "Seleccionar todo".into(),
            ClearScreen => "Limpiar el terminal".into(),
            FontBigger => "Aumentar la letra".into(),
            FontSmaller => "Reducir la letra".into(),
            FontReset => "Tamaño de letra normal".into(),
            Find => "Buscar".into(),
            CommandPalette => "Paleta de órdenes".into(),
            QuickOpen => "Abrir archivo…".into(),
            OpenRecent => "Abrir carpeta reciente…".into(),
            PickTheme => "Tema de color…".into(),
            PickFont => "Fuente…".into(),
            ShowShortcuts => "Atajos de teclado".into(),
            Save => "Guardar".into(),
            NewFile => "Archivo nuevo".into(),
            Undo => "Deshacer".into(),
            Redo => "Rehacer".into(),
            ScrollPageUp => "Historial: página arriba".into(),
            ScrollPageDown => "Historial: página abajo".into(),
            ScrollTop => "Historial: principio".into(),
            ScrollBottom => "Historial: final".into(),
            StartProgram => "Iniciar el programa del panel".into(),
            SearchFiles => "Buscar en los archivos".into(),
            GitChanges => "Ver: control de código fuente".into(),
            GitStageAll => "Git: preparar todos los cambios".into(),
            GitCommit => "Git: confirmar (commit)…".into(),
            GitPush => "Git: subir (push)".into(),
            GitPull => "Git: bajar (pull)".into(),
            NewWindow => "Nueva ventana".into(),
            EditorToggleComment => "Editor: comentar o descomentar".into(),
            EditorIndent => "Editor: aumentar la sangría".into(),
            EditorOutdent => "Editor: reducir la sangría".into(),
            EditorSelectLine => "Editor: seleccionar la línea".into(),
            EditorDeleteLine => "Editor: borrar la línea".into(),
            EditorCutLine => "Editor: cortar".into(),
            ToggleAutosave => "Archivo: activar o desactivar el autoguardado".into(),
            EditorMoveLineUp => "Editor: subir la línea".into(),
            EditorMoveLineDown => "Editor: bajar la línea".into(),
            EditorCopyLineUp => "Editor: duplicar la línea hacia arriba".into(),
            EditorCopyLineDown => "Editor: duplicar la línea hacia abajo".into(),
            EditorGotoLine => "Editor: ir a la línea…".into(),
            EditorDocStart => "Editor: principio del archivo".into(),
            EditorDocEnd => "Editor: fin del archivo".into(),
            EditorPrevTab => "Editor: pestaña anterior".into(),
            EditorNextTab => "Editor: pestaña siguiente".into(),
            EditorReplace => "Editor: reemplazar en el archivo…".into(),
            FindNext => "Buscar: siguiente coincidencia".into(),
            EditorSplitRight => "Editor: dividir a la derecha".into(),
            EditorSplitDown => "Editor: dividir hacia abajo".into(),
            EditorUnsplit => "Editor: quitar la división".into(),
            ReplaceInFiles => "Buscar: reemplazar en los archivos…".into(),
            ExplorerMenu => "Explorador: menú de lo seleccionado".into(),
            FindPrev => "Buscar: coincidencia anterior".into(),
            EditorAddNextOccurrence => "Editor: añadir la siguiente aparición (multicursor)".into(),
            EditorSelectAllOccurrences => "Editor: seleccionar todas las apariciones".into(),
            EditorSingleCursor => "Editor: un solo cursor".into(),
            ZoomPane => "Ver: ampliar o restaurar el panel".into(),
            CopyHistory => "Ver: copiar todo el historial del panel".into(),
            GitUnstageAll => "Git: quitar todos los cambios preparados".into(),
            GitSync => "Git: sincronizar (pull y push)".into(),
            GitFetch => "Git: traer las ramas remotas (fetch)".into(),
            GitCompareBranch => "Git: comparar con otra rama…".into(),
            GitAbortMerge => "Git: abortar la fusión".into(),
            GitRefresh => "Git: actualizar".into(),
            GitFileHistory => "Git: historial del archivo".into(),
            GitBlame => "Git: blame del archivo".into(),
            GitInit => "Git: iniciar repositorio".into(),
            ShowExplorer => "Ver: explorador".into(),
            GoToDefinition => "Lenguaje: ir a la definición".into(),
            ShowHover => "Lenguaje: información del símbolo".into(),
            FindReferences => "Lenguaje: buscar todas las referencias".into(),
            TriggerSuggest => "Lenguaje: sugerencias".into(),
            RenameSymbol => "Lenguaje: cambiar el nombre del símbolo…".into(),
            FormatDocument => "Lenguaje: dar formato al documento".into(),
            GoToSymbol => "Lenguaje: ir a un símbolo del archivo…".into(),
            NextProblem => "Lenguaje: siguiente problema".into(),
            PrevProblem => "Lenguaje: problema anterior".into(),
            Quit => "Salir".into(),
        }
    }
}

/// De dónde sale la carpeta de un terminal nuevo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cwd {
    Home,
    /// La carpeta actual de otro panel (si es un terminal vivo).
    SameAs(PaneId),
    Folder(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Lanzar el programa de un panel de terminal.
    Spawn { pane: PaneId, role: Role, cwd: Cwd },
    /// Un panel desapareció: cerrar su terminal o su vista.
    Close { pane: PaneId },
    /// Crear la vista de un panel que no es un terminal (explorador o editor).
    Open { pane: PaneId, role: Role, folder: PathBuf },
    FocusChanged { pane: PaneId },
    /// Órdenes que ejecuta la app con el panel que tiene el foco.
    Ui(Command),
    Notice(String),
    /// Abrir o cerrar la ventana del sistema de una ventana del modelo.
    OpenWindow(WinId),
    CloseWindow(WinId),
    Quit,
}

/// El modo IDE de una pestaña: cinco zonas como VS Code.
#[derive(Clone, Debug, PartialEq)]
pub struct Ide {
    pub folder: PathBuf,
    pub explorer: PaneId,
    pub editor: PaneId,
    pub shell: PaneId,
    pub claude: PaneId,
    pub codex: PaneId,
    pub show_explorer: bool,
    pub show_shell: bool,
    pub show_agents: bool,
    /// Proporción de cada división (explorador | resto, centro | agentes, editor / Shell,
    /// Claude / Codex).
    pub ratios: [f32; 4],
    /// La disposición de terminales de la pestaña antes de abrir la carpeta, intacta.
    pub saved: Layout,
    pub saved_focus: PaneId,
}

impl Ide {
    pub fn layout(&self) -> Layout {
        let center = if self.show_shell {
            Layout::split(Axis::Column, self.ratios[2], SplitTag::Ide(2), Layout::Pane(self.editor), Layout::Pane(self.shell))
        } else {
            Layout::Pane(self.editor)
        };
        let mid = if self.show_agents {
            let right = Layout::split(Axis::Column, self.ratios[3], SplitTag::Ide(3), Layout::Pane(self.claude), Layout::Pane(self.codex));
            Layout::split(Axis::Row, self.ratios[1], SplitTag::Ide(1), center, right)
        } else {
            center
        };
        if self.show_explorer {
            Layout::split(Axis::Row, self.ratios[0], SplitTag::Ide(0), Layout::Pane(self.explorer), mid)
        } else {
            mid
        }
    }

    fn zones(&self) -> [PaneId; 5] {
        [self.explorer, self.editor, self.shell, self.claude, self.codex]
    }

    fn visible(&self, pane: PaneId) -> bool {
        if pane == self.explorer {
            self.show_explorer
        } else if pane == self.shell {
            self.show_shell
        } else if pane == self.claude || pane == self.codex {
            self.show_agents
        } else {
            pane == self.editor
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
    Terminal(Layout),
    Ide(Box<Ide>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub id: TabId,
    pub mode: Mode,
    pub focus: PaneId,
    pub window: WinId,
}

impl Tab {
    /// La disposición visible.
    pub fn layout(&self) -> Layout {
        match &self.mode {
            Mode::Terminal(l) => l.clone(),
            Mode::Ide(ide) => ide.layout(),
        }
    }

    pub fn ide(&self) -> Option<&Ide> {
        match &self.mode {
            Mode::Ide(i) => Some(i),
            Mode::Terminal(_) => None,
        }
    }

    /// Todos los paneles de la pestaña, visibles o no (los guardados del IDE incluidos).
    pub fn all_panes(&self) -> Vec<PaneId> {
        match &self.mode {
            Mode::Terminal(l) => l.panes(),
            Mode::Ide(ide) => {
                let mut v = ide.zones().to_vec();
                v.extend(ide.saved.panes());
                v
            }
        }
    }
}

pub struct Model {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub keymap: Keymap,
    next_id: u64,
    roles: std::collections::HashMap<PaneId, Role>,
    /// Paneles de terminal con un programa vivo.
    live: std::collections::HashSet<PaneId>,
    pending: Option<Chord>,
    /// La ventana activa (la de la pestaña activa) y la pestaña que recuerda cada una.
    pub window: WinId,
    next_window: WinId,
    last_active: std::collections::HashMap<WinId, TabId>,
}

/// Qué hacer con una tecla.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyResult {
    /// Es un atajo: ejecutar esta orden.
    Run(Command),
    /// La tecla no va a ningún sitio (primera mitad de una secuencia, segunda sin pareja).
    Swallow,
    /// Combinación con el modificador de acciones sin asignar: nunca va a un terminal; el
    /// editor sí la usa (⌘←, ⌘⌫…).
    Unbound,
    /// Al componente con el foco (terminal, editor, explorador).
    Pass,
}

impl Model {
    pub fn new(keymap: Keymap) -> Model {
        Model {
            tabs: Vec::new(),
            active: 0,
            keymap,
            next_id: 1,
            roles: Default::default(),
            live: Default::default(),
            pending: None,
            window: 0,
            next_window: 1,
            last_active: Default::default(),
        }
    }

    /// La pestaña activa pasa a ser `i` (y su ventana, la activa).
    pub fn set_active(&mut self, i: usize) {
        if let Some(t) = self.tabs.get(i) {
            self.active = i;
            self.window = t.window;
            self.last_active.insert(t.window, t.id);
        }
    }

    /// Las pestañas de una ventana, en orden.
    pub fn tabs_of(&self, w: WinId) -> Vec<usize> {
        (0..self.tabs.len()).filter(|&i| self.tabs[i].window == w).collect()
    }

    /// La pestaña que se ve en una ventana.
    pub fn active_of(&self, w: WinId) -> Option<usize> {
        let own = self.tabs_of(w);
        self.last_active.get(&w).and_then(|id| own.iter().copied().find(|&i| self.tabs[i].id == *id)).or(own.first().copied())
    }

    /// Las ventanas con alguna pestaña.
    pub fn windows(&self) -> Vec<WinId> {
        let mut v: Vec<WinId> = Vec::new();
        for t in &self.tabs {
            if !v.contains(&t.window) {
                v.push(t.window);
            }
        }
        v
    }

    /// El sistema dio el foco a otra ventana.
    pub fn set_window(&mut self, w: WinId) -> Vec<Effect> {
        let mut fx = Vec::new();
        if let Some(i) = self.active_of(w) {
            if i != self.active || self.window != w {
                self.set_active(i);
                self.focused(&mut fx);
            }
        }
        fx
    }

    /// Las pestañas que se crean a partir de ahora van a la ventana `w` (reabrir la sesión).
    pub fn use_window(&mut self, w: WinId) {
        self.window = w;
        self.next_window = self.next_window.max(w + 1);
    }

    /// Clic en una pestaña.
    pub fn select_tab(&mut self, i: usize) -> Vec<Effect> {
        let mut fx = Vec::new();
        if i < self.tabs.len() && i != self.active {
            self.set_active(i);
            self.focused(&mut fx);
        }
        fx
    }

    /// El botón de cerrar de una ventana: se cierran sus pestañas.
    pub fn close_window(&mut self, w: WinId) -> Vec<Effect> {
        let mut fx = Vec::new();
        while let Some(&i) = self.tabs_of(w).first() {
            self.close_tab(i, &mut fx);
            if fx.contains(&Effect::Quit) {
                break;
            }
        }
        fx
    }

    fn id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn new_pane(&mut self, role: Role) -> PaneId {
        let id = self.id();
        self.roles.insert(id, role);
        id
    }

    pub fn role(&self, pane: PaneId) -> Option<Role> {
        self.roles.get(&pane).copied()
    }

    pub fn is_live(&self, pane: PaneId) -> bool {
        self.live.contains(&pane)
    }

    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    /// El panel con el foco de la pestaña activa.
    pub fn focus(&self) -> Option<PaneId> {
        self.tab().map(|t| t.focus)
    }

    pub fn tab_of(&self, pane: PaneId) -> Option<usize> {
        self.tabs.iter().position(|t| t.all_panes().contains(&pane))
    }

    pub fn pending_sequence(&self) -> bool {
        self.pending.is_some()
    }

    /// Primera pestaña de la app.
    pub fn start(&mut self, cwd: Cwd) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.open_tab(cwd, &mut fx);
        fx
    }

    fn open_tab(&mut self, cwd: Cwd, fx: &mut Vec<Effect>) {
        let pane = self.new_pane(Role::Terminal);
        let id = self.id();
        // Detrás de la activa si es de esta ventana; si no (ventana nueva), al final.
        let at = if self.tabs.get(self.active).is_some_and(|t| t.window == self.window) { self.active + 1 } else { self.tabs.len() };
        self.tabs.insert(at, Tab { id, mode: Mode::Terminal(Layout::Pane(pane)), focus: pane, window: self.window });
        self.set_active(at);
        self.live.insert(pane);
        fx.push(Effect::Spawn { pane, role: Role::Terminal, cwd });
        fx.push(Effect::FocusChanged { pane });
    }

    /// Reabre al final una pestaña guardada, con un terminal nuevo en la carpeta de cada
    /// panel. `focus` es el panel con el foco, en el orden de `panes()`.
    pub fn reopen_tab(&mut self, shape: &Shape, focus: usize) -> Vec<Effect> {
        let mut fx = Vec::new();
        let layout = self.build(shape, &mut fx);
        let panes = layout.panes();
        let focus = panes[focus.min(panes.len() - 1)];
        let id = self.id();
        self.tabs.push(Tab { id, mode: Mode::Terminal(layout), focus, window: self.window });
        self.set_active(self.tabs.len() - 1);
        fx.push(Effect::FocusChanged { pane: focus });
        fx
    }

    fn build(&mut self, shape: &Shape, fx: &mut Vec<Effect>) -> Layout {
        match shape {
            Shape::Pane { cwd } => {
                let pane = self.new_pane(Role::Terminal);
                self.live.insert(pane);
                let cwd = cwd.clone().map(Cwd::Folder).unwrap_or(Cwd::Home);
                fx.push(Effect::Spawn { pane, role: Role::Terminal, cwd });
                Layout::Pane(pane)
            }
            Shape::Split { axis, ratio, a, b } => {
                let a = self.build(a, fx);
                let b = self.build(b, fx);
                Layout::split(*axis, ratio.clamp(0.05, 0.95), SplitTag::Free, a, b)
            }
        }
    }

    /// Resuelve una tecla con el mapa de atajos. Nunca deja pasar al terminal una
    /// combinación con el modificador de acciones (⌘ en macOS), esté o no asignada.
    pub fn key(&mut self, ev: &KeyEvent) -> KeyResult {
        if ev.action == Action::Release || ev.code.is_modifier() {
            return if self.pending.is_some() || ev.mods.contains(self.keymap.action_mods) && self.keymap.action_mods == Mods::SUPER {
                KeyResult::Swallow
            } else {
                KeyResult::Pass
            };
        }
        let ide = self.tab().is_some_and(|t| t.ide().is_some());
        if let Some(first) = self.pending.take() {
            return match self.keymap.second(&first, ev) {
                Some(cmd) => KeyResult::Run(cmd),
                // Segunda tecla sin correspondencia: la secuencia se cancela y la tecla se descarta.
                None => KeyResult::Swallow,
            };
        }
        if let Some(chord) = self.keymap.starts_sequence(ev) {
            self.pending = Some(chord);
            return KeyResult::Swallow;
        }
        if let Some(cmd) = self.keymap.single(ev, ide) {
            return KeyResult::Run(cmd);
        }
        // Agente o Shell del IDE sin programa: Enter lo lanza.
        if ev.code == Code::Enter && ev.mods.minus(Mods::LOCKS).is_empty() {
            if let Some(p) = self.focus() {
                if self.role(p).is_some_and(|r| r.is_terminal()) && !self.is_live(p) {
                    return KeyResult::Run(Command::StartProgram);
                }
            }
        }
        if self.keymap.action_mods == Mods::SUPER && ev.mods.contains(Mods::SUPER) {
            return KeyResult::Unbound;
        }
        KeyResult::Pass
    }

    /// Ejecuta una orden. Las de disposición y foco se resuelven aquí; el resto vuelve a
    /// la app como `Effect::Ui`.
    pub fn run(&mut self, cmd: Command) -> Vec<Effect> {
        let mut fx = Vec::new();
        match cmd {
            Command::NewTab => {
                let cwd = self.focus().filter(|p| self.is_live(*p)).map(Cwd::SameAs).unwrap_or(Cwd::Home);
                self.open_tab(cwd, &mut fx);
            }
            Command::CloseTab => {
                if !self.tabs.is_empty() {
                    self.close_tab(self.active, &mut fx);
                }
            }
            // Las pestañas de la ventana activa.
            Command::NextTab | Command::PrevTab => {
                let own = self.tabs_of(self.window);
                let n = own.len();
                if n > 1 {
                    let k = own.iter().position(|&i| i == self.active).unwrap_or(0);
                    let k = if cmd == Command::NextTab { (k + 1) % n } else { (k + n - 1) % n };
                    self.set_active(own[k]);
                    self.focused(&mut fx);
                }
            }
            Command::SelectTab(n) => {
                let own = self.tabs_of(self.window);
                let k = if n == 9 { own.len().saturating_sub(1) } else { n.saturating_sub(1) as usize };
                if let Some(&i) = own.get(k).filter(|&&i| i != self.active) {
                    self.set_active(i);
                    self.focused(&mut fx);
                }
            }
            Command::NewWindow => {
                let w = self.next_window;
                self.next_window += 1;
                fx.push(Effect::OpenWindow(w));
                self.window = w;
                self.open_tab(Cwd::Home, &mut fx);
            }
            Command::SplitRight | Command::SplitDown => self.split(if cmd == Command::SplitRight { Axis::Row } else { Axis::Column }, &mut fx),
            Command::Close => self.close_focused(&mut fx),
            Command::FocusDir(d) => {
                if let Some(t) = self.tab() {
                    if let Some(p) = t.layout().neighbor(t.focus, d) {
                        self.set_focus(p, &mut fx);
                    }
                }
            }
            Command::FocusNext | Command::FocusPrev => {
                if let Some(t) = self.tab() {
                    let panes = t.layout().panes();
                    if let Some(i) = panes.iter().position(|p| *p == t.focus) {
                        let n = panes.len();
                        let j = if cmd == Command::FocusNext { (i + 1) % n } else { (i + n - 1) % n };
                        let p = panes[j];
                        self.set_focus(p, &mut fx);
                    }
                }
            }
            Command::StartProgram => {
                if let Some(p) = self.focus() {
                    if let Some(role) = self.role(p).filter(|r| r.is_terminal()) {
                        if !self.is_live(p) {
                            self.live.insert(p);
                            let cwd = self.tab().and_then(|t| t.ide()).map(|i| Cwd::Folder(i.folder.clone())).unwrap_or(Cwd::Home);
                            fx.push(Effect::Spawn { pane: p, role, cwd });
                        }
                    }
                }
            }
            Command::FocusZone(n) => {
                if let Some(ide) = self.tab().and_then(|t| t.ide()).cloned() {
                    let z = ide.zones()[(n as usize - 1).min(4)];
                    if !ide.visible(z) {
                        self.show_zone(z, &mut fx);
                    }
                    self.set_focus(z, &mut fx);
                }
            }
            Command::ToggleExplorer | Command::ToggleShell | Command::ToggleAgents => self.toggle(&cmd, &mut fx),
            Command::CloseFolder => self.close_folder(&mut fx),
            Command::Quit => fx.push(Effect::Quit),
            other => fx.push(Effect::Ui(other)),
        }
        fx
    }

    fn focused(&self, fx: &mut Vec<Effect>) {
        if let Some(p) = self.focus() {
            fx.push(Effect::FocusChanged { pane: p });
        }
    }

    /// Foco a un panel visible de cualquier pestaña (p. ej. por un clic).
    pub fn focus_pane(&mut self, pane: PaneId) -> Vec<Effect> {
        let mut fx = Vec::new();
        if let Some(i) = self.tab_of(pane) {
            self.set_active(i);
            if self.tabs[i].layout().contains(pane) {
                self.tabs[i].focus = pane;
            }
            self.focused(&mut fx);
        }
        fx
    }

    fn set_focus(&mut self, pane: PaneId, fx: &mut Vec<Effect>) {
        if let Some(t) = self.tabs.get_mut(self.active) {
            if t.focus != pane {
                t.focus = pane;
                fx.push(Effect::FocusChanged { pane });
            }
        }
    }

    fn split(&mut self, axis: Axis, fx: &mut Vec<Effect>) {
        let Some(t) = self.tabs.get(self.active) else { return };
        let Mode::Terminal(_) = &t.mode else {
            fx.push(Effect::Notice("En el modo IDE no se divide: usa una pestaña de terminal".into()));
            return;
        };
        let from = t.focus;
        let pane = self.new_pane(Role::Terminal);
        let t = &mut self.tabs[self.active];
        if let Mode::Terminal(l) = &mut t.mode {
            l.split_pane(from, pane, axis);
        }
        t.focus = pane;
        self.live.insert(pane);
        let cwd = if self.is_live(from) { Cwd::SameAs(from) } else { Cwd::Home };
        fx.push(Effect::Spawn { pane, role: Role::Terminal, cwd });
        fx.push(Effect::FocusChanged { pane });
    }

    fn close_focused(&mut self, fx: &mut Vec<Effect>) {
        let Some(t) = self.tab() else { return };
        let pane = t.focus;
        match self.role(pane) {
            Some(Role::Editor) => fx.push(Effect::Ui(Command::Close)),
            Some(Role::Explorer) => self.toggle(&Command::ToggleExplorer, fx),
            Some(Role::Shell) => self.toggle(&Command::ToggleShell, fx),
            Some(Role::Claude | Role::Codex) => self.toggle(&Command::ToggleAgents, fx),
            _ => self.remove_pane(pane, fx),
        }
    }

    /// Quita un panel del modo terminal; la pestaña se cierra con su último panel.
    fn remove_pane(&mut self, pane: PaneId, fx: &mut Vec<Effect>) {
        let Some(i) = self.tab_of(pane) else { return };
        let t = &mut self.tabs[i];
        let Mode::Terminal(l) = &mut t.mode else { return };
        match l.without(pane) {
            None => self.close_tab(i, fx),
            Some(rest) => {
                *l = rest;
                let next = l.panes()[0];
                if t.focus == pane {
                    t.focus = next;
                }
                self.forget(pane);
                fx.push(Effect::Close { pane });
                if i == self.active {
                    self.focused(fx);
                }
            }
        }
    }

    fn forget(&mut self, pane: PaneId) {
        self.roles.remove(&pane);
        self.live.remove(&pane);
    }

    fn close_tab(&mut self, i: usize, fx: &mut Vec<Effect>) {
        let t = self.tabs.remove(i);
        for p in t.all_panes() {
            self.forget(p);
            fx.push(Effect::Close { pane: p });
        }
        if self.tabs.is_empty() {
            self.active = 0;
            fx.push(Effect::Quit);
            return;
        }
        let own = self.tabs_of(t.window);
        let next = if own.is_empty() {
            // Era la última de su ventana: la ventana se cierra y se pasa a otra.
            fx.push(Effect::CloseWindow(t.window));
            self.windows().first().and_then(|w| self.active_of(*w)).unwrap_or(0)
        } else {
            // La de su izquierda en la misma ventana (o la primera).
            own.iter().rev().copied().find(|&k| k < i).unwrap_or(own[0])
        };
        self.set_active(next);
        self.focused(fx);
    }

    /// Un programa terminó.
    pub fn exited(&mut self, pane: PaneId) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.live.remove(&pane);
        match self.role(pane) {
            Some(Role::Terminal) => {
                // Si era un terminal guardado bajo un IDE, se queda guardado sin programa.
                let in_saved = self.tab_of(pane).is_some_and(|i| matches!(&self.tabs[i].mode, Mode::Ide(_)));
                if in_saved {
                    if let Some(i) = self.tab_of(pane) {
                        if let Mode::Ide(ide) = &mut self.tabs[i].mode {
                            if let Some(rest) = ide.saved.without(pane) {
                                ide.saved = rest;
                                self.forget(pane);
                                fx.push(Effect::Close { pane });
                            }
                        }
                    }
                } else {
                    self.remove_pane(pane, &mut fx);
                }
            }
            // En el IDE el panel se queda, parado: Enter vuelve a lanzarlo.
            Some(_) => fx.push(Effect::Close { pane }),
            None => {}
        }
        fx
    }

    /// `vkterm2 CARPETA` desde un panel: su pestaña pasa a ser el IDE de esa carpeta. Una
    /// carpeta = un IDE: si ya está abierta, se va a esa pestaña.
    pub fn open_folder(&mut self, origin: Option<PaneId>, folder: &Path) -> Vec<Effect> {
        let mut fx = Vec::new();
        let target = origin.and_then(|p| self.tab_of(p)).filter(|i| matches!(self.tabs[*i].mode, Mode::Terminal(_)));
        if let Some(j) = self.tabs.iter().position(|t| t.ide().is_some_and(|ide| ide.folder == folder)) {
            let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| folder.display().to_string());
            match target {
                // «Traer el IDE aquí»: desde una pestaña en modo terminal, el IDE se muda con
                // todo vivo (agentes, Shell, archivos sin guardar) y aquella vuelve a su terminal.
                Some(i) if i != j => {
                    let Mode::Ide(mut ide) = self.tabs[j].mode.clone() else { return fx };
                    let Mode::Terminal(here) = self.tabs[i].mode.clone() else { return fx };
                    let (back, back_focus) = (ide.saved.clone(), ide.saved_focus);
                    ide.saved = here;
                    ide.saved_focus = self.tabs[i].focus;
                    let focus = self.tabs[j].focus;
                    self.tabs[j].mode = Mode::Terminal(back);
                    self.tabs[j].focus = back_focus;
                    self.tabs[i].mode = Mode::Ide(ide);
                    self.tabs[i].focus = focus;
                    self.set_active(i);
                    self.focused(&mut fx);
                    fx.push(Effect::Notice(format!("IDE de {name} traído aquí; la otra pestaña vuelve a su terminal")));
                }
                _ => {
                    let here = origin.and_then(|p| self.tab_of(p)) == Some(j);
                    self.set_active(j);
                    self.focused(&mut fx);
                    fx.push(Effect::Notice(if here { format!("{name} ya está abierta aquí") } else { format!("{name} ya está abierta en otra pestaña: vamos a ella") }));
                }
            }
            return fx;
        }
        let i = match target {
            Some(i) => i,
            None => {
                // Sin pestaña de origen (p. ej. desde fuera): una pestaña nueva con su terminal.
                self.open_tab(Cwd::Folder(folder.to_path_buf()), &mut fx);
                self.active
            }
        };
        let (explorer, editor, shell, claude, codex) =
            (self.new_pane(Role::Explorer), self.new_pane(Role::Editor), self.new_pane(Role::Shell), self.new_pane(Role::Claude), self.new_pane(Role::Codex));
        let t = &mut self.tabs[i];
        let Mode::Terminal(saved) = t.mode.clone() else { return fx };
        let ide = Ide {
            folder: folder.to_path_buf(),
            explorer,
            editor,
            shell,
            claude,
            codex,
            show_explorer: true,
            show_shell: true,
            show_agents: true,
            ratios: [0.2, 0.68, 0.7, 0.5],
            saved,
            saved_focus: t.focus,
        };
        t.mode = Mode::Ide(Box::new(ide));
        t.focus = explorer;
        self.set_active(i);
        self.live.insert(shell);
        fx.push(Effect::Open { pane: explorer, role: Role::Explorer, folder: folder.to_path_buf() });
        fx.push(Effect::Open { pane: editor, role: Role::Editor, folder: folder.to_path_buf() });
        fx.push(Effect::Spawn { pane: shell, role: Role::Shell, cwd: Cwd::Folder(folder.to_path_buf()) });
        fx.push(Effect::FocusChanged { pane: explorer });
        fx
    }

    fn close_folder(&mut self, fx: &mut Vec<Effect>) {
        let Some(t) = self.tabs.get_mut(self.active) else { return };
        let Mode::Ide(ide) = &t.mode else { return };
        let ide = (**ide).clone();
        t.mode = Mode::Terminal(ide.saved.clone());
        t.focus = if ide.saved.contains(ide.saved_focus) { ide.saved_focus } else { ide.saved.panes()[0] };
        for z in ide.zones() {
            self.forget(z);
            fx.push(Effect::Close { pane: z });
        }
        self.focused(fx);
    }

    fn toggle(&mut self, cmd: &Command, fx: &mut Vec<Effect>) {
        let Some(t) = self.tabs.get_mut(self.active) else { return };
        let Mode::Ide(ide) = &mut t.mode else { return };
        let flag = match cmd {
            Command::ToggleExplorer => &mut ide.show_explorer,
            Command::ToggleShell => &mut ide.show_shell,
            _ => &mut ide.show_agents,
        };
        *flag = !*flag;
        let showing = *flag;
        let zone = match cmd {
            Command::ToggleExplorer => ide.explorer,
            Command::ToggleShell => ide.shell,
            _ => ide.claude,
        };
        // Ocultar no cierra: el programa sigue vivo. El foco sale del panel oculto.
        if showing {
            t.focus = zone;
            fx.push(Effect::FocusChanged { pane: zone });
        } else if !ide.visible(t.focus) {
            t.focus = ide.editor;
            fx.push(Effect::FocusChanged { pane: ide.editor });
        }
    }

    fn show_zone(&mut self, zone: PaneId, fx: &mut Vec<Effect>) {
        let Some(ide) = self.tab().and_then(|t| t.ide()) else { return };
        let cmd = if zone == ide.explorer {
            Command::ToggleExplorer
        } else if zone == ide.shell {
            Command::ToggleShell
        } else {
            Command::ToggleAgents
        };
        self.toggle(&cmd, fx);
    }

    /// Pestaña nueva con un terminal en `dir` (p. ej. «Abrir un terminal aquí»).
    pub fn open_tab_at(&mut self, dir: &Path) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.open_tab(Cwd::Folder(dir.to_path_buf()), &mut fx);
        fx
    }

    /// Recupera la disposición recordada del IDE de la pestaña activa.
    pub fn restore_ide(&mut self, show: [bool; 3], ratios: [f32; 4]) {
        if let Some(Mode::Ide(ide)) = self.tabs.get_mut(self.active).map(|t| &mut t.mode) {
            ide.show_explorer = show[0];
            ide.show_shell = show[1];
            ide.show_agents = show[2];
            ide.ratios = ratios.map(|r| r.clamp(0.05, 0.95));
        }
    }

    /// Arrastre de un divisor: `path` es el camino a la división desde la raíz.
    pub fn set_ratio(&mut self, path: &[bool], ratio: f32) {
        let ratio = ratio.clamp(0.05, 0.95);
        let Some(t) = self.tabs.get_mut(self.active) else { return };
        match &mut t.mode {
            Mode::Terminal(l) => l.set_ratio(path, ratio),
            Mode::Ide(ide) => {
                if let Some(SplitTag::Ide(k)) = ide.layout().tag_at(path) {
                    ide.ratios[k as usize] = ratio;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> (Model, Vec<Effect>) {
        let mut m = Model::new(Keymap::default_for(true));
        let fx = m.start(Cwd::Home);
        (m, fx)
    }

    fn cmd(c: char) -> KeyEvent {
        let code = if c.is_ascii_digit() { Code::Digit(c as u8 - b'0') } else { Code::Key(c) };
        KeyEvent::us(code, Mods::SUPER)
    }

    fn spawned(fx: &[Effect]) -> Vec<PaneId> {
        fx.iter().filter_map(|e| if let Effect::Spawn { pane, .. } = e { Some(*pane) } else { None }).collect()
    }

    #[test]
    fn pestanas_y_divisiones() {
        let (mut m, fx) = model();
        let first = spawned(&fx)[0];
        let KeyResult::Run(c) = m.key(&cmd('d')) else { panic!() };
        let fx = m.run(c);
        let second = spawned(&fx)[0];
        assert!(fx.contains(&Effect::Spawn { pane: second, role: Role::Terminal, cwd: Cwd::SameAs(first) }));
        assert_eq!(m.focus(), Some(second));
        assert_eq!(m.tab().unwrap().layout().panes(), vec![first, second]);
        m.run(Command::FocusDir(Dir::Left));
        assert_eq!(m.focus(), Some(first));
        m.run(Command::NewTab);
        assert_eq!(m.tabs.len(), 2);
        assert_eq!(m.active, 1);
        m.run(Command::SelectTab(1));
        assert_eq!(m.focus(), Some(first));
        // ⌘W cierra el panel; con el último se cierra la pestaña.
        let fx = m.run(Command::Close);
        assert!(fx.contains(&Effect::Close { pane: first }));
        assert_eq!(m.focus(), Some(second));
        m.run(Command::Close);
        assert_eq!(m.tabs.len(), 1);
        let fx = m.run(Command::Close);
        assert!(fx.contains(&Effect::Quit));
    }

    #[test]
    fn el_fin_de_un_programa_cierra_su_panel() {
        let (mut m, fx) = model();
        let first = spawned(&fx)[0];
        let second = spawned(&m.run(Command::SplitDown))[0];
        let fx = m.exited(second);
        assert!(fx.contains(&Effect::Close { pane: second }));
        assert_eq!(m.tab().unwrap().layout(), Layout::Pane(first));
        assert!(m.exited(first).contains(&Effect::Quit));
    }

    #[test]
    fn ninguna_combinacion_con_cmd_llega_al_terminal() {
        let (mut m, _) = model();
        for c in ['x', 'z', 'y', 'e'] {
            assert_eq!(m.key(&cmd(c)), KeyResult::Unbound, "{c}");
        }
        assert_eq!(m.key(&KeyEvent::us(Code::Key('a'), Mods::NONE)), KeyResult::Pass);
        let mut at = KeyEvent::us(Code::Digit(2), Mods::ALT);
        at.consumed = Mods::ALT;
        at.text = Some("@".into());
        assert_eq!(m.key(&at), KeyResult::Pass, "⌥2 = @ escribe");
    }

    #[test]
    fn secuencias_cmd_k() {
        let (mut m, _) = model();
        assert_eq!(m.key(&cmd('k')), KeyResult::Swallow);
        assert!(m.pending_sequence());
        assert_eq!(m.key(&cmd('t')), KeyResult::Run(Command::PickTheme));
        assert_eq!(m.key(&cmd('k')), KeyResult::Swallow);
        assert_eq!(m.key(&KeyEvent::us(Code::Key('f'), Mods::NONE)), KeyResult::Run(Command::CloseFolder));
        // Segunda tecla sin correspondencia: se descarta y no llega al terminal.
        m.key(&cmd('k'));
        assert_eq!(m.key(&KeyEvent::us(Code::Key('x'), Mods::NONE)), KeyResult::Swallow);
        assert_eq!(m.key(&KeyEvent::us(Code::Key('x'), Mods::NONE)), KeyResult::Pass);
    }

    #[test]
    fn atajos_con_la_distribucion_espanola() {
        let (mut m, _) = model();
        // La tecla «+» del teclado español es la física BracketRight.
        let mut plus = KeyEvent::named(Code::BracketRight, Mods::SUPER);
        plus.unshifted = Some('+');
        assert_eq!(m.key(&plus), KeyResult::Run(Command::FontBigger));
        let mut minus = KeyEvent::named(Code::Slash, Mods::SUPER);
        minus.unshifted = Some('-');
        assert_eq!(m.key(&minus), KeyResult::Run(Command::FontSmaller));
    }

    #[test]
    fn modo_ide_y_vuelta() {
        let (mut m, fx) = model();
        let term = spawned(&fx)[0];
        let folder = PathBuf::from("/tmp/proyecto");
        let fx = m.open_folder(Some(term), &folder);
        let ide = m.tab().unwrap().ide().unwrap().clone();
        assert!(fx.contains(&Effect::Spawn { pane: ide.shell, role: Role::Shell, cwd: Cwd::Folder(folder.clone()) }));
        assert!(!spawned(&fx).contains(&ide.claude), "los agentes no se lanzan sin Enter");
        assert_eq!(m.tab().unwrap().layout().panes(), vec![ide.explorer, ide.editor, ide.shell, ide.claude, ide.codex]);
        assert_eq!(m.tabs.len(), 1);
        // ⌘1–⌘5 por identidad.
        assert_eq!(m.key(&cmd('4')), KeyResult::Run(Command::FocusZone(4)));
        m.run(Command::FocusZone(4));
        assert_eq!(m.focus(), Some(ide.claude));
        // Enter en un agente parado lo lanza.
        let KeyResult::Run(c) = m.key(&KeyEvent::named(Code::Enter, Mods::NONE)) else { panic!() };
        let fx = m.run(c);
        assert_eq!(fx, vec![Effect::Spawn { pane: ide.claude, role: Role::Claude, cwd: Cwd::Folder(folder.clone()) }]);
        assert_eq!(m.key(&KeyEvent::named(Code::Enter, Mods::NONE)), KeyResult::Pass);
        // Ocultar no cierra y el foco sale del panel oculto.
        let fx = m.run(Command::ToggleAgents);
        assert!(!fx.iter().any(|e| matches!(e, Effect::Close { .. })));
        assert_eq!(m.focus(), Some(ide.editor));
        assert!(!m.tab().unwrap().layout().contains(ide.claude));
        // Una carpeta = un IDE: desde fuera de la app se va a su pestaña.
        m.run(Command::NewTab);
        let fx = m.open_folder(None, &folder);
        assert_eq!(m.active, 0);
        assert!(fx.iter().any(|e| matches!(e, Effect::Notice(_))));
        // ⌘K F devuelve el terminal de antes, intacto.
        let fx = m.run(Command::CloseFolder);
        assert!(fx.contains(&Effect::Close { pane: ide.shell }));
        assert!(!fx.contains(&Effect::Close { pane: term }));
        assert_eq!(m.tab().unwrap().layout(), Layout::Pane(term));
        assert_eq!(m.focus(), Some(term));
    }

    #[test]
    fn reabrir_una_pestana_guardada() {
        let (mut m, fx) = model();
        let first = spawned(&fx)[0];
        m.run(Command::SplitRight);
        m.run(Command::SplitDown);
        m.set_ratio(&[], 0.3);
        let cwd = |p: PaneId| (p != first).then(|| PathBuf::from(format!("/tmp/{p}")));
        let shape = m.tab().unwrap().layout().shape(&cwd);
        let mut m2 = Model::new(Keymap::default_for(true));
        let fx = m2.reopen_tab(&shape, 2);
        let panes = m2.tab().unwrap().layout().panes();
        assert_eq!(panes.len(), 3);
        assert_eq!(m2.focus(), Some(panes[2]));
        assert!(fx.contains(&Effect::Spawn { pane: panes[0], role: Role::Terminal, cwd: Cwd::Home }));
        assert!(matches!(&fx[1], Effect::Spawn { cwd: Cwd::Folder(d), .. } if d.starts_with("/tmp")));
        assert!(panes.iter().all(|p| m2.is_live(*p)));
        // La misma forma, con las mismas proporciones.
        let again = m2.tab().unwrap().layout().shape(&|p| (p != panes[0]).then(|| PathBuf::from("/x")));
        assert!(matches!(again, Shape::Split { ratio, .. } if ratio == 0.3));
        m2.reopen_tab(&Shape::Pane { cwd: None }, 9);
        assert_eq!(m2.tabs.len(), 2);
        assert_eq!(m2.active, 1);
    }

    #[test]
    fn traer_el_ide_a_otra_pestana() {
        let (mut m, fx) = model();
        let a = spawned(&fx)[0];
        m.open_folder(Some(a), Path::new("/tmp/p"));
        let ide = m.tab().unwrap().ide().unwrap().clone();
        m.run(Command::FocusZone(4));
        let fx = m.run(Command::NewTab);
        let b = spawned(&fx)[0];
        // Desde la pestaña nueva: el IDE se muda entero y la primera vuelve a su terminal.
        let fx = m.open_folder(Some(b), Path::new("/tmp/p"));
        assert_eq!(m.active, 1);
        let moved = m.tab().unwrap().ide().unwrap();
        assert_eq!((moved.editor, moved.claude, moved.shell), (ide.editor, ide.claude, ide.shell), "los mismos paneles, vivos");
        assert_eq!(moved.saved, Layout::Pane(b));
        assert_eq!(m.focus(), Some(ide.claude), "conserva el foco que tenía");
        assert_eq!(m.tabs[0].layout(), Layout::Pane(a));
        assert!(!fx.iter().any(|e| matches!(e, Effect::Close { .. } | Effect::Spawn { .. })));
        assert!(fx.iter().any(|e| matches!(e, Effect::Notice(n) if n.contains("traído aquí"))));
        // Desde la Shell del propio IDE: ya está aquí.
        let fx = m.open_folder(Some(moved.shell), Path::new("/tmp/p"));
        assert!(fx.iter().any(|e| matches!(e, Effect::Notice(n) if n.contains("abierta aquí"))));
        // ⌘K F en la pestaña nueva devuelve su terminal.
        m.run(Command::CloseFolder);
        assert_eq!(m.tab().unwrap().layout(), Layout::Pane(b));
    }

    #[test]
    fn varias_ventanas() {
        let (mut m, fx) = model();
        let a = spawned(&fx)[0];
        // ⌘N en un terminal abre una ventana, como ⌘⇧N.
        assert_eq!(m.key(&cmd('n')), KeyResult::Run(Command::NewWindow));
        m.run(Command::NewTab);
        let fx = m.run(Command::NewWindow);
        assert_eq!(fx.first(), Some(&Effect::OpenWindow(1)));
        let c = spawned(&fx)[0];
        assert_eq!((m.window, m.tabs_of(0).len(), m.tabs_of(1).len()), (1, 2, 1));
        m.run(Command::NewTab);
        assert_eq!(m.tabs_of(1).len(), 2, "⌘T abre en la ventana activa");
        // ⌃Tab y ⌘1 no salen de la ventana.
        m.run(Command::NextTab);
        assert_eq!(m.focus(), Some(c));
        m.run(Command::SelectTab(9));
        assert_eq!(m.window, 1);
        // El foco del sistema vuelve a la primera: su pestaña de antes.
        m.set_window(0);
        assert_eq!(m.active, m.tabs_of(0)[1]);
        m.run(Command::SelectTab(1));
        assert_eq!(m.focus(), Some(a));
        // Traer un IDE de una ventana a otra.
        m.open_folder(Some(a), Path::new("/tmp/w"));
        m.set_window(1);
        m.open_folder(Some(c), Path::new("/tmp/w"));
        assert!(m.tabs[m.active].ide().is_some() && m.window == 1);
        assert_eq!(m.tabs[m.tabs_of(0)[0]].layout(), Layout::Pane(a));
        // Cerrar la última pestaña de una ventana cierra la ventana; la app sigue.
        let fx = m.close_window(1);
        assert!(fx.contains(&Effect::CloseWindow(1)) && !fx.contains(&Effect::Quit));
        assert_eq!((m.window, m.windows()), (0, vec![0]));
        let fx = m.close_window(0);
        assert!(fx.contains(&Effect::Quit));
    }

    #[test]
    fn divisores_del_ide() {
        let (mut m, fx) = model();
        let term = spawned(&fx)[0];
        m.open_folder(Some(term), Path::new("/tmp/p"));
        m.set_ratio(&[], 0.3);
        assert_eq!(m.tab().unwrap().ide().unwrap().ratios[0], 0.3);
        m.run(Command::ToggleExplorer);
        m.set_ratio(&[], 0.5);
        assert_eq!(m.tab().unwrap().ide().unwrap().ratios[1], 0.5);
    }
}
