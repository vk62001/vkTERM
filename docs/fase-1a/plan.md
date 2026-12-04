# vkTERM 2.0 — Fase 1A: plan y umbrales fijados antes de medir

Escrito el 22-11-2026, **antes de ejecutar ninguna medición**. Su sha256 y la hora
quedan en `results/registro.md` antes del primer resultado. Si un umbral cambia
después, el cambio se anota con su motivo y no se reescribe este archivo.

Origen: autorización de ChatGPT del 22-11-2026 (Fase 0 aprobada; Fase 1A solo como
experimentación aislada) y `vkTERM/docs/auditorias/vkterm-v2-auditoria.md` §9.3.

## Aislamiento

- Repositorio propio: `/Volumes/Apps/desarrollo/vkterm2`. No se toca vkTERM 0.6, su
  `.wasm`, Ghostty, Zellij, sus sesiones, ni los tres archivos modificados de su repositorio.
- Identidad propia: binarios `poc-gpui`, `poc-iced`, `vkterm-reaper`; `TERM_PROGRAM=vkterm-poc`.
- Estado propio: nada fuera de `target/`, `results/` y directorios temporales creados por cada prueba.
- Los paneles arrancan con un entorno limpio: sin `ZELLIJ*`, `VKTERM*`, `GHOSTTY*` ni `TERM_PROGRAM` heredados.
- Las pruebas automáticas **no leen ni escriben el portapapeles del sistema** (portapapeles en memoria).
  El portapapeles real solo se usa cuando la persona pulsa ⌘C/⌘V en la prueba física.
- Las pruebas de procesos solo envían señales a procesos que ellas mismas crearon
  (por pid, grupo o sesión propios). Nada de `pgrep`/`pkill` sobre todo el sistema.
- Las grabaciones de `claude` y `codex` usan un `HOME` temporal (autorizado por el usuario).

## Qué se construye

| Pieza | Contenido |
|---|---|
| `vkterm-core` | Autoridad única, sin E/S: dos paneles, foco, mapa de teclas con secuencias, `InputEvent → efectos` |
| `vkterm-term` | Trait `TerminalEngine`, tipos de tecla, **codificador propio** (legacy + Kitty), política de pegado, función de ancho |
| `vkterm-engine-alacritty` | Adaptador de alacritty_terminal 0.26 (usa el codificador propio) |
| `vkterm-engine-ghostty` | Adaptador FFI de libghostty-vt 1.0.1 (usa su codificador) |
| `vkterm-pty` | PTY propio: Unix con rustix (sesión nueva por panel); Windows con ConPTY + Job Object |
| `vkterm-reaper` | Vigilante mínimo (§6.5 de la auditoría) |
| `vkterm-session` | Panel = PTY + motor + hilo lector; conductor sin interfaz |
| `vkterm-bench` | Arnés común de los motores: conformidad, grabaciones, Unicode, rendimiento, memoria |
| `poc-iced`, `poc-gpui` | Dos interfaces mínimas con dos paneles, mismo núcleo, misma sesión, misma fuente |

Fuera de alcance: editor, explorador, pestañas, temas, IDE. (Requisito registrado para
el plan posterior: un editor nativo mínimo —abrir, editar, guardar, pestañas, cambios sin
guardar— antes de las funciones avanzadas.)

## Cómo se registra cada resultado

Cada celda de la matriz lleva **uno** de estos estados, por plataforma:

| Estado | Significado |
|---|---|
| `compilado` | `cargo check`/`build` sin errores. **No es compatibilidad** |
| `sin-interfaz` | Las pruebas sin ventana se **ejecutaron** en esa plataforma y pasaron |
| `gráfico-sint` | Prueba con ventana real y eventos **sintetizados** (inyectados en el núcleo) |
| `físico` | Validado con el teclado/ratón físico por una persona, con su anotación |
| `no-disp` | No ejecutado (sin equipo o sin permiso). **Nunca cuenta como aprobado** |

Plataformas: macOS 27 arm64 (este Mac), macOS x86_64, Windows 10, Windows 11, Linux Wayland,
Linux X11. Sin CI remota (decisión del usuario del 22-11-2026), así que fuera de este Mac
solo puede haber `compilado` o `no-disp`. **Ningún candidato se declara ganador** sin
resultados ejecutados en Windows y Linux.

## Umbrales del duelo de motores (alacritty_terminal frente a libghostty-vt)

Mismo arnés, mismas entradas, compilación `--release`, este Mac sin otras cargas propias.

| # | Medida | Método | Aprueba si |
|---|---|---|---|
| M1 | Conformidad del codificador de teclas | Vectores tomados del texto de la especificación Kitty (legacy, banderas 1, 2, 4, 8, 16, ⇧Enter, ⌃ con letras, F1-F12, flechas con modificadores) | **100 %** de los vectores normativos. Cada fallo se anota con su vector. Los fallos que se corrijan en el codificador propio se cuentan aparte (esfuerzo) |
| M1b | Diferencias entre codificadores | Barrido combinatorio de teclas × modificadores × banderas comparando los dos | Cada diferencia se clasifica (A mal, B mal, ambigua según la especificación). Ninguna sin clasificar |
| M2 | Reproducción de grabaciones | Salida grabada de vim, nvim, less, man, claude, codex + secuencias sintéticas | Rejillas iguales entre motores, o cada diferencia explicada y atribuida. Un error de dibujo confirmado cuenta en contra |
| M3 | Ancho Unicode | Lista fija de grafemas (ASCII, CJK, emoji con tono y ZWJ, VS16, combinantes, cajas, PUA de Nerd Font): avance del cursor del motor frente a la función de ancho común | Coincidencia en el 100 % o la discrepancia documentada con su efecto en la alineación |
| M4 | Compilación | macOS arm64 (build + tests), macOS x86_64, Windows, Linux (check) | Sin errores; para libghostty-vt se anota cómo se obtiene la biblioteca en cada SO |
| M5 | Rendimiento | MB/s procesando 3 corpus (ASCII 64 MiB, SGR denso 32 MiB, Unicode denso 32 MiB), mediana de 5 | ≥ 100 MB/s en ASCII en este Mac. El resto es comparativo |
| M6 | Memoria | RSS tras llenar 10 000 líneas de scrollback de 80 columnas, descontando la medida tras el calentamiento | ≤ 32 MiB por cada 10 000 líneas. Comparativo |

## Umbrales del duelo de interfaces (GPUI frente a iced)

Misma fuente (Menlo en macOS), mismo tamaño (14 px), misma rejilla, mismo motor (el
mismo en las dos), mismas cargas.

| # | Medida | Método | Aprueba si |
|---|---|---|---|
| U1 | **(Eliminatorio)** Teclado físico ISO | Lista física de la persona: los dos ⌥ (⌥2 = @, `# [ ] { } \| \ ~ €`), teclas muertas (´a→á, ¨u→ü, ^e→ê), ñ, ⌃C/⌃D/⌃Z, flechas, Inicio/Fin/RePág/AvPág, F1-F12, repetición 5 s; ningún atajo de la app llega al PTY; Kitty activado y desactivado; ⇧Enter en claude y codex | 100 % de los puntos. Un fallo sin solución documentada descarta el framework |
| U1s | Traducción de eventos | Registro de los `InputEvent` que entrega cada framework al núcleo y de los bytes enviados al PTY, durante la prueba física | Cada fila de U1 con su evento y sus bytes anotados |
| U2 | Texto y cursor | Grafemas de M3 dibujados: celda que ocupa cada uno frente al ancho del motor; cursor en la celda que dice el motor | Ninguna desalineación |
| U3 | Latencia de entrada a presentación | Con `yes` en el otro panel: 300 teclas sintéticas inyectadas en el núcleo hacia un `cat`, de la inyección al final del dibujo del fotograma que la muestra | **p95 ≤ 50 ms, p99 ≤ 100 ms** |
| U4 | Bloqueos | Duración del manejo de cada evento de entrada y de cada fotograma | Ningún manejo de evento > 100 ms; p95 del fotograma ≤ 16,7 ms con un panel en reposo y ≤ 33 ms con salida masiva |
| U5 | CPU en reposo | Dos shells en reposo, 60 s | ≤ 2 % de CPU media |
| U6 | Memoria estable | 10 min con salida masiva intermitente, muestras cada 10 s tras el calentamiento | Pendiente de la regresión lineal compatible con cero fuera del scrollback (la versión de 1 h queda para la 1B) |
| U7 | Madurez para el IDE | Inventario de widgets (árbol, pestañas, paleta, menús), versión publicada frente a git | Cualitativo, con fuentes |
| U8 | Accesibilidad básica | VoiceOver: ¿anuncia la ventana y los paneles? | Cualitativo, físico |

## Umbrales de PTY y procesos (por plataforma)

| # | Prueba | Aprueba si |
|---|---|---|
| P1 | Dos PTY | `tty` y pid distintos; lo escrito en uno no aparece en el otro |
| P2 | Redimensionado | Tras cada cambio, `stty size` en el hijo = tamaño pedido (20 tamaños) |
| P3 | Señales | ⌃C interrumpe `sleep` (< 1 s); ⌃Z lo suspende; ⌃D termina `cat` |
| P4 | EOF y salida | Al terminar el hijo, el lector ve el final en < 1 s y se recoge el código de salida |
| P5 | Salida masiva | 100 MiB por el PTY sin bloqueo; el eco del otro panel sigue respondiendo (p99 ≤ 100 ms) |
| P6 | Cierre de panel | Ningún proceso de la sesión vivo a los 3 s; uno con `trap '' HUP` muere por SIGKILL tras la espera |
| P7 | V9: `kill -9` de la app | A los 5 s ningún proceso con la SID de un panel (macOS/Linux) ni del Job (Windows). Los escapes a propósito (doble fork + `setsid`) se **enumeran**, no se esconden |
| P8 | Pegado | Corchetes **solo** con DECSET 2004 activo; sin él, sin ESC y con aviso para varias líneas o control; cambio de modo en caliente; un `ESC[201~` dentro del texto no cierra el pegado |

## Orden de trabajo

1. Este documento y su registro.
2. `vkterm-term` + los dos adaptadores + `vkterm-bench` (M1-M6).
3. `vkterm-pty` + `vkterm-reaper` + `vkterm-session` (P1-P8).
4. `vkterm-core`.
5. `poc-iced` y `poc-gpui` con modo de autoprueba (U2-U6) y registrador de eventos (U1s).
6. Comprobación de compilación cruzada; workflow de CI escrito (no ejecutado).
7. Informe `docs/fase-1a/informe.md`: matriz, registros, problemas con reproducción,
   licencias, recomendación provisional, cambios a V1-V12 y plan corregido.

La prueba física (U1, U8) la hace la persona con la lista de `docs/fase-1a/prueba-fisica.md`.
