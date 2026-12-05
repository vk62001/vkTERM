# vkTERM 2 — traspaso para seguir trabajando

Estado al 4-12-2026 (segunda tanda, en el Mac mini) y cómo continuar sin preguntar al usuario lo que ya está decidido.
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
  `session.rs` (reabrir pestañas), `macos.rs` (menú «Salir», portapapeles), `actions.rs` (menús,
  memoria por carpeta), `explorer.rs`, `editor.rs` (también la edición de líneas), `palette.rs`,
  `script.rs` (pruebas con guion), `gutter.rs` (números de línea y subrayados), `syntax.rs`
  (resaltado con los colores del tema), `lsp.rs` (cliente LSP), `scm.rs` + `scm_view.rs`
  (control de código fuente), `links.rs` (⌘clic en el terminal).
- `third_party/iced_widget`: iced_widget 0.14.2 con **un** método más
  (`Content::with_editor`, ver su `VKTERM.md`); se usa con `[patch.crates-io]`.
- Lo demás (`vkterm-core`, `vkterm-session`, `vkterm-bench`, `vkterm-engine-alacritty`,
  `results/`, `docs/fase-1a/`) es de la Fase 1A: comparación de motores e interfaces.

## Compilar e instalar

```sh
rustup toolchain install 1.99.0          # la app necesita 1.99.0 (más rust-analyzer para el LSP)
scripts/fetch-libghostty-vt.sh           # descarga y comprueba libghostty-vt 1.0.1 (no se versiona)
cargo +1.99.0 build --release -p vkterm -p vkterm-reaper
scripts/bundle-macos.sh --install        # → /Applications/vkTERM 2.app (firma ad hoc)
```

En el **Mac mini** (M4, 16 GB, con Ollama cargado siempre: 8,5 GB) hay Rust por `brew install
rustup` (permiso del usuario del 4-12-2026, «que no choque con el modelo de IA»): compilar
siempre con `nice -n 19 … -j 3` y `PATH=/opt/homebrew/opt/rustup/bin:$PATH`. Allí no hay
credenciales de GitHub: los commits se suben desde la M5 o con un `git push` del usuario.

Pruebas: `cargo +1.99.0 test --release -p vkterm -p vkterm-model -p vkterm-mux -p vkterm-engine-ghostty`
(29 + 11 + 3 + 8) y `cargo test --release -- --test-threads=1` (36, las de la Fase 1A).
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
- Otros pasos: `run scm|explorer|new-window|definition|hover|next-problem|zone-N…`,
  `link FILA COL` (⌘clic en una celda, filas desde 0), `key f12`, `key alt+down`.
- `shot` captura la ventana activa (con varias ventanas, la del modelo).
- Para probar OSC 52 sin tocar el portapapeles del usuario: `clipboard_write = false` en el
  `settings.toml` del `VKTERM2_HOME` de prueba (sale el aviso y no se copia).
- El LSP se prueba con un proyecto pequeño (p. ej. `cargo new` en el scratchpad), no con
  este repositorio: rust-analyzer gasta mucha memoria y el Mac mini tiene el modelo cargado.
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

Segunda tanda (4-12-2026, todo con guion y capturas; nada con teclado físico):

- **Editor:** números de línea (margen propio que lee del editor de iced dónde quedó cada
  línea, también las partidas) y la línea del cursor resaltada; colores de sintaxis de los
  24 temas (gramáticas de syntect, grupos `syntax` del tema con caída al padre, como Micro).
  Edición de líneas: ⌘/ (⌘⇧7) ⌘] ⌘[ ⌘L ⌘⇧K ⌥↑ ⌥↓ ⌥⇧↑ ⌥⇧↓, ⌘↑ ⌘↓ (principio y fin; antes
  desplazaban el historial), ⌃G ir a la línea, ⌘C ⌘X sin selección = la línea.
- **LSP** (`lsp.rs`, un servidor por carpeta y lenguaje: rust-analyzer, typescript-language-
  server, pyright, gopls, sourcekit-lsp, clangd; busca los de la 0.6 y el PATH de la shell de
  inicio de sesión): errores y avisos subrayados, marca en el margen, recuento y mensaje de la
  línea en la barra de estado, F12 definición, ⌘K ⌘I información, F8 / ⇧F8 problemas.
- **Control de código fuente (⌃⇧G, ⌘⇧E vuelve)** como en la 0.6: rama, ↓↑, fusión en curso
  con el mensaje de git, grupos con letra y color, Espacio / Enter (diff en el editor) / → /
  ⌫ (pregunta), commit con Enter o ⌘Enter (sin nada preparado, pregunta), conflictos con otra
  rama antes de fusionar (`git merge-tree`, también en la barra de estado; la rama se recuerda
  por carpeta), y en ⌘⇧P pull, push (publica en el único remoto), sincronizar, fetch, comparar,
  abortar, actualizar.
- **Ventanas:** ⌘⇧N; cada pestaña es de una ventana (⌘T, ⌃Tab, ⌘1–9 no salen de ella; cerrar
  su última pestaña cierra la ventana; el botón de cerrar pregunta); la sesión las reabre.
  **Traer el IDE aquí:** `vkterm2 .` en una pestaña de terminal trae el IDE de esa carpeta con
  todo vivo; la otra vuelve a su terminal y lo dice. Desde fuera, se va a su pestaña.
- **Terminal:** ⌘clic en enlaces OSC 8 y en URL o rutas escritas (`ruta:línea:col` al editor
  del IDE; fuera del IDE, con su app; con ⌘ el puntero lo indica); OSC 52: los programas
  copian al portapapeles (`clipboard_write`, aviso en la barra) y nunca lo leen; ⌘V con solo
  una imagen la adjunta en Claude Code y Codex (⌃V), también en el modo terminal.
- Arreglos: `move_to` de iced dejaba la selección anterior y una línea inexistente tiraba la
  app (ahora `editor::place`); un aviso largo ya no tapa la barra de estado.

Tercera tanda (4-12-2026, con guion y capturas; nada con teclado físico). Con ella está todo
lo de la tabla de atajos de la 0.6 (`docs/keybindings.md` de `main`) que tiene sentido aquí:

- **Editor:** multicursor (⌘D siguiente aparición, ⌘⇧L todas, Esc vuelve a uno; se escribe,
  borra, mueve y pega en todos; ⌘C/⌘X copian una selección por línea y pegar tantas líneas
  como cursores pone una en cada uno; los cursores de más los dibuja `gutter::Carets`);
  brackets y comillas, sangría al pulsar Enter; guías de sangría; ⌘G ⌘⇧G (F3 fuera de
  macOS); ⌥⌘F reemplazar en el archivo; menú del clic derecho (con su atajo a la derecha,
  ↑ ↓ Enter); «Editor: dividir a la derecha / abajo» (la otra mitad tiene su cursor y
  desplazamiento; se escribe en la activa y el clic las intercambia, `Editor::focus_split`);
  autoguardado en ⌘⇧P (se recuerda; guarda al segundo de dejar de escribir; los archivos
  nuevos sin nombre, no); ⌘⌥← ⌘⌥→ y ⌃Tab ⌃⇧Tab pestañas del editor.
- **LSP:** ⇧F12 referencias, ⌘I sugerencias, ⌘K ⌘R renombrar, ⌘K ⌘F formato, ⌘⇧O símbolos.
- **Buscar:** ⌘⇧H reemplazar en los archivos (distingue mayúsculas; pregunta con el número de
  apariciones; los abiertos cambian en el editor y se deshacen con ⌘Z, los demás se guardan).
- **Git:** historial y blame del archivo, iniciar repositorio.
- **Explorador:** Espacio abre sin quitar el foco, una letra salta, Inicio/Fin, RePág/AvPág,
  → baja al primer hijo, ⌃H muestra `.git` y compañía, ⇧F10 y ⌘. (desde cualquier panel) el
  menú con el teclado.
- **Terminal y ventana:** ⌘B ⌘J ⌘P en el prompt de una pestaña de terminal la convierten en el
  IDE de su carpeta (⌘⇧P sigue siendo la paleta); ⌘K Z ampliar el panel; ⌘K ⌘C copiar todo
  el historial; «Fuente…» lista solo las monoespaciadas reales, se prueban al moverse, ← →
  cambian el tamaño.

Cuarta tanda (4-12-2026, guion y capturas): lo que antes quedaba distinto de la 0.6.

- **⌥⌘F** pregunta «Todas» o «Una a una (U)». Una a una selecciona cada aparición (desde el
  cursor, dando la vuelta) y pregunta abajo, sin tapar el editor: Enter reemplaza, S salta,
  T reemplaza todas las que quedan, Esc para. Los diálogos admiten más botones con su letra
  (`Dialog::others`).
- **Buscar en los archivos (⌘⇧F):** ⌘⇧H dentro de la búsqueda reemplaza lo buscado en todos
  los archivos (va directo a «con qué»).
- **Fuente de la interfaz:** pestañas, explorador y barras cambian al momento con «Fuente…»
  (`ui.rs`: `text` y `text_input` llevan la fuente actual, porque iced fija la de por defecto
  al arrancar).

## Lo que falta

1. **Solo el usuario, con teclado y pantalla reales** (una acción pequeña por mensaje).
   Primero lo de la tercera y cuarta tanda (⌥⌘F una a una, ⌘⇧H dentro de ⌘⇧F): «Fuente…» (⌘K ⌘L, flechas, Enter), ⌘D en el editor,
   clic derecho en el editor, dividir el editor. Después lo de la segunda: ⌘clic en un
   enlace, ⌘V de una imagen en Claude Code, ⌥↑↓ y ⌘⇧7, F12 y F8 (con fn), ⌃⇧G con un
   repositorio de verdad, dos ventanas con ⌘⇧N y `vkterm2 .` desde la otra; IME (japonés,
   chino…). Uso diario hasta que sustituya a la 0.6.
2. **Diferencia con la 0.6 que se queda así:** ⌘⇧P en el prompt abre la paleta en vez de
   convertir la pestaña en IDE (para eso, ⌘B ⌘J ⌘P).
3. **Hecho (5-12-2026):** `vkterm2` pasado a `main` (avance directo, sin mezclas). Queda,
   si el usuario quiere, la limpieza: quitar vkTERM 0.6, «vkTERM Test» e iTerm.

Comparar con la 0.6 en `main` (`docs/`, `CHANGELOG.md`) para no olvidar nada que el usuario
ya usaba.
