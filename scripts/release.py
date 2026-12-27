"""Generate and publish one FilaScan firmware release from committed sources."""
import argparse
from datetime import date
from pathlib import Path
import re
import shutil
import subprocess
import sys

PREFIX = "filascan-v"
VERSION = r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)"
TAG = re.compile(PREFIX + VERSION + r"(?:-beta\.([1-9][0-9]*))?")
REPO = "MasonVX/spool-scanner-firmware"


def run(*args):
    subprocess.run(args, check=True)


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def next_version(channel, tags, merged, requested=None):
    releases = {}
    for tag in tags:
        match = TAG.fullmatch(tag)
        if match:
            major, minor, patch, beta = map(int, match.groups("0"))
            releases[((major, minor, patch), beta)] = tag
    stable = max((v for v, n in releases if not n), default=None)
    require(stable, "No stable FilaScan tag found. Fetch the complete history and tags.")
    latest = max(releases)
    active = latest[0] > stable
    if requested:
        require(re.fullmatch(VERSION, requested), "Use --version X.Y.Z without a beta suffix.")
        target = tuple(map(int, requested.split(".")))
    elif active and (channel == "beta" or releases[latest] in merged):
        target = latest[0]
    else:
        target = (*stable[:2], stable[2] + 1)
    require(target > stable, "The release must be newer than the latest stable version.")
    base = releases[stable, 0]
    if channel == "stable" and active:
        has_beta = any(v > stable and tag in merged for (v, _), tag in releases.items())
        if has_beta or target >= latest[0]:
            require(releases[latest] in merged and target >= latest[0],
                    f"Merge {releases[latest]} and promote its version or a higher explicit target.")
    version = ".".join(map(str, target))
    if channel == "beta":
        require(target >= latest[0], "Cannot go back to an older beta series.")
        if active:
            base = releases[latest]
        version += f"-beta.{latest[1] + 1 if target == latest[0] else 1}"
    return version, base


def notes_for(base):
    cliff = ["git-cliff"] if shutil.which("git-cliff") else ["uvx", "git-cliff@2.10.1"]
    require(shutil.which(cliff[0]), "Install git-cliff or uv to generate release notes.")
    cmd = [*cliff, "--config", "cliff.toml", f"{base}..HEAD"]
    # Beta 1-10 predate Conventional Commits. Include their migration summary
    # only when this range crosses the last hand-written release.
    legacy = PREFIX + "0.3.0-beta.10"
    if legacy in git("tag", "--merged", "HEAD").splitlines() and legacy not in git("tag", "--merged", base).splitlines():
        cmd.extend(["--with-commit", *Path("scripts/legacy-beta-notes.txt").read_text().splitlines()])
    return subprocess.check_output(cmd, text=True).strip()


def metadata(channel, version, notes):
    files = {}
    for name in ("core/Cargo.toml", "core/Cargo.lock"):
        path = Path(name)
        result, count = re.subn(r'(?m)^(name = "FilaScan"\nversion = ")[^"]+"$',
                                rf'\g<1>{version}"', path.read_text())
        require(count == 1, f"Expected exactly one FilaScan package in {path}")
        files[path] = result
    path = Path("CHANGELOG.md")
    history = path.read_text()
    require(history.startswith("# Changelog\n\n"), "Unexpected changelog heading.")
    require(f"\n## {version} - " not in history, "Changelog entry already exists.")
    files[path] = f"# Changelog\n\n## {version} - {date.today()}\n\n{notes}\n\n" + history.split("\n", 2)[2]
    path = Path(f".github/releases/{PREFIX}{version}.md")
    require(not path.exists(), f"Release notes already exist at {path}")
    files[path] = (f"# Spool Scanner {version}\n\n{notes}\n\n"
                   f"Swipe up, open **Updates**, select **{channel.title()}** and confirm **{version}**.\n"
                   "Keep the device powered until it restarts.\n")
    return files


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("channel", choices=["beta", "stable"])
    parser.add_argument("--version", help="Target X.Y.Z, e.g. 0.4.0 for a new minor series")
    parser.add_argument("--dry-run", action="store_true", help="Preview using local history only")
    args = parser.parse_args()
    branch = "beta" if args.channel == "beta" else "main"
    remote = "origin/" + branch
    if not args.dry_run:
        require(not git("status", "--porcelain"), "Commit or set aside local changes first.")
        require(shutil.which("gh"), "Install GitHub CLI before publishing.")
        run("git", "fetch", "origin", "main", "beta", "--tags")
        require(subprocess.run(["git", "merge-base", "--is-ancestor", remote, "HEAD"]).returncode == 0,
                f"HEAD must include {remote}. Integrate the current branch before releasing.")
    tags = git("tag", "--list", PREFIX + "*").splitlines()
    merged = git("tag", "--merged", "HEAD").splitlines()
    version, base = next_version(args.channel, tags, merged, args.version)
    tag = PREFIX + version
    require(tag not in tags, f"{tag} already exists.")
    if not args.dry_run:
        # A previous rejected atomic push can leave a local annotated tag.
        remote_tags = git("ls-remote", "--refs", "--tags", "origin", "refs/tags/" + PREFIX + "*")
        published = {line.split("refs/tags/")[-1] for line in remote_tags.splitlines()}
        require({t for t in tags if TAG.fullmatch(t)} == {t for t in published if TAG.fullmatch(t)},
                "Local and published firmware tags differ. Inspect the tags before continuing.")
    notes = notes_for(base)
    print(f"{tag} -> {remote} ({base}..HEAD)", flush=True)
    if args.dry_run:
        print(notes or "No user-visible changes.")
        return
    require(base in merged, f"Merge {base} into the release history before publishing.")
    require(notes, "No user-visible Conventional Commits to publish.")
    subject = f"chore(release): publish FilaScan {version}"
    resume = git("log", "-1", "--format=%s") == subject
    if args.channel == "stable":
        source = "HEAD^" if resume else "HEAD"
        require(git("rev-parse", source) == git("rev-parse", remote),
                "Stable releases require the source changes to be merged into origin/main first.")
    if not resume:
        files = metadata(args.channel, version, notes)
        for path, content in files.items():
            path.write_text(content)
        run("git", "add", "--", *files)
        run("git", "commit", "-m", subject, "--", *files)
    require(notes in Path(f".github/releases/{tag}.md").read_text() and notes in Path("CHANGELOG.md").read_text(),
            "Release notes no longer match the selected commit range.")
    head = git("rev-parse", "HEAD")
    log = Path(git("rev-parse", "--git-path", "filascan-release.log"))
    print(f"Running tests and firmware build. Log: {log}", flush=True)
    with log.open("w") as output:
        check = subprocess.run(["./scripts/release-preflight.sh", version, "--before-push"],
                               stdout=output, stderr=subprocess.STDOUT)
    if check.returncode:
        sys.exit("\n".join(log.read_text(errors="replace").splitlines()[-25:]))
    require(git("rev-parse", "HEAD") == head and not git("status", "--porcelain"),
            "Worktree changed during preflight.")
    require(git("ls-remote", "origin", f"refs/heads/{branch}", f"refs/tags/{tag}") ==
            f"{git('rev-parse', remote)}\trefs/heads/{branch}", "Remote branch or tag changed. Inspect before publishing.")
    run("git", "tag", "-a", tag, head, "-m", f"FilaScan {version}")
    run("git", "push", "--atomic", "--no-follow-tags", "origin", f"{head}:refs/heads/{branch}", f"refs/tags/{tag}")
    print(f"Pushed {tag} at {head}. Checking workflow registration once.", flush=True)
    run("sleep", "8")
    run("gh", "run", "list", "--repo", REPO, "--workflow", "firmware.yml", "--branch", tag,
        "--limit", "1", "--json", "status,url,headSha", "--jq",
        'if length == 0 then "Workflow not yet visible" else .[0] end')


if __name__ == "__main__":
    try:
        main()
    except (subprocess.CalledProcessError, OSError) as exc:
        sys.exit(str(exc))
