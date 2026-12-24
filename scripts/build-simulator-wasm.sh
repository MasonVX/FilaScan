#!/usr/bin/env bash
# Build the standalone browser simulator. No device or FilaMan connection.
set -euo pipefail

cd "$(dirname "$0")/.."
if command -v brew >/dev/null 2>&1; then
  rustup_bin="$(brew --prefix rustup)/bin"
  export PATH="$rustup_bin:$PATH"
fi
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
target_dir="${CARGO_TARGET_DIR:-simulator/target}"
output=dist/demo/beta
version="$(awk '/^name = "wasm-bindgen"$/ {getline; gsub(/"/, "", $3); print $3; exit}' simulator/Cargo.lock)"
if [[ "$(wasm-bindgen --version 2>/dev/null || true)" != "wasm-bindgen $version" ]]; then
  echo "Install the matching CLI: cargo +stable install wasm-bindgen-cli --version $version --locked" >&2
  exit 1
fi

cargo +stable build --release --locked --manifest-path simulator/Cargo.toml \
  --target wasm32-unknown-unknown --target-dir "$target_dir"
wasm-bindgen --target web --no-typescript --out-dir "$output/pkg" --out-name filascan \
  "$target_dir/wasm32-unknown-unknown/release/filascan-simulator.wasm"
cp simulator/{display,demo}.js simulator/demo.css "$output/"
python3 - "$output" <<'PY'
from pathlib import Path
import shutil
import re
import sys
sys.path.insert(0, "simulator")
from serve import cache_product_images, IMAGE_DIR, PRODUCT_IMAGES

output = Path(sys.argv[1])
version = re.search(r'^version = "([^"]+)"', Path("core/Cargo.toml").read_text(), re.M)[1]
(output / "version.txt").write_text(version + "\n")
html = Path("simulator/index.html").read_text(encoding="utf-8")
marker = "<!--WASM_BUILD-->"
if html.count(marker) != 1:
    raise SystemExit("Missing WASM build marker")
html = html.replace(marker, f'<meta name="firmware-version" content="{version}"><meta name="wasm-build" content="beta"><link rel="stylesheet" href="./demo.css">')
# Keep the HTML, JS bindings and Slint binary on the same release in browser caches.
for asset in ("demo.css", "display.js", "demo.js", "wasm.js"):
    html = html.replace(f"./{asset}", f"./{asset}?v={version}")
(output / "index.html").write_text(html, encoding="utf-8")
loader = Path("simulator/wasm.js").read_text(encoding="utf-8")
(output / "wasm.js").write_text(loader.replace("__DEMO_VERSION__", version), encoding="utf-8")
cache_product_images()
(output / "images").mkdir(exist_ok=True)
for name in PRODUCT_IMAGES:
    if (IMAGE_DIR / name).is_file():
        shutil.copyfile(IMAGE_DIR / name, output / "images" / name)
PY
echo "Static simulator: $output/"
