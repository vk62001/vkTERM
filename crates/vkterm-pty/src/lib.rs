//! PTY y procesos de un panel.
//!
//! - Unix: `openpt` + un hijo que hace `setsid()` y toma el esclavo como terminal de
//!   control, así que el panel es una **sesión** propia (SID = pid del hijo). Todo lo que
//!   cuelga de él se puede enumerar y terminar por SID.
//! - Windows: ConPTY, con el proceso metido en un **Job Object** desde su creación
//!   (`PROC_THREAD_ATTRIBUTE_JOB_LIST`) y `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
//!
//! Solo se envían señales a procesos de la sesión (o del Job) que este crate creó.

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::{Pty, PtyReader, PtyWriter, process_alive, session_processes};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{Pty, PtyReader, PtyWriter};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PtySize {
    pub cols: u16,
    pub rows: u16,
    pub px_width: u16,
    pub px_height: u16,
}

impl PtySize {
    pub fn cells(cols: u16, rows: u16) -> PtySize {
        PtySize { cols, rows, px_width: 0, px_height: 0 }
    }
}

/// Variables que nunca pasan del entorno de la app al de un panel: son de otras
/// herramientas (y de vkTERM 0.6) y harían que el hijo se creyera dentro de ellas.
pub const SCRUBBED_ENV_PREFIXES: &[&str] = &["ZELLIJ", "VKTERM", "GHOSTTY", "TERM_PROGRAM", "TERMINFO", "ITERM", "WEZTERM", "KITTY", "ALACRITTY", "TMUX", "STY"];

#[derive(Clone, Debug)]
pub struct SpawnOptions {
    pub program: OsString,
    pub args: Vec<OsString>,
    pub cwd: Option<PathBuf>,
    /// Variables añadidas o sustituidas tras limpiar el entorno heredado.
    pub env: Vec<(OsString, OsString)>,
    pub size: PtySize,
}

impl SpawnOptions {
    pub fn new(program: impl Into<OsString>) -> Self {
        SpawnOptions { program: program.into(), args: Vec::new(), cwd: None, env: Vec::new(), size: PtySize::cells(80, 24) }
    }

    pub fn arg(mut self, a: impl Into<OsString>) -> Self {
        self.args.push(a.into());
        self
    }

    pub fn env(mut self, k: impl Into<OsString>, v: impl Into<OsString>) -> Self {
        self.env.push((k.into(), v.into()));
        self
    }

    pub fn size(mut self, size: PtySize) -> Self {
        self.size = size;
        self
    }

    pub fn cwd(mut self, dir: impl Into<PathBuf>) -> Self {
        self.cwd = Some(dir.into());
        self
    }

    /// El entorno final: el heredado sin las variables de otras herramientas, con
    /// `TERM`, `COLORTERM` y `TERM_PROGRAM` propios, y después lo pedido.
    pub fn final_env(&self) -> Vec<(OsString, OsString)> {
        let mut env: Vec<(OsString, OsString)> = std::env::vars_os()
            .filter(|(k, _)| {
                let k = k.to_string_lossy();
                !SCRUBBED_ENV_PREFIXES.iter().any(|p| k.starts_with(p)) && k != "TERM" && k != "COLORTERM"
            })
            .collect();
        env.push(("TERM".into(), "xterm-256color".into()));
        env.push(("COLORTERM".into(), "truecolor".into()));
        env.push(("TERM_PROGRAM".into(), "vkterm-poc".into()));
        for (k, v) in &self.env {
            env.retain(|(ek, _)| ek != k);
            env.push((k.clone(), v.clone()));
        }
        env
    }
}

/// Lo que pasó al cerrar un panel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TerminateReport {
    /// Procesos de la sesión (o del Job) cuando empezó el cierre.
    pub initial: Vec<u32>,
    /// Los que hubo que matar con SIGKILL (o TerminateJobObject) tras la espera.
    pub killed: Vec<u32>,
    /// Los que seguían vivos al final (debería estar vacío).
    pub survivors: Vec<u32>,
    pub elapsed: Duration,
}
