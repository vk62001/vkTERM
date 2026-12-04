//! App simulada para la prueba V9: abre paneles con distintos casos, los registra en el
//! vigilante, escribe un informe y se queda esperando a que la maten.
//!
//! `v9-fake-app <vigilante> <informe.json> <pid-escapado> <log-vigilante> [normal]`

#[cfg(windows)]
fn main() {
    eprintln!("v9-fake-app es solo para Unix: en Windows V9 lo cubre el Job Object");
}

#[cfg(unix)]
fn main() {
    use std::io::Write;
    use std::path::Path;
    use std::time::Duration;

    use vkterm_pty::{Pty, SpawnOptions, session_processes};

    let a: Vec<String> = std::env::args().collect();
    let (reaper_exe, report, escape_file, reaper_log) = (&a[1], &a[2], &a[3], &a[4]);
    let normal = a.get(5).is_some_and(|s| s == "normal");
    let mut reaper = vkterm_reaper::Reaper::spawn(Path::new(reaper_exe), Some(Path::new(reaper_log))).expect("vigilante");
    let escape = format!(
        "perl -e 'use POSIX; if (fork() == 0) {{ POSIX::setsid(); open(my $f, \">\", \"{escape_file}\"); print $f $$; close $f; exec(\"sleep\", \"600\") }}'; sleep 600"
    );
    let cases = [
        ("normal", "sleep 600 & sleep 600".to_string()),
        ("ignora-sighup", "trap '' HUP; sleep 600 & sleep 600".to_string()),
        ("trabajo-en-otro-grupo", "set -m; sleep 600 & sleep 600".to_string()),
        ("escape-doble-fork-setsid", escape),
    ];
    let mut panes = Vec::new();
    for (name, script) in &cases {
        let pty = Pty::spawn(&SpawnOptions::new("/bin/sh").arg("-c").arg(script)).expect("panel");
        reaper.watch(pty.session_id()).expect("watch");
        panes.push((name.to_string(), pty));
    }
    std::thread::sleep(Duration::from_millis(500));
    let info: Vec<String> = panes
        .iter()
        .map(|(n, p)| format!("{{\"caso\":\"{n}\",\"sid\":{},\"procesos\":{:?}}}", p.session_id(), session_processes(p.session_id())))
        .collect();
    let mut f = std::fs::File::create(report).unwrap();
    write!(f, "{{\"app\":{},\"vigilante\":{},\"paneles\":[{}]}}", std::process::id(), reaper.pid(), info.join(",")).unwrap();
    drop(f);
    if normal {
        for (_, mut p) in panes {
            let sid = p.session_id();
            p.terminate(Duration::from_millis(500));
            reaper.forget(sid).unwrap();
        }
        reaper.shutdown().unwrap();
        return;
    }
    loop {
        std::thread::sleep(Duration::from_secs(60));
    }
}
