#!/usr/bin/env bash
set -euo pipefail
runtime="$1"
notices="$2"
mkdir -p "$notices/Qt"
cp LICENSE "$notices/Batik.txt"
cp "$runtime/LICENSE" "$notices/Autoschematic.txt"
curl --fail --silent --show-error --location --retry 3 \
    https://raw.githubusercontent.com/neovim/neovim/v0.12.7/LICENSE.txt \
    -o "$notices/Neovim.txt"
if [[ "$(uname -s)" == Darwin ]]; then
    curl --fail --silent --show-error --location --retry 3 \
        https://raw.githubusercontent.com/openssl/openssl/openssl-3.5.4/LICENSE.txt \
        -o "$notices/OpenSSL.txt"
fi
for license in LGPL-3.0-only GPL-3.0-only Qt-GPL-exception-1.0; do
    curl --fail --silent --show-error --location --retry 3 \
        "https://raw.githubusercontent.com/qt/qtbase/v6.10.1/LICENSES/$license.txt" \
        -o "$notices/Qt/$license.txt"
done
version=$(python -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["package"]["version"])')
cat > "$notices/Source.txt" <<NOTICE
Batik source: https://github.com/autoschematic-sh/batik/tree/v$version
Autoschematic source: https://github.com/autoschematic-sh/autoschematic/tree/v0.14.9
Neovim source: https://github.com/neovim/neovim/tree/v0.12.7
Qt source: https://download.qt.io/official_releases/qt/6.10/6.10.1/single/
This package uses shared Qt libraries under the LGPL version 3.
NOTICE
