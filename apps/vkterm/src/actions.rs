//! Acciones del IDE que no son del terminal: menú contextual, cuadro para escribir un
//! nombre, operaciones del explorador, buscar en los archivos, git y la memoria de cada
//! carpeta. git se ejecuta en segundo plano (nunca se teclea en otro programa).

use std::path::{Path, PathBuf};

use iced::widget::{Space, button, column, container, mouse_area};
use crate::ui::{text, text_input};
use iced::{Border, Color, Element, Length, Point, Task};
#[allow(unused_imports)]
use iced::Shadow;
use vkterm_model::{Command, Ide, PaneId};

use crate::config::FolderMemory;
use crate::palette::{Item, Kind, Pick};
use crate::{App, Message, View, files, search};

/// Lo que hace cada entrada de un menú contextual.
#[derive(Clone, Debug)]
pub enum MenuAction {
    Run(Command),
    NewFile(PathBuf),
    NewFolder(PathBuf),
    Rename(PathBuf),
    Trash(PathBuf),
    CopyPath(PathBuf),
    CopyRelative(PathBuf),
    Reveal(PathBuf),
    TerminalHere(PathBuf),
    /// Mostrar u ocultar `.git` y demás en el explorador del IDE.
    ToggleHidden,
}

pub struct Menu {
    pub at: Point,
    /// Texto y acción; lo que va detrás de un tabulador es el atajo, a la derecha.
    pub items: Vec<(String, MenuAction)>,
    /// La entrada elegida con ↑ ↓ (Enter la ejecuta).
    pub sel: Option<usize>,
}

#[derive(Clone, Debug)]
pub enum PromptAction {
    NewFile(PathBuf),
    NewFolder(PathBuf),
    Rename(PathBuf),
    /// ⌃G: ir a esa línea del archivo.
    GotoLine(PathBuf),
    /// ⌥⌘F: qué buscar y, después, con qué reemplazarlo.
    ReplaceFind,
    ReplaceWith(String),
    /// «Buscar: reemplazar en los archivos…»: qué buscar y con qué reemplazarlo.
    ReplaceFilesFind,
    ReplaceFilesWith(String),
    /// ⌘K ⌘R: archivo y posición (columna UTF-16) del símbolo.
    RenameSymbol(PathBuf, usize, usize),
}

pub struct Prompt {
    pub title: String,
    pub value: String,
    pub input: iced::widget::Id,
    pub action: PromptAction,
    pub confirm_trash: Option<PathBuf>,
}

impl App {
    pub(crate) fn ide_folder(&self) -> Option<PathBuf> {
        self.model.borrow().tab().and_then(|t| t.ide()).map(|i| i.folder.clone())
    }

    pub(crate) fn open_terminal_menu(&mut self, at: Point) {
        let items = vec![
            ("Copiar".into(), MenuAction::Run(Command::Copy)),
            ("Pegar".into(), MenuAction::Run(Command::Paste)),
            ("Seleccionar todo".into(), MenuAction::Run(Command::SelectAll)),
            ("Buscar…".into(), MenuAction::Run(Command::Find)),
            ("Dividir a la derecha".into(), MenuAction::Run(Command::SplitRight)),
            ("Dividir hacia abajo".into(), MenuAction::Run(Command::SplitDown)),
            ("Limpiar".into(), MenuAction::Run(Command::ClearScreen)),
        ];
        self.menu = Some(Menu { at, items, sel: None });
    }

    /// El menú del clic derecho del editor, como el de VS Code y la 0.6.
    pub(crate) fn open_editor_menu(&mut self, at: Point) {
        let items = vec![
            ("Cortar\t⌘X".into(), MenuAction::Run(Command::EditorCutLine)),
            ("Copiar\t⌘C".into(), MenuAction::Run(Command::Copy)),
            ("Pegar\t⌘V".into(), MenuAction::Run(Command::Paste)),
            ("Seleccionar todo\t⌘A".into(), MenuAction::Run(Command::SelectAll)),
            ("Ir a la definición\tF12".into(), MenuAction::Run(Command::GoToDefinition)),
            ("Buscar referencias\t⇧F12".into(), MenuAction::Run(Command::FindReferences)),
            ("Paleta de comandos…\t⌘⇧P".into(), MenuAction::Run(Command::CommandPalette)),
        ];
        self.menu = Some(Menu { at, items, sel: None });
    }

    pub(crate) fn open_explorer_menu(&mut self, path: PathBuf) {
        let dir = if path.is_dir() { path.clone() } else { path.parent().map(Path::to_path_buf).unwrap_or_else(|| path.clone()) };
        let mut items = vec![
            ("Archivo nuevo…".into(), MenuAction::NewFile(dir.clone())),
            ("Carpeta nueva…".into(), MenuAction::NewFolder(dir.clone())),
            ("Renombrar…".into(), MenuAction::Rename(path.clone())),
            ("Mover a la Papelera".into(), MenuAction::Trash(path.clone())),
            ("Copiar la ruta".into(), MenuAction::CopyPath(path.clone())),
            ("Copiar la ruta relativa".into(), MenuAction::CopyRelative(path.clone())),
            ("Mostrar en el Finder".into(), MenuAction::Reveal(path.clone())),
        ];
        items.push(("Abrir un terminal aquí".into(), MenuAction::TerminalHere(dir)));
        items.push(("Mostrar u ocultar .git\t⌃H".into(), MenuAction::ToggleHidden));
        items.push(("Paleta de comandos…\t⌘⇧P".into(), MenuAction::Run(Command::CommandPalette)));
        self.menu = Some(Menu { at: self.cursor_pos.get(), items, sel: None });
    }

    fn prompt(&mut self, title: &str, value: String, action: PromptAction) -> Task<Message> {
        let input = iced::widget::Id::unique();
        self.prompt = Some(Prompt { title: title.into(), value, input: input.clone(), action, confirm_trash: None });
        Task::batch([iced::widget::operation::focus(input.clone()), iced::widget::operation::select_all(input)])
    }

    pub(crate) fn menu_pick(&mut self, a: MenuAction) -> Task<Message> {
        self.menu = None;
        let root = self.ide_folder();
        match a {
            MenuAction::Run(c) => self.update(Message::Run(c)),
            MenuAction::NewFile(d) => self.prompt("Nombre del archivo nuevo", String::new(), PromptAction::NewFile(d)),
            MenuAction::NewFolder(d) => self.prompt("Nombre de la carpeta nueva", String::new(), PromptAction::NewFolder(d)),
            MenuAction::Rename(p) => {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.prompt("Nuevo nombre", name, PromptAction::Rename(p))
            }
            MenuAction::Trash(p) => {
                // Se pregunta antes (con el mismo cuadro, sin texto que escribir).
                let input = iced::widget::Id::unique();
                self.prompt = Some(Prompt {
                    title: format!("¿Mover {} a la Papelera?", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
                    value: String::new(),
                    input,
                    action: PromptAction::Rename(p.clone()),
                    confirm_trash: Some(p),
                });
                Task::none()
            }
            MenuAction::CopyPath(p) => iced::clipboard::write(p.display().to_string()),
            MenuAction::CopyRelative(p) => {
                let rel = root.as_ref().and_then(|r| p.strip_prefix(r).ok()).map(|r| r.display().to_string()).unwrap_or_else(|| p.display().to_string());
                iced::clipboard::write(rel)
            }
            MenuAction::Reveal(p) => {
                files::reveal(&p);
                Task::none()
            }
            MenuAction::ToggleHidden => {
                let explorer = self.model.borrow().tab().and_then(|t| t.ide()).map(|i| i.explorer);
                if let Some(View::Explorer(e)) = explorer.and_then(|p| self.views.get_mut(&p)) {
                    e.show_hidden = !e.show_hidden;
                    e.refresh();
                }
                Task::none()
            }
            MenuAction::TerminalHere(d) => {
                let fx = self.model.get_mut().open_tab_at(&d);
                self.apply(fx)
            }
        }
    }

    pub(crate) fn prompt_rename_symbol(&mut self, path: PathBuf, line: usize, col: usize, word: String) -> Task<Message> {
        self.prompt("Nuevo nombre del símbolo", word, PromptAction::RenameSymbol(path, line, col))
    }

    /// ⌥⌘F: pregunta qué buscar (la selección, si hay).
    pub(crate) fn replace_prompt(&mut self) -> Task<Message> {
        let sel = match self.ide_editor_pane().and_then(|p| self.views.get(&p)) {
            Some(View::Editor(ed)) if ed.doc().is_some() => ed.doc().and_then(|d| d.content.selection()).filter(|s| !s.contains('\n')).unwrap_or_default(),
            _ => return Task::none(),
        };
        self.prompt("Reemplazar en el archivo: buscar", sel, PromptAction::ReplaceFind)
    }

    /// «Buscar: reemplazar en los archivos…»: pregunta qué buscar (la selección, si hay).
    pub(crate) fn replace_in_files_prompt(&mut self) -> Task<Message> {
        if self.ide_folder().is_none() {
            self.note("Reemplazar en los archivos necesita una carpeta abierta como IDE");
            return Task::none();
        }
        let sel = self.ide_editor_pane().and_then(|p| match self.views.get(&p) {
            Some(View::Editor(ed)) => ed.doc().and_then(|d| d.content.selection()).filter(|s| !s.contains('\n')),
            _ => None,
        });
        self.prompt("Reemplazar en los archivos: buscar (distingue mayúsculas)", sel.unwrap_or_default(), PromptAction::ReplaceFilesFind)
    }

    /// ⌥⌘F, «Todas» o «Todas las que quedan»: reemplaza `left` apariciones desde la
    /// selección.
    pub(crate) fn replace_rest(&mut self, pane: PaneId, find: &str, with: &str, left: usize) -> Task<Message> {
        if let Some(View::Editor(ed)) = self.views.get_mut(&pane) {
            let from = ed.selection_span().map_or(0, |s| s.0);
            let n = ed.replace_from(find, with, from, left);
            self.note(match n {
                0 => format!("«{find}» no aparece en el archivo"),
                1 => "1 reemplazo (⌘Z lo deshace)".to_string(),
                n => format!("{n} reemplazos (⌘Z los deshace)"),
            });
        }
        self.refocus()
    }

    /// ⌥⌘F una a una: reemplaza o salta la seleccionada (`act`), selecciona la siguiente y
    /// pregunta otra vez. `left`: cuántas quedan por ver.
    pub(crate) fn replace_step(&mut self, pane: PaneId, find: String, with: String, mut left: usize, act: Option<bool>) -> Task<Message> {
        let Some(View::Editor(ed)) = self.views.get_mut(&pane) else { return Task::none() };
        let Some((a, b)) = ed.selection_span() else { return Task::none() };
        let from = match act {
            None => a,
            Some(true) => ed.replace_selected(&find, &with).unwrap_or(b),
            Some(false) => b,
        };
        if act.is_some() {
            left = left.saturating_sub(1);
        }
        if left == 0 || !ed.select_match(&find, from) {
            self.note("Reemplazo terminado (⌘Z deshace cada uno)");
            return self.refocus();
        }
        let quedan = if left == 1 { "Es la última".to_string() } else { format!("Quedan {left}") };
        self.dialog = Some(crate::Dialog {
            text: format!("¿Reemplazar esta «{find}» por «{with}»? {quedan}."),
            confirm: "Reemplazar".into(),
            action: crate::DialogAction::ReplaceOne(pane, find.clone(), with.clone(), left),
            others: vec![
                ("Saltar".into(), 's', crate::DialogAction::ReplaceSkip(pane, find.clone(), with.clone(), left)),
                ("Todas las que quedan".into(), 't', crate::DialogAction::ReplaceRest(pane, find, with, left)),
            ],
        });
        // Con el foco en el editor se ve la selección.
        self.refocus()
    }

    /// Pregunta con qué reemplazar `find` en todos los archivos.
    pub(crate) fn replace_in_files_with(&mut self, find: String) -> Task<Message> {
        self.prompt(&format!("Reemplazar «{find}» en todos los archivos con (distingue mayúsculas)"), String::new(), PromptAction::ReplaceFilesWith(find))
    }

    /// Cuenta dónde aparece y pide confirmación: en el disco y en los archivos abiertos.
    fn ask_replace_in_files(&mut self, find: String, with: String) {
        let Some(root) = self.ide_folder() else { return };
        let mut files = search::files_with(&root, &find);
        for v in self.views.values() {
            if let View::Editor(ed) = v {
                for d in ed.docs.iter().filter(|d| d.path.starts_with(&root) && d.content.text().contains(&find)) {
                    if !files.contains(&d.path) {
                        files.push(d.path.clone());
                    }
                }
            }
        }
        let n: usize = files.iter().map(|f| self.text_of(f).map_or(0, |t| t.matches(&find).count())).sum();
        if n == 0 {
            self.note(format!("«{find}» no aparece en la carpeta"));
            return;
        }
        let text = format!(
            "¿Reemplazar {n} {} de «{find}» por «{with}» en {} {}? Los archivos abiertos se deshacen con ⌘Z; los demás se guardan ya.",
            if n == 1 { "aparición" } else { "apariciones" },
            files.len(),
            if files.len() == 1 { "archivo" } else { "archivos" },
        );
        self.dialog = Some(crate::Dialog { others: Vec::new(), text, confirm: "Reemplazar".into(), action: crate::DialogAction::ReplaceInFiles(find, with, files) });
    }

    /// El texto de un archivo: el del editor si está abierto (con lo no guardado), si no el del disco.
    fn text_of(&self, path: &Path) -> Option<String> {
        for v in self.views.values() {
            if let View::Editor(ed) = v {
                if let Some(d) = ed.docs.iter().find(|d| d.path == path) {
                    return Some(d.content.text());
                }
            }
        }
        std::fs::read_to_string(path).ok()
    }

    pub(crate) fn replace_in_files(&mut self, find: &str, with: &str, files: &[PathBuf]) {
        let (mut done, mut total, mut errors) = (0, 0, Vec::new());
        for f in files {
            let Some(old) = self.text_of(f) else { continue };
            let n = old.matches(find).count();
            if n == 0 {
                continue;
            }
            let new = old.replace(find, with);
            let mut in_editor = false;
            for v in self.views.values_mut() {
                if let View::Editor(ed) = v {
                    in_editor |= ed.set_text_of(f, &new);
                }
            }
            if !in_editor {
                if let Err(e) = crate::config::write_atomic(f, &new) {
                    errors.push(format!("{}: {e}", f.display()));
                    continue;
                }
            }
            done += 1;
            total += n;
        }
        self.refresh_explorers();
        self.note(match errors.first() {
            Some(e) => format!("Reemplazadas {total} en {done} archivos; falló {e}"),
            None => format!("Reemplazadas {total} apariciones en {done} {}", if done == 1 { "archivo" } else { "archivos" }),
        });
    }

    /// ⌃G «Editor: ir a la línea…».
    pub(crate) fn goto_line_prompt(&mut self) -> Task<Message> {
        let p = self.ide_editor_pane();
        let Some((path, line, total)) = p.and_then(|p| match self.views.get(&p) {
            Some(View::Editor(ed)) => ed.doc().map(|d| (d.path.clone(), d.content.cursor().position.line + 1, d.content.line_count())),
            _ => None,
        }) else {
            return Task::none();
        };
        self.prompt(&format!("Ir a la línea (1–{total})"), line.to_string(), PromptAction::GotoLine(path))
    }

    pub(crate) fn prompt_submit(&mut self) -> Task<Message> {
        let Some(p) = self.prompt.take() else { return Task::none() };
        match &p.action {
            PromptAction::ReplaceFind if !p.value.is_empty() => {
                let find = p.value.clone();
                return self.prompt(&format!("Reemplazar «{find}» con"), String::new(), PromptAction::ReplaceWith(find));
            }
            PromptAction::ReplaceFind => return self.refocus(),
            PromptAction::ReplaceFilesFind if !p.value.is_empty() => return self.replace_in_files_with(p.value.clone()),
            PromptAction::ReplaceFilesFind => return self.refocus(),
            PromptAction::ReplaceFilesWith(find) => {
                let (find, with) = (find.clone(), p.value.clone());
                self.ask_replace_in_files(find, with);
                return Task::none();
            }
            PromptAction::RenameSymbol(path, line, col) => {
                let name = p.value.trim().to_string();
                if !name.is_empty() {
                    if let Some(root) = self.ide_folder() {
                        if !self.lsp.rename(&root, path, *line, *col, &name) {
                            self.note("No hay servidor de lenguaje para este archivo");
                        }
                    }
                }
                return self.refocus();
            }
            PromptAction::ReplaceWith(find) => {
                let Some(pane) = self.ide_editor_pane() else { return self.refocus() };
                let n = match self.views.get(&pane) {
                    Some(View::Editor(ed)) => ed.count_matches(find),
                    _ => 0,
                };
                if n == 0 {
                    self.note(format!("«{find}» no aparece en el archivo"));
                    return self.refocus();
                }
                let (find, with) = (find.clone(), p.value.clone());
                let veces = if n == 1 { "vez" } else { "veces" };
                self.dialog = Some(crate::Dialog {
                    text: format!("«{find}» aparece {n} {veces} en el archivo. ¿Reemplazarla por «{with}»?"),
                    confirm: "Todas".into(),
                    action: crate::DialogAction::ReplaceRest(pane, find.clone(), with.clone(), usize::MAX),
                    others: vec![("Una a una".into(), 'u', crate::DialogAction::ReplaceStart(pane, find, with, n))],
                });
                return Task::none();
            }
            _ => {}
        }
        if let PromptAction::GotoLine(path) = &p.action {
            return match p.value.trim().parse::<usize>() {
                Ok(n) if n > 0 => self.open_file_at(path, n),
                _ => {
                    self.note("Escribe un número de línea");
                    self.refocus()
                }
            };
        }
        let Some(root) = self.ide_folder() else { return Task::none() };
        let result = if let Some(t) = &p.confirm_trash {
            files::trash(&root, t).map(|_| format!("Movido a la Papelera: {}", t.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()))
        } else {
            match &p.action {
                PromptAction::NewFile(d) => files::create_file(&root, d, &p.value).map(|f| {
                    self.pending_open = Some(f.clone());
                    format!("Creado {}", f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
                }),
                PromptAction::NewFolder(d) => files::create_dir(&root, d, &p.value).map(|f| format!("Creada {}", f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())),
                PromptAction::Rename(path) => files::rename(&root, path, &p.value).map(|f| format!("Renombrado a {}", f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())),
                PromptAction::GotoLine(_) | PromptAction::ReplaceFind | PromptAction::ReplaceWith(_) | PromptAction::ReplaceFilesFind | PromptAction::ReplaceFilesWith(_) | PromptAction::RenameSymbol(..) => Ok(String::new()),
            }
        };
        match result {
            Ok(m) if !m.is_empty() => self.note(m),
            Ok(_) => {}
            Err(e) => self.note(e),
        }
        self.refresh_explorers();
        match self.pending_open.take() {
            Some(f) => self.open_file(&f),
            None => self.refocus(),
        }
    }

    pub(crate) fn refresh_explorers(&mut self) {
        for v in self.views.values_mut() {
            if let View::Explorer(e) = v {
                e.refresh();
                e.refresh_git(crate::waker());
            }
        }
    }

    pub(crate) fn git_command(&mut self, cmd: Command) -> Task<Message> {
        match cmd {
            Command::GitChanges => self.show_side(crate::scm_view::Side::Scm),
            Command::ShowExplorer => self.show_side(crate::scm_view::Side::Files),
            Command::GitCommit => {
                let show = self.show_side(crate::scm_view::Side::Scm);
                let explorer = self.model.borrow().tab().and_then(|t| t.ide()).map(|i| i.explorer);
                let edit = explorer.map(|p| self.scm_edit(p, true)).unwrap_or_else(Task::none);
                Task::batch([show, edit])
            }
            Command::GitStageAll => {
                if let Some(f) = self.ide_folder() {
                    if let Err(e) = crate::scm::stage(&f, &["."]) {
                        self.note(e);
                    }
                    self.scm_refresh_all();
                }
                Task::none()
            }
            cmd => self.scm_command(cmd),
        }
    }

    /// Resultados de ⌘⇧F para la búsqueda actual.
    pub(crate) fn search_items(&self, query: &str) -> Vec<Item> {
        let Some(root) = self.ide_folder() else { return Vec::new() };
        search::search(&root, query, 300)
            .into_iter()
            .map(|h| {
                let rel = h.path.strip_prefix(&root).unwrap_or(&h.path).display().to_string();
                Item { label: h.text, detail: format!("{rel}:{}", h.line), pick: Pick::OpenAt(h.path, h.line) }
            })
            .collect()
    }

    /// Abre un archivo con el cursor en una línea (desde 1).
    pub(crate) fn open_file_at(&mut self, path: &Path, line: usize) -> Task<Message> {
        let task = self.open_file(path);
        if let Some(p) = self.ide_editor_pane() {
            if let Some(View::Editor(ed)) = self.views.get_mut(&p) {
                if let Some(d) = ed.docs.get_mut(ed.active).filter(|d| d.path == path) {
                    use iced::widget::text_editor::{Cursor, Position};
                    crate::editor::place(&mut d.content, Cursor { position: Position { line: line.saturating_sub(1), column: 0 }, selection: None });
                }
            }
        }
        task
    }

    // ------------------------------------------------------------------ memoria por carpeta

    /// Guarda lo que se recuerda del IDE de la pestaña activa.
    pub(crate) fn remember_folder(&mut self) {
        let Some(ide) = self.model.borrow().tab().and_then(|t| t.ide()).cloned() else { return };
        let mem = self.folder_memory(&ide);
        self.state.folders.insert(ide.folder, mem);
        self.state.save();
    }

    /// Lo que se recuerda de un IDE abierto.
    pub(crate) fn folder_memory(&self, ide: &Ide) -> FolderMemory {
        let mut mem = FolderMemory { show: [ide.show_explorer, ide.show_shell, ide.show_agents], ratios: ide.ratios, ..Default::default() };
        if let Some(View::Editor(ed)) = self.views.get(&ide.editor) {
            mem.files = ed.docs.iter().map(|d| d.path.clone()).filter(|p| p.exists()).collect();
            mem.active = ed.active;
        }
        if let Some(View::Explorer(e)) = self.views.get(&ide.explorer) {
            mem.expanded = e.expanded.iter().filter(|p| **p != ide.folder).cloned().collect();
            mem.compare = e.scm.target.clone();
        }
        mem
    }

    /// Recupera la memoria de la carpeta del IDE recién abierto en la pestaña activa.
    pub(crate) fn restore_folder(&mut self) {
        let (folder, explorer, editor) = {
            let m = self.model.borrow();
            let Some(ide) = m.tab().and_then(|t| t.ide()) else { return };
            (ide.folder.clone(), ide.explorer, ide.editor)
        };
        let Some(mem) = self.state.folders.get(&folder).cloned() else { return };
        self.model.get_mut().restore_ide(mem.show, mem.ratios);
        if let Some(View::Explorer(e)) = self.views.get_mut(&explorer) {
            e.scm.target = mem.compare.clone();
            for d in &mem.expanded {
                if d.is_dir() && d.starts_with(&folder) && !e.expanded.contains(d) {
                    e.toggle(d);
                }
            }
        }
        if let Some(View::Editor(ed)) = self.views.get_mut(&editor) {
            for f in &mem.files {
                let _ = ed.open(f);
            }
            ed.active = mem.active.min(ed.docs.len().saturating_sub(1));
        }
    }

    // ------------------------------------------------------------------ vistas

    pub(crate) fn view_menu<'a>(&'a self, m: &'a Menu) -> Element<'a, Message> {
        let ui = self.theme.ui;
        let mut col = column![].spacing(0);
        for (i, (label, a)) in m.items.iter().enumerate() {
            let (name, keys) = label.split_once('\t').unwrap_or((label, ""));
            let line = iced::widget::row![text(name.to_string()).size(13), Space::new().width(Length::Fill), text(keys.to_string()).size(12).color(ui.description)];
            let chosen = m.sel == Some(i);
            col = col.push(button(line).on_press(Message::MenuPick(a.clone())).padding([4, 14]).width(Length::Fill).style(move |_, st| button::Style {
                background: (chosen || matches!(st, button::Status::Hovered)).then_some(ui.quick_selection_bg.into()),
                text_color: ui.quick_fg,
                ..Default::default()
            }));
        }
        let panel = container(col).width(Length::Fixed(240.0)).padding(4).style(move |_| container::Style {
            background: Some(ui.quick_bg.into()),
            border: Border { color: ui.border, width: 1.0, radius: 5.0.into() },
            ..Default::default()
        });
        // Dentro de la ventana y nunca en 0 (un espacio de tamaño 0 estropea el dibujo).
        let win = self.window_size.get();
        let h = m.items.len() as f32 * 25.0 + 12.0;
        let x = m.at.x.min(win.width - 250.0).max(1.0);
        let y = m.at.y.min(win.height - h - 30.0).max(1.0);
        let positioned = column![Space::new().height(Length::Fixed(y)), iced::widget::row![Space::new().width(Length::Fixed(x)), mouse_area(panel).on_press(Message::MenuNothing)]];
        mouse_area(container(positioned).width(Length::Fill).height(Length::Fill)).on_press(Message::MenuClose).on_right_press(Message::MenuClose).into()
    }

    pub(crate) fn view_prompt<'a>(&'a self, p: &'a Prompt) -> Element<'a, Message> {
        let ui = self.theme.ui;
        let mut col = column![text(p.title.clone()).size(14).color(ui.fg)].spacing(10);
        if p.confirm_trash.is_none() {
            col = col.push(text_input("", &p.value).id(p.input.clone()).on_input(Message::PromptInput).on_submit(Message::PromptSubmit).padding(7).size(14).style(move |_, _| text_input::Style {
                background: ui.bg.into(),
                border: Border { color: ui.focus, width: 1.0, radius: 3.0.into() },
                icon: ui.fg,
                placeholder: ui.description,
                value: ui.fg,
                selection: ui.selection_bg,
            }));
        }
        col = col.push(text("Enter aceptar · Esc cancelar").size(11).color(ui.description));
        let panel = container(col).padding(16).width(Length::Fixed(440.0)).style(move |_| container::Style {
            background: Some(ui.quick_bg.into()),
            border: Border { color: ui.border, width: 1.0, radius: 6.0.into() },
            shadow: iced::Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.45), offset: iced::Vector::new(0.0, 6.0), blur_radius: 18.0 },
            ..Default::default()
        });
        container(column![Space::new().height(Length::Fixed(80.0)), panel]).center_x(Length::Fill).height(Length::Fill).into()
    }
}

/// Las coincidencias de ⌘⇧F se recalculan con cada letra; se marca el tipo de selector.
pub fn is_live_search(kind: Kind) -> bool {
    kind == Kind::Search
}
