//! Diagnóstico: cómo codifica libghostty-vt algunas teclas según sus opciones.
use std::ffi::c_void;
use std::ptr;
use vkterm_engine_ghostty::ffi::*;

fn enc(key: GhosttyKey, mods: GhosttyMods, utf8: &str, unshifted: u32, mok2: Option<bool>, esc: Option<bool>) -> String {
    unsafe {
        let mut e = ptr::null_mut();
        ghostty_key_encoder_new(ptr::null(), &mut e);
        if let Some(v) = mok2 {
            ghostty_key_encoder_set(e, GHOSTTY_KEY_ENCODER_OPT_MODIFY_OTHER_KEYS_STATE_2, &v as *const _ as *const c_void);
        }
        if let Some(v) = esc {
            ghostty_key_encoder_set(e, GHOSTTY_KEY_ENCODER_OPT_ALT_ESC_PREFIX, &v as *const _ as *const c_void);
        }
        let mut ev = ptr::null_mut();
        ghostty_key_event_new(ptr::null(), &mut ev);
        ghostty_key_event_set_action(ev, GHOSTTY_KEY_ACTION_PRESS);
        ghostty_key_event_set_key(ev, key);
        ghostty_key_event_set_mods(ev, mods);
        ghostty_key_event_set_utf8(ev, GhosttyString { ptr: utf8.as_ptr(), len: utf8.len() });
        ghostty_key_event_set_unshifted_codepoint(ev, unshifted);
        let mut buf = [0u8; 64];
        let mut n = 0;
        let r = ghostty_key_encoder_encode(e, ev, buf.as_mut_ptr(), 64, &mut n);
        ghostty_key_event_free(ev);
        ghostty_key_encoder_free(e);
        format!("{:?} r={r}", String::from_utf8_lossy(&buf[..n]))
    }
}

fn main() {
    let c = GHOSTTY_MODS_CTRL as GhosttyMods;
    for (name, key, mods, utf8, u) in [
        ("ctrl+c", GHOSTTY_KEY_C, c, "c", 'c' as u32),
        ("ctrl+c sin utf8", GHOSTTY_KEY_C, c, "", 'c' as u32),
        ("ctrl+a", GHOSTTY_KEY_A, c, "a", 'a' as u32),
        ("ctrl+i", GHOSTTY_KEY_I, c, "i", 'i' as u32),
        ("ctrl+m", GHOSTTY_KEY_M, c, "m", 'm' as u32),
        ("ctrl+[", GHOSTTY_KEY_BRACKET_LEFT, c, "[", '[' as u32),
        ("ctrl+;", GHOSTTY_KEY_SEMICOLON, c, ";", ';' as u32),
        ("ctrl+enter", GHOSTTY_KEY_ENTER, c, "", 0),
        ("shift+enter", GHOSTTY_KEY_ENTER, GHOSTTY_MODS_SHIFT as GhosttyMods, "", 0),
    ] {
        for (label, mok2) in [("defecto", None), ("modifyOtherKeys2=false", Some(false))] {
            println!("{name:18} {label:24} {}", enc(key, mods, utf8, u, mok2, None));
        }
    }
}
