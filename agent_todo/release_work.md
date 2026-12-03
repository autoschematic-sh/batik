 - [x] Size-conscious release profile and manual Linux / macOS Intel / macOS ARM builds.
 - [x] Packaging tooling for AppImage, universal macOS DMG and per-user Windows installer.
 - [x] Bundle Autoschematic and its LSP, and resolve bundled helpers from desktop launches.
 - [x] Mandatory signing, accepted notarization and stapling for both the macOS app and DMG.
 - [x] Integrate platform-aware downloads into the existing ../batik.sh source, build and ConfigMap generator.
 - [ ] Restore native Windows support upstream. autoschematic-core 0.14.2 imports tokio UnixListener / UnixStream unconditionally in tarpc_bridge.rs and grpc_bridge.rs; upstream Windows release builds are also disabled. Batik's own config stamp, executable check and PTY options have been made portable.
 - [ ] Agree the connector binary catalogue contract: repository/release URL, target, executable, checksum and ownership. The current catalogue metadata has package/version/protocol only. The existing installation action still delegates to autoschematic install (Cargo/Pip); it does not download connector release binaries.
 - [ ] Supply independently verified Autoschematic runtime checksums, package notices and macOS signing/notarytool credentials on the release runners. Run the actual native packagers; only staging and script checks have been exercised here on Linux.
 - [ ] Validate packaged apps on clean machines, including Qt plugins, CLI/LSP process launches, minimum macOS version and both Mac architectures.
 - [ ] Publish actual GitHub release artifacts, generate the website manifest from their final bytes, then deploy the existing site's ConfigMap. The initial manifest deliberately contains no download links.

See specifications/batik.sh/open-questions.md and specifications/ide-experience/open-questions.md for decisions still needed. Packaging commands are in packaging/README.md.
