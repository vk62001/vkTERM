//! Editor nativo mínimo del IDE (etapa 1 de §6.8 de la auditoría): abrir, editar y
//! guardar archivos, pestañas, cambios sin guardar, deshacer y resaltado de sintaxis.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use iced::widget::text_editor::{Action, Content, Edit};

/// Tamaño máximo que se abre (los archivos grandes se abren mejor en un terminal).
const MAX_BYTES: u64 = 8 * 1024 * 1024;
const UNDO_LIMIT: usize = 200;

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

pub struct Editor {
    pub docs: Vec<Doc>,
    pub active: usize,
    pub id: iced::widget::Id,
}

impl Editor {
    pub fn new() -> Editor {
        Editor { docs: Vec::new(), active: 0, id: iced::widget::Id::unique() }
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
        self.docs.push(Doc { path: path.to_path_buf(), content: Content::with_text(&text), dirty: false, saved: text, undo: Vec::new(), redo: Vec::new(), last_edit: None, rev: 0 });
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
        self.docs.push(Doc { path, content: Content::new(), dirty: true, saved: String::from("\u{0}"), undo: Vec::new(), redo: Vec::new(), last_edit: None, rev: 0 });
        self.active = self.docs.len() - 1;
    }

    pub fn perform(&mut self, action: Action) {
        let Some(d) = self.docs.get_mut(self.active) else { return };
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
            d.content.perform(action);
            d.rev += 1;
            d.dirty = d.content.text() != d.saved;
        } else {
            d.last_edit = None;
            d.content.perform(action);
        }
    }

    fn restore(d: &mut Doc, text: String) {
        let cursor = d.content.cursor();
        d.content = Content::with_text(&text);
        d.content.move_to(cursor);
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

    /// Guarda el archivo activo (temporal + `rename`).
    pub fn save(&mut self) -> Result<String, String> {
        let Some(d) = self.docs.get_mut(self.active) else { return Err("No hay ningún archivo abierto".into()) };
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
