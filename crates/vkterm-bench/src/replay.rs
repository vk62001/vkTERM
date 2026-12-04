//! M2: grabar la salida de programas reales y reproducirla en los dos motores.
//!
//! El grabador ejecuta cada programa en un PTY propio de 100x30, le envía una secuencia
//! fija de bytes con pausas y guarda todo lo que escribe, con puntos de control antes de
//! cada entrada. Las consultas del programa (DA, CPR, Kitty…) las responde
//! alacritty_terminal durante la grabación: es un sesgo conocido y queda anotado en la
//! captura.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vkterm_pty::{Pty, PtySize, SpawnOptions};
use vkterm_term::screen::Screen;

use crate::engines::Which;

const COLS: u16 = 100;
const ROWS: u16 = 30;

struct Capture {
    name: &'static str,
    program: String,
    args: Vec<String>,
    env: Vec<(String, String)>,
    isolated_home: bool,
    /// (pausa antes, bytes a enviar); se graba un punto de control antes de cada envío.
    steps: Vec<(u64, &'static [u8])>,
}

fn which(prog: &str) -> Option<String> {
    let out = std::process::Command::new("/usr/bin/which").arg(prog).output().ok()?;
    let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!p.is_empty()).then_some(p)
}

fn sample_file(dir: &Path) -> PathBuf {
    let p = dir.join("muestra.txt");
    let mut s = String::new();
    for i in 1..=80 {
        s.push_str(&format!("línea {i:02}: año ñandú café 中文字 한국어 😀 e\u{301} ─│┌┐ \tfin\n"));
    }
    std::fs::write(&p, s).unwrap();
    p
}

fn captures(work: &Path) -> Vec<Capture> {
    let file = sample_file(work).to_string_lossy().into_owned();
    let mut v = vec![
        Capture {
            name: "vim",
            program: "/usr/bin/vim".into(),
            args: vec!["-u".into(), "NONE".into(), "-N".into(), "-i".into(), "NONE".into(), "-n".into(), file.clone()],
            env: vec![],
            isolated_home: true,
            steps: vec![
                (1500, b"30G"),
                (500, "ihola ñandú 中文 😀 \x1b".as_bytes()),
                (500, b":set number\r"),
                (500, b":vsplit\r"),
                (700, b"\x17l:set list\r"),
                (700, b":qa!\r"),
            ],
        },
        Capture {
            name: "less",
            program: "/usr/bin/less".into(),
            args: vec![file.clone()],
            env: vec![("LESS".into(), "-R".into()), ("LESSHISTFILE".into(), "-".into())],
            isolated_home: true,
            steps: vec![(800, b" "), (400, "/ñandú\r".as_bytes()), (400, b"G"), (400, b"g"), (400, b"q")],
        },
        Capture {
            name: "man",
            program: "/usr/bin/man".into(),
            args: vec!["ls".into()],
            env: vec![("MANPAGER".into(), "less".into()), ("LESSHISTFILE".into(), "-".into()), ("MANWIDTH".into(), "100".into())],
            isolated_home: true,
            steps: vec![(2000, b" "), (500, b" "), (500, b"q")],
        },
    ];
    if let Some(nvim) = which("nvim") {
        v.push(Capture {
            name: "nvim",
            program: nvim,
            args: vec!["--clean".into(), "-n".into(), file.clone()],
            env: vec![],
            isolated_home: true,
            steps: vec![(2000, b"30G"), (500, "ihola ñandú 中文 😀 \x1b".as_bytes()), (500, b":set number\r"), (500, b":vsplit\r"), (700, b":qa!\r")],
        });
    }
    if let Some(claude) = which("claude") {
        v.push(Capture { name: "claude", program: claude, args: vec![], env: vec![], isolated_home: true, steps: vec![(6000, b"\x1b[B"), (1500, b"\x03"), (500, b"\x03")] });
    }
    if let Some(codex) = which("codex") {
        v.push(Capture { name: "codex", program: codex, args: vec![], env: vec![], isolated_home: true, steps: vec![(6000, b"\x1b[B"), (1500, b"\x03"), (500, b"\x03")] });
    }
    v
}

pub fn record(args: &[String]) -> Value {
    let dir = PathBuf::from(args.first().expect("record <dir> [nombres]"));
    std::fs::create_dir_all(&dir).unwrap();
    let work = std::env::temp_dir().join(format!("vkterm-captura-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let only: Vec<&String> = args.iter().skip(1).collect();
    let mut done = Vec::new();
    for cap in captures(&work) {
        if !only.is_empty() && !only.iter().any(|n| n.as_str() == cap.name) {
            continue;
        }
        let home = work.join(format!("home-{}", cap.name));
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        std::fs::create_dir_all(home.join(".config")).unwrap();
        let mut opts = SpawnOptions::new(&cap.program).size(PtySize::cells(COLS, ROWS)).cwd(&work);
        for a in &cap.args {
            opts = opts.arg(a);
        }
        if cap.isolated_home {
            opts = opts.env("HOME", &home).env("CODEX_HOME", home.join(".codex")).env("XDG_CONFIG_HOME", home.join(".config"));
        }
        opts = opts.env("LANG", "es_ES.UTF-8").env("LC_ALL", "es_ES.UTF-8");
        for (k, v) in &cap.env {
            opts = opts.env(k, v);
        }
        let mut pty = Pty::spawn(&opts).expect("spawn");
        let out = Arc::new(Mutex::new(Vec::<u8>::new()));
        let mut reader = pty.reader().unwrap();
        let mut writer = pty.writer().unwrap();
        let responder = Arc::new(Mutex::new(Which::Alacritty.make(COLS, ROWS, 1000)));
        let responses_log = Arc::new(Mutex::new(Vec::<String>::new()));
        let (o, r, rl) = (out.clone(), responder.clone(), responses_log.clone());
        let mut w2 = pty.writer().unwrap();
        let th = std::thread::spawn(move || {
            let mut buf = [0u8; 65536];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        o.lock().unwrap().extend_from_slice(&buf[..n]);
                        let mut resp = Vec::new();
                        {
                            let mut e = r.lock().unwrap();
                            e.feed(&buf[..n]);
                            e.take_responses(&mut resp);
                        }
                        if !resp.is_empty() {
                            rl.lock().unwrap().push(vkterm_term::conformance::show(&resp));
                            let _ = w2.write_all(&resp);
                        }
                    }
                }
            }
        });
        let start = Instant::now();
        let mut checkpoints = Vec::new();
        for (pause, bytes) in &cap.steps {
            std::thread::sleep(Duration::from_millis(*pause));
            checkpoints.push(out.lock().unwrap().len());
            let _ = writer.write_all(bytes);
        }
        std::thread::sleep(Duration::from_millis(1000));
        checkpoints.push(out.lock().unwrap().len());
        let report = pty.terminate(Duration::from_secs(2));
        let _ = th.join();
        let bytes = out.lock().unwrap().clone();
        std::fs::write(dir.join(format!("{}.bin", cap.name)), &bytes).unwrap();
        let meta = json!({
            "nombre": cap.name, "programa": cap.program, "args": cap.args, "cols": COLS, "rows": ROWS,
            "home_aislado": cap.isolated_home, "grabado": format!("{:?}", std::time::SystemTime::now()),
            "puntos_de_control": checkpoints, "bytes": bytes.len(), "duracion_s": start.elapsed().as_secs_f64(),
            "entradas": cap.steps.iter().map(|(p, b)| json!({"pausa_ms": p, "bytes": vkterm_term::conformance::show(b)})).collect::<Vec<_>>(),
            "respuestas_del_terminal": responses_log.lock().unwrap().clone(),
            "respondedor": "alacritty_terminal 0.26.0 (sesgo conocido)",
            "cierre": format!("{report:?}"),
        });
        std::fs::write(dir.join(format!("{}.json", cap.name)), serde_json::to_string_pretty(&meta).unwrap()).unwrap();
        eprintln!("[grabado] {:8} {:>8} bytes, {} puntos de control", cap.name, bytes.len(), checkpoints.len());
        done.push(meta);
    }
    let _ = std::fs::remove_dir_all(&work);
    json!({"grabaciones": done})
}

fn compare(a: &Screen, b: &Screen) -> (usize, usize, Vec<Value>) {
    let (mut text, mut attr) = (0, 0);
    let mut rows = Vec::new();
    for r in 0..a.rows.min(b.rows) {
        let (ta, tb) = (a.row_text(r), b.row_text(r));
        let mut row_attr = 0;
        for c in 0..a.cols.min(b.cols) {
            let (x, y) = (a.cell(r, c), b.cell(r, c));
            if x.text != y.text || x.width != y.width {
                text += 1;
            } else if x.fg != y.fg || x.bg != y.bg || x.flags != y.flags {
                attr += 1;
                row_attr += 1;
            }
        }
        if ta != tb || row_attr > 0 {
            rows.push(json!({"fila": r, "a": ta, "b": tb, "celdas_con_atributos_distintos": row_attr}));
        }
    }
    (text, attr, rows)
}

pub fn replay(args: &[String]) -> Value {
    let dir = PathBuf::from(args.first().expect("replay <dir>"));
    let out_dir = args.get(1).map(PathBuf::from);
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().to_str()?.strip_suffix(".json").map(String::from))
        .collect();
    names.sort();
    let ws = Which::all();
    let mut results = Vec::new();
    for name in names {
        let meta: Value = serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap()).unwrap();
        let bytes = std::fs::read(dir.join(format!("{name}.bin"))).unwrap();
        let (cols, rows) = (meta["cols"].as_u64().unwrap() as u16, meta["rows"].as_u64().unwrap() as u16);
        let cps: Vec<usize> = meta["puntos_de_control"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect();
        let mut engines: Vec<_> = ws.iter().map(|w| w.make(cols, rows, 1000)).collect();
        let mut fed = 0;
        let mut cp_results = Vec::new();
        for (i, &cp) in cps.iter().enumerate() {
            let screens: Vec<Screen> = engines
                .iter_mut()
                .map(|e| {
                    e.feed(&bytes[fed..cp]);
                    let mut s = Screen::default();
                    e.snapshot(&mut s);
                    s
                })
                .collect();
            fed = cp;
            if let Some(od) = &out_dir {
                std::fs::create_dir_all(od).unwrap();
                for (w, s) in ws.iter().zip(&screens) {
                    std::fs::write(od.join(format!("{name}-{i}-{}.txt", w.key())), format!("{}\n[cursor fila {} col {}]\n", s.text(), s.cursor.row, s.cursor.col)).unwrap();
                }
            }
            if screens.len() == 2 {
                let (t, a, rows) = compare(&screens[0], &screens[1]);
                let cursor_same = screens[0].cursor == screens[1].cursor;
                cp_results.push(json!({"punto": i, "byte": cp, "celdas_texto_distinto": t, "celdas_solo_atributos": a, "cursor_igual": cursor_same,
                    "cursor": [format!("{:?}", screens[0].cursor), format!("{:?}", screens[1].cursor)], "filas": rows}));
            }
        }
        let worst = cp_results.iter().map(|c| c["celdas_texto_distinto"].as_u64().unwrap()).max().unwrap_or(0);
        let attrs = cp_results.iter().map(|c| c["celdas_solo_atributos"].as_u64().unwrap()).max().unwrap_or(0);
        let cursors = cp_results.iter().filter(|c| !c["cursor_igual"].as_bool().unwrap()).count();
        eprintln!("[M2] {name:8} {} bytes, {} puntos: máx. celdas de texto distintas {worst}, de solo atributos {attrs}, cursores distintos en {cursors}", bytes.len(), cps.len());
        results.push(json!({"captura": name, "bytes": bytes.len(), "puntos": cp_results}));
    }
    json!({"medida": "M2 reproducción de grabaciones", "motores": ws.iter().map(|w| w.key()).collect::<Vec<_>>(), "resultado": results})
}
