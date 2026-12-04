# vkTERM 2.0 — Fase 1A: informe de los duelos (22-11-2026)

Repositorio aislado: `/Volumes/Apps/desarrollo/vkterm2`. Sin commits ni push. Los umbrales se
fijaron antes de medir (`docs/fase-1a/plan.md`, sha256 `cd49ff22…` a las 15:06:06, en
`results/registro.md`). Cada cifra de este informe sale de un archivo de `results/`.

**Veredicto corto:** las dos interfaces y los dos motores funcionan en macOS con eventos
sintetizados y superan todos los umbrales medibles aquí. **No se declara ganador**:
- falta la prueba física (U1, eliminatoria);
- no hay resultados ejecutados en Windows ni Linux.

Hay una recomendación provisional (§7).

**Cierre de la 1A** (ronda posterior a la revisión): **§11**, al final. Las secciones 1-10 se conservan sin cambios.

## 1. Qué se construyó

| Crate / app | Contenido | Pruebas |
|---|---|---|
| `vkterm-term` | Trait `TerminalEngine`, modelo de tecla, **codificador propio** legacy + Kitty, ratón, política de pegado, ancho, paleta, vectores | 11 |
| `vkterm-engine-alacritty` | alacritty_terminal 0.26.0 + codificador propio | 3 |
| `vkterm-engine-ghostty` | libghostty-vt 1.0.1 por FFI (bindgen sobre su cabecera), enlace estático | 3 |
| `vkterm-pty` | PTY propio: Unix (rustix, una sesión por panel) y Windows (ConPTY + Job Object, **solo compilado**) | 8 |
| `vkterm-reaper` | Vigilante mínimo (V9) + app simulada | 2 |
| `vkterm-core` | Autoridad única pura: foco, mapa con secuencias (⌘K F), ratón, selección, confirmación de pegado | 7 |
| `vkterm-session` | Paneles vivos (lector/escritor por PTY, `FairMutex`), pegado por DECSET 2004, registro de eventos, plan de dibujo común, autoprueba | 5 |
| `vkterm-bench` | Arnés común: M1, M1b, estado Kitty, ratón, M2 (grabador + reproducción), M3, M5, M6 | — |
| `poc-iced`, `poc-gpui` | Dos paneles, mismo núcleo, sesión, plan de dibujo, fuente (Menlo 14) y celda (×1,3) | autoprueba |

Total: 39 pruebas, todas en verde en macOS arm64 (`results/tests-macos.txt`).

## 2. Matriz por plataforma

Los estados posibles son los del plan.

| Pieza | macOS arm64 | macOS x86_64 | Windows | Linux |
|---|---|---|---|---|
| Núcleo, motor A, sesión, arnés | `sin-interfaz` | `compilado` | `compilado` | `compilado` |
| PTY propio | `sin-interfaz` (P1-P8) | `compilado` | `compilado` (ConPTY+Job) | `compilado` |
| Vigilante (V9) | `sin-interfaz` | `compilado` | n/a (Job Object) | `compilado` |
| Motor B libghostty-vt | `sin-interfaz` | `compilado` | `no-disp` (zip de Windows sin descargar) | `no-disp` (sin binario; requiere Zig 0.17) |
| poc-iced | `gráfico-sint` | `no-disp` | `no-disp` | `no-disp` |
| poc-gpui | `gráfico-sint` | `no-disp` | `no-disp` | `no-disp` |
| Teclado físico (U1) | **pendiente** | `no-disp` | `no-disp` | `no-disp` |

Rosetta no está instalado, así que no se pudo ejecutar x86_64. La CI está escrita
(`.github/workflows/ci.yml`) pero **no se ha ejecutado**.

## 3. Duelo de motores (M1-M6)

| # | Medida | alacritty_terminal 0.26 | libghostty-vt 1.0.1 | Umbral |
|---|---|---|---|---|
| M1 | Vectores normativos del codificador | **141/141** (propio) | 120/141 | 100 % |
| M1 | Estado Kitty (pila y pantallas) | 10/11 | **11/11** | — |
| M1 | Ratón (X10, SGR, 1000/1002/1003) | 11/11 | 11/11 | — |
| M1b | Barrido diferencial | 13 392 casos, 1 285 diferencias, clasificadas **por grupos** (no una a una) | | Ninguna sin clasificar → **no cumplido del todo** |
| M2 | vim, nvim, less, man, claude, codex | rejillas **idénticas** (texto, atributos, cursor) en todos los puntos | | 0 sin explicar ✅ |
| M2 | Secuencias sintéticas (15 secciones) | difieren solo en anchos de grafema (= M3) | | explicado ✅ |
| M3 | Ancho Unicode frente a la función común | 21/27; **no agrupa grafemas** (no hay 2027) | 20/27; con DECSET 2027 **26/27** | — |
| M4 | Compilación | Rust puro: los 4 targets | macOS (arm64 y x86_64); Windows con DLL o zip; Linux con Zig 0.17 | ver §2 |
| M5 | MB/s ASCII / SGR / Unicode (mediana de 5) | 268 / 379 / 322 | **2 628 / 579 / 780** | ≥ 100 ASCII ✅ ✅ |
| M6 | MiB por 10 000 líneas de 80 columnas | 20,0 | **6,6** | ≤ 32 ✅ ✅ |

Cómo leer M1:
- **El 141/141 del codificador propio no es una validación independiente:** los vectores y el codificador salen de mi lectura de la especificación.
- **Los 21 fallos de libghostty-vt** (todos reproducidos con `cargo run -p vkterm-engine-ghostty --example probe`):
  - **20 son decisiones de diseño suyas en el modo legacy**, iguales con cualquier valor de modifyOtherKeys:
    - ⌃i, ⌃m, ⌃[ y ⌃; salen como `CSI u`;
    - Enter, Tab y Esc con modificadores salen como `CSI 27;m;13~`.
  - Consecuencia práctica: ⌃[ deja de valer como Esc en programas que no entienden `CSI u`. ⌃C y ⌃A sí salen bien (`^C`, `^A`).
  - **1 es ambiguo en la especificación:** soltar «a» con las banderas 1+2.

Grupos de M1b, todos en teclas no textuales:
1. Tipo de evento «pulsar» explícito (`ESC[1;1:1A`) frente a implícito: equivalentes según la especificación.
2. Bit de las teclas modificadoras: convención sobre el estado que da la plataforma.
3. Teclado numérico con ⇧: el codificador propio usa escape y libghostty-vt envía texto. **Probable error del propio.**
4. Bloq Mayús.
5. Soltar teclas de texto con 1+2: el mismo caso ambiguo de M1.

## 4. PTY, procesos y pegado (P1-P8, macOS)

| # | Resultado |
|---|---|
| P1 | tty y pid distintos (`/dev/ttys017` y `/dev/ttys019`); sin cruces entre paneles; también a través de la sesión con los dos motores |
| P2 | 20 tamaños: `stty size` igual al pedido en todos |
| P3 | ⌃C → SIGINT en 7,6 ms; ⌃Z → `T` (con una shell con control de trabajos); ⌃D cierra `cat` |
| P4 | Fin del flujo visto < 1 ms tras la salida; código 7 recogido |
| P5 | 100 MiB por el PTY a 32 MB/s; eco del otro PTY p99 = 7,5 ms (resolución de la prueba ≈ 5 ms) ✅ |
| P6 | Cierre normal en 25 ms sin SIGKILL; con `trap '' HUP`, SIGKILL a los 3 procesos y cierre en 1,02 s ✅ |
| P7 / V9 | `kill -9` de la app simulada: **las 4 sesiones vacías a los 1,55 s**. El vigilante mató los que ignoraban SIGHUP y salió. El escape a propósito (doble fork + `setsid`) **sobrevivió, como se documentó**; la prueba lo enumera y lo mata ✅ |
| P8 | Corchetes solo con DECSET 2004 activo, también al cambiar en caliente; `ESC[201~` incrustado eliminado; varias líneas sin 2004 → confirmación y luego envío. Con los dos motores ✅ |

La selección copia «año 中文 👍🏽 fin» con los grafemas completos, en los dos motores.

## 5. Duelo de interfaces (macOS, eventos sintetizados)

300 sondas por escenario: tecla inyectada en el núcleo → `cat` → final del fotograma que
la muestra (`results/selftest/`). Las dos interfaces compiladas con Rust 1.99.0.

| Prueba | Latencia p50 / p95 / p99 (ms) | Sin respuesta | Fotograma p95 (ms) | Mayor manejo de evento (ms) | Geometría |
|---|---|---|---|---|---|
| iced + alacritty, reposo | 1,30 / 1,89 / 13,0 | 0 | 0,17 | 0,30 | ✅ |
| iced + alacritty, salida masiva | 0,49 / 0,53 / 0,56 | 0 | 0,08 | 0,01 | ✅ |
| iced + ghostty, reposo | 1,45 / 2,09 / 2,92 | 0 | 0,30 | 0,10 | ✅ |
| iced + ghostty, salida masiva | 0,51 / 0,55 / 1,11 | 0 | 0,11 | 0,01 | ✅ |
| gpui + alacritty, reposo | 4,28 / 5,99 / 6,10 | 0 | 0,50 | 0,05 | ✅ |
| gpui + alacritty, salida masiva | 3,01 / 5,73 / 6,73 | 0 | 0,20 | 0,02 | ✅ |
| gpui + ghostty, reposo | 4,61 / 6,18 / 6,28 | 0 | 0,64 | 0,06 | ✅ |
| gpui + ghostty, salida masiva | 3,02 / 5,77 / 6,51 | 0 | 0,22 | 0,06 | ✅ |

Umbrales: p95 ≤ 50 ms, p99 ≤ 100 ms y ningún manejo de evento > 100 ms → **todos cumplidos**.

**Advertencia de método: no se puede comparar iced con GPUI con estas cifras.**
- «Fin del dibujo» es el final de la construcción de la escena; la GPU pinta después y no se mide la llegada a pantalla.
- GPUI dibuja sincronizado con la pantalla (display link) y espera al siguiente refresco.
- iced, en esta medida, dibuja nada más llegar el mensaje.
- La 1B necesita medir la presentación real.

**No ejecutado:**
- U5 (CPU en reposo, 60 s);
- U6 (memoria, 10 min);
- U8 (accesibilidad);
- U1 (teclado físico): la lista está en `docs/fase-1a/prueba-fisica.md`, con el registro de eventos activable con `VKTERM_POC_EVENTLOG`.

**Coste de integración observado:**

| | iced 0.14.0 | GPUI (gpui-pre 0.3.13) |
|---|---|---|
| Publicación | Versión estable en crates.io | Instantánea semanal no oficial; el código de cada plataforma, en crates aparte (`gpui-pre-platform`, `-macos`…) |
| Toolchain | Rust estable 1.97 | **Rust ≥ 1.99** (`map_or_default` inestable en 1.97) |
| Compilación en este Mac | Sin trabas | Por defecto falla: falta el «Metal Toolchain» de Xcode 26. Se usa `runtime_shaders` (shaders compilados al arrancar) |
| Entrada de texto | winit 0.30: `KeyboardInput.text` sin composición e `Ime::Commit` con ella; verificado en el código, sin duplicados | `NSTextInputClient` propio: las teclas con carácter van primero a `on_key_down` y las composiciones al IME |
| Tecla física | Sí (`Physical::Code`) | **No**: se deduce del nombre (posiciones de EE. UU.); la tecla base de Kitty sale aproximada en distribuciones no EE. UU. |
| Widgets para el IDE | `pane_grid`, `scrollable`, `text_input`, `combo_box`… integrados | `gpui-component` 0.10 fija `gpui-pre =0.3.12` (≠ 0.3.13): desfase de versiones |
| Texto | cosmic-text (sin CoreText) | CoreText (nativo) y `force_width` para la rejilla |
| Errores propios durante la 1A | 0 | 1 (doble préstamo de la entidad en el aviso de activación de la ventana; corregido) |

## 6. Problemas encontrados (con reproducción)

| # | Problema | Dónde | Reproducción | Estado |
|---|---|---|---|---|
| 1 | Al salir de la pantalla alternativa, alacritty_terminal no restaura las banderas Kitty fijadas con `CSI = 5 u` (deja 1, esperado 5) | Motor A | `vkterm-bench kitty-state` | Confirmado; sin arreglar |
| 2 | Codificación legacy de libghostty-vt distinta de la tabla Kitty (⌃[ → `CSI 91;5u`) | Motor B | `examples/probe.rs` | Confirmado, es diseño suyo; habría que filtrarlo antes del codificador |
| 3 | Límite de scrollback de libghostty-vt por defecto: **10 000 bytes** (≈ 900 filas) | Motor B | M6 corrida 1 | Documentado por ellos; mi adaptador lo omitió. Corregido |
| 4 | `consumed_mods` sin documentar en la 1.0.1 | Motor B | M1 corrida 1 | Supuesto: el comportamiento de la app Ghostty |
| 5 | alacritty_terminal no agrupa grafemas: 👍🏽 ocupa 4 celdas y la familia ZWJ 6 | Motor A | `vkterm-bench unicode` | Confirmado |
| 6 | alacritty_terminal guarda `\t` en la celda del tabulador | Motor A | M2 corrida 1 | El adaptador lo dibuja como blanco |
| 7 | GPUI exige Rust ≥ 1.99 y el Metal Toolchain (o `runtime_shaders`) | Interfaz | `cargo build -p poc-gpui` con 1.97 | Confirmado |
| 8 | Arrastre colgado: un clic nuevo seguía la selección anterior | Núcleo (mío) | prueba `clic_enfoca…` | Corregido |
| 9 | ⌃Z no suspende a un líder de sesión huérfano | — | prueba P3 | Comportamiento POSIX correcto; prueba rediseñada |

## 7. Recomendación técnica provisional (no definitiva)

**Motor: libghostty-vt para el estado y la pantalla, con nuestro codificador de teclas como capa propia.**
- **A favor**, con los datos de §3: ≈ 10× en ASCII, 3× menos memoria, agrupación de grafemas (2027), pila Kitty correcta y codificadores de ratón y pegado.
- **En contra:** la biblioteca nativa (Zig 0.17 en Linux, sin binario) y su legacy propio.
- **El trait ya lo permite:** el codificador propio funciona con los `Modes` de cualquier motor.
- **Condición:** compilarla y ejecutar las pruebas en Linux y Windows. Si falla, la alternativa es alacritty_terminal, arreglando el problema 1 y asumiendo el 5.

**Interfaz: sin preferencia todavía.** Las dos pasan en macOS con eventos sintetizados. Decide U1 (físico) y, después, Windows y Linux.
- iced es hoy más barato de mantener: versión estable, Rust estable y tecla física.
- GPUI aporta texto nativo y un IME probado en Zed, pero sus requisitos de compilación son más exigentes.

**PTY: el propio.** Hace falta controlar la sesión o el Job desde la creación (V9), y eso las alternativas no lo exponen. Windows queda pendiente de ejecución.

## 8. Cambios propuestos a V1-V12

- **V3:** registro de eventos obligatorio (framework → `InputEvent` → bytes) y política propia para ⌃[, ⌃i y ⌃m en legacy.
- **V5:** unir líneas partidas al copiar: el trait debe exponer el ajuste de línea, que hoy falta.
- **V8:** medir hasta la presentación, no hasta la escena; separar las interfaces sincronizadas con la pantalla de las que no.
- **V10:** exigir DECSET 2027 o una política explícita de anchos de grafema.
- **V11:** sin CI remota ni equipos, no se puede cumplir; requiere una decisión.
- **Nuevo V13:** pila Kitty independiente por pantalla, con `CSI =`, `>`, `<` y `?` (prueba `kitty-state`).

## 9. Plan corregido

- **Cierre de la 1A**, estimación sin validar:
  - prueba física U1 y U8: 1-2 h de la persona;
  - U5 y U6: medio día;
  - libghostty-vt en Linux con Zig 0.17 y el zip de Windows;
  - una máquina virtual Windows 11 y una Linux (Wayland y X11) para U1 y P1-P8.
- **1B (2-3 semanas, antes 3-4):** núcleo, sesión, PTY y vigilante ya existen. Queda:
  - la combinación ganadora;
  - medir la presentación;
  - scrollback y búsqueda;
  - V1-V13 en los tres sistemas.
- **Primera versión funcional:** Fase 2 (terminal diario: pestañas, divisiones, temas y ajustes) en 6-8 semanas; después la Fase 3 con el editor nativo mínimo (abrir, editar, guardar, pestañas, cambios sin guardar), ya registrado como requisito.

## 10. Dependencias y licencias

- **Verificadas** (`results/licencias.txt`):
  - ninguna GPL-3.0-only, AGPL ni sin licencia;
  - 3 paquetes MPL-2.0, con copyleft por archivo, compatibles;
  - un paquete con «Apache-2.0 OR GPL-2.0-only», que se usa como Apache-2.0.
- **Directas:** alacritty_terminal (Apache-2.0), libghostty-vt (MIT), iced (MIT), gpui-pre (Apache-2.0), rustix (Apache/MIT), windows-sys (MIT/Apache), bindgen (BSD-3, solo al compilar).
- **libghostty-vt 1.0.1:** XCFramework descargado de `release.files.ghostty.org`, con SHA256SUMS y firma minisign verificados.
- **Código de terceros:** no se copió ninguno. El codificador sale de la especificación Kitty.

## 11. Cierre de la Fase 1A (22-11-2026, ronda pedida en la revisión)

Solo en este repositorio, sin commits, sin CI remota y sin tocar vkTERM 0.6 ni sus sesiones.
Las secciones 1-10 se conservan tal cual. Cada cifra nueva sale de un archivo de `results/`
y cada paso está en `results/registro.md`.

**Huellas.** `docs/fase-1a/plan.md` sigue en `cd49ff22…`: los umbrales no se tocaron. Los 3
archivos modificados de vkTERM 0.6 tienen el mismo sha256 al empezar y al terminar.

### 11.1 M1b: las 1 285 diferencias, una por una

**Método.** El clasificador es `vkterm-bench m1b-cierre` (`crates/vkterm-bench/src/m1b.rs`):
- cada diferencia va a la **primera regla** cuyo predicado cumple;
- cada regla cita el texto de la especificación Kitty y la referencia independiente
  (`kitty/key_encoding.c` y `keys.c`, commit `dd4ac51a`, GPL-3);
- la referencia está **leída, no ejecutada**: compilarla como oráculo lo impide la política de
  este entorno (no ejecutar código descargado) y no estaba aprobado;
- antes de corregir nada se comprobó que el barrido refactorizado da un JSON idéntico al de la 1A.

**Resultado** (`results/m1b-clasificacion.json`): la suma da **1 285 = 1 285** y ninguna
diferencia queda sin regla.

| Categoría | Diferencias | Reglas |
|---|---|---|
| Corregida (defecto propio demostrado) | 142 | C1 24 · C2 6 · C3 112 |
| Equivalente | 240 | E1 240 |
| Desviación de libghostty-vt (el propio sigue especificación y referencia) | 606 | G1 32 · G2 164 · G3 320 · G4 52 · G5 38 |
| Permitida por la especificación | 64 | L1 64 |
| Ambigua | 73 | A1 21 · A2 48 · A3 4 |
| Pendiente | 160 | P1 160 |
| **Total** | **1 285** | |

| Regla | Qué es | Veredicto |
|---|---|---|
| E1 | `CSI D` frente a `CSI 1;1:1D`: el mismo evento con los campos por defecto escritos (comprobado campo a campo) | Equivalentes |
| G1 | ⌃/⌃⌥ + tecla de texto en legacy (⌃[, ⌃i, ⌃;, ⌃,): libghostty-vt envía CSI u | La especificación y kitty dan 0x1b, 0x09, `;`, `,` |
| G2 | Enter/Tab/Esc con modificadores en legacy: libghostty-vt usa `CSI 27;m;c~` | La tabla C0 y kitty dan los bytes C0 |
| G3 | ⌘ + tecla en legacy: libghostty-vt ignora ⌘ | La especificación y kitty piden `CSI tecla;m u`. Impacto nulo en macOS (⌘ es de la app) |
| G4 | Teclado numérico con ⌃/⌥ en legacy: libghostty-vt quita los modificadores | La especificación y kitty: tecla equivalente con modificadores |
| G5 | Kitty con alternativas: libghostty-vt las añade a teclas KP_* | kitty no las pone en teclas funcionales. El 37 («%») lo pone nuestro adaptador |
| L1 | F13+ en legacy: `CSI 57376 u` (como kitty) frente a `CSI 25 ~` (xterm) | La especificación deja elegir |
| A1 | Soltar una tecla de texto con la bandera 2 y sin la 8 | La nota de la especificación dice «sin eventos»; kitty y libghostty-vt sí lo envían |
| A2 | ⌃⇧ + dígito o símbolo en legacy | Tres lecturas: la tabla de ejemplos (`CSI 51;6u`, el propio), kitty (`#`) y libghostty-vt (`CSI 35;5u`) |
| A3 | ⌥⇧ + tecla de carácter del teclado numérico en legacy | Tres lecturas (`ESC %` / `CSI 53;4u` / `5`) |
| P1 | Tecla modificadora con el bit de su modificador incoherente | Depende de si la plataforma da el estado antes o después del evento. Se decide con el registro de U1 (fila 18) |

**Correcciones al codificador propio** (`crates/vkterm-term/src/encode.rs`):
- cada una solo cuando la especificación **y** la referencia coinciden en contra del propio;
- los vectores originales no se tocaron;
- M1 sigue en **141/141** (`results/m1-keys.cierre.*`).

| # | Caso | Antes | Ahora |
|---|---|---|---|
| C1 | Espacio con ⌘ o con ⌃⌥⇧, en legacy | espacio o NUL | `CSI 32;m u` |
| C2 | ⇧ + tecla del teclado numérico que produce texto, Kitty sin la bandera 8 | `CSI 57404;2u` | el texto («5») |
| C3 | Pulsar Bloq Mayús o Bloq Num, Kitty sin la bandera 8 | `CSI 57358u` | nada (son modificadores para la especificación) |
| C4 | **Teclado numérico en legacy:** «.», «/», «-», «=», «*», «+» | **`CSI 57409u`… incluso sin modificadores** | el carácter (o su tecla equivalente con modificadores) |

C4 es el defecto de más impacto: el «.» y el «+» del teclado numérico no escribían nada útil
en ningún programa en modo legacy. No lo cubría ningún vector ni el barrido original, que
solo tenía KP5 y KP Enter. Lo encontró la investigación.

**Tras corregir:**
- 1 180 diferencias;
- las 13 nuevas salen de C1 y C2 y están clasificadas;
- libghostty-vt da **exactamente** las mismas salidas que en la 1A.

**Investigación pedida** (2 163 casos; salidas anteriores a las correcciones en
`results/m1b-ext-antes.json`):

| Grupo | Casos | Diferencias o cambios | Hallazgo |
|---|---|---|---|
| Teclado numérico con ⇧ y Bloq Num | 864 | 226 | C2 y C4 corregidos. libghostty-vt añade alternativas a KP_* (G5) y quita ⌃/⌥ en legacy (G4). ⌥⇧ y ⌃/⌥ con «*»/«+» quedan ambiguos (A3, A4) |
| Bloq Mayús / Bloq Num activos | 1 029 | 48 | Los bits de bloqueo solo se informan en teclas sin texto, igual en los dos. Soltar → A1. Shifted key con Bloq Mayús + ⇧ → L2 (la especificación lo permite) |
| Teclas Bloq Mayús / Bloq Num | 144 | 40 | C3 corregido |
| Modificadores consumidos (⌥2 = @, ⌥3 = #, ⌥e = €) | 126 | 66 | En legacy y con la bandera 1 los dos envían el carácter. **Con la bandera 8, libghostty-vt informa Alt; con 8+16 pierde el texto** (P3, 60). Hipótesis: nuestro adaptador lo configura con `OPTION_AS_ALT = TRUE` (por defecto, `FALSE`). Probarlo exige cambiar el adaptador: pendiente |
| Soltar | (en todos) | — | A1: 28 casos |

**Vectores críticos contra la referencia.** Son los 21 en los que falla libghostty-vt.
Leyendo el código de kitty, **18 coinciden** con nuestro vector. Los 3 que no:
- `legacy/texto/3/ctrl+shift` y `legacy/texto/;/ctrl+shift`: kitty aplica ⇧ antes que ⌃ y
  envía `#` y `:`, lo que contradice la tabla de ejemplos de su propia especificación (A2);
- `kitty3/a-soltar`: kitty envía el soltar, como libghostty-vt (A1).

Así que el 141/141 vale contra nuestra lectura; contra la referencia, 3 vectores quedan en
duda. **No se cambiaron**: se propone decidirlos en la 1B con aprobación.

### 11.2 M3: el grafema discrepante y el estado de DECSET 2027

**El grafema** (`results/m3-2027.*`):
- 😀︎ = U+1F600 U+FE0E (VS15), UTF-8 `f0 9f 98 80 ef b8 8e`;
- ancho esperado por nuestra función común: **1**;
- observado: **2** en los dos motores, con y sin 2027, y en `unicode-width` (str);
- efecto visual: el motor reserva 2 celdas y la función predice 1. En U2 marcaría una
  desalineación falsa. Los programas que suman `wcwidth` por punto de código (zsh, readline)
  también cuentan 2, así que no hay desalineación real.

**El error es de nuestra función, no de libghostty-vt.** Evidencia:
- Unicode 18.0 `emoji-variation-sequences.txt` no define `1F600 FE0E` (sí, por ejemplo,
  `1F44D FE0E`);
- la especificación del modo 2027 (terminal-unicode-core) dice que VS15 «will NOT change the
  underlying width».

Con la semántica correcta, libghostty-vt + 2027 da **27/27**. La función no se cambia en esta
ronda. Corrección propuesta: VS15 solo estrecha los caracteres cuya presentación por defecto
es de texto.

**Estado de 2027** (DECRQM `CSI ? 2027 $ p` y comportamiento real: avance con 👍🏽):

| Momento | libghostty-vt | alacritty_terminal |
|---|---|---|
| Inicialización | desactivado (Ps 2), no agrupa | no reconocido (Ps 0), no agrupa |
| `CSI ? 2027 h` | activado, agrupa | no reconocido |
| Entrar / salir de la pantalla alternativa | sigue activado (modo global) | — |
| RIS (`ESC c`) | desactivado ✅ (la especificación lo pide) | — |
| DECSTR (`CSI ! p`) | **sigue activado** ❌ (la especificación dice que lo desactiva) | — |
| XTSAVE → `l` → XTRESTORE | activado → desactivado → activado ✅ | — |
| Desactivar dentro de la alternativa y salir | desactivado ✅ | — |
| Restauración de sesión | no existe en el prototipo; un motor nuevo arranca desactivado: hay que reaplicar la configuración | — |

**Valor por defecto frente a valor actual** (`examples/mode2027.rs`, `results/m3-2027-defecto.txt`):
- con `GHOSTTY_TERMINAL_OPT_MODE_DEFAULT` el modo **sobrevive a RIS**;
- con la secuencia o con `OPT_MODE`, RIS lo apaga;
- DECSTR no lo toca en ninguna variante.

Consecuencia para vkTERM 2.0: activar 2027 con `MODE_DEFAULT` para que un `reset` no cambie
los anchos a mitad de sesión. Eso se aparta de la especificación del modo, que tras RIS deja
el comportamiento indefinido, y hay que decidirlo de forma explícita (V10).

### 11.3 U5 y U6 (macOS, el mismo método para las dos interfaces)

**Método** (`scripts/medir-u5-u6.py`): cada prototipo con libghostty-vt se mide desde fuera
con `ps`.
- **U5:** tiempo de CPU acumulado del proceso de la interfaz;
- **U6:** RSS cada 10 s y regresión lineal con IC del 95 %;
- al terminar se comprueba que no quede ningún proceso descendiente.

| Prueba | iced 0.14 | GPUI | Umbral |
|---|---|---|---|
| U5: CPU media en reposo (60 s, dos `$SHELL -l`) | 0,00 % (la CPU acumulada no se movió: < 0,017 %) | 0,00 % (ídem) | ≤ 2 % |
| U6: pendiente del RSS en MiB/min (IC del 95 %, 61 muestras) | −0,75 (−0,89 … −0,61) | −0,82 (−1,06 … −0,57) | compatible con cero |
| U6: RSS mínimo–máximo (MiB) | 90,5–99,1 | 52,8–67,6 | — |
| U6: fotogramas dibujados en 680 s | 8 103 (p95 0,55 ms) | **6** | — |
| U6: salida procesada en el panel B | 213,3 MB | 213,3 MB | — |
| Procesos descendientes vivos al cerrar (U5 y U6) | 0 | 0 | — |

Archivos: `results/u5-*.json`, `results/u6-*.json` y `results/u6-*-autoprueba.json`.

**U5: cumplido en las dos**, con dos salvedades:
- las ventanas estaban en segundo plano, y App Nap de macOS puede reducir el trabajo de una
  app que no está al frente;
- la resolución de `ps` es de 0,01 s.

**U6, por la letra: no cumplido en ninguna.** La pendiente no es compatible con cero, pero es
**negativa**: la memoria baja con el tiempo y no hay crecimiento ni fuga. Un criterio de dos
colas no separa una fuga de una liberación; es un problema de método (11.8).

**U6 de GPUI no es equivalente al de iced.**
- Dibujó 6 fotogramas en 11 minutos.
- Causa probable: su ventana no se veía. GPUI no dibuja una ventana tapada, y los prototipos
  se lanzan desde un proceso en segundo plano que macOS no trae al frente.
- El motor sí procesó la misma salida, pero la memoria del dibujo no se ejercitó.
- Hay que repetirlo con la ventana visible, en la sesión de la prueba física.

### 11.4 U1: herramienta lista, prueba sin hacer

El registrador (`VKTERM_POC_EVENTLOG`) escribe por cada evento:
- la tecla física;
- el texto;
- los modificadores **tal como los da el framework**;
- el evento que recibió el núcleo;
- los bytes que salieron al PTY;
- el panel con el foco.

Los cambios de modificadores que no llegan al núcleo van en su propia línea, que es lo que
decide P1. La columna «resultado observado» y las filas nuevas están en
`docs/fase-1a/prueba-fisica.md`:
- 16-17: Kitty desactivado y activado;
- 18: orden de los modificadores;
- 19: teclado numérico.

Detalles:
- **Privacidad:** de los pegados solo se guarda el tamaño y si llevan corchetes. El registro
  anterior guardaba el portapapeles entero en el evento `Paste`; corregido.
- **GPUI no entrega la tecla física:** el registro lo dice (`tecla_fisica: null`, más
  `codigo_inferido`).
- Los binarios están compilados.
- **No se ha simulado ni dado por aprobada.**

### 11.5 U8: procedimiento

VoiceOver y el Inspector de accesibilidad, paso a paso, con la tabla para anotar
(`docs/fase-1a/prueba-fisica.md`, sección U8). **No ejecutado.**

### 11.6 Windows y Linux

`docs/fase-1a/windows-linux.md` tiene las instrucciones de compilación, pruebas y
empaquetado. **No se ejecutó nada** y no se instaló nada. Hallazgos al prepararlo:
- la biblioteca estática de libghostty-vt **no enlaza con `link.exe` de MSVC** (su
  documentación). Nuestro `build.rs` la usa en Windows: hay que pasar a la DLL o al objetivo
  `-gnu`;
- en Linux hace falta Zig 0.17 exacto;
- el medidor de U5/U6 solo sirve en macOS.

### 11.7 Matriz de cumplimiento actualizada

Estados: **Cumplido** · **Parcial** · **Fallido** · **No ejecutado**.

Motores:

| Criterio | alacritty_terminal (+ codificador propio) | libghostty-vt 1.0.1 |
|---|---|---|
| M1 (100 % normativos) | Cumplido: 141/141; 3 vectores en duda ante la referencia | Fallido: 120/141 (20 legacy por diseño, 1 ambiguo) |
| M1b (ninguna diferencia sin clasificar) | Parcial: 1 285 clasificadas; 1 125 con veredicto y 160 pendientes de U1 (P1) | (el mismo barrido) |
| M2 | Cumplido | Cumplido |
| M3 | Parcial: 21/27, sin agrupar grafemas (documentado) | Cumplido con 2027: 27/27 con la semántica correcta |
| M4 | Parcial: macOS; Windows/Linux solo `cargo check` | Parcial: macOS; Windows bloqueado por MSVC + estática; Linux sin compilar |
| M5 | Cumplido (268 MB/s) | Cumplido (2 628 MB/s) |
| M6 | Cumplido (20,0 MiB) | Cumplido (6,6 MiB) |

Interfaces (macOS):

| Criterio | iced 0.14 | GPUI (gpui-pre 0.3.13) |
|---|---|---|
| U1 (eliminatorio) | No ejecutado (herramienta lista) | No ejecutado (herramienta lista) |
| U1s | No ejecutado | No ejecutado |
| U2 | No ejecutado | No ejecutado |
| U3 | Parcial: cumple hasta el final de la escena; la presentación no se midió | Parcial: ídem |
| U4 | Cumplido | Cumplido |
| U5 | Cumplido: 0,00 % (ventana en segundo plano) | Cumplido: 0,00 % (ídem) |
| U6 | Fallido por la letra: −0,75 MiB/min, no compatible con cero (baja; sin crecimiento) | Parcial: prueba no equivalente (6 fotogramas); −0,82 MiB/min |
| U7 | Cumplido (cualitativo, §5) | Cumplido (cualitativo, §5) |
| U8 | No ejecutado | No ejecutado |

PTY y procesos:

| Criterio | macOS | Windows | Linux |
|---|---|---|---|
| P1-P8 | Cumplido (§4) | No ejecutado | No ejecutado |

### 11.8 Problemas de método y criterios propuestos para la 1B

Los umbrales originales no se tocan; esto es para la fase siguiente.

| Criterio original | Problema | Propuesta para la 1B |
|---|---|---|
| U3 | Mide hasta construir la escena, no la presentación; iced y GPUI no son comparables | U3b: de la entrada a la presentación real (marca de tiempo de presentación de Metal/wgpu), p95 ≤ 50 ms, p99 ≤ 100 ms |
| U5 | Ventana en segundo plano: App Nap de macOS puede reducir el trabajo; la resolución de `ps` es de 0,01 s | U5b: además con la ventana visible y activa (comprobada por los fotogramas) y el cursor parpadeando; en Linux, leer `/proc` |
| U6 | El criterio de dos colas marca como fallo una memoria que baja; GPUI no dibujó (ventana no visible); el RSS incluye memoria compartida | U6b: una cola (límite superior del IC del 95 % ≤ +0,1 MiB/min), 1 h (ya prevista), ventana visible comprobada (fotogramas dibujados) y huella física (`footprint`) además del RSS |
| M3 | La función común trata VS15 como estrecho siempre | Corregirla (VS15 solo estrecha los de presentación de texto) y repetir M3 y U2 |
| M1 | Los vectores salen de la misma lectura que el codificador | Decidir los 3 vectores en duda; si se autoriza, ejecutar el codificador de kitty como oráculo |
| M1b | P1 depende del contrato de modificadores | Fijar el contrato del `KeyEvent` (estado tras el evento) y normalizar en cada adaptador de interfaz |

### 11.9 Riesgos que siguen abiertos

1. **U1 sin hacer** (eliminatorio). GPUI no entrega la tecla física; iced sí.
2. **Windows y Linux sin ejecutar.** Además, libghostty-vt exige la DLL con MSVC o el objetivo `-gnu`, y Zig 0.17 en Linux.
3. **Contrato de modificadores** (P1, 160 casos): hay que saber qué entrega cada framework al pulsar y soltar un modificador.
4. **⌥ consumido en libghostty-vt** con nuestra configuración (P3): con las banderas 8+16 se pierde el texto.
5. **Legacy de libghostty-vt distinto de la especificación** (606 diferencias suyas): obliga a mantener nuestro codificador de teclas como capa propia.
6. **DECSTR no desactiva 2027** en libghostty-vt (defecto menor, con reproducción). Lo que hace RIS es configurable con `MODE_DEFAULT`.
7. Nuestra función de ancho de referencia falla con VS15 (11.2).
8. La latencia hasta la presentación no se ha medido. U6 de GPUI hay que repetirlo con la ventana visible.
9. La referencia de kitty solo se ha leído, no ejecutado.
10. Si al final se elige alacritty_terminal: no restaura las banderas Kitty al salir de la pantalla alternativa (§6, problema 1) y no agrupa grafemas.

### 11.10 Recomendación provisional revisada (no definitiva, sin ganador)

**Motor: libghostty-vt para el estado y la pantalla, con 2027 activado por `MODE_DEFAULT`, y
nuestro codificador de teclas como capa propia.** Esta ronda lo refuerza:
- el codificador de teclas de libghostty-vt se aparta de la especificación y de kitty en 606
  diferencias de legacy y pierde texto con ⌥ consumido;
- el propio ya coincide con las dos fuentes en los 4 casos corregidos.

Condición: ejecutar en Windows (DLL con MSVC) y en Linux (Zig 0.17).

**Interfaz: sin decidir.**
- U5 y U6 no separan a las dos: 0,00 % de CPU en reposo y memoria que no crece. El U6 de GPUI hay que repetirlo con la ventana visible.
- iced sigue siendo el candidato de menor riesgo por la tecla física y Rust estable, que es
  también la preferencia provisional de la revisión.
- Decide U1 y después Windows y Linux.

**Plan.** Se acepta la prioridad de la revisión: validada la base, primero un entorno
funcional (paneles, shell, Claude, Codex y editor mínimo) antes que temas y personalización.
La 1B no está autorizada; esto es solo una propuesta de orden.

## 12. Fase 1A-V: validación funcional final (23-11-2026)

Solo macOS y este repositorio, sin commits, sin push y sin CI remota. vkTERM 0.6, sus
sesiones y sus archivos modificados no se tocaron. Las secciones 1-11 se conservan; los
resultados anteriores también (los nuevos llevan `.1av` o `-1av` en el nombre). Plan aprobado
por el usuario y por la revisión «con cuatro ajustes». Cada paso está en `results/registro.md`.

### 12.1 El codificador que llegaba al PTY no era el candidato

Con `VKTERM_POC_ENGINE=ghostty`, la sesión codificaba las teclas con el codificador de
libghostty-vt (`Engine::encode_key` del adaptador). La prueba física habría medido un
codificador que no se va a usar.

**Cambio:** `encode_key` usa ahora el codificador propio con los modos que da libghostty-vt. El
de libghostty-vt queda solo para el arnés diferencial (`encode_key_with`), con
`set_option_as_alt` para la comparación. M1 repetido sale idéntico al del cierre: 141/141 el
propio y 120/141 libghostty-vt.

### 12.2 ⌥ de macOS: OPTION_AS_ALT = TRUE frente a FALSE (`results/m1-option.*`)

**Casos:**
- ⌥ consumido por el sistema para escribir `@ # [ ] { } \ | ~ €` (10 teclas);
- ⌥ sin consumir con ←, →, ⌫, b y f;
- banderas 0, 1, 8, 16, 24 y 31.

La tecla física que da cada carácter con ⌥ es una suposición del español ISO y la confirma el
registro de U1.

| Codificador | Texto con 0 y 1 | Texto con 24 y 31 (texto asociado) | ⌥ sin consumir llega como Alt | Alt informado con ⌥ consumido (8, 24, 31) |
|---|---|---|---|---|
| Propio (el que va al PTY) | 20/20 | 20/20 | 30/30 | No |
| libghostty-vt, TRUE (el valor que usaba la sesión) | 20/20 | **0/20** | 30/30 | Sí |
| libghostty-vt, FALSE | 20/20 | 20/20 | **28/30**: ⌥b y ⌥f en legacy salen `b` y `f`, sin ESC | Sí |

Con la bandera 16 sin la 8, los tres dan el texto, pero la especificación no define esa
combinación. Con la 8 sin la 16, la especificación no envía el texto.

**Conclusiones:**
- La hipótesis de la revisión era correcta: la pérdida venía de TRUE.
- FALSE no sirve como arreglo, porque estropea ⌥ sin consumir. La opción es fija por
  codificador y no puede seguir el «consumido» de cada evento. El adaptador sigue en TRUE solo
  para el arnés, y se documenta.
- La corrección real es 12.1. Hay una prueba de regresión, `opcion_consumida_llega_al_pty`
  (`crates/vkterm-engine-ghostty`): con Kitty `>24u`, ⌥2 = @ sale por `encode_key` como
  `ESC[50;;64u`, y el camino anterior (libghostty-vt con TRUE) daba `ESC[50;3u`, sin el 64 = @.
- Los 160 casos P1 siguen pendientes de U1.

### 12.3 Modos del terminal que usa el codificador propio

| Modo | Qué cambia | Codificador propio | libghostty-vt |
|---|---|---|---|
| DECCKM (1) | Flechas, Inicio y Fin con SS3 | **Sí** | Lo guarda y lo usa |
| DECKPAM (66) | Teclado numérico en modo aplicación | **Recibido, no usado:** en legacy el teclado numérico sale como su tecla equivalente (especificación Kitty). Sin implementar las secuencias `ESC O p…` | Lo usa |
| Banderas Kitty (por pantalla) | Protocolo Kitty | **Sí**, las 5 banderas; la pila por pantalla la lleva el motor | Lo usa |
| modifyOtherKeys (xterm `CSI > 4 ; 2 m`) | Combinaciones sin bytes legacy como `CSI 27;m;c~` | **Sin implementar:** esas combinaciones salen como `CSI c;m u` (legacy de la especificación Kitty) | Lo guarda (estado 2) |
| Backarrow (DECBKM, 67) | ⌫ como 0x08 | **Sin implementar:** ⌫ siempre 0x7f (⌃⌫ 0x08) | Opción del codificador |
| ALT_ESC_PREFIX (1036) | ⌥/Alt antepone ESC | **Siempre activo** (no es un modo: Alt sin consumir siempre lleva ESC en legacy) | Opción; el adaptador la fija a sí |
| NumLock (1035, ignorar el teclado numérico con Bloq Num) | Teclado numérico con Bloq Num | **Sin efecto:** el legacy propio no usa el modo aplicación; el bit de Bloq Num se quita en legacy y se informa en Kitty | Opción |

Los no implementados no constaban en ningún documento: quedan aquí como límites conocidos y
no se cambian en esta fase.

### 12.4 Unicode

**VS15 corregido** en la función común: ya no fuerza 1 y conserva el ancho de la base.
- Dos comprobaciones nuevas: 😀︎ = 2 y ❤︎ = 1.
- M3 repetido: **libghostty-vt con 2027, 27/27**; alacritty 22/27; libghostty-vt sin 2027 21/27.
- `m3-2027` repetido, idéntico al del cierre: RIS desactiva 2027, DECSTR no, y XTSAVE/XTRESTORE funcionan.

**U2 automático** (`u2-coherencia`): para cada grafema, `x<grafema>y` en cada motor.

| | alacritty (sin soporte de 2027) | libghostty-vt sin 2027 | libghostty-vt con 2027 |
|---|---|---|---|
| Celdas del motor = celdas del plan de dibujo = avance del cursor | 27/27 | 27/27 | 27/27 |
| La copia devuelve el texto exacto | 27/27 | 26/27 (quita el VS16 del keycap) | 25/27 (quita el VS15 de 😀︎ y U+200B) |
| Función común = celdas del motor | 22/27 | 21/27 | 27/27 |

- La pérdida en la copia es de libghostty-vt: el adaptador copia tal cual lo que devuelve
  `GRAPHEMES_UTF8`. Son caracteres invisibles, pero pegar no devuelve exactamente lo copiado.
- Sin 2027, un grafema compuesto ocupa varias celdas (👍🏽 = 4) y aun así motor, dibujo,
  cursor y copia coinciden.

**MODE_DEFAULT frente a anchos tradicionales** (`m3-tradicional`): una aplicación que suma
wcwidth(3) de macOS carácter a carácter cree el cursor en otra columna en estos casos:

| Motor | Grafemas con desfase |
|---|---|
| libghostty-vt con 2027 | **5/27:** tono de piel (−2), familia ZWJ (−4), bandera arcoíris (−1), ❤️ con VS16 (+1), keycap (+1) |
| libghostty-vt sin 2027 | 1/27: 🇲🇽 (+2) |
| alacritty | 0/27 |

- Activar 2027 por defecto descuadraría el cursor de readline, zsh o vim en esos grafemas,
  salvo que la aplicación negocie el modo.
- **2027 no se activa por defecto.** La política queda abierta hasta ver U2 físico (paso 4 de
  `prueba-fisica.md`).

### 12.5 U6 con las dos ventanas visibles

Ejecutado el 3-12-2026, 14:54–15:06. Las dos medidas a la vez, lanzadas desde la sesión de
Claude (Terminal.app), sin tocar las ventanas.

| | iced 0.14 | GPUI (gpui-pre 0.3.13) |
|---|---|---|
| **Válida** (cada ráfaga con fotograma en 10 s) | **Sí**: 133/133 ráfagas (2 al final sin evaluar) | **Sí**: 133/133 (ídem) |
| Fotogramas construidos en 680 s | 40 494; ningún segundo sin fotograma | 486; como mucho 5 s seguidos sin fotograma (dibuja a demanda) |
| Visibilidad | Sin API. Al arrancar, en pantalla en el monitor DELL P2314H (lista de ventanas de macOS); el usuario no la ha confirmado después | Visible según macOS todo el tiempo salvo los primeros 0,1 s |
| Pendiente del RSS de la app, MiB/min (IC del 95 %, 61 muestras) | −0,82 (−1,12 … −0,53) | −0,74 (−0,99 … −0,49) |
| Pendiente de app + descendientes | −0,85 (−1,16 … −0,55) | −0,77 (−1,03 … −0,51) |
| RSS mínimo–máximo (MiB) | 90,2–104,9 | 77,6–95,1 |
| Salida procesada en el panel B | 213,3 MB | 213,3 MB |
| Descendientes vivos al cerrar | 0 | 0 |

**Por la letra del umbral: no cumplido en ninguna**, igual que en el cierre (§11.3). La
pendiente no es compatible con cero, pero es **negativa**: la memoria baja y no crece. El
umbral no se cambia; la propuesta U6b (§11.8) sigue pendiente de decisión.

**Ahora sí es equivalente para GPUI:** dibujó en todas las ráfagas (en el cierre, 6
fotogramas en total).

Archivos: `results/u6-{iced,gpui}-1av.json`, `-autoprueba.json` y `.log`.

- **Qué guarda ahora la autoprueba:** fotogramas construidos y bytes del panel B por segundo.
  GPUI añade los avisos de visibilidad de macOS (estado de oclusión de la ventana).
- **iced 0.14:** no transmite la oclusión (winit la detecta, iced no la pasa). La persona anota
  si su ventana estuvo visible.
- **Validez:** cada ráfaga de salida tiene que tener algún fotograma construido en 10 s.
  Si no, la prueba es **inválida**, no aprobada.
- **Fotogramas:** son construidos, no presentados. La presentación no se mide y U3 sigue parcial.

### 12.6 Pruebas físicas

U1 (filas 1-20), U2 visual y U8 están preparados en `docs/fase-1a/prueba-fisica.md` para que
los haga el usuario con el teclado español ISO, desde Terminal.app y con texto de prueba.
**Sin ejecutar.** No se sintetizan ni se dan por aprobados.

### 12.7 Matriz por prueba (macOS)

| Prueba | iced 0.14 | GPUI (gpui-pre 0.3.13) |
|---|---|---|
| U1 teclado físico (eliminatorio) | No ejecutado | No ejecutado |
| U1s registro de eventos | No ejecutado (registrador listo) | No ejecutado (registrador listo; sin tecla física) |
| U2 automático (alineación) | Cumplido: 27/27 (plan de dibujo común) | Cumplido: 27/27 (ídem) |
| U2 visual | No ejecutado | No ejecutado |
| U3 latencia hasta la presentación | Parcial (sin medir la presentación) | Parcial (ídem) |
| U4 bloqueos | Cumplido (§5) | Cumplido (§5) |
| U5 CPU en reposo | Cumplido (§11.3, ventana en segundo plano) | Cumplido (ídem) |
| U6 memoria, ventanas visibles | Válida; fallido por la letra: −0,82 MiB/min (baja; sin crecimiento). Visibilidad sin confirmar por el usuario | Válida; fallido por la letra: −0,74 MiB/min (ídem). Visible según macOS |
| U8 VoiceOver | No ejecutado | No ejecutado |

| Prueba del núcleo y del motor | Estado |
|---|---|
| M1 vectores del codificador propio | Cumplido: 141/141, idéntico al cierre |
| M1b diferencias clasificadas | Cumplido como clasificación (§11.1); 160 P1 pendientes de U1 |
| ⌥ consumido llega al PTY (codificador propio, 10 caracteres × 6 banderas) | Cumplido: texto en todos los casos que lo definen; ⌥ sin consumir como Alt 30/30 |
| ⌥ con libghostty-vt TRUE / FALSE | Documentado: TRUE pierde el texto con 24 y 31; FALSE rompe ⌥ sin consumir |
| M3 libghostty-vt + 2027 con la función corregida | Cumplido: 27/27 |
| Estado de 2027 (RIS, DECSTR, XTSAVE) | Conservado: DECSTR sigue sin desactivarlo (defecto de libghostty-vt) |
| Copia exacta de grafemas | Parcial: 25/27 con 2027, 26/27 sin 2027 (caracteres invisibles) |
| 2027 por defecto frente a anchos tradicionales | Documentado: 5/27 desfases; no se adopta |
| Pruebas automáticas | Cumplido: 45/45 (`results/tests-macos.1av.txt`) |

### 12.8 Defectos corregidos y regresiones nuevas

| Defecto | Corrección | Prueba |
|---|---|---|
| La sesión con libghostty-vt enviaba las teclas con el codificador de libghostty-vt (TRUE): ⌥2 = @ con Kitty 8+16 perdía el «@» | `encode_key` → codificador propio | `opcion_consumida_llega_al_pty` (nueva) |
| Función común: VS15 forzaba ancho 1 (😀︎ = 1) | VS15 conserva el ancho de la base | `anchos_basicos` (2 comprobaciones nuevas) |

No hay regresiones nuevas en las pruebas existentes: 45/45 y M1 idéntico.

### 12.9 Riesgos que quedan

1. **U1 sin hacer** (eliminatorio): es lo que decide si se escribe bien en español ISO, con
   ⌥, teclas muertas y Kitty.
2. **Alt con ⌥ consumido en Kitty 8+:** el codificador propio no lo informa y libghostty-vt
   sí. Ninguna fuente lo resuelve sin la prueba física (P1/P3).
3. **Modos sin implementar en el codificador propio:** modifyOtherKeys, DECBKM, DECKPAM y 1035.
   Los programas que los pidan reciben el comportamiento por defecto.
4. **libghostty-vt descarta caracteres invisibles al copiar** (VS15 no definido, U+200B,
   VS16 del keycap sin 2027).
5. **2027:** por defecto descuadra a las aplicaciones de anchos tradicionales; sin él, 🇲🇽 se
   descuadra en libghostty-vt. Falta la política. DECSTR no lo desactiva.
6. **U8 sin hacer.** U6 visible ya hecho (§12.5): válido, sin crecimiento, fallido por la
   letra del criterio de dos colas; la visibilidad de iced no se puede registrar.
7. Windows y Linux sin ejecutar (§11.6).

### 12.10 Recomendación (solo macOS, provisional)

Se mantiene la combinación de la revisión: **iced 0.14 + libghostty-vt 1.0.1 + codificador
de teclas propio + PTY propio**. Los otros adaptadores se conservan.

Esta ronda confirma que el codificador tiene que ser el propio: con el de libghostty-vt
ninguna de sus dos configuraciones de ⌥ sirve a la vez para escribir con ⌥ y para usarlo
como Alt.

**El duelo de interfaces no se cierra** hasta que U1 y U2 estén validados físicamente. No hay
recomendación multiplataforma.
