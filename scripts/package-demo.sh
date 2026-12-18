#!/usr/bin/env bash
# Package exactly the static files tested in Chrome, with no stale archive entries.
set -euo pipefail
cd "$(dirname "$0")/../dist/demo/beta"
version="$(cat version.txt)"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-beta\.[1-9][0-9]*)?$ ]]
tar -czf "../../FilaScan-$version-demo.tar.gz" index.html version.txt demo.css demo.js display.js wasm.js pkg images
