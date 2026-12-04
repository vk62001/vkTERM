//! Buscar en los archivos del proyecto (⌘⇧F) con ripgrep; sin él, con `grep -rIn`.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub path: PathBuf,
    /// Línea (desde 1).
    pub line: usize,
    pub text: String,
}

fn program_exists(p: &str) -> bool {
    ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].iter().any(|d| Path::new(d).join(p).exists())
}

pub fn search(root: &Path, query: &str, limit: usize) -> Vec<Hit> {
    if query.trim().len() < 2 {
        return Vec::new();
    }
    let mut cmd = if program_exists("rg") {
        let rg = ["/opt/homebrew/bin/rg", "/usr/local/bin/rg", "/usr/bin/rg"].into_iter().find(|p| Path::new(p).exists()).unwrap_or("rg");
        let mut c = Command::new(rg);
        c.args(["--line-number", "--no-heading", "--color", "never", "--smart-case", "--fixed-strings", "--max-columns", "300", "--max-count", "20", "--"]).arg(query).arg(".");
        c
    } else {
        let mut c = Command::new("grep");
        c.args(["-rIn", "--exclude-dir=.git", "--exclude-dir=node_modules", "--exclude-dir=target", "-F", "-i", "--"]).arg(query).arg(".");
        c
    };
    cmd.current_dir(root).stdout(Stdio::piped()).stderr(Stdio::null()).stdin(Stdio::null());
    let Ok(mut child) = cmd.spawn() else { return Vec::new() };
    let mut hits = Vec::new();
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            // «ruta:línea:texto»
            let mut parts = line.splitn(3, ':');
            let (Some(p), Some(n), Some(t)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let Ok(n) = n.parse() else { continue };
            hits.push(Hit { path: root.join(p.trim_start_matches("./")), line: n, text: t.trim().chars().take(160).collect() });
            if hits.len() >= limit {
                break;
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    hits
}

/// Los archivos de la carpeta que contienen `query` tal cual (distinguiendo mayúsculas).
pub fn files_with(root: &Path, query: &str) -> Vec<PathBuf> {
    if query.is_empty() {
        return Vec::new();
    }
    let mut cmd = if program_exists("rg") {
        let rg = ["/opt/homebrew/bin/rg", "/usr/local/bin/rg", "/usr/bin/rg"].into_iter().find(|p| Path::new(p).exists()).unwrap_or("rg");
        let mut c = Command::new(rg);
        c.args(["--files-with-matches", "--color", "never", "--case-sensitive", "--fixed-strings", "--"]).arg(query).arg(".");
        c
    } else {
        let mut c = Command::new("grep");
        c.args(["-rlI", "--exclude-dir=.git", "--exclude-dir=node_modules", "--exclude-dir=target", "-F", "--"]).arg(query).arg(".");
        c
    };
    cmd.current_dir(root).stderr(Stdio::null()).stdin(Stdio::null());
    let Ok(out) = cmd.output() else { return Vec::new() };
    let mut files: Vec<PathBuf> = String::from_utf8_lossy(&out.stdout).lines().map(|l| root.join(l.trim_start_matches("./"))).collect();
    files.sort();
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encuentra_lineas() {
        let dir = std::env::temp_dir().join(format!("vkterm2-search-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.rs"), "uno\nfn buscame() {}\ntres\n").unwrap();
        let hits = search(&dir, "buscame", 10);
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].line, 2);
        assert!(hits[0].path.ends_with("src/a.rs"));
        assert!(search(&dir, "x", 10).is_empty(), "consulta demasiado corta");
        assert_eq!(files_with(&dir, "buscame"), vec![dir.join("src/a.rs")]);
        assert!(files_with(&dir, "BUSCAME").is_empty(), "distingue mayúsculas");
        let _ = std::fs::remove_dir_all(dir);
    }
}
