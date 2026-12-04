//! Vectores de conformidad del codificador (M1 del plan).
//!
//! Cada vector cita la parte de la especificación Kitty
//! (<https://sw.kovidgoyal.net/kitty/keyboard-protocol/>, 22-11-2026) o de xterm ctlseqs
//! de la que sale. `normative = false` marca los casos en que el texto admite más de una
//! lectura: se registran, pero no cuentan para el 100 %.

use crate::encode::EncoderModes;
use crate::key::{Action, Code, KeyEvent, Mods};
use crate::mouse::{MouseAction, MouseButton, MouseEvent, MouseFormat, MouseModes, MouseTracking};

pub struct KeyVector {
    pub id: String,
    pub source: &'static str,
    pub normative: bool,
    pub ev: KeyEvent,
    pub modes: EncoderModes,
    pub expect: Vec<u8>,
}

pub struct MouseVector {
    pub id: String,
    pub source: &'static str,
    pub ev: MouseEvent,
    pub modes: MouseModes,
    pub expect: Vec<u8>,
}

const S: Mods = Mods::SHIFT;
const A: Mods = Mods::ALT;
const C: Mods = Mods::CTRL;
const N: Mods = Mods::NONE;

fn modes(kitty: u8) -> EncoderModes {
    EncoderModes { app_cursor: false, app_keypad: false, kitty_flags: kitty }
}

fn mods_name(m: Mods) -> String {
    let mut v = Vec::new();
    if m.contains(Mods::CTRL) {
        v.push("ctrl");
    }
    if m.contains(Mods::ALT) {
        v.push("alt");
    }
    if m.contains(Mods::SHIFT) {
        v.push("shift");
    }
    if m.contains(Mods::SUPER) {
        v.push("super");
    }
    if m.contains(Mods::CAPS_LOCK) {
        v.push("caps");
    }
    if v.is_empty() { "plain".into() } else { v.join("+") }
}

pub fn key_vectors() -> Vec<KeyVector> {
    let mut v = Vec::new();
    let mut push = |id: String, source: &'static str, normative: bool, ev: KeyEvent, m: EncoderModes, expect: &[u8]| {
        v.push(KeyVector { id, source, normative, ev, modes: m, expect: expect.to_vec() });
    };

    // «Legacy text keys» → «Example encodings» (las teclas i, 3 y ;).
    let combos = [N, S, A, C, S | A, A | C, C | S];
    let table: [(Code, [&[u8]; 7]); 3] = [
        (Code::Key('i'), [b"i", b"I", b"\x1bi", b"\t", b"\x1bI", b"\x1b\t", b"\x1b[105;6u"]),
        (Code::Digit(3), [b"3", b"#", b"\x1b3", b"\x1b", b"\x1b#", b"\x1b\x1b", b"\x1b[51;6u"]),
        (Code::Semicolon, [b";", b":", b"\x1b;", b";", b"\x1b:", b"\x1b;", b"\x1b[59;6u"]),
    ];
    for (code, outs) in table {
        for (m, out) in combos.iter().zip(outs) {
            let ev = KeyEvent::us(code, *m);
            let name = format!("legacy/texto/{}/{}", code.base_layout_char().unwrap(), mods_name(*m));
            push(name, "Legacy text keys — Example encodings", true, ev, modes(0), out);
        }
    }

    // «C0 controls»: Enter, Escape, Backspace, Tab y Space con 7 combinaciones.
    let c0_combos = [N, C, A, S, C | S, A | S, C | A];
    let c0: [(Code, [&[u8]; 7]); 5] = [
        (Code::Enter, [b"\r", b"\r", b"\x1b\r", b"\r", b"\r", b"\x1b\r", b"\x1b\r"]),
        (Code::Escape, [b"\x1b", b"\x1b", b"\x1b\x1b", b"\x1b", b"\x1b", b"\x1b\x1b", b"\x1b\x1b"]),
        (Code::Backspace, [b"\x7f", b"\x08", b"\x1b\x7f", b"\x7f", b"\x08", b"\x1b\x7f", b"\x1b\x08"]),
        (Code::Tab, [b"\t", b"\t", b"\x1b\t", b"\x1b[Z", b"\x1b[Z", b"\x1b\x1b[Z", b"\x1b\t"]),
        (Code::Space, [b" ", b"\x00", b"\x1b ", b" ", b"\x00", b"\x1b ", b"\x1b\x00"]),
    ];
    for (code, outs) in c0 {
        for (m, out) in c0_combos.iter().zip(outs) {
            let ev = if code == Code::Space { KeyEvent::us(code, *m) } else { KeyEvent::named(code, *m) };
            push(format!("legacy/c0/{code:?}/{}", mods_name(*m)), "Legacy functional keys — C0 controls", true, ev, modes(0), out);
        }
    }

    // «Legacy functional encoding», sin modificadores.
    let funcs: [(Code, &[u8], Option<&[u8]>); 22] = [
        (Code::Insert, b"\x1b[2~", None),
        (Code::Delete, b"\x1b[3~", None),
        (Code::PageUp, b"\x1b[5~", None),
        (Code::PageDown, b"\x1b[6~", None),
        (Code::ArrowUp, b"\x1b[A", Some(b"\x1bOA")),
        (Code::ArrowDown, b"\x1b[B", Some(b"\x1bOB")),
        (Code::ArrowRight, b"\x1b[C", Some(b"\x1bOC")),
        (Code::ArrowLeft, b"\x1b[D", Some(b"\x1bOD")),
        (Code::Home, b"\x1b[H", Some(b"\x1bOH")),
        (Code::End, b"\x1b[F", Some(b"\x1bOF")),
        (Code::F(1), b"\x1bOP", None),
        (Code::F(2), b"\x1bOQ", None),
        (Code::F(3), b"\x1bOR", None),
        (Code::F(4), b"\x1bOS", None),
        (Code::F(5), b"\x1b[15~", None),
        (Code::F(6), b"\x1b[17~", None),
        (Code::F(7), b"\x1b[18~", None),
        (Code::F(8), b"\x1b[19~", None),
        (Code::F(9), b"\x1b[20~", None),
        (Code::F(10), b"\x1b[21~", None),
        (Code::F(11), b"\x1b[23~", None),
        (Code::F(12), b"\x1b[24~", None),
    ];
    for (code, normal, app) in funcs {
        push(format!("legacy/func/{code:?}"), "Legacy functional encoding", true, KeyEvent::named(code, N), modes(0), normal);
        if let Some(app) = app {
            let m = EncoderModes { app_cursor: true, ..modes(0) };
            push(format!("legacy/func/{code:?}/DECCKM"), "Legacy functional encoding (cursor key mode)", true, KeyEvent::named(code, N), m, app);
        }
    }
    // Con modificadores: «The third form becomes the second form when modifiers are present».
    let with_mods: [(Code, Mods, &[u8]); 8] = [
        (Code::ArrowUp, C, b"\x1b[1;5A"),
        (Code::ArrowLeft, S, b"\x1b[1;2D"),
        (Code::Home, C | S, b"\x1b[1;6H"),
        (Code::End, A, b"\x1b[1;3F"),
        (Code::F(1), C, b"\x1b[1;5P"),
        (Code::F(5), C, b"\x1b[15;5~"),
        (Code::Delete, A, b"\x1b[3;3~"),
        (Code::PageDown, S, b"\x1b[6;2~"),
    ];
    for (code, m, out) in with_mods {
        push(format!("legacy/func/{code:?}/{}", mods_name(m)), "Legacy functional keys (modifier forms)", true, KeyEvent::named(code, m), modes(0), out);
        let am = EncoderModes { app_cursor: true, ..modes(0) };
        if matches!(code, Code::ArrowUp | Code::ArrowLeft | Code::Home | Code::End) {
            push(format!("legacy/func/{code:?}/{}/DECCKM", mods_name(m)), "Legacy functional keys (cursor key form only without modifiers)", true, KeyEvent::named(code, m), am, out);
        }
    }
    push("legacy/func/F3/ctrl".into(), "F3 con modificadores: la forma 2 no lista R", false, KeyEvent::named(Code::F(3), C), modes(0), b"\x1b[13;5~");

    // ---- Kitty, bandera 1 (disambiguate).
    let d = modes(1);
    push("kitty1/esc".into(), "Disambiguate: Esc", true, KeyEvent::named(Code::Escape, N), d, b"\x1b[27u");
    push("kitty1/ctrl+c".into(), "Disambiguate: ctrl+key", true, KeyEvent::us(Code::Key('c'), C), d, b"\x1b[99;5u");
    push("kitty1/alt+[".into(), "Disambiguate: alt+[", true, KeyEvent::us(Code::BracketLeft, A), d, b"\x1b[91;3u");
    push("kitty1/ctrl+alt+a".into(), "Disambiguate: ctrl+alt+key", true, KeyEvent::us(Code::Key('a'), C | A), d, b"\x1b[97;7u");
    push("kitty1/shift+alt+a".into(), "Disambiguate: shift+alt+key", true, KeyEvent::us(Code::Key('a'), S | A), d, b"\x1b[97;4u");
    push("kitty1/ctrl+shift+a".into(), "Key codes: ctrl+shift+a es 97, nunca 65", true, KeyEvent::us(Code::Key('a'), C | S), d, b"\x1b[97;6u");
    push("kitty1/a".into(), "Overview: el texto se envía como UTF-8", true, KeyEvent::us(Code::Key('a'), N), d, b"a");
    push("kitty1/shift+a".into(), "Overview: el texto se envía como UTF-8", true, KeyEvent::us(Code::Key('a'), S), d, b"A");
    push("kitty1/enter".into(), "Disambiguate: Enter sigue como legacy", true, KeyEvent::named(Code::Enter, N), d, b"\r");
    push("kitty1/tab".into(), "Disambiguate: Tab sigue como legacy", true, KeyEvent::named(Code::Tab, N), d, b"\t");
    push("kitty1/backspace".into(), "Disambiguate: Backspace sigue como legacy", true, KeyEvent::named(Code::Backspace, N), d, b"\x7f");
    push("kitty1/shift+enter".into(), "⇧Enter: el texto no dice si la excepción de Enter cubre los modificadores", false, KeyEvent::named(Code::Enter, S), d, b"\x1b[13;2u");
    push("kitty1/ctrl+enter".into(), "⌃Enter (misma ambigüedad)", false, KeyEvent::named(Code::Enter, C), d, b"\x1b[13;5u");
    push("kitty1/shift+tab".into(), "⇧Tab (misma ambigüedad)", false, KeyEvent::named(Code::Tab, S), d, b"\x1b[9;2u");
    push("kitty1/F1".into(), "Disambiguate: sin texto, solo CSI … u o CSI 1;m [~ABCDEFHPQS]", true, KeyEvent::named(Code::F(1), N), d, b"\x1b[P");
    push("kitty1/F3".into(), "Functional key codes: F3 = 13 ~", true, KeyEvent::named(Code::F(3), N), d, b"\x1b[13~");
    push("kitty1/up".into(), "Disambiguate: CSI A", true, KeyEvent::named(Code::ArrowUp, N), d, b"\x1b[A");
    push("kitty1/ctrl+up".into(), "Disambiguate: CSI 1;m A", true, KeyEvent::named(Code::ArrowUp, C), d, b"\x1b[1;5A");
    push("kitty1/F13".into(), "Functional key codes: F13 = 57376 u", true, KeyEvent::named(Code::F(13), N), d, b"\x1b[57376u");
    push("kitty1/kp-enter".into(), "Disambiguate: teclas del teclado numérico sin texto, CSI u", true, KeyEvent::named(Code::NumpadEnter, N), d, b"\x1b[57414u");
    let mut caps_a = KeyEvent::us(Code::Key('a'), Mods::CAPS_LOCK);
    caps_a.text = Some("A".into());
    push("kitty1/caps+a".into(), "Disambiguate: los bloqueos no se informan en teclas de texto", true, caps_a.clone(), d, b"A");
    push("kitty1/shift-solo".into(), "Las teclas modificadoras solas solo con la bandera 8", true, KeyEvent::named(Code::ShiftLeft, S), d, b"");

    // ---- Banderas 1 + 2 (event types).
    let e = modes(3);
    push("kitty3/esc-soltar".into(), "Event types: soltar = :3", true, KeyEvent::named(Code::Escape, N).with_action(Action::Release), e, b"\x1b[27;1:3u");
    push("kitty3/esc-repetir".into(), "Event types: repetir = :2", true, KeyEvent::named(Code::Escape, N).with_action(Action::Repeat), e, b"\x1b[27;1:2u");
    push("kitty3/a-soltar".into(), "Event types: las teclas de texto no informan eventos sin la bandera 8", true, KeyEvent::us(Code::Key('a'), N).with_action(Action::Release), e, b"");
    push("kitty3/a-repetir".into(), "Event types: las teclas de texto no informan eventos sin la bandera 8", true, KeyEvent::us(Code::Key('a'), N).with_action(Action::Repeat), e, b"a");
    push("kitty3/enter-soltar".into(), "Report event types: Enter sin soltar salvo con la bandera 8", true, KeyEvent::named(Code::Enter, N).with_action(Action::Release), e, b"");
    push("kitty3/up-soltar".into(), "Event types en la forma CSI 1;m X", true, KeyEvent::named(Code::ArrowUp, N).with_action(Action::Release), e, b"\x1b[1;1:3A");
    push("kitty3/ctrl+a-soltar".into(), "Event types", true, KeyEvent::us(Code::Key('a'), C).with_action(Action::Release), e, b"\x1b[97;5:3u");
    push("kitty1/esc-soltar-sin-bandera-2".into(), "Sin la bandera 2 no hay soltar", true, KeyEvent::named(Code::Escape, N).with_action(Action::Release), d, b"");

    // ---- Bandera 8 (todo como escape).
    let all = modes(8);
    push("kitty8/a".into(), "Report all keys as escape codes", true, KeyEvent::us(Code::Key('a'), N), all, b"\x1b[97u");
    push("kitty8/shift+a".into(), "Report all keys: código sin ⇧ + modificadores", true, KeyEvent::us(Code::Key('a'), S), all, b"\x1b[97;2u");
    push("kitty8/enter".into(), "Report all keys: también Enter", true, KeyEvent::named(Code::Enter, N), all, b"\x1b[13u");
    push("kitty8/tab".into(), "Report all keys: también Tab", true, KeyEvent::named(Code::Tab, N), all, b"\x1b[9u");
    push("kitty8/backspace".into(), "Report all keys: también Backspace", true, KeyEvent::named(Code::Backspace, N), all, b"\x1b[127u");
    // Las interfaces informan los modificadores tal como quedan tras el evento (⇧ ya
    // pulsado al pulsarlo, ya suelto al soltarlo).
    push("kitty8/shift-izq".into(), "Report all keys: modificadores; el bit se pone al pulsar", true, KeyEvent::named(Code::ShiftLeft, S), all, b"\x1b[57441;2u");
    push("kitty8/caps+a".into(), "Modifiers: el bit del bloqueo activo se informa", true, caps_a, all, b"\x1b[97;65u");
    let ae = modes(10);
    push("kitty10/shift-izq-soltar".into(), "Modifiers: al soltar el bit se quita", true, KeyEvent::named(Code::ShiftLeft, N).with_action(Action::Release), ae, b"\x1b[57441;1:3u");
    push("kitty10/a-soltar".into(), "Report all keys + event types", true, KeyEvent::us(Code::Key('a'), N).with_action(Action::Release), ae, b"\x1b[97;1:3u");
    push("kitty10/enter-soltar".into(), "Report all keys: Enter sí informa soltar", true, KeyEvent::named(Code::Enter, N).with_action(Action::Release), ae, b"\x1b[13;1:3u");

    // ---- Banderas 8 + 16 (texto asociado).
    let t = modes(24);
    push("kitty24/shift+a".into(), "Text as code points: shift+a -> CSI 97;2;65 u", true, KeyEvent::us(Code::Key('a'), S), t, b"\x1b[97;2;65u");
    push("kitty24/a".into(), "Texto sin modificadores: ¿campo vacío o 1?", false, KeyEvent::us(Code::Key('a'), N), t, b"\x1b[97;;97u");

    // ---- Banderas 1 + 4 (teclas alternativas).
    let alt = modes(5);
    push("kitty5/ctrl+shift+a".into(), "Report alternate keys: tecla con ⇧ solo si hay ⇧", true, KeyEvent::us(Code::Key('a'), C | S), alt, b"\x1b[97:65;6u");
    push("kitty5/ctrl+a".into(), "Report alternate keys: sin ⇧ no hay tecla con ⇧", true, KeyEvent::us(Code::Key('a'), C), alt, b"\x1b[97;5u");
    push("kitty5/shift+a".into(), "Report alternate keys solo afecta a lo que ya iba como escape", true, KeyEvent::us(Code::Key('a'), S), alt, b"A");

    // ---- Teclado español ISO en macOS: ⌥ consumido por el sistema.
    let mut opt2 = KeyEvent::us(Code::Digit(2), A);
    opt2.consumed = A;
    opt2.text = Some("@".into());
    push("es/opt2-legacy".into(), "Modificador consumido por el SO (Text as code points)", true, opt2.clone(), modes(0), b"@");
    push("es/opt2-kitty1".into(), "Modificador consumido por el SO", true, opt2.clone(), d, b"@");
    let mut n_tilde = KeyEvent::us(Code::Semicolon, N);
    n_tilde.unshifted = Some('ñ');
    n_tilde.shifted = Some('Ñ');
    n_tilde.text = Some("ñ".into());
    push("es/ñ-legacy".into(), "Texto UTF-8", true, n_tilde.clone(), modes(0), "ñ".as_bytes());
    let mut ctrl_n = n_tilde.clone();
    ctrl_n.mods = C;
    ctrl_n.text = None;
    push("es/ctrl+ñ-kitty5".into(), "Report alternate keys: tecla base PC-101 distinta (;)", true, ctrl_n, alt, b"\x1b[241::59;5u");

    v
}

pub fn mouse_vectors() -> Vec<MouseVector> {
    let sgr_normal = MouseModes { tracking: MouseTracking::Normal, format: MouseFormat::Sgr };
    let sgr_button = MouseModes { tracking: MouseTracking::Button, format: MouseFormat::Sgr };
    let sgr_any = MouseModes { tracking: MouseTracking::Any, format: MouseFormat::Sgr };
    let x10_normal = MouseModes { tracking: MouseTracking::Normal, format: MouseFormat::X10 };
    let none = MouseModes { tracking: MouseTracking::None, format: MouseFormat::Sgr };
    let ev = |action, button, col, row, mods| MouseEvent { action, button, col, row, mods };
    let src = "xterm ctlseqs — Mouse Tracking";
    let mk = |id: &str, ev: MouseEvent, modes: MouseModes, expect: &[u8]| MouseVector { id: id.into(), source: src, ev, modes, expect: expect.to_vec() };
    vec![
        mk("sgr/izq-pulsar", ev(MouseAction::Press, MouseButton::Left, 0, 0, N), sgr_normal, b"\x1b[<0;1;1M"),
        mk("sgr/izq-soltar", ev(MouseAction::Release, MouseButton::Left, 0, 0, N), sgr_normal, b"\x1b[<0;1;1m"),
        mk("sgr/der-pulsar", ev(MouseAction::Press, MouseButton::Right, 9, 4, N), sgr_normal, b"\x1b[<2;10;5M"),
        mk("sgr/rueda-arriba", ev(MouseAction::Press, MouseButton::WheelUp, 3, 3, N), sgr_normal, b"\x1b[<64;4;4M"),
        mk("sgr/ctrl+izq", ev(MouseAction::Press, MouseButton::Left, 1, 1, C), sgr_normal, b"\x1b[<16;2;2M"),
        mk("sgr/arrastre-1002", ev(MouseAction::Motion, MouseButton::Left, 5, 2, N), sgr_button, b"\x1b[<32;6;3M"),
        mk("sgr/movimiento-sin-boton-1002", ev(MouseAction::Motion, MouseButton::None, 5, 2, N), sgr_button, b""),
        mk("sgr/movimiento-sin-boton-1003", ev(MouseAction::Motion, MouseButton::None, 5, 2, N), sgr_any, b"\x1b[<35;6;3M"),
        mk("sgr/sin-seguimiento", ev(MouseAction::Press, MouseButton::Left, 0, 0, N), none, b""),
        mk("x10/izq-pulsar", ev(MouseAction::Press, MouseButton::Left, 0, 0, N), x10_normal, b"\x1b[M !!"),
        mk("x10/izq-soltar", ev(MouseAction::Release, MouseButton::Left, 0, 0, N), x10_normal, b"\x1b[M#!!"),
    ]
}

pub struct Outcome {
    pub id: String,
    pub normative: bool,
    pub expect: Vec<u8>,
    pub got: Vec<u8>,
}

impl Outcome {
    pub fn pass(&self) -> bool {
        self.expect == self.got
    }
}

/// Muestra bytes de forma legible (`ESC[97;5u`).
pub fn show(bytes: &[u8]) -> String {
    let mut s = String::new();
    for ch in String::from_utf8_lossy(bytes).chars() {
        match ch {
            '\u{1b}' => s.push_str("ESC"),
            c if (c as u32) < 0x20 => s.push_str(&format!("^{}", (c as u8 + 0x40) as char)),
            '\u{7f}' => s.push_str("DEL"),
            c => s.push(c),
        }
    }
    if s.is_empty() { "(nada)".into() } else { s }
}
