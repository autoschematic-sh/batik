#!/usr/bin/env bash
set -euo pipefail
: "${BATIK_APPLE_CERTIFICATE:?Missing Developer ID certificate}"
: "${BATIK_APPLE_CERTIFICATE_PASSWORD:?Missing Developer ID certificate password}"
: "${BATIK_APPLE_API_KEY:?Missing App Store Connect API key}"
: "${BATIK_APPLE_API_KEY_ID:?Missing App Store Connect API key ID}"
: "${BATIK_APPLE_API_ISSUER:?Missing App Store Connect API issuer ID}"

umask 077
signing_dir=$(mktemp -d "${RUNNER_TEMP:-/tmp}/batik-keychain.XXXXXXXX")
keychain="$signing_dir/signing.keychain-db"
cleanup() {
    security delete-keychain "$keychain" >/dev/null 2>&1 || true
    rm -r "$signing_dir"
}
trap cleanup EXIT
keychain_password=$(uuidgen)
printf '%s' "$BATIK_APPLE_CERTIFICATE" | base64 -D > "$signing_dir/developer-id.p12"
printf '%s\n' "$BATIK_APPLE_API_KEY" > "$signing_dir/notary.p8"
security create-keychain -p "$keychain_password" "$keychain"
security set-keychain-settings -lut 21600 "$keychain"
security unlock-keychain -p "$keychain_password" "$keychain"
security import "$signing_dir/developer-id.p12" -k "$keychain" -P "$BATIK_APPLE_CERTIFICATE_PASSWORD" -T /usr/bin/codesign
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$keychain_password" "$keychain" >/dev/null
security list-keychains -d user -s "$keychain"
security default-keychain -d user -s "$keychain"

APPLE_SIGNING_IDENTITY=$(security find-identity -v -p codesigning "$keychain" | awk '/Developer ID Application/ {print $2; exit}')
: "${APPLE_SIGNING_IDENTITY:?No Developer ID Application identity available}"
export APPLE_SIGNING_IDENTITY
export BATIK_NOTARY_PROFILE=batik-ci
xcrun notarytool store-credentials "$BATIK_NOTARY_PROFILE" --keychain "$keychain" \
    --key "$signing_dir/notary.p8" --key-id "$BATIK_APPLE_API_KEY_ID" --issuer "$BATIK_APPLE_API_ISSUER"
unset BATIK_APPLE_CERTIFICATE BATIK_APPLE_CERTIFICATE_PASSWORD BATIK_APPLE_API_KEY BATIK_APPLE_API_KEY_ID BATIK_APPLE_API_ISSUER
rm "$signing_dir/developer-id.p12" "$signing_dir/notary.p8"

python3 scripts/package-release.py "$@"
