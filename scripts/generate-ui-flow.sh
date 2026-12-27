#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
if command -v brew >/dev/null 2>&1; then
  export PATH="$(brew --prefix rustup)/bin:$PATH"
fi
target="${CARGO_TARGET_DIR:-simulator/target}"
cargo +stable build --locked --manifest-path simulator/Cargo.toml --target-dir "$target"
exec python3 -B simulator/generate_flow.py "$target/debug/filascan-simulator"
