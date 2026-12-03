#!/usr/bin/env python3
"""Create website release metadata from the actual, final packaged artifacts."""
import argparse
import hashlib
import json
from pathlib import Path
from urllib.parse import urlsplit

ARTIFACTS = {
    "linux-x86_64": "Batik-linux-x86_64.AppImage",
    "macos-universal": "Batik-macos-universal.dmg",
    "windows-x86_64": "Batik-windows-x86_64-setup.exe",
}


def manifest(version, base_url, artifacts):
    url = urlsplit(base_url)
    if url.scheme != "https" or not url.netloc or url.query or url.fragment or url.username or url.password:
        raise ValueError("Use an HTTPS release directory URL without credentials, query, or fragment")
    downloads = []
    for platform, name in ARTIFACTS.items():
        artifact = artifacts / name
        if artifact.is_file():
            with artifact.open("rb") as stream:
                digest = hashlib.file_digest(stream, "sha256").hexdigest()
            downloads.append({"platform": platform, "url": f"{base_url.rstrip('/')}/{name}", "sha256": digest})
    if not downloads:
        raise ValueError("No packaged Batik release artifacts found")
    return {"version": version, "downloads": downloads}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True)
    parser.add_argument("--base-url", required=True)
    parser.add_argument("--artifacts", type=Path, required=True)
    parser.add_argument("--output", type=Path, default=Path("website/releases.json"))
    args = parser.parse_args()
    data = manifest(args.version, args.base_url, args.artifacts)
    args.output.write_text(json.dumps(data, indent=2) + "\n")
