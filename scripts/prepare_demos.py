"""Publish the tested release demos alongside the installer (Python 3.12+)."""
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory


def channels(stable_tag, beta_tag):
    stable = re.fullmatch(r"filascan-v(\d+\.\d+\.\d+)", stable_tag)
    beta = re.fullmatch(r"filascan-v(\d+\.\d+\.\d+)-beta\.[1-9]\d*", beta_tag)
    if not stable or (beta_tag and not beta):
        raise ValueError("Invalid demo release tag")
    versions = {"stable": stable[1]}
    # A prerelease of the stable version is always older than that release.
    if beta and tuple(map(int, beta[1].split("."))) > tuple(map(int, stable[1].split("."))):
        versions["beta"] = beta_tag.removeprefix("filascan-v")
    return versions


def install(archive, dest, channel, versions):
    with tarfile.open(archive, "r:gz") as bundle:
        bundle.extractall(dest, filter="data")
    if (dest / "version.txt").read_text().strip() != versions[channel]:
        raise ValueError("Demo does not match release")
    for item in ("pkg/filascan_bg.wasm", "pkg/filascan.js", "wasm.js", "demo.js", "demo.css", "display.js"):
        if not (dest / item).stat().st_size:
            raise ValueError(f"Empty demo asset: {item}")
    index = dest / "index.html"
    html = index.read_text()
    if html.count("</body>") != 1:
        raise ValueError("Missing demo body")
    attributes = " ".join(f'data-{key}="{value}"' for key, value in versions.items())
    root = "../" if channel == "stable" else "../../"
    script = f'<script src="{root}demo-channels.js" data-channel="{channel}" {attributes}></script>'
    index.write_text(html.replace("</body>", script + "\n</body>"))


def publish(dest, versions, download):
    for channel, version in versions.items():
        install(download(version), dest if channel == "stable" else dest / "beta", channel, versions)
    if "beta" not in versions:
        (dest / "beta").mkdir(exist_ok=True)
        (dest / "beta/index.html").write_text(
            '<!doctype html><meta charset="utf-8"><title>Spool Scanner</title>'
            '<script>location.replace("../" + location.search + location.hash)</script>'
            '<a href="../">Stable demo</a>\n'
        )


if __name__ == "__main__":
    with TemporaryDirectory() as tmp:
        def download(version):
            name = f"FilaScan-{version}-demo.tar.gz"
            subprocess.run(["gh", "release", "download", f"filascan-v{version}",
                            "--repo", os.environ["GITHUB_REPOSITORY"], "--pattern", name,
                            "--dir", tmp], check=True)
            return Path(tmp) / name

        publish(Path("public/demo"), channels(*sys.argv[1:]), download)
