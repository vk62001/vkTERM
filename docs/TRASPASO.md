# vkTERM 2 — traspaso para seguir trabajando

Estado al 4-12-2026 y cómo continuar sin preguntar al usuario lo que ya está decidido.
Léelo entero antes de tocar nada.

## Qué es y dónde está

vkTERM 2 sustituye a vkTERM 0.6 (Ghostty + Zellij + Micro + plugins WASM), que es lo que
hay en `main`. Es una app nativa: **iced 0.14 + libghostty-vt + codificador de teclas y PTY
propios**, solo macOS por ahora. Se trabaja en la rama **`vkterm2`** de este repositorio;
`main` sigue siendo la 0.6 hasta que vkTERM 2 la sustituya en el día a día del usuario.

- `crates/vkterm-model`: la única autoridad (pestañas, árbol de paneles, foco, modo
  terminal/IDE, atajos, secuencias ⌘K). Puro, sin E/S, con pruebas.
- `crates/vkterm-mux`: terminales vivos (PTY + motor + hilos), vigilante de procesos.
- `crates/vkterm-term`: tipos comunes, codificador de teclas/ratón (vectores del protocolo
  Kitty), pegado seguro, anchos.
- `crates/vkterm-engine-ghostty`: libghostty-vt por su ABI C.
- `apps/vkterm` (binario `vkterm2`): la app. `main.rs` (vistas, actualización, efectos),
  `router.rs` (teclado antes que nadie), `term_view.rs`, `keys.rs` (teclas muertas = composición),
  `session.rs` (reabrir pestañas), `macos.rs` (menú «Salir»), `actions.rs` (menús, git,
  memoria por carpeta), `explorer.rs`, `editor.rs`, `palette.rs`, `script.rs` (pruebas con guion).
- Lo demás (`vkterm-core`, `vkterm-session`, `vkterm-bench`, `vkterm-engine-alacritty`,
  `results/`, `docs/fase-1a/`) es de la Fase 1A: comparación de motores e interfaces.

## Compilar e instalar

```sh
rustup toolchain install 1.99.0          # la app necesita 1.99.0
scripts/fetch-libghostty-vt.sh           # descarga y comprueba libghostty-vt 1.0.1 (no se versiona)
cargo +1.99.0 build --release -p vkterm -p vkterm-reaper
scripts/bundle-macos.sh --install        # → /Applications/vkTERM 2.app (firma ad hoc)
```

Pruebas: `cargo +1.99.0 test --release -p vkterm -p vkterm-model -p vkterm-mux -p vkterm-engine-ghostty`
(20 + 9 + 3 + 7) y `cargo test --release -- --test-threads=1` (36, las de la Fase 1A).
Herramientas: Xcode, `rg` (ripgrep, para ⌘⇧F), git; `claude` y `codex` para los paneles de agentes.

## Reglas de trabajo (decididas por el usuario)

- Responder siempre en **español**, en lenguaje llano. El usuario no quiere guías largas.
- vkTERM 2: **hacerlo todo uno mismo, sin pedir permiso paso a paso** («todo hazlo tu, ya no
  pidas permiso, dame el producto final»). Informar del avance, no pedir visto bueno.
- Cuando haga falta una persona (teclado físico, mirar la pantalla, un permiso de macOS),
  pedir **una sola acción pequeña** por mensaje y comprobar el resultado uno mismo.
- **Nunca** dar por hecha una prueba física simulada. Los guiones son sintéticos.
- Commits y push solo a la rama `vkterm2`. Nada a `main` sin que el usuario lo pida.
- No tocar la instalación de vkTERM 0.6 (`/Applications/vkTERM.app`), que el usuario usa a diario.
- ⌘Q, «Salir» del menú y el botón de cerrar **siempre preguntan** (decisión del 4-12-2026).
- Teclado español ISO: las dos ⌥ escriben caracteres (⌥2 = @, ⌥E = €); las acciones de
  vkTERM van con ⌘. Los atajos se buscan por el carácter de la distribución (⌘+ funciona).

## Cómo probar sin molestar

Pruebas de punta a punta con guion (formato en `apps/vkterm/src/script.rs`):

```sh
VKTERM2_HOME=/tmp/x VKTERM2_SCRIPT=guion.txt VKTERM2_WINDOW=x,y,ancho,alto target/release/vkterm2
```

- `VKTERM2_HOME` aísla ajustes, estado y socket: nunca uses el estado real del usuario.
- Con un guion la app **ignora el teclado real**. Pon la ventana donde no estorbe (`VKTERM2_WINDOW`).
- `shot x.png` guarda la imagen de la ventana (captura de iced; `screencapture` necesita
  permiso de Grabación de pantalla). Espera 250 ms sin mensajes antes de capturar: iced
  cambia el editor interno en cada recolocación y una captura tomada entre una recolocación
  y el dibujo siguiente sale **con el editor vacío** (solo en la captura, no en pantalla).
- `quit` sale a la fuerza; `menu-quit` elige «Salir» en el menú (ahora pregunta).
- Para probar como lo abre el usuario (LaunchServices):
  `open -n -W --env VKTERM2_HOME=… --env VKTERM2_SCRIPT=… "/Applications/vkTERM 2.app"`.
- En macOS no hay `timeout`. `perl -e 'alarm 60; exec @ARGV' "/ruta con espacios"` **falla
  en silencio** (parte la ruta por el espacio y devuelve 0): usa rutas sin espacios o `open -W`.
- `VKTERM2_TRACE=dir` guarda la salida y las respuestas de cada PTY.
- Para saber por qué se cerró la app del usuario: `/usr/bin/log show --predicate 'processID == N'`
  (p. ej. `performKeyEquivalent` → `terminate:` frente a nuestra acción `vktermQuit:`).
- Una prueba física del teclado se puede comprobar sin preguntar: decodificar la última
  línea de `~/.zsh_history` (oh-my-zsh, metacodificado: 0x83 escapa el byte siguiente ^0x20)
  y mirar la hora de acceso del tty de la shell de vkTERM 2.

## Hecho y comprobado

Terminal con pestañas y divisiones; modo IDE (`vkterm2 CARPETA`: explorador, editor, Shell,
Claude Code, Codex; «una carpeta = un IDE»; ⌘K F devuelve el terminal intacto); 24 temas
de VS Code; ⌘F en terminal y editor; ⌘⇧F; clic derecho en terminal y explorador; git desde
la paleta; memoria por carpeta; **reabrir pestañas** al volver a abrir la app (divisiones,
carpeta de cada terminal, IDE con sus archivos; un IDE cuya carpeta aún no existe —disco
externo sin montar— se abre cuando aparece); ⌘Q siempre pregunta. Teclado físico español
ISO comprobado el 4-12-2026: teclas muertas (´ ¨), ⌥2, ⌥E, Enter.

## Lo que falta (en este orden)

1. **Editor:** números de línea (el `text_editor` de iced no tiene margen: hay que dibujarlo
   al lado, sincronizado con el desplazamiento) y los colores de sintaxis de los temas de VS
   Code (hoy usa los temas de `iced_highlighter`).
2. **LSP:** errores y avisos, ir a la definición (la 0.6 lo tenía).
3. **Source Control (⌃⇧G)** completo como en la 0.6, con el aviso de conflictos antes de
   fusionar (`git merge-tree`).
4. **Ventanas:** varias ventanas y «traer el IDE aquí» (`vkterm2 .` en otra pestaña se
   queda con un IDE abierto en otra parte).
5. **Terminal:** enlaces OSC 8 y ⌘clic en rutas y URL; política del portapapeles OSC 52;
   pegar imágenes en los paneles de Claude y Codex.
6. **Solo el usuario:** IME (japonés, chino…) con teclado real; uso diario hasta que
   sustituya a la 0.6.
7. **Al final:** fusionar `vkterm2` en `main` (cuando el usuario lo diga) y limpieza
   (quitar vkTERM 0.6, «vkTERM Test» e iTerm si el usuario quiere).

Comparar con la 0.6 en `main` (`docs/`, `CHANGELOG.md`) para no olvidar nada que el usuario
ya usaba.
