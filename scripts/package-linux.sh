#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -sm) == 'Linux x86_64' ]] || { echo 'Expected Linux x86-64' >&2; exit 1; }
version=$(sed -n 's/^version = "\([0-9]\+\.[0-9]\+\.[0-9]\+\)"$/\1/p' Cargo.toml | head -1)
[[ -n "$version" ]] || { echo 'Missing or invalid release version' >&2; exit 1; }
cargo build --release --locked
mkdir -p dist
file="dist/Schema-Studio-$version-linux-x64"
install -m755 "${CARGO_TARGET_DIR:-target}/release/schema-studio" "$file"
sha256sum "$file"
