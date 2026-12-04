//! M1b: el barrido diferencial de los dos codificadores y su clasificación (cierre de la 1A).
//!
//! Cada diferencia va a la primera regla que la cumple; las que no cumplen ninguna quedan
//! «pendientes». Las reglas citan la especificación Kitty
//! (<https://sw.kovidgoyal.net/kitty/keyboard-protocol/>, consultada el 22-11-2026) y, como
//! referencia independiente, el codificador de kitty (`kitty/key_encoding.c` y `keys.c` en el
//! commit dd4ac51ad2f5, GPL-3), leído: no se copia ni se ejecuta.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use vkterm_term::conformance::show;
use vkterm_term::encode::EncoderModes;
use vkterm_term::key::{Action, Code, KeyEvent, Mods};

use crate::engines::{KeyEncoder, Which};

pub struct Case {
    pub code: Code,
    pub mods: Mods,
    pub flags: u8,
    pub action: Action,
    pub app_cursor: bool,
    pub ev: KeyEvent,
    pub modes: EncoderModes,
}

fn case(ev: KeyEvent, flags: u8, app_cursor: bool) -> Case {
    Case { code: ev.code, mods: ev.mods, flags, action: ev.action, app_cursor, modes: EncoderModes { app_cursor, app_keypad: false, kitty_flags: flags }, ev }
}

/// Los 13 392 casos del barrido original de la 1A, en el mismo orden.
pub fn sweep_cases() -> Vec<Case> {
    let codes = [
        Code::Key('a'),
        Code::Key('i'),
        Code::Key('c'),
        Code::Digit(2),
        Code::Digit(3),
        Code::Semicolon,
        Code::BracketLeft,
        Code::Comma,
        Code::Slash,
        Code::Space,
        Code::Enter,
        Code::Tab,
        Code::Backspace,
        Code::Escape,
        Code::ArrowUp,
        Code::ArrowLeft,
        Code::Home,
        Code::End,
        Code::Insert,
        Code::Delete,
        Code::PageUp,
        Code::F(1),
        Code::F(3),
        Code::F(5),
        Code::F(12),
        Code::F(13),
        Code::NumpadEnter,
        Code::Numpad(5),
        Code::ShiftLeft,
        Code::ControlLeft,
        Code::CapsLock,
    ];
    let flags = [0u8, 1, 3, 5, 8, 10, 24, 31];
    let actions = [Action::Press, Action::Repeat, Action::Release];
    let mut out = Vec::new();
    for &code in &codes {
        for m in (0..16u8).map(Mods) {
            for &f in &flags {
                for &act in &actions {
                    for app_cursor in [false, true] {
                        if app_cursor && f != 0 {
                            continue;
                        }
                        let ev = if code.base_layout_char().is_some() { KeyEvent::us(code, m) } else { KeyEvent::named(code, m) }.with_action(act);
                        let ev = match code {
                            Code::Numpad(5) => KeyEvent { text: (!m.intersects(Mods::CTRL | Mods::ALT | Mods::SUPER)).then(|| "5".into()), unshifted: Some('5'), ..ev },
                            _ => ev,
                        };
                        out.push(case(ev, f, app_cursor));
                    }
                }
            }
        }
    }
    out
}

/// Casos de la investigación pedida en la revisión de la 1A: ⇧ con el teclado numérico,
/// Bloq Mayús y Bloq Num, modificadores consumidos y eventos de soltar. Los eventos imitan
/// lo que entrega una plataforma: el teclado numérico da su carácter con o sin ⇧.
pub fn extended_cases() -> Vec<(&'static str, Case)> {
    const S: Mods = Mods::SHIFT;
    const A: Mods = Mods::ALT;
    const C: Mods = Mods::CTRL;
    const CAPS: Mods = Mods::CAPS_LOCK;
    const NUM: Mods = Mods::NUM_LOCK;
    let actions = [Action::Press, Action::Repeat, Action::Release];
    let mut out = Vec::new();
    let mut add = |group: &'static str, ev: KeyEvent, flags: &[u8]| {
        for &f in flags {
            for &act in &actions {
                out.push((group, case(ev.clone().with_action(act), f, false)));
            }
        }
    };

    let keypad = [(Code::Numpad(0), '0'), (Code::Numpad(5), '5'), (Code::NumpadDecimal, '.'), (Code::NumpadAdd, '+'), (Code::NumpadDivide, '/')];
    let kp_mods = [Mods::NONE, S, NUM, S | NUM, C, A, A | S, C | S];
    for (code, ch) in keypad {
        for m in kp_mods {
            let text = (!m.intersects(C | A | Mods::SUPER)).then(|| ch.to_string().into());
            let ev = KeyEvent { code, mods: m, consumed: Mods::NONE, text, unshifted: Some(ch), shifted: m.contains(S).then_some(ch), action: Action::Press, composing: false };
            add("teclado numérico (⇧, Bloq Num)", ev, &[0, 1, 3, 5, 8, 31]);
        }
    }
    for m in kp_mods {
        add("teclado numérico (⇧, Bloq Num)", KeyEvent::named(Code::NumpadEnter, m), &[0, 1, 3, 5, 8, 31]);
    }

    let lock_mods = [CAPS, CAPS | S, CAPS | C, CAPS | A, NUM, NUM | C, CAPS | NUM];
    for code in [Code::Key('a'), Code::Digit(2), Code::Space, Code::Enter, Code::Escape, Code::ArrowUp, Code::F(5)] {
        for m in lock_mods {
            let ev = if code.base_layout_char().is_some() { KeyEvent::us(code, m) } else { KeyEvent::named(code, m) };
            add("Bloq Mayús / Bloq Num activos", ev, &[0, 1, 3, 8, 10, 24, 31]);
        }
    }
    // La tecla de bloqueo misma: modificadores tal como quedan tras el evento.
    for code in [Code::CapsLock, Code::NumLock] {
        let bit = if code == Code::CapsLock { CAPS } else { NUM };
        for m in [Mods::NONE, bit, S, bit | S] {
            add("teclas Bloq Mayús / Bloq Num", KeyEvent::named(code, m), &[0, 1, 3, 8, 10, 31]);
        }
    }

    // ⌥ de macOS en el teclado español ISO: el sistema lo consume para escribir el carácter.
    for (code, text, shifted) in [(Code::Digit(2), "@", '"'), (Code::Digit(3), "#", '·'), (Code::Key('e'), "€", 'E')] {
        let unshifted = code.base_layout_char();
        for (mods, consumed) in [(A, A), (A | S, A)] {
            let ev = KeyEvent { code, mods, consumed, text: Some(text.into()), unshifted, shifted: Some(shifted), action: Action::Press, composing: false };
            add("modificadores consumidos (⌥ de macOS)", ev, &[0, 1, 3, 8, 10, 24, 31]);
        }
    }
    out
}

// ------------------------------------------------------------------ secuencias CSI

/// Una secuencia CSI de teclado con los campos por defecto resueltos.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Csi {
    fin: u8,
    key: u32,
    alts: Vec<u32>,
    mods: u32,
    event: u32,
    text: Vec<u32>,
}

fn csi(b: &[u8]) -> Option<Csi> {
    let body = b.strip_prefix(b"\x1b[")?;
    let (&fin, params) = body.split_last()?;
    if !b"u~ABCDEFHPQS".contains(&fin) || !params.iter().all(|c| c.is_ascii_digit() || *c == b';' || *c == b':') {
        return None;
    }
    let num = |s: &str| if s.is_empty() { None } else { s.parse::<u32>().ok() };
    let p = std::str::from_utf8(params).ok()?;
    let fields: Vec<&str> = p.split(';').collect();
    let f0: Vec<&str> = fields[0].split(':').collect();
    let (mods, event) = match fields.get(1) {
        Some(f) => {
            let mut it = f.split(':');
            (it.next().and_then(num).unwrap_or(1), it.next().and_then(num).unwrap_or(1))
        }
        None => (1, 1),
    };
    Some(Csi {
        fin,
        key: num(f0[0]).unwrap_or(1),
        alts: f0[1..].iter().map(|s| num(s).unwrap_or(0)).collect(),
        mods,
        event,
        text: fields.get(2).map(|f| f.split(':').filter_map(num).collect()).unwrap_or_default(),
    })
}

// ------------------------------------------------------------------ reglas

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Cat {
    Corregida,
    Equivalente,
    Libghostty,
    Permitida,
    Ambigua,
    Pendiente,
}

impl Cat {
    fn name(self) -> &'static str {
        match self {
            Cat::Corregida => "corregida (defecto propio demostrado)",
            Cat::Equivalente => "equivalente",
            Cat::Libghostty => "desviación de libghostty-vt (nuestro codificador sigue la especificación y la referencia)",
            Cat::Permitida => "permitida (la especificación deja elegir al terminal)",
            Cat::Ambigua => "ambigua",
            Cat::Pendiente => "pendiente",
        }
    }
}

struct Diff<'a> {
    c: &'a Case,
    a_old: String,
    a_new: Vec<u8>,
    g_new: Vec<u8>,
}

impl Diff<'_> {
    fn changed(&self) -> bool {
        self.a_old != show(&self.a_new)
    }
    fn legacy(&self) -> bool {
        self.c.flags == 0
    }
    fn has(&self, m: Mods) -> bool {
        self.c.mods.contains(m)
    }
    fn text_key(&self) -> bool {
        self.c.code.base_layout_char().is_some()
    }
}

struct Rule {
    id: &'static str,
    cat: Cat,
    titulo: &'static str,
    especificacion: &'static str,
    referencia: &'static str,
    nota: &'static str,
    applies: fn(&Diff) -> bool,
}

fn rules() -> Vec<Rule> {
    vec![
        Rule {
            id: "C1-espacio-legacy",
            cat: Cat::Corregida,
            titulo: "Espacio con ⌘ o con ⌃⌥⇧ en legacy: ahora CSI 32;m u (antes espacio o NUL)",
            especificacion: "Legacy text keys: «Additionally, ctrl+space is output as the NULL byte (0x0). Any other combination of modifiers with these keys is output as the appropriate CSI u escape code»; la tabla «C0 controls» solo da bytes para Space sin modificadores, ctrl, alt, shift, ctrl+shift, alt+shift y ctrl+alt",
            referencia: "encode_printable_ascii_key_legacy: para ' ' solo hay bytes con esas combinaciones; con super o ctrl+alt+shift devuelve 0 y encode_key serializa CSI 32;m u",
            nota: "",
            applies: |d| d.changed() && d.c.code == Code::Space && d.legacy(),
        },
        Rule {
            id: "C2-teclado-numerico-con-texto",
            cat: Cat::Corregida,
            titulo: "⇧ + tecla del teclado numérico que produce texto, con Kitty sin la bandera 8: ahora se envía el texto (antes CSI 57404;2u) y, como toda tecla de texto sin la bandera 8, sin evento de soltar (ver A1)",
            especificacion: "Disambiguate: «all non text keypad keys will be reported as separate keys with CSI u»; Overview: «When a key event produces text, the text is sent directly as UTF-8 encoded bytes»",
            referencia: "encode_glfw_key_event: si el evento trae texto y no está report_text, devuelve SEND_TEXT_TO_CHILD sin mirar ⇧ ni si es del teclado numérico",
            nota: "",
            applies: |d| d.changed() && d.c.code.is_keypad() && d.c.flags != 0 && d.c.flags & 8 == 0,
        },
        Rule {
            id: "C3-teclas-de-bloqueo",
            cat: Cat::Corregida,
            titulo: "Pulsar Bloq Mayús o Bloq Num con Kitty sin la bandera 8: ya no se envía (antes CSI 57358u)",
            especificacion: "Modifiers: «This protocol supports six modifier keys, shift, alt, ctrl, super, hyper, meta, num_lock and caps_lock»; Report all keys as escape codes: «Additionally, with this mode, events for pressing modifier keys are reported»",
            referencia: "encode_glfw_key_event: «if (!ev.report_text && is_modifier_key(e->key)) return 0»; is_modifier_key (keys.c) incluye CAPS_LOCK, NUM_LOCK y SCROLL_LOCK",
            nota: "Bloq Despl no está en la lista de modificadores de la especificación: no se cambia",
            applies: |d| d.changed() && matches!(d.c.code, Code::CapsLock | Code::NumLock) && d.c.flags & 8 == 0,
        },
        Rule {
            id: "C4-teclado-numerico-en-legacy",
            cat: Cat::Corregida,
            titulo: "Teclado numérico en legacy: «.», «/», «-», «=», «*», «+» se envían como su tecla equivalente (antes CSI 57409u y similares, también sin modificadores)",
            especificacion: "Legacy functional keys: «All keypad keys are reported as their equivalent non-keypad keys. To distinguish these, use the disambiguate flag»",
            referencia: "encode_glfw_key_event: sin disambiguate ni report_text llama a convert_kp_key_to_normal_key (KP_DECIMAL → '.', KP_ADD → '+', …) antes de codificar; con texto lo envía tal cual",
            nota: "No lo cubría ningún vector de M1 ni el barrido original (solo tenía KP5 y KP Enter); lo encontró la investigación del teclado numérico",
            applies: |d| {
                d.changed() && d.c.code.is_keypad() && d.legacy() && !(d.c.code != Code::NumpadEnter && d.c.mods.minus(Mods::LOCKS) == Mods::ALT | Mods::SHIFT) && !(is_keypad_symbol(d.c.code) && d.c.mods.intersects(Mods::CTRL | Mods::ALT))
            },
        },
        Rule {
            id: "A4-legacy-ctrl-alt-asterisco-mas",
            cat: Cat::Ambigua,
            titulo: "⌃ o ⌥ + «*» o «+» del teclado numérico en legacy: ahora CSI 42/43;m u (antes CSI 57411/57413;m u, mal en cualquier lectura)",
            especificacion: "«All keypad keys are reported as their equivalent non-keypad keys» y la lista de Legacy text keys («a-z 0-9 ` - = [ ] \\ ; ' , . /»): «*» y «+» no están, así que van como CSI u con su código",
            referencia: "is_legacy_ascii_key de kitty sí incluye los símbolos con ⇧ (* y +): ⌥+ → ESC + y ⌃+ → +",
            nota: "La lista de la especificación y la de su implementación de referencia no coinciden",
            applies: |d| d.changed() && d.legacy() && is_keypad_symbol(d.c.code) && d.c.mods.intersects(Mods::CTRL | Mods::ALT) && d.c.mods.minus(Mods::LOCKS) != Mods::ALT | Mods::SHIFT,
        },
        Rule {
            id: "A3-legacy-alt-shift-teclado-numerico",
            cat: Cat::Ambigua,
            titulo: "⌥⇧ + tecla de carácter del teclado numérico en legacy: tres lecturas distintas",
            especificacion: "«All keypad keys are reported as their equivalent non-keypad keys» y el algoritmo legacy (alt → 0x1b, shift → la tecla con ⇧): la lectura literal da ESC % para KP5",
            referencia: "kitty no da tecla con ⇧ a las teclas del teclado numérico: ⌥⇧ deja de ser combinación legacy y serializa CSI 53;4u; libghostty-vt envía 5",
            nota: "El «%» sale de completar ⇧ con la distribución de EE. UU. cuando el evento no trae la tecla con ⇧ (así lo construye el barrido); una plataforma real da «5» y entonces sale ESC 5 (ver la investigación). En «.», «/», «-», «=», «*» y «+» la salida antigua llevaba además el código 57409-57413, mal en cualquier lectura; ya no",
            applies: |d| d.legacy() && d.c.code.is_keypad() && d.c.code != Code::NumpadEnter && d.c.mods.minus(Mods::LOCKS) == Mods::ALT | Mods::SHIFT,
        },
        Rule {
            id: "X0-cambio-sin-regla",
            cat: Cat::Pendiente,
            titulo: "Nuestra salida cambió sin una corrección que lo explique",
            especificacion: "",
            referencia: "",
            nota: "No debería haber ninguna",
            applies: |d| d.changed(),
        },
        Rule {
            id: "E1-misma-semantica",
            cat: Cat::Equivalente,
            titulo: "La misma secuencia con o sin los campos por defecto (CSI D frente a CSI 1;1:1D)",
            especificacion: "Event types: «CSI key-code;modifier:1 # this is a press event»; «If no modifiers are present, the modifiers field must have the value 1»; «The escape codes above of the form CSI 1 letter will omit the 1 if there are no modifiers, since 1 is the default value»",
            referencia: "serialize(): kitty omite el 1 y el :1 de pulsar; las dos formas se leen igual",
            nota: "Comprobado analizando las dos secuencias campo a campo",
            applies: |d| matches!((csi(&d.a_new), csi(&d.g_new)), (Some(a), Some(g)) if a == g),
        },
        Rule {
            id: "P1-contrato-de-modificadores",
            cat: Cat::Pendiente,
            titulo: "Tecla modificadora con el bit de su propio modificador incoherente con la acción",
            especificacion: "Modifiers: «when pressing the LEFT_CONTROL key, the ctrl bit must be set and when releasing it, it must be reset. When both left and right control keys are pressed and one is released, the release event must have the ctrl bit set»",
            referencia: "kitty usa los modificadores de su GLFW tal cual, sin forzar el bit",
            nota: "El barrido da combinaciones que solo existen si la plataforma entrega el estado anterior al evento. Nuestro codificador fuerza el bit (pulsar lo pone, soltar lo quita): acierta con cualquier convención salvo al soltar un lado con el otro aún pulsado. libghostty-vt usa los modificadores tal cual: acierta solo si llegan con el estado posterior. Se decide con el registro de U1, que guarda los modificadores que da iced/winit y GPUI en cada tecla modificadora",
            applies: |d| {
                let (Some(a), Some(g)) = (csi(&d.a_new), csi(&d.g_new)) else { return false };
                let bit = d.c.code.modifier_bit().0 as u32;
                d.c.code.is_modifier() && Csi { mods: 0, ..a.clone() } == Csi { mods: 0, ..g.clone() } && a.mods.abs_diff(g.mods) == bit
            },
        },
        Rule {
            id: "P3-alt-consumido-con-report-all-keys",
            cat: Cat::Pendiente,
            titulo: "⌥ consumido por macOS (⌥2 = @) con «report all keys»: libghostty-vt informa Alt y, con la bandera 16, no incluye el texto",
            especificacion: "Text as code points: «alt+a -> CSI 0 ; ; 229 u … the alt modifier is consumed by the OS itself to produce the text å … thus the event gets encoded with no modifiers. The exact behavior in these situations depends on the OS, keyboard layout, IME system in use»; Report associated text: «key events that generate text [are] reported as CSI u escape codes with the text embedded»",
            referencia: "key_encoding.c codifica los modificadores y el texto que le da su GLFW; leerlo no decide qué entrega macOS",
            nota: "Nuestro codificador quita ⌥ (consumido) e incluye el texto con la bandera 16. Nuestro adaptador configura libghostty-vt con GHOSTTY_KEY_ENCODER_OPT_MACOS_OPTION_AS_ALT = TRUE (su valor por defecto es FALSE): la hipótesis es que por eso trata ⌥ como Alt aunque se le pasen los modificadores consumidos. Probar FALSE exige cambiar el adaptador; queda para la 1B junto con la prueba física U1",
            applies: |d| !d.c.ev.consumed.is_empty() && d.c.flags & 8 != 0,
        },
        Rule {
            id: "G1-legacy-ctrl-tecla-de-texto",
            cat: Cat::Libghostty,
            titulo: "⌃ o ⌃⌥ + tecla de texto en legacy: libghostty-vt envía CSI u en vez del byte de control o de la tecla sin tocar",
            especificacion: "Legacy text keys: «If the ctrl modifier is pressed map the key using the table in Legacy ctrl mapping of ASCII keys»; «Any ASCII keys not in the table must be left untouched by ctrl»; ejemplos: ctrl+i → 0x09, ctrl+; → ;",
            referencia: "encode_printable_ascii_key_legacy + ctrled_key: ctrl+[ → 0x1b, ctrl+i → 0x09, ctrl+, → ,",
            nota: "Decisión de diseño de Ghostty, ya vista en M1 (se reproduce con cualquier valor de modifyOtherKeys)",
            applies: |d| d.legacy() && d.text_key() && (d.c.mods == Mods::CTRL || d.c.mods == Mods::CTRL | Mods::ALT) && matches!(csi(&d.g_new), Some(g) if g.fin == b'u'),
        },
        Rule {
            id: "G2-legacy-c0-modifyotherkeys",
            cat: Cat::Libghostty,
            titulo: "Enter, Tab y Esc con modificadores en legacy: libghostty-vt usa CSI 27;m;c~ (xterm modifyOtherKeys)",
            especificacion: "Tabla «C0 controls»: p. ej. shift+Enter → 0x0d, ctrl+Tab → 0x09, alt+shift+Tab → 0x1b CSI Z",
            referencia: "legacy_functional_key_encoding_with_modifiers: Enter → \\r, Esc → 0x1b, Tab → \\t o CSI Z, con prefijo 0x1b si hay alt; super no cambia nada",
            nota: "Decisión de diseño de Ghostty, ya vista en M1",
            applies: |d| d.legacy() && matches!(d.c.code, Code::Enter | Code::Tab | Code::Escape | Code::Backspace) && d.g_new.starts_with(b"\x1b[27;") && d.g_new.ends_with(b"~"),
        },
        Rule {
            id: "G3-legacy-super",
            cat: Cat::Libghostty,
            titulo: "⌘ (super) con tecla de texto en legacy: la especificación pide CSI u con todos los modificadores; libghostty-vt ignora ⌘ del todo o en parte",
            especificacion: "Legacy text keys: solo shift, alt, ctrl, shift+alt y ctrl+alt tienen forma legacy; «Any other combination of modifiers with these keys is output as the appropriate CSI u escape code»",
            referencia: "encode_printable_ascii_key_legacy devuelve 0 con super y encode_key serializa CSI tecla;m u",
            nota: "En macOS ⌘ es de la aplicación y no llega al PTY: impacto práctico nulo",
            applies: |d| d.legacy() && (d.text_key() || d.c.code.is_keypad()) && d.has(Mods::SUPER) && matches!(csi(&d.a_new), Some(a) if a.fin == b'u' && a.mods == 1 + d.c.mods.0 as u32),
        },
        Rule {
            id: "G4-legacy-teclado-numerico-sin-modificadores",
            cat: Cat::Libghostty,
            titulo: "Teclado numérico con ⌃ o ⌥ en legacy: libghostty-vt envía la tecla sin modificadores",
            especificacion: "«All keypad keys are reported as their equivalent non-keypad keys»; con alt va el prefijo 0x1b y con ctrl la tabla de control (ctrl+5 → 0x1d); tabla C0: alt+Enter → 0x1b 0x0d",
            referencia: "convert_kp_key_to_normal_key y después encode_printable_ascii_key_legacy o legacy_functional_key_encoding_with_modifiers",
            nota: "",
            applies: |d| {
                d.legacy() && d.c.code.is_keypad() && d.c.mods.intersects(Mods::CTRL | Mods::ALT) && !(d.c.code != Code::NumpadEnter && d.c.mods == Mods::ALT | Mods::SHIFT) && (d.g_new == b"\r" || (d.g_new.len() == 1 && d.g_new[0].is_ascii_graphic()))
            },
        },
        Rule {
            id: "G5-kitty-alternativas-en-teclado-numerico",
            cat: Cat::Libghostty,
            titulo: "Kitty con «report alternate keys»: libghostty-vt añade claves alternativas a teclas del teclado numérico",
            especificacion: "Key codes: la shifted key y la base layout key salen de la distribución de teclado; las teclas KP_* son teclas funcionales (Functional key definitions)",
            referencia: "encode_function_key: «ed.add_alternates = false» para todas las teclas funcionales, incluidas KP_0…KP_BEGIN",
            nota: "El 37 («%») como shifted key de KP5 lo pone nuestro adaptador de libghostty-vt (completa ⇧ con la distribución de EE. UU.); el 53 lo añade la biblioteca",
            applies: |d| {
                let (Some(a), Some(g)) = (csi(&d.a_new), csi(&d.g_new)) else { return false };
                d.c.flags & 4 != 0 && d.c.code.is_keypad() && !g.alts.is_empty() && Csi { alts: vec![], ..a } == Csi { alts: vec![], ..g }
            },
        },
        Rule {
            id: "L1-F13-en-legacy",
            cat: Cat::Permitida,
            titulo: "F13-F35 en legacy: nuestro codificador envía CSI 57376 u (como kitty); libghostty-vt, CSI 25 ~ (como xterm)",
            especificacion: "«Terminals may choose what they want to do about functional keys that have no legacy encoding. kitty chooses to encode these using CSI u encoding even in legacy mode»",
            referencia: "kitty: CSI 57376 u",
            nota: "",
            applies: |d| d.legacy() && matches!(d.c.code, Code::F(13..)),
        },
        Rule {
            id: "L2-shifted-key-con-bloq-mayus",
            cat: Cat::Permitida,
            titulo: "⇧ con Bloq Mayús activo y «report alternate keys»: nuestro codificador añade la shifted key (A); libghostty-vt no",
            especificacion: "Key codes: «the shifted key must be present only if shift is also present in the modifiers» (condición necesaria, no obligación)",
            referencia: "init_encoding_data: kitty añade la shifted key siempre que haya ⇧ y la plataforma la dé, como nuestro codificador",
            nota: "",
            applies: |d| {
                let (Some(a), Some(g)) = (csi(&d.a_new), csi(&d.g_new)) else { return false };
                d.c.flags & 4 != 0 && d.text_key() && d.has(Mods::CAPS_LOCK | Mods::SHIFT) && !a.alts.is_empty() && g.alts.is_empty() && Csi { alts: vec![], ..a } == Csi { alts: vec![], ..g }
            },
        },
        Rule {
            id: "A1-soltar-tecla-de-texto",
            cat: Cat::Ambigua,
            titulo: "Soltar una tecla que produce texto con la bandera 2 y sin la 8: nuestro codificador no envía nada; libghostty-vt envía CSI tecla;m:3u",
            especificacion: "Nota de Event types: «Key events that result in text are reported as plain UTF-8 text, so events are not supported for them, unless the application requests key report mode» (la lectura de nuestro codificador y del vector original kitty3/a-soltar)",
            referencia: "encode_key: con report_all_event_types el soltar no se envía como texto y acaba en serialize → CSI 97;1:3u, igual que libghostty-vt",
            nota: "La referencia favorece a libghostty-vt. No se cambia el codificador porque contradiría el vector original kitty3/a-soltar (no se tocan los vectores); se propone revisarlo en la 1B",
            applies: |d| {
                d.c.action == Action::Release && d.c.flags & 2 != 0 && d.c.flags & 8 == 0 && d.a_new.is_empty() && matches!(csi(&d.g_new), Some(g) if g.event == 3)
            },
        },
        Rule {
            id: "A2-legacy-ctrl-shift-simbolo",
            cat: Cat::Ambigua,
            titulo: "⌃⇧ + dígito o símbolo en legacy: tres lecturas distintas",
            especificacion: "Tabla de ejemplos de Legacy text keys: ctrl+shift+3 → CSI 51; 6 u y ctrl+shift+; → CSI 59; 6 u (lo que hace nuestro codificador)",
            referencia: "encode_printable_ascii_key_legacy cambia antes la tecla por su versión con ⇧ fuera de a-z y quita ⇧: ctrl+shift+/ → ctrl+? → 0x7f y ctrl+shift+3 → ctrl+# → #, lo que contradice la tabla de ejemplos de su propia especificación; libghostty-vt hace una tercera cosa (CSI tecla_con_⇧;5u)",
            nota: "Se mantiene la lectura del ejemplo normativo",
            applies: |d| d.legacy() && d.text_key() && !matches!(d.c.code, Code::Key(_)) && d.has(Mods::CTRL | Mods::SHIFT) && !d.has(Mods::SUPER),
        },
    ]
}

fn is_keypad_symbol(code: Code) -> bool {
    matches!(code, Code::NumpadMultiply | Code::NumpadAdd | Code::NumpadSeparator)
}

fn classify<'r>(rules: &'r [Rule], d: &Diff) -> Option<&'r Rule> {
    rules.iter().find(|r| (r.applies)(d))
}

fn row(c: &Case, a_old: &str, d: &Diff, g_old: Option<&str>, rule: Option<&Rule>) -> Value {
    let mut v = json!({
        "tecla": format!("{:?}", c.code), "mods": c.mods.0, "consumidos": c.ev.consumed.0, "texto": c.ev.text.as_deref(), "accion": format!("{:?}", c.action),
        "flags": c.flags, "decckm": c.app_cursor, "alacritty_antes": a_old, "alacritty_ahora": show(&d.a_new), "ghostty": show(&d.g_new),
        "regla": rule.map_or("Z-sin-regla", |r| r.id),
    });
    if let Some(g) = g_old.filter(|g| *g != show(&d.g_new)) {
        v["ghostty_antes"] = json!(g);
    }
    v
}

struct Tally {
    by_rule: BTreeMap<&'static str, u32>,
    by_cat: BTreeMap<Cat, u32>,
    rows: Vec<Value>,
}

impl Tally {
    fn new() -> Tally {
        Tally { by_rule: BTreeMap::new(), by_cat: BTreeMap::new(), rows: Vec::new() }
    }
    fn add(&mut self, rule: Option<&Rule>, row: Value) {
        *self.by_rule.entry(rule.map_or("Z-sin-regla", |r| r.id)).or_default() += 1;
        *self.by_cat.entry(rule.map_or(Cat::Pendiente, |r| r.cat)).or_default() += 1;
        self.rows.push(row);
    }
    fn total(&self) -> u32 {
        self.by_cat.values().sum()
    }
    fn json(&self) -> Value {
        let cats: serde_json::Map<String, Value> = self.by_cat.iter().map(|(c, n)| (c.name().to_string(), json!(n))).collect();
        json!({"total": self.total(), "por_categoria": cats, "por_regla": self.by_rule, "detalle": self.rows})
    }
    fn print(&self, label: &str) {
        eprintln!("[M1b] {label}: {}", self.total());
        for (c, n) in &self.by_cat {
            eprintln!("    {n:5}  {}", c.name());
        }
        for (r, n) in &self.by_rule {
            eprintln!("          {n:5}  {r}");
        }
    }
}

fn key_of(code: Code, mods: u8, action: Action, flags: u8, decckm: bool) -> String {
    format!("{code:?}|{mods}|{action:?}|{flags}|{decckm}")
}

/// `vkterm-bench m1b-cierre <m1b-sweep.json original> <ext-antes.json>`
pub fn cierre(args: &[String]) -> Value {
    let ws = Which::all();
    if ws.len() < 2 {
        return json!({"medida": "M1b cierre", "nota": "hace falta --features ghostty"});
    }
    let (Some(orig_path), Some(ext_path)) = (args.first(), args.get(1)) else {
        eprintln!("uso: vkterm-bench m1b-cierre results/m1b-sweep.json results/m1b-ext-antes.json");
        std::process::exit(2);
    };
    let orig: Value = serde_json::from_str(&std::fs::read_to_string(orig_path).expect("m1b-sweep.json")).expect("JSON");
    let ext_before: Value = serde_json::from_str(&std::fs::read_to_string(ext_path).expect("ext-antes")).expect("JSON");
    let mut old: BTreeMap<String, (String, String)> = BTreeMap::new();
    for d in orig["detalle"].as_array().expect("detalle") {
        let action = match d["accion"].as_str().unwrap() {
            "Press" => Action::Press,
            "Repeat" => Action::Repeat,
            _ => Action::Release,
        };
        let code = d["tecla"].as_str().unwrap().to_string();
        let k = format!("{code}|{}|{action:?}|{}|{}", d["mods"], d["flags"], d["decckm"]);
        old.insert(k, (d["alacritty"].as_str().unwrap().into(), d["ghostty"].as_str().unwrap().into()));
    }
    let rules = rules();
    let mut a = KeyEncoder::new(ws[0]);
    let mut b = KeyEncoder::new(ws[1]);

    // 1. Las diferencias del barrido original, una por una.
    let mut original = Tally::new();
    let mut new_diffs = Tally::new();
    let (mut cases, mut now_diff, mut ghostty_changed) = (0u32, 0u32, 0u32);
    for c in sweep_cases() {
        cases += 1;
        let d = Diff { c: &c, a_old: String::new(), a_new: a.encode(&c.ev, &c.modes), g_new: b.encode(&c.ev, &c.modes) };
        now_diff += (d.a_new != d.g_new) as u32;
        match old.get(&key_of(c.code, c.mods.0, c.action, c.flags, c.app_cursor)) {
            Some((a_old, g_old)) => {
                ghostty_changed += (*g_old != show(&d.g_new)) as u32;
                let d = Diff { a_old: a_old.clone(), ..d };
                let r = classify(&rules, &d);
                original.add(r, row(&c, a_old, &d, Some(g_old), r));
            }
            None if d.a_new != d.g_new => {
                // Era igual en los dos: la diferencia la abrió una corrección nuestra.
                let d = Diff { a_old: show(&d.g_new), ..d };
                let r = classify(&rules, &d);
                new_diffs.add(r, row(&c, &d.a_old, &d, None, r));
            }
            None => {}
        }
    }
    original.print("diferencias del barrido original");
    new_diffs.print("diferencias nuevas tras las correcciones");

    // 2. La investigación (⇧ con teclado numérico, bloqueos, consumidos, soltar).
    let before = ext_before["casos"].as_array().expect("casos");
    let mut ext = Tally::new();
    let mut ext_groups: BTreeMap<&str, (u32, u32)> = BTreeMap::new();
    for (i, (group, c)) in extended_cases().into_iter().enumerate() {
        let a_old = before[i]["alacritty"].as_str().expect("alacritty").to_string();
        let d = Diff { c: &c, a_old: a_old.clone(), a_new: a.encode(&c.ev, &c.modes), g_new: b.encode(&c.ev, &c.modes) };
        let e = ext_groups.entry(group).or_default();
        e.0 += 1;
        if d.a_new != d.g_new || d.changed() {
            e.1 += 1;
            let r = classify(&rules, &d);
            let mut v = row(&c, &a_old, &d, before[i]["ghostty"].as_str(), r);
            v["grupo"] = json!(group);
            ext.add(r, v);
        }
    }
    ext.print("investigación (diferencias o cambios)");

    let sum_ok = original.total() as usize == old.len();
    eprintln!("[M1b] suma de la clasificación {} = diferencias originales {}: {}", original.total(), old.len(), if sum_ok { "sí" } else { "NO" });
    eprintln!("[M1b] barrido tras las correcciones: {cases} casos, {now_diff} diferencias; salidas de libghostty-vt distintas de las guardadas: {ghostty_changed}");
    let rules_json: Vec<Value> = rules
        .iter()
        .map(|r| json!({"id": r.id, "categoria": r.cat.name(), "titulo": r.titulo, "especificacion": r.especificacion, "referencia_kitty": r.referencia, "nota": r.nota}))
        .collect();
    json!({
        "medida": "M1b cierre: clasificación de las diferencias entre codificadores",
        "especificacion": "https://sw.kovidgoyal.net/kitty/keyboard-protocol/ (22-11-2026)",
        "referencia_independiente": "kitty/key_encoding.c y kitty/keys.c, commit dd4ac51ad2f52a7859b41240e7f887010bf4210d (GPL-3), leído: ni copiado ni ejecutado",
        "metodo": "Cada diferencia va a la primera regla (en este orden) cuyo predicado cumple; sin regla = pendiente. «antes» = salida guardada en la corrida de la 1A; «ahora» = salida tras las correcciones de esta ronda",
        "reglas": rules_json,
        "original": {"diferencias_guardadas": old.len(), "suma_cuadra": sum_ok, "clasificacion": original.json()},
        "tras_correcciones": {"casos": cases, "diferencias": now_diff, "ghostty_distinto_de_lo_guardado": ghostty_changed, "nuevas": new_diffs.json()},
        "investigacion": {"grupos": ext_groups.iter().map(|(g, (n, d))| (g.to_string(), json!({"casos": n, "diferencias_o_cambios": d}))).collect::<serde_json::Map<_, _>>(), "clasificacion": ext.json()},
    })
}

/// `vkterm-bench m1b-ext`: salidas de los dos codificadores para los casos de la investigación.
pub fn ext_dump() -> Value {
    let ws = Which::all();
    if ws.len() < 2 {
        return json!({"medida": "M1b investigación", "nota": "hace falta --features ghostty"});
    }
    let mut a = KeyEncoder::new(ws[0]);
    let mut b = KeyEncoder::new(ws[1]);
    let rows: Vec<Value> = extended_cases()
        .into_iter()
        .map(|(group, c)| {
            let (ra, rb) = (a.encode(&c.ev, &c.modes), b.encode(&c.ev, &c.modes));
            json!({"grupo": group, "tecla": format!("{:?}", c.code), "mods": c.mods.0, "consumidos": c.ev.consumed.0, "texto": c.ev.text.as_deref(),
                   "accion": format!("{:?}", c.action), "flags": c.flags, "alacritty": show(&ra), "ghostty": show(&rb), "difieren": ra != rb})
        })
        .collect();
    let n = rows.iter().filter(|r| r["difieren"] == json!(true)).count();
    eprintln!("[M1b ext] {} casos, {n} diferencias", rows.len());
    json!({"medida": "M1b investigación: salidas antes de las correcciones", "casos": rows})
}
