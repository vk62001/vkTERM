//! Operaciones de archivos del explorador, limitadas a la carpeta del proyecto: nada de
//! `..` ni nombres con `/`, y la carpeta de destino tiene que estar dentro de la raíz.
//! Borrar es mover a la Papelera (la del volumen si el proyecto está en otro disco).

use std::path::{Path, PathBuf};

fn check_name(name: &str) -> Result<&str, String> {
    let n = name.trim();
    if n.is_empty() || n == "." || n == ".." || n.contains('/') || n.contains('\0') {
        return Err(format!("«{name}» no es un nombre válido"));
    }
    Ok(n)
}

fn inside(root: &Path, p: &Path) -> Result<(), String> {
    let r = root.canonicalize().map_err(|e| e.to_string())?;
    let c = p.canonicalize().map_err(|e| e.to_string())?;
    if c.starts_with(&r) { Ok(()) } else { Err(format!("{} está fuera del proyecto", p.display())) }
}

pub fn create_file(root: &Path, dir: &Path, name: &str) -> Result<PathBuf, String> {
    inside(root, dir)?;
    let p = dir.join(check_name(name)?);
    std::fs::OpenOptions::new().write(true).create_new(true).open(&p).map_err(|e| format!("No se pudo crear {}: {e}", p.display()))?;
    Ok(p)
}

pub fn create_dir(root: &Path, dir: &Path, name: &str) -> Result<PathBuf, String> {
    inside(root, dir)?;
    let p = dir.join(check_name(name)?);
    std::fs::create_dir(&p).map_err(|e| format!("No se pudo crear {}: {e}", p.display()))?;
    Ok(p)
}

pub fn rename(root: &Path, path: &Path, name: &str) -> Result<PathBuf, String> {
    inside(root, path)?;
    let to = path.with_file_name(check_name(name)?);
    if to.exists() {
        return Err(format!("Ya existe {}", to.display()));
    }
    std::fs::rename(path, &to).map_err(|e| format!("No se pudo renombrar: {e}"))?;
    Ok(to)
}

/// La Papelera que corresponde a `path`: la del usuario si está en el mismo disco que la
/// carpeta personal; si no, `.Trashes/<uid>` en la raíz de su volumen.
fn trash_dir(path: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let dev = std::fs::symlink_metadata(path).ok()?.dev();
    if std::fs::metadata(&home).ok()?.dev() == dev {
        return Some(home.join(".Trash"));
    }
    let mut root = path.to_path_buf();
    while let Some(parent) = root.parent() {
        if std::fs::metadata(parent).ok()?.dev() != dev {
            break;
        }
        root = parent.to_path_buf();
    }
    let uid = unsafe { libc_getuid() };
    Some(root.join(".Trashes").join(uid.to_string()))
}

unsafe extern "C" {
    #[link_name = "getuid"]
    fn libc_getuid() -> u32;
}

pub fn trash(root: &Path, path: &Path) -> Result<PathBuf, String> {
    inside(root, path)?;
    if path.canonicalize().ok() == root.canonicalize().ok() {
        return Err("No se mueve a la Papelera la carpeta del proyecto".into());
    }
    let dir = trash_dir(path).ok_or("No encuentro la Papelera")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("No se puede usar la Papelera ({}): {e}", dir.display()))?;
    let name = path.file_name().ok_or("Ruta sin nombre")?.to_string_lossy().into_owned();
    let mut to = dir.join(&name);
    let mut n = 2;
    while to.exists() {
        to = dir.join(format!("{name} {n}"));
        n += 1;
    }
    std::fs::rename(path, &to).map_err(|e| format!("No se pudo mover a la Papelera: {e}"))?;
    Ok(to)
}

/// Muestra el archivo en el Finder.
pub fn reveal(path: &Path) {
    let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crear_renombrar_y_papelera_dentro_del_proyecto() {
        let base = std::env::temp_dir().join(format!("vkterm2-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let root = base.canonicalize().unwrap();
        let f = create_file(&root, &root, "a.txt").unwrap();
        assert!(create_file(&root, &root, "a.txt").is_err(), "no sobrescribe");
        assert!(create_file(&root, &root, "../fuera.txt").is_err());
        assert!(create_file(&root, &root.join(".."), "fuera.txt").is_err(), "fuera del proyecto");
        let d = create_dir(&root, &root, "src").unwrap();
        let g = rename(&root, &f, "b.txt").unwrap();
        assert!(g.exists() && !f.exists());
        assert!(trash(&root, &root).is_err());
        let t = trash(&root, &d).unwrap();
        assert!(t.exists() && !d.exists());
        let _ = std::fs::remove_dir_all(&t);
        let _ = std::fs::remove_dir_all(&base);
    }
}
