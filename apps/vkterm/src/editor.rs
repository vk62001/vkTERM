//! Editor nativo mínimo del IDE (etapa 1 de §6.8 de la auditoría): abrir, editar y
//! guardar archivos, pestañas, cambios sin guardar, deshacer y resaltado de sintaxis.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use iced::widget::text_editor::{Action, Content, Cursor, Edit, Motion, Position};

/// Tamaño máximo que se abre (los archivos grandes se abren mejor en un terminal).
const MAX_BYTES: u64 = 8 * 1024 * 1024;
const UNDO_LIMIT: usize = 200;

/// Coloca el cursor. `move_to` de iced deja la selección anterior si no se le da otra: sin
/// ancla, la selección queda vacía (en el propio cursor).
/// La posición se ajusta al texto: fuera de él, cosmic-text se cae al recolocar.
pub fn place(content: &mut Content, cursor: Cursor) {
    let fit = |p: Position| {
        let line = p.line.min(content.line_count().saturating_sub(1));
        let text = content.line(line).map(|l| l.text.into_owned()).unwrap_or_default();
        let mut column = p.column.min(text.len());
        while !text.is_char_boundary(column) {
            column -= 1;
        }
        Position { line, column }
    };
    let position = fit(cursor.position);
    let selection = Some(cursor.selection.map_or(position, fit));
    content.move_to(Cursor { position, selection });
    if cursor.selection.is_none() {
        // Con una selección (aunque esté vacía) la primera flecha solo la quitaría: un
        // movimiento a la izquierda la quita y deja el cursor donde está.
        content.perform(Action::Move(Motion::Left));
    }
}

const PAIRS: [(char, char); 6] = [('(', ')'), ('[', ']'), ('{', '}'), ('"', '"'), ('\'', '\''), ('`', '`')];

/// Brackets y comillas como en VS Code: al abrir se añade el cierre, con selección se
/// envuelve, al escribir el cierre que ya está se salta y ⌫ entre la pareja borra las dos.
fn pairs(content: &Content, action: Action) -> Vec<Action> {
    let c = content.cursor();
    let line = content.line(c.position.line).map(|l| l.text.into_owned()).unwrap_or_default();
    let col = c.position.column.min(line.len());
    let before = line[..col].chars().next_back();
    let after = line[col..].chars().next();
    let selected = content.selection().filter(|s| !s.is_empty() && c.selection.is_some_and(|a| a != c.position));
    match action {
        Action::Edit(Edit::Insert(ch)) => {
            if let Some(&(open, close)) = PAIRS.iter().find(|(o, _)| *o == ch) {
                if let Some(sel) = selected {
                    return vec![Action::Edit(Edit::Paste(std::sync::Arc::new(format!("{open}{sel}{close}"))))];
                }
                if open == close && after == Some(close) {
                    return vec![Action::Move(Motion::Right)];
                }
                let free_after = after.is_none_or(|a| a.is_whitespace() || PAIRS.iter().any(|(_, c)| *c == a) || a == ',' || a == ';');
                // Una comilla detrás de una letra es un apóstrofo (don't), no una cadena.
                let quote_ok = open != close || before.is_none_or(|b| !b.is_alphanumeric());
                if free_after && quote_ok {
                    return vec![Action::Edit(Edit::Insert(open)), Action::Edit(Edit::Insert(close)), Action::Move(Motion::Left)];
                }
            } else if PAIRS.iter().any(|(_, c)| *c == ch) && after == Some(ch) && selected.is_none() {
                return vec![Action::Move(Motion::Right)];
            }
            vec![action]
        }
        // Enter conserva la sangría; entre una pareja abre un bloque sangrado.
        Action::Edit(Edit::Enter) if selected.is_none() => {
            let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            let unit = if indent.contains('\t') { "\t" } else { "    " };
            match (before, after) {
                (Some(b), Some(a)) if b != a && PAIRS.contains(&(b, a)) => vec![
                    Action::Edit(Edit::Paste(std::sync::Arc::new(format!("\n{indent}{unit}\n{indent}")))),
                    Action::Move(Motion::Up),
                    Action::Move(Motion::End),
                ],
                _ if indent.is_empty() => vec![action],
                _ => vec![Action::Edit(Edit::Paste(std::sync::Arc::new(format!("\n{indent}"))))],
            }
        }
        Action::Edit(Edit::Backspace) if selected.is_none() => {
            match (before, after) {
                (Some(b), Some(a)) if PAIRS.contains(&(b, a)) => vec![Action::Edit(Edit::Delete), Action::Edit(Edit::Backspace)],
                _ => vec![action],
            }
        }
        _ => vec![action],
    }
}

/// Byte del texto entero que corresponde a una posición (línea, byte de la línea).
pub fn offset(text: &str, p: Position) -> usize {
    let mut start = 0;
    for (i, l) in text.split('\n').enumerate() {
        if i == p.line {
            return start + p.column.min(l.len());
        }
        start += l.len() + 1;
    }
    text.len()
}

/// Lo contrario de [`offset`].
/// Dónde aparece `find` en `text` (literal, sin distinguir mayúsculas): rangos de bytes
/// que no se solapan.
pub fn matches(text: &str, find: &str) -> Vec<(usize, usize)> {
    let needle: Vec<char> = find.chars().flat_map(char::to_lowercase).collect();
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    let mut i = 0;
    while i < text.len() {
        let mut lower = text[i..].chars().flat_map(char::to_lowercase);
        if needle.iter().all(|c| lower.next() == Some(*c)) {
            // Cuántos bytes ocupa la coincidencia en el original.
            let mut taken = 0;
            let mut len = 0;
            for ch in text[i..].chars() {
                if taken >= needle.len() {
                    break;
                }
                taken += ch.to_lowercase().count();
                len += ch.len_utf8();
            }
            out.push((i, i + len));
            i += len.max(1);
        } else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out
}

pub fn position(text: &str, off: usize) -> Position {
    let off = off.min(text.len());
    let before = &text[..off];
    let line = before.matches('\n').count();
    let column = off - before.rfind('\n').map_or(0, |i| i + 1);
    Position { line, column }
}

/// Principio y fin (bytes) de lo que abarca un cursor.
fn span(text: &str, c: &Cursor) -> (usize, usize) {
    let h = offset(text, c.position);
    let a = c.selection.map_or(h, |s| offset(text, s));
    (h.min(a), h.max(a))
}

/// La palabra (letras, números y `_`) que toca el byte `at`.
fn word_at(text: &str, at: usize) -> (usize, usize) {
    let w = |c: char| c.is_alphanumeric() || c == '_';
    let s = text[..at].char_indices().rev().take_while(|(_, c)| w(*c)).last().map_or(at, |(i, _)| i);
    let e = text[at..].char_indices().find(|(_, c)| !w(*c)).map_or(text.len(), |(i, _)| at + i);
    (s, e)
}

/// Hace la acción en cada cursor, del último al primero del texto: así lo que cambia uno no
/// mueve a los que faltan, y a los ya hechos se les suma lo que creció o menguó el texto.
/// Pegar tantas líneas como cursores pone una en cada uno (como VS Code).
fn multi(d: &mut Doc, action: Action) {
    let text = d.content.text();
    let to = |c: &Cursor, main: bool| {
        let h = offset(&text, c.position);
        (h, c.selection.map(|s| offset(&text, s)).filter(|a| *a != h), main)
    };
    let mut cs: Vec<(usize, Option<usize>, bool)> = std::iter::once(to(&d.content.cursor(), true)).chain(d.extra.iter().map(|c| to(c, false))).collect();
    cs.sort_by_key(|c| std::cmp::Reverse(c.0.max(c.1.unwrap_or(0))));
    cs.dedup_by_key(|c| (c.0, c.1));
    let n = cs.len();
    let pieces: Option<Vec<String>> = match &action {
        Action::Edit(Edit::Paste(t)) => {
            let ls: Vec<String> = t.strip_suffix('\n').unwrap_or(t).split('\n').map(String::from).collect();
            (ls.len() == n).then_some(ls)
        }
        _ => None,
    };
    for i in 0..n {
        let before = d.content.text();
        let (h, a, _) = cs[i];
        place(&mut d.content, Cursor { position: position(&before, h), selection: a.map(|a| position(&before, a)) });
        let act = match &pieces {
            Some(p) => Action::Edit(Edit::Paste(std::sync::Arc::new(p[n - 1 - i].clone()))),
            None => action.clone(),
        };
        let acts = if act.is_edit() { pairs(&d.content, act) } else { vec![act] };
        for x in acts {
            d.content.perform(x);
        }
        let after = d.content.text();
        let delta = after.len() as isize - before.len() as isize;
        let c = d.content.cursor();
        let h = offset(&after, c.position);
        cs[i].0 = h;
        cs[i].1 = c.selection.map(|s| offset(&after, s)).filter(|a| *a != h);
        for done in cs.iter_mut().take(i) {
            done.0 = done.0.saturating_add_signed(delta);
            done.1 = done.1.map(|a| a.saturating_add_signed(delta));
        }
    }
    let text = d.content.text();
    let at = |c: &(usize, Option<usize>, bool)| Cursor { position: position(&text, c.0), selection: c.1.map(|a| position(&text, a)) };
    let main = cs.iter().find(|c| c.2).copied().unwrap_or(cs[0]);
    let mut seen = vec![main.0];
    d.extra = cs.iter().filter(|c| !c.2).filter(|c| {
        let new = !seen.contains(&c.0);
        seen.push(c.0);
        new
    }).map(at).collect();
    place(&mut d.content, at(&main));
}

pub struct Doc {
    pub path: PathBuf,
    pub content: Content,
    pub dirty: bool,
    /// Lo que hay en el disco: un cambio que vuelve a ello deja de contar como cambio.
    saved: String,
    undo: Vec<String>,
    redo: Vec<String>,
    last_edit: Option<Instant>,
    /// Sube con cada cambio del texto (el servidor de lenguaje recibe la versión nueva).
    pub rev: u64,
    /// Los cursores de más (⌘D, ⌘⇧L); el principal es el del `Content`.
    pub extra: Vec<Cursor>,
}

impl Doc {
    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "sin título".into())
    }

    /// Lenguaje para el resaltado: la extensión, o el nombre para los archivos conocidos.
    pub fn syntax(&self) -> String {
        let name = self.name();
        match name.as_str() {
            "Makefile" | "makefile" => "make".into(),
            "Dockerfile" => "dockerfile".into(),
            n if n.starts_with(".zsh") || n.starts_with(".bash") => "sh".into(),
            _ => self.path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "txt".into()),
        }
    }
}

/// «Editor: dividir»: la otra mitad, que muestra un archivo abierto con su propio cursor y
/// desplazamiento. Solo se escribe en la mitad activa (la del `Doc`); al hacer clic en esta,
/// se intercambian ([`Editor::focus_split`]). Si el archivo cambia, se rehace ([`Editor::sync_split`]).
pub struct Split {
    pub path: PathBuf,
    pub content: Content,
    pub rev: u64,
    /// Una encima de otra (si no, lado a lado).
    pub vertical: bool,
    /// La mitad activa es la primera (izquierda o arriba).
    pub active_first: bool,
    pub id: iced::widget::Id,
}

/// Un `Content` nuevo con el mismo texto y cursor.
fn copy_of(content: &Content) -> Content {
    let mut c = Content::with_text(&content.text());
    place(&mut c, content.cursor());
    c
}

pub struct Editor {
    pub split: Option<Split>,
    pub docs: Vec<Doc>,
    pub active: usize,
    pub id: iced::widget::Id,
    /// Dónde empieza el texto en la ventana (lo apunta el dibujo): el clic derecho coloca
    /// el cursor con ello.
    pub origin: std::rc::Rc<std::cell::Cell<iced::Point>>,
}

impl Editor {
    pub fn new() -> Editor {
        Editor { split: None, docs: Vec::new(), active: 0, id: iced::widget::Id::unique(), origin: Default::default() }
    }

    pub fn doc(&self) -> Option<&Doc> {
        self.docs.get(self.active)
    }

    pub fn any_dirty(&self) -> bool {
        self.docs.iter().any(|d| d.dirty)
    }

    pub fn open(&mut self, path: &Path) -> Result<(), String> {
        if let Some(i) = self.docs.iter().position(|d| d.path == path) {
            self.active = i;
            return Ok(());
        }
        let meta = std::fs::metadata(path).map_err(|e| format!("No se puede abrir {}: {e}", path.display()))?;
        if meta.len() > MAX_BYTES {
            return Err(format!("{} pesa {} MB: ábrelo en un terminal", path.display(), meta.len() / 1024 / 1024));
        }
        let bytes = std::fs::read(path).map_err(|e| format!("No se puede leer {}: {e}", path.display()))?;
        let text = String::from_utf8(bytes).map_err(|_| format!("{} no es texto UTF-8", path.display()))?;
        self.docs.push(Doc { path: path.to_path_buf(), content: Content::with_text(&text), dirty: false, saved: text, undo: Vec::new(), redo: Vec::new(), last_edit: None, rev: 0, extra: Vec::new() });
        self.active = self.docs.len() - 1;
        Ok(())
    }

    /// Archivo nuevo sin guardar en la carpeta del proyecto.
    pub fn new_file(&mut self, folder: &Path) {
        let mut n = 1;
        let path = loop {
            let p = folder.join(if n == 1 { "sin-titulo.txt".to_string() } else { format!("sin-titulo-{n}.txt") });
            if !p.exists() && !self.docs.iter().any(|d| d.path == p) {
                break p;
            }
            n += 1;
        };
        self.docs.push(Doc { path, content: Content::new(), dirty: true, saved: String::from("\u{0}"), undo: Vec::new(), redo: Vec::new(), last_edit: None, rev: 0, extra: Vec::new() });
        self.active = self.docs.len() - 1;
    }

    pub fn perform(&mut self, action: Action) {
        let Some(d) = self.docs.get_mut(self.active) else { return };
        if !d.extra.is_empty() {
            match action {
                Action::Scroll { .. } => {}
                Action::Edit(_) | Action::Move(_) | Action::Select(_) => {}
                // Un clic, seleccionar la palabra o todo: vuelve a un solo cursor.
                _ => d.extra.clear(),
            }
        }
        if action.is_edit() {
            // Las ediciones seguidas (menos de 1 s entre ellas) se deshacen juntas.
            let now = Instant::now();
            if d.last_edit.is_none_or(|t| now.duration_since(t) > Duration::from_secs(1)) || matches!(action, Action::Edit(Edit::Paste(_))) {
                d.undo.push(d.content.text());
                if d.undo.len() > UNDO_LIMIT {
                    d.undo.remove(0);
                }
            }
            d.last_edit = Some(now);
            d.redo.clear();
            if d.extra.is_empty() {
                for a in pairs(&d.content, action) {
                    d.content.perform(a);
                }
            } else {
                multi(d, action);
            }
            d.rev += 1;
            d.dirty = d.content.text() != d.saved;
        } else {
            d.last_edit = None;
            if d.extra.is_empty() || matches!(action, Action::Scroll { .. }) {
                d.content.perform(action);
            } else {
                multi(d, action);
            }
        }
    }

    /// ⌘D: sin selección, selecciona la palabra del cursor; con ella, añade un cursor en la
    /// siguiente aparición (da la vuelta al final; las ya elegidas se saltan).
    pub fn add_next_occurrence(&mut self) {
        let Some(d) = self.docs.get_mut(self.active) else { return };
        let text = d.content.text();
        let main = d.content.cursor();
        let (h, a) = (offset(&text, main.position), main.selection.map(|s| offset(&text, s)));
        let Some(a) = a.filter(|a| *a != h) else {
            let (s, e) = word_at(&text, h);
            if s < e {
                place(&mut d.content, Cursor { position: position(&text, e), selection: Some(position(&text, s)) });
            }
            return;
        };
        let (s, e) = (h.min(a), h.max(a));
        let needle = &text[s..e];
        let taken: Vec<usize> = std::iter::once(s).chain(d.extra.iter().map(|c| span(&text, c).0)).collect();
        let found = text[e..].match_indices(needle).map(|(i, _)| e + i).chain(text[..s].match_indices(needle).map(|(i, _)| i)).find(|i| !taken.contains(i));
        if let Some(i) = found {
            d.extra.push(main);
            place(&mut d.content, Cursor { position: position(&text, i + needle.len()), selection: Some(position(&text, i)) });
        }
    }

    /// ⌘⇧L: un cursor en cada aparición de la selección (o de la palabra del cursor).
    pub fn select_all_occurrences(&mut self) {
        let Some(d) = self.docs.get_mut(self.active) else { return };
        let text = d.content.text();
        let (mut s, mut e) = span(&text, &d.content.cursor());
        if s == e {
            (s, e) = word_at(&text, s);
            if s == e {
                return;
            }
        }
        let needle = text[s..e].to_string();
        let at = |i: usize| Cursor { position: position(&text, i + needle.len()), selection: Some(position(&text, i)) };
        d.extra = text.match_indices(&needle).map(|(i, _)| i).filter(|i| *i != s).map(at).collect();
        place(&mut d.content, at(s));
    }

    /// Esc: deja solo el cursor principal. Dice si había más.
    pub fn single_cursor(&mut self) -> bool {
        let Some(d) = self.docs.get_mut(self.active) else { return false };
        let had = !d.extra.is_empty();
        d.extra.clear();
        had
    }

    fn restore(d: &mut Doc, text: String) {
        let cursor = d.content.cursor();
        d.content = Content::with_text(&text);
        d.extra.clear();
        place(&mut d.content, cursor);
        d.rev += 1;
        d.dirty = d.content.text() != d.saved;
        d.last_edit = None;
    }

    pub fn undo(&mut self) {
        if let Some(d) = self.docs.get_mut(self.active) {
            if let Some(prev) = d.undo.pop() {
                d.redo.push(d.content.text());
                Self::restore(d, prev);
            }
        }
    }

    pub fn redo(&mut self) {
        if let Some(d) = self.docs.get_mut(self.active) {
            if let Some(next) = d.redo.pop() {
                d.undo.push(d.content.text());
                Self::restore(d, next);
            }
        }
    }

    // ------------------------------------------------------------------ ediciones de líneas
    // (⌘/ ⌘L ⌘⇧K ⌥↑ ⌥↓ ⌥⇧↑ ⌥⇧↓ ⌘] ⌘[ como en VS Code). Rehacen el texto entero: se
    // deshacen de una vez con ⌘Z.

    /// Las líneas del archivo activo, las de la selección (o la del cursor) y el cursor.
    fn lines_and_span(&self) -> Option<(Vec<String>, usize, usize, Cursor)> {
        let d = self.doc()?;
        let c = d.content.cursor();
        let lines: Vec<String> = d.content.lines().map(|l| l.text.into_owned()).collect();
        let a = c.position.line;
        let mut b = c.selection.map_or(a, |s| s.line);
        let (mut lo, hi) = (a.min(b), a.max(b));
        // Una selección que acaba al principio de una línea no la incluye.
        let end = if a > b { c.position } else { c.selection.unwrap_or(c.position) };
        if hi > lo && end.column == 0 && end.line == hi {
            b = hi - 1;
        } else {
            b = hi;
        }
        lo = lo.min(b);
        Some((lines, lo, b, c))
    }

    fn replace_lines(&mut self, lines: Vec<String>, cursor: Cursor) {
        let Some(d) = self.docs.get_mut(self.active) else { return };
        d.undo.push(d.content.text());
        if d.undo.len() > UNDO_LIMIT {
            d.undo.remove(0);
        }
        d.redo.clear();
        d.content = Content::with_text(&lines.join("\n"));
        d.extra.clear();
        place(&mut d.content, cursor);
        d.rev += 1;
        d.dirty = d.content.text() != d.saved;
        d.last_edit = None;
    }

    /// Cursor que abarca las líneas `lo..=hi` enteras.
    fn whole_lines(lines: &[String], lo: usize, hi: usize) -> Cursor {
        let end = lines.get(hi).map_or(0, String::len);
        Cursor { position: Position { line: hi, column: end }, selection: Some(Position { line: lo, column: 0 }) }
    }

    /// El comentario de línea del lenguaje.
    pub fn comment_prefix(syntax: &str) -> &'static str {
        match syntax {
            "py" | "pyi" | "sh" | "bash" | "zsh" | "rb" | "toml" | "yaml" | "yml" | "make" | "dockerfile" | "r" | "pl" | "conf" | "ini" | "nix" | "ex" | "exs" | "fish" => "#",
            "lua" | "sql" | "hs" | "elm" => "--",
            "lisp" | "el" | "clj" | "scm" => ";",
            "tex" | "erl" => "%",
            "vim" => "\"",
            _ => "//",
        }
    }

    /// ⌘/: comenta o descomenta las líneas.
    pub fn toggle_comment(&mut self) {
        let Some(d) = self.doc() else { return };
        let prefix = Self::comment_prefix(&d.syntax());
        let Some((mut lines, lo, hi, c)) = self.lines_and_span() else { return };
        let span = lo..=hi.min(lines.len().saturating_sub(1));
        let filled: Vec<usize> = span.clone().filter(|&i| !lines[i].trim().is_empty()).collect();
        if filled.is_empty() {
            return;
        }
        let commented = filled.iter().all(|&i| lines[i].trim_start().starts_with(prefix));
        let indent = filled.iter().map(|&i| lines[i].len() - lines[i].trim_start().len()).min().unwrap_or(0);
        for &i in &filled {
            let l = &lines[i];
            lines[i] = if commented {
                let at = l.find(prefix).unwrap_or(0);
                let rest = &l[at + prefix.len()..];
                format!("{}{}", &l[..at], rest.strip_prefix(' ').unwrap_or(rest))
            } else {
                format!("{}{prefix} {}", &l[..indent], &l[indent..])
            };
        }
        let fix = |p: Position| Position { line: p.line, column: p.column.min(lines.get(p.line).map_or(0, String::len)) };
        let cursor = Cursor { position: fix(c.position), selection: c.selection.map(fix) };
        self.replace_lines(lines, cursor);
    }

    /// ⌘] / ⌘[: sangría de las líneas (cuatro espacios, o tabuladores si el archivo los usa).
    pub fn indent(&mut self, more: bool) {
        let Some((mut lines, lo, hi, c)) = self.lines_and_span() else { return };
        let unit = if lines.iter().any(|l| l.starts_with('\t')) { "\t" } else { "    " };
        for l in lines.iter_mut().take(hi + 1).skip(lo) {
            if more {
                if !l.is_empty() {
                    l.insert_str(0, unit);
                }
            } else if let Some(rest) = l.strip_prefix('\t') {
                *l = rest.to_string();
            } else {
                let n = l.len() - l.trim_start_matches(' ').len();
                l.drain(..n.min(4));
            }
        }
        let _ = c;
        let cursor = Self::whole_lines(&lines, lo, hi);
        self.replace_lines(lines, cursor);
    }

    /// ⌘⇧K: borra las líneas.
    pub fn delete_lines(&mut self) {
        let Some((mut lines, lo, hi, _)) = self.lines_and_span() else { return };
        let hi = hi.min(lines.len().saturating_sub(1));
        lines.drain(lo..=hi);
        if lines.is_empty() {
            lines.push(String::new());
        }
        let line = lo.min(lines.len() - 1);
        self.replace_lines(lines, Cursor { position: Position { line, column: 0 }, selection: None });
    }

    /// ⌥↑ / ⌥↓: mueve las líneas.
    pub fn move_lines(&mut self, up: bool) {
        let Some((mut lines, lo, hi, c)) = self.lines_and_span() else { return };
        if (up && lo == 0) || (!up && hi + 1 >= lines.len()) {
            return;
        }
        let shift = |p: Position| Position { line: if up { p.line - 1 } else { p.line + 1 }, column: p.column };
        if up {
            let l = lines.remove(lo - 1);
            lines.insert(hi, l);
        } else {
            let l = lines.remove(hi + 1);
            lines.insert(lo, l);
        }
        let cursor = Cursor { position: shift(c.position), selection: c.selection.map(shift) };
        self.replace_lines(lines, cursor);
    }

    /// ⌥⇧↑ / ⌥⇧↓: duplica las líneas; el cursor va a la copia.
    pub fn duplicate_lines(&mut self, down: bool) {
        let Some((mut lines, lo, hi, c)) = self.lines_and_span() else { return };
        let copy: Vec<String> = lines[lo..=hi].to_vec();
        let n = copy.len();
        for (k, l) in copy.into_iter().enumerate() {
            lines.insert(hi + 1 + k, l);
        }
        let shift = |p: Position| Position { line: if down { p.line + n } else { p.line }, column: p.column };
        let cursor = Cursor { position: shift(c.position), selection: c.selection.map(shift) };
        self.replace_lines(lines, cursor);
    }

    /// ⌘L: selecciona la línea; otra vez, la siguiente también.
    pub fn select_line(&mut self) {
        let Some(d) = self.docs.get_mut(self.active) else { return };
        let c = d.content.cursor();
        let count = d.content.line_count();
        let (lo, hi) = match c.selection {
            // Ya hay líneas enteras seleccionadas: una más.
            Some(s) if s.column == 0 && s.line < c.position.line && c.position.column == 0 => (s.line, c.position.line),
            _ => (c.position.line.min(c.selection.map_or(usize::MAX, |s| s.line)), c.position.line.max(c.selection.map_or(0, |s| s.line))),
        };
        let hi = hi + 1;
        let position = if hi < count { Position { line: hi, column: 0 } } else { Position { line: count - 1, column: d.content.line(count - 1).map_or(0, |l| l.text.len()) } };
        place(&mut d.content, Cursor { position, selection: Some(Position { line: lo, column: 0 }) });
    }

    /// ⌥⌘F: reemplaza todas las apariciones (texto literal, sin distinguir mayúsculas, como
    /// en la 0.6). Devuelve cuántas; se deshace con un solo ⌘Z.
    pub fn replace_all(&mut self, find: &str, with: &str) -> usize {
        self.replace_from(find, with, 0, usize::MAX)
    }

    /// Reemplaza `count` apariciones empezando en el byte `from` y dando la vuelta al final.
    /// Devuelve cuántas; se deshace con un solo ⌘Z.
    pub fn replace_from(&mut self, find: &str, with: &str, from: usize, count: usize) -> usize {
        let Some(d) = self.doc() else { return 0 };
        let text = d.content.text();
        let cursor = d.content.cursor();
        let spans = matches(&text, find);
        let first = spans.iter().position(|s| s.0 >= from).unwrap_or(spans.len());
        let mut chosen: Vec<(usize, usize)> = spans[first..].iter().chain(&spans[..first]).take(count).copied().collect();
        chosen.sort();
        let mut out = String::with_capacity(text.len());
        let mut i = 0;
        for (a, b) in &chosen {
            out.push_str(&text[i..*a]);
            out.push_str(with);
            i = *b;
        }
        out.push_str(&text[i..]);
        if !chosen.is_empty() {
            let lines: Vec<String> = out.split('\n').map(String::from).collect();
            self.replace_lines(lines, Cursor { position: cursor.position, selection: None });
        }
        chosen.len()
    }

    /// Cuántas veces aparece `find` en el archivo activo.
    pub fn count_matches(&self, find: &str) -> usize {
        self.doc().map_or(0, |d| matches(&d.content.text(), find).len())
    }

    /// Dónde empieza y acaba la selección (o el cursor), en bytes.
    pub fn selection_span(&self) -> Option<(usize, usize)> {
        let d = self.doc()?;
        let text = d.content.text();
        let c = d.content.cursor();
        let a = offset(&text, c.position);
        let b = c.selection.map_or(a, |s| offset(&text, s));
        Some((a.min(b), a.max(b)))
    }

    /// Una a una: selecciona la primera aparición desde el byte `from` (dando la vuelta).
    pub fn select_match(&mut self, find: &str, from: usize) -> bool {
        self.single_cursor();
        let Some(d) = self.docs.get_mut(self.active) else { return false };
        let text = d.content.text();
        let spans = matches(&text, find);
        let Some(&(a, b)) = spans.iter().find(|s| s.0 >= from).or(spans.first()) else { return false };
        place(&mut d.content, Cursor { position: position(&text, b), selection: Some(position(&text, a)) });
        true
    }

    /// Una a una: si lo seleccionado es una aparición, la reemplaza. Devuelve dónde seguir.
    pub fn replace_selected(&mut self, find: &str, with: &str) -> Option<usize> {
        let (a, b) = self.selection_span()?;
        let text = self.doc()?.content.text();
        if !matches(&text, find).contains(&(a, b)) {
            return None;
        }
        self.perform(Action::Edit(Edit::Paste(std::sync::Arc::new(with.to_string()))));
        Some(a + with.len())
    }

    /// Cambia el texto de un archivo abierto (formato, cambio de nombre…), deshacible.
    pub fn set_text_of(&mut self, path: &Path, text: &str) -> bool {
        let Some(i) = self.docs.iter().position(|d| d.path == path) else { return false };
        let active = self.active;
        self.active = i;
        let cursor = self.docs[i].content.cursor();
        self.replace_lines(text.split('\n').map(String::from).collect(), Cursor { position: cursor.position, selection: None });
        self.active = active;
        true
    }

    /// ⌘I: cambia la palabra que se está escribiendo por la sugerencia.
    pub fn complete(&mut self, insert: &str) {
        let Some(d) = self.docs.get_mut(self.active) else { return };
        let c = d.content.cursor();
        let line = d.content.line(c.position.line).map(|l| l.text.into_owned()).unwrap_or_default();
        let col = c.position.column.min(line.len());
        let prefix = line[..col].chars().rev().take_while(|ch| ch.is_alphanumeric() || *ch == '_').count();
        place(&mut d.content, Cursor { position: c.position, selection: None });
        for _ in 0..prefix {
            d.content.perform(Action::Edit(Edit::Backspace));
        }
        self.perform(Action::Edit(Edit::Paste(std::sync::Arc::new(insert.to_string()))));
    }

    /// La línea del cursor con su salto (⌘C y ⌘X sin selección, como VS Code).
    pub fn current_line(&self) -> Option<String> {
        let d = self.doc()?;
        let l = d.content.cursor().position.line;
        d.content.line(l).map(|t| format!("{}\n", t.text))
    }

    /// Divide el editor (o cambia la orientación si ya lo está).
    pub fn split(&mut self, vertical: bool) {
        if let Some(s) = self.split.as_mut() {
            s.vertical = vertical;
            return;
        }
        let Some(d) = self.doc() else { return };
        self.split = Some(Split { path: d.path.clone(), content: copy_of(&d.content), rev: d.rev, vertical, active_first: true, id: iced::widget::Id::unique() });
    }

    /// La otra mitad pasa a ser la activa (clic en ella).
    pub fn focus_split(&mut self) {
        let a = self.active;
        let Some(s) = self.split.as_mut() else { return };
        let Some(b) = self.docs.iter().position(|d| d.path == s.path) else {
            self.split = None;
            return;
        };
        let passive = std::mem::replace(&mut s.content, Content::new());
        let shown = if a == b {
            std::mem::replace(&mut self.docs[a].content, passive)
        } else {
            let hidden = copy_of(&self.docs[a].content);
            self.docs[b].content = passive;
            std::mem::replace(&mut self.docs[a].content, hidden)
        };
        s.content = shown;
        s.path = self.docs[a].path.clone();
        s.rev = self.docs[a].rev;
        s.active_first = !s.active_first;
        for i in [a, b] {
            self.docs[i].extra.clear();
            // Lo escrito en cada mitad se deshace por separado.
            self.docs[i].last_edit = None;
        }
        self.active = b;
    }

    /// Rehace la otra mitad si su archivo cambió; la quita si se cerró.
    pub fn sync_split(&mut self) {
        let Some(s) = self.split.as_mut() else { return };
        match self.docs.iter().find(|d| d.path == s.path) {
            None => self.split = None,
            Some(d) if d.rev != s.rev => {
                let cursor = s.content.cursor();
                s.content = Content::with_text(&d.content.text());
                place(&mut s.content, cursor);
                s.rev = d.rev;
            }
            Some(_) => {}
        }
    }

    /// Lo seleccionado, con varios cursores una selección por línea (como VS Code).
    pub fn selected_text(&self) -> Option<String> {
        let d = self.doc()?;
        let text = d.content.text();
        let mut spans: Vec<(usize, usize)> = std::iter::once(d.content.cursor()).chain(d.extra.iter().copied()).map(|c| span(&text, &c)).filter(|(s, e)| s < e).collect();
        spans.sort();
        spans.dedup();
        (!spans.is_empty()).then(|| spans.iter().map(|&(s, e)| &text[s..e]).collect::<Vec<_>>().join("\n"))
    }

    /// ⌘X: corta lo seleccionado (en todos los cursores) o, sin selección, la línea.
    pub fn cut(&mut self) -> Option<String> {
        match self.selected_text() {
            Some(t) => {
                self.perform(Action::Edit(Edit::Delete));
                Some(t)
            }
            None => {
                let l = self.current_line();
                self.delete_lines();
                l
            }
        }
    }

    /// Autoguardado: guarda los archivos con cambios que llevan un rato sin tocarse (los
    /// nuevos sin guardar nunca, no: necesitan que se les dé nombre). Devuelve los guardados.
    pub fn autosave(&mut self, idle: Duration) -> Vec<Result<PathBuf, String>> {
        let mut out = Vec::new();
        for i in 0..self.docs.len() {
            let d = &self.docs[i];
            if d.dirty && d.saved != "\u{0}" && d.last_edit.is_none_or(|t| t.elapsed() >= idle) {
                out.push(self.save_at(i).map(|_| self.docs[i].path.clone()));
            }
        }
        out
    }

    /// Guarda el archivo activo (temporal + `rename`).
    pub fn save(&mut self) -> Result<String, String> {
        self.save_at(self.active)
    }

    fn save_at(&mut self, i: usize) -> Result<String, String> {
        let Some(d) = self.docs.get_mut(i) else { return Err("No hay ningún archivo abierto".into()) };
        let text = d.content.text();
        crate::config::write_atomic(&d.path, &text).map_err(|e| format!("No se pudo guardar {}: {e}", d.path.display()))?;
        d.saved = text;
        d.dirty = false;
        Ok(format!("Guardado {}", d.name()))
    }

    pub fn close(&mut self, i: usize) {
        if i < self.docs.len() {
            self.docs.remove(i);
            if self.active >= self.docs.len() {
                self.active = self.docs.len().saturating_sub(1);
            } else if self.active > i {
                self.active -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::text_editor::Motion;

    fn editor_con(text: &str, name: &str) -> (Editor, PathBuf) {
        let dir = std::env::temp_dir().join(format!("vkterm2-lineas-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, text).unwrap();
        let mut e = Editor::new();
        e.open(&p).unwrap();
        (e, dir)
    }

    fn text(e: &Editor) -> String {
        e.doc().unwrap().content.text()
    }

    fn at(e: &mut Editor, line: usize, column: usize, sel: Option<(usize, usize)>) {
        let d = e.docs.get_mut(e.active).unwrap();
        place(&mut d.content, Cursor { position: Position { line, column }, selection: sel.map(|(l, c)| Position { line: l, column: c }) });
    }

    #[test]
    fn comentar_sangrar_mover_duplicar_y_borrar_lineas() {
        let (mut e, dir) = editor_con("fn a() {\n    uno();\n    dos();\n}\n", "x.rs");
        at(&mut e, 1, 2, Some((2, 3)));
        e.toggle_comment();
        assert_eq!(text(&e), "fn a() {\n    // uno();\n    // dos();\n}\n");
        e.toggle_comment();
        assert_eq!(text(&e), "fn a() {\n    uno();\n    dos();\n}\n");
        e.undo();
        assert_eq!(text(&e), "fn a() {\n    // uno();\n    // dos();\n}\n", "se deshace de una vez");
        e.redo();
        at(&mut e, 2, 0, None);
        e.move_lines(true);
        assert_eq!(text(&e), "fn a() {\n    dos();\n    uno();\n}\n");
        assert_eq!(e.doc().unwrap().content.cursor().position.line, 1);
        e.duplicate_lines(true);
        assert_eq!(text(&e), "fn a() {\n    dos();\n    dos();\n    uno();\n}\n");
        assert_eq!(e.doc().unwrap().content.cursor().position.line, 2);
        e.delete_lines();
        assert_eq!(text(&e), "fn a() {\n    dos();\n    uno();\n}\n");
        at(&mut e, 1, 0, None);
        e.indent(false);
        assert_eq!(text(&e), "fn a() {\ndos();\n    uno();\n}\n");
        e.indent(true);
        assert_eq!(text(&e), "fn a() {\n    dos();\n    uno();\n}\n");
        at(&mut e, 0, 3, None);
        e.select_line();
        e.select_line();
        assert_eq!(e.doc().unwrap().content.selection().as_deref(), Some("fn a() {\n    dos();\n"));
        assert_eq!(e.current_line().as_deref(), Some("    uno();\n"));
        assert!(e.doc().unwrap().dirty);
        // Tras colocar el cursor, la primera flecha ya mueve.
        at(&mut e, 1, 4, None);
        e.perform(Action::Move(Motion::Right));
        assert_eq!(e.doc().unwrap().content.cursor().position, Position { line: 1, column: 5 });
        assert_eq!(e.doc().unwrap().content.cursor().selection, None);
        // Una línea o columna que no existe se queda al final (antes, cosmic-text se caía).
        at(&mut e, 99, 99, None);
        assert_eq!(e.doc().unwrap().content.cursor().position, Position { line: 4, column: 0 });
        at(&mut e, 1, 99, None);
        assert_eq!(e.doc().unwrap().content.cursor().position, Position { line: 1, column: 10 });
        let _ = std::fs::remove_dir_all(dir);
        assert_eq!(e.replace_all("UNO", "one"), 1);
        assert!(text(&e).contains("one();") && !text(&e).contains("uno"));
        assert_eq!(e.replace_all("zzz", "x"), 0);
        e.undo();
        assert!(text(&e).contains("uno();"), "un solo ⌘Z");
        let (mut p, dir) = editor_con("x = 1\n", "a.py");
        p.toggle_comment();
        assert_eq!(text(&p), "# x = 1\n");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn reemplazar_una_a_una() {
        let (mut e, dir) = editor_con("Uno dos uno\ntres UNO", "r.txt");
        assert_eq!(e.count_matches("uno"), 3);
        at(&mut e, 0, 5, None);
        assert!(e.select_match("uno", e.selection_span().unwrap().0));
        assert_eq!(e.doc().unwrap().content.selection().as_deref(), Some("uno"), "la primera desde el cursor");
        let next = e.replace_selected("uno", "1").unwrap();
        assert!(e.select_match("uno", next));
        assert_eq!(e.doc().unwrap().content.selection().as_deref(), Some("UNO"));
        // Saltar: la siguiente da la vuelta al principio.
        let (_, b) = e.selection_span().unwrap();
        assert!(e.select_match("uno", b));
        assert_eq!(e.selection_span(), Some((0, 3)));
        assert_eq!(e.replace_from("uno", "x", 0, 1), 1, "todas las que quedan: solo una");
        assert_eq!(e.doc().unwrap().content.text(), "x dos 1\ntres UNO");
        assert_eq!(e.replace_all("uno", "y"), 1);
        assert_eq!(e.doc().unwrap().content.text(), "x dos 1\ntres y");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn multicursor() {
        let (mut e, dir) = editor_con("let a = uno;\nlet b = uno + uno;\n", "m.rs");
        at(&mut e, 0, 9, None);
        e.add_next_occurrence();
        assert_eq!(e.doc().unwrap().content.selection().as_deref(), Some("uno"), "⌘D sin selección: la palabra");
        e.add_next_occurrence();
        e.add_next_occurrence();
        assert_eq!(e.doc().unwrap().extra.len(), 2);
        for c in "dos".chars() {
            e.perform(Action::Edit(Edit::Insert(c)));
        }
        assert_eq!(text(&e), "let a = dos;\nlet b = dos + dos;\n");
        e.perform(Action::Move(Motion::Left));
        e.perform(Action::Edit(Edit::Backspace));
        assert_eq!(text(&e), "let a = ds;\nlet b = ds + ds;\n");
        e.perform(Action::Edit(Edit::Insert('(')));
        assert_eq!(text(&e), "let a = d(s;\nlet b = d(s + d(s;\n");
        e.undo();
        assert!(e.doc().unwrap().extra.is_empty(), "deshacer vuelve a un cursor");
        // ⌘⇧L y pegar una línea en cada cursor.
        let (mut f, dir2) = editor_con("x, x, x\n", "n.rs");
        at(&mut f, 0, 0, None);
        f.select_all_occurrences();
        assert_eq!(f.doc().unwrap().extra.len(), 2);
        f.perform(Action::Edit(Edit::Paste(std::sync::Arc::new("1\n2\n3\n".into()))));
        assert_eq!(text(&f), "1, 2, 3\n");
        f.select_all_occurrences();
        assert_eq!(f.selected_text().as_deref(), Some("1"), "una sola aparición de «1»");
        f.perform(Action::Move(Motion::DocumentStart));
        f.perform(Action::Select(Motion::Right));
        f.single_cursor();
        at(&mut f, 0, 0, Some((0, 7)));
        assert_eq!(f.selected_text().as_deref(), Some("1, 2, 3"));
        assert_eq!(f.cut().as_deref(), Some("1, 2, 3"));
        assert_eq!(text(&f), "\n");
        f.docs[0].last_edit = None;
        let saved = f.autosave(Duration::from_secs(1));
        assert_eq!(saved.len(), 1);
        assert_eq!(std::fs::read_to_string(dir2.join("n.rs")).unwrap(), "\n");
        assert!(f.autosave(Duration::from_secs(1)).is_empty(), "ya no hay cambios");
        let (mut g, dir3) = editor_con("a b a\n", "o.rs");
        at(&mut g, 0, 0, Some((0, 1)));
        g.add_next_occurrence();
        assert_eq!(g.selected_text().as_deref(), Some("a\na"));
        let _ = std::fs::remove_dir_all(dir3);
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(dir2);
    }

    #[test]
    fn dividir() {
        let (mut e, dir) = editor_con("uno\ndos\n", "s.rs");
        e.split(false);
        at(&mut e, 1, 3, None);
        e.perform(Action::Edit(Edit::Insert('!')));
        e.sync_split();
        assert_eq!(e.split.as_ref().unwrap().content.text(), "uno\ndos!\n", "la otra mitad ve el cambio");
        assert_eq!(e.split.as_ref().unwrap().content.cursor().position.line, 0, "con su propio cursor");
        e.focus_split();
        assert_eq!(e.doc().unwrap().content.cursor().position.line, 0, "la activa es ahora la otra");
        e.perform(Action::Edit(Edit::Insert('>')));
        e.sync_split();
        assert_eq!(text(&e), ">uno\ndos!\n");
        assert_eq!(e.split.as_ref().unwrap().content.text(), ">uno\ndos!\n");
        assert_eq!(e.split.as_ref().unwrap().content.cursor().position, Position { line: 1, column: 4 });
        e.undo();
        e.sync_split();
        assert_eq!(e.split.as_ref().unwrap().content.text(), "uno\ndos!\n");
        // Otro archivo en la mitad activa; la otra sigue con el suyo.
        let p2 = dir.join("t.rs");
        std::fs::write(&p2, "tres\n").unwrap();
        e.open(&p2).unwrap();
        e.focus_split();
        assert!(e.doc().unwrap().path.ends_with("s.rs"));
        assert_eq!(text(&e), "uno\ndos!\n");
        assert!(e.split.as_ref().unwrap().path.ends_with("t.rs"));
        assert_eq!(e.split.as_ref().unwrap().content.text(), "tres\n");
        e.close(1);
        e.sync_split();
        assert!(e.split.is_none(), "cerrado su archivo, se quita");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn brackets_y_comillas() {
        let (mut e, dir) = editor_con("\n", "b.rs");
        at(&mut e, 0, 0, None);
        for c in "f(".chars() {
            e.perform(Action::Edit(Edit::Insert(c)));
        }
        assert_eq!(text(&e), "f()\n");
        e.perform(Action::Edit(Edit::Insert('"')));
        e.perform(Action::Edit(Edit::Insert('a')));
        e.perform(Action::Edit(Edit::Insert('"')));
        e.perform(Action::Edit(Edit::Insert(')')));
        assert_eq!(text(&e), "f(\"a\")\n", "el cierre que ya está se salta");
        e.perform(Action::Edit(Edit::Insert(' ')));
        e.perform(Action::Edit(Edit::Insert('[')));
        e.perform(Action::Edit(Edit::Backspace));
        assert_eq!(text(&e), "f(\"a\") \n", "⌫ entre la pareja borra las dos");
        e.perform(Action::Edit(Edit::Insert('x')));
        e.perform(Action::Edit(Edit::Insert('\'')));
        assert_eq!(text(&e), "f(\"a\") x'\n", "apóstrofo tras una letra");
        at(&mut e, 0, 8, Some((0, 7)));
        e.perform(Action::Edit(Edit::Insert('[')));
        assert_eq!(text(&e), "f(\"a\") [x]'\n", "con selección, la envuelve");
        // Enter: sangría y bloque.
        let (mut e2, dir2) = editor_con("    fn a() {}\n", "c.rs");
        at(&mut e2, 0, 12, None);
        e2.perform(Action::Edit(Edit::Enter));
        e2.perform(Action::Edit(Edit::Insert('x')));
        assert_eq!(text(&e2), "    fn a() {\n        x\n    }\n");
        e2.perform(Action::Edit(Edit::Enter));
        assert_eq!(text(&e2), "    fn a() {\n        x\n        \n    }\n");
        let _ = std::fs::remove_dir_all(dir2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn abrir_editar_deshacer_y_guardar() {
        let dir = std::env::temp_dir().join(format!("vkterm2-editor-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.rs");
        std::fs::write(&p, "fn main() {}\n").unwrap();
        let mut e = Editor::new();
        e.open(&p).unwrap();
        e.open(&p).unwrap();
        assert_eq!(e.docs.len(), 1, "un archivo abierto dos veces es una sola pestaña");
        assert_eq!(e.doc().unwrap().syntax(), "rs");
        e.perform(Action::Move(Motion::DocumentEnd));
        e.perform(Action::Edit(Edit::Insert('x')));
        assert!(e.doc().unwrap().dirty);
        e.undo();
        assert!(!e.doc().unwrap().dirty, "deshacer vuelve a lo guardado");
        e.redo();
        assert!(e.doc().unwrap().dirty);
        e.save().unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "fn main() {}\nx");
        assert!(!e.doc().unwrap().dirty);
        std::fs::write(dir.join("bin"), [0xff, 0xfe, 0x00]).unwrap();
        assert!(e.open(&dir.join("bin")).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
