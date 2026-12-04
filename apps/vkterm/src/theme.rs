//! Los 24 temas de VS Code (importados de vkTERM 0.6 con `scripts/import-themes.py`).

use std::collections::HashMap;
use std::sync::OnceLock;

use iced::Color;
use serde::Deserialize;
use vkterm_term::palette::Colors;
use vkterm_term::screen::Rgb;

#[derive(Deserialize)]
struct ThemeFile {
    default: String,
    themes: Vec<ThemeDef>,
}

#[derive(Deserialize, Clone)]
pub struct ThemeDef {
    pub id: String,
    pub name: String,
    pub kind: String,
    #[serde(default = "yes")]
    pub dim: bool,
    background: String,
    foreground: String,
    inactive_bg: Option<String>,
    cursor: String,
    selection: Option<String>,
    palette: Vec<String>,
    ui: HashMap<String, String>,
    pub syntax: HashMap<String, String>,
}

fn yes() -> bool {
    true
}

fn file() -> &'static ThemeFile {
    static F: OnceLock<ThemeFile> = OnceLock::new();
    F.get_or_init(|| serde_json::from_str(include_str!("../assets/themes.json")).expect("themes.json"))
}

pub fn all() -> &'static [ThemeDef] {
    &file().themes
}

pub fn default_id() -> &'static str {
    &file().default
}

pub fn hex(s: &str) -> Option<Rgb> {
    let s = s.trim().trim_start_matches('#');
    if s.len() < 6 {
        return None;
    }
    let v = |i: usize| u8::from_str_radix(s.get(i..i + 2)?, 16).ok();
    Some(Rgb(v(0)?, v(2)?, v(4)?))
}

pub fn c(rgb: Rgb) -> Color {
    Color::from_rgb8(rgb.0, rgb.1, rgb.2)
}

/// Colores de la interfaz (los nombres son los de vkTERM 0.6).
#[derive(Clone, Copy, Debug)]
pub struct Ui {
    pub bg: Color,
    pub fg: Color,
    pub sidebar_bg: Color,
    pub sidebar_fg: Color,
    pub tabs_bg: Color,
    pub tab_bg: Color,
    pub tab_fg: Color,
    pub tab_active_bg: Color,
    pub tab_active_fg: Color,
    pub status_bg: Color,
    pub status_fg: Color,
    pub status_item_bg: Color,
    pub status_item_fg: Color,
    pub border: Color,
    pub focus: Color,
    pub highlight: Color,
    pub selection_bg: Color,
    pub selection_fg: Color,
    pub quick_bg: Color,
    pub quick_fg: Color,
    pub quick_selection_bg: Color,
    pub quick_selection_fg: Color,
    pub description: Color,
    pub keycap_bg: Color,
    pub keycap_fg: Color,
    pub warning: Color,
    pub error: Color,
    pub success: Color,
    pub git_modified: Color,
    pub git_added: Color,
    pub git_deleted: Color,
    pub git_untracked: Color,
    pub git_ignored: Color,
    pub git_conflicting: Color,
    pub editor_bg: Color,
    pub editor_fg: Color,
    pub inactive_bg: Color,
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub dark: bool,
    /// Atenuar los paneles sin foco.
    pub dim: bool,
    pub term: Colors,
    pub selection: Rgb,
    pub ui: Ui,
    pub syntax: HashMap<String, String>,
}

impl Theme {
    pub fn load(id: &str) -> Theme {
        let def = all().iter().find(|t| t.id == id).or_else(|| all().iter().find(|t| t.id == default_id())).unwrap_or(&all()[0]);
        Theme::from_def(def)
    }

    fn from_def(d: &ThemeDef) -> Theme {
        let fg = hex(&d.foreground).unwrap_or(Rgb(0xd4, 0xd4, 0xd4));
        let bg = hex(&d.background).unwrap_or(Rgb(0x1e, 0x1e, 0x1e));
        let mut ansi = Colors::default().ansi;
        for (i, p) in d.palette.iter().enumerate().take(16) {
            if let Some(v) = hex(p) {
                ansi[i] = v;
            }
        }
        let term = Colors { fg, bg, cursor: hex(&d.cursor).unwrap_or(fg), ansi };
        let ui_color = |k: &str, fallback: Rgb| c(d.ui.get(k).and_then(|v| hex(v)).unwrap_or(fallback));
        let mix = |a: Rgb, b: Rgb, t: f32| {
            let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
            Rgb(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
        };
        let selection = d.selection.as_deref().and_then(hex).unwrap_or(mix(bg, fg, 0.25));
        let ui = Ui {
            bg: c(bg),
            fg: c(fg),
            sidebar_bg: ui_color("sidebar_bg", bg),
            sidebar_fg: ui_color("sidebar_fg", fg),
            tabs_bg: ui_color("tabs_bg", mix(bg, Rgb(0, 0, 0), 0.2)),
            tab_bg: ui_color("tab_bg", bg),
            tab_fg: ui_color("tab_fg", mix(fg, bg, 0.4)),
            tab_active_bg: ui_color("tab_active_bg", bg),
            tab_active_fg: ui_color("tab_active_fg", fg),
            status_bg: ui_color("status_bg", bg),
            status_fg: ui_color("status_fg", fg),
            status_item_bg: ui_color("status_item_bg", Rgb(0x00, 0x7a, 0xcc)),
            status_item_fg: ui_color("status_item_fg", Rgb(0xff, 0xff, 0xff)),
            border: ui_color("border", mix(bg, fg, 0.2)),
            focus: ui_color("focus", Rgb(0x00, 0x7a, 0xcc)),
            highlight: ui_color("highlight", Rgb(0x00, 0x7a, 0xcc)),
            selection_bg: ui_color("selection_bg", selection),
            selection_fg: ui_color("selection_fg", fg),
            quick_bg: ui_color("quick_bg", bg),
            quick_fg: ui_color("quick_fg", fg),
            quick_selection_bg: ui_color("quick_selection_bg", selection),
            quick_selection_fg: ui_color("quick_selection_fg", fg),
            description: ui_color("description", mix(fg, bg, 0.35)),
            keycap_bg: ui_color("keycap_bg", mix(bg, fg, 0.15)),
            keycap_fg: ui_color("keycap_fg", fg),
            warning: ui_color("warning", Rgb(0xcc, 0xa7, 0x00)),
            error: ui_color("error", Rgb(0xf1, 0x4c, 0x4c)),
            success: ui_color("success", Rgb(0x89, 0xd1, 0x85)),
            git_modified: ui_color("git_modified", Rgb(0xe2, 0xc0, 0x8d)),
            git_added: ui_color("git_added", Rgb(0x81, 0xb8, 0x8b)),
            git_deleted: ui_color("git_deleted", Rgb(0xc7, 0x4e, 0x39)),
            git_untracked: ui_color("git_untracked", Rgb(0x73, 0xc9, 0x91)),
            git_ignored: ui_color("git_ignored", Rgb(0x8c, 0x8c, 0x8c)),
            git_conflicting: ui_color("git_conflicting", Rgb(0xe4, 0x67, 0x6b)),
            editor_bg: ui_color("editor_bg", bg),
            editor_fg: ui_color("editor_fg", fg),
            inactive_bg: c(d.inactive_bg.as_deref().and_then(hex).unwrap_or(mix(bg, Rgb(0, 0, 0), 0.25))),
        };
        Theme { id: d.id.clone(), name: d.name.clone(), dark: d.kind.contains("dark"), dim: d.dim, term, selection, ui, syntax: d.syntax.clone() }
    }

    /// El tema de iced para sus propios widgets (campos de texto, editor, barras).
    pub fn iced(&self) -> iced::Theme {
        iced::Theme::custom(
            self.name.clone(),
            iced::theme::Palette {
                background: self.ui.bg,
                text: self.ui.fg,
                primary: self.ui.focus,
                success: self.ui.success,
                warning: self.ui.warning,
                danger: self.ui.error,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_24_temas_se_cargan() {
        assert_eq!(all().len(), 24);
        for d in all() {
            let t = Theme::load(&d.id);
            assert_eq!(t.id, d.id);
            assert_eq!(d.palette.len(), 16, "{}", d.id);
        }
        assert_eq!(Theme::load("no-existe").id, default_id());
        let dp = Theme::load("dark-plus");
        assert_eq!(dp.syntax.get("constant.string").map(String::as_str), Some("#ce9178"));
    }
}
