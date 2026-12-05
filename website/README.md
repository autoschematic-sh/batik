The landing page lives in `../batik.sh`. Its existing layout now includes the download controls. This directory contains the shared platform detection module, an initially empty release manifest, and a reviewable patch of the landing-page integration.

`download.mjs` chooses macOS universal, Linux x86_64, or Windows x86_64 only when the browser identifies a compatible desktop platform. Other visitors get explicit choices. Download links come from real packaged artifacts, with SHA-256 hashes; a missing artifact never becomes a guessed URL.

After publishing the final installers to GitHub, generate the site's manifest from those same bytes:

```sh
python3 scripts/download-manifest.py \
  --version 0.1.0 \
  --base-url https://github.com/autoschematic-sh/batik/releases/download/v0.1.0 \
  --artifacts dist \
  --output ../batik.sh/public/releases.json
```

Build `../batik.sh` and regenerate its ConfigMap through its documented infrastructure workflow. Deployment is separate from this source change.

The React site has its own download module in `../batik.sh/public/download.mjs`. Preserve that module’s exports when making changes to platform detection.
