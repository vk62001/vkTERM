# iced_widget 0.14.2 con un parche

Copia de `iced_widget` 0.14.2 (crates.io, licencia MIT) con un único cambio:
`Content::with_editor` en `src/text_editor.rs`, para que el margen de números de línea del
editor lea el desplazamiento real. Se usa con `[patch.crates-io]` en el `Cargo.toml` raíz.
Al subir de versión de iced: copiar la nueva y volver a añadir ese método.
