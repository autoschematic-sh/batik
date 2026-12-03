The existing landing-page source is ../batik.sh. Download controls have been integrated into that site's React output and ConfigMap assets. It builds successfully. No site or infrastructure deployment was performed.

 - Which GitHub repository and release channel should host Batik's installers? No Git remote is configured in this checkout. The download manifest generator takes an explicit HTTPS release directory instead of guessing the owner/repository.
 autoschematic-sh/batik ; we haven't created it yet. 
 - What did "We will have our own dedicated" refer to in distribution.md: a release repository, runner, update service, or something else? The existing website already has Caddy / ConfigMap hosting.
 Can't remember.
 - Which pinned Autoschematic release should ship with Batik, and where should its independently verified per-target archive checksums be maintained?
 Good question. We're about to mint a new autoschematic release soon with certain fixes/features which will also support windows.
 - Should Neovim be bundled, or remain an optional system dependency with the built-in preview as fallback? The packager can stage a supplied distribution, but its native dependencies, runtime files and signing behavior still need platform validation.
 - How should macOS connector binaries downloaded after installation be signed and notarized? Batik's app notarization covers the bundled CLI/LSP, not future connector downloads. The connector publishing workflow needs to settle and verify that contract.
 Apple explicitly says tools like curl don't quarantine downloads. Therefore, if we download connector binaries ourselves, we can follow our own model:
 Signing, notarizing, and stapling Batik.app.
 Publish prebuilt connector binaries for each architecture via github releases.
 Have Batik.app verify a signed release manifest, using a public key shipped with Batik.app, then verify the connector binary’s SHA-256 against that manifest.
 Install into a private, versioned directory outside the app bundle, then launch the verified connector binary.
 - Which minimum Linux/glibc baseline and additional Linux architectures should be supported? The prepared build workflow uses Ubuntu 24.04 x86_64. The initial macOS deployment target is 13.0 and should be tested on both Intel and Apple Silicon.
 Something sensible, I don't care, but it should definitely be a simple Appimage
