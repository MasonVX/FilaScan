---
name: filascan-release
description: Preview, publish or verify FilaScan beta and stable firmware releases and OTA channels. Use for firmware releases, not local flashing or FilaScan Import.
---

# FilaScan release

Use the repository script from the release checkout. It owns version selection,
git-cliff notes, changelog, tests, build, checksums, commit, tag, atomic push
and one workflow registration check. No agent-written notes or extra polling.

- For a preview, run `./scripts/release.sh beta --dry-run` or
  `./scripts/release.sh stable --dry-run`. This uses local history. Fetch
  `git fetch origin main beta --tags` first if the preview must be current.
- When the user explicitly authorizes publication, run **one** command,
  `./scripts/release.sh beta` or `./scripts/release.sh stable`. Add
  `--version X.Y.Z` only for an explicit target. The beta suffix is automatic.
- Beta advances `origin/beta`. Stable requires the source on `origin/main`.
  Preserve beta history when merging for promotion. Never merge unrelated
  work, force push, replace a tag or publish a GitHub Release manually.
- Report the version and returned workflow URL, then finish. A queued workflow
  does not establish OTA availability. Check live status only if requested.
- On failure, read [publishing.md](references/publishing.md) and inspect the
  failing step. Do not repeat a publication after its tag was pushed.
