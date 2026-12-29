#!/usr/bin/env bash
# Render CPUI Windows scenes with the built-in fixtures, from WSL.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$PWD/target/mingw/usr/bin:$PATH"
target=x86_64-pc-windows-gnu
if command -v x86_64-w64-mingw32-gcc-posix >/dev/null; then
    export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc-posix
fi
export CARGO_PROFILE_DEV_DEBUG=0
cargo build --release --locked --example possu-visual --features visual-test --target "$target"
exe="${CARGO_TARGET_DIR:-target}/$target/release/examples/possu-visual.exe"
mkdir -p target/previews
export WSLENV="POSSU_SCREEN${WSLENV:+:$WSLENV}"
for screen in launcher screenshot groups preview index keys clips general appearance resources; do
    export POSSU_SCREEN="$screen"
    "$exe" --snap "$(wslpath -w "$PWD/target/previews/$screen.png")"
    if [[ -f "scripts/visual/$screen.json" ]]; then
        "$exe" --script "$(wslpath -w "$PWD/scripts/visual/$screen.json")" \
            --at 0.6 --snap "$(wslpath -w "$PWD/target/previews/$screen-interaction.png")"
    fi
done
for screen in launcher preview clips; do
    export POSSU_SCREEN="$screen"
    "$exe" --script "$(wslpath -w "$PWD/scripts/visual/return.json")" \
        --snap "$(wslpath -w "$PWD/target/previews/$screen-return.png")"
done
for screen in launcher clips; do
    export POSSU_SCREEN="$screen"
    "$exe" --script "$(wslpath -w "$PWD/scripts/visual/brand.json")" \
        --snap "$(wslpath -w "$PWD/target/previews/$screen-brand.png")"
done
