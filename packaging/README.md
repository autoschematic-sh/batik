Batik's end-user formats are `Batik-linux-x86_64.AppImage`, `Batik-macos-universal.dmg`, and `Batik-windows-x86_64-setup.exe`. Connectors stay outside these bundles and use the Autoschematic catalogue.

The manual **Desktop builds** GitHub workflow builds Linux x86_64 and both macOS architectures. macOS uses `getmac` as in `4limb-taiko`. Its uploaded binaries are intermediate packaging inputs. Native Windows compilation is blocked by the Unix socket transport in `autoschematic-core` 0.14.2; the installer definition is prepared for a portable upstream version.

Build Batik with `cargo build --release --locked`. Packaging scripts need Python 3.12 or later. The release profile optimizes for size, uses thin LTO and one codegen unit, and removes debug information. Avoid `target-cpu=native`, which would limit the machines that can run a release.

Fetch the CLI and LSP from an official, pinned GitHub release. Both are currently in the CLI's archive. The fetcher requires an independently verified archive SHA-256 and verifies it before extraction:

```sh
python3 scripts/fetch-runtime.py \
  --version 0.14.8 \
  --target x86_64-unknown-linux-gnu \
  --sha256 "$AUTOSCHEMATIC_ARCHIVE_SHA256" \
  --output dist/runtime
```

Use `x86_64-apple-darwin` and `aarch64-apple-darwin` for the two macOS helper archives. Put `batik`, `autoschematic`, and `autoschematic-lsp` for each architecture into separate input directories, then combine them on macOS:

```sh
bash scripts/universal-macos.sh dist/x86_64 dist/arm64 dist/universal
```

Package on the destination OS, with Qt deployment tools on `PATH` and a directory of the bundled components' license notices:

```sh
python3 scripts/package-release.py \
  --platform linux-x86_64 --version 0.1.0 \
  --binary target/release/batik \
  --autoschematic dist/runtime/autoschematic \
  --lsp dist/runtime/autoschematic-lsp \
  --licenses /path/to/bundled-notices \
  --output dist/package
```

Use `--stage-only` to inspect the directory structure without invoking platform tools. Each invocation needs a fresh output directory; it refuses to merge with an old bundle. For Linux, install `linuxdeploy` with its Qt and AppImage plugins; `QML_SOURCES_PATHS` is set to the embedded QML sources. linuxdeploy generates the AppRun launcher and its Qt environment hooks. For Windows, install `windeployqt` and Inno Setup 6 with `ISCC.exe` on `PATH`. The Windows installer is per user and includes an uninstaller.

For macOS, use the three universal binaries and `--platform macos-universal`. Import the Developer ID Application certificate into the build runner's keychain. Create a notarytool profile interactively with `xcrun notarytool store-credentials batik-release`. Set `APPLE_SIGNING_IDENTITY` to the certificate identity and `BATIK_NOTARY_PROFILE=batik-release`. The package script deploys Qt, signs all embedded Mach-O helpers and libraries before their enclosing bundles, submits and waits for acceptance, staples and validates the app, and then creates, signs, notarizes and staples the DMG. Ad-hoc signing is rejected. Failed notarization never produces an advertised release.

`--neovim` can stage a Neovim distribution containing `bin/` and `share/`. It must have the destination architecture and its own runtime dependencies; packaging that optional runtime across platforms still needs validation. Without it, Batik finds a system Neovim or uses its built-in preview. Batik locates its bundled CLI/LSP beside its executable even when launched from Finder or a desktop shortcut.

The packager writes a SHA-256 sidecar after the final artifact is complete. Generate website metadata from these final bytes with `scripts/download-manifest.py`; see `website/README.md`. Publishing releases and deploying the landing page require their own configured destinations.

Local checks:

```sh
python3 -m unittest discover -s scripts/tests
node --test tests/download.test.mjs
```
