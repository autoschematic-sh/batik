#!/usr/bin/env python3
"""Stage an app with Qt and bundled Autoschematic helpers, then package it.

Run on the destination OS. No connector packages are included in the bundle.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def run(*args, **kwargs):
    subprocess.run([str(arg) for arg in args], check=True, **kwargs)


def copy_binary(source, destination):
    if not source.is_file():
        raise ValueError(f"Missing release binary: {source}")
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(source, destination)
    destination.chmod(0o755)


def stage(args):
    windows = args.platform == "windows-x86_64"
    mac = args.platform == "macos-universal"
    suffix = ".exe" if windows else ""
    stage_dir = args.output / ("Batik.app" if mac else "Batik.AppDir" if not windows else "Batik")
    # Refuse to remove arbitrary output trees or mix an old bundle with a new one.
    stage_dir.mkdir(parents=True, exist_ok=False)
    bindir = stage_dir / ("Contents/MacOS" if mac else "usr/bin" if not windows else "bin")
    for name, source in [("batik", args.binary), ("autoschematic", args.autoschematic), ("autoschematic-lsp", args.lsp)]:
        copy_binary(source, bindir / (name + suffix))
    if args.neovim:
        shutil.copytree(args.neovim, bindir / "nvim", symlinks=True)
    resources = stage_dir / ("Contents/Resources" if mac else "usr/share/batik" if not windows else "share")
    resources.mkdir(parents=True, exist_ok=True)
    shutil.copytree(args.licenses, resources / "licenses")
    (resources / "bundle.json").write_text(json.dumps({
        "version": args.version, "platform": args.platform,
        "helpers": ["autoschematic", "autoschematic-lsp"],
        "connectors": "https://autoschematic.sh/catalogue/",
    }, indent=2) + "\n")
    if mac:
        with (stage_dir / "Contents/Info.plist").open("wb") as out:
            plistlib.dump({
                "CFBundleName": "Batik", "CFBundleDisplayName": "Batik",
                "CFBundleExecutable": "batik", "CFBundleIdentifier": args.bundle_id,
                "CFBundlePackageType": "APPL", "CFBundleShortVersionString": args.version,
                "CFBundleVersion": args.version, "LSMinimumSystemVersion": "13.0",
                "NSHighResolutionCapable": True,
            }, out)
    elif not windows:
        shutil.copy2(ROOT / "packaging/batik.desktop", stage_dir / "batik.desktop")
        shutil.copy2(ROOT / "packaging/batik.svg", stage_dir / "batik.svg")
    return stage_dir, bindir


def package(args, bundle, bindir):
    env = os.environ.copy()
    if args.platform == "linux-x86_64":
        env.update({"QML_SOURCES_PATHS": str(ROOT / "ui"), "OUTPUT": str(args.output / "Batik-linux-x86_64.AppImage"), "ARCH": "x86_64"})
        command = [
            "linuxdeploy", "--appdir", bundle, "--plugin", "qt", "--output", "appimage",
            "--desktop-file", ROOT / "packaging/batik.desktop",
            "--icon-file", ROOT / "packaging/batik.svg",
        ]
        for binary in ("batik", "autoschematic", "autoschematic-lsp"):
            command.extend(["--executable", bindir / binary])
        run(*command, env=env)
        artifact = Path(env["OUTPUT"])
    elif args.platform == "macos-universal":
        # Every executable in the all-in-one app must support both architectures.
        for name in ("batik", "autoschematic", "autoschematic-lsp"):
            run("lipo", bindir / name, "-verify_arch", "x86_64", "arm64")
        run("macdeployqt", bundle, f"-qmldir={ROOT / 'ui'}", "-always-overwrite",
            f"-executable={bindir / 'autoschematic'}", f"-executable={bindir / 'autoschematic-lsp'}")
        # Signing is mandatory: no unsigned/ad-hoc release path.
        run("bash", ROOT / "scripts/sign-notarize-macos.sh", bundle)
        artifact = args.output / "Batik-macos-universal.dmg"
        run("hdiutil", "create", "-volname", "Batik", "-srcfolder", bundle, "-format", "UDZO", artifact)
        run("codesign", "--force", "--timestamp", "--sign", os.environ["APPLE_SIGNING_IDENTITY"], artifact)
        notarization = json.loads(subprocess.check_output([
            "xcrun", "notarytool", "submit", str(artifact), "--keychain-profile",
            os.environ["BATIK_NOTARY_PROFILE"], "--wait", "--output-format", "json",
        ]))
        if notarization.get("status") != "Accepted":
            raise ValueError(f"DMG notarization failed: {notarization.get('id')}: {notarization.get('status')}")
        run("xcrun", "stapler", "staple", artifact)
        run("xcrun", "stapler", "validate", artifact)
    else:
        run("windeployqt", "--release", "--qmldir", ROOT / "ui", bindir / "batik.exe")
        artifact = args.output / "Batik-windows-x86_64-setup.exe"
        run("ISCC.exe", f"/DStageDir={bundle}", f"/DOutputDir={args.output}", f"/DAppVersion={args.version}", ROOT / "packaging/windows.iss")
    if not artifact.is_file():
        raise ValueError(f"Packager did not create {artifact}")
    with artifact.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    artifact.with_name(artifact.name + ".sha256").write_text(f"{digest}  {artifact.name}\n")
    print(artifact)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--platform", required=True, choices=["linux-x86_64", "macos-universal", "windows-x86_64"])
    parser.add_argument("--version", required=True)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--autoschematic", type=Path, required=True)
    parser.add_argument("--lsp", type=Path, required=True)
    parser.add_argument("--licenses", type=Path, required=True)
    parser.add_argument("--neovim", type=Path, help="Optional Neovim distribution with bin/ and share/ directories")
    parser.add_argument("--output", type=Path, default=ROOT / "dist")
    parser.add_argument("--bundle-id", default="sh.autoschematic.batik")
    parser.add_argument("--stage-only", action="store_true", help="Prepare a bundle for inspection without invoking platform deployment tools")
    args = parser.parse_args()
    if not re.fullmatch(r"\d+\.\d+\.\d+", args.version):
        parser.error("--version must be a numeric major.minor.patch version")
    args.output = args.output.resolve()
    for name in ("binary", "autoschematic", "lsp", "licenses", "neovim"):
        value = getattr(args, name)
        if value is not None:
            setattr(args, name, value.resolve())
    if not args.licenses.is_dir() or not any(args.licenses.iterdir()):
        parser.error("--licenses must contain the notices for bundled components")
    for name in ("binary", "autoschematic", "lsp"):
        if not getattr(args, name).is_file():
            parser.error(f"--{name} must name an existing executable")
    if args.neovim and not (args.neovim / "bin" / ("nvim.exe" if args.platform.startswith("windows") else "nvim")).is_file():
        parser.error("--neovim must contain bin/nvim (or bin/nvim.exe)")
    if not args.stage_only:
        host = {"linux-x86_64": "linux", "macos-universal": "darwin", "windows-x86_64": "win32"}[args.platform]
        if not sys.platform.startswith(host):
            parser.error(f"Package {args.platform} on its native OS, or use --stage-only")
    bundle, bindir = stage(args)
    if args.stage_only:
        print(bundle)
    else:
        package(args, bundle, bindir)


if __name__ == "__main__":
    main()
