//! Acciones del IDE que no son del terminal: menú contextual, cuadro para escribir un
//! nombre, operaciones del explorador, buscar en los archivos, git y la memoria de cada
//! carpeta. git se ejecuta en segundo plano (nunca se teclea en otro programa).

use std::path::{Path, PathBuf};
use std::process::Command as Process;

use iced::widget::{Space, button, column, container, mouse_area, text, text_input};
use iced::{Border, Color, Element, Length, Point, Task};
#[allow(unused_imports)]
use iced::Shadow;
use vkterm_model::{Command, Ide};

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
}

pub struct Menu {
    pub at: Point,
    pub items: Vec<(String, MenuAction)>,
}

#[derive(Clone, Debug)]
pub enum PromptAction {
    NewFile(PathBuf),
    NewFolder(PathBuf),
    Rename(PathBuf),
    Commit(PathBuf),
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
        self.menu = Some(Menu { at, items });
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
        self.menu = Some(Menu { at: self.cursor_pos.get(), items });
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
            MenuAction::TerminalHere(d) => {
                let fx = self.model.get_mut().open_tab_at(&d);
                self.apply(fx)
            }
        }
    }

    pub(crate) fn prompt_submit(&mut self) -> Task<Message> {
        let Some(p) = self.prompt.take() else { return Task::none() };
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
                PromptAction::Commit(folder) => {
                    let msg = p.value.trim().to_string();
                    if msg.is_empty() {
                        Err("El mensaje del commit está vacío".into())
                    } else {
                        self.git_background(folder.clone(), vec!["commit".into(), "-m".into(), msg], "Commit hecho");
                        Ok(String::new())
                    }
                }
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

    /// git en segundo plano; el resultado llega como aviso.
    fn git_background(&self, folder: PathBuf, args: Vec<String>, ok: &str) {
        let (notices, ok) = (self.bg_notices.clone(), ok.to_string());
        std::thread::spawn(move || {
            let out = Process::new("git").arg("-c").arg("core.fsmonitor=false").arg("-C").arg(&folder).args(&args).env("GIT_TERMINAL_PROMPT", "0").stdin(std::process::Stdio::null()).output();
            let msg = match out {
                Ok(o) if o.status.success() => ok,
                Ok(o) => {
                    let err = String::from_utf8_lossy(&o.stderr);
                    let first = err.lines().find(|l| !l.trim().is_empty()).unwrap_or("error").trim().to_string();
                    format!("git {}: {first}", args.first().cloned().unwrap_or_default())
                }
                Err(e) => format!("git: {e}"),
            };
            notices.lock().unwrap().push(msg);
            crate::wake();
        });
    }

    pub(crate) fn git_command(&mut self, cmd: Command) -> Task<Message> {
        let Some(folder) = self.ide_folder() else {
            self.note("Las órdenes de git son del IDE: abre una carpeta con «vkterm2 CARPETA»");
            return Task::none();
        };
        match cmd {
            Command::GitStageAll => self.git_background(folder, vec!["add".into(), "-A".into()], "Cambios preparados"),
            Command::GitCommit => return self.prompt("Mensaje del commit", String::new(), PromptAction::Commit(folder)),
            Command::GitPush => self.git_background(folder, vec!["push".into()], "Subido"),
            Command::GitPull => self.git_background(folder, vec!["pull".into(), "--ff-only".into()], "Actualizado"),
            Command::GitChanges => {
                let Some(e) = self.explorer_of_tab() else { return Task::none() };
                let mut items: Vec<Item> = e
                    .git
                    .files
                    .iter()
                    .filter(|(_, s)| **s != crate::explorer::Git::Ignored)
                    .map(|(p, s)| {
                        let rel = p.strip_prefix(&folder).unwrap_or(p).display().to_string();
                        let letter = match s {
                            crate::explorer::Git::Modified => "M",
                            crate::explorer::Git::Added => "A",
                            crate::explorer::Git::Deleted => "D",
                            crate::explorer::Git::Untracked => "U",
                            crate::explorer::Git::Conflict => "!",
                            crate::explorer::Git::Ignored => "",
                        };
                        Item { label: rel, detail: letter.into(), pick: Pick::OpenFile(p.clone()) }
                    })
                    .collect();
                items.sort_by(|a, b| a.label.cmp(&b.label));
                if items.is_empty() {
                    self.note("Sin cambios");
                    return Task::none();
                }
                return self.open_palette(Kind::Changes, items);
            }
            _ => {}
        }
        Task::none()
    }

    fn explorer_of_tab(&self) -> Option<&crate::explorer::Explorer> {
        let p = self.model.borrow().tab().and_then(|t| t.ide()).map(|i| i.explorer)?;
        match self.views.get(&p) {
            Some(View::Explorer(e)) => Some(e),
            _ => None,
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
                    d.content.move_to(Cursor { position: Position { line: line.saturating_sub(1), column: 0 }, selection: None });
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
        for (label, a) in &m.items {
            col = col.push(button(text(label.clone()).size(13)).on_press(Message::MenuPick(a.clone())).padding([4, 14]).width(Length::Fill).style(move |_, st| button::Style {
                background: matches!(st, button::Status::Hovered).then_some(ui.quick_selection_bg.into()),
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
