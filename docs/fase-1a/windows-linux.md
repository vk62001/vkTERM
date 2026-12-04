# Windows y Linux — compilación, pruebas y empaquetado (preparado, **no ejecutado**)

Estado al 22-11-2026: nada de este documento se ha ejecutado. La revisión de la 1A no
autoriza CI remota ni máquinas propias, y en este Mac no hay Windows ni Linux. Ningún
resultado que falte cuenta como aprobado y **no se declara ganador** mientras falten.

Cada pieza se registra por separado, como en el plan (§7): `compilado` · `sin-interfaz` ·
`gráfico-sint` · `teclado-físico` · `no-disp`. Lo marcado «a confirmar» sale de la
documentación de cada proyecto, no de una prueba.

## Hallazgos que afectan a estas plataformas (de la ronda de cierre)

1. **libghostty-vt en Windows con MSVC.** Su documentación (lib.ghostty.org/vt/installing):
   «The static library works with clang, mingw and Zig, but not with MSVC's link.exe… With
   MSVC, use the DLL». `crates/vkterm-engine-ghostty/build.rs` enlaza `ghostty-vt-static` en
   Windows, así que **con el objetivo MSVC de Rust no enlazará**. Hay dos salidas, que hay que
   probar: (a) enlazar la DLL (`lib/ghostty-vt.lib`, sin `GHOSTTY_STATIC`, con `ghostty-vt.dll`
   junto al .exe); (b) compilar para `x86_64-pc-windows-gnu` con la estática. No se cambia en
   la 1A.
2. **No hay binario de libghostty-vt para Linux**: hay que compilarlo con Zig 0.17 exacto (la
   compilación se detiene con cualquier otra versión menor).
3. **`scripts/medir-u5-u6.py` está probado solo en macOS.** En Linux, `ps -o time` tiene
   resolución de 1 s (en macOS, centésimas): U5 necesitaría leer `/proc/<pid>/stat`. En
   Windows hace falta otro medidor (p. ej. `Get-Process`: `CPU` y `WorkingSet64`). Sin escribir.
4. **GPUI no da la tecla física** (ver U1): en Windows y Linux habrá que comprobar de nuevo qué
   entrega cada framework con AltGr, que en Windows llega como ⌃⌥.

## Linux (referencia: Ubuntu 24.04 x86_64, X11 y Wayland)

```sh
# 1. Rust: 1.97.1 para el núcleo e iced; 1.99.0 para GPUI
rustup toolchain install 1.97.1 1.99.0

# 2. Paquetes del sistema (lista orientativa, a confirmar con la documentación de iced/winit,
#    gpui_linux y bindgen en el momento de compilar)
sudo apt install build-essential pkg-config clang libclang-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-dev libx11-xcb-dev \
  libxcursor-dev libxrandr-dev libxi-dev libfontconfig1-dev libfreetype-dev \
  libvulkan-dev mesa-vulkan-drivers

# 3. Pruebas sin interfaz (núcleo, motor A, PTY, vigilante, sesión, arnés)
cargo test --release -- --test-threads=1

# 4. libghostty-vt 1.0.1 desde el tarball de la versión (no el archivo que genera GitHub)
curl -LO https://release.files.ghostty.org/libghostty-vt/1.0.1/SHA256SUMS
curl -LO https://release.files.ghostty.org/libghostty-vt/1.0.1/SHA256SUMS.minisig
curl -LO https://release.files.ghostty.org/libghostty-vt/1.0.1/libghostty-vt-1.0.1.tar.gz
minisign -V -P RWQlAjJC23149WL2sEpT/l0QKy7hMIFhYdQOFy0Z7z7PbneUgvlsnYcV -m SHA256SUMS
sha256sum --ignore-missing -c SHA256SUMS
tar -xzf libghostty-vt-1.0.1.tar.gz && cd libghostty-vt-1.0.1
zig version            # tiene que ser 0.17.x
zig build -Doptimize=ReleaseFast --prefix "$HOME/ghostty-vt-1.0.1"
cd -
export VKTERM_GHOSTTY_VT_DIR="$HOME/ghostty-vt-1.0.1"   # build.rs busca include/ y lib/libghostty-vt.a (a confirmar el nombre)

# 5. Motor B y arnés
cargo test --release -p vkterm-engine-ghostty -p vkterm-session --features vkterm-session/ghostty -- --test-threads=1
cargo build --release -p vkterm-bench --features ghostty
for m in keys sweep kitty-state mouse unicode m3-2027; do target/release/vkterm-bench $m > results/linux-$m.json; done
target/release/vkterm-bench m1b-cierre results/m1b-sweep.json results/m1b-ext-antes.json > results/linux-m1b-clasificacion.json

# 6. Prototipos (GPUI usa gpui_linux + wgpu/Vulkan; runtime_shaders solo afecta a macOS)
cargo build --release -p poc-iced -p vkterm-reaper --features poc-iced/ghostty
cargo +1.99.0 build --release -p poc-gpui --features poc-gpui/ghostty

# 7. Autopruebas gráficas, en X11 y en Wayland por separado
VKTERM_POC_SELFTEST=bulk VKTERM_POC_SELFTEST_OUT=results/linux-x11-iced-bulk.json target/release/poc-iced
```

Vigilante (V9): en Linux funciona el mismo `vkterm-reaper` (sesiones de proceso). La
auditoría proponía además `cgroup.kill` cuando haya cgroups v2 delegados: sin hacer.

Teclado físico (U1): distribución «es» con AltGr en vez de ⌥ derecho; teclas muertas con
XKB; IME con IBus o Fcitx. Repetir las filas 1-4, 16-18 de `prueba-fisica.md` en X11 y en
Wayland.

Empaquetado (propuesta): tarball + `.deb`, o AppImage. libghostty-vt va enlazada
estáticamente, así que no hay dependencia en tiempo de ejecución; hay que llevar la fuente
o declarar fontconfig.

## Windows (referencia: Windows 11 x86_64; ConPTY exige Windows 10 1809 o posterior)

```powershell
# 1. Rust con MSVC (por defecto) + Build Tools de Visual Studio + LLVM (libclang para bindgen)
rustup toolchain install 1.97.1 1.99.0

# 2. Pruebas sin interfaz: primera ejecución real de ConPTY + Job Object (hasta ahora solo compilado)
cargo test --release -- --test-threads=1

# 3. libghostty-vt 1.0.1 precompilada (ABI gnu) y verificada
curl.exe -LO https://release.files.ghostty.org/libghostty-vt/1.0.1/ghostty-vt-1.0.1-x86_64-windows-gnu.zip
curl.exe -LO https://release.files.ghostty.org/libghostty-vt/1.0.1/ghostty-vt-1.0.1-x86_64-windows-gnu.zip.minisig
minisign -V -P RWQlAjJC23149WL2sEpT/l0QKy7hMIFhYdQOFy0Z7z7PbneUgvlsnYcV -m ghostty-vt-1.0.1-x86_64-windows-gnu.zip
Expand-Archive ghostty-vt-1.0.1-x86_64-windows-gnu.zip -DestinationPath .
$env:VKTERM_GHOSTTY_VT_DIR = "$PWD\ghostty-vt-1.0.1-x86_64-windows-gnu"
# Antes de seguir, resolver el hallazgo 1 (DLL con MSVC o el objetivo -gnu con la estática).

# 4. Motor B, arnés y prototipos: los mismos comandos que en Linux (pasos 5-7)
```

Vigilante (V9): en Windows no hay proceso aparte; lo hace el Job Object con
`KILL_ON_JOB_CLOSE`. La prueba de V9 (matar la app y comprobar que no queda nada) está por
ejecutar aquí.

Teclado físico (U1): español ISO con AltGr. Windows entrega AltGr como ⌃⌥ y el texto ya
compuesto: es justo el caso de los modificadores consumidos (M1b, regla P3). Filas 1-4 y
16-18 de `prueba-fisica.md`, con AltGr en lugar de ⌥.

Empaquetado (propuesta): zip o MSI (WiX) con el .exe firmado; si se usa la DLL de
libghostty-vt, `ghostty-vt.dll` (y su `.pdb`) junto al .exe. Según su documentación solo
importa ntdll, kernel32 y la CRT universal: no hay redistribuible que instalar.

## macOS x86_64

Sin Rosetta en este Mac. La CI escrita (`.github/workflows/ci.yml`, sin ejecutar) incluye
`macos-13` (x86_64) para las pruebas sin interfaz.
