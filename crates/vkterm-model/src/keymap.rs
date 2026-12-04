//! Mapa de atajos: combinaciones sueltas y secuencias de dos pasos (⌘K F), con el
//! carácter que produce la tecla en la distribución activa, así ⌘+ funciona en el
//! teclado español (la tecla «+» es la física `BracketRight`).

use vkterm_term::key::{Code, KeyEvent, Mods};

use crate::layout::Dir;
use crate::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySpec {
    /// El carácter de la tecla sin modificadores en la distribución activa.
    Char(char),
    /// Teclas sin carácter (flechas, Tab, Inicio…).
    Code(Code),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub mods: Mods,
    pub key: KeySpec,
}

impl Chord {
    pub fn matches(&self, ev: &KeyEvent) -> bool {
        if ev.mods.minus(Mods::LOCKS) != self.mods {
            return false;
        }
        match self.key {
            KeySpec::Code(c) => ev.code == c,
            KeySpec::Char(c) => ev.unshifted.or(ev.code.base_layout_char()).map(|u| u.to_lowercase().next() == Some(c)).unwrap_or(false),
        }
    }

    /// «⌘⇧D», «⌃Tab»…
    pub fn label(&self) -> String {
        let mut s = String::new();
        for (m, l) in [(Mods::CTRL, "⌃"), (Mods::ALT, "⌥"), (Mods::SHIFT, "⇧"), (Mods::SUPER, "⌘")] {
            if self.mods.contains(m) {
                s.push_str(l);
            }
        }
        match self.key {
            KeySpec::Char(c) => s.extend(c.to_uppercase()),
            KeySpec::Code(c) => s.push_str(match c {
                Code::ArrowLeft => "←",
                Code::ArrowRight => "→",
                Code::ArrowUp => "↑",
                Code::ArrowDown => "↓",
                Code::Tab => "Tab",
                Code::Home => "Inicio",
                Code::End => "Fin",
                Code::PageUp => "RePág",
                Code::PageDown => "AvPág",
                Code::Enter => "↩",
                Code::F(n) => return format!("{s}F{n}"),
                _ => "?",
            }),
        }
        s
    }
}

/// Cuándo vale un atajo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    Always,
    /// Solo en las pestañas en modo IDE.
    Ide,
    /// Solo en las pestañas en modo terminal.
    Terminal,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    pub first: Chord,
    pub second: Option<Chord>,
    pub command: Command,
    pub when: When,
}

#[derive(Clone, Debug)]
pub struct Keymap {
    pub bindings: Vec<Binding>,
    /// El modificador de las acciones de la app: ⌘ en macOS, Ctrl+⇧ en Windows y Linux.
    pub action_mods: Mods,
}

impl Keymap {
    pub fn default_for(macos: bool) -> Keymap {
        let m = if macos { Mods::SUPER } else { Mods::CTRL | Mods::SHIFT };
        let ch = |mods: Mods, c: char| Chord { mods, key: KeySpec::Char(c) };
        let code = |mods: Mods, c: Code| Chord { mods, key: KeySpec::Code(c) };
        let mut b = Vec::new();
        let mut add = |first: Chord, command: Command, when: When| b.push(Binding { first, second: None, command, when });
        add(ch(m, 't'), Command::NewTab, When::Always);
        add(ch(m | Mods::SHIFT, 'n'), Command::NewWindow, When::Always);
        // En un terminal, ⌘N también abre una ventana (como Terminal y Ghostty); en el IDE es un archivo nuevo.
        add(ch(m, 'n'), Command::NewWindow, When::Terminal);
        add(ch(m, 'w'), Command::Close, When::Always);
        add(ch(m | Mods::SHIFT, 'w'), Command::CloseTab, When::Always);
        add(ch(m, 'd'), Command::SplitRight, When::Terminal);
        add(ch(m | Mods::SHIFT, 'd'), Command::SplitDown, When::Terminal);
        for n in 1..=9u8 {
            let c = (b'0' + n) as char;
            add(ch(m, c), Command::SelectTab(n), When::Terminal);
            add(ch(m, c), if n <= 5 { Command::FocusZone(n) } else { Command::SelectTab(n) }, When::Ide);
        }
        // En el IDE, ⌃Tab ⌃⇧Tab son las pestañas del editor (como en la 0.6); van antes.
        add(code(Mods::CTRL, Code::Tab), Command::EditorNextTab, When::Ide);
        add(code(Mods::CTRL | Mods::SHIFT, Code::Tab), Command::EditorPrevTab, When::Ide);
        add(code(Mods::CTRL, Code::Tab), Command::NextTab, When::Always);
        add(code(Mods::CTRL | Mods::SHIFT, Code::Tab), Command::PrevTab, When::Always);
        add(ch(m | Mods::SHIFT, ']'), Command::NextTab, When::Always);
        add(ch(m | Mods::SHIFT, '['), Command::PrevTab, When::Always);
        add(ch(m, ']'), Command::FocusNext, When::Always);
        add(ch(m, '['), Command::FocusPrev, When::Always);
        // En el IDE, ⌘⌥← ⌘⌥→ son las pestañas del editor (como en la 0.6); van antes que el foco.
        add(code(m | Mods::ALT, Code::ArrowLeft), Command::EditorPrevTab, When::Ide);
        add(code(m | Mods::ALT, Code::ArrowRight), Command::EditorNextTab, When::Ide);
        for (c, d) in [(Code::ArrowLeft, Dir::Left), (Code::ArrowRight, Dir::Right), (Code::ArrowUp, Dir::Up), (Code::ArrowDown, Dir::Down)] {
            add(code(m | Mods::ALT, c), Command::FocusDir(d), When::Always);
        }
        add(ch(m, 'c'), Command::Copy, When::Always);
        add(ch(m, 'v'), Command::Paste, When::Always);
        add(ch(m, 'a'), Command::SelectAll, When::Always);
        add(ch(m, '+'), Command::FontBigger, When::Always);
        add(ch(m, '='), Command::FontBigger, When::Always);
        add(ch(m | Mods::SHIFT, '='), Command::FontBigger, When::Always);
        add(ch(m, '-'), Command::FontSmaller, When::Always);
        add(ch(m, '0'), Command::FontReset, When::Always);
        add(ch(m, 'f'), Command::Find, When::Always);
        // Siguiente / anterior coincidencia: ⌘G ⌘⇧G en macOS; F3 ⇧F3 en los demás (Ctrl+⇧+G es Git).
        if macos {
            add(ch(m, 'g'), Command::FindNext, When::Always);
            add(ch(m | Mods::SHIFT, 'g'), Command::FindPrev, When::Always);
        }
        add(code(Mods::NONE, Code::F(3)), Command::FindNext, When::Always);
        add(code(Mods::SHIFT, Code::F(3)), Command::FindPrev, When::Always);
        add(ch(m | Mods::SHIFT, 'p'), Command::CommandPalette, When::Always);
        add(ch(m | Mods::SHIFT, 'f'), Command::SearchFiles, When::Ide);
        add(ch(m | Mods::SHIFT, 'h'), Command::ReplaceInFiles, When::Ide);
        add(ch(m, '.'), Command::ExplorerMenu, When::Ide);
        add(ch(Mods::CTRL | Mods::SHIFT, 'g'), Command::GitChanges, When::Ide);
        add(ch(m | Mods::SHIFT, 'e'), Command::ShowExplorer, When::Ide);
        add(ch(m, 'p'), Command::QuickOpen, When::Ide);
        add(ch(m, 'o'), Command::OpenRecent, When::Always);
        add(ch(m, 's'), Command::Save, When::Ide);
        add(ch(m, 'n'), Command::NewFile, When::Ide);
        add(ch(m, 'z'), Command::Undo, When::Ide);
        add(ch(m | Mods::SHIFT, 'z'), Command::Redo, When::Ide);
        add(ch(m, 'b'), Command::ToggleExplorer, When::Ide);
        add(ch(m, 'j'), Command::ToggleShell, When::Ide);
        add(ch(m | Mods::ALT, 'b'), Command::ToggleAgents, When::Ide);
        add(ch(m, 'q'), Command::Quit, When::Always);
        add(code(Mods::NONE, Code::F(12)), Command::GoToDefinition, When::Ide);
        add(code(Mods::NONE, Code::F(8)), Command::NextProblem, When::Ide);
        add(code(Mods::SHIFT, Code::F(8)), Command::PrevProblem, When::Ide);
        add(code(Mods::SHIFT, Code::F(12)), Command::FindReferences, When::Ide);
        add(ch(m, 'i'), Command::TriggerSuggest, When::Ide);
        add(ch(m | Mods::SHIFT, 'o'), Command::GoToSymbol, When::Ide);
        add(code(Mods::SHIFT, Code::PageUp), Command::ScrollPageUp, When::Always);
        add(code(Mods::SHIFT, Code::PageDown), Command::ScrollPageDown, When::Always);
        add(code(m, Code::Home), Command::ScrollTop, When::Always);
        add(code(m, Code::End), Command::ScrollBottom, When::Always);
        add(code(m, Code::ArrowUp), Command::ScrollPageUp, When::Always);
        add(code(m, Code::ArrowDown), Command::ScrollPageDown, When::Always);
        let k = ch(m, 'k');
        let mut seq = |second: Chord, command: Command| b.push(Binding { first: k, second: Some(second), command, when: When::Always });
        seq(ch(Mods::NONE, 'f'), Command::CloseFolder);
        seq(ch(m, 't'), Command::PickTheme);
        seq(ch(m, 'l'), Command::PickFont);
        seq(ch(m, 's'), Command::ShowShortcuts);
        seq(ch(m, 'k'), Command::ClearScreen);
        seq(ch(m, 'i'), Command::ShowHover);
        seq(ch(m, 'r'), Command::RenameSymbol);
        seq(ch(m, 'f'), Command::FormatDocument);
        seq(ch(Mods::NONE, 'z'), Command::ZoomPane);
        seq(ch(m, 'c'), Command::CopyHistory);
        Keymap { bindings: b, action_mods: m }
    }

    fn applies(when: When, ide: bool) -> bool {
        match when {
            When::Always => true,
            When::Ide => ide,
            When::Terminal => !ide,
        }
    }

    pub fn starts_sequence(&self, ev: &KeyEvent) -> Option<Chord> {
        self.bindings.iter().find(|b| b.second.is_some() && b.first.matches(ev)).map(|b| b.first)
    }

    pub fn second(&self, first: &Chord, ev: &KeyEvent) -> Option<Command> {
        self.bindings.iter().find(|b| b.first == *first && b.second.is_some_and(|s| s.matches(ev))).map(|b| b.command.clone())
    }

    pub fn single(&self, ev: &KeyEvent, ide: bool) -> Option<Command> {
        self.bindings.iter().find(|b| b.second.is_none() && Self::applies(b.when, ide) && b.first.matches(ev)).map(|b| b.command.clone())
    }

    /// El atajo de una orden, para mostrarlo («⌘K F»).
    pub fn label_for(&self, cmd: &Command, ide: bool) -> Option<String> {
        self.bindings.iter().find(|b| b.command == *cmd && Self::applies(b.when, ide)).map(|b| match b.second {
            Some(s) => format!("{} {}", b.first.label(), s.label()),
            None => b.first.label(),
        })
    }
}
