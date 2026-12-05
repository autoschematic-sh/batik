#!/usr/bin/env python3
"""Combine the Mach-O files in the two official Neovim distributions."""
import argparse
from pathlib import Path
import shutil
import subprocess


def combine(x64, arm64, output):
    x64_files = {path.relative_to(x64) for path in x64.rglob("*")}
    arm64_files = {path.relative_to(arm64) for path in arm64.rglob("*")}
    if x64_files != arm64_files:
        raise ValueError(f"Neovim releases contain different paths: {sorted(x64_files ^ arm64_files)}")
    shutil.copytree(x64, output, symlinks=True)
    for path in sorted(x64_files):
        source, other = x64 / path, arm64 / path
        if source.is_symlink():
            if not other.is_symlink() or source.readlink() != other.readlink():
                raise ValueError(f"Different Neovim symlink targets: {path}")
            continue
        if not source.is_file():
            continue
        if "Mach-O" in subprocess.check_output(["file", "-b", source], text=True):
            destination = output / path
            subprocess.run(["lipo", source, other, "-create", "-output", destination], check=True)
            shutil.copymode(source, destination)
            subprocess.run(["lipo", destination, "-verify_arch", "x86_64", "arm64"], check=True)
        elif source.read_bytes() != other.read_bytes():
            raise ValueError(f"Neovim runtime data differs across architectures: {path}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("x64", type=Path)
    parser.add_argument("arm64", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    combine(args.x64, args.arm64, args.output)
