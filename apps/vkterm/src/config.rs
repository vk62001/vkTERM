//! Ajustes (TOML) y estado (JSON) en las carpetas de la plataforma, nunca en el proyecto.
//! Se escriben de forma atómica: archivo temporal + `rename`. Si un archivo está dañado,
//! se usan los valores por defecto y se conserva una copia `.bak`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub fn dirs() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from("io.github", "vk62001", "vkTERM2")
}

/// `VKTERM2_HOME` aísla los ajustes, el estado y el socket (pruebas con guion).
fn home_override() -> Option<PathBuf> {
    std::env::var_os("VKTERM2_HOME").map(PathBuf::from)
}

pub fn config_dir() -> PathBuf {
    if let Some(h) = home_override() {
        return h.join("config");
    }
    dirs().map(|d| d.config_dir().to_path_buf()).unwrap_or_else(|| std::env::temp_dir().join("vkTERM2"))
}

pub fn data_dir() -> PathBuf {
    if let Some(h) = home_override() {
        return h.join("data");
    }
    dirs().map(|d| d.data_dir().to_path_buf()).unwrap_or_else(|| std::env::temp_dir().join("vkTERM2"))
}

/// El socket de la CLI (`vkterm2 .`): solo del usuario (0600).
pub fn socket_path() -> PathBuf {
    if let Ok(p) = std::env::var("VKTERM2_SOCKET_PATH") {
        return PathBuf::from(p);
    }
    let p = data_dir().join("vkterm2.sock");
    // La ruta de un socket Unix no puede pasar de 104 bytes en macOS.
    if p.as_os_str().len() < 100 {
        return p;
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(&p, &mut h);
    std::env::temp_dir().join(format!("vkterm2-{:x}.sock", std::hash::Hasher::finish(&h)))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub font_family: String,
    pub font_size: f32,
    pub scrollback_lines: usize,
    /// Dejar que los programas copien al portapapeles (OSC 52, p. ej. desde ssh o tmux).
    /// Leerlo no se permite nunca.
    pub clipboard_write: bool,
    /// Guardar solo los archivos poco después de dejar de escribir.
    pub autosave: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { theme: crate::theme::default_id().to_string(), font_family: "Menlo".into(), font_size: 13.0, scrollback_lines: 10_000, clipboard_write: true, autosave: false }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct State {
    /// Carpetas abiertas como IDE, la más reciente primero.
    pub recent: Vec<PathBuf>,
    /// Lo que se recuerda de cada carpeta (no los procesos ni las conversaciones).
    pub folders: std::collections::BTreeMap<PathBuf, FolderMemory>,
    /// Las pestañas abiertas, para reabrirlas al volver a abrir la app.
    pub session: Session,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Session {
    pub tabs: Vec<SavedTab>,
    pub active: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedTab {
    /// Los terminales de la pestaña; en una del IDE, los que había antes de abrir la carpeta.
    pub layout: vkterm_model::Shape,
    /// El panel con el foco, en el orden de los paneles.
    #[serde(default)]
    pub focus: usize,
    /// La carpeta, si la pestaña es un IDE.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
    /// La zona del IDE con el foco (1–5).
    #[serde(default)]
    pub zone: u8,
    /// La ventana (en el orden en que aparecen; 0 la primera).
    #[serde(default)]
    pub window: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct FolderMemory {
    pub files: Vec<PathBuf>,
    pub active: usize,
    pub expanded: Vec<PathBuf>,
    /// Explorador, Shell y agentes visibles.
    pub show: [bool; 3],
    pub ratios: [f32; 4],
    /// La rama con la que compara el control de código fuente (si no, la principal).
    pub compare: Option<String>,
}

impl Default for FolderMemory {
    fn default() -> FolderMemory {
        FolderMemory { files: Vec::new(), active: 0, expanded: Vec::new(), show: [true; 3], ratios: [0.2, 0.68, 0.7, 0.5], compare: None }
    }
}

impl State {
    pub fn touch_recent(&mut self, folder: &Path) {
        self.recent.retain(|p| p != folder);
        self.recent.insert(0, folder.to_path_buf());
        self.recent.truncate(30);
    }
}

fn read_or_default<T: Default>(path: &Path, parse: impl Fn(&str) -> Option<T>) -> T {
    match std::fs::read_to_string(path) {
        Ok(s) => match parse(&s) {
            Some(v) => v,
            None => {
                let _ = std::fs::copy(path, path.with_extension("bak"));
                T::default()
            }
        },
        Err(_) => T::default(),
    }
}

pub fn write_atomic(path: &Path, contents: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(contents.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(tmp, path)
}

impl Settings {
    pub fn path() -> PathBuf {
        config_dir().join("settings.toml")
    }

    pub fn load() -> Settings {
        let mut s: Settings = read_or_default(&Self::path(), |t| toml::from_str(t).ok());
        s.font_size = s.font_size.clamp(6.0, 48.0);
        s
    }

    pub fn save(&self) {
        if let Ok(t) = toml::to_string_pretty(self) {
            let _ = write_atomic(&Self::path(), &t);
        }
    }
}

impl State {
    pub fn path() -> PathBuf {
        data_dir().join("state.json")
    }

    pub fn load() -> State {
        read_or_default(&Self::path(), |t| serde_json::from_str(t).ok())
    }

    pub fn save(&self) {
        if let Ok(t) = serde_json::to_string_pretty(self) {
            let _ = write_atomic(&Self::path(), &t);
        }
    }

    /// Guarda solo si cambió desde `last` (lo último que se escribió así).
    pub fn save_if_changed(&self, last: &mut String) {
        if let Ok(t) = serde_json::to_string_pretty(self) {
            if t != *last && write_atomic(&Self::path(), &t).is_ok() {
                *last = t;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archivo_danado_usa_valores_por_defecto_y_guarda_copia() {
        let dir = std::env::temp_dir().join(format!("vkterm2-cfg-{}", std::process::id()));
        let p = dir.join("settings.toml");
        write_atomic(&p, "font_size = 'no es un número'").unwrap();
        let s: Settings = read_or_default(&p, |t| toml::from_str(t).ok());
        assert_eq!(s, Settings::default());
        assert!(p.with_extension("bak").exists());
        write_atomic(&p, "font_size = 15.0").unwrap();
        let s: Settings = read_or_default(&p, |t| toml::from_str(t).ok());
        assert_eq!(s.font_size, 15.0);
        assert_eq!(s.font_family, "Menlo");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sesion_ida_y_vuelta() {
        use vkterm_model::{Axis, Shape};
        let mut st = State::default();
        let layout = Shape::Split { axis: Axis::Row, ratio: 0.4, a: Box::new(Shape::Pane { cwd: Some("/a".into()) }), b: Box::new(Shape::Pane { cwd: None }) };
        st.session = Session { tabs: vec![SavedTab { layout, focus: 1, folder: Some("/p".into()), zone: 2, window: 0 }], active: 0 };
        let t = serde_json::to_string(&st).unwrap();
        assert_eq!(serde_json::from_str::<State>(&t).unwrap(), st);
        // Un estado de antes, sin sesión, sigue leyéndose.
        let old: State = serde_json::from_str(r#"{"recent":["/a"],"folders":{}}"#).unwrap();
        assert!(old.session.tabs.is_empty());
    }

    #[test]
    fn recientes_sin_repetir() {
        let mut st = State::default();
        st.touch_recent(Path::new("/a"));
        st.touch_recent(Path::new("/b"));
        st.touch_recent(Path::new("/a"));
        assert_eq!(st.recent, vec![PathBuf::from("/a"), PathBuf::from("/b")]);
    }
}
