//! Pruebas con guion (`VKTERM2_SCRIPT=archivo`): teclas, texto, órdenes y capturas de la
//! propia ventana. Todo lo que hace es **sintético**: comprueba la app de punta a punta,
//! pero no sustituye a la prueba con el teclado físico.
//!
//! ```text
//! # comentario
//! wait 500            espera en milisegundos
//! key cmd+d           una tecla con modificadores (cmd, shift, alt, ctrl)
//! type echo hola      texto al panel con el foco (o a la paleta si está abierta)
//! run split-right     una orden por su nombre (ver `command`)
//! open /ruta          abre una carpeta como IDE en la pestaña actual
//! file /ruta          abre un archivo en el editor del IDE
//! theme dark-plus     cambia el tema
//! shot captura.png    guarda la imagen de la ventana
//! quit                sale
//! menu-quit           elige «Salir» en el menú de la app (como ⌘Q)
//! link FILA COL       ⌘clic en esa celda del panel con el foco
//! erclick X Y         clic derecho en el editor, en ese punto de la ventana
//! sclick X Y          clic en la otra mitad del editor dividido (punto dentro de su texto)
//! ```

use std::path::PathBuf;

use vkterm_model::{Command, Dir};
use vkterm_term::key::{Code, KeyEvent, Mods};

#[derive(Clone, Debug)]
pub enum Step {
    Wait(u64),
    Key(KeyEvent),
    Type(String),
    Run(Command),
    Open(PathBuf),
    File(PathBuf),
    Theme(String),
    Shot(String),
    /// Menú contextual de una entrada del explorador y elegir una de sus opciones.
    ExplorerMenu(PathBuf),
    MenuPick(usize),
    /// Clic derecho en el editor en ese punto de la ventana.
    EditorMenu(f32, f32),
    SplitClick(f32, f32),
    /// ⌘clic en una celda (fila, columna) del terminal con el foco.
    Link(u16, u16),
    Quit,
    MenuQuit,
}

pub struct Script {
    pub steps: Vec<Step>,
    pub next: usize,
    pub at: std::time::Instant,
}

pub fn command(name: &str) -> Option<Command> {
    Some(match name {
        "new-tab" => Command::NewTab,
        "close-tab" => Command::CloseTab,
        "next-tab" => Command::NextTab,
        "prev-tab" => Command::PrevTab,
        "split-right" => Command::SplitRight,
        "split-down" => Command::SplitDown,
        "close" => Command::Close,
        "focus-next" => Command::FocusNext,
        "focus-left" => Command::FocusDir(Dir::Left),
        "focus-right" => Command::FocusDir(Dir::Right),
        "focus-up" => Command::FocusDir(Dir::Up),
        "focus-down" => Command::FocusDir(Dir::Down),
        "palette" => Command::CommandPalette,
        "quick-open" => Command::QuickOpen,
        "recent" => Command::OpenRecent,
        "themes" => Command::PickTheme,
        "fonts" => Command::PickFont,
        "shortcuts" => Command::ShowShortcuts,
        "toggle-explorer" => Command::ToggleExplorer,
        "toggle-shell" => Command::ToggleShell,
        "toggle-agents" => Command::ToggleAgents,
        "close-folder" => Command::CloseFolder,
        "save" => Command::Save,
        "new-file" => Command::NewFile,
        "copy" => Command::Copy,
        "paste" => Command::Paste,
        "select-all" => Command::SelectAll,
        "autosave" => Command::ToggleAutosave,
        "replace-files" => Command::ReplaceInFiles,
        "editor-split" => Command::EditorSplitRight,
        "editor-split-down" => Command::EditorSplitDown,
        "font-bigger" => Command::FontBigger,
        "font-smaller" => Command::FontSmaller,
        "scroll-up" => Command::ScrollPageUp,
        "scroll-bottom" => Command::ScrollBottom,
        "start" => Command::StartProgram,
        "new-window" => Command::NewWindow,
        "scm" => Command::GitChanges,
        "explorer" => Command::ShowExplorer,
        "git-commit" => Command::GitCommit,
        "git-stage-all" => Command::GitStageAll,
        "definition" => Command::GoToDefinition,
        "hover" => Command::ShowHover,
        "next-problem" => Command::NextProblem,
        "quit" => Command::Quit,
        z if z.starts_with("zone-") => Command::FocusZone(z[5..].parse().ok()?),
        _ => return None,
    })
}

/// «cmd+shift+d», «enter», «alt+2»…
pub fn key(spec: &str) -> Option<KeyEvent> {
    let mut mods = Mods::NONE;
    let parts: Vec<&str> = spec.split('+').collect();
    let (last, ms) = parts.split_last()?;
    for m in ms {
        mods = mods
            | match *m {
                "cmd" => Mods::SUPER,
                "shift" => Mods::SHIFT,
                "alt" | "opt" => Mods::ALT,
                "ctrl" => Mods::CTRL,
                _ => return None,
            };
    }
    let named = match *last {
        "enter" => Some(Code::Enter),
        "esc" => Some(Code::Escape),
        "tab" => Some(Code::Tab),
        "space" => Some(Code::Space),
        "backspace" => Some(Code::Backspace),
        "up" => Some(Code::ArrowUp),
        "down" => Some(Code::ArrowDown),
        "left" => Some(Code::ArrowLeft),
        "right" => Some(Code::ArrowRight),
        "home" => Some(Code::Home),
        "end" => Some(Code::End),
        "pageup" => Some(Code::PageUp),
        "pagedown" => Some(Code::PageDown),
        f if f.len() > 1 && f.starts_with('f') => f[1..].parse().ok().filter(|n| (1..=35).contains(n)).map(Code::F),
        _ => None,
    };
    if let Some(code) = named {
        let mut ev = KeyEvent::named(code, mods);
        if code == Code::Space {
            ev = KeyEvent::us(code, mods);
        }
        return Some(ev);
    }
    let mut chars = last.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let code = match c {
        'a'..='z' => Code::Key(c),
        '0'..='9' => Code::Digit(c as u8 - b'0'),
        '-' => Code::Minus,
        '=' => Code::Equal,
        '[' => Code::BracketLeft,
        ']' => Code::BracketRight,
        '.' => Code::Period,
        ',' => Code::Comma,
        '/' => Code::Slash,
        _ => return None,
    };
    Some(KeyEvent::us(code, mods))
}

pub fn parse(text: &str) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (verb, arg) = line.split_once(' ').map(|(v, a)| (v, a.trim())).unwrap_or((line, ""));
        let err = || format!("línea {}: «{line}» no se entiende", n + 1);
        steps.push(match verb {
            "wait" => Step::Wait(arg.parse().map_err(|_| err())?),
            "key" => Step::Key(key(arg).ok_or_else(err)?),
            "type" => Step::Type(arg.replace("\\n", "\n")),
            "run" => Step::Run(command(arg).ok_or_else(err)?),
            "open" => Step::Open(PathBuf::from(arg)),
            "file" => Step::File(PathBuf::from(arg)),
            "theme" => Step::Theme(arg.to_string()),
            "shot" => Step::Shot(arg.to_string()),
            "rclick" => Step::ExplorerMenu(PathBuf::from(arg)),
            "menu" => Step::MenuPick(arg.parse().map_err(|_| err())?),
            "sclick" => {
                let mut it = arg.split_whitespace().map(str::parse::<f32>);
                match (it.next(), it.next()) {
                    (Some(Ok(x)), Some(Ok(y))) => Step::SplitClick(x, y),
                    _ => return Err(err()),
                }
            }
            "erclick" => {
                let mut it = arg.split_whitespace().map(str::parse::<f32>);
                match (it.next(), it.next()) {
                    (Some(Ok(x)), Some(Ok(y))) => Step::EditorMenu(x, y),
                    _ => return Err(err()),
                }
            }
            "link" => {
                let mut it = arg.split_whitespace().map(|n| n.parse::<u16>());
                match (it.next(), it.next()) {
                    (Some(Ok(r)), Some(Ok(c))) => Step::Link(r, c),
                    _ => return Err(err()),
                }
            }
            "quit" => Step::Quit,
            "menu-quit" => Step::MenuQuit,
            _ => return Err(err()),
        });
    }
    Ok(steps)
}

/// Guarda una captura RGBA como PNG.
pub fn save_png(path: &str, rgba: &[u8], width: u32, height: u32) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(rgba).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guion_basico() {
        let s = parse("# hola\nwait 100\nkey cmd+shift+d\ntype ls\\n\nrun zone-3\nshot a.png\nquit").unwrap();
        assert_eq!(s.len(), 6);
        assert!(matches!(&s[1], Step::Key(k) if k.mods == Mods::SUPER | Mods::SHIFT && k.code == Code::Key('d')));
        assert!(matches!(&s[2], Step::Type(t) if t == "ls\n"));
        assert!(matches!(&s[3], Step::Run(Command::FocusZone(3))));
        assert!(parse("vuela alto").is_err());
    }
}
