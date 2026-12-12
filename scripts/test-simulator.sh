#!/usr/bin/env bash
set -euo pipefail

repo_dir="$(cd "$(dirname "$0")/.." && pwd)"
if command -v brew >/dev/null 2>&1; then
  rustup_bin="$(brew --prefix rustup)/bin"
  export PATH="$rustup_bin:$PATH"
fi

echo 'Tag-Formate'
cargo +stable test --quiet --locked --manifest-path "$repo_dir/formats/Cargo.toml"

echo 'Simulator und Slint'
cargo +stable test --quiet --locked --manifest-path "$repo_dir/simulator/Cargo.toml"
