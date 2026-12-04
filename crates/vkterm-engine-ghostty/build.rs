//! Enlaza libghostty-vt 1.0.1 y genera las declaraciones FFI con bindgen a partir de sus
//! cabeceras (así el diseño de las estructuras sale de la propia cabecera).
//!
//! Dónde busca la biblioteca:
//! - `VKTERM_GHOSTTY_VT_DIR`: un directorio con `include/` y `lib/` (zip de Windows, o
//!   una compilación propia con Zig 0.17 en Linux);
//! - si no, en macOS, el XCFramework descargado por `scripts/fetch-libghostty-vt.sh`.

use std::env;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=VKTERM_GHOSTTY_VT_DIR");
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap();

    let (include, libdir, libname) = if let Ok(dir) = env::var("VKTERM_GHOSTTY_VT_DIR") {
        let dir = PathBuf::from(dir);
        let name = if target_os == "windows" { "ghostty-vt-static" } else { "ghostty-vt" };
        (dir.join("include"), dir.join("lib"), name)
    } else if target_os == "macos" {
        let fw = manifest.join("../../third_party/libghostty-vt/1.0.1/extracted/ghostty-vt.xcframework/macos-arm64_x86_64");
        (fw.join("Headers"), fw.clone(), "ghostty-vt")
    } else {
        panic!(
            "libghostty-vt no está disponible para {target_os}: define VKTERM_GHOSTTY_VT_DIR \
             (no hay binario precompilado para Linux; hay que compilarlo con Zig 0.17)"
        );
    };
    let header = include.join("ghostty/vt.h");
    if !header.exists() {
        panic!("no encuentro {} (ejecuta scripts/fetch-libghostty-vt.sh)", header.display());
    }
    println!("cargo:rerun-if-changed={}", header.display());
    println!("cargo:rustc-link-search=native={}", libdir.display());
    println!("cargo:rustc-link-lib=static={libname}");
    if target_os == "windows" {
        println!("cargo:rustc-link-lib=ntdll");
    }

    let bindings = bindgen::Builder::default()
        .header(header.to_string_lossy())
        .clang_arg(format!("-I{}", include.display()))
        .clang_arg("-DGHOSTTY_STATIC")
        .allowlist_function("ghostty_.*")
        .allowlist_type("Ghostty.*")
        .allowlist_var("GHOSTTY_.*")
        .default_enum_style(bindgen::EnumVariation::Consts)
        .prepend_enum_name(false)
        .layout_tests(true)
        .generate()
        .expect("bindgen falló");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("ghostty_vt.rs");
    bindings.write_to_file(&out).expect("no se pudo escribir ghostty_vt.rs");
    let _ = Path::new(&out);
}
