//! La vista de control de código fuente en la barra lateral del IDE (⌃⇧G; ⌘⇧E vuelve al
//! explorador). Teclado, como en vkTERM 0.6: ↑↓ moverse, Espacio preparar o quitar (en la
//! cabecera, todo el grupo), Enter ver las diferencias, → abrir el archivo, ⌫ descartar.
//! En el mensaje, Enter hace el commit y Esc vuelve a la lista.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use iced::widget::{Space, button, column, container, mouse_area, row, scrollable};
use crate::ui::{text, text_input};
use iced::{Alignment, Border, Color, Element, Length, Task};
use vkterm_model::{Command, PaneId};
use vkterm_term::key::{Code, KeyEvent, Mods};

use crate::scm::{self, Change, Group, Reader, Status};
use crate::{App, Dialog, DialogAction, Message, View};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Files,
    Scm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Header(Group),
    /// Índice en `status.changes`.
    File(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Preparar, quitar o marcar como resuelto (Espacio, los botones + y −).
    Toggle,
    /// Ver las diferencias (Enter, clic); en una cabecera, plegar.
    Open,
    /// Abrir el archivo (→).
    OpenFile,
    /// Descartar los cambios (⌫).
    Discard,
}

pub struct ScmState {
    pub status: Status,
    pub loaded: bool,
    reader: Reader,
    pub message: String,
    pub input: iced::widget::Id,
    /// El cursor está en el mensaje (no en la lista).
    pub editing: bool,
    pub selected: usize,
    /// La rama con la que se compara (si no, la principal).
    pub target: Option<String>,
    pub collapsed: HashSet<Group>,
    commit: Arc<Mutex<Option<Result<String, String>>>>,
    pub committing: bool,
}

impl Default for ScmState {
    fn default() -> Self {
        ScmState {
            status: Status::default(),
            loaded: false,
            reader: Reader::default(),
            message: String::new(),
            input: iced::widget::Id::unique(),
            editing: false,
            selected: 0,
            target: None,
            collapsed: HashSet::new(),
            commit: Default::default(),
            committing: false,
        }
    }
}

impl ScmState {
    pub fn rows(&self) -> Vec<Row> {
        let mut v = Vec::new();
        for g in [Group::Conflicts, Group::Staged, Group::Changes, Group::Compare] {
            let files: Vec<usize> = (0..self.status.changes.len()).filter(|&i| self.status.changes[i].group == g).collect();
            if files.is_empty() {
                continue;
            }
            v.push(Row::Header(g));
            if !self.collapsed.contains(&g) {
                v.extend(files.into_iter().map(Row::File));
            }
        }
        v
    }

    pub fn request(&self, root: PathBuf) {
        self.reader.request(root, self.target.clone(), crate::waker());
    }

    /// Recoge una lectura terminada y el resultado de un commit. Devuelve un aviso.
    pub fn take(&mut self) -> Option<String> {
        if let Some(st) = self.reader.take() {
            // Durante una fusión se propone el mensaje de git.
            if self.message.is_empty() && !self.editing {
                if let Some(m) = st.merge_msg.as_ref().filter(|_| self.status.operation.is_none()) {
                    self.message = m.lines().next().unwrap_or("").to_string();
                }
            }
            self.status = st;
            self.loaded = true;
            self.selected = self.selected.min(self.rows().len().saturating_sub(1));
        }
        let done = self.commit.lock().unwrap_or_else(|e| e.into_inner()).take()?;
        self.committing = false;
        Some(match done {
            Ok(m) => {
                self.message.clear();
                m
            }
            Err(e) => e,
        })
    }

    fn files_of(&self, row: Row) -> Vec<Change> {
        match row {
            Row::Header(g) => self.status.changes.iter().filter(|c| c.group == g).cloned().collect(),
            Row::File(i) => self.status.changes.get(i).cloned().into_iter().collect(),
        }
    }

    fn group_of(&self, row: Row) -> Option<Group> {
        match row {
            Row::Header(g) => Some(g),
            Row::File(i) => self.status.changes.get(i).map(|c| c.group),
        }
    }
}

impl App {
    fn ide_explorer(&self) -> Option<PaneId> {
        self.model.borrow().tab().and_then(|t| t.ide()).map(|i| i.explorer)
    }

    fn scm_mut(&mut self, p: PaneId) -> Option<&mut ScmState> {
        match self.views.get_mut(&p) {
            Some(View::Explorer(e)) => Some(&mut e.scm),
            _ => None,
        }
    }

    pub(crate) fn scm_of(&self, p: PaneId) -> Option<&ScmState> {
        match self.views.get(&p) {
            Some(View::Explorer(e)) => Some(&e.scm),
            _ => None,
        }
    }

    /// ⌃⇧G / ⌘⇧E: la barra lateral con el control de código fuente o con el explorador.
    pub(crate) fn show_side(&mut self, side: Side) -> Task<Message> {
        let Some(p) = self.ide_explorer() else {
            self.note("Abre una carpeta como IDE con «vkterm2 CARPETA»");
            return Task::none();
        };
        let root = self.ide_folder();
        if let Some(View::Explorer(e)) = self.views.get_mut(&p) {
            e.side = side;
            if side == Side::Scm {
                if let Some(r) = root {
                    e.scm.request(r);
                }
                e.scm.editing = false;
            }
        }
        let fx = self.model.get_mut().run(Command::FocusZone(1));
        self.apply(fx)
    }

    /// Vuelve a leer git en todas las carpetas abiertas (cada pocos segundos y tras cada orden).
    pub(crate) fn scm_refresh_all(&self) {
        let ides: Vec<(PathBuf, PaneId)> = self.model.borrow().tabs.iter().filter_map(|t| t.ide()).map(|i| (i.folder.clone(), i.explorer)).collect();
        for (root, p) in ides {
            if let Some(s) = self.scm_of(p) {
                s.request(root);
            }
        }
    }

    pub(crate) fn scm_take_all(&mut self) {
        let mut notes = Vec::new();
        for v in self.views.values_mut() {
            if let View::Explorer(e) = v {
                notes.extend(e.scm.take());
            }
        }
        let refresh = !notes.is_empty();
        for n in notes {
            self.note(n);
        }
        if refresh {
            self.scm_refresh_all();
        }
    }

    /// Las teclas de la vista: devuelve `None` si no es para ella.
    pub(crate) fn scm_route(&self, p: PaneId, ev: &KeyEvent) -> Option<crate::Routed> {
        use crate::Routed;
        let View::Explorer(e) = self.views.get(&p)? else { return None };
        if e.side != Side::Scm {
            return None;
        }
        let press = ev.action != vkterm_term::key::Action::Release;
        let cmd = ev.mods.contains(Mods::SUPER);
        if e.scm.editing {
            if press && ev.code == Code::Enter && !ev.mods.contains(Mods::SHIFT) {
                return Some(Routed::Capture(vec![Message::ScmCommit(p)]));
            }
            if press && (ev.code == Code::Escape || ev.code == Code::ArrowDown) {
                return Some(Routed::Capture(vec![Message::ScmEdit(p, false)]));
            }
            // Lo demás lo escribe el campo, salvo los atajos de la app (⌘1, ⌘⇧P…).
            let editing_key = !cmd || matches!(ev.unshifted.or(ev.code.base_layout_char()), Some('v' | 'c' | 'x' | 'a' | 'z'));
            return editing_key.then_some(Routed::Forward);
        }
        if !press {
            return None;
        }
        if cmd && ev.code == Code::Enter {
            return Some(Routed::Capture(vec![Message::ScmCommit(p)]));
        }
        if cmd || ev.mods.contains(Mods::CTRL) {
            return None;
        }
        let msg = match ev.code {
            Code::ArrowUp if e.scm.selected == 0 => Message::ScmEdit(p, true),
            Code::ArrowUp => Message::ScmSelect(p, e.scm.selected - 1),
            Code::ArrowDown => Message::ScmSelect(p, (e.scm.selected + 1).min(e.scm.rows().len().saturating_sub(1))),
            Code::Space => Message::ScmAct(p, e.scm.selected, Act::Toggle),
            Code::Enter => Message::ScmAct(p, e.scm.selected, Act::Open),
            Code::ArrowRight => Message::ScmAct(p, e.scm.selected, Act::OpenFile),
            Code::Backspace | Code::Delete => Message::ScmAct(p, e.scm.selected, Act::Discard),
            _ => return Some(Routed::Capture(vec![])),
        };
        Some(Routed::Capture(vec![msg]))
    }

    pub(crate) fn scm_edit(&mut self, p: PaneId, on: bool) -> Task<Message> {
        let Some(s) = self.scm_mut(p) else { return Task::none() };
        s.editing = on;
        let input = s.input.clone();
        let fx = self.model.get_mut().focus_pane(p);
        let focus = if on {
            Task::batch([iced::widget::operation::focus(input.clone()), iced::widget::operation::move_cursor_to_end(input)])
        } else {
            iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::unfocus())
        };
        Task::batch([self.apply(fx), focus])
    }

    pub(crate) fn scm_select(&mut self, p: PaneId, i: usize) -> Task<Message> {
        if let Some(s) = self.scm_mut(p) {
            s.selected = i;
            s.editing = false;
        }
        let fx = self.model.get_mut().focus_pane(p);
        self.apply(fx)
    }

    pub(crate) fn scm_act(&mut self, p: PaneId, i: usize, act: Act) -> Task<Message> {
        let Some(root) = self.ide_folder() else { return Task::none() };
        let fx = self.model.get_mut().focus_pane(p);
        let focus = self.apply(fx);
        let Some(s) = self.scm_mut(p) else { return focus };
        s.selected = i;
        s.editing = false;
        let Some(&row) = s.rows().get(i) else { return focus };
        let files = s.files_of(row);
        let group = s.group_of(row);
        let compare = s.status.compare.clone();
        let rels: Vec<String> = files.iter().map(|c| c.rel.clone()).collect();
        let rels: Vec<&str> = rels.iter().map(String::as_str).collect();
        let top = if s.status.top.as_os_str().is_empty() { root.clone() } else { s.status.top.clone() };
        let result = match (act, group, row) {
            (Act::Open, Some(g), Row::Header(_)) => {
                if !s.collapsed.remove(&g) {
                    s.collapsed.insert(g);
                }
                return focus;
            }
            (Act::Toggle, Some(Group::Changes), _) => scm::stage(&top, &rels),
            (Act::Toggle, Some(Group::Staged), _) => scm::unstage(&top, &rels),
            (Act::Toggle, Some(Group::Conflicts), _) => {
                let marked: Vec<String> = files.iter().filter(|c| scm::has_markers(&c.path)).map(Change::name).collect();
                if marked.is_empty() {
                    scm::stage(&top, &rels)
                } else {
                    self.dialog = Some(Dialog {
                    others: Vec::new(),
                        text: format!("{} aún tiene marcas de conflicto (<<<<<<<). ¿Marcarlo como resuelto igualmente?", marked.join(", ")),
                        confirm: "Marcar como resuelto".into(),
                        action: DialogAction::ScmResolve(top, rels.iter().map(|r| r.to_string()).collect()),
                    });
                    return focus;
                }
            }
            (Act::Open, _, Row::File(_)) => {
                let Some(c) = files.first() else { return focus };
                let text = scm::diff_text(&top, c, compare.as_ref());
                if text.is_empty() {
                    // Sin diferencias que mostrar (p. ej. un archivo borrado): se abre el archivo.
                    return if c.path.is_file() { Task::batch([focus, self.open_file(&c.path)]) } else { focus };
                }
                return match scm::temp_file(c, &text) {
                    Ok(f) => Task::batch([focus, self.open_file(&f)]),
                    Err(e) => {
                        self.note(format!("No se pudo mostrar: {e}"));
                        focus
                    }
                };
            }
            (Act::OpenFile, _, Row::File(_)) => {
                let Some(c) = files.first() else { return focus };
                return if c.path.is_file() { Task::batch([focus, self.open_file(&c.path)]) } else { focus };
            }
            (Act::Discard, Some(Group::Changes), _) => {
                let new: Vec<&Change> = files.iter().filter(|c| c.letter == 'U').collect();
                let names: Vec<String> = files.iter().take(5).map(Change::name).collect();
                let more = if files.len() > 5 { format!(" y {} más", files.len() - 5) } else { String::new() };
                let what = match new.len() {
                    0 => "No se puede deshacer.",
                    n if n == files.len() => "Los archivos nuevos van a la Papelera.",
                    _ => "No se puede deshacer (los archivos nuevos van a la Papelera).",
                };
                self.dialog = Some(Dialog { others: Vec::new(), text: format!("¿Descartar los cambios de {}{more}? {what}", names.join(", ")), confirm: "Descartar".into(), action: DialogAction::ScmDiscard(top, files) });
                return focus;
            }
            _ => return focus,
        };
        if let Err(e) = result {
            self.note(e);
        }
        self.scm_refresh_all();
        focus
    }

    /// Lo que se confirmó en un diálogo de la vista.
    pub(crate) fn scm_dialog(&mut self, action: DialogAction) {
        let r = match action {
            DialogAction::ScmResolve(top, rels) => {
                let rels: Vec<&str> = rels.iter().map(String::as_str).collect();
                scm::stage(&top, &rels)
            }
            DialogAction::ScmDiscard(top, files) => {
                let mut r = Ok(());
                for c in files {
                    let one = if c.letter == 'U' { crate::files::trash(&top, &c.path).map(|_| ()) } else { scm::discard(&top, &c.rel) };
                    if one.is_err() {
                        r = one;
                    }
                }
                r
            }
            DialogAction::ScmCommitAll(p) => {
                let top = self.scm_of(p).map(|s| s.status.top.clone()).filter(|t| !t.as_os_str().is_empty());
                match top.map(|t| scm::stage(&t, &["."])) {
                    Some(Ok(())) => {
                        self.scm_commit_now(p);
                        Ok(())
                    }
                    Some(Err(e)) => Err(e),
                    None => Ok(()),
                }
            }
            DialogAction::ScmAbort(top, op) => scm::run(&top, &[op.as_str(), "--abort"]),
            _ => Ok(()),
        };
        if let Err(e) = r {
            self.note(e);
        }
        self.scm_refresh_all();
    }

    /// Enter en el mensaje (o ⌘Enter en la lista).
    pub(crate) fn scm_commit(&mut self, p: PaneId) -> Task<Message> {
        let Some(s) = self.scm_of(p) else { return Task::none() };
        if s.committing {
            return Task::none();
        }
        if s.message.trim().is_empty() {
            self.note("Escribe el mensaje del commit");
            return self.scm_edit(p, true);
        }
        let staged = s.status.count(Group::Staged);
        let unstaged = s.status.count(Group::Changes);
        if staged == 0 && s.status.operation.is_none() {
            if unstaged == 0 {
                self.note("No hay cambios que confirmar");
            } else {
                self.dialog = Some(Dialog { others: Vec::new(), text: "No hay cambios preparados. ¿Preparar todos los cambios y hacer el commit?".into(), confirm: "Preparar todo y confirmar".into(), action: DialogAction::ScmCommitAll(p) });
            }
            return Task::none();
        }
        self.scm_commit_now(p);
        Task::none()
    }

    /// El commit va en segundo plano (los ganchos de git pueden tardar).
    fn scm_commit_now(&mut self, p: PaneId) {
        let Some(s) = self.scm_mut(p) else { return };
        let (top, msg, slot) = (s.status.top.clone(), s.message.trim().to_string(), s.commit.clone());
        let branch = s.status.branch.clone().unwrap_or_else(|| "HEAD".into());
        s.committing = true;
        s.editing = false;
        std::thread::spawn(move || {
            let r = scm::run(&top, &["commit", "-q", "-m", &msg]).map(|_| format!("Commit hecho en {branch}"));
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
            crate::wake();
        });
    }

    /// Las órdenes de git de la paleta que no son de un archivo.
    pub(crate) fn scm_command(&mut self, cmd: Command) -> Task<Message> {
        let Some(root) = self.ide_folder() else {
            self.note("Las órdenes de git son del IDE: abre una carpeta con «vkterm2 CARPETA»");
            return Task::none();
        };
        let explorer = self.ide_explorer();
        let st = explorer.and_then(|p| self.scm_of(p)).map(|s| s.status.clone()).unwrap_or_default();
        let top = if st.top.as_os_str().is_empty() { root.clone() } else { st.top.clone() };
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<String>>();
        // Una rama sin upstream se publica en el único remoto.
        let push = || -> Vec<String> {
            match (&st.upstream, &st.branch) {
                (None, Some(b)) => {
                    let remotes: Vec<String> = scm::git(&top).arg("remote").output().map(|o| String::from_utf8_lossy(&o.stdout).lines().map(String::from).collect()).unwrap_or_default();
                    match remotes.as_slice() {
                        [r] => s(&["push", "-u", r, b]),
                        _ => s(&["push"]),
                    }
                }
                _ => s(&["push"]),
            }
        };
        match cmd {
            Command::GitUnstageAll => {
                if let Err(e) = scm::unstage(&top, &["."]) {
                    self.note(e);
                }
                self.scm_refresh_all();
            }
            Command::GitPush => {
                let steps = vec![push()];
                self.git_steps(top, steps, "Subido")
            }
            Command::GitPull => self.git_steps(top, vec![s(&["pull", "--ff-only"])], "Actualizado"),
            Command::GitSync => {
                let steps = vec![s(&["pull", "--ff-only"]), push()];
                self.git_steps(top, steps, "Sincronizado")
            }
            Command::GitFetch => self.git_steps(top, vec![s(&["fetch", "--all", "--prune"])], "Ramas remotas al día"),
            Command::GitAbortMerge => match st.operation.as_deref() {
                Some(op) => {
                    let verb = match op {
                        "fusión" => "merge",
                        "rebase" => "rebase",
                        "cherry-pick" => "cherry-pick",
                        _ => "revert",
                    };
                    self.dialog = Some(Dialog { others: Vec::new(), text: format!("¿Abortar la {op} en curso? Se pierde lo resuelto hasta ahora."), confirm: "Abortar".into(), action: DialogAction::ScmAbort(top, verb.into()) });
                }
                None => self.note("No hay ninguna fusión en curso"),
            },
            Command::GitRefresh => self.scm_refresh_all(),
            Command::GitInit => {
                if st.is_repo {
                    self.note("Esta carpeta ya es un repositorio de git");
                } else {
                    match scm::run(&root, &["init", "-q"]) {
                        Ok(()) => self.note("Repositorio de git creado"),
                        Err(e) => self.note(e),
                    }
                    self.scm_refresh_all();
                }
            }
            Command::GitFileHistory | Command::GitBlame => {
                let path = self.ide_editor_pane().and_then(|p| match self.views.get(&p) {
                    Some(View::Editor(ed)) => ed.doc().map(|d| d.path.clone()),
                    _ => None,
                });
                let Some(path) = path else {
                    self.note("Abre antes el archivo en el editor");
                    return Task::none();
                };
                let blame = cmd == Command::GitBlame;
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                match scm::file_report(&top, &path, blame).and_then(|t| scm::temp_named(&format!("{}__{name}.txt", if blame { "blame" } else { "historial" }), &t).map_err(|e| e.to_string())) {
                    Ok(f) => return self.open_file(&f),
                    Err(e) => self.note(e),
                }
            }
            Command::GitCompareBranch => {
                let current = st.branch.clone();
                let items: Vec<crate::palette::Item> = scm::branches(&top)
                    .into_iter()
                    .filter(|b| Some(b) != current.as_ref())
                    .map(|b| crate::palette::Item { detail: if st.compare.as_ref().is_some_and(|c| c.target == b) { "actual".into() } else { String::new() }, label: b.clone(), pick: crate::palette::Pick::Compare(b) })
                    .collect();
                if items.is_empty() {
                    self.note("No hay otras ramas");
                    return Task::none();
                }
                return self.open_palette(crate::palette::Kind::Branches, items);
            }
            _ => {}
        }
        Task::none()
    }

    /// Elegida en «Git: Comparar con otra rama…»: se recuerda por carpeta.
    pub(crate) fn scm_set_target(&mut self, branch: String) {
        if let Some(p) = self.ide_explorer() {
            if let Some(s) = self.scm_mut(p) {
                s.target = Some(branch.clone());
            }
        }
        if let Some(f) = self.ide_folder() {
            self.state.folders.entry(f).or_default().compare = Some(branch.clone());
            self.state.save();
        }
        self.note(format!("Comparando con {branch}"));
        self.scm_refresh_all();
    }

    /// Varias órdenes de git seguidas en segundo plano; para en la primera que falla.
    fn git_steps(&mut self, folder: PathBuf, steps: Vec<Vec<String>>, ok: &str) {
        let (notices, ok) = (self.bg_notices.clone(), ok.to_string());
        self.note(format!("git {}…", steps.iter().map(|s| s[0].clone()).collect::<Vec<_>>().join(" + ")));
        std::thread::spawn(move || {
            let mut msg = ok;
            for args in &steps {
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                if let Err(e) = scm::run(&folder, &args) {
                    msg = if e.contains("could not read Username") || e.contains("terminal prompts disabled") || e.contains("Permission denied") {
                        format!("{e} — git necesita credenciales: hazlo una vez en la Shell (⌘J)")
                    } else {
                        e
                    };
                    break;
                }
            }
            notices.lock().unwrap_or_else(|e| e.into_inner()).push(msg);
            crate::wake();
        });
    }

    // ------------------------------------------------------------------ vista

    pub(crate) fn view_scm<'a>(&'a self, p: PaneId, s: &'a ScmState) -> Element<'a, Message> {
        let ui = self.theme.ui;
        let focused = self.focused_pane() == Some(p);
        let st = &s.status;
        let nowrap = text::Wrapping::None;
        let mut body = column![].spacing(6).padding([6, 10]).width(Length::Fill);
        if s.loaded && !st.is_repo {
            body = body.push(text("Esta carpeta no es un repositorio de git.").size(12).color(ui.description));
            body = body.push(text("«git init» en la Shell (⌘J) para empezar.").size(12).color(ui.description));
        } else {
            let mut head = row![].spacing(8).align_y(Alignment::Center);
            if let Some(b) = &st.branch {
                head = head.push(text(format!("⎇ {b}")).size(12).color(ui.sidebar_fg).wrapping(nowrap));
            }
            if st.behind > 0 || st.ahead > 0 {
                head = head.push(text(format!("↓{} ↑{}", st.behind, st.ahead)).size(12).color(ui.description).wrapping(nowrap));
            } else if st.upstream.is_none() && st.branch.is_some() {
                head = head.push(text("sin publicar").size(11).color(ui.description).wrapping(nowrap));
            }
            body = body.push(head);
            if let Some(op) = &st.operation {
                body = body.push(text(format!("{op} en curso · «Git: abortar la fusión» para deshacerla")).size(11).color(ui.warning));
            }
            let placeholder = format!("Mensaje (Enter para confirmar en «{}»)", st.branch.as_deref().unwrap_or("HEAD"));
            let input = text_input(&placeholder, &s.message)
                .id(s.input.clone())
                .on_input(move |t| Message::ScmInput(p, t))
                .size(12)
                .padding([5, 8])
                .style(move |_, status| text_input::Style {
                    background: ui.editor_bg.into(),
                    border: Border { color: if matches!(status, text_input::Status::Focused { .. }) { ui.focus } else { ui.border }, width: 1.0, radius: 2.0.into() },
                    icon: ui.description,
                    placeholder: ui.description,
                    value: ui.editor_fg,
                    selection: ui.selection_bg,
                });
            body = body.push(mouse_area(input).on_press(Message::ScmEdit(p, true)));
            let label = if s.committing { "Confirmando…" } else { "✓ Confirmar" };
            body = body.push(
                button(container(text(label).size(12).color(ui.status_item_fg)).center_x(Length::Fill))
                    .on_press_maybe((!s.committing).then_some(Message::ScmCommit(p)))
                    .width(Length::Fill)
                    .padding([4, 8])
                    .style(move |_, status| button::Style {
                        background: Some(if matches!(status, button::Status::Hovered) { ui.highlight } else { ui.status_item_bg }.into()),
                        text_color: ui.status_item_fg,
                        border: Border { radius: 2.0.into(), ..Default::default() },
                        ..Default::default()
                    }),
            );
            if let Some(c) = &st.compare {
                let n = st.count(Group::Compare);
                let (msg, color) = if n > 0 {
                    (format!("⚠ {n} conflicto{} al fusionar con {}", if n == 1 { "" } else { "s" }, c.target), ui.warning)
                } else if c.behind > 0 {
                    (format!("Sin conflictos con {}", c.target), ui.success)
                } else {
                    (format!("Al día con {}", c.target), ui.description)
                };
                body = body.push(column![text(msg).size(11).color(color), text(format!("{} ↓{} ↑{}", c.target, c.behind, c.ahead)).size(10).color(ui.description).wrapping(nowrap)].spacing(1));
            }
        }
        let mut list = column![].width(Length::Fill);
        for (i, r) in s.rows().into_iter().enumerate() {
            let selected = focused && !s.editing && i == s.selected;
            let bg = if selected { Some(ui.selection_bg) } else if i == s.selected && !s.editing { Some(ui.inactive_bg) } else { None };
            let small = |label: &'static str, act: Act| {
                button(text(label).size(12).color(ui.description)).on_press(Message::ScmAct(p, i, act)).padding([0, 4]).style(move |_, st| button::Style {
                    background: matches!(st, button::Status::Hovered).then_some(ui.inactive_bg.into()),
                    text_color: ui.description,
                    ..Default::default()
                })
            };
            let line: Element<'_, Message> = match r {
                Row::Header(g) => {
                    let chevron = if s.collapsed.contains(&g) { "▸" } else { "▾" };
                    let mut line = row![text(format!("{chevron} {}", g.title())).size(11).color(ui.sidebar_fg).wrapping(nowrap), Space::new().width(Length::Fill)].spacing(4).align_y(Alignment::Center);
                    line = line.push(text(st.count(g).to_string()).size(10).color(ui.keycap_fg));
                    match g {
                        Group::Changes => line = line.push(small("↶", Act::Discard)).push(small("+", Act::Toggle)),
                        Group::Staged => line = line.push(small("−", Act::Toggle)),
                        Group::Conflicts => line = line.push(small("+", Act::Toggle)),
                        Group::Compare => {}
                    }
                    line.into()
                }
                Row::File(k) => {
                    let c = &st.changes[k];
                    let color = git_color(&ui, c.letter);
                    let mut line = row![
                        Space::new().width(Length::Fixed(14.0)),
                        text(c.name()).size(13).color(color).wrapping(nowrap),
                        text(c.dir()).size(11).color(ui.description).wrapping(nowrap),
                        Space::new().width(Length::Fill),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center);
                    match c.group {
                        Group::Changes => line = line.push(small("↶", Act::Discard)).push(small("+", Act::Toggle)),
                        Group::Staged => line = line.push(small("−", Act::Toggle)),
                        Group::Conflicts => line = line.push(small("+", Act::Toggle)),
                        Group::Compare => {}
                    }
                    line.push(text(c.letter.to_string()).size(12).color(color).width(Length::Fixed(12.0))).into()
                }
            };
            list = list.push(button(line).on_press(Message::ScmAct(p, i, Act::Open)).padding([2, 8]).width(Length::Fill).style(move |_, status| button::Style {
                background: bg.or(matches!(status, button::Status::Hovered).then_some(ui.inactive_bg)).map(Into::into),
                text_color: ui.sidebar_fg,
                border: Border::default(),
                ..Default::default()
            }));
        }
        if s.loaded && st.is_repo && st.changes.is_empty() {
            list = list.push(container(text("Sin cambios").size(12).color(ui.description)).padding([4, 18]));
        }
        let name = self.ide_folder().and_then(|f| f.file_name().map(|n| n.to_string_lossy().to_uppercase())).unwrap_or_default();
        column![
            self.header(format!("CONTROL DE CÓDIGO FUENTE · {name}"), focused),
            container(column![body, scrollable(list).height(Length::Fill)]).height(Length::Fill).clip(true).style(move |_| container::Style { background: Some(ui.sidebar_bg.into()), ..Default::default() })
        ]
        .into()
    }
}

/// El color de VS Code para cada letra.
fn git_color(ui: &crate::theme::Ui, letter: char) -> Color {
    match letter {
        'A' => ui.git_added,
        'D' => ui.git_deleted,
        'U' => ui.git_untracked,
        '!' => ui.git_conflicting,
        _ => ui.git_modified,
    }
}
