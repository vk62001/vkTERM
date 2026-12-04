//! Selector flotante con búsqueda difusa: paleta de órdenes (⌘⇧P), abrir archivo (⌘P),
//! carpetas recientes (⌘O), temas (⌘K ⌘T), fuentes (⌘K ⌘L) y atajos (⌘K ⌘S).

use std::path::{Path, PathBuf};

use vkterm_model::Command;

use crate::fuzzy;

#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Run(Command),
    Theme(String),
    Font(String),
    OpenFolder(PathBuf),
    OpenFile(PathBuf),
    /// Archivo y línea (desde 1).
    OpenAt(PathBuf, usize),
    /// Rama con la que comparar en el control de código fuente.
    Compare(String),
    /// Una sugerencia del servidor de lenguaje: el texto que se inserta.
    Insert(String),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub label: String,
    pub detail: String,
    pub pick: Pick,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Commands,
    Files,
    Recent,
    Themes,
    Fonts,
    Shortcuts,
    /// Buscar en los archivos: los resultados se recalculan con cada letra.
    Search,
    /// Ramas para comparar.
    Branches,
    /// Del servidor de lenguaje: referencias, símbolos y sugerencias.
    References,
    Symbols,
    Completions,
}

impl Kind {
    pub fn placeholder(self) -> &'static str {
        match self {
            Kind::Commands => "Escribe una orden…",
            Kind::Files => "Busca un archivo por su nombre…",
            Kind::Recent => "Abre una carpeta reciente como IDE…",
            Kind::Themes => "Elige un tema de color (↑↓ para verlo)…",
            Kind::Fonts => "Elige una fuente…",
            Kind::Shortcuts => "Busca un atajo…",
            Kind::Search => "Busca texto en los archivos de la carpeta (⌘⇧H para reemplazarlo)…",
            Kind::Branches => "Elige la rama con la que comparar…",
            Kind::References => "Referencias (Enter para ir)…",
            Kind::Symbols => "Ir a un símbolo del archivo…",
            Kind::Completions => "Sugerencias (Enter para insertar)…",
        }
    }
}

pub struct Palette {
    pub kind: Kind,
    pub query: String,
    pub items: Vec<Item>,
    /// Índices de `items` que coinciden, de mejor a peor, con las posiciones resaltadas.
    pub shown: Vec<(usize, Vec<usize>)>,
    pub selected: usize,
    pub input: iced::widget::Id,
    /// Tema que había al abrir el selector de temas (se vuelve a él si se cancela).
    pub revert_theme: Option<String>,
    /// La fuente de antes, para volver a ella con Esc (la lista la va probando).
    pub revert_font: Option<String>,
}

impl Palette {
    pub fn new(kind: Kind, items: Vec<Item>) -> Palette {
        let mut p = Palette { kind, query: String::new(), items, shown: Vec::new(), selected: 0, input: iced::widget::Id::unique(), revert_theme: None, revert_font: None };
        p.filter();
        p
    }

    pub fn filter(&mut self) {
        if self.kind == Kind::Search {
            self.shown = (0..self.items.len()).map(|i| (i, Vec::new())).collect();
            self.selected = 0;
            return;
        }
        let labels: Vec<String> = self.items.iter().map(|i| if i.detail.is_empty() || self.kind != Kind::Files { i.label.clone() } else { i.detail.clone() }).collect();
        self.shown = fuzzy::rank(&self.query, &labels).into_iter().take(200).map(|(i, m)| (i, m.indices)).collect();
        self.selected = 0;
    }

    pub fn set_query(&mut self, q: String) {
        self.query = q;
        self.filter();
    }

    pub fn move_by(&mut self, d: i32) {
        let n = self.shown.len() as i32;
        if n > 0 {
            self.selected = (self.selected as i32 + d).rem_euclid(n) as usize;
        }
    }

    pub fn current(&self) -> Option<&Item> {
        self.shown.get(self.selected).map(|(i, _)| &self.items[*i])
    }
}

/// Archivos de un proyecto para ⌘P: sin `.git` ni carpetas de dependencias o compilados.
pub fn project_files(root: &Path, limit: usize) -> Vec<PathBuf> {
    const SKIP: &[&str] = &[".git", "node_modules", "target", ".venv", "venv", "__pycache__", "dist", "build", ".next", ".cache", ".DS_Store"];
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut entries: Vec<_> = rd.filter_map(|e| e.ok()).collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = e.file_name();
            if SKIP.iter().any(|s| name == *s) {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                stack.push(e.path());
            } else if ft.is_file() {
                out.push(e.path());
                if out.len() >= limit {
                    return out;
                }
            }
        }
    }
    out.sort();
    out
}

/// Fuentes monoespaciadas conocidas que están instaladas.
pub fn installed_monospace_fonts() -> Vec<String> {
    // Las familias que de verdad conoce cosmic-text (las que resuelve Font::with_name): antes
    // se adivinaban por el nombre del archivo y una que no coincidía caía en otra sin avisar.
    // La marca «monoespaciada» de las fuentes no es fiable (Monaco no la lleva y alguna de
    // mapa de bits sí): entra la familia si la propia fuente tiene «i» y «M» y miden lo mismo.
    let mut fs = iced::advanced::graphics::text::font_system().write().unwrap_or_else(|e| e.into_inner());
    let db = fs.raw().db();
    let mut v: Vec<String> = db
        .faces()
        .filter(|f| f.style == ttf_style_normal() && !f.families.is_empty())
        .filter(|f| {
            db.with_face_data(f.id, |data, index| {
                let face = ttf_parser::Face::parse(data, index).ok()?;
                let adv = |c: char| face.glyph_index(c).and_then(|g| face.glyph_hor_advance(g));
                Some(matches!((adv('i'), adv('M'), adv('0')), (Some(i), Some(m), Some(z)) if i == m && m == z && m > 0))
            })
            .flatten()
            .unwrap_or(false)
        })
        .map(|f| f.families[0].0.clone())
        .filter(|n| !n.starts_with('.') && !n.is_empty())
        .collect();
    v.sort_by_key(|n| n.to_lowercase());
    v.dedup();
    v
}

fn ttf_style_normal() -> iced::advanced::graphics::text::cosmic_text::fontdb::Style {
    iced::advanced::graphics::text::cosmic_text::fontdb::Style::Normal
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuentes_monoespaciadas_reales() {
        let fonts = installed_monospace_fonts();
        eprintln!("{} fuentes: {fonts:?}", fonts.len());
        assert!(fonts.iter().any(|f| f == "Menlo"), "{fonts:?}");
        // Cada familia de la lista cambia de verdad la medida de la celda respecto a otra.
        let w = |f: &str| crate::term_view::measure_cell(crate::leak_font(f), 13.0).0;
        for f in &fonts {
            eprintln!("{f}: {:.3}", w(f));
        }
        assert_ne!(w("Menlo"), w("Courier New"), "Courier New y Menlo no miden igual");
    }

    #[test]
    fn filtra_y_mueve_la_seleccion() {
        let items = ["Nueva pestaña", "Cerrar pestaña", "Tema de color…"].iter().map(|l| Item { label: l.to_string(), detail: String::new(), pick: Pick::Run(Command::NewTab) }).collect();
        let mut p = Palette::new(Kind::Commands, items);
        assert_eq!(p.shown.len(), 3);
        p.set_query("tema".into());
        assert_eq!(p.current().unwrap().label, "Tema de color…");
        p.set_query("pest".into());
        assert_eq!(p.shown.len(), 2);
        p.move_by(1);
        p.move_by(1);
        assert_eq!(p.selected, 0, "da la vuelta");
        assert!(installed_monospace_fonts().contains(&"Menlo".to_string()));
    }
}
