//! ⌘clic en el terminal: enlaces OSC 8 (los pone el programa) y, si no hay, la URL o la
//! ruta que se ve escrita bajo el puntero (`src/main.rs:12:5`, `~/notas.md`, `https://…`).
//! Las URL se abren con el navegador; los archivos, en el editor del IDE si la pestaña es
//! un IDE y si no con su aplicación (como Ghostty en vkTERM 0.6).

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Url(String),
    /// Ruta absoluta y línea (desde 1).
    Path(PathBuf, Option<usize>),
}

/// Lo que corta una palabra al buscar el enlace bajo el puntero.
fn is_delim(c: char) -> bool {
    c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '<' | '>' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '│')
}

/// La palabra de `line` que contiene el carácter número `col`, sin la puntuación final.
pub fn token_at(line: &[char], col: usize) -> Option<String> {
    if col >= line.len() || is_delim(line[col]) {
        return None;
    }
    let start = (0..col).rev().find(|&i| is_delim(line[i])).map_or(0, |i| i + 1);
    let end = (col..line.len()).find(|&i| is_delim(line[i])).unwrap_or(line.len());
    let t: String = line[start..end].iter().collect();
    let t = t.trim_end_matches(['.', ',', ';', '!', '?']).trim_end_matches(':');
    (!t.is_empty()).then(|| t.to_string())
}

/// Una URL o una ruta que existe (relativa a `cwd`), con su `:línea[:columna]`.
pub fn classify(token: &str, cwd: Option<&Path>) -> Option<Link> {
    let lower = token.to_ascii_lowercase();
    if let Some(rest) = token.strip_prefix("file://") {
        return classify(&crate::lsp::path_of(&format!("file://{rest}"))?.to_string_lossy(), cwd);
    }
    if ["http://", "https://", "ftp://", "mailto:"].iter().any(|p| lower.starts_with(p)) {
        return Some(Link::Url(token.to_string()));
    }
    if lower.starts_with("www.") && token.contains('.') {
        return Some(Link::Url(format!("https://{token}")));
    }
    // ruta:línea:columna o ruta:línea
    let mut path = token;
    let mut line = None;
    let mut parts = token.rsplitn(3, ':').collect::<Vec<_>>();
    parts.reverse();
    if parts.len() >= 2 && parts[1].chars().all(|c| c.is_ascii_digit()) && !parts[1].is_empty() {
        let numeric_tail = parts.len() == 2 || parts[2].chars().all(|c| c.is_ascii_digit());
        if numeric_tail {
            path = parts[0];
            line = parts[1].parse().ok();
        }
    }
    let expanded = match path.strip_prefix("~/") {
        Some(rest) => PathBuf::from(std::env::var_os("HOME")?).join(rest),
        None if path == "~" => PathBuf::from(std::env::var_os("HOME")?),
        None => PathBuf::from(path),
    };
    let abs = if expanded.is_absolute() { expanded } else { cwd?.join(expanded) };
    abs.exists().then(|| Link::Path(abs.canonicalize().unwrap_or(abs), line))
}

/// Abre un enlace fuera de vkTERM (navegador, Finder o la aplicación del archivo).
pub fn open_outside(target: &str) {
    let _ = std::process::Command::new("/usr/bin/open").arg(target).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn palabra_bajo_el_puntero() {
        let l = chars("error en (src/main.rs:12:5). Ver https://ejemplo.com/a?b=1.");
        assert_eq!(token_at(&l, 12).as_deref(), Some("src/main.rs:12:5"));
        assert_eq!(token_at(&l, 40).as_deref(), Some("https://ejemplo.com/a?b=1"));
        assert_eq!(token_at(&l, 5), None, "espacio");
    }

    #[test]
    fn urls_y_rutas() {
        let dir = std::env::temp_dir().join(format!("vkterm2-links-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        let dir = dir.canonicalize().unwrap();
        assert_eq!(classify("https://a.b/c", None), Some(Link::Url("https://a.b/c".into())));
        assert_eq!(classify("www.rust-lang.org", None), Some(Link::Url("https://www.rust-lang.org".into())));
        assert_eq!(classify("src/main.rs:12:5", Some(&dir)), Some(Link::Path(dir.join("src/main.rs"), Some(12))));
        assert_eq!(classify("src/main.rs:3", Some(&dir)), Some(Link::Path(dir.join("src/main.rs"), Some(3))));
        assert_eq!(classify("src", Some(&dir)), Some(Link::Path(dir.join("src"), None)));
        assert_eq!(classify(&format!("file://{}/src/main.rs", dir.display()), None), Some(Link::Path(dir.join("src/main.rs"), None)));
        assert_eq!(classify("no-existe.rs", Some(&dir)), None);
        assert_eq!(classify("12:30", Some(&dir)), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
