#!/usr/bin/env bash
set -euo pipefail

repo_dir="$(cd "$(dirname "$0")/.." && pwd)"
if command -v brew >/dev/null 2>&1; then
  rustup_bin="$(brew --prefix rustup)/bin"
  export PATH="$rustup_bin:$HOME/.cargo/bin:$PATH"
else
  export PATH="$HOME/.cargo/bin:$PATH"
fi
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$repo_dir/core/Cargo.toml" | head -1)"
expected_version="${1:-$version}"
tag="filascan-v$expected_version"

if [[ ! "$expected_version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-beta\.[1-9][0-9]*)?$ ]]; then
  echo "Release version must use MAJOR.MINOR.PATCH or MAJOR.MINOR.PATCH-beta.N: $expected_version" >&2
  exit 1
fi
if [[ "$version" != "$expected_version" ]]; then
  echo "core/Cargo.toml contains $version, expected $expected_version." >&2
  exit 1
fi

lock_version="$(awk '$0 == "name = \"FilaScan\"" { getline; sub(/^version = \"/, ""); sub(/\"$/, ""); print; exit }' "$repo_dir/core/Cargo.lock")"
if [[ "$lock_version" != "$version" ]]; then
  echo "core/Cargo.lock contains FilaScan $lock_version, expected $version." >&2
  exit 1
fi
if ! grep -Eq "^## $version - [0-9]{4}-[0-9]{2}-[0-9]{2}$" "$repo_dir/CHANGELOG.md"; then
  echo "CHANGELOG.md needs a dated heading for version $version." >&2
  exit 1
fi
if [[ ! -f "$repo_dir/.github/releases/$tag.md" ]]; then
  echo "Missing release notes: .github/releases/$tag.md" >&2
  exit 1
fi
if git -C "$repo_dir" rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
  echo "Release tag already exists locally: $tag" >&2
  exit 1
fi

dirty_release="$(git -C "$repo_dir" status --porcelain --untracked-files=all -- core shared formats CHANGELOG.md ".github/releases/$tag.md" .github/workflows/firmware.yml .github/workflows/website.yml scripts/build-firmware.sh scripts/package-firmware.sh scripts/prepare-web-installer.py scripts/release-preflight.sh scripts/test_web_installer.py)"
if [[ -n "$dirty_release" ]]; then
  echo "Release inputs must be committed before tagging:" >&2
  printf '%s\n' "$dirty_release" >&2
  exit 1
fi

release_ref="origin/main"
if [[ "$version" == *-beta.* ]]; then
  release_ref="origin/beta"
fi
head_commit="$(git -C "$repo_dir" rev-parse HEAD)"
remote_commit="$(git -C "$repo_dir" rev-parse -q --verify "refs/remotes/$release_ref")"
if [[ "${2:-}" == "--before-push" ]]; then
  # The release script pushes the validated commit and tag atomically.
  git -C "$repo_dir" merge-base --is-ancestor "$remote_commit" "$head_commit"
elif [[ "$head_commit" != "$remote_commit" ]]; then
  echo "HEAD must match $release_ref before release tagging." >&2
  exit 1
fi

if [[ "$release_ref" == "origin/beta" ]]; then
  "$repo_dir/scripts/test-simulator.sh"
else
  cargo test --manifest-path "$repo_dir/formats/Cargo.toml" --locked
fi
python3 -B -m unittest discover -s "$repo_dir/scripts" -p test_web_installer.py
"$repo_dir/scripts/build-firmware.sh"

if command -v sha256sum >/dev/null 2>&1; then
  (cd "$repo_dir/build" && sha256sum -c SHA256SUMS)
else
  (cd "$repo_dir/build" && shasum -a 256 -c SHA256SUMS)
fi
grep -Fxq "git_commit=$head_commit" "$repo_dir/build/build-info.txt"
grep -Fxq "firmware_version=$version" "$repo_dir/build/build-info.txt"

echo "Release preflight passed for $tag"
