//! `vkterm-bench <medida> [opciones]`: el arnés común del duelo de motores.
//!
//! Cada medida escribe un JSON en stdout (para `results/`) y un resumen en stderr.

mod engines;
mod m1b;
mod replay;

use std::collections::BTreeMap;
use std::time::Instant;

use engines::{KeyEncoder, Which};
use serde_json::{Value, json};
use vkterm_term::conformance::{key_vectors, mouse_vectors, show};
use vkterm_term::screen::Screen;
use vkterm_term::width;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("");
    let out = match cmd {
        "keys" => keys(),
        "sweep" => sweep(),
        "m1b-ext" => m1b::ext_dump(),
        "m1b-cierre" => m1b::cierre(&args[1..]),
        "kitty-state" => kitty_state(),
        "mouse" => mouse(),
        "unicode" => unicode(),
        "m3-2027" => mode2027(),
        "m1-option" => option_keys(),
        "u2-coherencia" => u2_coherence(),
        "m3-tradicional" => m3_traditional(),
        "throughput" => throughput(args.get(1).map(|s| s.parse().unwrap()).unwrap_or(5)),
        "memory" => memory(args.get(1).and_then(|s| Which::parse(s)).expect("memory <motor>")),
        "replay" => replay::replay(&args[1..]),
        "record" => replay::record(&args[1..]),
        _ => {
            eprintln!("uso: vkterm-bench keys|sweep|m1b-ext|m1b-cierre <sweep.json> <ext.json>|kitty-state|mouse|unicode|m3-2027|m1-option|u2-coherencia|m3-tradicional|throughput [n]|memory <motor>|replay <dir>|record <dir> [nombre...]");
            std::process::exit(2);
        }
    };
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
}

fn engines_json() -> Value {
    Value::Array(Which::all().iter().map(|w| json!(w.make(10, 2, 0).name())).collect())
}

// ------------------------------------------------------------------ M1

fn keys() -> Value {
    let mut per_engine = serde_json::Map::new();
    for w in Which::all() {
        let mut enc = KeyEncoder::new(w);
        let (mut ok_n, mut total_n, mut ok_all, mut total_all) = (0, 0, 0, 0);
        let mut fails = Vec::new();
        for v in key_vectors() {
            let got = enc.encode(&v.ev, &v.modes);
            let pass = got == v.expect;
            total_all += 1;
            ok_all += pass as u32;
            if v.normative {
                total_n += 1;
                ok_n += pass as u32;
            }
            if !pass {
                fails.push(json!({"id": v.id, "normativo": v.normative, "fuente": v.source, "esperado": show(&v.expect), "obtenido": show(&got)}));
            }
        }
        eprintln!("[M1] {:10} normativos {ok_n}/{total_n}  todos {ok_all}/{total_all}", w.key());
        per_engine.insert(w.key().into(), json!({"normativos_ok": ok_n, "normativos": total_n, "todos_ok": ok_all, "todos": total_all, "fallos": fails}));
    }
    json!({"medida": "M1 conformidad del codificador de teclas", "motores": engines_json(), "resultado": per_engine})
}

/// M1b: barrido combinatorio; lista cada diferencia entre los dos codificadores.
fn sweep() -> Value {
    let ws = Which::all();
    if ws.len() < 2 {
        return json!({"medida": "M1b", "nota": "hace falta --features ghostty"});
    }
    let mut a = KeyEncoder::new(ws[0]);
    let mut b = KeyEncoder::new(ws[1]);
    let (mut total, mut diffs) = (0u32, Vec::new());
    let mut by_group: BTreeMap<String, u32> = BTreeMap::new();
    for c in m1b::sweep_cases() {
        let ra = a.encode(&c.ev, &c.modes);
        let rb = b.encode(&c.ev, &c.modes);
        total += 1;
        if ra != rb {
            let group = format!("{:?}/flags={}", c.code, c.flags);
            *by_group.entry(group).or_default() += 1;
            diffs.push(json!({
                "tecla": format!("{:?}", c.code), "mods": c.mods.0, "accion": format!("{:?}", c.action), "flags": c.flags, "decckm": c.app_cursor,
                ws[0].key(): show(&ra), ws[1].key(): show(&rb),
            }));
        }
    }
    eprintln!("[M1b] {} casos, {} diferencias en {} grupos", total, diffs.len(), by_group.len());
    for (g, n) in &by_group {
        eprintln!("    {g}: {n}");
    }
    json!({"medida": "M1b barrido diferencial", "casos": total, "diferencias": diffs.len(), "por_grupo": by_group, "detalle": diffs})
}

/// Seguimiento del estado Kitty en el motor (pila, pantallas principal y alternativa).
fn kitty_state() -> Value {
    let steps: Vec<(&str, &[u8], u8)> = vec![
        ("inicio", b"", 0),
        ("CSI > 1 u (push)", b"\x1b[>1u", 1),
        ("CSI > 31 u (push)", b"\x1b[>31u", 31),
        ("CSI < u (pop)", b"\x1b[<u", 1),
        ("CSI = 8 ; 2 u (set bits)", b"\x1b[=8;2u", 9),
        ("CSI = 1 ; 3 u (reset bits)", b"\x1b[=1;3u", 8),
        ("CSI = 5 u (asignar)", b"\x1b[=5u", 5),
        ("entrar en pantalla alternativa", b"\x1b[?1049h", 0),
        ("CSI > 3 u en la alternativa", b"\x1b[>3u", 3),
        ("salir de la alternativa", b"\x1b[?1049l", 5),
        ("CSI < 10 u (vaciar la pila)", b"\x1b[<10u", 0),
    ];
    let mut res = serde_json::Map::new();
    for w in Which::all() {
        let mut e = w.make(40, 10, 100);
        let mut rows = Vec::new();
        let mut ok = 0;
        for (name, bytes, expect) in &steps {
            e.feed(bytes);
            let got = e.modes().kitty_flags;
            ok += (got == *expect) as u32;
            rows.push(json!({"paso": name, "esperado": expect, "obtenido": got}));
        }
        e.feed(b"\x1b[?u");
        let mut r = Vec::new();
        e.take_responses(&mut r);
        eprintln!("[M1 estado] {:10} {ok}/{} pasos; respuesta a CSI ? u: {}", w.key(), steps.len(), show(&r));
        res.insert(w.key().into(), json!({"ok": ok, "pasos": rows.len(), "detalle": rows, "respuesta_consulta": show(&r)}));
    }
    json!({"medida": "M1 seguimiento del estado Kitty (especificación: Progressive enhancement)", "resultado": res})
}

fn mouse() -> Value {
    let mut res = serde_json::Map::new();
    for w in Which::all() {
        let mut ok = 0;
        let mut fails = Vec::new();
        let vs = mouse_vectors();
        for v in &vs {
            let mut e = w.make(80, 24, 0);
            e.resize(80, 24, 8, 16);
            let mut setup = Vec::new();
            setup.extend_from_slice(match v.modes.tracking {
                vkterm_term::mouse::MouseTracking::None => b"" as &[u8],
                vkterm_term::mouse::MouseTracking::X10 => b"\x1b[?9h",
                vkterm_term::mouse::MouseTracking::Normal => b"\x1b[?1000h",
                vkterm_term::mouse::MouseTracking::Button => b"\x1b[?1002h",
                vkterm_term::mouse::MouseTracking::Any => b"\x1b[?1003h",
            });
            if v.modes.format == vkterm_term::mouse::MouseFormat::Sgr {
                setup.extend_from_slice(b"\x1b[?1006h");
            }
            e.feed(&setup);
            let got = e.encode_mouse(&v.ev);
            if got == v.expect {
                ok += 1;
            } else {
                fails.push(json!({"id": v.id, "esperado": show(&v.expect), "obtenido": show(&got)}));
            }
        }
        eprintln!("[M1 ratón] {:10} {ok}/{}", w.key(), vs.len());
        res.insert(w.key().into(), json!({"ok": ok, "total": vs.len(), "fallos": fails}));
    }
    json!({"medida": "M1 codificador de ratón (modos puestos con DECSET en el motor)", "resultado": res})
}

// ------------------------------------------------------------------ M3

pub const UNICODE_SET: &[(&str, &str)] = &[
    ("ASCII", "a"),
    ("latino precompuesto", "é"),
    ("e + acento combinante", "e\u{301}"),
    ("ñ", "ñ"),
    ("CJK", "中"),
    ("hangul", "한"),
    ("hiragana", "あ"),
    ("katakana de ancho medio", "ｱ"),
    ("A de ancho completo", "Ａ"),
    ("emoji", "😀"),
    ("emoji + tono", "👍🏽"),
    ("familia ZWJ", "👨\u{200d}👩\u{200d}👧"),
    ("bandera arcoíris ZWJ", "🏳\u{fe0f}\u{200d}🌈"),
    ("corazón + VS16", "❤\u{fe0f}"),
    ("corazón sin selector", "❤"),
    ("emoji + VS15", "😀\u{fe0e}"),
    ("bandera regional", "🇲🇽"),
    ("keycap", "#\u{fe0f}\u{20e3}"),
    ("caja ─", "─"),
    ("caja ┼", "┼"),
    ("bloque █", "█"),
    ("Nerd Font PUA U+E0A0", "\u{e0a0}"),
    ("Nerd Font PUA U+F101", "\u{f101}"),
    ("⌘", "⌘"),
    ("flecha →", "→"),
    ("ß", "ß"),
    ("espacio de ancho cero", "\u{200b}"),
];

fn unicode() -> Value {
    let mut rows = Vec::new();
    let mut agree: BTreeMap<String, u32> = BTreeMap::new();
    for (name, g) in UNICODE_SET {
        let ours = width::grapheme_width(g);
        let mut row = serde_json::Map::new();
        row.insert("caso".into(), json!(name));
        row.insert("codepoints".into(), json!(g.chars().map(|c| format!("U+{:04X}", c as u32)).collect::<Vec<_>>().join(" ")));
        row.insert("funcion_comun".into(), json!(ours));
        for (w, mode2027) in Which::all().into_iter().flat_map(|w| [(w, false), (w, true)]) {
            let mut e = w.make(20, 3, 0);
            if mode2027 {
                // DECSET 2027: agrupación de grafemas (la usa la app Ghostty por defecto).
                e.feed(b"\x1b[?2027h");
            }
            e.feed(g.as_bytes());
            let cur = e.cursor().col;
            let mut s = Screen::default();
            e.snapshot(&mut s);
            let cell = s.cell(0, 0).clone();
            let same = cur as u8 == ours;
            let key = if mode2027 { format!("{}+2027", w.key()) } else { w.key().to_string() };
            *agree.entry(key.clone()).or_default() += same as u32;
            row.insert(key, json!({"avance_cursor": cur, "ancho_celda": cell.width, "texto_celda": cell.text.as_str(), "coincide": same}));
        }
        rows.push(Value::Object(row));
    }
    for (k, v) in &agree {
        eprintln!("[M3] {k:10} coincide con la función común en {v}/{}", UNICODE_SET.len());
    }
    json!({"medida": "M3 ancho Unicode (avance del cursor frente a la función común)", "coincidencias": agree, "total": UNICODE_SET.len(), "detalle": rows})
}

/// M3 cierre: el grafema que falla con DECSET 2027 y el estado del modo en cada momento que
/// pidió la revisión. Especificación del modo: «Terminal Unicode Core»
/// (contour-terminal/terminal-unicode-core, spec/terminal-unicode-core.tex).
fn mode2027() -> Value {
    use unicode_width::UnicodeWidthStr;
    // El grafema que falla: bytes, anchos y lo que dice cada fuente.
    let g = "😀\u{FE0E}";
    let mut failing = serde_json::Map::new();
    failing.insert("grafema".into(), json!(g));
    failing.insert("codepoints".into(), json!("U+1F600 U+FE0E"));
    failing.insert("utf8".into(), json!(g.bytes().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")));
    failing.insert("funcion_comun".into(), json!(width::grapheme_width(g)));
    failing.insert("unicode_width_str".into(), json!(UnicodeWidthStr::width(g)));
    for w in Which::all() {
        for on in [false, true] {
            let mut e = w.make(20, 3, 0);
            if on {
                e.feed(b"\x1b[?2027h");
            }
            e.feed(g.as_bytes());
            let mut s = Screen::default();
            e.snapshot(&mut s);
            let key = if on { format!("{}+2027", w.key()) } else { w.key().to_string() };
            failing.insert(key, json!({"avance_cursor": e.cursor().col, "ancho_celda": s.cell(0, 0).width}));
        }
    }

    // El estado del modo: respuesta a DECRQM y comportamiento real (avance con 👍🏽: 2 agrupado).
    let probe = "👍🏽";
    let steps: Vec<(&str, &[u8], Option<bool>, &str)> = vec![
        ("inicialización (motor recién creado)", b"", None, "la especificación no fija el valor inicial"),
        ("activación explícita CSI ? 2027 h", b"\x1b[?2027h", Some(true), "Mode Switching"),
        ("entrar en la pantalla alternativa CSI ? 1049 h", b"\x1b[?1049h", Some(true), "sin regla en la especificación; los modos DEC son globales"),
        ("salir de la pantalla alternativa CSI ? 1049 l", b"\x1b[?1049l", Some(true), "ídem"),
        ("reset completo RIS (ESC c)", b"\x1bc", Some(false), "Terminal Reset: «hard reset (RIS) will reset the mode»"),
        ("reactivar", b"\x1b[?2027h", Some(true), "Mode Switching"),
        ("reset suave DECSTR (CSI ! p)", b"\x1b[!p", Some(false), "Terminal Reset: «Soft reset (DECSTR) … will reset the mode»"),
        ("reactivar", b"\x1b[?2027h", Some(true), "Mode Switching"),
        ("guardar el modo XTSAVE (CSI ? 2027 s)", b"\x1b[?2027s", Some(true), "xterm: guardar no cambia el modo"),
        ("desactivación explícita CSI ? 2027 l", b"\x1b[?2027l", Some(false), "Mode Switching"),
        ("restaurar el modo XTRESTORE (CSI ? 2027 r)", b"\x1b[?2027r", Some(true), "xterm: vuelve el valor guardado (activado)"),
        ("desactivar dentro de la alternativa", b"\x1b[?1049h\x1b[?2027l", Some(false), "Mode Switching"),
        ("salir de la alternativa tras desactivar dentro", b"\x1b[?1049l", Some(false), "los modos DEC son globales: sigue desactivado"),
    ];
    let mut res = serde_json::Map::new();
    for w in Which::all() {
        let mut e = w.make(20, 3, 0);
        let mut rows = Vec::new();
        let mut ok = 0;
        for (name, bytes, expect, why) in &steps {
            e.feed(bytes);
            let mut r = Vec::new();
            e.take_responses(&mut r);
            e.feed(b"\x1b[?2027$p");
            r.clear();
            e.take_responses(&mut r);
            let reply = String::from_utf8_lossy(&r).to_string();
            let ps = reply.strip_prefix("\x1b[?2027;").and_then(|s| s.strip_suffix("$y")).and_then(|s| s.parse::<u8>().ok());
            e.feed(b"\x1b[H\x1b[2K");
            e.feed(probe.as_bytes());
            let adv = e.cursor().col;
            e.feed(b"\x1b[H\x1b[2K");
            let grouped = adv == 2;
            let pass = expect.map(|x| x == grouped);
            ok += (pass == Some(true)) as u32;
            rows.push(json!({"paso": name, "esperado_agrupa": expect, "fuente": why, "decrqm": show(&r), "decrqm_ps": ps, "avance_👍🏽": adv, "agrupa": grouped, "cumple": pass}));
        }
        let checked = steps.iter().filter(|s| s.2.is_some()).count();
        eprintln!("[M3 2027] {:10} {ok}/{checked} pasos como se esperaba", w.key());
        for r in &rows {
            eprintln!("    {:48} DECRQM {:18} avance {}  {}", r["paso"].as_str().unwrap(), r["decrqm"].as_str().unwrap(), r["avance_👍🏽"], match r["cumple"].as_bool() { Some(true) => "ok", Some(false) => "NO", None => "-" });
        }
        res.insert(w.key().into(), json!({"cumplen": ok, "comprobados": checked, "pasos": rows}));
    }
    json!({
        "medida": "M3 cierre: grafema discrepante y estado de DECSET 2027",
        "nota_decrqm": "Respuesta CSI ? 2027 ; Ps $ y: Ps 1 activado, 2 desactivado, 0 no reconocido, 3/4 fijo",
        "grafema_que_falla": failing,
        "estado_2027": res,
    })
}

// ------------------------------------------------------------------ M5

fn corpus(kind: &str) -> Vec<u8> {
    let mut v = Vec::new();
    let mut i: u32 = 0;
    match kind {
        "ascii" => {
            while v.len() < 64 << 20 {
                let c = b'!' + (i % 90) as u8;
                v.extend(std::iter::repeat_n(c, 79));
                v.extend_from_slice(b"\r\n");
                i += 1;
            }
        }
        "sgr" => {
            while v.len() < 32 << 20 {
                for col in 0..40u32 {
                    v.extend_from_slice(format!("\x1b[38;5;{};48;5;{}m{}", (i + col) % 256, (i * 7 + col) % 256, (b'a' + (col % 26) as u8) as char).as_bytes());
                }
                v.extend_from_slice(b"\x1b[0m\r\n");
                i += 1;
            }
        }
        _ => {
            let line = "año ñandú 中文字 한국어 😀👍🏽 e\u{301} ─│┌┐ αβγ ¿qué? 🇲🇽\r\n";
            while v.len() < 32 << 20 {
                v.extend_from_slice(line.as_bytes());
            }
        }
    }
    v
}

fn throughput(runs: usize) -> Value {
    let mut res = serde_json::Map::new();
    for kind in ["ascii", "sgr", "unicode"] {
        let data = corpus(kind);
        let mut per = serde_json::Map::new();
        for w in Which::all() {
            let mut speeds = Vec::new();
            for _ in 0..runs {
                let mut e = w.make(120, 40, 10_000);
                let t = Instant::now();
                for chunk in data.chunks(64 * 1024) {
                    e.feed(chunk);
                }
                let secs = t.elapsed().as_secs_f64();
                speeds.push(data.len() as f64 / secs / 1e6);
            }
            speeds.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let median = speeds[speeds.len() / 2];
            eprintln!("[M5] {kind:8} {:10} mediana {median:8.1} MB/s  ({runs} corridas: {:?})", w.key(), speeds.iter().map(|s| (s * 10.0).round() / 10.0).collect::<Vec<_>>());
            per.insert(w.key().into(), json!({"mediana_mb_s": median, "corridas_mb_s": speeds}));
        }
        res.insert(kind.into(), json!({"bytes": data.len(), "motores": per}));
    }
    json!({"medida": "M5 rendimiento (120x40, scrollback 10 000, trozos de 64 KiB)", "perfil": if cfg!(debug_assertions) {"debug"} else {"release"}, "resultado": res})
}

// ------------------------------------------------------------------ M6

fn rss_kib() -> u64 {
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().expect("ps");
    String::from_utf8_lossy(&out.stdout).trim().parse().unwrap_or(0)
}

fn memory(w: Which) -> Value {
    let line: Vec<u8> = {
        let mut l: Vec<u8> = (0..80).map(|i| b'a' + (i % 26) as u8).collect();
        l.extend_from_slice(b"\r\n");
        l
    };
    let mut e = w.make(80, 24, 20_000);
    for _ in 0..1_000 {
        e.feed(&line);
    }
    let rss0 = rss_kib();
    let sb0 = e.scrollback_rows();
    for _ in 0..10_000 {
        e.feed(&line);
    }
    let rss1 = rss_kib();
    let sb1 = e.scrollback_rows();
    let delta_mib = (rss1 as f64 - rss0 as f64) / 1024.0;
    eprintln!("[M6] {:10} RSS {rss0} KiB → {rss1} KiB (Δ {delta_mib:.1} MiB) con scrollback {sb0} → {sb1} filas", w.key());
    json!({"medida": "M6 memoria por 10 000 líneas de 80 columnas", "motor": w.key(), "rss_kib_tras_calentamiento": rss0, "rss_kib_final": rss1, "delta_mib": delta_mib, "scrollback_filas": [sb0, sb1]})
}

// ------------------------------------------------------------------ Fase 1A-V

/// Teclas del español ISO de macOS que escriben con ⌥ (filas 1-2 de U1): tecla física,
/// texto y lo que da sin modificadores (`None` en las teclas muertas, como lo entrega
/// iced). La correspondencia se confirma con el registro de la prueba física.
#[cfg(feature = "ghostty")]
const OPTION_KEYS: &[(vkterm_term::Code, &str, Option<char>)] = {
    use vkterm_term::Code;
    &[
        (Code::Digit(2), "@", Some('2')),
        (Code::Digit(3), "#", Some('3')),
        (Code::BracketLeft, "[", None),
        (Code::BracketRight, "]", Some('+')),
        (Code::Quote, "{", None),
        (Code::Backslash, "}", Some('ç')),
        (Code::IntlBackslash, "\\", Some('º')),
        (Code::Digit(1), "|", Some('1')),
        (Code::Semicolon, "~", Some('ñ')),
        (Code::Key('e'), "€", Some('e')),
    ]
};

/// Tecla, modificadores (1 = ninguno) y texto asociado de una secuencia `CSI … u|~|letra`.
#[cfg(feature = "ghostty")]
fn csi_fields(b: &[u8]) -> Option<(u32, u32, Vec<u32>)> {
    let s = std::str::from_utf8(b).ok()?.strip_prefix("\x1b[")?;
    let body = s.get(..s.len().checked_sub(1)?)?;
    let mut f = body.split(';');
    let key = f.next()?.split(':').next()?.parse().unwrap_or(1);
    let mods = match f.next().and_then(|m| m.split(':').next()).filter(|m| !m.is_empty()) {
        Some(m) => m.parse().ok()?,
        None => 1,
    };
    let text = f.next().map(|t| t.split(':').filter_map(|c| c.parse().ok()).collect()).unwrap_or_default();
    Some((key, mods, text))
}

/// ⌥ llega como Alt: prefijo ESC en legacy, o el bit de Alt en los modificadores del CSI.
#[cfg(feature = "ghostty")]
fn carries_alt(b: &[u8]) -> bool {
    (b.len() >= 2 && b[0] == 0x1b && b[1] != b'[') || csi_fields(b).is_some_and(|(_, m, _)| m.saturating_sub(1) & 2 != 0)
}

/// ¿Llega al PTY el texto que escribió ⌥? Con 0 y 1 son los bytes del texto; con 24 y 31
/// va como texto asociado; la bandera 8 sola no lo envía y la 16 sin la 8 no está definida.
#[cfg(feature = "ghostty")]
fn text_verdict(b: &[u8], text: &str, flags: u8) -> &'static str {
    let cps: Vec<u32> = text.chars().map(|c| c as u32).collect();
    match flags {
        0 | 1 if b == text.as_bytes() => "llega",
        0 | 1 => "se pierde",
        16 if b == text.as_bytes() => "llega (16 sin 8: sin definir en la especificación)",
        16 => "no llega (16 sin 8: sin definir en la especificación)",
        8 => "sin texto por especificación (bandera 8 sin la 16)",
        _ => match csi_fields(b) {
            Some((_, _, t)) if t == cps => "llega (texto asociado)",
            _ => "se pierde",
        },
    }
}

/// ⌥ que escribe texto (consumido) y ⌥ que no escribe (←, →, ⌫, b, f), con el codificador propio
/// y con el de libghostty-vt con OPTION_AS_ALT a TRUE y a FALSE.
#[cfg(feature = "ghostty")]
fn option_keys() -> Value {
    use vkterm_engine_ghostty::GhosttyEngine;
    use vkterm_term::encode::{EncoderModes, encode};
    use vkterm_term::{Action, Code, KeyEvent, Mods};

    const FLAGS: [u8; 6] = [0, 1, 8, 16, 24, 31];
    const ENCODERS: [&str; 3] = ["propio", "libghostty-vt OPTION_AS_ALT=TRUE", "libghostty-vt OPTION_AS_ALT=FALSE"];
    let mut g = GhosttyEngine::new(80, 24, 0);
    let mut encode3 = |ev: &KeyEvent, flags: u8| -> [Vec<u8>; 3] {
        let own = encode(ev, &EncoderModes { app_cursor: false, app_keypad: false, kitty_flags: flags });
        g.set_option_as_alt(true);
        let t = g.encode_key_with(ev, false, flags);
        g.set_option_as_alt(false);
        let f = g.encode_key_with(ev, false, flags);
        [own, t, f]
    };
    let mut summary: BTreeMap<&str, BTreeMap<String, u32>> = BTreeMap::new();
    let mut cases = Vec::new();

    for &(code, text, unshifted) in OPTION_KEYS {
        let ev = KeyEvent { code, mods: Mods::ALT, consumed: Mods::ALT, text: Some(text.into()), unshifted, shifted: None, action: Action::Press, composing: false };
        for flags in FLAGS {
            let outs = encode3(&ev, flags);
            let mut row = serde_json::Map::new();
            row.insert("grupo".into(), json!("⌥ consumido (escribe texto)"));
            row.insert("tecla".into(), json!(format!("{code:?}")));
            row.insert("texto".into(), json!(text));
            row.insert("banderas".into(), json!(flags));
            for (name, b) in ENCODERS.iter().zip(&outs) {
                let v = text_verdict(b, text, flags);
                *summary.entry(name).or_default().entry(format!("texto: {v}")).or_default() += 1;
                row.insert((*name).into(), json!({"bytes": show(b), "veredicto": v, "alt_informado": carries_alt(b)}));
            }
            cases.push(Value::Object(row));
        }
    }
    for code in [Code::ArrowLeft, Code::ArrowRight, Code::Backspace, Code::Key('b'), Code::Key('f')] {
        let ev = if code.base_layout_char().is_some() { KeyEvent::us(code, Mods::ALT) } else { KeyEvent::named(code, Mods::ALT) };
        for flags in FLAGS {
            let outs = encode3(&ev, flags);
            let mut row = serde_json::Map::new();
            row.insert("grupo".into(), json!("⌥ sin consumir (no escribe)"));
            row.insert("tecla".into(), json!(format!("{code:?}")));
            row.insert("banderas".into(), json!(flags));
            for (name, b) in ENCODERS.iter().zip(&outs) {
                let v = if carries_alt(b) { "⌥ llega como Alt" } else { "⌥ se pierde" };
                *summary.entry(name).or_default().entry(format!("control: {v}")).or_default() += 1;
                row.insert((*name).into(), json!({"bytes": show(b), "veredicto": v}));
            }
            cases.push(Value::Object(row));
        }
    }
    for (name, counts) in &summary {
        eprintln!("[⌥] {name}");
        for (v, n) in counts {
            eprintln!("      {n:3}  {v}");
        }
    }
    json!({
        "medida": "1A-V ⌥ de macOS: texto escrito con ⌥ y ⌥ como Alt, codificador propio frente a libghostty-vt",
        "teclado": "español ISO; correspondencia tecla física → carácter a confirmar con el registro de U1",
        "banderas": FLAGS,
        "resumen": summary,
        "casos": cases,
    })
}

#[cfg(not(feature = "ghostty"))]
fn option_keys() -> Value {
    json!({"medida": "1A-V ⌥ de macOS", "nota": "hace falta --features ghostty"})
}

/// Motores con y sin 2027: alacritty_terminal no lo reconoce, así que solo va sin él.
fn variants_2027() -> Vec<(Which, bool, String)> {
    Which::all()
        .into_iter()
        .flat_map(|w| match w {
            Which::Alacritty => vec![(w, false, format!("{} (sin soporte de 2027)", w.key()))],
            #[cfg(feature = "ghostty")]
            Which::Ghostty => vec![(w, false, format!("{} sin 2027", w.key())), (w, true, format!("{} con 2027", w.key()))],
        })
        .collect()
}

/// U2 automático: `x<grafema>y` en cada motor. Compara las celdas que ocupa el grafema en la
/// rejilla del motor (columna de la «y» − 1; sin 2027 un grafema puede repartirse en varias
/// celdas), las que le da el plan de dibujo de las dos interfaces, el avance del cursor, la
/// función común y lo que devuelve seleccionar y copiar esas celdas.
fn u2_coherence() -> Value {
    use vkterm_core::{CellPos, Selection};
    use vkterm_session::render::{self, Frame};

    let mut rows = Vec::new();
    let mut coherent: BTreeMap<String, u32> = BTreeMap::new();
    for (name, g) in UNICODE_SET {
        let func = width::grapheme_width(g) as u16;
        let mut row = serde_json::Map::new();
        row.insert("caso".into(), json!(name));
        row.insert("codepoints".into(), json!(g.chars().map(|c| format!("U+{:04X}", c as u32)).collect::<Vec<_>>().join(" ")));
        row.insert("funcion_comun".into(), json!(func));
        for (w, on, key) in variants_2027() {
            let mut e = w.make(20, 3, 0);
            if on {
                e.feed(b"\x1b[?2027h");
            }
            e.feed(format!("x{g}y").as_bytes());
            let mut s = Screen::default();
            e.snapshot(&mut s);
            let motor_y = (0..s.cols).find(|&c| s.cell(0, c).text == "y");
            let motor = motor_y.map_or(0, |c| c.saturating_sub(1));
            let single_cell = s.cell(0, 1).text == *g;
            let cursor = e.cursor().col.saturating_sub(2);
            let mut f = Frame::default();
            render::plan(&s, true, None, &mut f);
            let y_col = f.runs.iter().filter(|r| r.row == 0).find_map(|r| {
                if r.ascii || r.text.chars().count() == r.cells as usize {
                    r.text.chars().position(|c| c == 'y').map(|i| r.col + i as u16)
                } else {
                    (r.text == "y").then_some(r.col)
                }
            });
            let plan = y_col.map(|c| c.saturating_sub(1));
            // Sin celdas propias (ancho 0) el grafema va en la celda de la «x»: se copia esa.
            let (sel, expected) = if motor == 0 {
                (Selection { pane: 0, anchor: CellPos { row: 0, col: 0 }, head: CellPos { row: 0, col: 0 } }, format!("x{g}"))
            } else {
                (Selection { pane: 0, anchor: CellPos { row: 0, col: 1 }, head: CellPos { row: 0, col: motor } }, g.to_string())
            };
            let copied = vkterm_session::selection_text(&s, &sel);
            let ok = motor_y.is_some() && plan == Some(motor) && cursor == motor && copied == expected;
            *coherent.entry(key.clone()).or_default() += ok as u32;
            row.insert(
                key,
                json!({
                    "celdas_motor": motor,
                    "grafema_en_una_celda": single_cell,
                    "celdas_plan_de_dibujo": plan,
                    "avance_cursor": cursor,
                    "copia": copied,
                    "copia_igual": copied == expected,
                    "coherente": ok,
                    "funcion_comun_igual_al_motor": func == motor,
                }),
            );
        }
        rows.push(Value::Object(row));
    }
    for (k, v) in &coherent {
        eprintln!("[U2] {k:32} motor = plan = cursor = copia en {v}/{}", UNICODE_SET.len());
    }
    json!({
        "medida": "U2 automático: motor, plan de dibujo, cursor y copia por grafema (x<grafema>y)",
        "nota": "La selección cubre las celdas del grafema en el motor (columnas 1 a la de la «y» − 1); con 0 celdas, la de la «x», y se espera «x» + grafema. El dibujo real del glifo en pantalla es la parte visual de U2, física",
        "coherentes": coherent,
        "total": UNICODE_SET.len(),
        "detalle": rows,
    })
}

unsafe extern "C" {
    fn wcwidth(c: libc::wchar_t) -> libc::c_int;
}

/// Efecto de 2027 (MODE_DEFAULT) en las aplicaciones que calculan anchos carácter a
/// carácter: dónde deja el cursor el motor frente a la suma de wcwidth(3) de macOS y de
/// `unicode-width` por carácter. Cada desfase es una columna en la que esa aplicación
/// creerá que está el cursor sin estarlo.
fn m3_traditional() -> Value {
    use unicode_width::UnicodeWidthChar;

    unsafe { libc::setlocale(libc::LC_CTYPE, c"en_US.UTF-8".as_ptr()) };
    let mut rows = Vec::new();
    let mut offsets: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (name, g) in UNICODE_SET {
        let wc: i32 = g.chars().map(|c| unsafe { wcwidth(c as libc::wchar_t) }.max(0)).sum();
        let uw: usize = g.chars().map(|c| UnicodeWidthChar::width(c).unwrap_or(0)).sum();
        let mut row = serde_json::Map::new();
        row.insert("caso".into(), json!(name));
        row.insert("codepoints".into(), json!(g.chars().map(|c| format!("U+{:04X}", c as u32)).collect::<Vec<_>>().join(" ")));
        row.insert("wcwidth_macos_por_caracter".into(), json!(wc));
        row.insert("unicode_width_por_caracter".into(), json!(uw));
        for (w, on, key) in variants_2027() {
            let mut e = w.make(20, 3, 0);
            if on {
                e.feed(b"\x1b[?2027h");
            }
            e.feed(g.as_bytes());
            let adv = e.cursor().col as i32;
            if adv != wc {
                offsets.entry(key.clone()).or_default().push(format!("{name}: motor {adv}, wcwidth {wc}"));
            }
            row.insert(key, json!({"avance_cursor": adv, "desfase_frente_a_wcwidth": adv - wc, "desfase_frente_a_unicode_width": adv - uw as i32}));
        }
        rows.push(Value::Object(row));
    }
    for (k, v) in &offsets {
        eprintln!("[M3 tradicional] {k:32} {} grafemas con desfase frente a wcwidth: {}", v.len(), v.join("; "));
    }
    json!({
        "medida": "M3 tradicional: avance del cursor del motor frente a anchos sumados carácter a carácter",
        "metodo": "wcwidth(3) de macOS con LC_CTYPE=en_US.UTF-8 (−1 cuenta 0) y unicode-width carácter a carácter; 2027 activado con CSI ? 2027 h (mientras está activo da el mismo ancho que con MODE_DEFAULT)",
        "desfases_frente_a_wcwidth": offsets,
        "detalle": rows,
    })
}
