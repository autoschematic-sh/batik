#!/usr/bin/env python3
"""Fetch a pinned official Autoschematic release, verifying it before extraction."""
import argparse
import hashlib
from pathlib import Path
import re
import tarfile
import tempfile
import urllib.request


def fetch(version, target, sha256, output):
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError("Version must be major.minor.patch")
    if target not in {"x86_64-unknown-linux-gnu", "x86_64-apple-darwin", "aarch64-apple-darwin"}:
        raise ValueError("Unsupported upstream target; Windows is blocked by Autoschematic's Unix transport")
    if not re.fullmatch(r"[a-fA-F0-9]{64}", sha256):
        raise ValueError("An independently verified SHA-256 is required for the pinned runtime")
    url = f"https://github.com/autoschematic-sh/autoschematic/releases/download/v{version}/autoschematic-{version}-{target}.tar.gz"
    with tempfile.TemporaryDirectory(prefix="batik-runtime-") as temp:
        archive = Path(temp) / "runtime.tar.gz"
        with urllib.request.urlopen(url, timeout=120) as response, archive.open("wb") as out:
            while chunk := response.read(1024 * 1024):
                out.write(chunk)
        with archive.open("rb") as stream:
            actual = hashlib.file_digest(stream, "sha256").hexdigest()
        if actual != sha256.lower():
            raise ValueError("Autoschematic archive checksum mismatch")
        extracted = Path(temp) / "extracted"
        with tarfile.open(archive) as tar:
            tar.extractall(extracted, filter="data")
        # Do not install partial or mismatched upstream bundles.
        for filename in ("autoschematic", "autoschematic-lsp", "LICENSE"):
            if not (extracted / filename).is_file():
                raise ValueError(f"Upstream archive is missing {filename}")
        import shutil
        shutil.copytree(extracted, output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True)
    parser.add_argument("--target", required=True)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    fetch(args.version, args.target, args.sha256, args.output)
