//! La sesión: dos paneles vivos y la aplicación de los efectos que decide `vkterm-core`.
//!
//! Cada panel tiene un hilo lector (PTY → motor) y un hilo escritor (cola → PTY), así que
//! la interfaz nunca se bloquea escribiendo en un programa que no lee. El motor está tras
//! un `FairMutex` y se alimenta en trozos de 64 KiB, para que la interfaz pueda leer la
//! pantalla aunque haya salida masiva.

pub mod render;
pub mod selftest;

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use parking_lot::FairMutex;
use vkterm_core::{Core, Effect, InputEvent, Keymap, PANES, Selection, Source};
use vkterm_pty::{Pty, PtySize, SpawnOptions};
use vkterm_term::conformance::show;
use vkterm_term::paste::{self, PasteRisk};
use vkterm_term::screen::Screen;
use vkterm_term::TerminalEngine;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineKind {
    Alacritty,
    #[cfg(feature = "ghostty")]
    Ghostty,
}

impl EngineKind {
    pub fn from_env() -> EngineKind {
        match std::env::var("VKTERM_POC_ENGINE").as_deref() {
            #[cfg(feature = "ghostty")]
            Ok("ghostty") => EngineKind::Ghostty,
            _ => EngineKind::Alacritty,
        }
    }

    fn make(self, cols: u16, rows: u16) -> Box<dyn TerminalEngine> {
        match self {
            EngineKind::Alacritty => Box::new(vkterm_engine_alacritty::AlacrittyEngine::new(cols, rows, 10_000)),
            #[cfg(feature = "ghostty")]
            EngineKind::Ghostty => Box::new(vkterm_engine_ghostty::GhosttyEngine::new(cols, rows, 10_000)),
        }
    }
}

/// Lo que la sesión le pide a la interfaz.
#[derive(Clone, Debug, PartialEq)]
pub enum UiAction {
    Redraw,
    ReadClipboard,
    WriteClipboard(String),
    Quit,
}

pub struct SessionConfig {
    pub engine: EngineKind,
    pub commands: [SpawnOptions; PANES],
    pub reaper: Option<PathBuf>,
    pub event_log: Option<PathBuf>,
    pub macos_keymap: bool,
}

impl SessionConfig {
    /// Dos shells de acceso del usuario, en su carpeta personal.
    pub fn default_shells() -> SessionConfig {
        let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into());
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let mk = || {
            let mut o = SpawnOptions::new(shell.clone()).arg("-l");
            if let Some(h) = &home {
                o = o.cwd(h.clone());
            }
            o
        };
        SessionConfig {
            engine: EngineKind::from_env(),
            commands: [mk(), mk()],
            reaper: reaper_next_to_exe(),
            event_log: std::env::var_os("VKTERM_POC_EVENTLOG").map(PathBuf::from),
            macos_keymap: cfg!(target_os = "macos"),
        }
    }
}

/// `vkterm-reaper` junto al ejecutable actual, si existe.
pub fn reaper_next_to_exe() -> Option<PathBuf> {
    let p = std::env::current_exe().ok()?.with_file_name(if cfg!(windows) { "vkterm-reaper.exe" } else { "vkterm-reaper" });
    p.exists().then_some(p)
}

pub struct Pane {
    pty: Pty,
    tx: Sender<Vec<u8>>,
    pub engine: Arc<FairMutex<Box<dyn TerminalEngine>>>,
    dirty: Arc<AtomicBool>,
    exited: Arc<AtomicBool>,
    mouse: Arc<AtomicBool>,
    mouse_posted: bool,
    pub bytes_read: Arc<AtomicU64>,
    size: (u16, u16),
}

impl Pane {
    fn spawn(engine: EngineKind, opts: &SpawnOptions, waker: Arc<dyn Fn() + Send + Sync>) -> std::io::Result<Pane> {
        let (cols, rows) = (opts.size.cols, opts.size.rows);
        let pty = Pty::spawn(opts)?;
        let engine = Arc::new(FairMutex::new(engine.make(cols, rows)));
        let (tx, rx) = channel::<Vec<u8>>();
        let mut writer = pty.writer()?;
        thread::Builder::new().name("pty-escritor".into()).spawn(move || {
            for chunk in rx {
                if writer.write_all(&chunk).is_err() {
                    break;
                }
            }
        })?;
        let dirty = Arc::new(AtomicBool::new(true));
        let exited = Arc::new(AtomicBool::new(false));
        let mouse = Arc::new(AtomicBool::new(false));
        let bytes_read = Arc::new(AtomicU64::new(0));
        let mut reader = pty.reader()?;
        let (e, d, x, m, b, t) = (engine.clone(), dirty.clone(), exited.clone(), mouse.clone(), bytes_read.clone(), tx.clone());
        thread::Builder::new().name("pty-lector".into()).spawn(move || {
            let mut buf = vec![0u8; 64 * 1024];
            let mut responses = Vec::new();
            loop {
                let n = match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                b.fetch_add(n as u64, Ordering::Relaxed);
                {
                    let mut eng = e.lock();
                    eng.feed(&buf[..n]);
                    eng.take_responses(&mut responses);
                    m.store(eng.modes().mouse.tracking != vkterm_term::mouse::MouseTracking::None, Ordering::Relaxed);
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
        Ok(Pane { pty, tx, engine, dirty, exited, mouse, mouse_posted: false, bytes_read, size: (cols, rows) })
    }

    pub fn write(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            let _ = self.tx.send(bytes);
        }
    }

    pub fn exited(&self) -> bool {
        self.exited.load(Ordering::Acquire)
    }

    pub fn pid(&self) -> u32 {
        self.pty.pid()
    }

    pub fn tty(&self) -> &str {
        self.pty.tty_name()
    }
}

/// Una línea del registro de eventos (U1s): qué entregó el framework y qué bytes salieron.
#[derive(Clone, Debug)]
pub struct LogEntry {
    pub ms: f64,
    pub source: &'static str,
    pub event: String,
    pub output: String,
}

pub struct Session {
    pub core: Core,
    panes: Vec<Pane>,
    reaper: Option<vkterm_reaper::Reaper>,
    log_file: Option<std::fs::File>,
    pub log: Vec<LogEntry>,
    start: Instant,
    current_out: Vec<u8>,
    /// Lo que entregó el framework para el próximo evento (registro de U1).
    pending_raw: Option<serde_json::Value>,
    /// Bytes de pegado enviados en el evento actual: el registro no guarda su contenido.
    paste_out: Option<(usize, bool)>,
    pub engine: EngineKind,
}

impl Session {
    pub fn new(cfg: SessionConfig, waker: Arc<dyn Fn() + Send + Sync>) -> std::io::Result<Session> {
        let mut reaper = match &cfg.reaper {
            Some(p) => Some(vkterm_reaper::Reaper::spawn(p, None)?),
            None => None,
        };
        let mut panes = Vec::new();
        for opts in &cfg.commands {
            let pane = Pane::spawn(cfg.engine, opts, waker.clone())?;
            if let Some(r) = reaper.as_mut() {
                let _ = r.watch(pane.pty.session_id());
            }
            panes.push(pane);
        }
        let log_file = cfg.event_log.as_ref().and_then(|p| std::fs::File::create(p).ok());
        Ok(Session {
            core: Core::new(Keymap::default_for(cfg.macos_keymap)),
            panes,
            reaper,
            log_file,
            log: Vec::new(),
            start: Instant::now(),
            current_out: Vec::new(),
            pending_raw: None,
            paste_out: None,
            engine: cfg.engine,
        })
    }

    pub fn pane(&self, i: usize) -> &Pane {
        &self.panes[i]
    }

    pub fn focus(&self) -> usize {
        self.core.focus()
    }

    /// Copia la pantalla del panel. Devuelve si había cambios desde la última copia.
    pub fn snapshot(&self, pane: usize, out: &mut Screen) -> bool {
        let p = &self.panes[pane];
        let was_dirty = p.dirty.swap(false, Ordering::AcqRel);
        p.engine.lock().snapshot(out);
        was_dirty
    }

    pub fn any_dirty(&self) -> bool {
        self.panes.iter().any(|p| p.dirty.load(Ordering::Acquire))
    }

    /// Ajusta el motor y el PTY de un panel a la rejilla visible.
    pub fn resize(&mut self, pane: usize, cols: u16, rows: u16, cell_w: u32, cell_h: u32) {
        let p = &mut self.panes[pane];
        if p.size == (cols, rows) || cols == 0 || rows == 0 {
            return;
        }
        p.size = (cols, rows);
        p.engine.lock().resize(cols, rows, cell_w, cell_h);
        let _ = p.pty.resize(PtySize { cols, rows, px_width: (cols as u32 * cell_w) as u16, px_height: (rows as u32 * cell_h) as u16 });
    }

    pub fn pane_size(&self, pane: usize) -> (u16, u16) {
        self.panes[pane].size
    }

    /// Avisa al núcleo si un programa empezó o dejó de pedir el ratón.
    fn sync_pane_state(&mut self) {
        for i in 0..self.panes.len() {
            let m = self.panes[i].mouse.load(Ordering::Relaxed);
            if m != self.panes[i].mouse_posted {
                self.panes[i].mouse_posted = m;
                self.core.handle(InputEvent::PaneState { pane: i, mouse_reporting: m });
            }
        }
    }

    pub fn event_log_enabled(&self) -> bool {
        self.log_file.is_some()
    }

    /// Registro de U1: el evento tal como lo entregó el framework. Con `forwarded` se une a
    /// la línea del próximo `handle`; sin él (no llega al núcleo) va en su propia línea.
    pub fn log_platform(&mut self, raw: serde_json::Value, forwarded: bool) {
        if self.log_file.is_none() {
            return;
        }
        if forwarded {
            self.pending_raw = Some(raw);
        } else {
            let line = serde_json::json!({"ms": self.start.elapsed().as_secs_f64() * 1e3, "origen": "plataforma", "foco": self.core.focus(), "framework": raw, "evento": null, "bytes_al_pty": ""});
            if let Some(f) = self.log_file.as_mut() {
                let _ = writeln!(f, "{line}");
            }
        }
    }

    pub fn handle(&mut self, ev: InputEvent) -> Vec<UiAction> {
        self.sync_pane_state();
        let source = match &ev {
            InputEvent::Key(_, s) | InputEvent::Ime(_, s) | InputEvent::Pointer { source: s, .. } => match s {
                Source::Platform => "plataforma",
                Source::Synthetic => "sintetizado",
            },
            _ => "interno",
        };
        let logged = !matches!(ev, InputEvent::Layout { .. } | InputEvent::PaneState { .. } | InputEvent::Pointer { kind: vkterm_core::PointerKind::Move, .. });
        let desc = if logged { describe(&ev) } else { String::new() };
        let focus = self.core.focus();
        let raw = self.pending_raw.take();
        let fx = self.core.handle(ev);
        let mut ui = Vec::new();
        self.current_out.clear();
        self.paste_out = None;
        self.apply(fx, &mut ui);
        if logged {
            // El contenido pegado viene de otras aplicaciones: solo su tamaño.
            let output = match self.paste_out {
                Some((n, bracketed)) => format!("<pegado de {n} bytes, corchetes: {}; contenido no registrado>", if bracketed { "sí" } else { "no" }),
                None => show(&self.current_out),
            };
            let entry = LogEntry { ms: self.start.elapsed().as_secs_f64() * 1e3, source, event: desc, output };
            if let Some(f) = self.log_file.as_mut() {
                let line = serde_json::json!({"ms": entry.ms, "origen": entry.source, "foco": focus, "framework": raw, "evento": entry.event, "bytes_al_pty": entry.output});
                let _ = writeln!(f, "{line}");
            }
            self.log.push(entry);
            if self.log.len() > 500 {
                self.log.drain(..100);
            }
        }
        ui
    }

    fn send(&mut self, pane: usize, bytes: Vec<u8>) {
        self.current_out.extend_from_slice(&bytes);
        self.panes[pane].write(bytes);
    }

    fn apply(&mut self, fx: Vec<Effect>, ui: &mut Vec<UiAction>) {
        for e in fx {
            match e {
                Effect::SendKey { pane, key } => {
                    let bytes = self.panes[pane].engine.lock().encode_key(&key);
                    self.send(pane, bytes);
                }
                Effect::SendText { pane, text } => self.send(pane, text.into_bytes()),
                Effect::SendMouse { pane, event } => {
                    let bytes = self.panes[pane].engine.lock().encode_mouse(&event);
                    self.send(pane, bytes);
                }
                Effect::Paste { pane, text, confirmed } => {
                    // El modo se lee ahora, no cuando se pidió el pegado.
                    let bracketed = self.panes[pane].engine.lock().modes().bracketed_paste;
                    let plan = paste::plan(&text, bracketed);
                    if plan.needs_confirmation() && !confirmed {
                        let summary = summarize(&text, &plan.risks);
                        let more = self.core.handle(InputEvent::PasteNeedsConfirmation { pane, text, summary });
                        self.apply(more, ui);
                    } else {
                        self.paste_out = Some((plan.bytes.len(), bracketed));
                        self.send(pane, plan.bytes);
                    }
                }
                Effect::CopySelection { selection } => {
                    let mut s = Screen::default();
                    self.panes[selection.pane].engine.lock().snapshot(&mut s);
                    ui.push(UiAction::WriteClipboard(selection_text(&s, &selection)));
                }
                Effect::ReadClipboard => ui.push(UiAction::ReadClipboard),
                Effect::Quit => ui.push(UiAction::Quit),
                Effect::FocusChanged { .. } | Effect::SelectionChanged | Effect::Preedit { .. } | Effect::AskPasteConfirmation { .. } | Effect::Redraw => {
                    if !ui.contains(&UiAction::Redraw) {
                        ui.push(UiAction::Redraw);
                    }
                }
            }
        }
    }

    /// Cierre ordenado: cada panel con su escalada de señales, y luego el vigilante.
    pub fn shutdown(mut self) -> Vec<vkterm_pty::TerminateReport> {
        let mut reports = Vec::new();
        for p in self.panes.iter_mut() {
            let sid = p.pty.session_id();
            reports.push(p.pty.terminate(Duration::from_secs(2)));
            if let Some(r) = self.reaper.as_mut() {
                let _ = r.forget(sid);
            }
        }
        if let Some(r) = self.reaper.take() {
            let _ = r.shutdown();
        }
        reports
    }
}

/// El evento para el registro, sin el texto de los pegados.
fn describe(ev: &InputEvent) -> String {
    match ev {
        InputEvent::Paste(t) => format!("Paste(<{} bytes, {} línea(s); contenido no registrado>)", t.len(), t.lines().count().max(1)),
        InputEvent::PasteNeedsConfirmation { pane, text, .. } => format!("PasteNeedsConfirmation(panel {pane}, <{} bytes; contenido no registrado>)", text.len()),
        other => format!("{other:?}"),
    }
}

fn summarize(text: &str, risks: &[PasteRisk]) -> String {
    let lines = text.lines().count().max(1);
    let mut parts = vec![format!("{lines} línea(s), {} caracteres", text.chars().count())];
    for r in risks {
        parts.push(
            match r {
                PasteRisk::Multiline => "cada salto de línea ejecuta una orden",
                PasteRisk::EscapeRemoved => "se quitaron secuencias de escape",
                PasteRisk::ControlRemoved => "se quitaron caracteres de control",
            }
            .into(),
        );
    }
    parts.join("; ")
}

/// Texto de una selección: grafemas completos, sin los espacios del final de cada fila.
pub fn selection_text(s: &Screen, sel: &Selection) -> String {
    let (a, b) = sel.ordered();
    let mut lines = Vec::new();
    for row in a.row..=b.row.min(s.rows.saturating_sub(1)) {
        let from = if row == a.row { a.col } else { 0 };
        let to = if row == b.row { b.col } else { s.cols.saturating_sub(1) };
        let mut line = String::new();
        let mut col = from;
        // Si la selección empieza en la cola de un carácter ancho, se incluye su cabeza.
        if col > 0 && s.cell(row, col).width == 0 {
            col -= 1;
        }
        while col <= to.min(s.cols.saturating_sub(1)) {
            let c = s.cell(row, col);
            if c.width != 0 {
                line.push_str(if c.text.is_empty() { " " } else { &c.text });
            }
            col += 1;
        }
        lines.push(line.trim_end().to_string());
    }
    lines.join("\n")
}
