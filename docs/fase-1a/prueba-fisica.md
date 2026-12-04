# Prueba física (U1, U2, U8; y U6 con las ventanas visibles) — la hace una persona con el teclado español ISO

Nada de esto se puede sintetizar ni se da por aprobado sin hacerlo. En cada fila se anota
✅ / ❌ y **lo que se vio** (columna «resultado observado»). El registro de eventos guarda,
para cada tecla, lo que entregó el framework, el evento que recibió el núcleo y los bytes
que salieron al PTY; la columna de resultado observado la rellena la persona.

## Preparación (sin tocar código)

Los binarios ya están compilados con los dos motores (Fase 1A-V, 23-11-2026). Para
recompilarlos: `cargo +1.99.0 build --release -p poc-iced -p poc-gpui -p vkterm-reaper
--features poc-iced/ghostty,poc-gpui/ghostty`.

**Desde la 1A-V, con `VKTERM_POC_ENGINE=ghostty` las teclas las codifica el codificador
propio** (con los modos de libghostty-vt), que es la combinación candidata. Hasta la ronda de
cierre las codificaba el de libghostty-vt.

```sh
cd /Volumes/Apps/desarrollo/vkterm2
# Motor recomendado provisionalmente (libghostty-vt). Sin VKTERM_POC_ENGINE: alacritty_terminal.
VKTERM_POC_ENGINE=ghostty VKTERM_POC_EVENTLOG=results/fisica-iced.jsonl target/release/poc-iced
VKTERM_POC_ENGINE=ghostty VKTERM_POC_EVENTLOG=results/fisica-gpui.jsonl target/release/poc-gpui
```

Si se lanza desde un panel de vkTERM, quitar antes las variables `ZELLIJ*` del entorno.

**Privacidad.** El registro solo recibe los eventos de la ventana del prototipo; de los
pegados guarda el tamaño y si llevan corchetes, nunca el contenido. Lo que se escribe en los
paneles sí queda registrado: no escribir contraseñas ni secretos durante la prueba. Los
archivos quedan en `results/` (local, sin commits).

### Qué guarda cada línea del registro (`results/fisica-*.jsonl`)

| Campo | Contenido |
|---|---|
| `ms` | Milisegundos desde que arrancó la sesión |
| `origen` | `plataforma` (teclado real), `sintetizado` o `interno` |
| `foco` | Panel con el foco antes del evento (0 = izquierdo) |
| `framework.tecla_fisica` | iced: la tecla física de winit (`Code(Digit2)`…). GPUI: `null`, **GPUI no la entrega**; va `codigo_inferido` a partir del nombre de la tecla |
| `framework.texto` / `key_char` | Texto que produjo el sistema |
| `framework.modificadores` | Modificadores tal como los dio el framework (también en las líneas `ModifiersChanged`, que no llegan al núcleo) |
| `evento` | El evento que recibió el núcleo (`Key(KeyEvent { code, mods, consumed, text, … })`, `Ime(…)`…) |
| `bytes_al_pty` | Bytes enviados al PTY (`ESC`, `^C`…); `(nada)` si ninguno |

Para leerlo como tabla:

```sh
python3 -I - results/fisica-iced.jsonl <<'EOF'
import json, sys
for line in open(sys.argv[1]):
    e = json.loads(line); f = e["framework"] or {}
    print(round(e["ms"]), f.get("tipo"), f.get("tecla_fisica") or f.get("codigo_inferido"),
          repr(f.get("texto", f.get("key_char"))), f.get("modificadores"), "|", e["evento"], "|", e["bytes_al_pty"])
EOF
```

## U1 — teclado físico (eliminatorio)

En un panel, `cat -v` muestra los bytes de cada tecla (⌃C sale de `cat`). Para las filas con
Kitty, este comando activa el protocolo 20 s y lo quita al terminar:
`printf '\e[>1u'; perl -e 'alarm 20; exec @ARGV' cat -v; printf '\e[<u'` (cambiar `1` por
`11` donde se indica).

| # | Prueba | iced ✅/❌ | iced: resultado observado | GPUI ✅/❌ | GPUI: resultado observado |
|---|---|---|---|---|---|
| 1 | ⌥2 = @ con el ⌥ izquierdo y con el derecho | | | | |
| 2 | `# [ ] { } \| \ ~ €` con los dos ⌥ | | | | |
| 3 | ´ + a → á, ¨ + u → ü, ^ + e → ê (teclas muertas), y ´ + espacio → ´ | | | | |
| 4 | ñ y Ñ | | | | |
| 5 | ⌃C interrumpe `sleep 100`; ⌃D cierra `cat`; ⌃Z suspende `sleep 100` | | | | |
| 6 | Flechas, Inicio, Fin, RePág, AvPág, F1-F12 en `cat -v` | | | | |
| 7 | Mantener «a» 5 s: ni pérdidas ni duplicados | | | | |
| 8 | ⌘1 / ⌘2 / clic cambian el foco; las teclas solo van al panel con el foco | | | | |
| 9 | ⌘C, ⌘V, ⌘K y ⌘X no escriben nada en el PTY | | | | |
| 10 | Arrastrar selecciona; ⌘C copia (incluidos 中文 y 👍🏽); ⌘V pega | | | | |
| 11 | Pegar 2 líneas en `cat -v`: aviso; en zsh: sin aviso (corchetes) | | | | |
| 12 | `vim` con `:set mouse=a`: el clic mueve el cursor a la celda correcta | | | | |
| 13 | `claude` y `codex`: ⇧Enter hace salto de línea; ⌃C y Esc funcionan | | | | |
| 14 | Redimensionar la ventana con `vim` y `htop` abiertos: sin restos | | | | |
| 15 | Emoji, CJK y acentos combinados en su sitio; el cursor detrás | | | | |
| 16 | Kitty **desactivado** (por defecto): filas 1-7 dan los bytes legacy (Esc → `^[`, ⌃C → `^C`, ⌥2 → `@`) | | | | |
| 17 | Kitty **activado** (`>1u`): Esc → `^[[27u`, ⌃C → `^[[99;5u` (sin interrumpir), ⌥2 → `@`, á → `á`; Enter, Tab y Retroceso como siempre | | | | |
| 18 | Kitty `>11u` (1+2+8): pulsar y soltar ⇧ izquierdo → `^[[57441;2u` y `^[[57441;1:3u`. Con los dos ⇧ pulsados, soltar uno → `^[[57441;2:3u`. **Anotar** qué modificadores da el framework en la línea de la tecla ⇧ (antes o después del evento) | | | | |
| 19 | Si hay teclado numérico: «.», «+», «5» en `cat -v` dan el carácter, con y sin ⇧ | | | | |
| 20 | Kitty `>24u` (8+16; cambiar `1` por `24` en el comando): ⌥2 → `^[[50;;64u`, ⌥3 → `^[[51;;35u`, ⌥e → `^[[101;;8364u` (el último número es el carácter: @, #, €). Con los dos ⌥. Enter y ⌃C también salen como escapes: se sale a los 20 s | | | | |

Si una fila falla, el registro dice en qué paso: el framework no dio la tecla física o el
texto, el núcleo recibió otro evento o el motor codificó otros bytes. Un fallo sin solución
técnica comprobable en la identificación de la tecla física descarta el framework.

Las filas 1, 2 y 20 también confirman qué tecla física da cada carácter con ⌥ en este
teclado: `m1-option` (`results/m1-option.json`) usa una correspondencia supuesta (p. ej. `{`
con la tecla ´ y `}` con la ç) que hay que comprobar en el registro.

## U2 — texto y cursor (visual)

La parte automática está en `results/u2-coherencia.json` (motor, plan de dibujo, cursor y
copia coinciden). Lo que solo se ve en pantalla es si cada glifo cabe en sus celdas.

1. En un panel: `cat tests/u2-grafemas.txt`. Cada línea lleva un grafema entre barras y la
   columna en que debe quedar la barra derecha según la regla: «sin» (2027 apagado, por
   defecto) o «con» (2027 encendido).
2. Repetir con 2027 encendido: `printf '\e[?2027h'; cat tests/u2-grafemas.txt`. Al terminar,
   `printf '\e[?2027l'`.
3. Seleccionar con el ratón las filas numeradas 11, 12 y 16 (👍🏽, familia, 😀︎), ⌘C, y pegar con ⌘V en
   el otro panel dentro de `cat -v`.
4. Con 2027 encendido y apagado, en zsh: escribir `echo 👨‍👩‍👧 😀︎ fin` sin pulsar Enter,
   moverse con ← y → por la línea y borrar con ⌫ un emoji. En vim: lo mismo en una línea con
   esos emoji (`vim -u NONE`).

| Paso | iced ✅/❌ | iced: resultado observado | GPUI ✅/❌ | GPUI: resultado observado |
|---|---|---|---|---|
| 1. Barras en la columna «sin»; glifos dentro de sus celdas, sin pisar la barra | | | | |
| 2. Barras en la columna «con» | | | | |
| 3. Lo pegado es lo copiado (anotar si falta algo) | | | | |
| 4a. zsh: el cursor y el borrado van al sitio correcto (2027 apagado / encendido) | | | | |
| 4b. vim: ídem | | | | |

Ya se sabe por `m3-tradicional` que con 2027 encendido una aplicación que suma anchos con
wcwidth descuadra el cursor en 5 de los 27 grafemas (tono de piel, ZWJ, VS16, keycap), y por
`u2-coherencia` que libghostty-vt quita al copiar algunos caracteres invisibles (VS15 de 😀︎ y
U+200B con 2027; VS16 del keycap sin 2027). El paso 4 dice cómo se ve eso en programas reales.

## U6 — memoria con las dos ventanas visibles

Desde Terminal.app, en dos pestañas a la vez:

```sh
cd /Volumes/Apps/desarrollo/vkterm2
python3 -I scripts/medir-u5-u6.py u6 iced 1av     # pestaña 1
python3 -I scripts/medir-u5-u6.py u6 gpui 1av     # pestaña 2
```

Durante el primer minuto (calentamiento), poner las dos ventanas lado a lado sin que se
tapen entre sí ni las tape otra ventana, y no tocarlas durante unos 11 minutos (no
minimizar, no cambiar de escritorio, que no se apague la pantalla). Cada una se cierra sola.
Resultado en `results/u6-iced-1av.json` y `results/u6-gpui-1av.json`: la prueba vale solo si
cada ráfaga de salida tuvo algún fotograma construido en 10 s (`"valida": true`). GPUI
registra además si macOS la presentaba; iced 0.14 no lo ofrece, así que **anotar aquí si la
ventana de iced estuvo visible todo el tiempo**: ______

## U8 — accesibilidad con VoiceOver

Cualitativo. No se declara aprobado sin comprobar lo que se expone de verdad.

1. Activar VoiceOver (⌘F5) y lanzar el prototipo (sin registro).
2. **Ventana:** ⌘⇥ hasta el prototipo. ¿VoiceOver anuncia la ventana con un nombre?
3. **Paneles:** VO + ⇧ + ↓ para entrar en la ventana y VO + → para recorrerla. ¿Expone cada
   panel como un elemento (con rol y nombre) o la ventana es un único bloque?
4. **Foco:** ⌘1 / ⌘2. ¿Se anuncia el cambio de panel?
5. **Texto:** escribir `echo hola` y VO + A (leer todo). ¿Lee el contenido del panel?
6. **Inspector de accesibilidad** (Xcode → Open Developer Tool → Accessibility Inspector):
   apuntar a cada panel y anotar el árbol (rol, etiqueta, valor) que se expone.
7. Desactivar VoiceOver (⌘F5).

| Paso | iced | GPUI |
|---|---|---|
| 2. Ventana anunciada | | |
| 3. Paneles expuestos (rol y nombre) | | |
| 4. Cambio de foco anunciado | | |
| 5. Texto del panel legible | | |
| 6. Árbol en el inspector | | |

Criterio para la 1B (propuesto, no un umbral de la 1A): ventana y paneles expuestos con
nombre, foco anunciado y texto del panel legible.
