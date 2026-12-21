#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
app=target/bundle/Trestle.app

cargo build --release -p trestle-app

rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp -R assets/macos/Trestle.app/Contents/. "$app/Contents/"
sed -i '' "s/__VERSION__/$version/g" "$app/Contents/Info.plist"
cp target/release/trestle-app "$app/Contents/MacOS/trestle-app"

plutil -lint "$app/Contents/Info.plist"
echo "$app"
