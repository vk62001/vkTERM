//! Explorador de archivos del IDE, con los estados de git.
//!
//! git se ejecuta en otro hilo, sin bloqueos opcionales, con rutas literales y con
//! `core.fsmonitor` desactivado (abrir una carpeta no ejecuta código del repositorio).

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub dir: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Git {
    Modified,
    Added,
    Deleted,
    Untracked,
    Conflict,
    Ignored,
}

#[derive(Clone, Debug, Default)]
pub struct GitInfo {
    pub branch: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub files: HashMap<PathBuf, Git>,
    pub dirty: bool,
}

/// Lo que pide una tecla en el explorador.
#[derive(Debug, PartialEq)]
pub enum KeyOutcome {
    Nothing,
    /// Enter: abrir el archivo y pasar al editor.
    Open(PathBuf),
    /// Espacio: abrirlo sin quitar el foco del explorador.
    Peek(PathBuf),
    /// ⇧F10: el menú del clic derecho de la entrada.
    Menu(PathBuf),
}

pub struct Explorer {
    /// Mostrar `.git`, `.DS_Store` y compañía (⌃H).
    pub show_hidden: bool,
    pub root: PathBuf,
    pub expanded: BTreeSet<PathBuf>,
    pub selected: Option<PathBuf>,
    cache: HashMap<PathBuf, Vec<Entry>>,
    pub git: GitInfo,
    pending_git: Arc<Mutex<Option<GitInfo>>>,
    git_running: Arc<Mutex<bool>>,
    /// Lo que muestra la barra lateral: los archivos o el control de código fuente.
    pub side: crate::scm_view::Side,
    pub scm: crate::scm_view::ScmState,
}

fn list(dir: &Path, hidden: bool) -> Vec<Entry> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<Entry> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !hidden && matches!(name.as_str(), ".git" | ".DS_Store" | ".svn" | ".hg" | "CVS" | "Thumbs.db") {
                return None;
            }
            let path = e.path();
            let dir = path.is_dir();
            Some(Entry { name, path, dir })
        })
        .collect();
    v.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    v
}

impl Explorer {
    pub fn new(root: PathBuf) -> Explorer {
        let mut e = Explorer {
            show_hidden: false,
            expanded: BTreeSet::from([root.clone()]),
            root,
            selected: None,
            cache: HashMap::new(),
            git: GitInfo::default(),
            pending_git: Arc::new(Mutex::new(None)),
            git_running: Arc::new(Mutex::new(false)),
            side: Default::default(),
            scm: Default::default(),
        };
        e.refresh();
        e
    }

    /// Vuelve a leer las carpetas abiertas.
    pub fn refresh(&mut self) {
        self.cache.clear();
        let dirs: Vec<PathBuf> = self.expanded.iter().cloned().collect();
        for d in dirs {
            if d.is_dir() {
                self.cache.insert(d.clone(), list(&d, self.show_hidden));
            } else {
                self.expanded.remove(&d);
            }
        }
    }

    /// Filas visibles: profundidad y entrada.
    pub fn rows(&self) -> Vec<(usize, &Entry)> {
        let mut out = Vec::new();
        self.rows_into(&self.root, 0, &mut out);
        out
    }

    fn rows_into<'a>(&'a self, dir: &Path, depth: usize, out: &mut Vec<(usize, &'a Entry)>) {
        if let Some(entries) = self.cache.get(dir) {
            for e in entries {
                out.push((depth, e));
                if e.dir && self.expanded.contains(&e.path) {
                    self.rows_into(&e.path, depth + 1, out);
                }
            }
        }
    }

    pub fn toggle(&mut self, dir: &Path) {
        if self.expanded.contains(dir) {
            self.expanded.retain(|p| !p.starts_with(dir));
        } else {
            self.expanded.insert(dir.to_path_buf());
            self.cache.insert(dir.to_path_buf(), list(dir, self.show_hidden));
        }
    }

    /// Las teclas del explorador (las de la 0.6): flechas, Inicio/Fin, Re Pág/Av Pág, Enter,
    /// Espacio, una letra salta a la siguiente entrada que empieza por ella, ⌃H muestra u
    /// oculta `.git` y demás, ⇧F10 abre el menú.
    pub fn key(&mut self, ev: &vkterm_term::key::KeyEvent) -> KeyOutcome {
        use vkterm_term::key::{Code, Mods};
        let mods = ev.mods.minus(Mods::LOCKS);
        let letter = ev.unshifted.or(ev.code.base_layout_char()).map(|c| c.to_ascii_lowercase());
        if mods == Mods::CTRL && letter == Some('h') {
            self.show_hidden = !self.show_hidden;
            self.refresh();
            return KeyOutcome::Nothing;
        }
        let rows: Vec<(usize, Entry)> = self.rows().into_iter().map(|(d, e)| (d, e.clone())).collect();
        if rows.is_empty() {
            return KeyOutcome::Nothing;
        }
        let i = self.selected.as_ref().and_then(|s| rows.iter().position(|(_, e)| &e.path == s));
        let last = rows.len() - 1;
        let go = |k: usize| Some(rows[k.min(last)].1.path.clone());
        const PAGE: usize = 15;
        match ev.code {
            Code::ArrowDown => self.selected = go(i.map_or(0, |i| i + 1)),
            Code::ArrowUp => self.selected = go(i.map_or(0, |i| i.saturating_sub(1))),
            Code::Home => self.selected = go(0),
            Code::End => self.selected = go(last),
            Code::PageDown => self.selected = go(i.map_or(0, |i| i + PAGE)),
            Code::PageUp => self.selected = go(i.map_or(0, |i| i.saturating_sub(PAGE))),
            Code::ArrowRight => {
                if let Some(e) = i.map(|i| &rows[i].1).filter(|e| e.dir) {
                    let p = e.path.clone();
                    if self.expanded.contains(&p) {
                        // Ya desplegada: al primer hijo.
                        if let Some((_, child)) = rows.get(i.unwrap() + 1).filter(|(_, c)| c.path.parent() == Some(&p)) {
                            self.selected = Some(child.path.clone());
                        }
                    } else {
                        self.toggle(&p);
                    }
                }
            }
            Code::ArrowLeft => {
                if let Some(i) = i {
                    let e = &rows[i].1;
                    if e.dir && self.expanded.contains(&e.path) {
                        let p = e.path.clone();
                        self.toggle(&p);
                    } else if let Some(parent) = e.path.parent().filter(|p| *p != self.root) {
                        self.selected = Some(parent.to_path_buf());
                    }
                }
            }
            Code::Enter | Code::Space => {
                if let Some(i) = i {
                    let e = rows[i].1.clone();
                    if e.dir {
                        self.toggle(&e.path);
                    } else if ev.code == Code::Space {
                        return KeyOutcome::Peek(e.path);
                    } else {
                        return KeyOutcome::Open(e.path);
                    }
                }
            }
            Code::F(10) if mods == Mods::SHIFT => {
                return KeyOutcome::Menu(self.selected.clone().unwrap_or_else(|| self.root.clone()));
            }
            _ if mods.is_empty() || mods == Mods::SHIFT => {
                // Una letra: la siguiente entrada (después de la seleccionada) que empieza por ella.
                if let Some(c) = ev.printable_text().and_then(|t| t.chars().next()).filter(|c| c.is_alphanumeric() || *c == '.' || *c == '_') {
                    let c = c.to_lowercase().next().unwrap_or(c);
                    let start = i.map_or(0, |i| i + 1);
                    let hit = (0..rows.len()).map(|k| (start + k) % rows.len()).find(|&k| rows[k].1.name.to_lowercase().starts_with(c));
                    if let Some(k) = hit {
                        self.selected = go(k);
                    }
                }
            }
            _ => {}
        }
        KeyOutcome::Nothing
    }

    /// Fila de la entrada seleccionada (para colocar el menú debajo de ella).
    pub fn selected_row(&self) -> Option<usize> {
        let s = self.selected.as_ref()?;
        self.rows().iter().position(|(_, e)| &e.path == s)
    }

    /// Estado de git de una entrada (las carpetas heredan el de su contenido).
    pub fn status(&self, e: &Entry) -> Option<Git> {
        if let Some(s) = self.git.files.get(&e.path) {
            return Some(*s);
        }
        if e.dir {
            let mut best = None;
            for (p, s) in &self.git.files {
                if p.starts_with(&e.path) && *s != Git::Ignored {
                    best = Some(match (best, *s) {
                        (Some(Git::Conflict), _) | (_, Git::Conflict) => Git::Conflict,
                        (_, s) => s,
                    });
                }
            }
            return best.map(|s| if s == Git::Added || s == Git::Untracked { s } else { Git::Modified });
        }
        None
    }

    /// Lanza `git status` en otro hilo; `wake` avisa a la interfaz al terminar.
    pub fn refresh_git(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        {
            let mut running = self.git_running.lock().unwrap();
            if *running {
                return;
            }
            *running = true;
        }
        let (root, slot, running) = (self.root.clone(), self.pending_git.clone(), self.git_running.clone());
        std::thread::spawn(move || {
            let info = git_status(&root);
            *slot.lock().unwrap() = Some(info);
            *running.lock().unwrap() = false;
            wake();
        });
    }

    /// Recoge el resultado de git si ya llegó. Devuelve si cambió algo.
    pub fn take_git(&mut self) -> bool {
        if let Some(info) = self.pending_git.lock().unwrap().take() {
            let changed = info.files != self.git.files || info.branch != self.git.branch || (info.ahead, info.behind) != (self.git.ahead, self.git.behind);
            self.git = info;
            return changed;
        }
        false
    }
}

fn git(root: &Path) -> Command {
    let mut c = Command::new("git");
    c.arg("-c").arg("core.fsmonitor=false").arg("--no-optional-locks").arg("-C").arg(root).env("GIT_LITERAL_PATHSPECS", "1").env("GIT_TERMINAL_PROMPT", "0");
    c.stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    c
}

/// `git status --porcelain=v2 -z --branch`, interpretado.
pub fn git_status(root: &Path) -> GitInfo {
    let mut info = GitInfo::default();
    let Ok(out) = git(root).args(["status", "--porcelain=v2", "-z", "--branch", "--untracked-files=all"]).output() else { return info };
    if !out.status.success() {
        return info;
    }
    let top = git(root).args(["rev-parse", "--show-toplevel"]).output().ok().and_then(|o| String::from_utf8(o.stdout).ok()).map(|s| PathBuf::from(s.trim()));
    let base = top.unwrap_or_else(|| root.to_path_buf());
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut fields = text.split('\0').peekable();
    while let Some(f) = fields.next() {
        if f.is_empty() {
            continue;
        }
        if let Some(b) = f.strip_prefix("# branch.head ") {
            info.branch = Some(b.to_string());
        } else if let Some(ab) = f.strip_prefix("# branch.ab ") {
            for part in ab.split(' ') {
                if let Some(n) = part.strip_prefix('+') {
                    info.ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = part.strip_prefix('-') {
                    info.behind = n.parse().unwrap_or(0);
                }
            }
        } else if f.starts_with("1 ") || f.starts_with("2 ") {
            let parts: Vec<&str> = f.splitn(if f.starts_with('1') { 9 } else { 10 }, ' ').collect();
            let xy = parts.get(1).copied().unwrap_or("..");
            let path = parts.last().copied().unwrap_or("");
            if f.starts_with('2') {
                fields.next(); // la ruta de origen del renombrado
            }
            let s = if xy.contains('D') {
                Git::Deleted
            } else if xy.starts_with('A') {
                Git::Added
            } else {
                Git::Modified
            };
            info.files.insert(base.join(path), s);
        } else if let Some(rest) = f.strip_prefix("u ") {
            if let Some(path) = rest.splitn(10, ' ').last() {
                info.files.insert(base.join(path), Git::Conflict);
            }
        } else if let Some(path) = f.strip_prefix("? ") {
            info.files.insert(base.join(path), Git::Untracked);
        } else if let Some(path) = f.strip_prefix("! ") {
            info.files.insert(base.join(path.trim_end_matches('/')), Git::Ignored);
        }
    }
    info.dirty = info.files.values().any(|s| *s != Git::Ignored);
    info
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arbol_y_estados_de_git() {
        let dir = std::env::temp_dir().join(format!("vkterm2-explorer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(dir.join("README.md"), "hola\n").unwrap();
        let root = dir.canonicalize().unwrap();
        let ok = Command::new("git").args(["init", "-q"]).current_dir(&root).status().is_ok_and(|s| s.success());
        let mut e = Explorer::new(root.clone());
        let names: Vec<_> = e.rows().iter().map(|(_, x)| x.name.clone()).collect();
        assert_eq!(names, vec!["src", "README.md"], "las carpetas primero");
        e.toggle(&root.join("src"));
        assert_eq!(e.rows().len(), 3);
        e.selected = Some(root.join("src/main.rs"));
        use vkterm_term::key::{Code, KeyEvent, Mods};
        let k = |c: Code, m: Mods| KeyEvent::us(c, m);
        assert_eq!(e.key(&KeyEvent::named(Code::Enter, Mods::NONE)), KeyOutcome::Open(root.join("src/main.rs")));
        assert_eq!(e.key(&k(Code::Space, Mods::NONE)), KeyOutcome::Peek(root.join("src/main.rs")));
        assert_eq!(e.key(&KeyEvent::named(Code::F(10), Mods::SHIFT)), KeyOutcome::Menu(root.join("src/main.rs")));
        e.key(&k(Code::Key('r'), Mods::NONE));
        assert_eq!(e.selected.as_deref(), Some(root.join("README.md").as_path()), "una letra salta");
        e.key(&KeyEvent::named(Code::Home, Mods::NONE));
        assert_eq!(e.selected.as_deref(), Some(root.join("src").as_path()));
        e.key(&KeyEvent::named(Code::ArrowRight, Mods::NONE));
        assert_eq!(e.selected.as_deref(), Some(root.join("src/main.rs").as_path()), "→ en una carpeta abierta baja al primer hijo");
        e.key(&KeyEvent::named(Code::End, Mods::NONE));
        assert_eq!(e.selected.as_deref(), Some(root.join("README.md").as_path()));
        if ok {
            assert!(!e.rows().iter().any(|(_, x)| x.name == ".git"));
            e.key(&k(Code::Key('h'), Mods::CTRL));
            assert!(e.rows().iter().any(|(_, x)| x.name == ".git"), "⌃H muestra .git");
            e.key(&k(Code::Key('h'), Mods::CTRL));
        }
        if ok {
            let info = git_status(&root);
            assert_eq!(info.files.get(&root.join("README.md")), Some(&Git::Untracked), "{info:?}");
            e.git = info;
            let src = e.rows()[0].1.clone();
            assert_eq!(e.status(&src), Some(Git::Untracked));
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
