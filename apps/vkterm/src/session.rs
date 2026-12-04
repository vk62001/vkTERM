//! Reabrir las pestañas. Se guardan al salir y cada pocos segundos (macOS puede cerrar la
//! app sin avisar, p. ej. «Salir» desde el Dock): las pestañas, sus divisiones, la carpeta
//! de cada terminal y qué pestañas son un IDE. Al abrir la app se reabren con terminales
//! nuevos en esas carpetas; los programas y su historial no se recuperan. Un IDE cuya
//! carpeta aún no existe (un disco externo sin montar al iniciar sesión) se abre en cuanto
//! aparece.

use std::path::{Path, PathBuf};

use iced::Task;
use vkterm_model::{Command, Ide, Layout, Mode, PaneId, Shape};

use crate::config::{SavedTab, Session};
use crate::{App, Message};

/// Un IDE que espera a que aparezca su carpeta; `pane` es uno de los terminales de su pestaña.
pub struct PendingIde {
    pub pane: PaneId,
    pub folder: PathBuf,
    pub zone: u8,
}

impl App {
    pub(crate) fn session(&self) -> Session {
        let m = self.model.borrow();
        let cwd = |p: PaneId| self.with_term(p, |t| t.cwd()).flatten();
        // Las ventanas, numeradas por orden de aparición.
        let order = m.windows();
        let win = |w: u32| order.iter().position(|x| *x == w).unwrap_or(0) as u32;
        let tabs = m
            .tabs
            .iter()
            .map(|t| match &t.mode {
                Mode::Terminal(l) => {
                    let pending = self.pending_ide.iter().find(|p| l.contains(p.pane));
                    SavedTab { layout: l.shape(&cwd), focus: index(l, t.focus), folder: pending.map(|p| p.folder.clone()), zone: pending.map_or(0, |p| p.zone), window: win(t.window) }
                }
                Mode::Ide(ide) => {
                    let zones = [ide.explorer, ide.editor, ide.shell, ide.claude, ide.codex];
                    let zone = zones.iter().position(|z| *z == t.focus).map_or(1, |i| i as u8 + 1);
                    SavedTab { layout: ide.saved.shape(&cwd), focus: index(&ide.saved, ide.saved_focus), folder: Some(ide.folder.clone()), zone, window: win(t.window) }
                }
            })
            .collect();
        Session { tabs, active: m.active }
    }

    /// Guarda la sesión y la memoria de cada IDE abierto, si cambiaron.
    pub(crate) fn save_session(&mut self) {
        let ides: Vec<Ide> = self.model.borrow().tabs.iter().filter_map(|t| t.ide().cloned()).collect();
        for ide in ides {
            let mem = self.folder_memory(&ide);
            self.state.folders.insert(ide.folder, mem);
        }
        self.state.session = self.session();
        self.state.save_if_changed(&mut self.saved_state);
    }

    /// Reabre las pestañas guardadas; `None` si no había ninguna.
    pub(crate) fn restore_session(&mut self) -> Option<Task<Message>> {
        let s = self.state.session.clone();
        if s.tabs.is_empty() {
            return None;
        }
        let mut tasks = Vec::new();
        for t in &s.tabs {
            // Cada pestaña en su ventana (la 0 ya está abierta).
            if t.window != 0 && self.window_id(t.window).is_none() {
                tasks.push(self.open_window(t.window));
            }
            self.model.get_mut().use_window(t.window);
            let fx = self.model.get_mut().reopen_tab(&existing(&t.layout), t.focus);
            tasks.push(self.apply(fx));
            let (Some(folder), Some(pane)) = (&t.folder, self.model.get_mut().focus()) else { continue };
            if folder.is_dir() {
                tasks.push(self.open_ide(pane, folder, t.zone));
            } else {
                self.pending_ide.push(PendingIde { pane, folder: folder.clone(), zone: t.zone });
            }
        }
        let m = self.model.get_mut();
        m.set_active(s.active.min(m.tabs.len() - 1));
        let fx = m.focus().map(|p| m.focus_pane(p)).unwrap_or_default();
        tasks.push(self.apply(fx));
        if let Some(p) = self.pending_ide.first() {
            self.note(format!("«{}» aún no está disponible: su IDE se abrirá cuando aparezca", name(&p.folder)));
        }
        Some(Task::batch(tasks))
    }

    /// Convierte en IDE la pestaña de `pane`, con lo que se recuerda de la carpeta, sin
    /// tocar las carpetas recientes.
    fn open_ide(&mut self, pane: PaneId, folder: &Path, zone: u8) -> Task<Message> {
        if self.model.borrow().tabs.iter().any(|t| t.ide().is_some_and(|i| i.folder == folder)) {
            return Task::none();
        }
        let fx = self.model.get_mut().open_folder(Some(pane), folder);
        let mut tasks = vec![self.apply(fx)];
        self.restore_folder();
        if (2..=5).contains(&zone) {
            let fx = self.model.get_mut().run(Command::FocusZone(zone));
            tasks.push(self.apply(fx));
        }
        Task::batch(tasks)
    }

    /// Abre los IDE cuya carpeta acaba de aparecer, sin cambiar la pestaña que se ve.
    pub(crate) fn open_pending_ides(&mut self) -> Task<Message> {
        if !self.pending_ide.iter().any(|p| p.folder.is_dir()) {
            return Task::none();
        }
        let (ready, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pending_ide).into_iter().partition(|p| p.folder.is_dir());
        self.pending_ide = waiting;
        let (active, focus) = {
            let m = self.model.borrow();
            (m.active, m.focus())
        };
        let mut tasks = Vec::new();
        for p in ready {
            // Solo si su pestaña sigue ahí y sigue siendo de terminal.
            let still = {
                let m = self.model.borrow();
                m.tab_of(p.pane).is_some_and(|i| m.tabs[i].ide().is_none())
            };
            if still {
                tasks.push(self.open_ide(p.pane, &p.folder, p.zone));
                self.note(format!("«{}» ya está disponible: su IDE está abierto", name(&p.folder)));
            }
        }
        let m = self.model.get_mut();
        m.set_active(active.min(m.tabs.len().saturating_sub(1)));
        if let Some(f) = focus {
            let fx = m.focus_pane(f);
            tasks.push(self.apply(fx));
        }
        Task::batch(tasks)
    }
}

fn name(folder: &Path) -> String {
    folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| folder.display().to_string())
}

fn index(l: &Layout, pane: PaneId) -> usize {
    l.panes().iter().position(|p| *p == pane).unwrap_or(0)
}

/// La forma con la carpeta de inicio en lugar de las carpetas que ya no existen.
fn existing(s: &Shape) -> Shape {
    match s {
        Shape::Pane { cwd } => Shape::Pane { cwd: cwd.clone().filter(|d| d.is_dir()) },
        Shape::Split { axis, ratio, a, b } => Shape::Split { axis: *axis, ratio: *ratio, a: Box::new(existing(a)), b: Box::new(existing(b)) },
    }
}
