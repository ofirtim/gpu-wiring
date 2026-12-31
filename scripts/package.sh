#!/usr/bin/env bash
# Build the standalone x86-64 Linux release on a glibc host.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "$(rustc -vV)" == *'host: x86_64-unknown-linux-gnu'* ]] || { echo 'Expected an x86_64 Linux GNU host.' >&2; exit 1; }
export CARGO_TARGET_DIR="$PWD/target"
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$PWD=/src/gpu-wiring"$'\x1f'"--remap-path-prefix=$HOME=/builder"
cargo build --locked --release --target x86_64-unknown-linux-gnu
mkdir -p dist
install -m 755 target/x86_64-unknown-linux-gnu/release/gpu-wiring dist/gpu-wiring
if grep -Fqa "$HOME/" dist/gpu-wiring; then
    echo 'A local home directory was embedded in the binary.' >&2
    exit 1
fi
# Include licenses for the locked release dependency tree, including macros.
deps=$(cargo tree --locked --target x86_64-unknown-linux-gnu -e normal --prefix none --format '{p}' |
    awk '$1!="gpu-wiring" {print $1"-"substr($2,2)}' | LC_ALL=C sort -u)
registry="${CARGO_HOME:-$HOME/.cargo}/registry/src"
{
    echo 'Third-party Rust crates used to build GPU Wiring'
    for dep in $deps; do
        printf '\n===== %s =====\n\n' "$dep"
        cat "$registry"/index.crates.io-*/"$dep"/LICENSE-MIT
        if [[ "$dep" == unicode-ident-* ]]; then
            cat "$registry"/index.crates.io-*/"$dep"/LICENSE-UNICODE
        fi
    done
} > dist/THIRD-PARTY-NOTICES.txt
cd dist
./gpu-wiring --version
sha256sum gpu-wiring > SHA256SUMS
sha256sum -c SHA256SUMS
