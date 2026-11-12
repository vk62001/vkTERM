# Prompt para ChatGPT: revisión de «vkTERM nativo en Swift»

**Fecha:** 11-11-2026 · **Estado:** propuesta, pendiente de revisión ·
**Versión de vkTERM:** 0.6.0

Copia todo lo que hay debajo de la línea y pégalo en ChatGPT.

---

Eres el revisor de arquitectura de **vkTERM**. Trabajamos así: Claude (Claude
Code) implementa una fase cada vez, tú revisas lo entregado y defines la
siguiente fase. No se avanza a otra fase sin tu revisión.

Esta vez no revisas una entrega, sino una **propuesta de cambio de
arquitectura**: rehacer vkTERM como app nativa de macOS en Swift. Necesito que
la critiques y que, si la apruebas, escribas el prompt de la Fase 0 para
Claude.

## 1. Qué es vkTERM hoy (0.6.0)

Repositorio público (GPL): https://github.com/vk62001/vkTERM. Los documentos
que más ayudan: `docs/architecture.md`, `docs/estudio-reescritura-rust.md`,
`docs/keybindings.md` y `CHANGELOG.md`.

Es un **terminal de uso diario que convierte una pestaña en un IDE como VS
Code**, para trabajar con Claude Code y Codex. Es un solo usuario, en un Mac
con Apple Silicon y **teclado español ISO**.

Piezas actuales:

```
vkTERM.app  copia local de Ghostty 1.3.1 (parcheado), con su propio perfil
 └─ zsh del usuario                                   MODO TERMINAL
     └─ `vkterm .` o ⌘B / ⌘J / ⌘P / ⌘⇧P en el prompt   (AppleScript activa la tabla de atajos «vkterm»)
         └─ Zellij 0.45.1 (parcheado)                 MODO IDE
             ├─ Explorador   plugin propio en Rust → WebAssembly (árbol, git, paleta, menús…)
             ├─ Editor       Micro 2.0.15 + LSP (mlsp)
             ├─ Shell        $SHELL
             ├─ Claude Code y Codex
             └─ Barra de estado (el mismo plugin)
```

Tamaño: unas 19.000 líneas propias, de ellas unas 5.000 de pruebas. El plugin
tiene unas 9.000 líneas; unas 4.000 son lógica pura con unos 90 tests (árbol,
git, búsqueda difusa, menús, quick picks, memoria por carpeta, cierre,
comandos, disposición y temas). Hay 70 atajos ⌘ en el modo IDE y 24 temas
generados desde los de VS Code.

Decisiones del usuario que una versión nueva **no puede romper**:

- **Comportarse como VS Code**:
  - el explorador a la izquierda (⌘B), el editor con pestañas en el centro, el Shell abajo (⌘J) y los agentes a la derecha (⌥⌘B);
  - ⌘1–⌘5 enfocan los paneles;
  - cerrar un panel lo oculta y su proceso sigue vivo;
  - los paneles sin foco se ven atenuados.
- **Teclado español ISO**:
  - los dos ⌥ escriben caracteres (⌥2 = `@`, `#`, `[ ]`, `{ }`, `|`, `\`), y los acentos se escriben con tecla muerta;
  - toda acción de vkTERM va por ⌘, nunca por ⌥.
- **Terminal diario**:
  - pestañas y divisiones nativas;
  - `vkterm .` convierte la pestaña en IDE, y ⌘K F cierra la carpeta y devuelve el shell intacto;
  - «Traer el IDE aquí» mueve un IDE abierto a otra pestaña sin matar a los agentes.
- **Memoria por carpeta**, como VS Code: pestañas del editor, zonas visibles, foco y carpetas desplegadas. No se recuerdan las conversaciones de los agentes.
- **⌘K ⌘S** (ventana de atajos), **⌘K ⌘T** (temas), **⌘P** y **⌘⇧P** (paleta), **⌘O** (recientes), **⌃⇧G** (Control de código fuente, con aviso de conflictos antes de fusionar) y **⌘⇧F** (buscar en el proyecto).
- **⌘V con una imagen** la adjunta en Claude Code y Codex.

## 2. Por qué cambiar

Casi todos los errores de las últimas semanas están en las **juntas entre
programas** (Ghostty, Zellij, el plugin y Micro), no dentro de ninguno:

| Problema | Dónde estaba | Cómo quedó |
|---|---|---|
| El clic derecho no llegaba al explorador | Zellij no pasa el clic derecho a los plugins | Parche propio a Zellij |
| Los atajos ⌘ morían al recargar Ghostty | Ghostty vacía las tablas de atajos | Un vigilante las reactiva cada 2 s |
| Indicador flotante «⌨ vkterm» encima del IDE | Ghostty no permite ocultarlo | Parche propio a Ghostty (compilarlo exige Zig y trucos para Xcode 26) |
| Ventanas que se quedan pidiendo «Allow?» | Se vació `~/Library/Caches` y Zellij olvidó los permisos del plugin | Script que los repone |
| El servidor de Zellij moría al arrancar (5 de 19 veces) | `unwrap()` en Zellij | Segundo parche a Zellij |
| `list-sessions` a veces tarda más de 5 s | Zellij | **Sin arreglar** |
| ssh: `clear`, nano y htop fallaban | Los paneles heredaban `TERM=xterm-ghostty` | `TERM` fijado en Zellij |
| Las pruebas con teclas sintetizadas no son fiables | macOS y Ghostty | Pruebas por AppleScript; la validación física queda pendiente |
| **11-11-2026, Mac nuevo:** en el IDE no funcionaba ningún atajo ⌘ (copiar, pegar, ir al Shell, abrir archivos), y ⌃L o `nano` acababan escritos en el editor | vkTERM.app arrancó antes de que macOS montara el disco externo con su perfil, así que Ghostty se quedó sin la tabla de atajos. AppleScript devolvía `false` y nadie lo comprobaba. Las pruebas no lo veían porque siempre arrancan una app nueva | `vkterm .` detecta que falta la tabla, recarga y avisa (sin publicar) |
| **11-11-2026, Mac nuevo:** se perdió el Ghostty parcheado | `~/Library/Caches` no se migra; recompilarlo exige Zig, que no está instalado | La app instalada aún lleva el binario parcheado |
| El explorador probablemente deja de refrescarse solo en proyectos grandes | Zellij vigila el proyecto con kqueue (un descriptor por archivo) y el límite de macOS es 256; un `node_modules` tiene unas 20.000 entradas | **Sin arreglar** |

La conclusión del estudio del 5-11-2026 (`docs/estudio-reescritura-rust.md`)
fue que lo que elimina estos errores no es un lenguaje, sino que **un solo
proceso sea dueño del teclado, del ratón y de los paneles**.

## 3. Alternativas descartadas

| Opción | Por qué no |
|---|---|
| Reescribir en Rust (GPUI + alacritty_terminal) | De 4 a 6 meses con Micro. Fuentes, IME, menús y accesibilidad pasan a ser nuestros, y es el riesgo mayor |
| Awal Terminal (Swift + Rust, MIT) como base | Con ⌥ envía `ESC` + carácter (rompe ⌥2 = `@`), no implementa `NSTextInputClient`, el autor no hace commits desde el 28-03-2026 y no es un IDE |
| iTerm2 como base en vez de Ghostty | Más barato: `OSC 1337 SetProfile` por pestaña sustituiría las tablas de atajos, el vigilante y el parche. Pero Zellij y el plugin siguen, con sus juntas |
| Zed | Ya trae editor, LSP y git, pero no es un terminal diario que se convierte en IDE, y mantener un fork es caro |
| Seguir parcheando | Cada cambio externo (caché, versión de macOS o de Zellij) rompe una junta distinta |

## 4. La propuesta: app nativa en Swift / AppKit

Una **vkTERM.app propia** escrita en Swift con AppKit. Ventanas, pestañas,
paneles, menús y atajos son nativos, y todo lo controla un solo proceso.

| Pieza | Propuesta | Alternativa |
|---|---|---|
| Terminal de cada panel | **SwiftTerm** (Miguel de Icaza, MIT): Swift puro, renderizado Metal opcional, imágenes Kitty; compila con Xcode, sin Zig | **libghostty** (el motor de Ghostty): más fidelidad, pero su API de embebido no es estable y exige Zig o un binario precompilado de terceros (`libghostty-spm`) |
| Editor | **Micro dentro de un panel de terminal**, con su configuración, LSP (mlsp) y temas de hoy | Editor nativo, más adelante y solo si hace falta (plegado, minimapa, Problemas…) |
| Explorador, Control de código fuente, paleta, ventana de atajos, barra de estado | Vistas nativas (`NSOutlineView`, `NSMenu`…) | — |
| Lógica pura del plugin (~4.000 líneas con tests) | Portarla a Swift con sus tests | Compilarla como librería estática de Rust y llamarla por FFI |
| Detección de cambios en el proyecto | **FSEvents**: un solo flujo por árbol, sin un descriptor por archivo | — |
| Temas | Reutilizar `config/themes` (24 temas de VS Code) | — |
| Agentes | Claude Code y Codex como procesos en paneles, igual que hoy | — |

**Lo que desaparece**:

- Zellij y sus dos parches.
- El parche y la compilación de Ghostty con Zig.
- AppleScript para cambiar de modo, y el vigilante de las tablas de atajos.
- La caché de permisos del plugin y el sandbox de WebAssembly.
- La carrera de `list-sessions`.
- La traducción de ⌘ a códigos Alt: ⌘C, ⌘V y ⌘S los recibe la app directamente.
- El clic derecho pasa a ser un menú normal de macOS.

**Lo que sigue siendo difícil**:

- **La calidad del terminal diario.** Ghostty está muy optimizado. Si SwiftTerm no está a la altura en texto, emoji o latencia, hay que pasar a libghostty.
- **Los agentes viven en el proceso de la app.** Mover un IDE entre ventanas es mover una vista, sin Detach. Pero si la app se cierra o falla, los procesos terminan. Hoy ya terminan al cerrar la pestaña.
- **Firma y permisos.** Con firma ad hoc, cada compilación cambia la firma y macOS vuelve a pedir los permisos (disco externo, Automatización). Propuesta: firmar con el certificado «Apple Development» gratuito del Apple ID del usuario.
- **Pruebas.** `scripts/smoke-test.py` (unas 2.700 líneas, pensado para Zellij) se sustituye por XCTest. La traducción de teclas, el árbol y la disposición se prueban sin AppleScript.

**Estimación de Claude, sin validar** (un desarrollador con asistente de IA):

| Etapa | Tiempo |
|---|---|
| Fase 0: prototipo con criterios sí/no | 1–2 semanas |
| Usable a diario, con IDE y Micro | 2–3 meses |
| Igualar la 0.6.0 | 3–4 meses |

Mientras tanto, la 0.6.0 sigue siendo la herramienta diaria y se mantiene
aparte.

## 5. Fase 0 propuesta: prototipo con criterios sí/no

**Marco:**

- Rama `app-nativa`, carpeta `mac/` del mismo repositorio. No se toca nada de la 0.6.0.
- macOS 27.0 y Xcode 27.2, sin Zig ni dependencias fuera de Swift Package Manager.
- App «vkTERM Nativo», con identificador propio (`io.github.vk62001.vkterm.native`) para no chocar con la vkTERM.app actual.

**Alcance:**

1. Una ventana con pestañas nativas (⌘T y ⌘W). Cada pestaña es un terminal SwiftTerm con el zsh del usuario (`zsh -l`).
2. ⌘B convierte la pestaña en el IDE:
   - explorador nativo a la izquierda;
   - Micro en el centro;
   - Shell abajo;
   - Claude Code a la derecha.

   ⌘K F devuelve el shell intacto.
3. Clic o Enter en un archivo del explorador lo abre en Micro, en una pestaña y sin duplicarla.
4. Clic derecho en el explorador: menú nativo con «Nuevo archivo…», «Renombrar…» y «Mostrar en Finder».
5. Detección de cambios con FSEvents: un archivo creado desde el Shell aparece en el explorador.

**Criterios sí/no** (todos con el teclado físico del usuario, no con teclas sintetizadas):

| # | Criterio |
|---|---|
| S1 | Los dos ⌥ escriben `@ # [ ] { } \| \ ~` y la tecla muerta escribe `á é í ó ú ñ` en el terminal, en Micro y en Claude Code |
| S2 | En el terminal, ⌘C copia la selección y ⌘V pega con bracketed paste. En Micro, ⌘C, ⌘X, ⌘V, ⌘S y ⌘Z hacen lo que en VS Code |
| S3 | Abrir archivos desde el explorador funciona siempre, también en un proyecto con `node_modules` de 20.000 entradas, que abre en menos de 2 s sin quedarse sin descriptores |
| S4 | El clic derecho abre el menú nativo desde cualquier panel, tenga o no el foco |
| S5 | Calidad del texto comparable a Ghostty, a juicio del usuario: capturas lado a lado con la misma fuente, emoji y ligaduras, y latencia al escribir |
| S6 | Recompilar no vuelve a pedir permisos de macOS (firma Apple Development) |

Si falla S1, S2 o S5 por culpa de SwiftTerm, se repite el prototipo con
libghostty antes de abandonar la idea.

**Fuera de la Fase 0:**

- temas y memoria por carpeta;
- Control de código fuente, paleta y ⌘O;
- Codex, imágenes con ⌘V y LSP;
- DMG.

## 6. Decisiones abiertas: dame tu recomendación en cada una

1. **SwiftTerm o libghostty** como terminal de los paneles. Propuesta: SwiftTerm detrás de un protocolo (`TerminalSurface`), para poder cambiarlo.
2. **Portar la lógica del plugin a Swift o llamarla desde Rust por FFI.** Propuesta: portarla, para tener una sola cadena de herramientas.
3. **¿Sustituye la app nativa a vkTERM.app como terminal diario** desde el principio, o convive con ella hasta igualarla? Propuesta: convivir.
4. **¿Mismo repositorio (`mac/`) o uno nuevo?** Propuesta: el mismo.
5. **¿Tiene que sobrevivir una sesión al cierre de la app?** Propuesta: no; hoy tampoco sobrevive al cierre de la pestaña.

## 7. Qué necesito que me devuelvas

1. **Veredicto**: seguir, seguir con cambios o no seguir, con las razones.
2. **Riesgos** que falten o que estén mal valorados, sobre todo en el teclado, el IME, la calidad del terminal y los permisos de macOS.
3. **Cambios a la Fase 0**: alcance y criterios sí/no.
4. **Tu recomendación** en cada decisión abierta de la sección 6.
5. **El prompt de la Fase 0 para Claude**, listo para pegar. Debe pedir el formato de entrega habitual:
   - resumen;
   - estructura de archivos;
   - comando para compilar y arrancar;
   - qué está verificado y qué queda pendiente (sin dar por probado lo que no se probó con el teclado físico);
   - problemas encontrados;
   - recomendación para la Fase 1.
