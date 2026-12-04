//! Diagnóstico (M3, cierre de la 1A): qué valor tiene DECSET 2027 tras RIS y DECSTR según
//! cómo se active: con la secuencia, con GHOSTTY_TERMINAL_OPT_MODE (valor actual) o con
//! GHOSTTY_TERMINAL_OPT_MODE_DEFAULT (valor al que vuelve un reset).
use std::ffi::c_void;
use std::ptr;
use vkterm_engine_ghostty::ffi::*;

/// DEC privado 2027: número en los bits 0-14, bit 15 a cero (modes.h, ghostty_mode_new).
const GRAPHEME_CLUSTER: GhosttyMode = 2027;

unsafe fn mode(t: GhosttyTerminal) -> bool {
    let mut c = GhosttyTerminalModeConfig { mode: GRAPHEME_CLUSTER, value: false };
    unsafe { assert_eq!(ghostty_terminal_get(t, GHOSTTY_TERMINAL_DATA_MODE, &mut c as *mut _ as *mut c_void), GHOSTTY_SUCCESS) };
    c.value
}

unsafe fn write(t: GhosttyTerminal, b: &[u8]) {
    unsafe { ghostty_terminal_vt_write(t, b.as_ptr(), b.len()) }
}

fn main() {
    let variants: [(&str, Option<GhosttyTerminalOption>); 3] = [
        ("CSI ? 2027 h", None),
        ("OPT_MODE (valor actual)", Some(GHOSTTY_TERMINAL_OPT_MODE)),
        ("OPT_MODE_DEFAULT (valor tras reset)", Some(GHOSTTY_TERMINAL_OPT_MODE_DEFAULT)),
    ];
    let steps: [(&str, &[u8]); 4] = [("tras activar", b""), ("tras RIS (ESC c)", b"\x1bc"), ("tras CSI ? 2027 l", b"\x1b[?2027l"), ("tras DECSTR (CSI ! p)", b"\x1b[!p")];
    println!("{:38} {}", "activación", steps.iter().map(|s| format!("{:22}", s.0)).collect::<String>());
    for (name, opt) in variants {
        unsafe {
            let mut t = ptr::null_mut();
            assert_eq!(ghostty_terminal_new(ptr::null(), &mut t, 20, 3), GHOSTTY_SUCCESS);
            match opt {
                None => write(t, b"\x1b[?2027h"),
                Some(o) => {
                    let c = GhosttyTerminalModeConfig { mode: GRAPHEME_CLUSTER, value: true };
                    assert_eq!(ghostty_terminal_set(t, o, &c as *const _ as *const c_void), GHOSTTY_SUCCESS, "{name}");
                }
            }
            let mut row = String::new();
            for (_, bytes) in steps {
                write(t, bytes);
                row.push_str(&format!("{:22}", if mode(t) { "activado" } else { "desactivado" }));
            }
            println!("{name:38} {row}");
            ghostty_terminal_free(t);
        }
    }
}
