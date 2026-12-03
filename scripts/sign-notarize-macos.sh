#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 1 || ! -d "$1/Contents" ]]; then
  echo "Usage: $0 Batik.app" >&2
  exit 2
fi
: "${APPLE_SIGNING_IDENTITY:?Set a Developer ID Application signing identity}"
: "${BATIK_NOTARY_PROFILE:?Set a notarytool keychain profile}"
if [[ "$APPLE_SIGNING_IDENTITY" == "-" ]]; then
  echo "Ad-hoc signatures cannot be used for a Batik release" >&2
  exit 1
fi

app_bundle="$1"
notary_dir=$(mktemp -d "${TMPDIR:-/tmp}/batik-notary.XXXXXX")
trap 'rm -rf "$notary_dir"' EXIT

# Sign helpers, Qt dylibs and plugins before their enclosing bundles.
while IFS= read -r -d '' native_file; do
  if file -b "$native_file" | /usr/bin/grep -q 'Mach-O'; then
    codesign --force --options runtime --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$native_file"
  fi
done < <(find "$app_bundle/Contents" -type f -print0)

while IFS= read -r -d '' nested_bundle; do
  codesign --force --options runtime --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$nested_bundle"
done < <(find "$app_bundle/Contents" -depth -type d \( -name '*.framework' -o -name '*.app' -o -name '*.xpc' \) -print0)

codesign --force --options runtime --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$app_bundle"
codesign --verify --deep --strict --verbose=2 "$app_bundle"
ditto -c -k --keepParent "$app_bundle" "$notary_dir/Batik.zip"
xcrun notarytool submit "$notary_dir/Batik.zip" --keychain-profile "$BATIK_NOTARY_PROFILE" --wait --output-format json > "$notary_dir/result.json"
python3 - "$notary_dir/result.json" <<'PY'
import json
import sys
with open(sys.argv[1]) as stream:
    result = json.load(stream)
if result.get("status") != "Accepted":
    raise SystemExit(f"Apple rejected notarization: {result.get('id')}: {result.get('status')}")
PY
xcrun stapler staple "$app_bundle"
xcrun stapler validate "$app_bundle"
spctl --assess --type execute --verbose=2 "$app_bundle"
