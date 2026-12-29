#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
target=x86_64-pc-windows-gnu
if [[ -d target/mingw/usr/bin ]]; then
    export PATH="$PWD/target/mingw/usr/bin:$PATH"
fi
if command -v x86_64-w64-mingw32-gcc-posix >/dev/null; then
    export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc-posix
fi
cargo build --locked --release --target "$target"
exe="${CARGO_TARGET_DIR:-target}/$target/release/possu.exe"
if command -v wslpath >/dev/null; then
    wslpath -w "$(realpath "$exe")"
else
    realpath "$exe"
fi
