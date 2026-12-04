#!/bin/sh
# Descarga el XCFramework de libghostty-vt 1.0.1 y comprueba su sha256 contra SHA256SUMS.
# (La firma minisign se verificó a mano el 22-11-2026; ver results/registro.md.)
set -eu
V=1.0.1
D="$(dirname "$0")/../third_party/libghostty-vt/$V"
mkdir -p "$D" && cd "$D"
for f in SHA256SUMS SHA256SUMS.minisig ghostty-vt-$V.xcframework.zip ghostty-vt-$V.xcframework.zip.minisig; do
  [ -f "$f" ] || curl -sSfL -O "https://release.files.ghostty.org/libghostty-vt/$V/$f"
done
shasum -a 256 -c --ignore-missing SHA256SUMS
[ -d extracted ] || unzip -q ghostty-vt-$V.xcframework.zip -d extracted
