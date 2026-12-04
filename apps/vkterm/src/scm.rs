//! Control de código fuente (⌃⇧G), como la vista «Source Control» de VS Code y la de
//! vkTERM 0.6: rama, commits por bajar y subir, fusión en curso, los grupos «Conflictos de
//! fusión», «Cambios preparados» y «Cambios», y el aviso de conflictos con otra rama
//! **antes** de fusionar (`git merge-tree`, sin tocar el árbol de trabajo).
//!
//! Aquí solo está git (leer el estado y las órdenes); la vista está en `main.rs`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    Conflicts,
    Staged,
    Changes,
    /// Archivos que chocarían al fusionar con la rama comparada.
    Compare,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Conflicts => "CONFLICTOS DE FUSIÓN",
            Group::Staged => "CAMBIOS PREPARADOS",
            Group::Changes => "CAMBIOS",
            Group::Compare => "CONFLICTOS AL FUSIONAR",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// Ruta absoluta.
    pub path: PathBuf,
    /// Ruta dentro del repositorio.
    pub rel: String,
    /// La letra de VS Code: M, A, D, R, U (sin seguimiento), ! (conflicto).
    pub letter: char,
    pub group: Group,
}

impl Change {
    pub fn name(&self) -> String {
        self.rel.rsplit('/').next().unwrap_or(&self.rel).to_string()
    }

    /// Carpeta, en gris al lado del nombre.
    pub fn dir(&self) -> String {
        self.rel.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default()
    }
}

/// La rama actual comparada con otra (la principal, o la que se eligió).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Compare {
    pub target: String,
    /// Commits de la rama actual que no tiene la otra, y al revés.
    pub ahead: u32,
    pub behind: u32,
    /// El árbol que resultaría de la fusión (para ver un archivo con sus marcas).
    pub tree: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub is_repo: bool,
    /// Raíz del repositorio.
    pub top: PathBuf,
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// «fusión», «rebase», «cherry-pick»… si hay una en curso.
    pub operation: Option<String>,
    /// El mensaje que propone git durante una fusión.
    pub merge_msg: Option<String>,
    pub changes: Vec<Change>,
    pub compare: Option<Compare>,
}

impl Status {
    pub fn group(&self, g: Group) -> Vec<&Change> {
        self.changes.iter().filter(|c| c.group == g).collect()
    }

    pub fn count(&self, g: Group) -> usize {
        self.changes.iter().filter(|c| c.group == g).count()
    }
}

pub fn git(root: &Path) -> Command {
    let mut c = Command::new("git");
    c.arg("-c").arg("core.fsmonitor=false").arg("-C").arg(root).env("GIT_TERMINAL_PROMPT", "0").env("GIT_LITERAL_PATHSPECS", "1");
    c.stdin(Stdio::null());
    c
}

fn out(root: &Path, args: &[&str]) -> Option<String> {
    let o = git(root).args(args).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim_end().to_string())
}

/// Primera línea útil del error de git.
pub fn error_of(o: &Output) -> String {
    let err = String::from_utf8_lossy(&o.stderr);
    let out = String::from_utf8_lossy(&o.stdout);
    err.lines().chain(out.lines()).map(str::trim).find(|l| !l.is_empty() && !l.starts_with("hint:")).unwrap_or("error").to_string()
}

/// Ejecuta una orden de git y devuelve el error, si lo hubo.
pub fn run(root: &Path, args: &[&str]) -> Result<(), String> {
    match git(root).args(args).output() {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(format!("git {}: {}", args.first().unwrap_or(&""), error_of(&o))),
        Err(e) => Err(format!("git: {e}")),
    }
}

/// La rama con la que comparar si no se eligió otra: main, master o la de origin/HEAD.
pub fn default_target(root: &Path, current: Option<&str>) -> Option<String> {
    let exists = |b: &str| out(root, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{b}")]).is_some();
    let candidates = ["main", "master"].into_iter().map(String::from).chain(out(root, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]));
    candidates.filter(|b| Some(b.as_str()) != current).find(|b| exists(b) || b.starts_with("origin/"))
}

/// Ramas locales y remotas (para «Comparar con otra rama…»).
pub fn branches(root: &Path) -> Vec<String> {
    out(root, &["for-each-ref", "--format=%(refname:short)", "refs/heads", "refs/remotes"])
        .map(|s| s.lines().filter(|l| !l.ends_with("/HEAD")).map(String::from).collect())
        .unwrap_or_default()
}

pub fn read(root: &Path, target: Option<&str>) -> Status {
    let mut st = Status::default();
    let Some(top) = out(root, &["rev-parse", "--show-toplevel"]) else { return st };
    st.is_repo = true;
    st.top = PathBuf::from(&top);
    let Ok(o) = git(root).args(["status", "--porcelain=v2", "-z", "--branch", "--untracked-files=all"]).stderr(Stdio::null()).output() else { return st };
    let text = String::from_utf8_lossy(&o.stdout).into_owned();
    let mut fields = text.split('\0');
    let push = |rel: &str, letter: char, group: Group, st: &mut Status| {
        st.changes.push(Change { path: st.top.join(rel), rel: rel.to_string(), letter, group });
    };
    while let Some(f) = fields.next() {
        if let Some(b) = f.strip_prefix("# branch.head ") {
            st.branch = (b != "(detached)").then(|| b.to_string());
        } else if let Some(u) = f.strip_prefix("# branch.upstream ") {
            st.upstream = Some(u.to_string());
        } else if let Some(ab) = f.strip_prefix("# branch.ab ") {
            for part in ab.split(' ') {
                if let Some(n) = part.strip_prefix('+') {
                    st.ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = part.strip_prefix('-') {
                    st.behind = n.parse().unwrap_or(0);
                }
            }
        } else if f.starts_with("1 ") || f.starts_with("2 ") {
            let renamed = f.starts_with('2');
            let parts: Vec<&str> = f.splitn(if renamed { 10 } else { 9 }, ' ').collect();
            let xy: Vec<char> = parts.get(1).copied().unwrap_or("..").chars().collect();
            let rel = parts.last().copied().unwrap_or("");
            if renamed {
                fields.next(); // la ruta de origen
            }
            let letter = |c: char| match c {
                'A' => 'A',
                'D' => 'D',
                'R' => 'R',
                'C' => 'C',
                _ => 'M',
            };
            if xy.first().is_some_and(|c| *c != '.') {
                push(rel, letter(xy[0]), Group::Staged, &mut st);
            }
            if xy.get(1).is_some_and(|c| *c != '.') {
                push(rel, letter(xy[1]), Group::Changes, &mut st);
            }
        } else if let Some(rest) = f.strip_prefix("u ") {
            if let Some(rel) = rest.splitn(10, ' ').last() {
                push(rel, '!', Group::Conflicts, &mut st);
            }
        } else if let Some(rel) = f.strip_prefix("? ") {
            push(rel, 'U', Group::Changes, &mut st);
        }
    }
    st.changes.sort_by(|a, b| a.rel.cmp(&b.rel));
    let git_dir = out(root, &["rev-parse", "--absolute-git-dir"]).map(PathBuf::from);
    if let Some(g) = &git_dir {
        st.operation = if g.join("MERGE_HEAD").exists() {
            Some("fusión".into())
        } else if g.join("rebase-merge").exists() || g.join("rebase-apply").exists() {
            Some("rebase".into())
        } else if g.join("CHERRY_PICK_HEAD").exists() {
            Some("cherry-pick".into())
        } else if g.join("REVERT_HEAD").exists() {
            Some("revert".into())
        } else {
            None
        };
        if st.operation.is_some() {
            st.merge_msg = std::fs::read_to_string(g.join("MERGE_MSG")).ok().map(|m| m.lines().filter(|l| !l.starts_with('#')).collect::<Vec<_>>().join("\n").trim().to_string());
        }
    }
    let target = target.map(String::from).or_else(|| default_target(root, st.branch.as_deref()));
    if let (Some(t), Some(_)) = (target, st.branch.as_ref()) {
        if out(root, &["rev-parse", "--verify", "--quiet", &t]).is_some() {
            st.compare = Some(compare(root, &t, &mut st.changes, &st.top.clone()));
        }
    }
    st
}

/// Compara HEAD con otra rama: commits de cada lado y si la fusión tendría conflictos.
fn compare(root: &Path, target: &str, changes: &mut Vec<Change>, top: &Path) -> Compare {
    let mut c = Compare { target: target.to_string(), ..Default::default() };
    if let Some(s) = out(root, &["rev-list", "--left-right", "--count", &format!("HEAD...{target}")]) {
        let mut it = s.split_whitespace().map(|n| n.parse().unwrap_or(0));
        c.ahead = it.next().unwrap_or(0);
        c.behind = it.next().unwrap_or(0);
    }
    if c.behind == 0 {
        return c; // nada que traer: no puede haber conflictos
    }
    // Código 1 = hay conflictos; la primera línea es el árbol y luego los archivos.
    if let Ok(o) = git(root).args(["merge-tree", "--write-tree", "--name-only", "--no-messages", "HEAD", target]).stderr(Stdio::null()).output() {
        let text = String::from_utf8_lossy(&o.stdout).into_owned();
        let mut lines = text.lines();
        c.tree = lines.next().map(String::from).filter(|t| t.len() >= 40);
        if o.status.code() == Some(1) {
            let mut seen = std::collections::HashSet::new();
            for rel in lines.take_while(|l| !l.is_empty()) {
                if seen.insert(rel.to_string()) {
                    changes.push(Change { path: top.join(rel), rel: rel.to_string(), letter: '!', group: Group::Compare });
                }
            }
        }
    }
    c
}

/// Lectura en segundo plano: la vista pide y recoge cuando la despiertan.
#[derive(Default, Clone)]
pub struct Reader {
    slot: Arc<Mutex<Option<Status>>>,
    running: Arc<Mutex<bool>>,
}

impl Reader {
    pub fn request(&self, root: PathBuf, target: Option<String>, wake: Arc<dyn Fn() + Send + Sync>) {
        {
            let mut r = self.running.lock().unwrap_or_else(|e| e.into_inner());
            if *r {
                return;
            }
            *r = true;
        }
        let (slot, running) = (self.slot.clone(), self.running.clone());
        std::thread::spawn(move || {
            let st = read(&root, target.as_deref());
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(st);
            *running.lock().unwrap_or_else(|e| e.into_inner()) = false;
            wake();
        });
    }

    pub fn take(&self) -> Option<Status> {
        self.slot.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

pub fn stage(root: &Path, rels: &[&str]) -> Result<(), String> {
    let mut args = vec!["add", "-A", "--"];
    args.extend_from_slice(rels);
    run(root, &args)
}

pub fn unstage(root: &Path, rels: &[&str]) -> Result<(), String> {
    // Sin ningún commit aún no hay HEAD al que volver: se quita del índice.
    let has_head = out(root, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_some();
    let mut args = if has_head { vec!["restore", "--staged", "--"] } else { vec!["rm", "--cached", "-r", "-q", "--"] };
    args.extend_from_slice(rels);
    run(root, &args)
}

/// Deshace los cambios sin preparar de un archivo con seguimiento.
pub fn discard(root: &Path, rel: &str) -> Result<(), String> {
    run(root, &["restore", "--worktree", "--", rel])
}

/// Si un archivo aún tiene marcas de conflicto.
pub fn has_markers(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|t| t.lines().any(|l| l.starts_with("<<<<<<< ") || l.starts_with(">>>>>>> ")))
}

/// El texto que se muestra al abrir un cambio: las diferencias, o el archivo fusionado
/// con sus marcas si es un conflicto con la rama comparada.
pub fn diff_text(root: &Path, c: &Change, compare: Option<&Compare>) -> String {
    let output = match c.group {
        Group::Staged => git(root).args(["diff", "--cached", "--", &c.rel]).output(),
        Group::Changes if c.letter == 'U' => git(root).args(["diff", "--no-index", "--", "/dev/null", &c.rel]).current_dir(root).output(),
        Group::Changes | Group::Conflicts => git(root).args(["diff", "--", &c.rel]).output(),
        Group::Compare => match compare.and_then(|k| k.tree.as_ref()) {
            Some(tree) => git(root).args(["show", &format!("{tree}:{}", c.rel)]).output(),
            None => return String::new(),
        },
    };
    output.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

/// Historial de un archivo (siguiendo los renombrados) o su blame, como texto.
pub fn file_report(root: &Path, path: &Path, blame: bool) -> Result<String, String> {
    let o = if blame {
        git(root).args(["blame", "--date=short", "--"]).arg(path).output()
    } else {
        git(root).args(["log", "--follow", "--date=short", "--format=%h  %ad  %<(16,trunc)%an  %s", "--stat", "--"]).arg(path).output()
    }
    .map_err(|e| format!("git: {e}"))?;
    if !o.status.success() {
        return Err(format!("git: {}", error_of(&o)));
    }
    let text = String::from_utf8_lossy(&o.stdout).into_owned();
    if text.trim().is_empty() { Err("Ese archivo no tiene historial en git".into()) } else { Ok(text) }
}

/// Guarda un texto con este nombre en la carpeta temporal de vkTERM 2.
pub fn temp_named(name: &str, text: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("vkterm2-git-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let p = dir.join(name);
    std::fs::write(&p, text)?;
    Ok(p)
}

/// Guarda el texto en un archivo temporal para abrirlo en el editor.
pub fn temp_file(c: &Change, text: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("vkterm2-git-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let safe = c.rel.replace('/', "__");
    let name = match c.group {
        Group::Compare => format!("fusion__{safe}"),
        _ => format!("{safe}.diff"),
    };
    let p = dir.join(name);
    std::fs::write(&p, text)?;
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(dir: &Path, args: &[&str]) {
        let ok = Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "init.defaultBranch=main"]).args(args).current_dir(dir).output().unwrap();
        assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
    }

    #[test]
    fn grupos_preparar_y_conflictos_antes_de_fusionar() {
        let dir = std::env::temp_dir().join(format!("vkterm2-scm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let root = dir.canonicalize().unwrap();
        sh(&root, &["init", "-q"]);
        std::fs::write(root.join("a.txt"), "uno\n").unwrap();
        std::fs::write(root.join("src/b.txt"), "dos\n").unwrap();
        sh(&root, &["add", "-A"]);
        sh(&root, &["commit", "-qm", "inicio"]);
        // Otra rama cambia a.txt de una forma y main de otra: chocarán.
        sh(&root, &["checkout", "-qb", "tema"]);
        std::fs::write(root.join("a.txt"), "uno de tema\n").unwrap();
        sh(&root, &["commit", "-qam", "tema"]);
        sh(&root, &["checkout", "-q", "main"]);
        std::fs::write(root.join("a.txt"), "uno de main\n").unwrap();
        sh(&root, &["commit", "-qam", "main"]);
        // Cambios: uno preparado, uno sin preparar y uno nuevo.
        std::fs::write(root.join("src/b.txt"), "dos bis\n").unwrap();
        sh(&root, &["add", "src/b.txt"]);
        std::fs::write(root.join("src/b.txt"), "dos tris\n").unwrap();
        std::fs::write(root.join("nuevo.txt"), "x\n").unwrap();

        let st = read(&root, Some("tema"));
        assert!(st.is_repo);
        assert_eq!(st.branch.as_deref(), Some("main"));
        let staged: Vec<_> = st.group(Group::Staged).iter().map(|c| (c.rel.clone(), c.letter)).collect();
        assert_eq!(staged, vec![("src/b.txt".to_string(), 'M')]);
        let changes: Vec<_> = st.group(Group::Changes).iter().map(|c| (c.rel.clone(), c.letter)).collect();
        assert_eq!(changes, vec![("nuevo.txt".to_string(), 'U'), ("src/b.txt".to_string(), 'M')]);
        let cmp = st.compare.clone().unwrap();
        assert_eq!((cmp.ahead, cmp.behind), (1, 1));
        let conflicts: Vec<_> = st.group(Group::Compare).iter().map(|c| c.rel.clone()).collect();
        assert_eq!(conflicts, vec!["a.txt"]);
        let merged = diff_text(&root, st.group(Group::Compare)[0], Some(&cmp));
        assert!(merged.contains("<<<<<<<") && merged.contains("uno de tema"), "{merged}");
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "uno de main\n", "merge-tree no toca el árbol de trabajo");

        stage(&root, &["nuevo.txt", "src/b.txt"]).unwrap();
        let st = read(&root, Some("tema"));
        assert_eq!(st.count(Group::Changes), 0);
        assert_eq!(st.count(Group::Staged), 2);
        unstage(&root, &["nuevo.txt"]).unwrap();
        assert_eq!(read(&root, Some("tema")).group(Group::Changes)[0].letter, 'U');
        discard(&root, "src/b.txt").unwrap_or(());

        // Una fusión de verdad: el conflicto pasa al grupo de la fusión.
        sh(&root, &["commit", "-qm", "b"]);
        let _ = Command::new("git").args(["merge", "-q", "tema"]).current_dir(&root).output();
        let st = read(&root, None);
        assert_eq!(st.operation.as_deref(), Some("fusión"));
        assert_eq!(st.group(Group::Conflicts).iter().map(|c| c.rel.as_str()).collect::<Vec<_>>(), vec!["a.txt"]);
        assert!(has_markers(&root.join("a.txt")));
        assert!(st.merge_msg.as_deref().is_some_and(|m| m.contains("tema")), "{:?}", st.merge_msg);
        let _ = std::fs::remove_dir_all(dir);
    }
}
