//! V9: `kill -9` de la app. Solo se tocan los procesos que crea la prueba.
#![cfg(unix)]

use std::process::Command;
use std::time::{Duration, Instant};

use vkterm_pty::{process_alive, session_processes};

fn tmpdir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("vkterm-v9-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn wait_file(p: &std::path::Path) -> String {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if let Ok(s) = std::fs::read_to_string(p) {
            if !s.is_empty() {
                return s;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("no apareció {}", p.display());
}

#[test]
fn v9_kill_9_de_la_app() {
    let dir = tmpdir("kill9");
    let (report, escape, log) = (dir.join("informe.json"), dir.join("escapado.pid"), dir.join("vigilante.log"));
    let mut app = Command::new(env!("CARGO_BIN_EXE_v9-fake-app"))
        .args([env!("CARGO_BIN_EXE_vkterm-reaper"), report.to_str().unwrap(), escape.to_str().unwrap(), log.to_str().unwrap()])
        .spawn()
        .unwrap();
    let info: serde_json::Value = serde_json::from_str(&wait_file(&report)).unwrap();
    let escaped: u32 = wait_file(&escape).trim().parse().unwrap();
    let reaper = info["vigilante"].as_u64().unwrap() as u32;
    let sids: Vec<u32> = info["paneles"].as_array().unwrap().iter().map(|p| p["sid"].as_u64().unwrap() as u32).collect();
    for sid in &sids {
        assert!(!session_processes(*sid).is_empty(), "la sesión {sid} debería tener procesos antes del kill");
    }
    assert!(process_alive(escaped));

    let t = Instant::now();
    Command::new("kill").args(["-9", &app.id().to_string()]).status().unwrap();
    let _ = app.wait();
    let deadline = t + Duration::from_secs(5);
    let mut left: Vec<(u32, Vec<u32>)> = Vec::new();
    while Instant::now() < deadline {
        left = sids.iter().map(|s| (*s, session_processes(*s))).filter(|(_, p)| !p.is_empty()).collect();
        if left.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let clean_after = t.elapsed();
    let escaped_alive = process_alive(escaped);
    std::thread::sleep(Duration::from_millis(300));
    let reaper_alive = process_alive(reaper);
    let reaper_log = std::fs::read_to_string(&log).unwrap_or_default();
    eprintln!("V9 informe: {info}");
    eprintln!("V9 sesiones vacías a los {clean_after:?}; restos: {left:?}");
    eprintln!("V9 escapado (doble fork + setsid) pid {escaped}: {}", if escaped_alive { "vivo (límite documentado)" } else { "muerto" });
    eprintln!("V9 vigilante {reaper} sigue vivo: {reaper_alive}\nV9 registro del vigilante:\n{reaper_log}");
    // Limpieza: el escapado lo creó esta prueba.
    if escaped_alive {
        Command::new("kill").args(["-9", &escaped.to_string()]).status().unwrap();
    }
    assert!(left.is_empty(), "procesos vivos tras 5 s: {left:?}");
    assert!(!reaper_alive, "el vigilante no terminó");
    assert!(escaped_alive, "se esperaba que el escape a propósito sobreviviera (si no, revisar el caso)");
}

#[test]
fn v9_salida_normal_sin_trabajo_para_el_vigilante() {
    let dir = tmpdir("normal");
    let (report, escape, log) = (dir.join("informe.json"), dir.join("escapado.pid"), dir.join("vigilante.log"));
    let status = Command::new(env!("CARGO_BIN_EXE_v9-fake-app"))
        .args([env!("CARGO_BIN_EXE_vkterm-reaper"), report.to_str().unwrap(), escape.to_str().unwrap(), log.to_str().unwrap(), "normal"])
        .status()
        .unwrap();
    assert!(status.success());
    let info: serde_json::Value = serde_json::from_str(&wait_file(&report)).unwrap();
    let escaped: u32 = wait_file(&escape).trim().parse().unwrap();
    for p in info["paneles"].as_array().unwrap() {
        let sid = p["sid"].as_u64().unwrap() as u32;
        assert!(session_processes(sid).is_empty(), "sesión {sid} con procesos tras el cierre normal");
    }
    let reaper_log = std::fs::read_to_string(&log).unwrap_or_default();
    eprintln!("V9 cierre normal; registro del vigilante:\n{reaper_log}");
    assert!(reaper_log.contains("sesiones vigiladas: []"), "{reaper_log}");
    if process_alive(escaped) {
        Command::new("kill").args(["-9", &escaped.to_string()]).status().unwrap();
    }
}
