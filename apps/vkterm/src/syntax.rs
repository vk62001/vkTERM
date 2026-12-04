//! Resaltado de sintaxis del editor con los colores del tema de VS Code elegido.
//!
//! Las gramáticas son las de syntect (las mismas que usaba `iced_highlighter`); los colores
//! salen de los grupos de `syntax` de cada tema (los de Micro en vkTERM 0.6: `statement`,
//! `constant.string`, `identifier.class`…). Cada ámbito de TextMate se asigna a uno de esos
//! grupos y, como en Micro, un grupo que falta cae en su padre (`constant.string.char` →
//! `constant.string` → `constant`).

use std::collections::HashMap;
use std::ops::Range;
use std::str::FromStr;
use std::sync::{LazyLock, Mutex};

use iced::advanced::text::highlighter::{self, Format};
use iced::{Color, Font, font};
use two_face::re_exports::syntect::highlighting::{self as hl, FontStyle, ScopeSelectors, StyleModifier, ThemeItem};
use two_face::re_exports::syntect::parsing::{ParseState, ScopeStack, ScopeStackOp, SyntaxReference, SyntaxSet};

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_no_newlines);

const LINES_PER_SNAPSHOT: usize = 50;

/// Ámbito de TextMate → grupo del tema. syntect elige el ámbito más específico.
const SCOPES: &[(&str, &str)] = &[
    ("comment", "comment"),
    ("comment.block.documentation, comment.line.documentation", "comment.bright"),
    ("comment.line.shebang, meta.shebang", "preproc.shebang"),
    ("string", "constant.string"),
    ("string.other.link, markup.underline.link, constant.other.reference.link", "constant.string.url"),
    ("constant", "constant"),
    ("variable.other.constant, support.constant", "constant"),
    ("constant.numeric", "constant.number"),
    ("constant.language", "constant.bool"),
    ("constant.character", "constant.string.char"),
    ("constant.character.escape, constant.other.placeholder", "constant.specialChar"),
    ("keyword, storage.type, storage.modifier, variable.language", "type.keyword"),
    ("keyword.control", "statement"),
    ("keyword.operator", "symbol.operator"),
    ("keyword.operator.word, keyword.operator.new, keyword.operator.expression", "type.keyword"),
    ("meta.preprocessor, keyword.control.directive, entity.name.function.preprocessor", "preproc"),
    ("variable, variable.parameter, variable.other", "identifier.var"),
    ("entity.name.function, support.function, variable.function", "identifier"),
    ("entity.name.function.macro, support.macro, entity.name.macro", "identifier.macro"),
    ("entity.name.type, entity.name.class, entity.name.struct, entity.name.enum, entity.name.trait, entity.name.interface, entity.name.namespace, entity.other.inherited-class, support.type, support.class, storage.type.primitive", "type"),
    ("entity.name.tag", "symbol.tag"),
    ("entity.other.attribute-name, support.type.property-name, meta.object-literal.key", "symbol.tag.extended"),
    ("punctuation.section, punctuation.definition.block, punctuation.definition.brackets", "symbol.brackets"),
    ("markup.heading, entity.name.section", "special"),
    ("markup.inserted", "diff-added"),
    ("markup.deleted", "diff-deleted"),
    ("markup.changed", "diff-modified"),
    ("invalid", "error"),
];

/// Un grupo del tema, o su padre si falta.
pub fn group<'a>(syntax: &'a HashMap<String, String>, name: &str) -> Option<&'a str> {
    let mut name = name;
    loop {
        if let Some(v) = syntax.get(name) {
            return Some(v);
        }
        name = &name[..name.rfind('.')?];
    }
}

/// Estilo de Micro («bold italic #fg,#bg»): el color del texto y el tipo de letra.
pub fn parse_style(s: &str) -> (Option<vkterm_term::screen::Rgb>, FontStyle) {
    let mut fg = None;
    let mut style = FontStyle::empty();
    for tok in s.split_whitespace() {
        match tok {
            "bold" => style |= FontStyle::BOLD,
            "italic" => style |= FontStyle::ITALIC,
            "underline" => style |= FontStyle::UNDERLINE,
            t => fg = fg.or_else(|| crate::theme::hex(t.split(',').next().unwrap_or(""))),
        }
    }
    (fg, style)
}

/// El color del texto de un grupo, si el tema lo define.
pub fn color(syntax: &HashMap<String, String>, name: &str) -> Option<Color> {
    group(syntax, name).and_then(|s| parse_style(s).0).map(crate::theme::c)
}

/// El tema de syntect hecho con los grupos de un tema de vkTERM (uno por tema, para siempre).
fn theme(id: &str) -> &'static hl::Theme {
    static CACHE: LazyLock<Mutex<HashMap<String, &'static hl::Theme>>> = LazyLock::new(Default::default);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = cache.get(id) {
        return t;
    }
    let def = crate::theme::Theme::load(id);
    let mut t = hl::Theme::default();
    for (scopes, name) in SCOPES {
        let Some(s) = group(&def.syntax, name) else { continue };
        let (fg, font_style) = parse_style(s);
        if fg.is_none() && font_style.is_empty() {
            continue;
        }
        let Ok(scope) = ScopeSelectors::from_str(scopes) else { continue };
        t.scopes.push(ThemeItem { scope, style: StyleModifier { foreground: fg.map(|c| hl::Color { r: c.0, g: c.1, b: c.2, a: 255 }), background: None, font_style: Some(font_style) } });
    }
    for (scopes, font_style) in [("markup.bold", FontStyle::BOLD), ("markup.italic", FontStyle::ITALIC)] {
        if let Ok(scope) = ScopeSelectors::from_str(scopes) {
            t.scopes.push(ThemeItem { scope, style: StyleModifier { foreground: None, background: None, font_style: Some(font_style) } });
        }
    }
    let t: &'static hl::Theme = Box::leak(Box::new(t));
    cache.insert(id.to_string(), t);
    t
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Extensión o nombre del lenguaje.
    pub token: String,
    /// Tema de vkTERM.
    pub theme: String,
    /// Fuente del editor (la negrita y la cursiva son variantes de ella).
    pub font: Font,
}

pub struct Highlight(StyleModifier, Font);

impl Highlight {
    pub fn to_format(&self) -> Format<Font> {
        let base = self.1;
        let color = self.0.foreground.map(|c| Color::from_rgb8(c.r, c.g, c.b));
        let font = self.0.font_style.filter(|s| s.intersects(FontStyle::BOLD | FontStyle::ITALIC)).map(|s| Font {
            weight: if s.contains(FontStyle::BOLD) { font::Weight::Bold } else { font::Weight::Normal },
            style: if s.contains(FontStyle::ITALIC) { font::Style::Italic } else { font::Style::Normal },
            ..base
        });
        Format { color, font }
    }
}

fn find(token: &str) -> &'static SyntaxReference {
    SYNTAXES.find_syntax_by_token(token).unwrap_or_else(|| SYNTAXES.find_syntax_plain_text())
}

/// El mismo esquema que `iced_highlighter` (estado guardado cada 50 líneas), con otro tema.
pub struct Highlighter {
    syntax: &'static SyntaxReference,
    highlighter: hl::Highlighter<'static>,
    caches: Vec<(ParseState, ScopeStack)>,
    current_line: usize,
    font: Font,
}

impl highlighter::Highlighter for Highlighter {
    type Settings = Settings;
    type Highlight = Highlight;
    type Iterator<'a> = Box<dyn Iterator<Item = (Range<usize>, Highlight)> + 'a>;

    fn new(settings: &Settings) -> Self {
        let syntax = find(&settings.token);
        Highlighter { syntax, highlighter: hl::Highlighter::new(theme(&settings.theme)), caches: vec![(ParseState::new(syntax), ScopeStack::new())], current_line: 0, font: settings.font }
    }

    fn update(&mut self, settings: &Settings) {
        self.syntax = find(&settings.token);
        self.highlighter = hl::Highlighter::new(theme(&settings.theme));
        self.font = settings.font;
        self.caches = vec![(ParseState::new(self.syntax), ScopeStack::new())];
        self.current_line = 0;
    }

    fn change_line(&mut self, line: usize) {
        let snapshot = line / LINES_PER_SNAPSHOT;
        if snapshot <= self.caches.len() {
            self.caches.truncate(snapshot);
            self.current_line = snapshot * LINES_PER_SNAPSHOT;
        } else {
            self.caches.truncate(1);
            self.current_line = 0;
        }
        let last = self.caches.last().cloned().unwrap_or_else(|| (ParseState::new(self.syntax), ScopeStack::new()));
        self.caches.push(last);
    }

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        if self.current_line / LINES_PER_SNAPSHOT >= self.caches.len() {
            let last = self.caches.last().expect("al menos un estado").clone();
            self.caches.push(last);
        }
        self.current_line += 1;
        let (parser, stack) = self.caches.last_mut().expect("al menos un estado");
        let ops = parser.parse_line(line, &SYNTAXES).unwrap_or_default();
        let highlighter = &self.highlighter;
        let font = self.font;
        // Cada tramo entre dos operaciones lleva el estilo de la pila de ámbitos de ese momento.
        let mut bounds: Vec<(usize, Option<ScopeStackOp>)> = vec![(0, None)];
        bounds.extend(ops.into_iter().map(|(i, op)| (i, Some(op))));
        let len = line.len();
        let mut spans = Vec::with_capacity(bounds.len());
        for (k, (start, op)) in bounds.iter().enumerate() {
            if let Some(op) = op {
                let _ = stack.apply(op);
            }
            let end = bounds.get(k + 1).map_or(len, |b| b.0);
            if end > *start {
                spans.push((*start..end, Highlight(highlighter.style_mod_for_stack(&stack.scopes), font)));
            }
        }
        Box::new(spans.into_iter())
    }

    fn current_line(&self) -> usize {
        self.current_line
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::text::highlighter::Highlighter as _;

    #[test]
    fn colores_de_dark_plus_en_rust() {
        let mut h = Highlighter::new(&Settings { token: "rs".into(), theme: "dark-plus".into(), font: Font::MONOSPACE });
        let line = "fn main() { let s = \"hola\"; } // fin";
        let spans: Vec<_> = h.highlight_line(line).map(|(r, hl)| (line[r].to_string(), hl.to_format().color)).collect();
        let col = |frag: &str| spans.iter().find(|(t, _)| t.contains(frag)).and_then(|(_, c)| *c);
        assert_eq!(col("fn"), Some(Color::from_rgb8(0x56, 0x9c, 0xd6)), "{spans:?}");
        assert_eq!(col("main"), Some(Color::from_rgb8(0xdc, 0xdc, 0xaa)), "{spans:?}");
        assert_eq!(col("hola"), Some(Color::from_rgb8(0xce, 0x91, 0x78)), "{spans:?}");
        assert_eq!(col("fin"), Some(Color::from_rgb8(0x6a, 0x99, 0x55)), "{spans:?}");
    }

    #[test]
    fn grupos_que_faltan_caen_en_el_padre() {
        let mut s = HashMap::new();
        s.insert("constant".to_string(), "bold #112233".to_string());
        assert_eq!(group(&s, "constant.string.char"), Some("bold #112233"));
        assert_eq!(group(&s, "type"), None);
        let (fg, st) = parse_style("italic #9399b2,#000000");
        assert_eq!(fg, Some(vkterm_term::screen::Rgb(0x93, 0x99, 0xb2)));
        assert!(st.contains(FontStyle::ITALIC));
    }
}
