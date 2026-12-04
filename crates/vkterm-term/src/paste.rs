//! Política de pegado.
//!
//! Los corchetes (`ESC[200~ … ESC[201~`) se usan **solo** si el programa del panel activó
//! DECSET 2004; la decisión se toma con el modo leído del motor en el momento de pegar.
//! Sin el modo, el texto va sin ESC ni controles y se pide confirmación si tiene varias
//! líneas o se quitó algo, porque cada salto de línea ejecutaría una orden.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasteRisk {
    /// Contiene saltos de línea.
    Multiline,
    /// Se quitaron ESC o controles C1 (no pueden cerrar el pegado ni inyectar secuencias).
    EscapeRemoved,
    /// Se quitaron otros controles C0 o DEL (p. ej. ⌃C), solo sin corchetes.
    ControlRemoved,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PastePlan {
    pub bytes: Vec<u8>,
    pub bracketed: bool,
    pub risks: Vec<PasteRisk>,
}

impl PastePlan {
    /// Sin corchetes, cualquier riesgo exige confirmación antes de enviar.
    pub fn needs_confirmation(&self) -> bool {
        !self.bracketed && !self.risks.is_empty()
    }
}

pub const BRACKET_START: &[u8] = b"\x1b[200~";
pub const BRACKET_END: &[u8] = b"\x1b[201~";

pub fn plan(text: &str, bracketed: bool) -> PastePlan {
    let mut risks = Vec::new();
    let mut body = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let (mut esc, mut ctl, mut nl) = (false, false, false);
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                body.push('\r');
                nl = true;
            }
            '\n' => {
                body.push('\r');
                nl = true;
            }
            '\t' => body.push('\t'),
            '\u{1b}' | '\u{80}'..='\u{9f}' => esc = true,
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                if bracketed {
                    body.push(c);
                } else {
                    ctl = true;
                }
            }
            c => body.push(c),
        }
    }
    if nl {
        risks.push(PasteRisk::Multiline);
    }
    if esc {
        risks.push(PasteRisk::EscapeRemoved);
    }
    if ctl {
        risks.push(PasteRisk::ControlRemoved);
    }
    let mut bytes = Vec::with_capacity(body.len() + 12);
    if bracketed {
        bytes.extend_from_slice(BRACKET_START);
    }
    bytes.extend_from_slice(body.as_bytes());
    if bracketed {
        bytes.extend_from_slice(BRACKET_END);
    }
    PastePlan { bytes, bracketed, risks }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sin_modo_no_hay_corchetes() {
        let p = plan("ls", false);
        assert_eq!(p.bytes, b"ls");
        assert!(!p.needs_confirmation());
    }

    #[test]
    fn con_modo_hay_corchetes() {
        let p = plan("ls", true);
        assert_eq!(p.bytes, b"\x1b[200~ls\x1b[201~");
        assert!(!p.needs_confirmation());
    }

    #[test]
    fn el_fin_de_corchete_incrustado_no_cierra_el_pegado() {
        let p = plan("a\x1b[201~rm -rf ~\n", true);
        assert_eq!(p.bytes, b"\x1b[200~a[201~rm -rf ~\r\x1b[201~");
        assert!(p.risks.contains(&PasteRisk::EscapeRemoved));
        let inner = &p.bytes[BRACKET_START.len()..p.bytes.len() - BRACKET_END.len()];
        assert!(!inner.contains(&0x1b));
    }

    #[test]
    fn varias_lineas_sin_modo_pide_confirmacion() {
        let p = plan("echo uno\r\necho dos\n", false);
        assert_eq!(p.bytes, b"echo uno\recho dos\r");
        assert!(p.needs_confirmation());
        assert_eq!(p.risks, vec![PasteRisk::Multiline]);
    }

    #[test]
    fn controles_sin_modo_se_quitan_y_avisan() {
        let p = plan("abc\x03def\x1b[31m", false);
        assert_eq!(p.bytes, b"abcdef[31m");
        assert!(p.needs_confirmation());
        assert!(p.risks.contains(&PasteRisk::ControlRemoved));
        assert!(p.risks.contains(&PasteRisk::EscapeRemoved));
    }

    #[test]
    fn controles_con_modo_se_conservan_salvo_esc() {
        let p = plan("a\x03b", true);
        assert_eq!(p.bytes, b"\x1b[200~a\x03b\x1b[201~");
    }

    #[test]
    fn c1_csi_de_8_bits_se_quita() {
        let p = plan("x\u{9b}201~y", true);
        assert_eq!(p.bytes, "\x1b[200~x201~y\x1b[201~".as_bytes());
    }
}
