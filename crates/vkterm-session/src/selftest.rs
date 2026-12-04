//! Autoprueba gráfica (U3/U4 del plan), igual para las dos interfaces.
//!
//! Inyecta teclas **sintetizadas** en el núcleo (marcadas como tales) hacia un `cat` del
//! panel A y mide desde la inyección hasta el final del dibujo del primer fotograma que
//! muestra el eco. Es la latencia «de la tecla inyectada en el núcleo al fotograma que la
//! muestra» de V8; no incluye el camino del teclado físico ni la composición del sistema.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vkterm_core::{InputEvent, Source};
use vkterm_pty::SpawnOptions;
use vkterm_term::key::{Code, KeyEvent, Mods};
use vkterm_term::screen::Screen;

use crate::{Session, UiAction};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scenario {
    /// El panel B también en reposo.
    Idle,
    /// El panel B con `yes` sin parar.
    Bulk,
    /// U6: el panel B con ráfagas de 20 000 líneas cada 5 s; sin sondas, dura
    /// `VKTERM_POC_SELFTEST_SECS` (660 por defecto) y la memoria se mide desde fuera.
    Intermittent,
}

impl Scenario {
    pub fn from_env() -> Option<Scenario> {
        match std::env::var("VKTERM_POC_SELFTEST").as_deref() {
            Ok("idle") => Some(Scenario::Idle),
            Ok("bulk") => Some(Scenario::Bulk),
            Ok("u6") => Some(Scenario::Intermittent),
            _ => None,
        }
    }

    pub fn commands(self) -> [SpawnOptions; 2] {
        let a = SpawnOptions::new("/bin/cat");
        let b = match self {
            Scenario::Idle => SpawnOptions::new("/bin/cat"),
            Scenario::Bulk => SpawnOptions::new("/usr/bin/yes").arg("salida masiva 0123456789 abcdefghijklmnopqrstuvwxyz ñandú 中文 😀"),
            Scenario::Intermittent => SpawnOptions::new("/bin/sh")
                .arg("-c")
                .arg("while :; do /usr/bin/yes 'salida intermitente 0123456789 abcdefghijklmnopqrstuvwxyz ñandú 中文 😀' | /usr/bin/head -n 20000; sleep 5; done"),
        };
        [a, b]
    }
}

pub struct SelfTest {
    pub scenario: Scenario,
    pub framework: &'static str,
    probes: usize,
    next: usize,
    pending: Option<(String, Instant)>,
    needs_enter: bool,
    start: Instant,
    ready_at: Instant,
    last_end: Instant,
    pub latencies_ms: Vec<f64>,
    pub timeouts: usize,
    pub frame_ms: Vec<f64>,
    pub frame_interval_ms: Vec<f64>,
    pub handler_ms: Vec<f64>,
    last_frame: Option<Instant>,
    pub geometry: Vec<Value>,
    pub done: bool,
    /// Escenarios sin sondas: cuánto dura la prueba.
    duration: Option<Duration>,
    /// Por segundo desde el arranque: fotogramas construidos y bytes leídos en el panel B
    /// (U6: la ventana tiene que dibujar mientras llega salida).
    pub frames_per_s: Vec<u32>,
    pub bytes_b_per_s: Vec<u64>,
    last_bytes_b: u64,
    /// Cambios de visibilidad que avisa la interfaz (segundo, visible), si sabe avisarlos.
    pub visibility: Vec<(f64, bool)>,
}

fn add_at<T: Default + Copy + std::ops::AddAssign>(v: &mut Vec<T>, i: usize, x: T) {
    if v.len() <= i {
        v.resize(i + 1, T::default());
    }
    v[i] += x;
}

impl SelfTest {
    pub fn new(scenario: Scenario, framework: &'static str) -> SelfTest {
        let now = Instant::now();
        SelfTest {
            scenario,
            framework,
            probes: 300,
            next: 0,
            pending: None,
            needs_enter: false,
            start: now,
            ready_at: now + Duration::from_millis(1500),
            last_end: now,
            latencies_ms: Vec::new(),
            timeouts: 0,
            frame_ms: Vec::new(),
            frame_interval_ms: Vec::new(),
            handler_ms: Vec::new(),
            last_frame: None,
            geometry: Vec::new(),
            done: false,
            duration: (scenario == Scenario::Intermittent)
                .then(|| Duration::from_secs(std::env::var("VKTERM_POC_SELFTEST_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(660))),
            frames_per_s: Vec::new(),
            bytes_b_per_s: Vec::new(),
            last_bytes_b: 0,
            visibility: Vec::new(),
        }
    }

    fn second(&self, t: Instant) -> usize {
        t.duration_since(self.start).as_secs() as usize
    }

    /// Llamar cuando la interfaz avise de que su ventana se presenta (o deja de hacerlo).
    pub fn on_visibility(&mut self, visible: bool) {
        self.visibility.push((self.start.elapsed().as_secs_f64(), visible));
    }

    fn inject(&mut self, session: &mut Session, code: Code, text: char) {
        let mut ev = KeyEvent::us(code, Mods::NONE);
        if code != Code::Enter {
            ev.text = Some(text.to_string().into());
        } else {
            ev = KeyEvent::named(Code::Enter, Mods::NONE);
        }
        let t = Instant::now();
        session.handle(InputEvent::Key(ev, Source::Synthetic));
        self.handler_ms.push(t.elapsed().as_secs_f64() * 1e3);
    }

    /// Llamar en cada vuelta del bucle de la interfaz (y con un temporizador).
    pub fn tick(&mut self, session: &mut Session) -> Vec<UiAction> {
        let now = Instant::now();
        if !self.done {
            let read = session.pane(1).bytes_read.load(std::sync::atomic::Ordering::Relaxed);
            let s = self.second(now);
            add_at(&mut self.bytes_b_per_s, s, read - self.last_bytes_b);
            self.last_bytes_b = read;
        }
        if self.done || now < self.ready_at {
            return Vec::new();
        }
        if let Some(d) = self.duration {
            if now.duration_since(self.start) < d {
                return Vec::new();
            }
            self.done = true;
            return vec![UiAction::Quit];
        }
        if let Some((_, t0)) = &self.pending {
            if now.duration_since(*t0) > Duration::from_secs(2) {
                self.timeouts += 1;
                self.pending = None;
                self.needs_enter = true;
            }
            return Vec::new();
        }
        if self.needs_enter {
            self.inject(session, Code::Enter, '\r');
            self.needs_enter = false;
            self.last_end = now;
            return vec![UiAction::Redraw];
        }
        if now.duration_since(self.last_end) < Duration::from_millis(15) {
            return Vec::new();
        }
        if self.next >= self.probes {
            self.done = true;
            return vec![UiAction::Quit];
        }
        let marker = format!("{}", 1000 + self.next);
        self.next += 1;
        let t0 = Instant::now();
        for ch in marker.chars() {
            let d = ch.to_digit(10).unwrap() as u8;
            self.inject(session, Code::Digit(d), ch);
        }
        self.pending = Some((marker, t0));
        vec![UiAction::Redraw]
    }

    /// Llamar al terminar de dibujar un fotograma, con la pantalla del panel A que se dibujó.
    pub fn on_frame(&mut self, screen_a: &Screen, frame_started: Instant) {
        let now = Instant::now();
        self.frame_ms.push(now.duration_since(frame_started).as_secs_f64() * 1e3);
        if let Some(prev) = self.last_frame {
            self.frame_interval_ms.push(frame_started.duration_since(prev).as_secs_f64() * 1e3);
        }
        self.last_frame = Some(frame_started);
        let s = self.second(frame_started);
        add_at(&mut self.frames_per_s, s, 1);
        if let Some((marker, t0)) = &self.pending {
            if (0..screen_a.rows).any(|r| screen_a.row_text(r).contains(marker.as_str())) {
                self.latencies_ms.push(now.duration_since(*t0).as_secs_f64() * 1e3);
                self.pending = None;
                self.needs_enter = true;
                self.last_end = now;
            }
        }
    }

    /// Comprueba que la rejilla que dibuja la interfaz, el motor y el PTY coinciden.
    pub fn check_geometry(&mut self, session: &Session, pane: usize, ui_grid: (u16, u16)) {
        let engine = session.pane(pane).engine.lock().size();
        let pty = session.pane_size(pane);
        self.geometry.push(json!({"panel": pane, "interfaz": ui_grid, "motor": engine, "pty": pty, "coincide": engine == ui_grid && pty == ui_grid}));
    }

    pub fn report(&self, session: &Session) -> Value {
        let pct = |v: &Vec<f64>, q: f64| -> Value {
            if v.is_empty() {
                return Value::Null;
            }
            let mut s = v.clone();
            s.sort_by(|a, b| a.partial_cmp(b).unwrap());
            json!(s[((s.len() as f64 - 1.0) * q).round() as usize])
        };
        let stats = |v: &Vec<f64>| json!({"n": v.len(), "p50": pct(v, 0.5), "p95": pct(v, 0.95), "p99": pct(v, 0.99), "max": pct(v, 1.0)});
        json!({
            "interfaz": self.framework,
            "motor": format!("{:?}", session.engine),
            "escenario": format!("{:?}", self.scenario),
            "eventos": "sintetizados (inyectados en el núcleo)",
            "duracion_s": self.start.elapsed().as_secs_f64(),
            "latencia_entrada_a_dibujo_ms": stats(&self.latencies_ms),
            "sondas_sin_respuesta": self.timeouts,
            "dibujo_fotograma_ms": stats(&self.frame_ms),
            "intervalo_entre_fotogramas_ms": stats(&self.frame_interval_ms),
            "manejo_evento_ms": stats(&self.handler_ms),
            "bytes_leidos_panel_b": session.pane(1).bytes_read.load(std::sync::atomic::Ordering::Relaxed),
            "geometria": self.geometry,
            "fotogramas_construidos_por_segundo": self.frames_per_s,
            "bytes_panel_b_por_segundo": self.bytes_b_per_s,
            "nota_fotogramas": "fotogramas construidos (la interfaz terminó de dibujar la escena); cuándo se presentan en pantalla no se mide",
            "visibilidad": if self.visibility.is_empty() {
                Value::Null
            } else {
                json!(self.visibility.iter().map(|(t, v)| json!({"t_s": t, "visible": v})).collect::<Vec<_>>())
            },
        })
    }
}
