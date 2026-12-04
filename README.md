# vkTERM 2

Terminal diario para macOS con pestañas y divisiones que, con `vkterm2 CARPETA`, convierte
una pestaña en un IDE como VS Code: explorador con git, editor, Shell abajo y Claude Code y
Codex a la derecha. Rust de punta a punta: iced 0.14 (interfaz), libghostty-vt 1.0.1
(emulación), codificador de teclas y PTY propios. Sin Ghostty, Zellij, Micro ni AppleScript.

Versión `2.0.0-alpha.1`. vkTERM 0.6 sigue intacta (otro nombre e identificador).

Para seguir el desarrollo (estado, reglas, cómo probar y lo que falta): [docs/TRASPASO.md](docs/TRASPASO.md).

## Instalar

```sh
scripts/fetch-libghostty-vt.sh          # una vez: libghostty-vt 1.0.1 (sha256 comprobado)
scripts/bundle-macos.sh --install       # compila y copia «vkTERM 2.app» a /Applications
```

Dentro de un panel de vkTERM 2, `vkterm2 .` abre la carpeta actual como IDE en esa
pestaña (la CLI está en el PATH de los paneles). Fuera, `vkterm2 CARPETA` abre una pestaña
nueva en la app que esté abierta.

## Atajos (⌘ en macOS)

| Atajo | Qué hace |
|---|---|
| ⌘T · ⌘W · ⌘⇧W | Pestaña nueva · cerrar lo que tiene el foco · cerrar la pestaña |
| ⌘⇧N (⌘N en un terminal) | Ventana nueva |
| ⌘1–⌘9 · ⌃Tab | Ir a la pestaña · siguiente (en el IDE, ⌘1–⌘5 son las zonas y ⌃Tab las pestañas del editor) |
| ⌘D · ⌘⇧D | Dividir a la derecha · hacia abajo |
| ⌘⌥ + flechas · ⌘[ ⌘] | Foco al panel vecino · anterior / siguiente |
| ⌘C · ⌘V · ⌘A | Copiar · pegar (aviso antes de pegar varias líneas) · seleccionar todo |
| ⌘F | Buscar en el terminal (con historial) o en el archivo |
| ⇧RePág · ⇧AvPág · ⌘↑ · ⌘↓ | Historial |
| ⌘+ · ⌘- · ⌘0 | Tamaño de letra |
| ⌘⇧P · ⌘K ⌘S | Paleta de órdenes · atajos |
| ⌘K ⌘T · ⌘K ⌘L | Tema (24 de VS Code, con vista previa) · fuente |
| ⌘O | Carpetas recientes |
| ⌘B · ⌘J · ⌥⌘B | IDE: explorador · Shell · agentes (ocultar no cierra). En el prompt de un terminal, ⌘B ⌘J ⌘P lo convierten en el IDE de su carpeta |
| ⌘P · ⌘⇧F · ⌃⇧G | IDE: abrir archivo · buscar en los archivos · cambios de git |
| ⌘S · ⌘N · ⌘Z · ⌘⇧Z | Editor: guardar · archivo nuevo · deshacer · rehacer |
| ⌘D · ⌘⇧L · Esc | Editor: cursor en la siguiente aparición · en todas · volver a uno |
| ⌘/ (⌘⇧7) · ⌘] ⌘[ · ⌘L · ⌘⇧K · ⌥↑↓ · ⌥⇧↑↓ | Editor: comentar · sangría · seleccionar, borrar, mover y duplicar la línea |
| ⌘G ⌘⇧G · ⌥⌘F · ⌘⇧H | Siguiente / anterior coincidencia · reemplazar en el archivo (todas o una a una) · en los archivos (también dentro de ⌘⇧F) |
| F12 · ⇧F12 · ⌘I · ⌘K ⌘I | Definición · referencias · sugerencias · información (servidor de lenguaje) |
| ⌘K ⌘R · ⌘K ⌘F · ⌘⇧O · F8 | Renombrar · formato · símbolos · siguiente problema |
| ⌘K Z · ⌘K ⌘C | Ampliar el panel · copiar todo su historial |
| ⌘K F | Cerrar la carpeta: la pestaña vuelve a ser el terminal de antes, intacto |
| ⌘Q | Salir (también desde el menú o el botón de cerrar; siempre pregunta, y avisa si hay programas en marcha o archivos sin guardar) |

Clic derecho:
- **En un terminal:** copiar, pegar, dividir y limpiar.
- **En el explorador** (también ⌘. o ⇧F10): archivo y carpeta nuevos, renombrar, mover a la Papelera, copiar la ruta, mostrar en el Finder, abrir un terminal ahí y mostrar `.git` (⌃H).
- **En el editor:** cortar, copiar, pegar, seleccionar todo, definición, referencias y la paleta.

En la paleta (⌘⇧P) también: dividir el editor, autoguardado, historial y blame del archivo.

Los agentes no se lanzan sin consentimiento: Enter (o «Iniciar») en su panel. Cada carpeta
recuerda sus archivos abiertos, carpetas desplegadas y zonas. git (preparar, confirmar,
subir, bajar) está en la paleta y se ejecuta en segundo plano.

**Al volver a abrir la app se reabren tus pestañas:** sus divisiones, la carpeta de cada
terminal y los IDE con sus archivos. Los programas y el historial de cada terminal no se
recuperan (son terminales nuevos). Se guarda al salir y cada pocos segundos, por si macOS
cierra la app sin avisar. Si la carpeta de un IDE aún no existe (un disco externo sin
montar al iniciar sesión), la pestaña espera y el IDE se abre en cuanto aparece. Si cierras
la última pestaña, la próxima vez empieza de cero.

## Piezas

| Crate | Qué es |
|---|---|
| `vkterm-model` | La única autoridad: pestañas, árbol de paneles, foco, modo terminal/IDE, atajos y secuencias (puro, con pruebas) |
| `vkterm-mux` | Terminales vivos: PTY + motor + hilos lector y escritor; cierre en segundo plano; vigilante de procesos |
| `vkterm-term` | Tipos comunes, codificador de teclas y ratón propio (vectores del protocolo Kitty), pegado seguro, anchos |
| `vkterm-engine-ghostty` | libghostty-vt por su ABI C: pantalla, historial, búsqueda, colores, OSC 7 |
| `vkterm-pty`, `vkterm-reaper` | PTY propio (una sesión por panel) y vigilante que limpia si la app muere |
| `apps/vkterm` | La app (iced): vistas, enrutador de teclado, explorador, editor, paleta, git, CLI |

Ajustes en `~/Library/Application Support/io.github.vk62001.vkTERM2/` (`settings.toml`,
`state.json`, socket de la CLI con permisos 0600). git se ejecuta con `core.fsmonitor`
desactivado: abrir una carpeta no ejecuta código del repositorio.

## Pruebas

```sh
cargo +1.99.0 test --release -p vkterm -p vkterm-model -p vkterm-mux -p vkterm-engine-ghostty
cargo test --release -- --test-threads=1      # las de la Fase 1A
```

De punta a punta con guion (sintético: no sustituye a la prueba con el teclado físico):
`VKTERM2_HOME=/tmp/x VKTERM2_SCRIPT=guion.txt VKTERM2_WINDOW=x,y,ancho,alto target/release/vkterm2`
(formato en `apps/vkterm/src/script.rs`; `shot archivo.png` guarda la imagen de la ventana,
`menu-quit` elige «Salir» en el menú). Con un guion en marcha la app ignora el teclado real.

**Teclado físico:** el 4-12-2026 se escribió `echo á ñ @ € ü` con el teclado español ISO real
y llegó a la shell byte a byte (acento y diéresis como teclas muertas, ⌥2, ⌥E, Enter).
**Pendiente:** IME (japonés, chino…), sin probar con un teclado real.

## Fase 1A (histórico)

Los prototipos y las mediciones con los que se eligió iced + libghostty-vt siguen en
`apps/poc-*`, `crates/vkterm-{core,session,bench,engine-alacritty}`, `docs/fase-1a/` y
`results/`.
