//! P1-P6 del plan con procesos reales. Cada prueba solo toca los procesos que crea.
#![cfg(unix)]

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use vkterm_pty::{Pty, PtySize, SpawnOptions, process_alive, session_processes};

/// Lee el PTY en un hilo y acumula la salida.
struct Capture {
    buf: Arc<Mutex<Vec<u8>>>,
    eof: Arc<Mutex<Option<Instant>>>,
}

impl Capture {
    fn start(pty: &Pty) -> Capture {
        let mut r = pty.reader().unwrap();
        let buf = Arc::new(Mutex::new(Vec::new()));
        let eof = Arc::new(Mutex::new(None));
        let (b, e) = (buf.clone(), eof.clone());
        thread::spawn(move || {
            let mut chunk = [0u8; 65536];
            loop {
                match r.read(&mut chunk) {
                    Ok(0) | Err(_) => {
                        *e.lock().unwrap() = Some(Instant::now());
                        break;
                    }
                    Ok(n) => b.lock().unwrap().extend_from_slice(&chunk[..n]),
                }
            }
        });
        Capture { buf, eof }
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.buf.lock().unwrap()).into_owned()
    }

    fn wait_for(&self, needle: &str, timeout: Duration) -> bool {
        let end = Instant::now() + timeout;
        while Instant::now() < end {
            if self.text().contains(needle) {
                return true;
            }
            thread::sleep(Duration::from_millis(5));
        }
        false
    }

    fn len(&self) -> usize {
        self.buf.lock().unwrap().len()
    }
}

fn sh(script: &str) -> SpawnOptions {
    SpawnOptions::new("/bin/sh").arg("-c").arg(script)
}

#[test]
fn p1_dos_pty_independientes() {
    let script = "printf 'TTY=%s PID=%s\\n' \"$(tty)\" \"$$\"; read x; echo \"RECIBIDO:$x\"; sleep 0.2";
    let a = Pty::spawn(&sh(script)).unwrap();
    let b = Pty::spawn(&sh(script)).unwrap();
    let (ca, cb) = (Capture::start(&a), Capture::start(&b));
    assert!(ca.wait_for("PID=", Duration::from_secs(5)) && cb.wait_for("PID=", Duration::from_secs(5)));
    assert_ne!(a.tty_name(), b.tty_name());
    assert_ne!(a.pid(), b.pid());
    assert!(ca.text().contains(&format!("TTY={}", a.tty_name())), "{}", ca.text());
    assert!(ca.text().contains(&format!("PID={}", a.pid())), "{}", ca.text());
    a.writer().unwrap().write_all(b"solo-para-a\n").unwrap();
    assert!(ca.wait_for("RECIBIDO:solo-para-a", Duration::from_secs(5)));
    thread::sleep(Duration::from_millis(200));
    assert!(!cb.text().contains("solo-para-a"), "la entrada de A apareció en B: {}", cb.text());
    b.writer().unwrap().write_all(b"para-b\n").unwrap();
    assert!(cb.wait_for("RECIBIDO:para-b", Duration::from_secs(5)));
    eprintln!("P1 A={} pid {} | B={} pid {}", a.tty_name(), a.pid(), b.tty_name(), b.pid());
}

#[test]
fn p2_redimensionado_stty_size() {
    let pty = Pty::spawn(&sh("stty -echo; while read l; do echo \"TAM:$(stty size)\"; done")).unwrap();
    let c = Capture::start(&pty);
    let mut w = pty.writer().unwrap();
    thread::sleep(Duration::from_millis(200));
    let sizes: Vec<(u16, u16)> = (0..20).map(|i| (20 + i * 7, 5 + i * 3)).collect();
    for (i, (cols, rows)) in sizes.iter().enumerate() {
        pty.resize(PtySize::cells(*cols, *rows)).unwrap();
        w.write_all(format!("{i}\n").as_bytes()).unwrap();
        let want = format!("TAM:{rows} {cols}");
        assert!(c.wait_for(&want, Duration::from_secs(5)), "tras redimensionar a {cols}x{rows} no vi «{want}»:\n{}", c.text());
    }
    eprintln!("P2 20 tamaños comprobados con stty size");
}

#[test]
fn p3_ctrl_c_interrumpe() {
    let mut pty = Pty::spawn(&SpawnOptions::new("/bin/sleep").arg("100")).unwrap();
    let _c = Capture::start(&pty);
    thread::sleep(Duration::from_millis(300));
    let t = Instant::now();
    pty.writer().unwrap().write_all(&[0x03]).unwrap();
    while pty.try_wait().unwrap().is_none() && t.elapsed() < Duration::from_secs(3) {
        thread::sleep(Duration::from_millis(5));
    }
    let status = pty.try_wait().unwrap().expect("⌃C no terminó sleep");
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(status.signal(), Some(libc::SIGINT));
    assert!(t.elapsed() < Duration::from_secs(1), "tardó {:?}", t.elapsed());
    eprintln!("P3 ⌃C → SIGINT en {:?}", t.elapsed());
}

#[test]
fn p3_ctrl_z_suspende() {
    // Como en el uso real: una shell con control de trabajos lanza `sleep` en su propio
    // grupo y ⌃Z lo suspende. (Un `sleep` líder de sesión formaría un grupo huérfano, y
    // POSIX descarta SIGTSTP en ese caso.)
    let mut pty = Pty::spawn(&SpawnOptions::new("/bin/sh").arg("-i").env("PS1", "$ ").env("ENV", "/dev/null")).unwrap();
    let c = Capture::start(&pty);
    let mut w = pty.writer().unwrap();
    thread::sleep(Duration::from_millis(300));
    w.write_all(b"sleep 100\n").unwrap();
    let sid = pty.session_id();
    let end = Instant::now() + Duration::from_secs(3);
    let mut sleeper = None;
    while Instant::now() < end && sleeper.is_none() {
        sleeper = session_processes(sid).into_iter().find(|p| *p != pty.pid());
        thread::sleep(Duration::from_millis(20));
    }
    let sleeper = sleeper.expect("no apareció sleep en la sesión");
    thread::sleep(Duration::from_millis(100));
    w.write_all(&[0x1a]).unwrap();
    let end = Instant::now() + Duration::from_secs(3);
    let mut stat = String::new();
    while Instant::now() < end {
        let out = std::process::Command::new("ps").args(["-o", "stat=", "-p", &sleeper.to_string()]).output().unwrap();
        stat = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if stat.starts_with('T') {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(stat.starts_with('T'), "estado de sleep tras ⌃Z: {stat:?}\n{}", c.text());
    let r = pty.terminate(Duration::from_secs(1));
    assert!(r.survivors.is_empty(), "{r:?}");
    eprintln!("P3 ⌃Z → sleep {sleeper} en estado {stat}; cierre {r:?}");
}

#[test]
fn p3_ctrl_d_termina_cat() {
    let mut pty = Pty::spawn(&SpawnOptions::new("/bin/cat")).unwrap();
    let _c = Capture::start(&pty);
    thread::sleep(Duration::from_millis(300));
    pty.writer().unwrap().write_all(&[0x04]).unwrap();
    let t = Instant::now();
    while pty.try_wait().unwrap().is_none() && t.elapsed() < Duration::from_secs(3) {
        thread::sleep(Duration::from_millis(5));
    }
    let status = pty.try_wait().unwrap().expect("⌃D no terminó cat");
    assert!(status.success(), "{status:?}");
    eprintln!("P3 ⌃D → cat sale con {status:?} en {:?}", t.elapsed());
}

#[test]
fn p4_eof_y_codigo_de_salida() {
    let mut pty = Pty::spawn(&sh("echo hola; exit 7")).unwrap();
    let c = Capture::start(&pty);
    let status = pty.wait().unwrap();
    let t = Instant::now();
    while c.eof.lock().unwrap().is_none() && t.elapsed() < Duration::from_secs(2) {
        thread::sleep(Duration::from_millis(5));
    }
    let eof_after = t.elapsed();
    assert!(c.eof.lock().unwrap().is_some(), "el lector no vio el final");
    assert!(eof_after < Duration::from_secs(1), "{eof_after:?}");
    assert!(c.text().contains("hola"));
    assert_eq!(status.code(), Some(7));
    eprintln!("P4 EOF {eof_after:?} tras la salida; código {:?}", status.code());
}

#[test]
fn p5_salida_masiva_sin_bloquear_el_otro_panel() {
    const BYTES: usize = 100 << 20;
    let bulk = Pty::spawn(&sh(&format!("head -c {BYTES} /dev/zero | tr '\\0' 'a'"))).unwrap();
    let echo = Pty::spawn(&SpawnOptions::new("/bin/cat")).unwrap();
    let cb = Capture::start(&bulk);
    let ce = Capture::start(&echo);
    let start = Instant::now();
    let mut w = echo.writer().unwrap();
    thread::sleep(Duration::from_millis(100));
    let mut lat = Vec::new();
    for i in 0..200 {
        let mark = format!("m{i:03}x");
        let t = Instant::now();
        w.write_all(mark.as_bytes()).unwrap();
        assert!(ce.wait_for(&mark, Duration::from_secs(2)), "sin eco de {mark}");
        lat.push(t.elapsed());
        if cb.len() >= BYTES {
            break;
        }
    }
    while cb.len() < BYTES && start.elapsed() < Duration::from_secs(60) {
        thread::sleep(Duration::from_millis(10));
    }
    let secs = start.elapsed().as_secs_f64();
    assert!(cb.len() >= BYTES, "solo llegaron {} bytes", cb.len());
    lat.sort();
    let p = |q: f64| lat[((lat.len() as f64 - 1.0) * q) as usize];
    eprintln!(
        "P5 {} MiB en {secs:.2} s ({:.0} MB/s); eco en el otro PTY: n={} p50={:?} p95={:?} p99={:?} max={:?}",
        BYTES >> 20,
        BYTES as f64 / secs / 1e6,
        lat.len(),
        p(0.5),
        p(0.95),
        p(0.99),
        lat.last().unwrap()
    );
    assert!(p(0.99) <= Duration::from_millis(100));
}

#[test]
fn p6_cierre_con_hup_y_con_trap() {
    // Normal: muere por SIGHUP.
    let mut a = Pty::spawn(&sh("sleep 600 & sleep 600")).unwrap();
    thread::sleep(Duration::from_millis(300));
    let sid = a.session_id();
    let before = session_processes(sid);
    assert!(before.len() >= 2, "{before:?}");
    let r = a.terminate(Duration::from_secs(2));
    assert!(r.survivors.is_empty() && session_processes(sid).is_empty(), "{r:?}");
    assert!(r.killed.is_empty(), "no debería hacer falta SIGKILL: {r:?}");
    eprintln!("P6 normal: {} procesos, cierre en {:?} sin SIGKILL", before.len(), r.elapsed);

    // Ignora SIGHUP: hace falta SIGKILL tras la espera.
    let mut b = Pty::spawn(&sh("trap '' HUP; sleep 600 & sleep 600")).unwrap();
    thread::sleep(Duration::from_millis(300));
    let sid = b.session_id();
    let before: Vec<u32> = session_processes(sid);
    let r = b.terminate(Duration::from_secs(1));
    assert!(!r.killed.is_empty(), "esperaba SIGKILL: {r:?}");
    assert!(r.survivors.is_empty(), "{r:?}");
    assert!(before.iter().all(|p| !process_alive(*p)));
    assert!(r.elapsed < Duration::from_secs(3), "{r:?}");
    eprintln!("P6 con trap '' HUP: {} procesos, SIGKILL a {:?}, cierre en {:?}", before.len(), r.killed, r.elapsed);
}
