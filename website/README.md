The landing page lives in `../batik.sh`. Its existing layout now includes the download controls. This directory contains the shared platform detection module, an initially empty release manifest, and a reviewable patch of the landing-page integration.

`download.mjs` chooses macOS universal, Linux x86_64, or Windows x86_64 only when the browser identifies a compatible desktop platform. Other visitors get explicit choices. Download links come from real packaged artifacts, with SHA-256 hashes; a missing artifact never becomes a guessed URL.

After publishing the final installers to GitHub, generate the site's manifest from those same bytes:

```sh
python3 scripts/download-manifest.py \
  --version 0.1.0 \
  --base-url https://github.com/OWNER/REPO/releases/download/v0.1.0 \
  --artifacts dist \
  --output ../batik.sh/public/releases.json
```

Replace `OWNER/REPO` with the release repository. Build `../batik.sh` and regenerate its ConfigMap through its documented infrastructure workflow. Deployment is separate from this source change.

When editing `download.mjs`, copy it to `../batik.sh/public/download.mjs` before rebuilding. Run `node --test tests/download.test.mjs` from the Batik repository.
