#!/bin/bash
# Comprobación de TIPOS (no es una compilación MSVC) del código Win32 desde
# Linux: `cargo check` y `cargo clippy` con `--cfg windows`. Requiere el shim
# (`SHIM=... ./make-shim.sh`). Ver "Cómo se comprobó" en el README.
set -u
SHIM="${SHIM:-$HOME/shim}"
[ -d "$SHIM" ] || { echo "Falta $SHIM: ejecuta make-shim.sh"; exit 1; }
cd "$(dirname "$0")/../../.." || exit 1
export RUSTFLAGS="--cfg windows -A explicit_builtin_cfgs_in_flags"
PATCH=(--config "patch.crates-io.windows-link.path=\"$SHIM/windows-link\""
       --config "patch.crates-io.windows-strings.path=\"$SHIM/windows-strings\""
       --config "patch.crates-io.serde_core.path=\"$SHIM/serde_core\"")
T=(--target-dir "${TARGET_DIR:-/tmp/target-wincheck}")
cargo check -p stemal --lib --bins --all-targets "${PATCH[@]}" "${T[@]}" || exit 1
cargo clippy -p stemal --lib --bins --all-targets "${PATCH[@]}" "${T[@]}" -- -D warnings
