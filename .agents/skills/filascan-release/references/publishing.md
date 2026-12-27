# Release checks and recovery

- `scripts/release.py` selects numeric firmware tags. `cliff.toml` renders a
  single comparison range even when it contains beta tags. The one-time
  `scripts/legacy-beta-notes.txt` summary covers the pre-convention releases
  through Beta 10 when that tag is in the range. Leave published history intact.
- A preview with no visible changes is normal for internal commits. Publication
  stops in that case. Inspect `git log --no-merges --oneline <base>..HEAD`
  and commit genuine user-visible work following AGENTS.md.
- Use a clean checkout. Stable source must already be on origin/main. The
  script does not merge branches. A stable preview from beta is informational.
- If preflight fails, no push has occurred. The local `chore(release)` commit
  remains available for diagnosis. The script prints the full log path. Fix the environment and rerun the same
  command with the same version arguments. It reuses the release commit at
  HEAD. For source changes inspect and reconcile the unpublished release
  metadata first. Preserve unrelated edits.
- If the push or workflow lookup fails, inspect `git ls-remote origin
  refs/heads/<branch> refs/tags/<tag> 'refs/tags/<tag>^{}'` and
  `git rev-parse '<tag>^{}'`. Never replace, move or delete a tag. If the
  remote tag exists, investigate the existing Actions run. For a local-only
  tag, resolve the rejection and verify the exact commit and remote branch
  before any authorized retry of the original atomic push.
- The standalone `./scripts/release-preflight.sh <version>` requires a
  committed, untagged HEAD matching its remote branch. The release script uses
  `--before-push` to validate fast-forward ancestry before publishing both refs.
- Test automation changes with
  `python3 -B -m unittest discover -s scripts -p test_release.py`. These tests
  use temporary repositories, real git-cliff, fake hardware builds and a
  local GitHub CLI stand-in.

## Verification on request

Inspect the tag's `firmware.yml` run, release assets and Pages deployment.
Check `ota.toml` for stable or `ota-beta.toml` for beta under
`https://masonvx.github.io/spool-scanner-firmware/`. Compare `demo/version.txt` with stable and,
when the beta is newer, `demo/beta/version.txt` with beta. A successful build alone does not confirm deployment.
Keep the merged USB recovery image available in `build/`.
