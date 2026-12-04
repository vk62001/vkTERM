//! Cliente de servidores de lenguaje (LSP): errores y avisos, ir a la definición e
//! información del símbolo. Un servidor por carpeta del IDE y lenguaje; se arranca al abrir
//! el primer archivo de ese lenguaje y se cierra con la carpeta.
//!
//! Los servidores son los de vkTERM 0.6 (`bin/vkterm-plugins install`) o los que haya en el
//! PATH de la shell de inicio de sesión: rust-analyzer, typescript-language-server, pyright,
//! gopls, sourcekit-lsp y clangd (los dos últimos, de Xcode).
//!
//! Todo lo lento (buscar el programa, arrancarlo, leer y escribir) va en hilos: la app solo
//! encola mensajes y, cuando la despiertan, recoge las respuestas con [`Lsp::poll`].

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock, mpsc};

use serde_json::{Value, json};

pub type Waker = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error = 1,
    Warning = 2,
    Info = 3,
    Hint = 4,
}

/// Un problema de un archivo. Las columnas están en UTF-16, como las manda el servidor.
#[derive(Clone, Debug, PartialEq)]
pub struct Diag {
    pub start: (usize, usize),
    pub end: (usize, usize),
    pub severity: Severity,
    pub message: String,
    pub source: String,
}

#[derive(Debug, PartialEq)]
pub enum Event {
    /// Ir a este archivo y posición (línea, columna UTF-16).
    Goto(PathBuf, usize, usize),
    /// Información del símbolo (texto plano).
    Hover(String),
    /// Un aviso para la barra de estado.
    Note(String),
    /// ⇧F12: dónde se usa (archivo, línea y columna UTF-16).
    References(Vec<(PathBuf, usize, usize)>),
    /// ⌘⇧O: símbolos del archivo (nombre, tipo, línea).
    Symbols(PathBuf, Vec<(String, String, usize)>),
    /// ⌘I: sugerencias (etiqueta, texto que se inserta, detalle).
    Completions(Vec<(String, String, String)>),
    /// Formato o cambio de nombre: cambios por archivo.
    Edits(Vec<(PathBuf, Vec<TextEdit>)>, &'static str),
}

/// Un cambio de texto del servidor (posiciones en UTF-16).
#[derive(Clone, Debug, PartialEq)]
pub struct TextEdit {
    pub start: (usize, usize),
    pub end: (usize, usize),
    pub text: String,
}

/// Aplica los cambios a un texto (todos referidos al texto original).
pub fn apply_edits(text: &str, edits: &[TextEdit]) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut starts = Vec::with_capacity(lines.len());
    let mut at = 0;
    for l in &lines {
        starts.push(at);
        at += l.len() + 1;
    }
    let offset = |(line, col16): (usize, usize)| -> usize {
        match lines.get(line) {
            Some(l) => starts[line] + byte_col(l, col16),
            None => text.len(),
        }
    };
    let mut spans: Vec<(usize, usize, &str)> = edits.iter().map(|e| (offset(e.start), offset(e.end).max(offset(e.start)), e.text.as_str())).collect();
    spans.sort_by_key(|s| std::cmp::Reverse((s.0, s.1)));
    let mut out = text.to_string();
    for (a, b, t) in spans {
        if a <= b && b <= out.len() && out.is_char_boundary(a) && out.is_char_boundary(b) {
            out.replace_range(a..b, t);
        }
    }
    out
}

fn text_edits(v: &Value) -> Vec<TextEdit> {
    v.as_array()
        .map(|a| a.iter().map(|e| TextEdit { start: pos(e.pointer("/range/start").unwrap_or(&Value::Null)), end: pos(e.pointer("/range/end").unwrap_or(&Value::Null)), text: e.get("newText").and_then(Value::as_str).unwrap_or("").to_string() }).collect())
        .unwrap_or_default()
}

/// Un WorkspaceEdit: `changes` o `documentChanges`.
fn workspace_edits(v: &Value) -> Vec<(PathBuf, Vec<TextEdit>)> {
    let mut out = Vec::new();
    if let Some(m) = v.get("changes").and_then(Value::as_object) {
        for (uri, edits) in m {
            if let Some(p) = path_of(uri) {
                out.push((p, text_edits(edits)));
            }
        }
    }
    if let Some(a) = v.get("documentChanges").and_then(Value::as_array) {
        for d in a {
            if let (Some(p), Some(edits)) = (d.pointer("/textDocument/uri").and_then(Value::as_str).and_then(path_of), d.get("edits")) {
                out.push((p, text_edits(edits)));
            }
        }
    }
    out
}

/// Texto que inserta una sugerencia, sin las marcas de fragmento ($1, ${2:x}).
fn plain_snippet(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '$' {
            match it.peek() {
                Some(d) if d.is_ascii_digit() => {
                    while it.peek().is_some_and(|d| d.is_ascii_digit()) {
                        it.next();
                    }
                    continue;
                }
                Some('{') => {
                    it.next();
                    while it.peek().is_some_and(|d| d.is_ascii_digit()) {
                        it.next();
                    }
                    if it.peek() == Some(&':') {
                        it.next();
                    }
                    let mut depth = 1;
                    for d in it.by_ref() {
                        match d {
                            '{' => depth += 1,
                            '}' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                        out.push(d);
                    }
                    continue;
                }
                _ => {}
            }
        }
        out.push(c);
    }
    out
}

fn symbol_kind(k: u64) -> &'static str {
    match k {
        2 => "módulo",
        5 => "clase",
        6 => "método",
        8 => "campo",
        9 => "constructor",
        10 => "enum",
        11 => "interfaz",
        12 => "función",
        13 => "variable",
        14 => "constante",
        22 => "variante",
        23 => "struct",
        26 => "tipo",
        _ => "",
    }
}

fn symbols_into(v: &Value, prefix: &str, out: &mut Vec<(String, String, usize)>) {
    for s in v.as_array().into_iter().flatten() {
        let name = s.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        let kind = symbol_kind(s.get("kind").and_then(Value::as_u64).unwrap_or(0)).to_string();
        // DocumentSymbol (con selectionRange e hijos) o SymbolInformation (con location).
        let line = s.pointer("/selectionRange/start/line").or_else(|| s.pointer("/location/range/start/line")).and_then(Value::as_u64).unwrap_or(0) as usize;
        let full = if prefix.is_empty() { name.clone() } else { format!("{prefix}::{name}") };
        out.push((full.clone(), kind, line));
        if let Some(children) = s.get("children") {
            symbols_into(children, &full, out);
        }
    }
}

/// El servidor de un lenguaje: nombre, programas posibles, argumentos y lenguajes LSP.
struct Spec {
    name: &'static str,
    programs: &'static [&'static str],
    args: &'static [&'static str],
    /// Cómo instalarlo, para el aviso cuando falta.
    hint: &'static str,
}

const RUST: Spec = Spec { name: "rust-analyzer", programs: &["rust-analyzer"], args: &[], hint: "rustup component add rust-analyzer" };
const TS: Spec = Spec { name: "typescript", programs: &["typescript-language-server"], args: &["--stdio"], hint: "npm i -g typescript typescript-language-server" };
const PYTHON: Spec = Spec { name: "pyright", programs: &["pyright-langserver", "basedpyright-langserver"], args: &["--stdio"], hint: "npm i -g pyright" };
const GO: Spec = Spec { name: "gopls", programs: &["gopls"], args: &[], hint: "go install golang.org/x/tools/gopls@latest" };
const SWIFT: Spec = Spec { name: "sourcekit-lsp", programs: &["sourcekit-lsp"], args: &[], hint: "viene con Xcode" };
const C: Spec = Spec { name: "clangd", programs: &["clangd"], args: &[], hint: "viene con Xcode (xcrun clangd)" };

/// Servidor y `languageId` de un archivo.
fn spec_for(path: &Path) -> Option<(&'static Spec, &'static str)> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "rs" => (&RUST, "rust"),
        "ts" | "mts" | "cts" => (&TS, "typescript"),
        "tsx" => (&TS, "typescriptreact"),
        "js" | "mjs" | "cjs" => (&TS, "javascript"),
        "jsx" => (&TS, "javascriptreact"),
        "py" | "pyi" => (&PYTHON, "python"),
        "go" => (&GO, "go"),
        "swift" => (&SWIFT, "swift"),
        "c" | "h" => (&C, "c"),
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => (&C, "cpp"),
        "m" => (&C, "objective-c"),
        "mm" => (&C, "objective-cpp"),
        _ => return None,
    })
}

/// El PATH de la shell de inicio de sesión: una app abierta desde el Finder no lo hereda,
/// y los servidores lo necesitan (cargo, node, go…).
fn login_path() -> &'static str {
    static P: OnceLock<String> = OnceLock::new();
    P.get_or_init(|| {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        let out = Command::new(shell).args(["-l", "-c", "printf %s \"$PATH\""]).stdin(Stdio::null()).stderr(Stdio::null()).output();
        let mut path = out.ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|p| !p.is_empty()).unwrap_or_default();
        let home = std::env::var("HOME").unwrap_or_default();
        for extra in [format!("{home}/.cargo/bin"), "/opt/homebrew/opt/rustup/bin".into(), "/opt/homebrew/bin".into(), "/usr/local/bin".into(), format!("{home}/.local/bin"), format!("{home}/go/bin"), "/usr/bin".into(), "/bin".into()] {
            if !path.split(':').any(|d| d == extra) {
                if !path.is_empty() {
                    path.push(':');
                }
                path.push_str(&extra);
            }
        }
        path
    })
}

/// Carpetas `lsp/bin` de vkTERM 0.6 (lo que instala `bin/vkterm-plugins`).
fn vkterm06_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(s) = std::env::var_os("VKTERM_STATE_DIR") {
        v.push(PathBuf::from(s).join("lsp/bin"));
    }
    // `vkterm` en ~/.local/bin apunta a bin/vkterm del repositorio de la 0.6.
    if let Some(home) = std::env::var_os("HOME") {
        if let Ok(real) = std::fs::canonicalize(PathBuf::from(home).join(".local/bin/vkterm")) {
            if let Some(repo) = real.parent().and_then(Path::parent) {
                v.push(repo.join("config/local/lsp/bin"));
            }
        }
    }
    v
}

fn find_program(spec: &Spec) -> Option<PathBuf> {
    for dir in vkterm06_dirs().into_iter().chain(std::env::split_paths(login_path())) {
        for p in spec.programs {
            let f = dir.join(p);
            if f.is_file() {
                return Some(f);
            }
        }
    }
    // sourcekit-lsp y clangd vienen con Xcode.
    for p in spec.programs {
        if let Ok(o) = Command::new("/usr/bin/xcrun").args(["--find", p]).stderr(Stdio::null()).output() {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if o.status.success() && !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
    }
    None
}

/// rust-analyzer solo busca Cargo.toml en la raíz y un nivel por debajo: si la raíz no
/// tiene uno, se le pasan los que haya hasta tres niveles (como hacía la 0.6).
fn rust_projects(root: &Path) -> Option<Value> {
    if root.join("Cargo.toml").is_file() {
        return None;
    }
    let mut found = Vec::new();
    let mut level = vec![root.to_path_buf()];
    for _ in 0..3 {
        let mut next = Vec::new();
        for dir in level {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                let name = e.file_name();
                if p.is_dir() && !matches!(name.to_str(), Some("target" | "node_modules" | ".git")) {
                    if p.join("Cargo.toml").is_file() {
                        found.push(p.join("Cargo.toml").to_string_lossy().into_owned());
                    }
                    next.push(p);
                }
            }
        }
        level = next;
    }
    (!found.is_empty()).then(|| json!({ "linkedProjects": found }))
}

pub fn uri(path: &Path) -> String {
    let mut s = String::from("file://");
    for b in path.to_string_lossy().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => s.push(b as char),
            _ => s.push_str(&format!("%{b:02X}")),
        }
    }
    s
}

pub fn path_of(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    Some(PathBuf::from(String::from_utf8(out).ok()?))
}

/// Columna en bytes → columna UTF-16 de una línea.
pub fn utf16_col(line: &str, byte: usize) -> usize {
    line.get(..byte.min(line.len())).unwrap_or(line).encode_utf16().count()
}

/// Columna UTF-16 → columna en bytes de una línea.
pub fn byte_col(line: &str, utf16: usize) -> usize {
    let mut n = 0;
    for (i, c) in line.char_indices() {
        if n >= utf16 {
            return i;
        }
        n += c.len_utf16();
    }
    line.len()
}

enum Pending {
    Initialize,
    Definition,
    Hover,
    References,
    Symbols(PathBuf),
    Completion,
    Format(PathBuf),
    Rename,
}

struct Server {
    spec: &'static Spec,
    root: PathBuf,
    out: mpsc::Sender<Value>,
    inbox: Arc<Mutex<VecDeque<Value>>>,
    next_id: i64,
    pending: HashMap<i64, Pending>,
    initialized: bool,
    /// Lo que se manda antes de que el servidor responda a `initialize`.
    backlog: Vec<Value>,
    /// Archivos abiertos en el servidor y su versión.
    open: HashMap<PathBuf, i32>,
    /// Trabajo en curso ($/progress) por token: título y porcentaje.
    progress: HashMap<String, String>,
    dead: bool,
}

impl Server {
    fn start(spec: &'static Spec, root: &Path, waker: Waker) -> Server {
        let (out, rx) = mpsc::channel::<Value>();
        let inbox = Arc::new(Mutex::new(VecDeque::new()));
        let (inbox2, root2) = (inbox.clone(), root.to_path_buf());
        let _ = std::thread::Builder::new().name(format!("lsp-{}", spec.name)).spawn(move || run(spec, &root2, rx, inbox2, waker));
        let mut s = Server { spec, root: root.to_path_buf(), out, inbox, next_id: 1, pending: HashMap::new(), initialized: false, backlog: Vec::new(), open: HashMap::new(), progress: HashMap::new(), dead: false };
        let init_options = if spec.name == RUST.name { rust_projects(root) } else { None };
        let params = json!({
            "processId": std::process::id(),
            "clientInfo": { "name": "vkTERM", "version": env!("CARGO_PKG_VERSION") },
            "rootUri": uri(root),
            "rootPath": root.to_string_lossy(),
            "workspaceFolders": [{ "uri": uri(root), "name": root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() }],
            "initializationOptions": init_options,
            "capabilities": {
                "general": { "positionEncodings": ["utf-16"] },
                "window": { "workDoneProgress": true },
                "workspace": { "configuration": true, "workspaceFolders": true },
                "textDocument": {
                    "synchronization": { "didSave": true, "dynamicRegistration": false },
                    "publishDiagnostics": { "relatedInformation": false },
                    "definition": { "linkSupport": true },
                    "hover": { "contentFormat": ["plaintext", "markdown"] },
                    "references": {},
                    "documentSymbol": { "hierarchicalDocumentSymbolSupport": true },
                    "completion": { "completionItem": { "snippetSupport": false } },
                    "formatting": {},
                    "rename": { "prepareSupport": false },
                },
                "workspace": { "workspaceEdit": { "documentChanges": true } },
            },
        });
        s.request_raw("initialize", params, Pending::Initialize);
        s
    }

    fn send(&mut self, msg: Value) {
        if self.initialized || msg.get("method").and_then(Value::as_str) == Some("initialize") {
            let _ = self.out.send(msg);
        } else {
            self.backlog.push(msg);
        }
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    fn request_raw(&mut self, method: &str, params: Value, kind: Pending) {
        let id = self.next_id;
        self.next_id += 1;
        self.pending.insert(id, kind);
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
    }

    fn shutdown(&mut self) {
        if self.initialized {
            let _ = self.out.send(json!({ "jsonrpc": "2.0", "id": 0, "method": "shutdown" }));
            let _ = self.out.send(json!({ "jsonrpc": "2.0", "method": "exit" }));
        }
        // Al soltar el canal, el hilo de escritura termina y mata el proceso.
    }
}

/// El hilo de un servidor: lo arranca, lee su salida en otro hilo y escribe lo que mande la app.
fn run(spec: &'static Spec, root: &Path, rx: mpsc::Receiver<Value>, inbox: Arc<Mutex<VecDeque<Value>>>, waker: Waker) {
    let push = |v: Value| {
        inbox.lock().unwrap_or_else(|e| e.into_inner()).push_back(v);
        waker();
    };
    let Some(program) = find_program(spec) else {
        push(json!({ "vkterm": "missing" }));
        return;
    };
    let child = Command::new(&program)
        .args(spec.args)
        .current_dir(root)
        .env("PATH", login_path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            push(json!({ "vkterm": "failed", "error": e.to_string() }));
            return;
        }
    };
    let mut stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let inbox2 = inbox.clone();
    let waker2 = waker.clone();
    let _ = std::thread::Builder::new().name(format!("lsp-{}-lee", spec.name)).spawn(move || {
        let mut r = BufReader::new(stdout);
        while let Some(v) = read_message(&mut r) {
            inbox2.lock().unwrap_or_else(|e| e.into_inner()).push_back(v);
            waker2();
        }
        inbox2.lock().unwrap_or_else(|e| e.into_inner()).push_back(json!({ "vkterm": "exited" }));
        waker2();
    });
    while let Ok(msg) = rx.recv() {
        let body = msg.to_string();
        if write!(stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).and_then(|_| stdin.flush()).is_err() {
            break;
        }
    }
    drop(stdin);
    // Un momento para que salga por su cuenta tras `exit`; si no, se mata.
    for _ in 0..20 {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn read_message(r: &mut impl BufRead) -> Option<Value> {
    let mut len = None;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(v) = line.strip_prefix("Content-Length:") {
            len = v.trim().parse::<usize>().ok();
        }
    }
    let mut buf = vec![0; len?];
    r.read_exact(&mut buf).ok()?;
    serde_json::from_slice(&buf).ok()
}

/// Texto de un `hover`: MarkupContent, MarkedString o una lista de ellos.
fn hover_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(hover_text).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n"),
        Value::Object(o) => o.get("value").map(hover_text).unwrap_or_default(),
        _ => String::new(),
    }
}

/// Quita lo de Markdown que estorba en texto plano (vallas de código).
fn plain(md: &str) -> String {
    md.lines().filter(|l| !l.trim_start().starts_with("```")).map(|l| if l.trim() == "---" { "" } else { l }).collect::<Vec<_>>().join("\n").trim().to_string()
}

fn location(v: &Value) -> Option<(PathBuf, usize, usize)> {
    let v = match v {
        Value::Array(a) => a.first()?,
        v => v,
    };
    let uri = v.get("uri").or_else(|| v.get("targetUri"))?.as_str()?;
    let range = v.get("range").or_else(|| v.get("targetSelectionRange"))?;
    let pos = range.get("start")?;
    Some((path_of(uri)?, pos.get("line")?.as_u64()? as usize, pos.get("character")?.as_u64()? as usize))
}

fn pos(v: &Value) -> (usize, usize) {
    (v.get("line").and_then(Value::as_u64).unwrap_or(0) as usize, v.get("character").and_then(Value::as_u64).unwrap_or(0) as usize)
}

pub struct Lsp {
    servers: HashMap<(PathBuf, &'static str), Server>,
    diags: HashMap<PathBuf, Vec<Diag>>,
    /// Lenguajes sin servidor ya avisados (una vez por sesión).
    warned: HashSet<&'static str>,
    waker: Waker,
}

impl Lsp {
    pub fn new(waker: Waker) -> Lsp {
        Lsp { servers: HashMap::new(), diags: HashMap::new(), warned: HashSet::new(), waker }
    }

    fn server_for(&mut self, root: &Path, path: &Path) -> Option<&mut Server> {
        let (spec, _) = spec_for(path)?;
        let key = (root.to_path_buf(), spec.name);
        if self.warned.contains(spec.name) && !self.servers.contains_key(&key) {
            return None;
        }
        let waker = self.waker.clone();
        let s = self.servers.entry(key).or_insert_with(|| Server::start(spec, root, waker));
        (!s.dead).then_some(s)
    }

    /// Si vale la pena abrir el archivo: tiene servidor y no se sabe ya que falta.
    pub fn can_open(&self, root: &Path, path: &Path) -> bool {
        let Some((spec, _)) = spec_for(path) else { return false };
        match self.servers.get(&(root.to_path_buf(), spec.name)) {
            Some(s) => !s.dead,
            None => !self.warned.contains(spec.name),
        }
    }

    pub fn is_open(&self, path: &Path) -> bool {
        self.servers.values().any(|s| s.open.contains_key(path))
    }

    /// Abre un archivo en su servidor (arrancándolo si hace falta).
    pub fn open(&mut self, root: &Path, path: &Path, text: &str) {
        let Some((_, lang)) = spec_for(path) else { return };
        let Some(s) = self.server_for(root, path) else { return };
        if s.open.contains_key(path) {
            return;
        }
        s.open.insert(path.to_path_buf(), 1);
        s.notify("textDocument/didOpen", json!({ "textDocument": { "uri": uri(path), "languageId": lang, "version": 1, "text": text } }));
    }

    /// El archivo cambió: se manda entero (sincronización completa).
    pub fn change(&mut self, path: &Path, text: &str) {
        for s in self.servers.values_mut() {
            if let Some(v) = s.open.get_mut(path) {
                *v += 1;
                let v = *v;
                s.notify("textDocument/didChange", json!({ "textDocument": { "uri": uri(path), "version": v }, "contentChanges": [{ "text": text }] }));
            }
        }
    }

    pub fn saved(&mut self, path: &Path) {
        for s in self.servers.values_mut().filter(|s| s.open.contains_key(path)) {
            s.notify("textDocument/didSave", json!({ "textDocument": { "uri": uri(path) } }));
        }
    }

    pub fn close(&mut self, path: &Path) {
        for s in self.servers.values_mut() {
            if s.open.remove(path).is_some() {
                s.notify("textDocument/didClose", json!({ "textDocument": { "uri": uri(path) } }));
            }
        }
        self.diags.remove(path);
    }

    /// Los archivos abiertos en algún servidor.
    pub fn open_paths(&self) -> Vec<PathBuf> {
        self.servers.values().flat_map(|s| s.open.keys().cloned()).collect()
    }

    /// Cierra los servidores de las carpetas que ya no están abiertas.
    pub fn retain_roots(&mut self, roots: &[PathBuf]) {
        let gone: Vec<_> = self.servers.keys().filter(|(r, _)| !roots.contains(r)).cloned().collect();
        for k in gone {
            if let Some(mut s) = self.servers.remove(&k) {
                for p in s.open.keys() {
                    self.diags.remove(p);
                }
                s.shutdown();
            }
        }
    }

    pub fn definition(&mut self, root: &Path, path: &Path, line: usize, col16: usize) -> bool {
        self.position_request(root, path, line, col16, "textDocument/definition", Pending::Definition)
    }

    pub fn hover(&mut self, root: &Path, path: &Path, line: usize, col16: usize) -> bool {
        self.position_request(root, path, line, col16, "textDocument/hover", Pending::Hover)
    }

    fn position_request(&mut self, root: &Path, path: &Path, line: usize, col16: usize, method: &str, kind: Pending) -> bool {
        let Some(s) = self.server_for(root, path) else { return false };
        if !s.open.contains_key(path) {
            return false;
        }
        s.request_raw(method, json!({ "textDocument": { "uri": uri(path) }, "position": { "line": line, "character": col16 } }), kind);
        true
    }

    pub fn references(&mut self, root: &Path, path: &Path, line: usize, col16: usize) -> bool {
        let Some(s) = self.server_for(root, path).filter(|s| s.open.contains_key(path)) else { return false };
        s.request_raw("textDocument/references", json!({ "textDocument": { "uri": uri(path) }, "position": { "line": line, "character": col16 }, "context": { "includeDeclaration": true } }), Pending::References);
        true
    }

    pub fn completion(&mut self, root: &Path, path: &Path, line: usize, col16: usize) -> bool {
        self.position_request(root, path, line, col16, "textDocument/completion", Pending::Completion)
    }

    pub fn symbols(&mut self, root: &Path, path: &Path) -> bool {
        let Some(s) = self.server_for(root, path).filter(|s| s.open.contains_key(path)) else { return false };
        s.request_raw("textDocument/documentSymbol", json!({ "textDocument": { "uri": uri(path) } }), Pending::Symbols(path.to_path_buf()));
        true
    }

    pub fn format(&mut self, root: &Path, path: &Path, tab: usize, spaces: bool) -> bool {
        let Some(s) = self.server_for(root, path).filter(|s| s.open.contains_key(path)) else { return false };
        s.request_raw("textDocument/formatting", json!({ "textDocument": { "uri": uri(path) }, "options": { "tabSize": tab, "insertSpaces": spaces } }), Pending::Format(path.to_path_buf()));
        true
    }

    pub fn rename(&mut self, root: &Path, path: &Path, line: usize, col16: usize, name: &str) -> bool {
        let Some(s) = self.server_for(root, path).filter(|s| s.open.contains_key(path)) else { return false };
        s.request_raw("textDocument/rename", json!({ "textDocument": { "uri": uri(path) }, "position": { "line": line, "character": col16 }, "newName": name }), Pending::Rename);
        true
    }

    pub fn diagnostics(&self, path: &Path) -> &[Diag] {
        self.diags.get(path).map(Vec::as_slice).unwrap_or(&[])
    }

    /// «rust-analyzer: Indexing 40%», si algún servidor de la carpeta está trabajando.
    pub fn status(&self, root: &Path) -> Option<String> {
        self.servers.values().filter(|s| s.root == root).find_map(|s| {
            if !s.initialized && !s.dead {
                return Some(format!("{}: arrancando…", s.spec.name));
            }
            s.progress.values().next().map(|p| format!("{}: {p}", s.spec.name))
        })
    }

    /// Recoge lo que mandaron los servidores.
    pub fn poll(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        for s in self.servers.values_mut() {
            let msgs: Vec<Value> = s.inbox.lock().unwrap_or_else(|e| e.into_inner()).drain(..).collect();
            for m in msgs {
                handle(s, m, &mut self.diags, &mut events, &mut self.warned);
            }
        }
        events
    }
}

fn handle(s: &mut Server, m: Value, diags: &mut HashMap<PathBuf, Vec<Diag>>, events: &mut Vec<Event>, warned: &mut HashSet<&'static str>) {
    match m.get("vkterm").and_then(Value::as_str) {
        Some("missing") => {
            s.dead = true;
            if warned.insert(s.spec.name) {
                events.push(Event::Note(format!("Sin servidor de lenguaje {} ({})", s.spec.name, s.spec.hint)));
            }
            return;
        }
        Some("failed") | Some("exited") => {
            s.dead = true;
            s.open.clear();
            if warned.insert(s.spec.name) {
                let why = m.get("error").and_then(Value::as_str).map(|e| format!(": {e}")).unwrap_or_default();
                events.push(Event::Note(format!("{} se cerró{why} ({})", s.spec.name, s.spec.hint)));
            }
            return;
        }
        _ => {}
    }
    let method = m.get("method").and_then(Value::as_str);
    let id = m.get("id").cloned();
    match (method, id) {
        // Petición del servidor: hay que contestar siempre.
        (Some(method), Some(id)) => {
            let result = match method {
                "workspace/configuration" => {
                    let n = m.pointer("/params/items").and_then(Value::as_array).map_or(0, Vec::len);
                    Value::Array(vec![Value::Null; n])
                }
                "workspace/workspaceFolders" => json!([{ "uri": uri(&s.root), "name": s.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() }]),
                _ => Value::Null,
            };
            let _ = s.out.send(json!({ "jsonrpc": "2.0", "id": id, "result": result }));
        }
        (Some("textDocument/publishDiagnostics"), None) => {
            let Some(path) = m.pointer("/params/uri").and_then(Value::as_str).and_then(path_of) else { return };
            let list = m.pointer("/params/diagnostics").and_then(Value::as_array).cloned().unwrap_or_default();
            let mut v: Vec<Diag> = list
                .iter()
                .map(|d| Diag {
                    start: pos(d.pointer("/range/start").unwrap_or(&Value::Null)),
                    end: pos(d.pointer("/range/end").unwrap_or(&Value::Null)),
                    severity: match d.get("severity").and_then(Value::as_u64) {
                        Some(2) => Severity::Warning,
                        Some(3) => Severity::Info,
                        Some(4) => Severity::Hint,
                        _ => Severity::Error,
                    },
                    message: d.get("message").and_then(Value::as_str).unwrap_or("").to_string(),
                    source: d.get("source").and_then(Value::as_str).unwrap_or(s.spec.name).to_string(),
                })
                .collect();
            v.sort_by_key(|d| (d.start, d.severity));
            diags.insert(path, v);
        }
        (Some("$/progress"), None) => {
            let token = m.pointer("/params/token").map(|t| t.to_string()).unwrap_or_default();
            let value = m.pointer("/params/value").cloned().unwrap_or(Value::Null);
            match value.get("kind").and_then(Value::as_str) {
                Some("end") => {
                    s.progress.remove(&token);
                }
                Some(_) => {
                    let title = value.get("title").and_then(Value::as_str).map(str::to_string).or_else(|| s.progress.get(&token).map(|t| t.split(" (").next().unwrap_or("").to_string())).unwrap_or_default();
                    let pct = value.get("percentage").and_then(Value::as_u64).map(|p| format!(" ({p}%)")).unwrap_or_default();
                    s.progress.insert(token, format!("{title}{pct}"));
                }
                None => {}
            }
        }
        (Some("window/showMessage"), None) => {
            if m.pointer("/params/type").and_then(Value::as_u64) == Some(1) {
                if let Some(t) = m.pointer("/params/message").and_then(Value::as_str) {
                    events.push(Event::Note(format!("{}: {}", s.spec.name, t.lines().next().unwrap_or(""))));
                }
            }
        }
        (None, Some(id)) => {
            let Some(kind) = id.as_i64().and_then(|i| s.pending.remove(&i)) else { return };
            let result = m.get("result").cloned().unwrap_or(Value::Null);
            match kind {
                Pending::Initialize => {
                    if m.get("error").is_some() {
                        s.dead = true;
                        events.push(Event::Note(format!("{} no arrancó", s.spec.name)));
                        return;
                    }
                    s.initialized = true;
                    let _ = s.out.send(json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }));
                    for msg in std::mem::take(&mut s.backlog) {
                        let _ = s.out.send(msg);
                    }
                }
                Pending::Definition => match location(&result) {
                    Some((p, l, c)) => events.push(Event::Goto(p, l, c)),
                    None => events.push(Event::Note("No se encontró la definición".into())),
                },
                Pending::Hover => {
                    let t = plain(&hover_text(result.get("contents").unwrap_or(&Value::Null)));
                    events.push(if t.is_empty() { Event::Note("Sin información".into()) } else { Event::Hover(t) });
                }
                Pending::References => {
                    let v: Vec<_> = result.as_array().into_iter().flatten().filter_map(|l| location(l)).collect();
                    events.push(if v.is_empty() { Event::Note("Sin referencias".into()) } else { Event::References(v) });
                }
                Pending::Symbols(path) => {
                    let mut v = Vec::new();
                    symbols_into(&result, "", &mut v);
                    events.push(if v.is_empty() { Event::Note("Sin símbolos".into()) } else { Event::Symbols(path, v) });
                }
                Pending::Completion => {
                    let items = result.get("items").unwrap_or(&result);
                    let v: Vec<(String, String, String)> = items
                        .as_array()
                        .into_iter()
                        .flatten()
                        .take(300)
                        .map(|i| {
                            let label = i.get("label").and_then(Value::as_str).unwrap_or("").trim().to_string();
                            let insert = i.pointer("/textEdit/newText").or_else(|| i.get("insertText")).and_then(Value::as_str).map(plain_snippet).unwrap_or_else(|| label.clone());
                            let detail = i.get("detail").and_then(Value::as_str).unwrap_or("").to_string();
                            (label, insert, detail)
                        })
                        .collect();
                    events.push(if v.is_empty() { Event::Note("Sin sugerencias".into()) } else { Event::Completions(v) });
                }
                Pending::Format(_) if m.get("error").is_some() => {
                    let err = m.pointer("/error/message").and_then(Value::as_str).unwrap_or("error");
                    events.push(Event::Note(format!("No se pudo dar formato: {}", err.lines().next().unwrap_or(err))));
                }
                Pending::Format(path) => {
                    let edits = text_edits(&result);
                    events.push(if edits.is_empty() { Event::Note("El formato ya está bien".into()) } else { Event::Edits(vec![(path, edits)], "Formato aplicado") });
                }
                Pending::Rename => match m.get("error").and_then(|e| e.get("message")).and_then(Value::as_str) {
                    Some(err) => events.push(Event::Note(format!("No se pudo cambiar el nombre: {err}"))),
                    None => events.push(Event::Edits(workspace_edits(&result), "Nombre cambiado")),
                },
            }
        }
        _ => {}
    }
}

impl Drop for Lsp {
    fn drop(&mut self) {
        for s in self.servers.values_mut() {
            s.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_y_columnas() {
        let p = Path::new("/tmp/una carpeta/ñ.rs");
        assert_eq!(uri(p), "file:///tmp/una%20carpeta/%C3%B1.rs");
        assert_eq!(path_of(&uri(p)).as_deref(), Some(p));
        let line = "let ñ = \"😀\";";
        let b = line.find('=').unwrap();
        assert_eq!(utf16_col(line, b), 6);
        assert_eq!(byte_col(line, 6), b);
        let after_emoji = line.rfind('"').unwrap();
        assert_eq!(byte_col(line, utf16_col(line, after_emoji)), after_emoji);
    }

    #[test]
    fn mensajes_con_cabecera() {
        let body = r#"{"jsonrpc":"2.0","id":1,"result":null}"#;
        let raw = format!("Content-Length: {}\r\nContent-Type: x\r\n\r\n{body}", body.len());
        let mut r = BufReader::new(raw.as_bytes());
        assert_eq!(read_message(&mut r).unwrap()["id"], 1);
        assert!(read_message(&mut r).is_none());
    }

    #[test]
    fn cambios_simbolos_y_sugerencias() {
        let e = |a: (usize, usize), b: (usize, usize), t: &str| TextEdit { start: a, end: b, text: t.into() };
        let text = "fn ñu() {\n  ñu()\n}";
        let out = apply_edits(text, &[e((0, 3), (0, 5), "gnu"), e((1, 2), (1, 4), "gnu"), e((1, 0), (1, 2), "    ")]);
        assert_eq!(out, "fn gnu() {\n    gnu()\n}");
        let ws = json!({ "documentChanges": [{ "textDocument": { "uri": "file:///a.rs", "version": 1 }, "edits": [{ "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 1 } }, "newText": "b" }] }] });
        assert_eq!(workspace_edits(&ws), vec![(PathBuf::from("/a.rs"), vec![e((0, 0), (0, 1), "b")])]);
        let syms = json!([{ "name": "S", "kind": 23, "selectionRange": { "start": { "line": 2 } }, "children": [{ "name": "f", "kind": 6, "selectionRange": { "start": { "line": 3 } } }] }]);
        let mut v = Vec::new();
        symbols_into(&syms, "", &mut v);
        assert_eq!(v, vec![("S".into(), "struct".into(), 2), ("S::f".into(), "método".into(), 3)]);
        assert_eq!(plain_snippet("println!(${1:x}, $2)$0"), "println!(x, )");
    }

    #[test]
    fn definicion_e_informacion() {
        let loc = json!([{ "targetUri": "file:///a/b.rs", "targetRange": {}, "targetSelectionRange": { "start": { "line": 3, "character": 4 }, "end": {} } }]);
        assert_eq!(location(&loc), Some((PathBuf::from("/a/b.rs"), 3, 4)));
        let h = json!({ "kind": "markdown", "value": "```rust\nfn main()\n```\n\nPunto de entrada" });
        assert_eq!(plain(&hover_text(&h)), "fn main()\n\nPunto de entrada");
    }
}
