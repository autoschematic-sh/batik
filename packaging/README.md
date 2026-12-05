Batik ships a Linux x86_64 AppImage, a universal macOS DMG, and a per-user Windows x86_64 installer. The bundles include Autoschematic 0.14.9, its language server and Neovim 0.12.7. Connectors are installed separately.

## Build and publish

Run **Desktop release builds** from GitHub Actions on the release commit. It builds all three installers on their native hosts and uploads the finished artifacts and SHA-256 sidecars. Download the artifacts from the successful run into one directory, verify the sidecars, and publish them together under the version tag on the same commit. Generate the batik.sh manifest from the published bytes with `scripts/download-manifest.py`. See [website/README.md](../website/README.md).

The macOS job uses these encrypted Actions secrets. The job imports the Developer ID Application certificate and App Store Connect API key into a temporary keychain. It signs the application and nested executables, submits the application and disk image to Apple, and staples and validates both.

- `BATIK_APPLE_CERTIFICATE` for the base64-encoded PKCS#12 container
- `BATIK_APPLE_CERTIFICATE_PASSWORD` for the container password
- `BATIK_APPLE_API_KEY` for the Apple API private key
- `BATIK_APPLE_API_KEY_ID` and `BATIK_APPLE_API_ISSUER` for the Apple API identifiers

## Local staging

Download pinned runtimes and build Batik with the native Qt 6.10 toolchain. `packaging/runtime-assets.json` pins all four Autoschematic and Neovim archives to their SHA-256 digests.

```sh
cargo build --release --locked
python3 scripts/fetch-runtime.py \
  --target x86_64-unknown-linux-gnu --with-neovim --output dist/runtime
bash scripts/release-notices.sh dist/runtime dist/notices
python3 scripts/package-release.py \
  --platform linux-x86_64 --version 0.1.0 \
  --binary target/release/batik \
  --autoschematic dist/runtime/autoschematic \
  --lsp dist/runtime/autoschematic-lsp \
  --neovim dist/runtime/neovim \
  --licenses dist/notices --output dist/package
```

Use `--stage-only` to inspect the bundle. Each invocation needs a fresh output directory. Linux needs `linuxdeploy` with the Qt and AppImage plugins. Windows needs `windeployqt` and Inno Setup. For macOS, assemble universal binaries using `scripts/universal-macos.sh` and `scripts/universal-neovim.py`. Local macOS packaging requires `APPLE_SIGNING_IDENTITY` and `BATIK_NOTARY_PROFILE`.

Run `python3 -m unittest discover -s scripts/tests` and `node --test tests/download.test.mjs` for the release script checks.
