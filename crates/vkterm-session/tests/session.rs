//! P1 y P8 a través de la sesión completa (núcleo + motor + PTY), sin interfaz.
#![cfg(unix)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use vkterm_core::{InputEvent, Source};
use vkterm_pty::SpawnOptions;
use vkterm_session::{EngineKind, Session, SessionConfig, UiAction};
use vkterm_term::key::{Code, KeyEvent, Mods};
use vkterm_term::screen::Screen;

fn engines() -> Vec<EngineKind> {
    vec![
        EngineKind::Alacritty,
        #[cfg(feature = "ghostty")]
        EngineKind::Ghostty,
    ]
}

fn session(engine: EngineKind, a: SpawnOptions, b: SpawnOptions) -> Session {
    let cfg = SessionConfig { engine, commands: [a, b], reaper: None, event_log: None, macos_keymap: true };
    Session::new(cfg, Arc::new(|| {})).unwrap()
}

fn screen_text(s: &Session, pane: usize) -> String {
    let mut sc = Screen::default();
    s.snapshot(pane, &mut sc);
    sc.text()
}

fn wait_screen(s: &Session, pane: usize, needle: &str) -> String {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let t = screen_text(s, pane);
        if t.contains(needle) || Instant::now() > end {
            return t;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn typ(s: &mut Session, text: &str) {
    for ch in text.chars() {
        let mut ev = KeyEvent::us(Code::Key('a'), Mods::NONE);
        ev.text = Some(ch.to_string().into());
        ev.unshifted = Some(ch);
        s.handle(InputEvent::Key(ev, Source::Synthetic));
    }
}

/// Programa que muestra con `cat -v` lo que recibe; con `on` activa DECSET 2004.
fn catv(mode: &str) -> SpawnOptions {
    let script = match mode {
        "on" => "stty raw -echo; printf '\\033[?2004h'; exec cat -v",
        "off" => "stty raw -echo; exec cat -v",
        // Activa el modo, espera la primera línea y lo desactiva.
        _ => "stty -echo; printf '\\033[?2004h'; read l; printf 'L1:%s\\n' \"$l\" | cat -v; printf '\\033[?2004l'; stty raw; exec cat -v",
    };
    SpawnOptions::new("/bin/sh").arg("-c").arg(script)
}

#[test]
fn p8_pegado_con_y_sin_decset_2004() {
    for engine in engines() {
        let mut s = session(engine, catv("on"), catv("off"));
        std::thread::sleep(Duration::from_millis(400));
        s.handle(InputEvent::Paste("hola".into()));
        let t = wait_screen(&s, 0, "^[[201~");
        assert!(t.contains("^[[200~hola^[[201~"), "[{engine:?}] con 2004: {t}");
        s.handle(InputEvent::Key(KeyEvent::named(Code::Digit(2), Mods::SUPER), Source::Synthetic));
        let ui = s.handle(InputEvent::Paste("hola".into()));
        assert!(!ui.contains(&UiAction::ReadClipboard));
        let t = wait_screen(&s, 1, "hola");
        assert!(t.contains("hola") && !t.contains("200~"), "[{engine:?}] sin 2004 no debe haber corchetes: {t}");
        // Un fin de corchete incrustado no sale del pegado.
        s.handle(InputEvent::Key(KeyEvent::named(Code::Digit(1), Mods::SUPER), Source::Synthetic));
        s.handle(InputEvent::Paste("x\x1b[201~y".into()));
        let t = wait_screen(&s, 0, "x[201~y");
        assert!(t.contains("^[[200~x[201~y^[[201~"), "[{engine:?}] {t}");
        eprintln!("P8 [{engine:?}] corchetes solo con 2004; ESC incrustado quitado");
    }
}

#[test]
fn p8_varias_lineas_sin_modo_pide_confirmacion() {
    for engine in engines() {
        let mut s = session(engine, catv("off"), catv("off"));
        std::thread::sleep(Duration::from_millis(400));
        s.handle(InputEvent::Paste("uno\ndos".into()));
        assert!(s.core.pending_paste().is_some(), "[{engine:?}] debía pedir confirmación");
        std::thread::sleep(Duration::from_millis(200));
        assert!(!screen_text(&s, 0).contains("uno"), "[{engine:?}] no debía enviarse antes de confirmar");
        s.handle(InputEvent::Key(KeyEvent::named(Code::Enter, Mods::NONE), Source::Synthetic));
        let t = wait_screen(&s, 0, "dos");
        assert!(t.contains("uno^Mdos"), "[{engine:?}] {t}");
        eprintln!("P8 [{engine:?}] varias líneas sin 2004: confirmación y luego envío");
    }
}

#[test]
fn p8_cambio_de_modo_en_caliente() {
    for engine in engines() {
        let mut s = session(engine, catv("toggle"), catv("off"));
        std::thread::sleep(Duration::from_millis(400));
        // Con el modo activo: corchetes (y `read` los recibe dentro de la línea).
        s.handle(InputEvent::Paste("uno".into()));
        s.handle(InputEvent::Key(KeyEvent::named(Code::Enter, Mods::NONE), Source::Synthetic));
        let t = wait_screen(&s, 0, "L1:");
        assert!(t.contains("L1:^[[200~uno^[[201~"), "[{engine:?}] {t}");
        std::thread::sleep(Duration::from_millis(300));
        // El programa desactivó el modo: el siguiente pegado va sin corchetes.
        s.handle(InputEvent::Paste("dos".into()));
        let t = wait_screen(&s, 0, "dos");
        let after = t.split("L1:").nth(1).unwrap_or("");
        assert!(after.contains("dos") && !after.contains("[200~dos"), "[{engine:?}] {t}");
        eprintln!("P8 [{engine:?}] cambio de modo en caliente respetado");
    }
}

#[test]
fn p1_teclas_solo_al_panel_con_el_foco() {
    for engine in engines() {
        let mut s = session(engine, SpawnOptions::new("/bin/cat"), SpawnOptions::new("/bin/cat"));
        std::thread::sleep(Duration::from_millis(300));
        typ(&mut s, "solo-a");
        assert!(wait_screen(&s, 0, "solo-a").contains("solo-a"));
        std::thread::sleep(Duration::from_millis(200));
        assert!(!screen_text(&s, 1).contains("solo-a"), "[{engine:?}]");
        s.handle(InputEvent::Key(KeyEvent::named(Code::Digit(2), Mods::SUPER), Source::Synthetic));
        typ(&mut s, "solo-b");
        assert!(wait_screen(&s, 1, "solo-b").contains("solo-b"));
        assert!(!screen_text(&s, 0).contains("solo-b"), "[{engine:?}]");
        // ⌘X no asignado tampoco llega.
        s.handle(InputEvent::Key(KeyEvent::us(Code::Key('x'), Mods::SUPER), Source::Synthetic));
        std::thread::sleep(Duration::from_millis(200));
        assert!(!screen_text(&s, 1).contains('x'), "[{engine:?}]");
        let r = s.shutdown();
        assert!(r.iter().all(|x| x.survivors.is_empty()), "{r:?}");
        eprintln!("P1 [{engine:?}] foco correcto; ⌘ no llega al PTY; cierre limpio");
    }
}

#[test]
fn seleccion_copia_graficos_completos() {
    for engine in engines() {
        let mut s = session(engine, SpawnOptions::new("/bin/sh").arg("-c").arg("printf 'año 中文 👍🏽 fin\\n'; sleep 5"), SpawnOptions::new("/bin/cat"));
        let t = wait_screen(&s, 0, "fin");
        assert!(t.contains("fin"));
        s.handle(InputEvent::Layout {
            panes: [vkterm_core::Rect { x: 0.0, y: 0.0, w: 800.0, h: 400.0 }, vkterm_core::Rect { x: 800.0, y: 0.0, w: 10.0, h: 10.0 }],
            cell_w: 10.0,
            cell_h: 20.0,
        });
        let p = |kind, x| InputEvent::Pointer { kind, button: vkterm_term::mouse::MouseButton::Left, x, y: 5.0, mods: Mods::NONE, source: Source::Synthetic };
        s.handle(p(vkterm_core::PointerKind::Down, 1.0));
        s.handle(p(vkterm_core::PointerKind::Move, 400.0));
        s.handle(p(vkterm_core::PointerKind::Up, 400.0));
        let ui = s.handle(InputEvent::Key(KeyEvent::us(Code::Key('c'), Mods::SUPER), Source::Synthetic));
        let copied = ui.iter().find_map(|a| if let UiAction::WriteClipboard(t) = a { Some(t.clone()) } else { None }).expect("sin copia");
        eprintln!("selección [{engine:?}] → {copied:?}");
        assert!(copied.starts_with("año 中文"), "[{engine:?}] {copied:?}");
    }
}
