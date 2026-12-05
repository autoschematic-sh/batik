#!/usr/bin/env bash
set -euo pipefail
if [[ $# != 3 ]]; then
  echo "Usage: $0 x86_64-input-directory arm64-input-directory output-directory" >&2
  exit 2
fi
x64_dir="$1"
arm_dir="$2"
output_dir="$3"
if [[ -e "$output_dir" ]]; then
  echo "Output directory already exists: $output_dir" >&2
  exit 1
fi
for binary in batik autoschematic autoschematic-lsp; do
  lipo "$x64_dir/$binary" -verify_arch x86_64
  lipo "$arm_dir/$binary" -verify_arch arm64
done
mkdir -p "$output_dir"
for binary in batik autoschematic autoschematic-lsp; do
  lipo "$x64_dir/$binary" "$arm_dir/$binary" -create -output "$output_dir/$binary"
  strip -x "$output_dir/$binary"
  chmod +x "$output_dir/$binary"
  lipo "$output_dir/$binary" -verify_arch x86_64 arm64
done
