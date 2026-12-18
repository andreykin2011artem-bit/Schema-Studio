#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -sm) == 'Linux x86_64' ]] || { echo 'Expected Linux x86-64' >&2; exit 1; }
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)
test -n "$version"
cargo build --release --locked
name="Schema-Studio-$version"
mkdir -p dist
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
dir="$stage/$name"
mkdir -p "$dir/plugins"
install -m755 target/release/schema-studio "$dir/schema-studio"
cp README.md LICENSE CONTRIBUTING.md "$dir/"
cp -r docs examples "$dir/"
cp plugins/package{,-lock}.json "$dir/plugins/"
for folder in mysql mongodb sequelize typescript migration-report; do
    mkdir "$dir/plugins/$folder"
    cp "plugins/$folder/"{plugin.json,*.cjs} "$dir/plugins/$folder/"
done
npm ci --prefix "$dir/plugins" --ignore-scripts --no-audit --no-fund
tar -C "$stage" -czf "dist/$name-linux-x64.tar.gz" "$name"
sha256sum "dist/$name-linux-x64.tar.gz"
