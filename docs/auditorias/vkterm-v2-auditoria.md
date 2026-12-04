# vkTERM 2.0 — Fase 0: auditoría integral y estudio de reconstrucción

| | |
|---|---|
| **Fecha** | 22-11-2026 |
| **Autor** | Claude Code (Opus 5.5), revisión de ChatGPT («aprobado con ajustes») |
| **Versión auditada** | rama `atajos-sin-perfil`, HEAD `1ddd356f33a8`, VERSION 0.6.0 + 3 archivos sin commit |
| **Equipo** | macOS 27.0 (26A425), Apple Silicon (arm64) |
| **Alcance** | Solo auditoría e investigación. No se cambió código ni configuración, no se instaló nada y no se tocaron las sesiones vivas. Este es el único archivo nuevo |

## Cómo leer este informe

**Clase de cada hallazgo**

| Clase | Significado |
|---|---|
| **confirmado** | Visto en el código **y** comprobado hoy en vivo, o con un registro fechado del proyecto que muestra que ocurrió |
| **reproducible** | Hay una reproducción documentada, con fecha y resultado, en el repositorio o en las notas del proyecto |
| **probable** | El mecanismo está en el código, pero no se ejecutó |
| **no verificado** | Se afirma en algún sitio, pero no se pudo comprobar |

**Gravedad:** crítica / alta / media / baja. **Tipo:** *diseño* (nace de repartir la
autoridad entre programas) o *puntual* (un fallo concreto que se arregla en su sitio).

**Marcas**
- **[vivo]**: comprobado hoy en esta máquina, con `ps`, `nm`, `ls` o `cat`, sin conectarse a las sesiones.
- Las rutas son relativas a la raíz del repositorio y van como `archivo:línea`.

**Lo ejecutado frente a lo propuesto**
- Los resultados de pruebas **ejecutadas hoy** están solo en §2.8.
- Los criterios de las secciones 8 y 9 son **propuestas, no ejecuciones**.
- Ninguna prueba de rendimiento, de una hora o en Windows o Linux se ha ejecutado.

**Estimaciones:** las cifras de esfuerzo están marcadas como *estimación no validada*.

---

## 1. Resumen ejecutivo

**Qué es vkTERM 0.6.** Una copia local de Ghostty.app (vkTERM.app) que, con
`vkterm .`, convierte una pestaña en un IDE tipo VS Code. Lo hace con:
- Zellij 0.45.1 (con dos parches propios);
- Micro 2.0.15;
- un plugin propio en Rust → WASM (~9 000 líneas);
- 17 scripts de zsh;
- AppleScript.

**El diagnóstico.**
- **La causa raíz es de diseño, no de lenguaje.** La autoridad sobre el modo de la
  pestaña, el teclado, el foco, la disposición y los procesos está repartida en
  **cinco programas**. Se coordinan por canales sin confirmación:
  - bytes «Alt» dentro del flujo de teclado;
  - AppleScript sondeado cada 2 s;
  - pulsaciones inyectadas en Micro y lectura de su pantalla;
  - archivos de estado.

  Cada junta tiene su propio arreglo con temporizadores y reintentos (§2.7, §3.1).
  Reescribir lo mismo en Rust, con las mismas juntas, fallaría igual.
- **Defectos.** Se catalogan 40.
  - Los 6 de mayor gravedad son de diseño o de seguridad.
  - Dos se confirmaron hoy en vivo:
    - el lanzador instalado **no** lleva la espera de 30 s que el CHANGELOG da por hecha;
    - hay un registro de pestaña huérfano de una sesión que ya no existe.
- **Seguridad, la prioridad.** Cuatro hallazgos:
  - abrir una carpeta ejecuta código del repositorio (git `core.fsmonitor`, LSP), sin «confianza en la carpeta»;
  - el plugin acepta órdenes de **cualquier** proceso de la sesión, incluidos los agentes;
  - nombres de archivo con caracteres de control se teclean en la línea de comandos de Micro;
  - los permisos de Zellij se conceden solos.
- **Pruebas.**
  - Hoy pasan **91/91 tests de Rust** y **43/43 de Python**, más dos comprobaciones de configuración.
  - Cubren la lógica pura, no la integración.
  - Las pruebas de integración existentes tienen falsos positivos documentados (§2.9).
  - No cubren: salida masiva, redimensionado continuo, Unicode ancho, arranques concurrentes, caídas del servidor, memoria a largo plazo.
  - No hay nada en Windows ni en Linux.

**La recomendación.**
- **Ruta B con una prueba vertical nativa desde la Fase 1.**
  - Primero un núcleo Rust sin interfaz (estado, foco, teclado, PTY, motor), probado sin AppleScript.
  - Enseguida una ventana nativa fina, que retira los riesgos de teclado e IME, de renderizado y de procesos en los tres sistemas.
- **Interfaz y motor, sin cerrar.**
  - Interfaz: **GPUI e iced** compiten en la Fase 1A con criterios fijados de antemano.
  - Motor: **alacritty_terminal y libghostty-vt 1.0.1** compiten igual.
  - Favoritos provisionales: GPUI y alacritty_terminal (§5.9), sin decidir hasta tener evidencia.
- **Procesos.**
  - Sin servidor de sesiones persistente: una sesión dura lo que su ventana, como hoy dura lo que su pestaña.
  - Sí con un **vigilante mínimo de procesos** para cumplir V9: que no queden huérfanos ni tras un `kill -9` de la app.
- **Plataformas.** macOS, Windows y Linux, con pruebas reales en cada uno desde la Fase 1.
- **vkTERM 0.6.** Se congela y solo se arregla lo crítico (fuera de esta fase).

---

## 2. Estado verificado de vkTERM actual

### 2.1 Entorno auditado [vivo]

| Pieza | Estado |
|---|---|
| vkTERM.app | `/Applications/vkTERM.app`, lanzador del 3-11-2026 + `ghostty` (Ghostty 1.3.1 parcheado; compilación en `~/Library/Application Support/vkterm/ghostty-1.3.1`) |
| Zellij | 0.45.1 de Homebrew en el PATH y 0.45.1 parcheado en `~/Library/Application Support/vkterm/zellij-0.45.1`. **Las dos sesiones vivas corren con el parcheado** |
| Micro | 2.0.15 (commit 6a62575b) |
| Sesiones vivas | `vk-sqloyalti-app-3e236a` y `vk-sqlealtad-kpi-91834d`, cada una con su `bin/vkterm` y su cliente de Zellij |
| Herramientas | cargo 1.97.1, target `wasm32-wasip1`, Python 3.9.6 |
| Límite de descriptores | `launchctl limit maxfiles` → soft **256** |

### 2.2 Topología real de procesos (modo IDE)

```
vkTERM.app/Contents/MacOS/vkTERM  (lanzador C: lee VKTermHome del Info.plist,
 │                                  exporta VKTERM_HOME, VKTERM_APP_ID, ZDOTDIR)
 └─ execv → ghostty --config-default-files=false --config-file=<repo>/config/ghostty/vkterm.ghostty   [vivo]
     └─ PTY de la pestaña → /usr/bin/login → zsh -l (ZDOTDIR=config/zsh → carga vkterm.zsh)
         └─ /bin/zsh bin/vkterm .        (trabajo en primer plano del shell; el shell espera debajo)
             ├─ osascript (claim)        activa la tabla `vkterm` de Ghostty en ESA pestaña
             ├─ bin/vkterm-surface keep  (vigilante: re-activa la tabla cada 2 s)
             └─ bin/vkterm-workspace → exec zellij --config-dir config/local/zellij/<huella> --session vk-<carpeta>-<huella>
                  (cliente de Zellij sobre el PTY de Ghostty)
                  └─ servidor de Zellij (daemon, PPID 1) [vivo]
                       ├─ PTY → bin/vkterm-editor → micro (+ plugin Lua vkterm, + µlsp → servidores LSP)
                       ├─ PTY → bin/vkterm-shell → $SHELL
                       ├─ PTY → claude   (start_suspended: Enter lo arranca)
                       ├─ PTY → codex    (start_suspended)
                       └─ plugin vkterm (WASM, dentro del servidor): explorador/controlador,
                          barra de estado y ventanas flotantes (paleta, menú, temas, confirmaciones…)
                          └─ run_command: vkterm-git (≈5 s), vkterm-permissions (10 s), vkterm-state,
                             vkterm-theme, vkterm-font, vkterm-open, osascript, pbcopy, open -R…
```

**Evidencias**
- Lanzador: `scripts/vkterm-app-launcher.c:42-69`.
- Decisión de abrir el IDE en el sitio: `bin/vkterm:66-69`.
- Título único (OSC 2) y `claim`: `bin/vkterm:216-226`.
- Vigilante `keep`: `bin/vkterm:246`.
- `exec` de Zellij: `bin/vkterm-workspace:159-172`.
- Disposición de los paneles: `config/zellij/layouts/vkterm.kdl:16-28`.

**Cómo vuelve el shell de antes (⌘K F).** Es el mismo shell en el mismo PTY, que
esperaba a que terminara su trabajo en primer plano:
- `bin/vkterm` guarda el cursor (`\e7`, `bin/vkterm:262`) y lo restaura con `\e8\e[J` (`bin/vkterm:257`);
- `push-line` devuelve lo que se estaba escribiendo (`config/zsh/vkterm.zsh:32-42`).

**Cómo decide `vkterm .`** (`bin/vkterm`)
- Lo abre en la pestaña actual.
- O «trae el IDE aquí»: escribe `handoff`, manda ⌥\` a la otra pestaña por AppleScript
  (Detach de Zellij) y espera hasta 10 s a que muera su pid (`bin/vkterm:118-128`).
- O abre una ventana nueva.
- O va a la pestaña donde ya está.

La unicidad «una carpeta = una pestaña» es solo un archivo de aviso, `projects/<md5>/surface`, escrito sin atomicidad (`bin/vkterm:190-196`).

### 2.3 Quién controla qué

| Asunto | Dueños | Mecanismo |
|---|---|---|
| Tecla física | macOS → Ghostty | La tabla de atajos `vkterm` está activa **por pestaña**, pero quien la activa es un **proceso externo** (AppleScript): `claim`, `keep`, `release`, `reactivate`, `settle` (`bin/vkterm-surface:60-197`) |
| Atajos ⌘ del IDE | Ghostty → Zellij → plugin | ⌘X se convierte en bytes `esc:X` (`config/ghostty/vkterm.ghostty:126-298`); Zellij, en modo `locked`, los traduce a `MessagePlugin` (`config/zellij/config.kdl:21`, `265-395`); llegan a `pipe()` → `dispatch()` (`plugins/vkterm/src/main.rs:431-459`, `553-635`) |
| Modo de Zellij | Zellij | Fuera de `locked` y `normal` (Panel, Pestaña, Redimensionar, Scroll), **no existe ningún atajo Alt**, pero Ghostty los sigue enviando |
| Foco entre paneles | Zellij (real) + plugin (copia en caché) | `focus_pane_with_id` es asíncrono. El plugin decide con la última instantánea de `PaneUpdate` (`main.rs:948-950`) y busca los paneles **por título** (`main.rs:923-928`) |
| Disposición | Zellij + plugin | Ocultar y mostrar: `hide/show_pane_with_id`, y luego se vuelve a aplicar el layout entero con `override_layout` (`main.rs:972-1011`). La visibilidad la guarda el plugin y **nunca se concilia** con Zellij (`main.rs:994-999`) |
| Ratón | Zellij (+ parche 0001) + Micro + plugin | `mouse_click_through` (`config.kdl:59`). El clic derecho en Micro sale por `zellij pipe` (`config/micro/plugins/vkterm/vkterm.lua:184`). El plugin escribe un «soltar» SGR falso en Micro (`main.rs:1091-1094`) |
| Selección | **Tres dueños**: Ghostty, Zellij (copiar al seleccionar) y Micro | ⌘C hace las dos cosas en cadena: copiar en Ghostty y luego `Alt c`, que en el editor manda Ctrl-C a Micro (`config/ghostty/vkterm.ghostty:258-261`) |
| Abrir un archivo | plugin → `bin/vkterm-open` → Micro | Esc, Ctrl-E, escribir `tabswitch '…'`, Enter, y luego leer la pantalla 20×100 ms buscando un texto en inglés (`bin/vkterm-open:63-97`) |
| Memoria por carpeta | plugin (cada 1 s) + Lua de Micro (en cada evento) + `bin/vkterm` | Archivos `key=value` en `config/local/projects/<md5>/` (`bin/vkterm-state`) |
| Tema y fuente | Ghostty (SIGUSR2 a toda la app) + Zellij (por sesión) + Micro (sondeo cada 400 ms) | `bin/vkterm-theme:75-88`, `main.rs:1289`, `vkterm.lua:104-106` |

### 2.4 Tres atajos de punta a punta

**⌘1 (enfocar el explorador)**
1. `vkterm/super+digit_1=esc:1` (`config/ghostty/vkterm.ghostty:126`) escribe `ESC 1` en el PTY.
2. El cliente de Zellij lo interpreta como Alt-1, y `bind "Alt 1"` lo convierte en `MessagePlugin focus explorer` (`config.kdl:278`).
3. `focus()` muestra la zona si estaba oculta, vuelve a aplicar el layout y llama a `focus_pane_with_id` (`main.rs:1014-1029`).
4. Llega un `PaneUpdate` y se atenúan los paneles sin foco.

Si la tabla `vkterm` no está activa (en el hueco de una recarga), el ⌘1 de Ghostty
**cambia de pestaña de Ghostty**.

**⌘S (guardar)**
1. `vkterm/super+s=esc:OQ` (`vkterm.ghostty:180`) envía F2.
2. Zellij no tiene atajo para F2, así que llega **al panel con el foco, sea cual sea**.
   No pasa por el plugin. Con el foco en `htop`, F2 abre su Setup.

**⌘K F (cerrar la carpeta)**
1. `vkterm/super+k>f=esc:q` (`vkterm.ghostty:227`) se convierte en `Alt q`, que es `close_folder` (`config.kdl:297`).
2. `close_folder()` (`main.rs:1571-1583`) mira:
   - los agentes en marcha;
   - `vkterm-state close-check`, que lee el archivo `editor` que escribió la Lua de Micro.
3. Confirmación o `quit()`.
   - «Guardar y cerrar» teclea `vkterm.saveall` en Micro y sondea el archivo hasta 5 s (`bin/vkterm-state:60-68`).
   - «Descartar» confía en un `sleep 0.3` (`bin/vkterm-state:91-95`).
4. Lo siguiente lo hace `bin/vkterm` (`bin/vkterm:250-257`):
   - para el vigilante;
   - suelta la tabla por AppleScript;
   - lanza `(sleep 3; settle)` por si el vigilante la volvió a activar entretanto;
   - restaura el cursor.

### 2.5 Ciclo de vida de los PTY y los procesos

**Quién crea los PTY**
- Ghostty: uno por pestaña o división.
- El servidor de Zellij: uno por panel.
- `bin/vkterm-agent`: uno más por agente en el modo terminal.

**Redimensionar.** La rejilla de Ghostty da TIOCSWINSZ y SIGWINCH al cliente, que lo
pasa al servidor y este a cada panel. El plugin vuelve a aplicar los porcentajes del
layout.

**Cuánto vive una sesión**
- Termina cuando termina su pestaña: `on_force_close "quit"` (`config.kdl:78`).
- Solo sobrevive a propósito el Detach de «Traer el IDE aquí», con ⌥\` (`config.kdl:262-264`).

**Huérfanos**
- Si el cliente muere sin SIGHUP (por ejemplo, con SIGKILL), el servidor sigue vivo con PPID 1 y nada lo recoge.
- Solo se vuelve a adjuntar si se abre la misma carpeta con la **misma huella de configuración**. Si `config/zellij` cambia, el nombre cambia y el huérfano vive para siempre.
- **[vivo]** `config/local/projects/2b28c6eac78e/surface` apunta a pid 41046 (no existe) y a la sesión `vk-SQFleet-8e6aa1` (no está viva). Es un registro rancio de una salida sucia.

**Basura que nunca se limpia** [vivo]
- 5 marcas `$TMPDIR/vkterm-*`;
- 21 carpetas en `config/local/projects`;
- 60 archivos en `config/local/micro/buffers`.

### 2.6 Portapapeles

| Modo | Acción | Comportamiento |
|---|---|---|
| Terminal | ⌘C | `copy_to_clipboard:mixed` (`vkterm.ghostty:102`) |
| Terminal | ⌘V | `performable:paste_from_clipboard` (`vkterm.ghostty:111`). Sin texto en el portapapeles, la tecla va al programa (`CSI 118;9u`), y `bin/vkterm-agent` la convierte en ⌃V para que Claude o Codex adjunten la imagen |
| IDE | ⌘C | Copia la selección de Ghostty y además manda `Alt c`: con el foco en el editor, Ctrl-C a Micro (Copy\|CopyLine). Sin selección en Micro, copia la línea entera |
| IDE | Arrastrar en el Shell o en los agentes | Copia la selección de Zellij **por OSC 52** |
| IDE | ⌘V | Pega desde Ghostty y además manda `Alt v`. Si el foco está en un panel **titulado** «Claude Code» o «Codex», se ejecuta `osascript -e 'clipboard info'` y, si el portapapeles solo tiene una imagen, se envía ⌃V (`main.rs:1065-1077`) |
| IDE | ⌘K ⌘C | Vuelca **todo** el historial del panel con `dump-screen … \| pbcopy` (`main.rs:1186-1190`) |

### 2.7 Acoplamientos

**Exclusivos de macOS** (lista completa en el anexo C)
- AppleScript del diccionario de Ghostty 1.3: `bin/vkterm-surface:39-197`, `bin/vkterm-font:64-68`.
- `osascript`, `pbcopy`, `open -R`, `open -b --env`, `lsappinfo`.
- `kill -USR2` a Ghostty (`bin/vkterm-theme:80`).
- PlistBuddy, lsregister, `codesign` ad hoc, `xattr`, `ditto`, `hdiutil`.
- Xcode/Metal para compilar Ghostty.
- `md5` y `stat -f` de BSD.
- Rutas de `~/Library`.
- TCC: Automatización y volúmenes extraíbles.

**Parches**

| Parche | Qué cambia | Con el binario de serie |
|---|---|---|
| `patches/zellij/0001-clic-derecho.patch` | El clic derecho enfoca el panel y llega a los plugins | El clic derecho no llega al explorador ni a un editor sin el foco |
| `patches/zellij/0002-cliente-antes-de-la-sesion.patch` | Quita un `unwrap()` que mataba el servidor si `list-sessions` sondeaba antes del primer cliente | El servidor muere al arrancar: 5 de 19 arranques, según `scripts/build-zellij.sh:17-21` |
| `patches/ghostty/0001-sin-indicador-de-tablas.patch` | Quita el indicador «⌨ vkterm» | Cosmético: el indicador se ve |

**Versiones fijadas solo a medias**
- `zellij-tile = "=0.45.1"` (`plugins/vkterm/Cargo.toml:10`).
- El Zellij parcheado se elige **si existe**. Si no, se usa en silencio el de serie: `bin/vkterm-workspace:58-62`, con `2>/dev/null || true`.
- Micro no está fijado, pero se lee su pantalla buscando mensajes en inglés (`bin/vkterm-open:78-91`).

**Ruta absoluta del repositorio**
- `VKTermHome` en el Info.plist, que lee el lanzador.
- `theme.ghostty`, la clave de permisos del plugin, los envoltorios LSP y el enlace `~/.local/bin/vkterm`.
- El repositorio está en un disco **USB** (`/Volumes/Apps`). Al iniciar sesión, macOS reabre la app antes de montarlo: lo prueba un registro de arranque del 20-11-2026 en las notas del proyecto.
- El DMG solo sirve con el repositorio en la misma ruta (`scripts/build-dmg.sh:10-19`).

### 2.8 Pruebas ejecutadas hoy (resultados reales)

Antes de ejecutar cada script se inspeccionaron sus efectos. Todas se lanzaron desde
Terminal.app, fuera de vkTERM, sin escribir en el repositorio
(`PYTHONDONTWRITEBYTECODE=1`; la compilación de Rust en el scratchpad).

| # | Orden | Resultado |
|---|---|---|
| 1 | `cd plugins/vkterm && CARGO_TARGET_DIR=<scratchpad>/target cargo test --lib --locked --offline --target aarch64-apple-darwin` | **91 passed; 0 failed** (20,9 s de reloj, con la compilación) |
| 2 | `python3 -m unittest scripts/test_gen_themes.py` | **Ran 12 tests — OK** |
| 3 | `python3 -m unittest scripts/test_vkterm_git.py` | **Ran 10 tests — OK** |
| 4 | `python3 -m unittest scripts/test_vkterm_agent.py` | **Ran 8 tests — OK** (7,6 s) |
| 5 | `python3 -m unittest scripts/test_vkterm_recent.py` | **Ran 11 tests — OK** (8,9 s) |
| 6 | `python3 -m unittest scripts/test_vkterm_theme.py` | **Ran 2 tests — OK** (no está en la CI) |
| 7 | `python3 scripts/gen-themes.py --check` | `gen-themes: 51 archivos al día` (exit 0) |
| 8 | `HOME=<scratchpad>/home VKTERM_HOME=$PWD zellij --config-dir config/zellij setup --check` | `[CONFIG FILE]: Well defined.` (exit 0). **Escribió** `Library/` en el HOME aislado: se hizo bien en no usar el HOME real |
| 9 | `VKTERM_HOME=$PWD bin/vkterm-permissions --check` | exit 0: los permisos del plugin están en la caché de Zellij |

**Qué demuestran:** que la **lógica pura** y las herramientas auxiliares
(`vkterm-git`, `vkterm-agent`, `vkterm-recent`, el generador de temas) funcionan
aisladas. **No demuestran** que el producto funcione: ninguna atraviesa Ghostty, el
teclado real ni las juntas de §2.3.

**No se ejecutaron**

| Prueba | Por qué |
|---|---|
| `scripts/smoke-test.py` (PTY) | Toca estado compartido con las sesiones vivas: recompila el `.wasm` que cargan (`smoke-test.py:443-447`), escribe el `permissions.kdl` real (`smoke-test.py:430-437`), mata sesiones creadas durante la ejecución y usa `pgrep` en todo el sistema (`smoke-test.py:1788`) |
| `smoke-test.py --ghostty` y `scripts/e2e-ghostty.py` | Necesitan la interfaz gráfica, los permisos de TCC (Accesibilidad, Automatización), el portapapeles real y abren y matan vkTERM Test.app |
| `scripts/lsp-check.py` | Sesiones reales y enlaces simbólicos al estado real (`lsp-check.py:52-54`) |
| `scripts/doctor.sh` | Se conecta como cliente a las sesiones vivas (`list-sessions`, `-s <sesión> action list-panes`, `doctor.sh:96-102`). Ajuste de la revisión: ante la duda, se omite |
| `scripts/build-plugins.sh --test` | Hace `cargo build --release` y **sobrescribe el `.wasm` de las sesiones vivas** (`build-plugins.sh:35-37`). Por eso se ejecutó `cargo test` directamente (#1) |
| Pruebas manuales (`docs/manual-tests.md`, 142 filas) | Necesitan el teclado físico |

**Estado del repositorio:** inicial y final en el anexo A.

### 2.9 Cobertura y falsos positivos de las pruebas existentes

**Cobertura** (lectura de las pruebas, no ejecución):

| Comportamiento | Cobertura | Evidencia |
|---|---|---|
| Escritura rápida y repetición de teclas | Parcial | 60 caracteres a 20 ms (`lsp-check.py:166-171`) y 12 × ↓ a 50 ms (`smoke-test.py:1144-1146`); la autorrepetición nunca se simula (`send-keys.swift:84`, 120 ms entre teclas) |
| Combinaciones ⌘ | Cubierta con bytes del PTY y CGEvent, **no físicas** | `smoke-test.py:85-114`, `2085-2285` |
| ⌥ del teclado ISO | Parcial | Solo ⌥2 y ⌥3 por CGEvent (`smoke-test.py:2096-2100`); `[ ] { } \| \ ~` solo a mano |
| Foco por teclado | Cubierta | `smoke-test.py:656-664`; `e2e-ghostty.py:209-227` |
| Foco por ratón | Parcial | Clic en el explorador; arrastre en el Shell; clic derecho solo con el parche |
| Selección, copia y pegado | Parcial | OSC 52 solo **como bytes** (`smoke-test.py:1470-1473`); el portapapeles real solo por acciones de AppleScript |
| Redimensionado continuo | **No cubierto** | Un único TIOCSWINSZ al inicio (`smoke-test.py:189-190`) |
| Varias terminales a la vez | Parcial | 5+1 paneles; 3 IDE en e2e |
| Salida continua (flood) | **No cubierto** | Solo `seq 1 300` (`smoke-test.py:1049`) |
| Inicio y cierre concurrente de sesiones | **No cubierto en paralelo** | La carrera que arregla el parche 0002 no tiene prueba |
| Unicode y anchos variables | **No cubierto** | Solo «aquí» (`smoke-test.py:758`) |
| Suspensión, reanudación y caída | Parcial | SIGKILL del zsh de un panel; SIGHUP del cliente; ⌃Z/fg en el agente. **Falta**: SIGKILL del servidor o del cliente, pánico del plugin, reposo del equipo |
| Restaurar el proyecto | Cubierta | `smoke-test.py:1712-1908`. Falta un archivo de memoria corrupto y la restauración tras una caída |
| Memoria a largo plazo | **No cubierto** | — |
| Windows y Linux | **No cubierto** | La CI es un solo trabajo en `macos-14` (`.github/workflows/ci.yml:13-15`) |

**Falsos positivos posibles**

1. **Bytes copiados de la propia configuración.** Las pruebas de PTY envían lo que
   `ghostty +list-keybinds` dice que se enviaría (`smoke-test.py:382-407`). Un atajo que
   macOS captura por el menú pasa igual. Ya ocurrió: `docs/phase-0-report.md:27`.
2. **e2e no pulsa las teclas importantes.** Usa `perform action` en vez de la tecla
   para ⌘V, ⌘C, ⌘K ⌘S, ⌘K ⌘T, ⌘K F, ⌘K Z y la recarga (`e2e-ghostty.py:172, 188, 238, 245-246, 274, 313…`).
   Se salta la capa donde estaban errores reales: el menú capturaba ⌘T, ⌘N, ⌘-, ⌘0 y ⌘Enter (`vkterm.ghostty:62-96`).
3. **CGEvent `postToPid` no es el teclado físico.** No pasa por los atajos globales (`send-keys.swift:10-15`).
4. **Nada comprueba lo que dibuja Ghostty.** El atenuado se comprueba con el `default_bg`
   que informa Zellij (`smoke-test.py:312-315`), y la vista del plugin con el último
   fotograma de `zellij subscribe` tras un `sleep` de 1 s.
5. **Se comprueba el texto de la configuración en vez del comportamiento** (`smoke-test.py:455-528`).
6. **Comprobaciones que dan `True` sin probar nada:**
   - «⌘V (omitido…)» (`smoke-test.py:2188`);
   - «⌃Tab (omitido…)» (`smoke-test.py:2233`);
   - el clic derecho del explorador sin el parche solo imprime (`smoke-test.py:1407-1409`).
7. **`sleep` fijos y ausencias comprobadas al instante:**
   - «Ctrl-q no cierra» se comprueba sin esperar (`smoke-test.py:1518`);
   - «⌘V no ejecuta» se comprueba a los 0,8 s (`smoke-test.py:1490`).
8. **El portapapeles se compara por tipo y tamaño, no por contenido** (`smoke-test.py:2193`).
9. **Los tests de Rust de hoy son lógica pura.** 14 módulos acoplados a Zellij (~5 059 líneas, incluido `main.rs`) tienen **0 tests**.
10. **Ninguna fila de `docs/manual-tests.md` tiene un resultado anotado** (`manual-tests.md:30`).
    19 filas de `docs/keybindings.md` siguen marcadas como pendientes de la prueba manual.

### 2.10 Contradicciones entre la documentación y el código

| # | La documentación dice | El código hace |
|---|---|---|
| 1 | `config.kdl:16-17` y `docs/architecture.md:204-206`: «sin Detach» | `config.kdl:262-264` enlaza ⌥\` a `Detach` en cualquier modo |
| 2 | `docs/architecture.md:804`: «Sin forks de Zellij ni de Ghostty» | Existen `patches/zellij` (2) y `patches/ghostty` (1), y las sesiones vivas usan el Zellij parcheado [vivo] |
| 3 | CHANGELOG (sin publicar): «El lanzador de la app ahora espera hasta 30 s» | El lanzador **instalado** no importa `usleep` ni `access` [vivo, `nm -u`]. El cambio solo está en el código fuente sin commit |
| 4 | README:281-282 y `manual-tests.md:198` (Q8): el clic derecho no llega al explorador | Con el parche 0001 sí llega, y `smoke-test.py:1402-1418` y `e2e-ghostty.py:278-289` esperan que funcione |
| 5 | `config.kdl:9-11`: el modo locked «solo» reserva una lista corta | `config.kdl:265-395` enlaza además b, g, m, w, e y ~25 signos más |
| 6 | `bin/vkterm-workspace:105-109`: los `set` de Micro persisten | `bin/vkterm-workspace:112` sobrescribe `settings.json` en cada arranque |
| 7 | `bin/vkterm-font:12-13` y `bin/vkterm-theme:15-18`: «o en VKTERM_STATE_DIR» | Ghostty solo incluye `../local/*` (`vkterm.ghostty:301-310`) |
| 8 | `bin/vkterm:21`: «una carpeta solo se abre una vez» | Falla con `--here` o con un `zellij attach` manual |
| 9 | `vkterm.ghostty:48-50`: los programas «ignoran» F13–F20 | El CSI crudo llega a cualquier programa en primer plano |
| 10 | `vkterm-surface:120-121`: `VKTERM_AUTOSTART` llega a las pestañas de inicio | Llega a **todas** las pestañas mientras viva la app |
| 11 | `docs/keybindings.md:257`: las teclas con menú «comprobado con eventos sintetizados» | Esos eventos no son pulsaciones físicas (`send-keys.swift:10-15`); la comprobación es más débil de lo que se afirma |
| 12 | `bin/vkterm-micro:8`: lo usa `bin/vkterm-theme` | Solo lo usa `bin/vkterm-state:88,92` |

---

## 3. Defectos y problemas de arquitectura, priorizados

### 3.1 Causas raíz de diseño

| Id | Causa raíz | Problemas que explica |
|---|---|---|
| **R1** | **La autoridad del modo y del teclado está partida.** El modo IDE de una pestaña es un estado de **Ghostty**, pero lo cambia un **proceso externo** por AppleScript. Ghostty lo borra en **cualquier** recarga de su configuración (`bin/vkterm-surface:153-158`). Zellij tiene sus propios modos, que anulan los atajos, y el plugin su propio modelo del foco | D1, D2, D6, D10, D13, D14 |
| **R2** | **RPC por bytes dentro del flujo de teclado.** Las órdenes viajan como Alt+carácter por el mismo PTY que el texto del usuario. No hay confirmación: el emisor no sabe si llegó | D1, D13, D14, D15 |
| **R3** | **Sin API para el editor.** Micro se controla tecleando en su línea de comandos y leyendo su pantalla (`bin/vkterm-open:63-97`), con `sleep` para que Esc+Ctrl-E no se lea como Alt-Ctrl-E | S3, D9, D18 |
| **R4** | **Estado distribuido sin dueño.** `surface`, `handoff`, `next`, la memoria, la caché de permisos de Zellij, la visibilidad en el plugin y el `.wasm` compartido. Cada uno lo escriben varios actores sin transacción ni conciliación | D5, D7, D8, D11, D12, S4 |
| **R5** | **Dependencia de binarios externos parcheados y de una ruta absoluta en un disco USB.** Ghostty, Zellij y Micro de versiones concretas, más compilaciones propias que viven fuera del repositorio | D3, D4, D16 |

**No todos los problemas son de Ghostty, Zellij o Micro.** Varios defectos son puntuales
del código propio y se arreglarían en su sitio: D9, D17, D19–D27 y S3. Ninguno de los
tres programas falla «solo» en esta auditoría. Lo que falla es la coordinación entre
ellos, y para cada problema atribuido a un componente se da el mecanismo.

### 3.2 Seguridad (prioridad pedida en la revisión)

**S1. Abrir una carpeta ejecuta código del repositorio, sin «confianza en la carpeta»**

| | |
|---|---|
| Tipo | diseño |
| Gravedad | **alta** |
| Clase | **confirmado** en el código; no ejecutado |

- **Mecanismo**
  - `vkterm-git status` corre al primer `ModeUpdate` y luego cada ~5 s (`main.rs:369`, `1516-1521`).
  - `git status` obedece `core.fsmonitor` del `.git/config` de la carpeta, y `git merge-tree` los *merge drivers* (`bin/vkterm-git:92,152`).
  - µlsp arranca solo los servidores LSP (`config/lsp/mlsp.lua:107-131`). rust-analyzer ejecuta `build.rs` y las macros procedurales.
  - `.vkterm open=` abre un archivo sin un clic (`bin/vkterm-workspace:139-146`) y además admite `../` (ver D25).
- **Riesgo real:** carpetas recibidas como ZIP, carpeta compartida o disco, donde `.git/config` lo controla otro. Un `git clone` no copia el `.git/config` remoto.
- **Repro (no ejecutada):** carpeta con `.git/config` que contenga `[core] fsmonitor = <orden>` → `vkterm .`.
- **Mitigación propuesta**
  - Confianza en la carpeta, como el *Restricted Mode* de VS Code, persistida por ruta.
  - Sin confianza:
    - sin LSP;
    - git con `-c core.fsmonitor=false -c core.hooksPath=/dev/null` y `GIT_CONFIG_NOSYSTEM=1`;
    - `merge-tree` sin drivers;
    - `.vkterm` limitado a rutas dentro del proyecto.

**S2. El canal de órdenes del plugin no está autenticado**

| | |
|---|---|
| Tipo | diseño |
| Gravedad | **alta** |
| Clase | **confirmado** en el código |

- **Mecanismo:** `pipe()` pasa cualquier nombre de mensaje a `dispatch()` sin mirar su `PipeSource` (`main.rs:431-459`).
- **Consecuencia:** cualquier proceso de la sesión puede ordenar acciones destructivas. Eso incluye **Claude Code y Codex**, que ejecutan órdenes, y cualquier script del Shell:
  - `zellij pipe --name close_folder_confirmed -- discard`, que descarta los cambios sin guardar;
  - `git` + `push`, `rename_to`, `create_file`, `open`.
- **Mitigación propuesta**
  - En la 2.0, no hay canal genérico.
  - La CLI tiene verbos mínimos (abrir carpeta, abrir archivo) por un socket del usuario 0600 o una tubería con nombre y ACL.
  - Un token por panel **identifica** desde qué panel se pidió, pero **no es una frontera de seguridad**: cualquier proceso de ese panel puede leerlo de su entorno (corrección de la revisión del 22-11).
  - Las acciones destructivas solo pueden confirmarse desde la interfaz.
  - Para la 0.6 (fuera de esta fase): aceptar las órdenes destructivas solo si `PipeSource` es un atajo.

**S3. Nombres de archivo con caracteres de control se teclean en Micro**

| | |
|---|---|
| Tipo | puntual (consecuencia de R3) |
| Gravedad | **alta** |
| Clase | **probable** (no se probó con Micro 2.0.15) |

- **Mecanismo:** `bin/vkterm-open` escribe `tabswitch ${(qq)name}` con `zellij action write-chars` (`bin/vkterm-open:63-69, 76, 95-97`).
  `(qq)` protege del shell, pero **no** de `\r` (Enter) ni de `\x05` (Ctrl-E). Un nombre con esos bytes puede cerrar la orden y teclear otra en la línea de comandos de Micro, por ejemplo `run …`.
- **Repro propuesta:** archivo `$'x\r\x05…\r'` → abrirlo desde el explorador, ⌘P o la búsqueda.
- **Mitigación propuesta:** en la 2.0, abrir archivos por API, nunca tecleando. En la interfaz nativa, los nombres se pintan con los caracteres de control escapados. En la 0.6, rechazar en `vkterm-open` los nombres con caracteres de control.

**S4. Los permisos de Zellij se conceden solos**

| | |
|---|---|
| Tipo | diseño |
| Gravedad | media |
| Clase | **confirmado** en el código |

- **Mecanismo**
  - `bin/vkterm-permissions` reescribe la caché de permisos al abrir y cada 10 s (`main.rs:93`, `1523-1525`).
  - `grant_stuck_windows` contesta «y» a cualquier panel flotante de plugin cuyo título acabe en «vkterm» y cuya URL lo contenga (`main.rs:1542-1564`).
- **Consecuencia:** anula la puerta de consentimiento de Zellij para ese plugin.
- **Mitigación propuesta:** en la 2.0 no hay sandbox de plugins que sortear. Si un día hay extensiones, cada una con su propia confianza.

**S5. Secuencias OSC y salida no confiable**

| | |
|---|---|
| Tipo | diseño |
| Gravedad | media |
| Clase | **probable** / **no verificado** |

- **Mecanismo**
  - El perfil no fija `clipboard-write` ni `clipboard-read` (`grep` del perfil, [vivo]). Se aplica el valor por defecto de Ghostty, que no se verificó en esta auditoría.
  - Los nombres de archivo van crudos a la salida VT del plugin (`main.rs:520`; `style.rs:285-296` no sanea), así que un nombre con `\e]0;…` se interpreta.
  - OSC 7 sin codificar (`bin/vkterm:195,257`).
- **Mitigación propuesta (2.0)**
  - OSC 52: escritura según una política (solo el panel con el foco, con aviso) y **lectura denegada** por defecto.
  - OSC 8 muestra el destino antes de abrir.
  - Títulos (OSC 0/2) saneados y con longitud limitada.
  - Protección al pegar: corchetes (`ESC[200~`…`ESC[201~`) **solo si la aplicación activó el modo DECSET 2004**, consultado en el motor de ese panel. Si no lo activó, nunca se envían, porque el programa los recibiría como basura; se pega sin ESC y se avisa ante contenido de varias líneas o de riesgo (corrección de la revisión del 22-11).
  - La interfaz nativa no interpreta nombres como VT.

**S6. Entorno, historial y credenciales**

| | |
|---|---|
| Tipo | diseño |
| Gravedad | baja-media |
| Clase | **confirmado** en el código |

- **Entorno de los paneles.**
  - Reciben `TERM=xterm-256color`, pero heredan `TERM_PROGRAM=ghostty` y `GHOSTTY_RESOURCES_DIR` [vivo, entorno del servidor de Zellij].
  - Reciben el `PATH` con `bin/` del repositorio y lo que se exportara en la pestaña al hacer `vkterm .`.
- **Historial.** ⌘K ⌘C manda **todo** el historial (posibles secretos) al portapapeles y a los gestores de portapapeles.
- **Credenciales.** No se guardan: las de git se escriben en un panel flotante (`bin/vkterm-git:192-228`). Correcto.
- **Mitigación propuesta (2.0)**
  - Entorno explícito: `TERM`, `COLORTERM=truecolor`, `TERM_PROGRAM=vkTERM`; se quitan las variables internas.
  - Aviso al copiar el historial completo.
  - Estado y procesos aislados por proyecto (§6.11).

### 3.3 Tabla priorizada de defectos

| Id | Problema | Componente | Tipo | Grav. | Clase | Evidencia | Repro / prueba |
|---|---|---|---|---|---|---|---|
| D1 | Cada recarga de la configuración de Ghostty vacía las tablas de atajos. Desencadenantes: menú «Reload Configuration», cambio claro/oscuro de macOS, tema, fuente, `claim`. Hasta 2 s sin atajos del IDE: **⌘W cierra la pestaña de Ghostty y mata la sesión** (tras su confirmación), ⌘1–⌘5 cambian de pestaña de Ghostty | Ghostty + vigilante AppleScript | diseño (R1) | **crítica** | **reproducible**: CHANGELOG 0.6.0 «Corregido» lo describe y el vigilante es el arreglo | `bin/vkterm-surface:153-183`, `bin/vkterm:246`, `docs/architecture.md:86-92` | IDE abierto → menú Reload Configuration → enseguida ⌘2 o ⌘W |
| D2 | La app arranca sin perfil, porque el USB aún no está montado: **ningún atajo ⌘** en el IDE y lo escrito va al editor. El arreglo del lanzador **no está instalado**: hace falta `bin/vkterm-app install`, que cambia la firma ad hoc y vuelve a pedir los permisos de TCC | lanzador + ruta absoluta | diseño (R5) | **alta** | **confirmado** (log de arranque del 20-11, en las notas; `nm -u` hoy) | `scripts/vkterm-app-launcher.c` (diff sin commit), `bin/vkterm-surface:63-76` | Reiniciar con la sesión de macOS reabriendo la app y el repositorio en el USB |
| D3 | Si el Zellij parcheado no existe para la versión instalada (tras un `brew upgrade`), se usa **en silencio** el de serie: vuelven el clic derecho roto y la caída 5/19 al arrancar | `bin/vkterm-workspace` | diseño (R5) | alta | **probable** | `bin/vkterm-workspace:58-62` (`2>/dev/null \|\| true`) | `brew upgrade zellij` → `vkterm .` |
| D4 | El servidor de Zellij moría al arrancar (`unwrap()` ante una sonda de `list-sessions`) | Zellij (upstream) | puntual | alta (mitigada) | **reproducible** (5/19 con 0001; 6/6 bien con 0002) | `patches/zellij/0002-…patch`, `scripts/build-zellij.sh:17-21` | Prueba de estrés de las notas: `list-sessions` cada 10 ms durante el arranque |
| D5 | **Sesiones huérfanas.** Un cliente con SIGKILL deja el servidor vivo (PPID 1) y nadie lo recoge. Si la configuración cambia, ya no se puede volver a adjuntar | Zellij + `bin/vkterm-workspace` | diseño (R4) | media | **confirmado** (registro rancio [vivo]) / huérfano **probable** | `config.kdl:78`, `bin/vkterm-workspace:159-161` | `kill -9 <cliente>`, editar `config.kdl`, volver a abrir |
| D6 | **El plugin y Zellij no comparten la realidad.** `visible` nunca se concilia con `is_suppressed`; los paneles se identifican por título (renombrar uno con Ctrl-g p c rompe todos los ⌘); la capa flotante viene de otro flujo (`TabUpdate`) que `is_focused`; el foco se decide con instantáneas viejas (⌘5 seguido de ⌘J) | plugin | diseño (R1, R4) | media | **probable** | `main.rs:923-928`, `948-950`, `994-999`, `346-360` | Renombrar el panel «Shell» → ⌘5 no hace nada |
| D7 | La limpieza de las copias de configuración se fía de `list-sessions`. Si falla o tarda (`\|\| true`), `$live` queda vacío y **se borran las copias de sesiones vivas**; un `attach` posterior se queda sin `--config-dir` | `bin/vkterm-workspace` | puntual (R4) | media | **probable** | `bin/vkterm-workspace:127-130`, `155-161` | Un servidor colgado mientras se abre otra carpeta |
| D8 | El `.wasm` del plugin es compartido y se recompila en su sitio: las sesiones largas mezclan código viejo y nuevo en ventanas nuevas | `build-plugins.sh` + `config.kdl` | diseño (R4) | media | **confirmado** en el código; `doctor.sh:109-110` lo detecta | `config.kdl:35-37`, `build-plugins.sh:35-37` | Cambiar una fuente del plugin → `vkterm .` en otra carpeta → abrir la paleta en la primera |
| D9 | Abrir un archivo lee la pantalla de Micro buscando textos en inglés («Could not find tab») 20×100 ms. Un cambio de Micro, un idioma o un panel estrecho rompen la apertura | `bin/vkterm-open` | diseño (R3) | media | **probable** | `bin/vkterm-open:78-91` | Panel del editor muy estrecho → abrir un archivo de nombre largo |
| D10 | Con Zellij fuera de `locked`/`normal` (Ctrl-g + p, t, r o s) **ningún ⌘ funciona**: los Alt no existen en esos modos | Zellij + Ghostty | diseño (R1) | media | **confirmado** en `config.kdl` | `config.kdl:265` (`shared_among "normal" "locked"`) | Ctrl-g p → ⌘1 |
| D11 | **Trabajo síncrono que crece.** Cada segundo se vuelven a leer **todas** las carpetas desplegadas alguna vez (al plegar no se olvidan, `tree.rs:65-68`); ⌘P sin git recorre hasta 50 000 archivos de forma síncrona | plugin | puntual | media | **probable** (no medido) | `main.rs:667-679`, `palette.rs:26, 307-327` | Repositorio grande sin git: ⌘P; desplegar `node_modules` |
| D12 | Vigilancia de archivos con kqueue: un descriptor por entrada, con un límite blando de 256. En proyectos de ~20 000 entradas el vigilante de Zellij se rinde y el explorador deja de refrescarse solo (lo compensa D11) | Zellij + macOS | diseño | media | **reproducible** (notas del 11-11: «Too many open files» en `zellij.log`, prueba con 3 000 archivos) | `launchctl limit maxfiles` = 256 [vivo] | Proyecto con `node_modules` |
| D13 | **⌘C con dos dueños.** Ghostty copia su selección y luego, en el editor, la CopyLine de Micro **sobrescribe** el portapapeles si Micro no tiene selección | Ghostty + plugin + Micro | diseño (R1, R2) | media | **probable** | `vkterm.ghostty:258-261`, `main.rs:1053-1060` | En el editor, ⇧+arrastrar, ⌘C, pegar fuera |
| D14 | **Transporte Alt ambiguo.** Un Esc tecleado deprisa seguido de q, \` o un dígito puede leerse como un atajo y cerrar la carpeta o soltar la sesión | Zellij + Ghostty | diseño (R2) | media | **no verificado** | `config.kdl:262-297` | vim con carga: Esc y q muy seguidos |
| D15 | ⌘S envía F2 al panel con el foco, sin pasar por el plugin (en `htop` abre Setup; con el tty con `ixon` se ve `^[OQ`) | Ghostty + Zellij | diseño (R2) | baja | **confirmado** en la configuración | `vkterm.ghostty:180` | ⌘5, `htop`, ⌘S |
| D16 | Ruta absoluta del repositorio en el Info.plist, `theme.ghostty`, permisos y LSP. Mover el repositorio o renombrar el volumen rompe la app; sin el volumen, `ZDOTDIR` apunta a una carpeta que no existe | `bin/vkterm-app` | diseño (R5) | media | **confirmado** en el código | `bin/vkterm-app:141`, `bin/vkterm-theme:113` | Desmontar el USB → abrir vkTERM.app |
| D17 | Bucle de ventanas nuevas: si `claim` falla pero `new_window` funciona (p. ej. un `title = x` del usuario hace que Ghostty ignore OSC 2), la ventana nueva vuelve a ejecutar `vkterm`, que vuelve a fallar | `bin/vkterm` | puntual | media | **probable** | `bin/vkterm:216-224`, `vkterm.zsh:81-87` | `title = x` en `config/local/user.ghostty` → `vkterm .` |
| D18 | `discard` («Cerrar sin guardar») da por hecho el descarte tras un `sleep 0.3` sin comprobarlo | `bin/vkterm-state` | puntual (R3) | media | **probable** | `bin/vkterm-state:91-95` | Micro ocupado (archivo enorme) → Cerrar sin guardar |
| D19 | Reemplazar en los archivos usa la consulta y el reemplazo que haya **al responder**, no al confirmar, y en los archivos que `rg -l` encuentre entonces | plugin + `bin/vkterm-search` | puntual | media | **probable** | `src/find.rs:141-150`, `bin/vkterm-search:41` | Confirmar, cambiar el campo antes de responder |
| D20 | Anchos Unicode mal medidos: `chars().count()` en vez de `unicode-width`. CJK, emoji y caracteres combinados desalinean el explorador y la barra | plugin | puntual | baja-media | **confirmado** en el código | `style.rs:285-296` | Archivo `日本語.txt` o `👍.md` |
| D21 | Memoria: `saved_memory` se actualiza **antes** de que el guardado termine, sin reintento; dos guardados simultáneos pueden terminar en desorden; `path` se escribe sin atomicidad | plugin + `bin/vkterm-state` | puntual | baja-media | **confirmado** en el código | `main.rs:1529-1533`, `bin/vkterm-state:41,55-58` | — |
| D22 | La restauración de la memoria puede saltarse toda la sesión (exige los 4 títulos; un `load` fallido no se reintenta) y entonces **no se guarda nada** en esa sesión | plugin | puntual | baja-media | **probable** | `main.rs:365-369`, `1430-1431`, `1526` | Abrir con el panel Codex convertido en shell antes del primer `PaneUpdate` |
| D23 | `Applier.running` se queda en `true` si nunca llega un `RunCommandResult`: el tema y la fuente se quedan bloqueados | plugin | puntual | baja | **probable** | `src/applier.rs:20-46` | — |
| D24 | El pegado de imágenes solo funciona en paneles **titulados** «Claude Code» o «Codex». `claude` lanzado a mano en el Shell no recibe la imagen | plugin | puntual | baja | **confirmado** en el código | `main.rs:1065-1069` | ⌘5, `claude`, ⌘V con una imagen |
| D25 | `.vkterm open=../…` sale de la carpeta del proyecto | `bin/vkterm-workspace` | puntual | baja | **probable** | `bin/vkterm-workspace:139-146` | `open=../../secreto` |
| D26 | `--then` sin validar se mete en el `BUFFER` de zle y se ejecuta | `bin/vkterm` + `vkterm.zsh` | puntual | baja | **probable** | `bin/vkterm:54`, `vkterm.zsh:81-87` | `vkterm --window --then 'x;id' .` |
| D27 | El cerrojo de la fuente sigue sin cerrojo a los 5 s y borra el de otro | `bin/vkterm-font` | puntual | baja | **probable** | `bin/vkterm-font:45-53` | — |
| D28 | Marcas `$TMPDIR/vkterm-*`, `projects/` y `buffers/` que nunca se limpian | varios | puntual | baja | **confirmado** [vivo] | `bin/vkterm-editor:29-31`, `vkterm.zsh:84` | — |
| D29 | `kill -0` como prueba de vida: un pid reutilizado tras reiniciar da por «abierta» una carpeta que no lo está | `bin/vkterm` | puntual | baja | **confirmado** (registro rancio [vivo]) | `bin/vkterm:89-100` | — |
| D30 | El `reload_config` de `claim` desactiva **todas** las demás pestañas IDE de la app | `bin/vkterm-surface` | diseño (R1) | baja | **probable** | `bin/vkterm-surface:68` | App arrancada sin perfil y con otro IDE abierto |
| D31 | Tema aplicado por sesión en Zellij y por app en Ghostty y Micro: los otros IDE abiertos quedan con colores mezclados | plugin + `bin/vkterm-theme` | diseño | baja | **probable** | `main.rs:1289` | Dos IDE, cambiar el tema en uno |
| D32 | `settings.json` de Micro sobrescrito en cada arranque: el autoguardado activado desde la paleta se pierde | `bin/vkterm-workspace` | puntual | baja | **confirmado** en el código | `bin/vkterm-workspace:112` | Paleta → «Activar el autoguardado» → volver a abrir |
| D33 | Ctrl-g lo captura Zellij: Claude y Codex pierden su Ctrl-G (editor externo); Ctrl-g Ctrl-q sale sin las comprobaciones de ⌘K F | Zellij | diseño | baja | **confirmado** (aceptado en `keybindings.md:253`) | `config.kdl:93-95, 253` | — |
| D34 | ⌃Q sintetizado duplica la tecla siguiente en Ghostty (1 de 9 en Ghostty sin modificar; 4 de 4 dentro de vkTERM) | Ghostty | puntual | baja | **reproducible** con teclas sintetizadas; físico **no verificado** (C9) | notas del 22-10, `manual-tests.md:77` | `send-keys.swift` ⌃Q + tecla |
| D35 | `zellij list-sessions` tarda más de 5 s mientras arranca otra sesión. Lo llama `vkterm-workspace` dos veces, sin límite de tiempo | Zellij (upstream) | puntual | baja | **reproducible** (estudio del 5-11) | `bin/vkterm-workspace:127,159` | Abrir dos carpetas a la vez |
| D36 | El servidor de Zellij 0.45.1 cayó una vez con SIGABRT («pointer being freed was not allocated») durante `Ctrl-g p n` | Zellij (upstream) | puntual | baja | **reproducible** una vez (notas del 4-11); intermitente | `~/Library/Logs/DiagnosticReports/zellij-*.ips` (según las notas) | Repetir el escenario de la batería PTY |
| D37 | El VKTERM_AUTOSTART de `open --env` vive en el entorno de Ghostty mientras viva la app; solo lo protege una carpeta en `$TMPDIR` | `bin/vkterm-surface` | diseño | baja | **probable** | `bin/vkterm-surface:139` | Vaciar `$TMPDIR` con la app abierta → ⌘T |
| D38 | La comprobación «estaba abierta» y luego el `tell` de AppleScript puede volver a lanzar la app tras ⌘Q | `bin/vkterm-surface` | diseño | baja | **probable** (variante corregida en 0.3.0) | `bin/vkterm-surface:164-183` | — |
| D39 | Mientras se compila el plugin dentro de una pestaña ya en modo IDE, los ⌘ que se pulsen llegan como basura al shell | `bin/vkterm-workspace` | puntual | baja | **probable** | `bin/vkterm-workspace:72` | Cambiar una fuente del plugin → `vkterm .` → ⌘1 enseguida |
| D40 | `copy_pane` dice «copiado» antes de que termine la orden, y nadie mira su resultado | plugin | puntual | baja | **confirmado** en el código | `main.rs:1189-1190` | — |

### 3.4 Los errores documentados que se pidió investigar

| Área | Qué pasó | Causa (mecanismo) | Estado en 0.6 |
|---|---|---|---|
| **Foco** | Primer arrastre sin seleccionar; foco por título; foco viejo | Zellij solo enfocaba en el primer clic (`mouse_click_through` lo arregla); D6 | Mitigado; D6 abierto |
| **Atajos** | Desaparecen tras una recarga (D1), sin perfil (D2), en el modo Scroll (arreglado con `scroll_mode_sync false`) y fuera de locked (D10); menú de macOS antes que la tabla (⌘T, ⌘N, ⌘-, ⌘0, ⌘Enter, resuelto por tecla física) | R1 y R2 | Vigilante cada 2 s (D1); arreglo de D2 **no instalado** |
| **Clic derecho** | No llegaba al explorador ni a un editor sin el foco | Zellij 0.45.1 nunca llama a `handle_right_click` de los plugins (`main.rs:802-803`) | Parche 0001 + compilación propia; sin ella, ⌘. y ⇧F10 |
| **Carreras al iniciar** | Servidor muerto 5/19 (D4); `list-sessions` > 5 s (D35); app antes que el USB (D2); permisos olvidados al vaciar `~/Library/Caches` (S4) | `unwrap` en Zellij; orden de arranque de macOS; caché en `Caches` | Parche 0002; sin arreglar; no instalado; reescritura cada 10 s |
| **Cambios de configuración** | Recargas que vacían las tablas (D1, D30); configuración de Zellij copiada por huella para no mezclar el plugin viejo con atajos nuevos, a cambio de los huérfanos de D5 y D7; `.wasm` compartido (D8); tema mezclado (D31) | R1 y R4 | Mitigado con temporizadores |

---

## 4. Inventario de funcionalidades que debemos preservar

### 4.1 Distribución visual

| Zona | Hoy (0.6) | Estado |
|---|---|---|
| Izquierda: explorador | Plugin `vkterm`, 20 % (⌘B oculta y muestra); vistas Explorador, Control de código fuente (⌃⇧G) y Buscar (⌘⇧F) | implementada |
| Centro arriba: editor con pestañas | Micro 2.0.15 (sus pestañas) | parcial (R3; sin plegado, minimapa ni brackets por nivel) |
| Centro abajo: Shell | `bin/vkterm-shell` → `$SHELL`, 30 % (⌘J) | implementada |
| Derecha arriba: Claude Code | `claude`, `start_suspended` | implementada |
| Derecha abajo: Codex | `codex`, `start_suspended` | implementada |
| Barra inferior | Distintivo «⌨ vkTERM», carpeta, rama (con `*` y commits por bajar y por subir), aviso de conflictos, modo de Zellij, ⌘K F / ⌘K ⌘S | implementada (sin «contexto» más allá de esto) |
| Paneles ajustables | Se pueden redimensionar a mano, pero ocultar y mostrar devuelve los tamaños del layout (H3 pendiente, `keybindings.md:132`) | parcial |
| Ocultables sin matar el proceso | `hide_pane_with_id` | implementada |
| Foco independiente | ⌘1–⌘5 por identidad; atenuado de los paneles sin foco | implementada, con D6 |

### 4.2 Capacidades

| Capacidad | Estado | Nota y evidencia |
|---|---|---|
| Terminal independiente diario | implementada | Lo da Ghostty (pestañas, divisiones, teclado Kitty, Metal). Depende de un binario externo parcheado |
| `vkterm .` | **defectuosa** | Funciona, pero D2 (sin atajos al arrancar desde el USB), D17 y D29 |
| Modo terminal ↔ modo IDE | **defectuosa** | D1: hueco de hasta 2 s sin atajos en cada recarga; D10 |
| Restaurar el Shell al cerrar la carpeta | implementada | El mismo PTY, que esperaba debajo; `\e7`/`\e8`; `push-line` |
| Varias pestañas y ventanas | implementada | Ghostty. «Una carpeta = una pestaña» es solo un archivo de aviso: `--here` o un `zellij attach` manual se la saltan (§2.10, n.º 8) |
| «Traer el IDE aquí» | implementada | Detach por ⌥\` tecleado con AppleScript y espera de 10 s (`bin/vkterm:118-128`) |
| Abrir reciente (⌘O) | implementada | Pendiente de la prueba física (K16, K17) |
| Explorador con estados de git | parcial | Funciona; D11, D12, D20 |
| Control de código fuente y conflictos con `merge-tree` | implementada | `bin/vkterm-git` + 10 tests (pasan hoy). S1 |
| Editor: pestañas, búsqueda, resaltado, atajos | parcial | Resaltado de Micro por expresiones regulares, no tree-sitter. ⌘C en Micro, conflicto abierto (`keybindings.md:241`); D13 |
| LSP | parcial | µlsp; F12, ⌘I y ⌘K ⌘R… marcados como «pendiente» de verificar en Ghostty (`keybindings.md:120-122`) |
| Buscar y reemplazar en los archivos | parcial | ripgrep; D19 |
| Terminales interactivas simultáneas | implementada | Paneles de Zellij (doble emulación: Ghostty sobre Zellij) |
| Claude Code y Codex como CLI normales | implementada | Sin API especial; arrancan con Enter |
| Restaurar sesiones y disposición | parcial | La memoria por carpeta restaura las pestañas, las zonas, el foco y el explorador; los agentes no (a propósito); D22 |
| Sesiones que sobreviven al cerrar | ausente (decisión del usuario) | `on_force_close "quit"` |
| Copiar, pegar y seleccionar texto | **defectuosa** | Tres dueños (D13); OSC 52 sin política (S5) |
| Pegar imágenes en los agentes | parcial | Solo en paneles titulados (D24); en el modo terminal, con `vkterm-agent` |
| Temas | implementada | 24 temas de VS Code generados (`gen-themes --check`: 51 archivos al día, hoy) |
| Fuentes | implementada | ⌘K ⌘L, ⌘+, ⌘-, ⌘0 |
| Atajos personalizables | parcial | Solo editando `vkterm.ghostty`, `config.kdl` y la tabla del plugin; sin una capa del usuario |
| SSH | parcial | `TERM=xterm-256color` en los paneles; terminfo de Ghostty instalado por ssh solo en el modo terminal. Variables mezcladas (S6) |
| TUI complejas (vim, htop…) | implementada | A través de Zellij |
| Windows y Linux | **ausente** | — |
| Accesibilidad (VoiceOver) | no verificado | Depende de Ghostty y de que Zellij dibuja en texto |

### 4.3 Decisiones de comportamiento que hay que conservar (son especificación)

**Como VS Code**
- Disposición: explorador (⌘B), editor con pestañas, Shell abajo (⌘J), agentes a la derecha (⌥⌘B).
- ⌘1–⌘5 por identidad del panel.
- Ocultar no cierra.
- Atenuado de los paneles sin foco.

**Teclado español ISO**
- **los dos ⌥ escriben caracteres** (⌥2 = @);
- las teclas muertas escriben acentos;
- **toda acción de vkTERM va por ⌘**;
- ⌘C **nunca** envía Ctrl-C;
- ⌘S **no** es Ctrl-S (XON/XOFF).

**Secuencias como en VS Code:** ⌘K ⌘S, ⌘K ⌘T, ⌘K ⌘L, ⌘K F, ⌘K Z, ⌘K ⌘C.

**Agentes:** visibles pero **sin lanzarse sin consentimiento** (Enter).

**Carpetas**
- Una carpeta = un IDE.
- ⌘K F pregunta **solo** si se perdería algo.
- Memoria por carpeta, sin recordar las conversaciones de los agentes.
- El IDE se puede mover a otra ventana con todo vivo.

**Aislamiento:** no tocar `~/.config` de otras herramientas.

### 4.4 Pruebas de regresión que deben conservarse

| Prueba | Para qué sirve |
|---|---|
| Los **91 tests puros** (19 módulos de `plugins/vkterm/src/lib.rs`) | Se portan junto con su código: tree 12, fuzzy 7, git 7, shortcuts 7, clipboard 6, menu 6, closing 5, layout 5, memory 5, themes 5, newfile 4, search 4, style 4, applier 3, commands 3, question 3, quickpick 3, folders 2 |
| `scripts/test_vkterm_git.py` (10) | Especificación de Control de código fuente y de `merge-tree` |
| `scripts/test_gen_themes.py` (12) | Valores de referencia de Dark+: `keyword.control` #C586C0, `variable` #9CDCFE, `string` #CE9178 |
| `test_vkterm_agent.py` (8) y `test_vkterm_recent.py` (11) | Como especificación del comportamiento: ⌘V con imagen → ⌃V; ⌃Z/fg; ⇧Enter con el protocolo Kitty |
| **Escenarios** de `smoke-test.py` | Inventario de casos, no el código: memoria, cerrar la carpeta, traer el IDE, paleta, menú, recientes y Control de código fuente |
| **`docs/manual-tests.md`** (142 filas) | Reescrito para la 2.0, con una columna de resultado obligatoria |
| Los **conflictos de `docs/keybindings.md`** | Cada uno es un caso de prueba: ⌘S/XON, ⌘C/SIGINT, menús de macOS, ⌥ ISO, Ctrl-g |

---

## 5. Comparativa técnica de bibliotecas Rust

Datos verificados el **22-11-2026** en crates.io (API), GitHub, docs.rs y los sitios
oficiales; las URL están en el anexo B. Lo que no se pudo comprobar dice «no verificado».

### 5.1 Capas: qué hace cada pieza

| Capa | Qué resuelve | No confundir |
|---|---|---|
| **Motor de emulación** | Interpretar ANSI/VT, la rejilla, el scrollback, los modos (incluido el teclado Kitty), la selección y el daño | Un **parser** (vte) no es un motor. Un motor no dibuja |
| **Codificador de entrada** | Convertir teclas y ratón en bytes según los modos que pidió la aplicación (legacy, Kitty, SGR) | alacritty_terminal **no** lo incluye. libghostty-vt sí |
| **PTY y procesos** | Crear el pseudoterminal (o ConPTY), lanzar y redimensionar, señales, recoger los hijos | — |
| **Renderizado** | Dibujar la rejilla y la interfaz en la GPU | — |
| **Fuentes y texto** | Formar el texto (*shaping*), los respaldos, emoji, ligaduras y rasterizado | — |
| **Entrada de texto e IME** | Teclas muertas, composición e IME del sistema | Es lo que decide si el teclado ISO funciona |
| **Framework gráfico** | Ventanas, eventos, distribución de la interfaz y widgets | — |

### 5.2 Interfaz gráfica

| | Versión / fecha | Licencia | Plataformas | IME (verificado en el código fuente) | Limitaciones |
|---|---|---|---|---|---|
| **GPUI** (Zed) | crates.io 0.2.2 (**2025-10-22**, un año atrasado); la rama principal está partida en `gpui`, `gpui_platform`, `gpui_macos`, `gpui_windows`, `gpui_linux` y `gpui_wgpu`, no publicados. Instantánea no oficial `gpui-pre` 0.3.13 (2026-11-16, de Longbridge) | Apache-2.0 | macOS (Metal + CoreText), Windows (D3D11 + DirectWrite), Linux Wayland y X11 (wgpu + cosmic-text 0.19) | macOS `NSTextInputClient`; Windows **IMM32 (no TSF)**; Wayland `zwp_text_input_v3`; X11 XIM | «Pre-1.0, cambios incompatibles frecuentes». Hay que depender de git; documentación escasa. Probado a gran escala: Zed v1.29.3 (2026-11-20). `gpui-component` 0.10.0 (Apache) fija `gpui-pre =0.3.12` |
| **iced** | 0.14.0 (2025-12-07); principal 0.15-dev | MIT | Por winit (0.30 en la 0.14; la principal usa un fork); wgpu 27 o tiny-skia | «Input method support» es nuevo en la 0.14 (#2777). Calidad por plataforma **no verificada** | Texto con cosmic-text 0.15 (sin CoreText ni DirectWrite nativos). Varias ventanas: sí. Widget de terminal de terceros: `iced_term` 0.8.0 |
| **egui / eframe** | 0.37.0 (2026-10-15) | MIT OR Apache-2.0 | winit 0.30.13 + wgpu 30 | IME mejorado en la 0.35 | Modo inmediato: la interfaz se vuelve a maquetar en cada fotograma; la rejilla necesita su propio pintor. Bueno para herramientas, menos para un IDE pulido. `egui_term` en la rama principal (crates.io obsoleto) |
| **winit + wgpu** | winit 0.30.13 (2026-03-02), 0.31.0-beta.4; wgpu 30.0.2 (2026-11-12) | Apache-2.0 / MIT OR Apache | macOS, Windows, X11, Wayland | `Ime::{Preedit, Commit}`; `set_option_as_alt` en macOS. **Abiertos:** #4843 sin TSF en Windows; #4839 X11 ibus sin commit; #4807 Kotoeri en macOS; #4537 **flechas suprimidas durante una tecla muerta en macOS** | Hay que construir todo lo demás (widgets, maquetación, texto) |
| Slint | 1.19.0 | **GPL-3.0-only** o comercial | — | — | Haría el binario GPL-3.0-**only** (§5.8) |

### 5.3 Texto

| | Versión | Licencia | Uso |
|---|---|---|---|
| cosmic-text | 0.19.0 (2026-04-22) | MIT OR Apache | Formado (harfrust), respaldo y emoji; base de GPUI en Linux y de iced |
| swash | 0.2.10 | Apache OR MIT | Rasterizado |
| glyphon | 0.12.0 | MIT/Apache/Zlib | Texto en wgpu sobre cosmic-text |
| crossfont | 0.9.0 | Apache | El de Alacritty, **sin ligaduras** (issue #50 abierta) |

Referencias:
- **Zed:** CoreText en macOS, DirectWrite en Windows y cosmic-text en Linux.
- **Rio:** sugarloaf (Metal, Vulkan o wgpu).

### 5.4 Motores de emulación

| | Qué da | Versión / licencia | Notas |
|---|---|---|---|
| vte | **Solo parser** | 0.15.0, Apache OR MIT | — |
| **alacritty_terminal** | **Terminal completo sin dibujo**: `Term`, rejilla, scrollback, selección, búsqueda, `TermDamage`, `event_loop` y `tty` (Unix con rustix-openpty; **Windows con ConPTY**) | 0.26.0 (2026-04-06), Apache-2.0 | **El teclado Kitty solo se guarda como modo**: el codificador está en la app Alacritty, así que hay que escribirlo. OSC 52 mediante eventos. **Sin imágenes.** Lo usan Zed (fork con parches de PTY), Lapce, iced_term y egui_term |
| **libghostty-vt** | **Terminal completo sin dibujo**: estado, scrollback, *render state*, **codificadores de teclado y ratón**, selección, búsqueda, **imágenes Kitty** | **1.0.1 (2026-11-11)**, MIT, **ABI C estable** con semver | Compila **solo con Zig 0.17**. Binarios precompilados para Windows y Apple, **no para Linux**. Con MSVC, solo la DLL. El crate Rust `libghostty-vt` 0.2.2 sigue en la API **anterior a la 1.0** (la rama principal ya va por la 1.0.1, sin publicar). Lo usan los terminales de JetBrains. Muy reciente: la 1.0 salió el 6-11-2026 |
| wezterm-term | Terminal completo (sixel, iTerm2, imágenes Kitty) | Solo por git, MIT | No está en crates.io. WezTerm sin versión estable desde el 2024-02-03 |
| termwiz | Kit de herramientas, **no un emulador** | 0.23.3 | — |
| vt100 | Parser + pantalla en memoria | 0.18.1, MIT | Para multiplexores; teclado Kitty no verificado |
| rio-backend | Backend completo | 0.5.32, MIT | Muy activo; corre en macOS, Windows y Linux |

### 5.5 PTY y procesos

| | Versión | Windows | Notas |
|---|---|---|---|
| portable-pty | 0.9.0 (2025-02-11), MIT | ConPTY | **Issues abiertos:** #6783 «0.9.0 doesn't work on windows» (lecturas basura; la 0.8.1 funciona); #8338 `kill()` devuelve al revés en Windows, arreglado en la rama principal **sin publicar**; #7025 |
| `alacritty_terminal::tty` | 0.26.0 | ConPTY | Integrado con su bucle de eventos. Zed lo parcheó (fallo de E/S no bloqueante y máscara de señales del hijo) |
| teletypewriter (Rio) | 0.5.32, MIT | ConPTY | — |
| pty-process | 0.5.4, MIT | **No** | Solo Unix |
| conpty | 0.7.0 (2024) | Solo Windows | Abandonado |

### 5.6 Editor

| | Versión / licencia | Nota |
|---|---|---|
| ropey | 1.6.1 estable (2023); 2.0.0-beta.1 (2025-08) | La usa Helix (1.6.1) |
| tree-sitter / tree-sitter-highlight | 0.27.2 (2026-11-07), MIT | — |
| lsp-types | 0.97.0 (**2024-06**) | Estancado: Zed, Helix y Lapce usan forks |
| async-lsp | 0.2.4, MIT OR Apache | Cliente **y** servidor |
| tower-lsp | 0.20 (2023) | Solo servidor, estancado |
| helix-core, -lsp, -view | Solo por git (25.7.1), MPL-2.0 | Reutilizable por archivo |
| editor, language, lsp, terminal y terminal_view de Zed | git, `publish = false`, **GPL-3.0-or-later** | Licencia compatible, pero **muy acoplados** (project, workspace, rpc, settings…). Sirven de **referencia** y para copiar fragmentos con atribución |

### 5.7 Piezas auxiliares (crates.io, 22-11-2026)

| Crate | Versión | Nota |
|---|---|---|
| notify | 9.0.0 (2026-11-21, CC0) | **Salió ayer**: se recomienda empezar con la última 8.x y subir cuando madure. Usa FSEvents, ReadDirectoryChangesW e inotify, sin un descriptor por archivo en macOS, lo que resuelve D12 |
| arboard | 3.7.0 | Portapapeles multiplataforma, con imágenes |
| interprocess | 2.4.9 | Sockets locales y tuberías con nombre |
| directories | 6.0.0 | — |
| unicode-width | 0.2.3 | — |
| gix | 0.90.0 | — |
| insta | 1.49.0 | — |
| proptest | 1.12.0 | — |

### 5.8 Licencias frente a GPL-3.0-or-later

- **Compatibles:** MIT, Apache-2.0, Zlib, CC0 y MPL-2.0 (por archivo).
- **Código GPL-3.0-or-later de Zed:** reutilizable con atribución, lo cual es una ventaja real para la vista de terminal.
- **Evitar:**
  - **Slint (GPL-3.0-only):** quitaría el «or later».
  - Las partes **AGPL-3.0** del cliente de Warp, abierto en abril de 2026 (fuera de `warpui`, que es MIT).
- **No verificado:** si los archivos de Helix llevan la nota «Incompatible With Secondary Licenses» de MPL.
- **Fuentes empaquetadas:** OFL. Revisarlas en cada distribución.

### 5.9 Recomendación técnica (provisional, condicionada a la Fase 1A)

**Interfaz: favorita provisional GPUI, con iced como competidora real.**
- **A favor de GPUI**
  - Texto nativo por plataforma.
  - IME implementado en las tres, incluido `NSTextInputClient`, que es lo que hace bien las teclas muertas del teclado ISO.
  - Hay un terminal (Zed) e IDE en producción con exactamente esta combinación, y su código GPL sirve de referencia.
- **En contra:** sin versión reciente en crates.io, API inestable y depender de git.
- **iced gana si GPUI falla:**
  - el teclado o el IME en alguna plataforma;
  - o si fijar la versión resulta inmanejable.
- **egui y winit+wgpu se descartan** como interfaz principal: no encajan con un IDE pulido o exigen construirlo todo.

**Motor: favorito provisional alacritty_terminal, con libghostty-vt como competidor real.**
- **A favor de alacritty_terminal**
  - Rust puro: se compila con `cargo` en los tres sistemas.
  - `tty` con ConPTY incluido.
  - Lo usan Zed, Lapce y otros.
- **En contra:** hay que escribir el **codificador del teclado Kitty**, justo donde la 0.6 tuvo errores.
- **libghostty-vt gana si:**
  - el codificador propio no supera la prueba de conformidad;
  - y la cadena Zig 0.17 + FFI es manejable en la CI de los tres sistemas.

**PTY:** el `tty` del motor elegido o un crate propio fino sobre rustix y windows-sys.
**Se evita portable-pty 0.9.0** en Windows mientras #6783 y #8338 sigan sin publicarse.

**Editor:** en las primeras fases, un editor TUI externo por pestaña nativa, opcional y
sin integración. Más adelante, uno propio con ropey, tree-sitter y async-lsp (o lsp-types
en un fork), con Helix y Zed como referencia (§6.8).

---

## 6. Arquitectura propuesta para vkTERM 2.0

### 6.1 Principios y cómo se cumplen

| # | Principio | Cómo |
|---|---|---|
| 1 | Rust en el núcleo y en la app | Todo el espacio de trabajo es Rust; sin scripts de shell en tiempo de ejecución |
| 2 | **Una sola autoridad** | `vkterm-core`: una máquina de estados sin E/S, dueña de ventanas, pestañas, árbol de paneles, foco, modo, mapa de teclas y comandos. Todo evento entra por ella; nada fuera cambia el foco ni la disposición |
| 3 | Ghostty, Zellij, Micro y AppleScript no son obligatorios | El terminal es un widget propio sobre un motor de biblioteca; la disposición es propia; el editor TUI es opcional; la IPC es un socket o una tubería |
| 4 | Sin motor VT propio | alacritty_terminal o libghostty-vt detrás de un trait |
| 5 | Módulos separados | Crates: core, term, pty, session, ui y app (§6.3), con dependencias en una sola dirección |
| 6 | Núcleo sin macOS | `core`, `term`, `session` y `workspace` no dependen de la plataforma; lo de cada plataforma va en `pty/{unix,windows}` y en `app` |
| 7 | Teclado físico ISO | Texto e IME del sistema (nunca se interpretan códigos de tecla para generar texto); ⌥ escribe caracteres; las acciones van por ⌘ (Ctrl en Windows y Linux, configurable) |
| 8 | Renderizado fluido y Unicode | Una única función de ancho, compartida por el motor y el dibujo; selección sobre la rejilla del motor |
| 9 | TUI, ssh y agentes | Codificadores legacy y Kitty, ratón SGR, pegado entre corchetes, OSC 7/8/52 con política; `TERM=xterm-256color` + `COLORTERM` |
| 10 | Sin bloqueos | Un hilo lector por PTY; el motor protegido por un mutex justo; daño acumulado por fotograma; presupuesto de interpretación por fotograma; scrollback acotado |
| 11 | Cierre seguro y recuperación | Escalada de señales por panel; vigilante mínimo de procesos (V9); estado persistido de forma atómica |
| 12 | Pruebas desde el principio | El núcleo sin interfaz es determinista; pruebas de PTY reales en la CI de los 3 SO; capturas de pantalla doradas; pruebas físicas solo para lo que no se puede automatizar, siempre marcadas |

### 6.2 Diagrama de componentes

```
                    ┌──────────────────────────── vkterm-app (binario) ───────────────────────────┐
 teclado/IME/ratón ─▶│ vkterm-ui (GPUI o iced, provisional)                                         │
   (plataforma)      │  vistas: TerminalView · Árbol · Pestañas · Paleta · Barra · Menús · Diálogos │
                     │        │ InputEvent (tecla+mods+texto+IME, ratón, foco de ventana)           │
                     │        ▼                                                                     │
                     │ vkterm-core  ── autoridad única ─────────────────────────────────────────── │
                     │  Workspace{ventanas→pestañas→árbol de paneles}, Foco, Modo(terminal|IDE),    │
                     │  Keymap(+secuencias ⌘K…), Comandos, Política(OSC/pegado/confianza)           │
                     │        │ Effects: Write(panel,bytes) · Spawn · Resize · Close · Persist · UI  │
                     │        ▼                                                                     │
                     │ vkterm-session ─ paneles ↔ (PTY + motor) · API de mensajes (separable)       │
                     │   ├─ vkterm-term: trait TerminalEngine{alacritty | libghostty} + codificadores│
                     │   └─ vkterm-pty: spawn/resize/señales · Unix: rustix · Windows: ConPTY+Job    │
                     │ vkterm-workspace: árbol, fuzzy, git, quick pick, memoria… (lógica pura)      │
                     │ vkterm-git · vkterm-fs (notify) · vkterm-config (temas VS Code, ajustes)     │
                     │ vkterm-editor + vkterm-lsp (más adelante)                                    │
                     └──────────────────────────────────────────────────────────────────────────────┘
   vkterm (CLI) ──IPC (socket 0600 / tubería con nombre + token del panel)──▶ vkterm-app
   vkterm-reaper (vigilante mínimo; sin PTY ni estado) ◀── vigila la vida de vkterm-app
```

### 6.3 Organización de crates

| Crate | Depende de | Contenido | Pruebas |
|---|---|---|---|
| `vkterm-core` | — (puro) | Modelo, foco, modos, mapa de teclas y secuencias, comandos, reductor `(estado, evento) → (estado, efectos)` | Unitarias + proptest (invariantes: exactamente un foco, ningún panel oculto con el foco…) |
| `vkterm-term` | alacritty_terminal o libghostty-vt | Trait `TerminalEngine`; adaptadores; codificador de teclas (legacy + Kitty) y de ratón; política de OSC; ancho Unicode | Conformidad: tablas del protocolo Kitty y reproducción de capturas (salida grabada → pantalla esperada, con insta) |
| `vkterm-pty` | rustix / windows-sys | Abrir el PTY, lanzar en su propio grupo o sesión (Unix) o Job (Windows), redimensionar, señales, recoger | PTY reales en la CI de macOS, Linux y Windows |
| `vkterm-session` | term, pty | Paneles vivos, hilos lectores, daño por fotograma, contrapresión | Integración sin interfaz: varios paneles, salida masiva, cierre |
| `vkterm-workspace` | — | Los 19 módulos puros de la 0.6 portados (§6.13) | Sus 91 tests |
| `vkterm-git` | — (CLI de git) | Port de `bin/vkterm-git` (porcelain v2 -z, `merge-tree`, `GIT_LITERAL_PATHSPECS`, `--no-optional-locks`) + el modo restringido de S1 | Port de `test_vkterm_git.py` |
| `vkterm-fs` | notify | Vigilancia del proyecto con antirrebote | Temporales en los 3 SO |
| `vkterm-config` | serde | Ajustes TOML, temas (salida de `gen-themes`), mapas de teclas del usuario, estado por proyecto (escritura atómica y versionada) | Archivos corruptos y migraciones |
| `vkterm-ui` | GPUI o iced | Vistas; traducción de los eventos de la plataforma a `InputEvent` | Capturas de pantalla (más adelante) y pruebas físicas |
| `vkterm-app` | todos | Arranque, menús nativos, instancia única, IPC, vigilante | Pruebas de extremo a extremo |
| `vkterm-cli` | interprocess | `vkterm .`, `vkterm RUTA`, `-r` | — |
| `vkterm-reaper` | rustix / windows-sys | Vigilante mínimo (§6.5) | V9 |
| `vkterm-testkit` | core, session | Conductor sin interfaz: inyecta `InputEvent` y lee las pantallas del motor | — |
| `vkterm-editor`, `vkterm-lsp` (Fase 5) | ropey, tree-sitter, async-lsp | Editor propio | — |

### 6.4 Motor y framework

**Intercambiables por diseño.**
- `vkterm-term` expone `TerminalEngine`: entrada de bytes, lectura de la rejilla y del daño, modos, selección.
- `vkterm-ui` es el único crate que conoce el framework.

**Elección final al cerrar la Fase 1A** (§9.3). Favoritos provisionales en §5.9.

### 6.5 Procesos y PTY

**Lanzar un panel**
- Unix: PTY con `setsid()` + terminal de control; el hijo es líder de una sesión nueva (SID = su pid).
- Windows: ConPTY + el proceso asignado a un **Job Object** al crearlo
  (`PROC_THREAD_ATTRIBUTE_JOB_LIST`), sin permitir que se salga del Job.

**Cierre normal de un panel**
1. Unix: SIGHUP al grupo en primer plano y a la sesión del panel (`killpg`).
2. Espera de 2-3 s.
3. SIGKILL de lo que quede de esa sesión.
4. Windows: `ClosePseudoConsole` + `TerminateJobObject`.

Si hay agentes en marcha o cambios sin guardar, la interfaz pide confirmación antes.

**V9 tras un `kill -9` de la app.** Si la app muere, el kernel cierra los maestros de
los PTY. POSIX manda entonces **SIGHUP al proceso de control** de cada esclavo
(Open Group, *General Terminal Interface*). Pero **esto no garantiza nada**: los
procesos que ignoran SIGHUP, los de otro grupo y los que hacen `setsid` sobreviven.
Por eso hace falta un **vigilante mínimo** (`vkterm-reaper`):

| SO | Mecanismo | Garantía |
|---|---|---|
| **Windows** | `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`: al cerrarse el último *handle* del Job (lo tiene solo la app), el sistema termina **todos** los procesos del Job (Microsoft Learn, *Job Objects*) | Fuerte. Condición: no duplicar el *handle* y no permitir que se salgan del Job. **No hace falta vigilante** |
| **Linux** | El vigilante vigila la vida de la app con una tubería: al morir la app, lee EOF. Mata las sesiones y grupos de los paneles. Mejor aún, si hay un cgroup v2 delegado (sesión de usuario de systemd), cada panel va en su cgroup y el vigilante escribe `1` en `cgroup.kill`, que mata todo el subárbol aunque los procesos hayan hecho doble fork (docs.kernel.org, Linux ≥ 5.14). `PR_SET_PDEATHSIG` solo cubre al hijo directo y va ligado al **hilo** que lo creó (man7). `PR_SET_CHILD_SUBREAPER` solo atrapa a los huérfanos si el vigilante es su ascendiente | Fuerte con cgroup; sin él, la misma que en macOS |
| **macOS** | El vigilante vigila el pid de la app con kqueue `EVFILT_PROC`/`NOTE_EXIT` («si un proceso puede ver a otro, puede vigilarlo», `man kqueue` local), o con la tubería. Al morir la app: `killpg` de cada grupo de cada sesión de panel, y luego enumera los procesos con esa SID (sysctl `KERN_PROC`) y los mata. **No existe subreaper** | Limitada: los que se escapan a propósito con doble fork + `setsid` (reasignados a launchd) quedan fuera |

**El vigilante no guarda PTY, ni sesiones, ni estado.**
- Es un proceso de unos cientos de líneas que nace con la app y termina tras limpiar.
- **No es un servidor de sesiones.**
- Si se matan a la vez la app **y** el vigilante, no hay garantía. Se documenta.

**V9 reformulado con límites verificables** (§9.4): ningún proceso con la SID de un
panel, ni de sus grupos, ni de su cgroup o Job, sigue vivo a los 5 s del `kill -9`. Los
que se escapan a propósito en macOS (y en Linux sin cgroup) se **enumeran** en el
informe de la prueba.

### 6.6 Modelo de sesiones, pestañas y paneles

**Estructura**
- `Ventana → Pestañas → Disposición`.
- La disposición es un árbol de divisiones en modo terminal, o la plantilla IDE de cinco zonas.
- Cada panel es `Terminal(motor+PTY)`, `Explorador`, `Editor`, `Barra` u otro.

**Modo terminal → IDE**
1. `vkterm .`, escrito en el panel P de la pestaña T, envía por IPC `{token de P, ruta}`.
2. El núcleo **convierte T**: el panel P (su PTY, su scrollback, su shell) se guarda **intacto y oculto**.
3. Se crea la plantilla IDE con un Shell nuevo en la carpeta.

No hay proceso hijo, ni AppleScript, ni tablas que activar. El modo es un campo de `Tab`
en el núcleo, así que nada puede «vaciarlo» por fuera (adiós a D1, D2, D10 y D30).

**⌘K F**
1. Cierra los paneles del IDE (con confirmación si se perdería algo).
2. Vuelve a mostrar P tal como estaba.

**Mover el IDE a otra ventana:** dentro del proceso, se mueve una `Tab` entre ventanas,
con todo vivo y sin Detach.

**Una carpeta = un IDE:** índice `ruta → Tab` en el núcleo, con estado transaccional
(adiós a D29 y D17).

**Que sobrevivan al cierre: no.**
- Cerrar una ventana cierra sus sesiones, como hoy cerrar la pestaña. Al volver se restaura la disposición y la memoria, no los procesos.
- **Por qué no hay servidor persistente:**
  1. El usuario decidió que «la sesión dura lo que su pestaña» (`docs/architecture.md:810`).
  2. Mover el IDE de ventana ya no necesita sacar las sesiones del proceso.
  3. Un demonio reintroduce justo lo que se quiere quitar:
     - sockets y sus carreras (D4, D35);
     - huérfanos (D5);
     - versiones mezcladas entre cliente y servidor (D8);
     - cachés compartidas (S4).
  4. Claude Code y Codex tienen su propio `--resume`.
- **Puerta abierta:** `vkterm-session` habla por mensajes y se puede sacar a otro proceso si un día se pide sobrevivir a una caída de la interfaz. Esa decisión exigiría su propia prueba.

### 6.7 Eventos y foco

**Recorrido de una tecla**
1. La plataforma (IME del sistema) da `InputEvent{tecla física, tecla lógica, mods, texto, composición}`.
2. Para cada `InputEvent`, el `core`:
   - resuelve el mapa de teclas, con secuencias;
   - si está enlazada, ejecuta el comando y **nunca** llega al PTY;
   - si no, la envía al **panel con el foco**.
3. El codificador del motor, según los modos que pidió la aplicación (legacy o Kitty), escribe en el PTY.
4. El texto compuesto (teclas muertas) llega como texto, no como teclas.

**Ratón.** Las coordenadas se resuelven en el `core`, que dice qué panel está debajo:
- el clic enfoca y además llega al panel (como `mouse_click_through`);
- si la aplicación pidió ratón, SGR;
- si no, selección propia.

El **clic derecho** abre un menú nativo según el panel. Ya no hacen falta parches.

**Selección.** **Un solo dueño por panel**:
- en los terminales, el motor;
- en el editor, el editor.

⌘C copia la del panel con el foco. Sin selección, en un terminal no hace nada; en el editor, copia la línea.

**Foco.** Es un único valor en el `core`. Las vistas lo leen; nadie lo guarda aparte.

### 6.8 Editor

- **Etapa 0 (opcional, Fase 2): «editor externo por pestaña»**
  - Cada pestaña nativa del editor es un panel de terminal con `$EDITOR archivo` (Micro, nvim o Helix; opcional).
  - Abrir un archivo **lanza un proceso**: nunca teclea en otro (adiós a S3, D9 y D18).
  - Límite: sin estado de «modificado» fiable ni funciones entre pestañas. Al cerrar, se pregunta si hay procesos de editor vivos.
- **Etapa 1 (Fase 3, corrección de la revisión del 22-11): editor nativo mínimo**, antes de las funciones avanzadas.
  - Abrir, editar y guardar archivos; pestañas; detección de cambios sin guardar (lo que necesita ⌘K F).
  - ropey + texto plano, sin tree-sitter ni LSP.
  - Así la experiencia de la captura (editor en el centro) existe pronto, sin depender de un editor externo.
- **Etapa 2 (Fase 5): editor completo**
  - tree-sitter-highlight + async-lsp sobre el editor mínimo, con una lista de paridad con Micro: multicursor, comentar, indentar, mover y duplicar línea, buscar y reemplazar, autoguardado, brackets, F12, ⌘I, renombrar, formato y símbolos.
  - Se usan como referencia Helix (MPL) y el `editor` de Zed (GPL, copiable con atribución).
  - Desbloquea lo que Micro no permite: plegado, brackets por nivel y panel de Problemas.

### 6.9 Persistencia y recuperación

**Dónde y cómo se guarda**
- Ubicación: el directorio de datos de la plataforma (`directories`), **no** dentro del repositorio (adiós a D16 y D28).
- Contenido:
  - ajustes en TOML;
  - estado por proyecto (pestañas, zonas, foco, explorador) en un JSON **versionado**;
  - ventanas abiertas.
- Escritura: archivo temporal + `fsync` + `rename`. Se guarda al cambiar algo (con antirrebote) y al cerrar.
- Al leer: si está corrupto, se usan los valores por defecto y se conserva el `.bak`.

**Recuperación tras una caída**
- Se restaura la disposición y la memoria; los procesos no.
- Con el editor propio, copia de los búferes sin guardar (como el *hot exit* de VS Code).

**Recargar la configuración** es un **cambio atómico** del mapa de teclas en el `core`.
Nunca hay un estado intermedio «sin atajos» (adiós a D1).

### 6.10 Soporte multiplataforma

| | macOS (arm64 + x86_64) | Windows 10/11 | Linux X11 y Wayland |
|---|---|---|---|
| PTY | rustix openpty | ConPTY (Windows 10 1809+) | rustix openpty |
| Árbol de procesos | sesión/grupo + vigilante | Job Object | sesión/grupo + cgroup v2 (si está delegado) + vigilante |
| IME | `NSTextInputClient` (GPUI) o winit | IMM32 (GPUI) o winit (sin TSF, #4843) | text-input-v3 / XIM |
| Portapapeles | arboard | arboard | arboard (Wayland: verificar en la Fase 1) |
| Vigilancia de archivos | FSEvents (notify) | ReadDirectoryChangesW | inotify |
| IPC de la CLI | socket Unix 0600 | tubería con nombre + ACL | socket Unix 0600 |
| Paquete | `.app` firmada con Developer ID + notarización | MSI o MSIX | AppImage o Flatpak (Fase 6) |

**Atajos:** ⌘ en macOS; Ctrl+⇧ o Ctrl en Windows y Linux, por mapa de teclas, para no
chocar con Ctrl-C en los terminales. Decisión de diseño para la Fase 2.

**Cuándo cuenta como compatible:** **la compilación no cuenta**. Solo cuentan las pruebas
ejecutadas en ese sistema (§9).

### 6.11 Seguridad (resumen de diseño)

| Asunto | Diseño |
|---|---|
| Confianza en la carpeta | Modo restringido (S1) |
| IPC | Socket del usuario 0600 o tubería con ACL. Un token aleatorio por panel, en su entorno, **identifica** el panel de origen de `vkterm .`, pero **no prueba que el proceso sea de confianza**: cualquier proceso del panel puede leerlo. Por eso: capacidades mínimas y **nada destructivo por IPC**; lo destructivo solo desde la interfaz (S2) |
| OSC | Escritura OSC 52 con política, lectura denegada; OSC 8 con vista previa; títulos saneados; longitudes limitadas (S5) |
| Pegado | Corchetes solo si el panel tiene activo DECSET 2004 (estado del motor); sin él, pegado sin ESC y aviso ante contenido de varias líneas o de riesgo. Pruebas con el modo activado, desactivado y cambiando |
| Sistema de archivos | Las operaciones del explorador, limitadas a la raíz del proyecto (sin `..`, enlaces simbólicos resueltos y comprobados); `.vkterm` validado |
| Entorno | Explícito, sin variables internas (S6) |
| Credenciales | Nunca se guardan; git y ssh las piden en un panel; se respetan los *credential helpers* |
| Aislamiento entre proyectos | Estado separado por proyecto; procesos de cada panel en su sesión, Job o cgroup; sin artefactos compartidos que se recompilen en caliente (adiós a D8) |

### 6.12 Estrategia de pruebas (sin falsos positivos)

| Capa | Qué | Dónde |
|---|---|---|
| Núcleo | Reductor puro: secuencias de `InputEvent` → estado y efectos esperados; propiedades (un foco, ningún panel huérfano) | CI en los 3 SO |
| Motor | Conformidad del codificador (tablas del protocolo Kitty); reproducción de capturas grabadas (vim, htop, less, Claude Code y Codex grabados con `script`) → instantánea de la rejilla | CI en los 3 SO |
| PTY y sesión | Procesos reales: eco, redimensionado (`stty size`), salida masiva, cierre, huérfanos (V9) | CI en los 3 SO (ejecutando, no compilando) |
| Interfaz | Traducción de los eventos de la plataforma a `InputEvent` con eventos **del sistema** cuando sea posible; capturas de la vista | Por SO |
| Física | Lista manual con una columna de resultado **obligatoria**; teclado ISO real en cada SO | Hardware o máquina virtual por SO |

**Reglas**
- Lo sintetizado nunca se presenta como físico.
- Las pruebas no tocan estado global del usuario: HOME, directorio de estado y socket aislados, y nada de `pgrep` en todo el sistema.
- Un `True` sin comprobar es un fallo de la prueba.

### 6.13 Qué se rescata de la 0.6

**Se rescata (sin acoplamientos)**
- **19 módulos puros** de `plugins/vkterm/src/lib.rs` (~4 139 líneas, 91 tests): tree, fuzzy, git (porcelain v2), shortcuts, clipboard, menu (colocación), closing, memory (adaptar el formato), themes y themes_data, newfile, search, style (derivar la paleta), commands (catálogo), question, quickpick y folders.
  - `layout.rs` genera KDL de Zellij: se conserva el **concepto** de zonas, no el código.
- La lógica de `bin/vkterm-git` y sus tests.
- `scripts/gen-themes.py` + `config/themes/` (24 temas de VS Code con su procedencia en `SOURCES.json`).
- El catálogo de atajos y comandos (`docs/keybindings.md`, `src/commands.rs`).
- Las decisiones de §4.3.
- `docs/manual-tests.md` como lista de partida.
- Las lecciones de §2.9.

**No se rescata**
- AppleScript, las tablas de atajos y su vigilante.
- La RPC por Alt.
- `vkterm-open` y `vkterm-micro` (teclas inyectadas).
- Los parches de Zellij y Ghostty.
- Los permisos de Zellij.
- `override_layout`.
- El sondeo de la Lua de Micro.
- El lanzador C.
- `smoke-test.py` y `e2e-ghostty.py` como código (sus escenarios sí).

### 6.14 Ruta A frente a ruta B

| | A. Reconstrucción nativa completa | B. Núcleo Rust primero, interfaz nativa después |
|---|---|---|
| Qué se construye primero | Todo a la vez: ventana, terminal, IDE, editor | Núcleo sin interfaz + PTY + motor, con pruebas; luego la interfaz |
| Riesgo de acoplamiento | **Alto**: la presión por ver la interfaz mezcla la lógica con las vistas, y la «autoridad única» se diluye otra vez | Bajo: el núcleo nace sin interfaz y probado |
| Riesgo de descubrir tarde fallos de teclado, IME o renderizado | Bajo | **Alto en B pura**: se puede diseñar un núcleo cuyo modelo de entrada no case con lo que da el framework |
| Algo usable pronto | Tarde (meses) | Tarde en B pura |
| Riesgo total | Alto | Medio |

**Recomendación: B con una prueba vertical nativa temprana.** Es lo que ChatGPT llamó
«ruta B con una prueba vertical nativa temprana».
- El núcleo nace separado, como en B.
- En la Fase 1 una ventana nativa fina lo atraviesa de punta a punta en los tres
  sistemas, que es lo que tiene de bueno A, para retirar enseguida los riesgos de
  teclado, IME, texto y procesos.

**Se descarta** el intermedio «vkmux, una TUI dentro de Ghostty» del estudio del 5-11:
seguiría dependiendo de las tablas de Ghostty para ⌘, es decir, de R1.

---

## 7. Matriz de riesgos

| # | Riesgo | Prob. | Impacto | Mitigación |
|---|---|---|---|---|
| K1 | API de GPUI inestable o sin versiones publicadas | Alta | Media | Fijar una revisión de git o `gpui-pre`; aislarlo en `vkterm-ui`; iced como alternativa medida en la 1A |
| K2 | IME y teclas muertas mal en Windows o Linux (winit sin TSF; Wayland) | Media | **Alta** | Puerta eliminatoria en la 1A con teclado ISO real en cada SO |
| K3 | Codificador Kitty propio (con alacritty_terminal) con errores sutiles | Media | Alta | Pruebas de conformidad; reutilizar el código GPL de Zed o el codificador de libghostty-vt |
| K4 | libghostty-vt: Zig 0.17 exacto, bindings Rust sin publicar para la 1.0, sin binario Linux, 1.0 de hace 2 semanas | Alta (si se elige) | Media | Comparar el coste de compilación en la CI de la 1A; FFI propia y fina si hace falta |
| K5 | Calidad del texto (emoji, ligaduras, respaldo) peor que Ghostty | Media | Media | Capturas comparadas en la 1A; GPUI usa texto nativo en macOS y Windows |
| K6 | ConPTY: diferencias en Windows 10 (ratón, redimensionado, reflujo) | Media | Media | Probar en Windows 10 y 11 reales; versión mínima documentada |
| K7 | portable-pty 0.9.0 roto en Windows | Confirmado (issues) | Media | No usarlo; usar el `tty` del motor o un crate propio |
| K8 | Alcance del editor propio | Alta | Alta | Etapa 1 con un editor externo; la Fase 5 con su lista de paridad y su propia puerta |
| K9 | Un solo desarrollador | Alta | Alta | Fases con puerta; nada fuera de alcance; la 0.6 congelada |
| K10 | Firma, notarización y TCC en macOS (hoy ad hoc: cada compilación vuelve a pedir permisos) | Media | Media | Developer ID desde la Fase 2; identificador propio distinto del de la 0.6 |
| K11 | Accesibilidad (VoiceOver, Narrador, AT-SPI) peor que hoy | Alta | Media | Medirla en la 1A (soporte de GPUI e iced **no verificado**); requisito de la Fase 6 |
| K12 | Falsos positivos en las pruebas (ya ocurrió) | Alta | Alta | Reglas de §6.12; resultados físicos con su columna |
| K13 | No hay equipos Windows, Linux ni macOS Intel en este entorno | Confirmado | Alta | Conseguir hardware o máquinas virtuales **antes** de la 1A (§9.2) |
| K14 | Licencias (Slint, AGPL de Warp, fuentes) | Baja | Media | Lista de licencias permitidas; `cargo-deny` en la CI |
| K15 | Pérdida de funciones de Ghostty (Secure Input, Services, menús) | Media | Baja-media | Inventario de la Fase 2 |
| K16 | El vigilante (V9) no cubre los escapes por doble fork en macOS | Confirmado (diseño de macOS) | Baja | Límite documentado; se enumera en la prueba |
| K17 | Expectativa de que las sesiones sobrevivan | Baja | Media | Puerta de decisión documentada (§6.6) |

---

## 8. Plan de desarrollo por fases

Cada fase termina con un informe y la revisión antes de seguir. Desde la Fase 1, la CI
**ejecuta** las pruebas en macOS, Windows y Linux. La 0.6 sigue siendo la herramienta
diaria hasta la Fase 7, con otro identificador de app.

| Fase | Contenido | Puerta de salida | Estimación (no validada; 1 persona + IA, ~25 h/sem) |
|---|---|---|---|
| **0** | Esta auditoría | Revisión de este informe | Hecha |
| **1A** | Duelo: GPUI frente a iced con el mismo núcleo, PTY y motor; alacritty_terminal frente a libghostty-vt sin interfaz | Elección con los criterios de §9.3 | 3-5 semanas |
| **1B** | Prueba de viabilidad con la combinación ganadora: V1-V12 | Todos los V aprobados en los 3 SO (§9.4) | 3-4 semanas |
| **2** | Terminal diario: pestañas, divisiones, ventanas, temas (los 24), fuentes, mapa de teclas del usuario, scrollback y búsqueda, menús nativos, instancia única + CLI, política de OSC, firma | Usable a diario en macOS; pruebas reales en Windows y Linux | 8-12 semanas |
| **3** | IDE: `vkterm .`, plantilla de 5 zonas, ocultar y mostrar, ⌘1-⌘5, atenuado, ⌘K F, memoria, recientes, mover el IDE de ventana, agentes, barra de estado, paleta y ⌘P, ventana de atajos; **editor nativo mínimo** (abrir, editar, guardar, pestañas, cambios sin guardar) | Paridad con la disposición y los flujos de la 0.6 | 8-11 semanas |
| **4** | Explorador (notify), git y Control de código fuente, `merge-tree`, buscar y reemplazar, confianza en la carpeta | Paridad + S1 resuelto | 4-6 semanas |
| **5** | Editor completo sobre el mínimo (tree-sitter, LSP, multicursor, refactorización) | Lista de paridad con Micro | 10-16 semanas |
| **6** | Endurecimiento multiplataforma: paquetes (MSI, AppImage o Flatpak), accesibilidad, ConPTY en Windows 10, rendimiento | Pruebas físicas completas en los 3 SO | 6-10 semanas |
| **7** | Migración desde la 0.6 (memoria y temas) y retirada | — | 2-4 semanas |

---

## 9. Criterios de aceptación de la prueba de viabilidad (propuestos, no ejecutados)

### 9.1 Alcance

**Dentro**
- Una ventana nativa.
- Dos terminales a la vez con su PTY cada una.
- Teclado, ratón y foco.
- Copiar y pegar.
- Redimensionado.
- Aplicaciones TUI reales.
- Cierre de procesos.

**Fuera:** explorador, git, LSP, editor, pestañas, temas e IDE.

### 9.2 Entorno necesario

Esta máquina solo cubre la primera fila. Las demás hay que conseguirlas antes de la 1A (K13).

| SO | Hardware | Teclado | Disponible hoy |
|---|---|---|---|
| macOS 27 Apple Silicon | Este Mac | Español ISO físico | Sí |
| macOS Intel (x86_64) | Mac Intel o runner `macos-13` (solo sin interfaz) | — / ISO | No |
| Windows 11 x64 y Windows 10 22H2 x64 | PC o máquina virtual con escritorio | Distribución española (física o con paso directo, anotando cuál) | No |
| Linux: GNOME en Wayland y una sesión X11 (p. ej. Ubuntu 24.04/26.04) | PC o máquina virtual | Distribución española | No |

### 9.3 Fase 1A: duelos con criterios fijados de antemano

**Interfaz: GPUI frente a iced.** Mismo núcleo, PTY y motor; dos interfaces mínimas
(`poc-gpui` y `poc-iced`) con dos paneles de terminal. Orden de desempate:

1. **(Eliminatorio)** Teclado físico ISO correcto en **todos** los SO: los dos ⌥/AltGr, las teclas muertas, ⌃, ⌘ y Ctrl, la repetición. Si un framework falla en algún SO sin solución documentada, queda descartado.
2. Texto correcto: Unicode, emoji ZWJ, CJK, combinados; el cursor donde dice el motor.
3. Tiempo de fotograma con salida masiva en el otro panel.
4. Madurez de los widgets para el IDE: árbol, pestañas, paleta, menús.
5. Mantenimiento: versión publicada frente a git.
6. Accesibilidad básica.

**Motor: alacritty_terminal frente a libghostty-vt**, sin interfaz y con el mismo arnés.
Orden de desempate:

1. Conformidad del **codificador de teclado** (legacy y Kitty: banderas 1-31, ⇧Enter, ⌃ con letras y teclas de función) y de ratón.
2. Rejilla idéntica a la esperada al reproducir capturas grabadas (vim, htop, less, man, Claude Code, Codex) y vttest básico.
3. Anchos Unicode coherentes con los de la interfaz.
4. Compilación limpia en la CI de los 3 SO; para libghostty-vt, incluido Zig 0.17.
5. Rendimiento (MB/s) y memoria por 10 000 líneas de scrollback.
6. Funciones extra (imágenes).

### 9.4 Fase 1B: criterios de aprobación

Cada V se ejecuta en **macOS Apple Silicon, macOS Intel, Windows 10, Windows 11, Linux
Wayland y Linux X11**. Si el teclado lo exige, se hace con el teclado **físico**; todo lo
sintetizado se marca como tal.

| V | Criterio | Aprueba si | Se rechaza si |
|---|---|---|---|
| V1 | Ventana nativa | Abre, se redimensiona, se minimiza y cierra con el gestor del SO; un solo proceso de app (+ vigilante) | Fallo de apertura o de cierre en algún SO |
| V2 | Dos PTY independientes | `tty` y `echo $$` (o PID en Windows) distintos en cada panel; lo escrito en uno no aparece en el otro | Comparten el PTY o mezclan la entrada |
| V3 | Teclado | **ISO físico**: ⌥2 = @ y `# [ ] { } \| \ ~ €` con los dos ⌥ (AltGr en Win/Linux); teclas muertas `´a→á`, `¨u→ü`, `^e→ê`, `ñ`; ⌃C → SIGINT, ⌃D → EOF, ⌃Z → suspende; flechas, Inicio, Fin, RePág, AvPág, F1-F12, con los bytes verificados por `cat -v` o un registrador; mantener una tecla 5 s → número de caracteres igual al de repeticiones del SO; **ningún atajo de la app llega al PTY** | Cualquier carácter perdido, duplicado o erróneo; un atajo que llega al PTY |
| V4 | Foco | Atajo de foco y clic cambian el panel con el foco; las teclas solo llegan a ese panel; indicador visible; con `vim` (`mouse=a`) y `htop`, el clic llega con las coordenadas correctas | Una tecla en el panel equivocado; coordenadas erróneas |
| V5 | Copiar y pegar | Arrastrar selecciona exactamente (los caracteres anchos enteros, las líneas partidas unidas); copiar y pegar con el atajo del SO; corchetes **solo** con DECSET 2004 activo (zsh, vim) y **nunca** sin él (`cat`, un programa propio que no lo activa), también al cambiar el modo en caliente; un texto pegado con ESC llega sin ESC; varias líneas sin corchetes → aviso | Texto distinto del original; secuencias de escape pegadas tal cual; corchetes enviados a un programa sin DECSET 2004 |
| V6 | Redimensionado | 30 s arrastrando el borde de la ventana con `vim` y `htop` en los dos paneles: sin caídas; al parar, `stty size` = la rejilla visible; tras el repintado del programa, ni celdas viejas ni restos | Caída; tamaño desincronizado; corrupción que persiste tras ⌃L |
| V7 | TUI reales | Usables de verdad: vim/nvim, htop, less, man, `ssh localhost` + htop, tmux, `claude`, `codex` (teclado Kitty: ⇧Enter, etc.), vttest (menús 1-2) | Alguna inutilizable o con el teclado roto |
| V8 | Salida masiva | `yes` o `cat` de 100 MB en un panel. Se mide la **latencia de entrada a presentación** en el otro panel (de la tecla inyectada en el núcleo al fotograma que la muestra), con p50, p95 y p99 y un registro reproducible, además del tiempo de proceso de eventos y la duración de los fotogramas. Umbrales fijados **antes** de medir (propuesta: p95 ≤ 50 ms, p99 ≤ 100 ms, ningún bloqueo del hilo de entrada > 100 ms). ⌃C detiene el flujo en menos de 1 s | Cualquier umbral superado; ⌃C que no detiene |
| V9 | Cierre de procesos | (a) cerrar un panel: su sesión o Job, sin vivos a los 3 s; un proceso con `trap '' HUP` muere por SIGKILL tras el tiempo de espera. (b) `kill -9` de la app: a los 5 s, ningún proceso con la SID o los grupos de un panel (Linux: tampoco de su cgroup si está delegado; Windows: ninguno del Job). Los escapes a propósito se **enumeran** | Cualquier proceso no escapado vivo tras el plazo |
| V10 | Unicode | Emoji con tono y ZWJ (👍🏽 👨‍👩‍👧), CJK, `e` + combinante, cajas, Nerd Font: ancho correcto (el cursor tras imprimir coincide con el motor); la selección copia el grafema completo | Desalineación; grafema partido |
| V11 | Pruebas automáticas | El núcleo, la PTY y la sesión sin interfaz **se ejecutan** en la CI de macOS, Windows y Linux y pasan | Solo compila en algún SO; pruebas omitidas en verde |
| V12 | Larga duración | 1 h con salida masiva intermitente + redimensionado por script, sin caídas. Memoria: se mide **después del calentamiento** (scrollback ya lleno); se separa la memoria del scrollback (contada por el motor) del resto; el resto debe quedar plano, con pendiente compatible con cero en una regresión lineal de muestras cada 10 s. Umbrales fijados antes de medir | Pendiente positiva sostenida fuera del scrollback; caída |

### 9.5 Reglas de rechazo global

- Un V3 fallido por limitación del framework en algún SO **rechaza ese framework**. Si
  fallan los dos, se replantea (winit+wgpu propio, o retrasar ese SO tras una decisión explícita).
- Si V9 falla en algún SO, se rechaza el diseño de procesos hasta corregirlo.
- Un resultado sin la evidencia anotada (salida, captura o registro) cuenta como **no ejecutado**.
- **Lo multiplataforma bloquea la aprobación, no el comienzo** (corrección de la revisión del 22-11):
  - la Fase 1A puede empezar en macOS con lo que hay;
  - **ningún candidato se declara ganador** hasta tener resultados ejecutados en Windows y Linux.
- Cada resultado se registra por separado: compilado / pruebas sin interfaz ejecutadas / pruebas gráficas ejecutadas / teclado físico validado / no disponible. Nada que falte cuenta como aprobado.

### 9.6 Entregables de la Fase 1

- Código de la prueba de viabilidad (Fase 1B) y de los duelos (1A).
- Informe con la tabla V1-V12 × SO, con la evidencia de cada celda (física o sintetizada).
- Decisión argumentada de interfaz y motor.
- Lista de lo que queda pendiente.

---

## 10. Recomendación final

1. **Reconstruir con la ruta B y una prueba vertical nativa temprana.** El objetivo no es
   «Rust»: es **una sola autoridad** (`vkterm-core`) dueña del modo, el foco, el teclado,
   la disposición y los procesos, probada sin interfaz. Eso elimina de raíz:
   - R1 y R2: D1, D2, D10, D13-D15, D30;
   - R3: S3, D9, D18;
   - R4: D5-D8, D29;
   - R5: D3, D4, D16.
2. **No cerrar todavía la interfaz ni el motor.** GPUI y alacritty_terminal son los
   favoritos provisionales. iced y libghostty-vt compiten en la **Fase 1A** con criterios
   eliminatorios fijados de antemano. La decisión la toma la evidencia.
3. **Sin servidor de sesiones persistente**, justificado en §6.6. **Con un vigilante
   mínimo de procesos** por plataforma: Job Object en Windows, cgroup o vigilante en
   Linux, vigilante con kqueue en macOS, con el límite documentado. Así V9 se cumple de
   forma verificable.
4. **Windows y Linux desde la Fase 1**, con pruebas reales en cada SO. La Fase 1A puede
   empezar en macOS, pero sin los equipos o máquinas virtuales de §9.2 ningún candidato
   gana ni la Fase 1 aprueba.
5. **La seguridad, prioridad desde el diseño** (S1-S6). La confianza en la carpeta y la
   IPC autenticada sin órdenes destructivas son requisitos de la Fase 3 y la Fase 4, no
   añadidos.
6. **Rescatar la lógica pura** (91 tests), `vkterm-git`, los temas, el catálogo de atajos
   y las decisiones de comportamiento. **No rescatar ninguna junta.**
7. **vkTERM 0.6: congelarlo** como herramienta diaria. Quedan para una decisión aparte,
   fuera de esta fase:
   - instalar el lanzador con la espera (D2);
   - mitigar S2 y S3.

**Siguiente paso:** la revisión de este informe. No se ha escrito ninguna línea del nuevo vkTERM.

---

## Anexo D. Revisión de ChatGPT del 22-11-2026

**Veredicto:** Fase 0 aprobada. La arquitectura definitiva sigue sin aprobar. Fase 1A
autorizada solo como experimentación aislada.

Correcciones incorporadas a este informe el mismo día:

| | Corrección | Dónde |
|---|---|---|
| A | Pegado entre corchetes solo con DECSET 2004 activo | §3.2 S5, §6.11, V5 |
| B | Medir la latencia de entrada a presentación con percentiles; memoria medida tras el calentamiento y separando el scrollback | V8, V12 |
| C | El token IPC identifica el panel, pero no es una frontera de seguridad | §3.2 S2, §6.11 |
| D | Editor nativo mínimo en la Fase 3 (abrir, editar, guardar, pestañas, cambios sin guardar); tree-sitter y LSP después; estimaciones revisadas | §6.8, §8 |
| E | Lo multiplataforma bloquea la aprobación, no el comienzo de la investigación | §9.5, §10 |

## Anexo A. Estado del repositorio

| | Inicial (22-11-2026 12:49 CST) | Final |
|---|---|---|
| HEAD / rama | `1ddd356f33a8f451e305b7ab6c7b924716f90e91` / `atajos-sin-perfil` | igual (22-11-2026 13:01 CST) |
| `CHANGELOG.md` (M) | sha256 `14d9849551d5aa8f5bdeba4c509ea545834635c3c9eef6b3d0d52d8edb669d39` | idéntico |
| `docs/architecture.md` (M) | sha256 `02982932faa0eaf1a5cbc8951eab1714863f1323222f268e5872eeadcf1e1472` | idéntico |
| `scripts/vkterm-app-launcher.c` (M) | sha256 `29900cd4fc3d61f8addb5b7dd52f6819de49ac801e7eff5be41ecea47b356b96` | idéntico |
| `docs/auditorias/` | no existe | solo este archivo |
| Sesiones vivas | `vk-sqloyalti-app-3e236a`, `vk-sqlealtad-kpi-91834d` | las mismas, vivas |

Comprobaciones finales:
- `git status --porcelain` solo muestra los tres `M` de antes y `?? docs/auditorias/`.
- El `.wasm` compartido conserva su fecha (5-11-2026 11:14:24): no se recompiló.
- No se creó `scripts/__pycache__`.
- La compilación de los tests de Rust y el HOME aislado de Zellij quedaron en el scratchpad de la sesión, fuera del repositorio.
- Sin commit ni push.

## Anexo B. Fuentes externas verificadas (22-11-2026)

**Crates y versiones.** crates.io API (`https://crates.io/api/v1/crates/<nombre>`) para:
gpui, gpui-pre, gpui-component, gpui-ce, iced, egui, eframe, winit, wgpu, cosmic-text,
swash, glyphon, crossfont, alacritty_terminal, vte, libghostty-vt, termwiz,
wezterm-term (404), vt100, rio-backend, teletypewriter, portable-pty, pty-process,
conpty, ropey, tree-sitter, tree-sitter-highlight, lsp-types, async-lsp, tower-lsp,
lsp-server, helix-core, slint, iced_term, egui_term, notify, arboard, interprocess,
directories, unicode-width, gix, insta y proptest.

**Zed y GPUI**
- https://github.com/zed-industries/zed (`Cargo.toml`, `crates/gpui*/`, `crates/terminal*/Cargo.toml`, `crates/editor/Cargo.toml`)
- https://github.com/zed-industries/alacritty (fork, rev 4c129667)
- https://zed.dev/windows
- https://github.com/longbridge/gpui-kit

**Terminales y emuladores**
- https://github.com/alacritty/alacritty (issues #50 y #910)
- https://mitchellh.com/writing/libghostty-1-0
- https://lib.ghostty.org/vt/ y https://lib.ghostty.org/vt/installing.html
- https://ghostty.org/docs/install/release-notes/1-4-0
- https://github.com/Uzaaft/libghostty-rs
- https://github.com/wezterm/wezterm (issues #6783, #7025 y #8338)
- https://docs.rs/termwiz
- https://github.com/doy/vt100-rust
- https://github.com/raphamorim/rio

**Interfaz**
- https://github.com/iced-rs/iced/blob/master/CHANGELOG.md
- https://github.com/emilk/egui/blob/main/CHANGELOG.md
- https://docs.rs/winit/0.30.13/winit/event/enum.Ime.html
- issues de winit #4843, #4839, #4807, #4537 y #4802

**Editor y otros**
- https://github.com/helix-editor/helix
- https://github.com/lapce/lapce
- https://github.com/kemokempo/iced_term
- https://github.com/kemokempo/egui_term
- https://github.com/warpdotdev/warp (sección de licencias)

**Procesos y señales (V9)**
- POSIX, *General Terminal Interface*: https://pubs.opengroup.org/onlinepubs/9799919799/basedefs/V1_chap11.html (cierre del maestro de un pseudoterminal → SIGHUP al proceso de control)
- `PR_SET_PDEATHSIG`: https://man7.org/linux/man-pages/man2/pr_set_pdeathsig.2const.html
- `PR_SET_CHILD_SUBREAPER`: https://man7.org/linux/man-pages/man2/PR_SET_CHILD_SUBREAPER.2const.html
- cgroup v2 `cgroup.kill`: https://docs.kernel.org/admin-guide/cgroup-v2.html
- Job Objects: https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects
- `JOBOBJECT_BASIC_LIMIT_INFORMATION`: https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-jobobject_basic_limit_information
- kqueue `EVFILT_PROC`/`NOTE_EXIT`: `man kqueue` de macOS 27 (local)

## Anexo C. Acoplamientos exclusivos de macOS (lista completa)

**AppleScript, diccionario de Ghostty 1.3**
- `bin/vkterm-surface:39-43`: `osa`, sustitución de `@APP@`; el id de la app se valida en la línea 31.
- `claim` (60-80), `release` (83-87), `focus` (99-106), `detach` (112-116), `open` (124-147), `keep` (153-183), `reactivate` (185-197).
- `bin/vkterm-font:64-68` (`set_font_size`).

**Otras utilidades de macOS**
- `osascript -e 'clipboard info'`: `main.rs:1075`.
- `lsappinfo`: `bin/vkterm-surface:46`.
- `open -b --env`: `bin/vkterm-surface:139`.
- `open -R`: `vkterm.lua:276`, `main.rs:1200`.
- `pbcopy`: `main.rs:1188`.

**Señales y búsqueda de procesos**
- SIGUSR2 a Ghostty: `bin/vkterm-theme:80`.
- Búsqueda del Ghostty por `ps` y `tty`: `bin/vkterm-theme:46-60`.

**Empaquetado y firma**
- PlistBuddy: `bin/vkterm-app:50, 80-82, 132-145`; `scripts/build-ghostty.sh:56-57, 167-168`; `scripts/doctor.sh:70`.
- lsregister: `bin/vkterm-app:51, 164, 212`.
- `codesign` ad hoc + `xattr`: `bin/vkterm-app:152-160`; `scripts/build-dmg.sh:34`.
- `ditto`, `hdiutil`: `scripts/build-dmg.sh:39, 44-46`.
- `clang -framework CoreFoundation`: `bin/vkterm-app:148`.

**Compilación**
- Xcode, Metal, reescritura de `.tbd` del SDK, solo arm64: `scripts/build-ghostty.sh:66, 97-156`.
- `xcrun sourcekit-lsp`: `bin/vkterm-plugins:141-142`.

**Herramientas BSD y límites del sistema**
- `md5`: `bin/vkterm-workspace:87`, `bin/vkterm-state:39`.
- `stat -f`, `date -j`: `scripts/doctor.sh:105, 109`.
- Límite de 104 bytes de `sockaddr_un`: `bin/vkterm-workspace:96-98`.

**Rutas**
- `~/Library/Caches/org.Zellij-Contributors.Zellij`.
- `~/Library/Application Support/vkterm`.
- `/Applications/Ghostty.app` escrito a mano: `bin/vkterm-font:26`, `scripts/doctor.sh:41`, `scripts/build-ghostty.sh:56`.

**TCC (privacidad de macOS)**
- Automatización: AppleScript hacia vkTERM.
- Volúmenes extraíbles: el repositorio en `/Volumes/Apps`.
- Los dos se restablecen cada vez que cambia la firma ad hoc (`bin/vkterm-app:33-35`).
