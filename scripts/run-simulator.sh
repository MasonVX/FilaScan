#!/usr/bin/env bash
set -euo pipefail

repo_dir="$(cd "$(dirname "$0")/.." && pwd)"
if [[ "${1:-}" == "--wasm" ]]; then
  shift
  port=8789
  if [[ $# == 2 && $1 == --port && $2 =~ ^[0-9]+$ ]]; then
    port=$2
  elif [[ $# != 0 ]]; then
    echo "Usage: $0 --wasm [--port PORT]" >&2
    exit 2
  fi
  "$repo_dir/scripts/build-simulator-wasm.sh"
  echo "Demo: http://127.0.0.1:$port/"
  echo "Developer: http://127.0.0.1:$port/?mode=dev"
  exec python3 -m http.server "$port" --bind 127.0.0.1 --directory "$repo_dir/dist/demo/beta"
fi

if command -v brew >/dev/null 2>&1; then
  rustup_bin="$(brew --prefix rustup)/bin"
  export PATH="$rustup_bin:$PATH"
fi

target_dir="${CARGO_TARGET_DIR:-$repo_dir/simulator/target}"
if [[ "${1:-}" == "--reference" ]]; then
  shift
  # Freeze the pre-redesign simulator without checking out another worktree.
  reference=4ab4499b14b845572d7e198c537cc5dd1065a074
  source_dir="$repo_dir/simulator/target/reference"
  mkdir -p "$source_dir"
  git -C "$repo_dir" archive "$reference" -- simulator formats core/ui \
    core/src/spool.rs core/src/app/spool_view.rs shared/src/type2.rs | tar -xf - -C "$source_dir"
  repo_dir="$source_dir"
  target_dir="$target_dir/reference-build"
fi

cargo +stable build --locked --manifest-path "$repo_dir/simulator/Cargo.toml" --target-dir "$target_dir"
exec python3 "$repo_dir/simulator/serve.py" --binary "$target_dir/debug/filascan-simulator" "$@"
