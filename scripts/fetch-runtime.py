#!/usr/bin/env python3
"""Fetch and verify the pinned Autoschematic and Neovim release archives."""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import shutil
import tarfile
import tempfile
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parents[1]
RUNTIMES = json.loads((ROOT / "packaging/runtime-assets.json").read_text())


def download(url, sha256, path):
    if not re.fullmatch(r"[a-fA-F0-9]{64}", sha256):
        raise ValueError("A SHA-256 checksum is required")
    with urllib.request.urlopen(url, timeout=120) as response, path.open("wb") as out:
        shutil.copyfileobj(response, out)
    with path.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != sha256.lower():
            raise ValueError(f"Archive checksum mismatch for {url}")


def extract(archive, output):
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as source:
            for entry in source.infolist():
                path = PurePosixPath(entry.filename)
                if path.is_absolute() or ".." in path.parts or ":" in entry.filename or "\\" in entry.filename:
                    raise ValueError(f"Invalid archive path: {entry.filename}")
            source.extractall(output)
    else:
        with tarfile.open(archive) as source:
            source.extractall(output, filter="data")


def fetch(version, target, sha256, output):
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError("Version must be major.minor.patch")
    if target not in RUNTIMES["targets"]:
        raise ValueError(f"Unsupported upstream target: {target}")
    windows = target.endswith("windows-msvc")
    extension = "zip" if windows else "tar.gz"
    suffix = ".exe" if windows else ""
    name = f"autoschematic-{version}-{target}.{extension}"
    url = f"https://github.com/autoschematic-sh/autoschematic/releases/download/v{version}/{name}"
    with tempfile.TemporaryDirectory(prefix="batik-runtime-") as temp:
        archive = Path(temp) / name
        download(url, sha256, archive)
        extracted = Path(temp) / "extracted"
        extract(archive, extracted)
        for filename in (f"autoschematic{suffix}", f"autoschematic-lsp{suffix}", "LICENSE"):
            if not (extracted / filename).is_file():
                raise ValueError(f"Upstream archive is missing {filename}")
        shutil.copytree(extracted, output)


def fetch_neovim(target, output):
    name, checksum = RUNTIMES["targets"][target]["neovim"]
    version = RUNTIMES["neovim"]
    url = f"https://github.com/neovim/neovim/releases/download/v{version}/{name}"
    with tempfile.TemporaryDirectory(prefix="batik-neovim-") as temp:
        archive = Path(temp) / name
        download(url, checksum, archive)
        extracted = Path(temp) / "extracted"
        extract(archive, extracted)
        windows = target.endswith("windows-msvc")
        executable = "nvim.exe" if windows else "nvim"
        root = extracted / name.removesuffix(".zip").removesuffix(".tar.gz")
        if not (root / "bin" / executable).is_file() or not (root / "share/nvim/runtime").is_dir():
            raise ValueError(f"Incomplete Neovim runtime in {name}")
        shutil.copytree(root, output, symlinks=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", default=RUNTIMES["autoschematic"])
    parser.add_argument("--target", required=True, choices=RUNTIMES["targets"])
    parser.add_argument("--sha256")
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--with-neovim", action="store_true")
    args = parser.parse_args()
    checksum = args.sha256
    if checksum is None and args.version == RUNTIMES["autoschematic"]:
        checksum = RUNTIMES["targets"][args.target]["autoschematic"]
    if checksum is None:
        parser.error("--sha256 is required for a non-default Autoschematic version")
    fetch(args.version, args.target, checksum, args.output)
    if args.with_neovim:
        fetch_neovim(args.target, args.output / "neovim")
