#!/usr/bin/env bash
set -euo pipefail

repo_dir="$(cd "$(dirname "$0")/.." && pwd)"
if command -v brew >/dev/null 2>&1; then
  rustup_bin="$(brew --prefix rustup)/bin"
  export PATH="$rustup_bin:$PATH"
fi

target_dir="${CARGO_TARGET_DIR:-$repo_dir/simulator/target}"
cargo +stable build --locked --manifest-path "$repo_dir/simulator/Cargo.toml" --target-dir "$target_dir"
exec python3 "$repo_dir/simulator/serve.py" --binary "$target_dir/debug/filascan-simulator" "$@"
