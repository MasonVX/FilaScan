"""Offline release integration tests with a local bare origin and no GitHub credentials."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import release


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        self.work = root / "work"
        self.work.mkdir()
        source = Path(__file__).resolve().parents[1]
        self.addCleanup(os.chdir, Path.cwd())
        os.chdir(self.work)
        # Never inherit the caller's repository, index or remote configuration.
        env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        env.update(GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1",
                   PATH=str(root) + os.pathsep + env["PATH"])
        env_patch = patch.dict(os.environ, env, clear=True)
        env_patch.start()
        self.addCleanup(env_patch.stop)
        self.git("init", "--bare", "-q", str(root / "origin"))
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.email", "test@example.com")
        self.git("config", "user.name", "Test")
        self.git("remote", "add", "origin", str(root / "origin"))
        for name in ("cliff.toml", "scripts/release.sh", "scripts/release.py",
                     "scripts/release-preflight.sh", "scripts/legacy-beta-notes.txt"):
            Path(name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(source / name, name)
        Path(".github/releases").mkdir(parents=True)
        Path("core").mkdir()
        for file in ("core/Cargo.toml", "core/Cargo.lock"):
            Path(file).write_text('name = "FilaScan"\nversion = "0.2.11"\n')
        Path("CHANGELOG.md").write_text("# Changelog\n\n## 0.2.11 - 2026-01-01\n")
        Path(".gitignore").write_text("build/\n")
        self.stub(root / "gh", 'echo "$@" >> ../gh.log')
        self.stub(root / "brew", "echo .")
        self.stub(root / "cargo", "exit 0")
        Path("scripts/test_web_installer.py").write_text(
            "import unittest\nclass Stub(unittest.TestCase):\n    def test_run(self): pass\n"
        )
        self.stub(root / "sleep", "exit 0")
        self.stub(Path("scripts/test-simulator.sh"), "exit 0")
        self.stub(Path("scripts/build-firmware.sh"), """test ! -f ../fail || exit 1
mkdir -p build
git rev-parse HEAD | sed 's/^/git_commit=/' >build/build-info.txt
sed -n 's/^version = "\\(.*\\)"/firmware_version=\\1/p' core/Cargo.toml >>build/build-info.txt
(cd build && shasum -a 256 build-info.txt > SHA256SUMS)""")
        self.git("add", ".")
        self.commit("chore: baseline")
        self.git("tag", "filascan-v0.2.11")
        self.git("branch", "beta")
        self.git("push", "-q", "origin", "main", "beta", "--tags")

    @staticmethod
    def stub(path, body):
        path.write_text("#!/bin/sh\nset -e\n" + body + "\n")
        path.chmod(0o755)

    @staticmethod
    def git(*args):
        return subprocess.check_output(["git", *args], text=True).strip()

    def commit(self, msg):
        self.git("commit", "-q", "--allow-empty", "-m", msg)

    def cli(self, *args, ok=True):
        result = subprocess.run(["./scripts/release.sh", *args], capture_output=True, text=True)
        self.assertEqual(result.returncode == 0, ok, result.stdout + result.stderr)
        return result.stdout + result.stderr

    def test_numeric_ranges_and_promotion(self):
        self.git("switch", "-q", "beta")
        self.commit("Old release before Conventional Commits")
        self.git("tag", "filascan-v0.3.0-beta.10")
        self.git("push", "-q", "origin", "refs/tags/filascan-v0.3.0-beta.10")
        self.commit("fix(nfc): preserve tags")
        self.commit("test: hidden scaffolding")
        old = self.git("rev-parse", "HEAD")
        preview = self.cli("beta", "--dry-run")
        self.assertIn("0.3.0-beta.11", preview)
        self.assertIn("Preserve tags", preview)
        self.assertNotIn("hidden scaffolding", preview)
        self.assertNotIn("0.4.2+", preview)
        self.assertEqual(self.git("rev-parse", "HEAD"), old)
        self.assertEqual(self.git("status", "--porcelain"), "")
        self.cli("beta")
        self.assertEqual(self.git("cat-file", "-t", "filascan-v0.3.0-beta.11"), "tag")
        self.commit("feat(ui): open details")
        self.commit("refactor!: remove obsolete API")
        self.assertNotIn("Preserve tags", self.cli("beta", "--dry-run"))
        self.cli("stable", ok=False)
        self.git("push", "-q", "origin", "HEAD:main")
        self.cli("stable")
        notes = Path(".github/releases/filascan-v0.3.0.md").read_text()
        for item in ("Breaking changes", "Remove obsolete API", "Open details", "Preserve tags", "0.4.2+"):
            self.assertEqual(notes.count(item), 1)
        self.assertNotIn("publish FilaScan", notes)
        self.assertEqual(self.git("rev-parse", "origin/main"), self.git("rev-parse", "filascan-v0.3.0^{}"))
        self.assertEqual(Path("../gh.log").read_text().count("run list"), 2)
        self.commit("fix: display the new status")
        cycle = self.cli("beta", "--dry-run")
        self.assertIn("0.3.1-beta.1", cycle)
        self.assertIn("Display the new status", cycle)
        self.assertNotIn("0.4.2+", cycle)
        self.assertNotIn("Preserve tags", cycle)

    def test_no_empty_dirty_or_failed_publication(self):
        self.commit("ci: update tools")
        self.cli("beta", ok=False)
        self.commit("perf: reduce traffic")
        Path("../fail").touch()
        Path("scratch").touch()
        self.cli("beta", ok=False)
        Path("scratch").unlink()
        old = self.git("rev-parse", "origin/beta")
        self.cli("beta", "--version", "0.4.0", ok=False)
        self.assertEqual(self.git("rev-parse", "origin/beta"), old)
        self.assertFalse(self.git("tag", "-l", "*beta*"))
        Path("../fail").unlink()
        self.cli("beta", "--version", "0.4.0")
        self.assertIn("Reduce traffic", Path(".github/releases/filascan-v0.4.0-beta.1.md").read_text())
        self.assertEqual(Path("CHANGELOG.md").read_text().count("## 0.4.0-beta.1 -"), 1)

    def test_atomic_push_cannot_publish_half_a_release(self):
        self.commit("fix: handle interrupted writes")
        self.stub(Path("../origin/hooks/update"), 'test "$1" != refs/heads/beta')
        previous = self.git("rev-parse", "origin/beta")
        self.cli("beta", ok=False)
        self.assertEqual(self.git("rev-parse", "origin/beta"), previous)
        self.assertFalse(self.git("ls-remote", "origin", "refs/tags/*beta*"))
        self.assertFalse(Path("../gh.log").exists())

    def test_unpublished_local_tag_blocks_another_release(self):
        self.git("tag", "filascan-v0.3.0-beta.1")
        self.commit("fix: recover a write")
        self.assertIn("tags differ", self.cli("beta", ok=False))
        self.assertFalse(self.git("ls-remote", "origin", "refs/tags/*beta*"))

    def test_version_selection(self):
        tags = ["filascan-v0.2.11", "filascan-v0.3.0-beta.9", "filascan-v0.3.0-beta.10", "v99"]
        self.assertEqual(release.next_version("stable", tags, tags[:1]), ("0.2.12", tags[0]))
        self.assertEqual(release.next_version("stable", tags, tags, "1.0.0"), ("1.0.0", tags[0]))
        with self.assertRaises(SystemExit):
            release.next_version("stable", tags, tags[:2], "1.0.0")
        self.assertEqual(release.next_version("beta", tags, tags), ("0.3.0-beta.11", tags[2]))
        with self.assertRaises(SystemExit):
            release.next_version("stable", tags, tags[:2])
        with self.assertRaises(SystemExit):
            release.next_version("stable", tags, tags, "0.2.12")
        with self.assertRaises(SystemExit):
            release.next_version("stable", tags, tags, "0.2.11")
