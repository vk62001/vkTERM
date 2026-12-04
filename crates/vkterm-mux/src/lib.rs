//! Terminales vivos de vkTERM 2, sin interfaz.
//!
//! Cada terminal tiene un hilo lector (PTY → motor) y un hilo escritor (cola → PTY), así
//! que la interfaz nunca se bloquea escribiendo en un programa que no lee. El motor está
//! tras un `FairMutex` y se alimenta en trozos de 64 KiB, para que la interfaz pueda leer
//! la pantalla aunque haya salida masiva. Cerrar un terminal (escalada de señales con
//! espera) ocurre en otro hilo: la interfaz no espera.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use parking_lot::FairMutex;
use vkterm_pty::{Pty, PtySize, SpawnOptions};
use vkterm_term::mouse::MouseTracking;
use vkterm_term::palette::Colors;
use vkterm_term::screen::Screen;
use vkterm_term::{Modes, TerminalEngine};

pub type TermId = u64;

/// Qué lanzar en un terminal nuevo.
#[derive(Clone, Debug)]
pub struct TermSpec {
    /// Programa y argumentos; `None` es la shell del usuario como shell de acceso.
    pub command: Option<Vec<String>>,
    pub cwd: Option<PathBuf>,
    pub env: Vec<(String, String)>,
    pub cols: u16,
    pub rows: u16,
    pub colors: Colors,
    pub scrollback: usize,
}

impl Default for TermSpec {
    fn default() -> TermSpec {
        TermSpec { command: None, cwd: None, env: Vec::new(), cols: 80, rows: 24, colors: Colors::default(), scrollback: 10_000 }
    }
}

impl TermSpec {
    fn spawn_options(&self) -> SpawnOptions {
        let mut o = match &self.command {
            Some(cmd) if !cmd.is_empty() => {
                // Por la shell de acceso, para que el programa vea el PATH del usuario.
                let shell = user_shell();
                SpawnOptions::new(shell).arg("-l").arg("-c").arg(format!("exec {}", cmd.iter().map(|a| shell_quote(a)).collect::<Vec<_>>().join(" ")))
            }
            _ => SpawnOptions::new(user_shell()).arg("-l"),
        };
        let cwd = self.cwd.clone().filter(|d| d.is_dir()).or_else(|| std::env::var_os("HOME").map(PathBuf::from));
        if let Some(d) = cwd {
            o = o.cwd(d);
        }
        o = o.env("TERM_PROGRAM", "vkTERM").env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
        for (k, v) in &self.env {
            o = o.env(k, v);
        }
        o.size(PtySize::cells(self.cols.max(2), self.rows.max(1)))
    }
}

pub fn user_shell() -> String {
    std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/zsh".into())
}

/// Comillas simples de shell.
pub fn shell_quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:=@%+,".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

fn make_engine(cols: u16, rows: u16, scrollback: usize) -> Box<dyn TerminalEngine> {
    #[cfg(feature = "ghostty")]
    {
        Box::new(vkterm_engine_ghostty::GhosttyEngine::new(cols, rows, scrollback))
    }
    #[cfg(not(feature = "ghostty"))]
    {
        Box::new(vkterm_engine_alacritty::AlacrittyEngine::new(cols, rows, scrollback))
    }
}

pub struct Terminal {
    pub id: TermId,
    pty: Pty,
    tx: Sender<Vec<u8>>,
    engine: Arc<FairMutex<Box<dyn TerminalEngine>>>,
    dirty: Arc<AtomicBool>,
    exited: Arc<AtomicBool>,
    size: (u16, u16),
    cell_px: (u32, u32),
}

impl Terminal {
    fn spawn(id: TermId, spec: &TermSpec, waker: Arc<dyn Fn() + Send + Sync>) -> std::io::Result<Terminal> {
        let opts = spec.spawn_options();
        let (cols, rows) = (opts.size.cols, opts.size.rows);
        let pty = Pty::spawn(&opts)?;
        let mut eng = make_engine(cols, rows, spec.scrollback);
        eng.set_colors(&spec.colors);
        let engine = Arc::new(FairMutex::new(eng));
        let (tx, rx) = channel::<Vec<u8>>();
        let mut writer = pty.writer()?;
        thread::Builder::new().name(format!("pty-escritor-{id}")).spawn(move || {
            for chunk in rx {
                if writer.write_all(&chunk).is_err() {
                    break;
                }
            }
        })?;
        let dirty = Arc::new(AtomicBool::new(true));
        let exited = Arc::new(AtomicBool::new(false));
        let mut reader = pty.reader()?;
        let (e, d, x, t) = (engine.clone(), dirty.clone(), exited.clone(), tx.clone());
        // Diagnóstico: `VKTERM2_TRACE=carpeta` guarda lo que escribe el programa y lo que
        // el terminal le responde (puede contener lo que se escribe: solo para depurar).
        let mut trace = std::env::var_os("VKTERM2_TRACE").and_then(|dir| std::fs::File::create(PathBuf::from(dir).join(format!("term-{id}.trace"))).ok());
        thread::Builder::new().name(format!("pty-lector-{id}")).spawn(move || {
            let mut buf = vec![0u8; 64 * 1024];
            let mut responses = Vec::new();
            let start = std::time::Instant::now();
            loop {
                let n = match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                {
                    let mut eng = e.lock();
                    eng.feed(&buf[..n]);
                    eng.take_responses(&mut responses);
                }
                if let Some(f) = trace.as_mut() {
                    let ms = start.elapsed().as_millis();
                    let _ = writeln!(f, "{ms} salida {}", vkterm_term::conformance::show(&buf[..n]));
                    if !responses.is_empty() {
                        let _ = writeln!(f, "{ms} respuesta {}", vkterm_term::conformance::show(&responses));
                    }
                }
                if !responses.is_empty() {
                    let _ = t.send(std::mem::take(&mut responses));
                }
                if !d.swap(true, Ordering::AcqRel) {
                    waker();
                }
            }
            x.store(true, Ordering::Release);
            d.store(true, Ordering::Release);
            waker();
        })?;
        Ok(Terminal { id, pty, tx, engine, dirty, exited, size: (cols, rows), cell_px: (8, 16) })
    }

    pub fn write(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            let _ = self.tx.send(bytes);
        }
    }

    pub fn exited(&self) -> bool {
        self.exited.load(Ordering::Acquire)
    }

    /// Hay salida nueva sin dibujar.
    pub fn is_dirty(&self) -> bool {
        self.dirty.load(Ordering::Acquire)
    }

    /// Copia la pantalla visible y marca el terminal como dibujado.
    pub fn snapshot(&self, out: &mut Screen) {
        self.dirty.store(false, Ordering::Release);
        self.engine.lock().snapshot(out);
    }

    /// Acceso directo al motor (codificar teclas y ratón, historial, modos…).
    pub fn with_engine<R>(&self, f: impl FnOnce(&mut dyn TerminalEngine) -> R) -> R {
        let mut e = self.engine.lock();
        f(e.as_mut())
    }

    pub fn modes(&self) -> Modes {
        self.engine.lock().modes()
    }

    pub fn mouse_reporting(&self) -> bool {
        self.modes().mouse.tracking != MouseTracking::None
    }

    /// Marca el terminal para volver a dibujarlo (p. ej. tras desplazar el historial).
    pub fn touch(&self) {
        self.dirty.store(true, Ordering::Release);
    }

    pub fn size(&self) -> (u16, u16) {
        self.size
    }

    /// Ajusta el motor y el PTY a la rejilla visible.
    pub fn resize(&mut self, cols: u16, rows: u16, cell_w: u32, cell_h: u32) {
        if cols == 0 || rows == 0 || (self.size == (cols, rows) && self.cell_px == (cell_w, cell_h)) {
            return;
        }
        self.size = (cols, rows);
        self.cell_px = (cell_w, cell_h);
        self.engine.lock().resize(cols, rows, cell_w, cell_h);
        let px = |n: u16, c: u32| (n as u32 * c).min(u16::MAX as u32) as u16;
        let _ = self.pty.resize(PtySize { cols, rows, px_width: px(cols, cell_w), px_height: px(rows, cell_h) });
        self.touch();
    }

    pub fn set_colors(&self, colors: &Colors) {
        self.engine.lock().set_colors(colors);
        self.touch();
    }

    pub fn title(&self) -> Option<String> {
        self.engine.lock().title().filter(|t| !t.trim().is_empty())
    }

    pub fn pid(&self) -> u32 {
        self.pty.pid()
    }

    /// Hay un programa en primer plano distinto de la shell (p. ej. vim o un agente).
    pub fn has_foreground_program(&self) -> bool {
        self.pty.foreground_pgrp().is_some_and(|g| g != self.pty.pid())
    }

    /// Nombre del programa en primer plano (`vim`, `claude`…), si se puede saber.
    pub fn foreground_name(&self) -> Option<String> {
        process_name(self.pty.foreground_pgrp()?)
    }

    /// La carpeta actual: la que anunció la shell (OSC 7) o la del proceso en primer plano.
    pub fn cwd(&self) -> Option<PathBuf> {
        if let Some(p) = self.engine.lock().pwd() {
            let p = PathBuf::from(p);
            if p.is_dir() {
                return Some(p);
            }
        }
        self.pty.foreground_pgrp().and_then(process_cwd).or_else(|| process_cwd(self.pty.pid()))
    }
}

/// Todos los terminales de la app y el vigilante que los limpia si la app muere.
pub struct Mux {
    terms: HashMap<TermId, Terminal>,
    next: TermId,
    reaper: Option<vkterm_reaper::Reaper>,
    waker: Arc<dyn Fn() + Send + Sync>,
    closed_tx: Sender<u32>,
    closed_rx: Receiver<u32>,
}

impl Mux {
    pub fn new(reaper_exe: Option<&Path>, waker: Arc<dyn Fn() + Send + Sync>) -> Mux {
        let reaper = reaper_exe.and_then(|p| vkterm_reaper::Reaper::spawn(p, None).ok());
        let (closed_tx, closed_rx) = channel();
        Mux { terms: HashMap::new(), next: 1, reaper, waker, closed_tx, closed_rx }
    }

    pub fn spawn(&mut self, spec: &TermSpec) -> std::io::Result<TermId> {
        let id = self.next;
        self.next += 1;
        let t = Terminal::spawn(id, spec, self.waker.clone())?;
        if let Some(r) = self.reaper.as_mut() {
            let _ = r.watch(t.pty.session_id());
        }
        self.terms.insert(id, t);
        Ok(id)
    }

    pub fn get(&self, id: TermId) -> Option<&Terminal> {
        self.terms.get(&id)
    }

    pub fn get_mut(&mut self, id: TermId) -> Option<&mut Terminal> {
        self.terms.get_mut(&id)
    }

    pub fn ids(&self) -> impl Iterator<Item = TermId> + '_ {
        self.terms.keys().copied()
    }

    /// Terminales cuyo programa terminó.
    pub fn exited(&self) -> Vec<TermId> {
        self.terms.values().filter(|t| t.exited()).map(|t| t.id).collect()
    }

    /// Cierra un terminal: escalada de señales en otro hilo.
    pub fn close(&mut self, id: TermId) {
        self.collect_closed();
        let Some(mut t) = self.terms.remove(&id) else { return };
        let tx = self.closed_tx.clone();
        let _ = thread::Builder::new().name(format!("cierre-{id}")).spawn(move || {
            let sid = t.pty.session_id();
            t.pty.terminate(Duration::from_secs(2));
            let _ = tx.send(sid);
        });
    }

    /// Las sesiones que ya terminaron dejan de vigilarse.
    fn collect_closed(&mut self) {
        while let Ok(sid) = self.closed_rx.try_recv() {
            if let Some(r) = self.reaper.as_mut() {
                let _ = r.forget(sid);
            }
        }
    }

    /// Cierre de la app: todos los terminales a la vez y después el vigilante.
    pub fn shutdown(mut self) {
        let handles: Vec<_> = self
            .terms
            .drain()
            .map(|(_, mut t)| {
                thread::spawn(move || {
                    let sid = t.pty.session_id();
                    t.pty.terminate(Duration::from_secs(2));
                    sid
                })
            })
            .collect();
        let sids: Vec<u32> = handles.into_iter().filter_map(|h| h.join().ok()).collect();
        if let Some(mut r) = self.reaper.take() {
            for sid in sids {
                let _ = r.forget(sid);
            }
            let _ = r.shutdown();
        }
    }
}

#[cfg(target_os = "macos")]
fn process_cwd(pid: u32) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
    let r = unsafe { libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDVNODEPATHINFO, 0, &mut info as *mut _ as *mut libc::c_void, size) };
    if r != size {
        return None;
    }
    let raw = unsafe { std::slice::from_raw_parts(info.pvi_cdir.vip_path.as_ptr() as *const u8, 1024) };
    let end = raw.iter().position(|&b| b == 0)?;
    let p = PathBuf::from(std::ffi::OsStr::from_bytes(&raw[..end]));
    p.is_dir().then_some(p)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn process_cwd(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

#[cfg(not(unix))]
fn process_cwd(_pid: u32) -> Option<PathBuf> {
    None
}

#[cfg(target_os = "macos")]
fn process_name(pid: u32) -> Option<String> {
    let mut buf = [0u8; 256];
    let n = unsafe { libc::proc_name(pid as libc::c_int, buf.as_mut_ptr() as *mut libc::c_void, buf.len() as u32) };
    (n > 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn process_name(pid: u32) -> Option<String> {
    std::fs::read_to_string(format!("/proc/{pid}/comm")).ok().map(|s| s.trim().to_string())
}

#[cfg(not(unix))]
fn process_name(_pid: u32) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn wait_for(mux: &Mux, id: TermId, what: &str) -> Screen {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut s = Screen::default();
        loop {
            mux.get(id).unwrap().snapshot(&mut s);
            if s.text().contains(what) || Instant::now() > deadline {
                return s;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn eco_redimensionado_carpeta_y_cierre() {
        let dir = std::env::temp_dir().canonicalize().unwrap();
        let mut mux = Mux::new(None, Arc::new(|| {}));
        let spec = TermSpec { command: Some(vec!["/bin/cat".into()]), cwd: Some(dir.clone()), cols: 40, rows: 5, ..Default::default() };
        let id = mux.spawn(&spec).unwrap();
        mux.get(id).unwrap().write(b"hola mux\n".to_vec());
        let s = wait_for(&mux, id, "hola mux");
        assert!(s.text().contains("hola mux"), "{}", s.text());
        assert_eq!(mux.get(id).unwrap().cwd().as_deref(), Some(dir.as_path()));
        mux.get_mut(id).unwrap().resize(30, 4, 8, 16);
        assert_eq!(mux.get(id).unwrap().with_engine(|e| e.size()), (30, 4));
        assert!(mux.get(id).unwrap().foreground_name().is_some_and(|n| n == "cat"), "{:?}", mux.get(id).unwrap().foreground_name());
        mux.close(id);
        assert!(mux.get(id).is_none());
        mux.shutdown();
    }

    #[test]
    fn el_fin_del_programa_se_detecta() {
        let mut mux = Mux::new(None, Arc::new(|| {}));
        let spec = TermSpec { command: Some(vec!["/bin/echo".into(), "adiós".into()]), ..Default::default() };
        let id = mux.spawn(&spec).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !mux.get(id).unwrap().exited() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(mux.exited(), vec![id]);
        let s = wait_for(&mux, id, "adiós");
        assert!(s.text().contains("adiós"));
        mux.shutdown();
    }

    #[test]
    fn comillas_de_shell() {
        assert_eq!(shell_quote("claude"), "claude");
        assert_eq!(shell_quote("mi carpeta"), "'mi carpeta'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }
}
