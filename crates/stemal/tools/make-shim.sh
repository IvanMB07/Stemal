#!/bin/bash
# Crea los tres crates parcheados que permiten COMPROBAR TIPOS del código
# Win32 desde Linux (`wincheck.sh`). Copia las fuentes exactas de
# ~/.cargo/registry (las versiones de Cargo.lock) y aplica parches mínimos:
# los bindings reales de `windows` se compilan, pero `windows-link` no enlaza
# con DLL y se evitan tres rutas que usan `std::os::windows`. No es una
# compilación MSVC ni sustituye a probar en Windows.
# Uso: SHIM=/ruta/nueva ./make-shim.sh   (el directorio no debe existir)
set -euo pipefail
SHIM="${SHIM:-$HOME/shim}"
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
[ -e "$SHIM" ] && { echo "$SHIM ya existe: usa otro directorio (no se borra nada)"; exit 1; }
cd "$ROOT"
cargo fetch --locked >/dev/null
REG=$(ls -d "$HOME"/.cargo/registry/src/*/ | head -1)
mkdir -p "$SHIM"
for crate in windows-link windows-strings serde_core; do
  ver=$(awk -v n="$crate" '$1=="name"&&$3=="\""n"\""{f=1;next} f&&$1=="version"{gsub(/"/,"",$3);print $3;exit}' Cargo.lock)
  [ -n "$ver" ] || { echo "$crate no está en Cargo.lock"; exit 1; }
  cp -r "$REG/$crate-$ver" "$SHIM/$crate"
done
must_change() { # fichero, sed, descripción
  local before after
  before=$(md5sum "$1" | cut -d' ' -f1); sed -i "$2" "$1"; after=$(md5sum "$1" | cut -d' ' -f1)
  [ "$before" != "$after" ] || { echo "PARCHE NO APLICADO: $3"; exit 1; }
}
must_change "$SHIM/windows-link/src/lib.rs" \
  's/^#\[cfg(all(windows, target_arch = "x86"))\]/#[cfg(any())]/; s/^#\[cfg(all(windows, not(target_arch = "x86")))\]/#[cfg(any())]/; /^#\[cfg(not(windows))\]$/d' "windows-link"
must_change "$SHIM/windows-strings/src/hstring.rs" \
  's/#\[cfg(all(feature = "std", windows))\]/#[cfg(any())]/' "windows-strings"
must_change "$SHIM/serde_core/src/ser/impls.rs" 's/#\[cfg(windows)\]/#[cfg(any())]/' "serde_core ser"
must_change "$SHIM/serde_core/src/de/impls.rs"  's/#\[cfg(windows)\]/#[cfg(any())]/' "serde_core de"
sed -i 's/#\[cfg(not(windows))\]/#[cfg(all())]/' "$SHIM/serde_core/src/de/impls.rs" "$SHIM/serde_core/src/ser/impls.rs"
echo "Shim creado en $SHIM"
