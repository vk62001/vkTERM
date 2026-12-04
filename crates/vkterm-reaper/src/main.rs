//! `vkterm-reaper [--log ARCHIVO]`: lee órdenes por la entrada estándar y, cuando se
//! cierra, limpia las sesiones vigiladas.

use std::collections::BTreeSet;
use std::io::{BufRead, Write};
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut log: Box<dyn Write> = match args.iter().position(|a| a == "--log").and_then(|i| args.get(i + 1)) {
        Some(p) => Box::new(std::fs::OpenOptions::new().create(true).append(true).open(p).expect("log")),
        None => Box::new(std::io::sink()),
    };
    let _ = writeln!(log, "vigilante {} iniciado", std::process::id());
    let mut sids = BTreeSet::new();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let mut parts = line.split_whitespace();
        match (parts.next(), parts.next().and_then(|s| s.parse::<u32>().ok())) {
            (Some("watch"), Some(sid)) => {
                sids.insert(sid);
            }
            (Some("forget"), Some(sid)) => {
                sids.remove(&sid);
            }
            _ => {
                let _ = writeln!(log, "orden desconocida: {line:?}");
            }
        }
    }
    let sids: Vec<u32> = sids.into_iter().collect();
    let _ = writeln!(log, "la app cerró la tubería; sesiones vigiladas: {sids:?}");
    if sids.is_empty() {
        return;
    }
    let c = vkterm_reaper::cleanup_sessions(&sids, Duration::from_millis(1500));
    let _ = writeln!(log, "encontrados {:?}; SIGKILL a {:?}; supervivientes {:?}; {:?}", c.found, c.killed, c.survivors, c.elapsed);
}
