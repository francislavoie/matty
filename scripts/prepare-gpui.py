#!/usr/bin/env python3
"""Materialize Matty's pinned GPUI in one shallow fetch, and the crates.io
crates Matty patches (gpui-base, cosmic-text, fontdb, syntect, onig_sys,
wgpu-hal and zbus), and unpack Blood PDF, which shows PDFs. Warm runs work
offline."""
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
from time import time_ns
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
PATCHES = ROOT / "patches/gpui"
TARGET = ROOT / "vendor/gpui"
# The crates.io crates with patches in patches/<name>: GPUI Kit's text crate,
# where Kit has no option for what Matty needs, the text library GPUI uses on
# Linux and the web, what finds the fonts for it, the code highlighter, the
# regular expression library it runs on, what talks to the graphics driver on
# Linux and the web, and D-Bus on Linux. The [patch] in Cargo.toml drops each
# from Cargo.lock, so the checksum of the version Matty patches is kept here.
CRATES = {
    "cosmic-text": {
        "0.19.0": "be17b688510d934ce13f48a2beba700e11583e281e0fda99c22bb256a14eda73",
    },
    "fontdb": {
        "0.23.0": "457e789b3d1202543297a350643cf459f836cade38934e7a4cf6a39e7cde2905",
    },
    "gpui-base": {
        "1.1.0": "3de2f30a2c48143ede7656e7aab45684e39734f2f9eb087f4df2c71ac520c594",
    },
    "onig_sys": {
        "69.9.3": "1e68317604e77e53b85896388e1a803c1d21b74c899ec9e5e1112db90735edd7",
    },
    "syntect": {
        "5.3.0": "656b45c05d95a5704399aeef6bd0ddec7b2b3531b7c9e900abbf7c4d2190c925",
    },
    "wgpu-hal": {
        "31.0.1": "97ba5a341557bbb85a670e1f710ea500d069013d4add5b23eea7548a3755e2db",
    },
    "zbus": {
        "5.19.0": "5db4be7c075cb421e4b7ee645541604239bd243ba7c357511f4ff3a74b555907",
    },
}
# Blood PDF's Rust crates, as source, with the crate they change
# (hayro-interpret). Cargo.toml depends on them by path.
BLOOD_PDF = {
    "version": "0.0.6",
    "url": "https://github.com/karyalabs/blood-pdf/releases/download/rust-v0.0.6/blood-pdf-rust-0.0.6.tar.xz",
    "sha256": "6126983df3629675612ebb494ad09914b787e854e9ce71326715595bd7395f2b",
}


def git(folder, *args, env=None):
    return subprocess.check_output(
        ["git", "-C", folder, "-c", "core.autocrlf=false", *args], env=env, text=True
    ).strip()


def keep_times(folder, name, content):
    """Give the freshly written vendor/`name` the file times it had before, if
    `content` is what it held last. CI clears vendor/ before each job but
    keeps target/, and cargo goes by file times: new ones made it build GPUI,
    and all that uses it, on every run. On GitHub's machines the times are in
    MATTY_VENDOR_TIMES (.github/actions/build-cache)."""
    times = Path(os.environ.get("MATTY_VENDOR_TIMES") or ROOT / "target")
    stamp_file = times / f"{name}.times"
    try:
        kept, time = stamp_file.read_text().split()
        time = int(time)
    except (OSError, ValueError):
        kept, time = None, 0
    if kept != content:
        time = time_ns()
        stamp_file.parent.mkdir(parents=True, exist_ok=True)
        stamp_file.write_text(f"{content} {time}")
    for parent, folders, files in os.walk(folder):
        if ".git" in folders:
            folders.remove(".git")
        for file in (Path(parent) / file for file in files):
            if not file.is_symlink():
                os.utime(file, ns=(time, time))


def prepare():
    spec = json.loads((PATCHES / "series.json").read_text())
    files = [PATCHES / name for name in spec["patches"]]
    TARGET.parent.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=TARGET.parent) as tmp:
        repo = TARGET if TARGET.exists() else Path(tmp) / "source"
        if repo == TARGET:
            if repo.is_symlink() or not (repo / ".git").is_dir():
                raise SystemExit(f"Move the existing {repo} aside before preparing GPUI")
            if subprocess.run(["git", "-C", repo, "cat-file", "-e", spec["commit"]],
                              stderr=subprocess.DEVNULL).returncode:
                raise SystemExit(f"GPUI's pinned commit changed. Move {repo} aside and run this script again.")
        else:
            repo.mkdir()
            git(repo, "init", "-q")
            git(repo, "fetch", "--depth=1", "--no-tags", spec["upstream"], spec["commit"])
            git(repo, "update-ref", "HEAD", spec["commit"])
        # Use a private index, including on warm runs. Never patch a developer's edits.
        env = dict(os.environ, GIT_INDEX_FILE=str(Path(tmp) / "index"))
        git(repo, "read-tree", spec["commit"], env=env)
        git(repo, "apply", "--cached", "--whitespace=error", *files, env=env)
        tree = git(repo, "write-tree", env=env)
        if tree != spec["tree"]:
            raise SystemExit(f"Unexpected patched GPUI tree {tree}, expected {spec['tree']}")
        if repo == TARGET:
            if (git(repo, "write-tree") != tree or git(repo, "diff", "--name-only") or
                    git(repo, "ls-files", "--others", "--exclude-standard")):
                raise SystemExit(f"GPUI changed. Move {repo} aside and run this script again.")
        else:
            git(repo, "read-tree", tree)
            git(repo, "checkout-index", "--all", "--index")
            keep_times(repo, "gpui", tree)
            repo.rename(TARGET)
    print("GPUI", tree)


def extract(data, folder):
    with tarfile.open(fileobj=io.BytesIO(data)) as archive:
        try:
            archive.extractall(folder, filter="data")
        except TypeError:  # Python before 3.12
            archive.extractall(folder)


def prepare_blood_pdf():
    """Unpack Blood PDF as pinned above, unless it is there already."""
    target = ROOT / "vendor/blood-pdf"
    stamp_file = target / ".matty-stamp"
    version, stamp = BLOOD_PDF["version"], BLOOD_PDF["sha256"]
    if not (stamp_file.exists() and stamp_file.read_text() == stamp):
        data = urllib.request.urlopen(BLOOD_PDF["url"]).read()
        if hashlib.sha256(data).hexdigest() != stamp:
            raise SystemExit(f"Blood PDF {version} does not match its pinned checksum")
        with tempfile.TemporaryDirectory(dir=target.parent) as tmp:
            extract(data, tmp)
            source = Path(tmp) / f"blood-pdf-{version}"
            # It has a style of its own, and `cargo fmt --all` goes into path
            # dependencies.
            (source / "rustfmt.toml").write_text("disable_all_formatting = true\n")
            (source / ".matty-stamp").write_text(stamp)
            if target.exists():
                shutil.rmtree(target)
            keep_times(source, "blood-pdf", stamp)
            source.rename(target)
    print("Blood PDF", version)


def prepare_crate(name, checksums):
    """Unpack crate `name` at the version Cargo.lock pins, check it, then
    apply patches/`name` in order. A stamp of the crate and the patches
    lets a warm run skip the download."""
    target = ROOT / "vendor" / name
    lock = (ROOT / "Cargo.lock").read_text()
    # The oldest, where the lockfile has several: zbus 6 needs no patch.
    version = lock.split(f'name = "{name}"\nversion = "', 1)[1].split('"', 1)[0]
    patches = sorted((ROOT / "patches" / name).glob("*.patch"))
    stamp = hashlib.sha256(version.encode())
    for patch in patches:
        stamp.update(patch.read_bytes())
    stamp = stamp.hexdigest()
    stamp_file = target / ".matty-stamp"
    if stamp_file.exists() and stamp_file.read_text() == stamp:
        print(name, version, "patched")
        return
    url = f"https://static.crates.io/crates/{name}/{name}-{version}.crate"
    data = urllib.request.urlopen(url).read()
    if hashlib.sha256(data).hexdigest() != checksums.get(version):
        raise SystemExit(f"{name} {version} does not match its pinned checksum")
    target.parent.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target.parent) as tmp:
        extract(data, tmp)
        source = Path(tmp) / f"{name}-{version}"
        # Outside any repository: inside Matty's, `git apply` would read the
        # paths as the repository's and skip them without an error.
        env = dict(os.environ, GIT_CEILING_DIRECTORIES=str(Path(tmp)))
        for patch in patches:
            subprocess.check_call(
                ["git", "-c", "core.autocrlf=false", "apply", str(patch)],
                cwd=source,
                env=env,
            )
            subprocess.check_call(
                ["git", "apply", "--reverse", "--check", str(patch)], cwd=source, env=env
            )
        (source / ".matty-stamp").write_text(stamp)
        if target.exists():
            shutil.rmtree(target)
        keep_times(source, name, stamp)
        source.rename(target)
    print(name, version, "patched")


if __name__ == "__main__":
    prepare()
    for name, checksums in CRATES.items():
        prepare_crate(name, checksums)
    prepare_blood_pdf()
