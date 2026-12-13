#!/bin/bash
set -euo pipefail

app="${1:?Specify a new output path for Plutus.app}"
[[ "$app" == /* && ! -e "$app" ]] || { echo 'Use a new absolute .app path' >&2; exit 1; }
cd "$(dirname "$0")/.."
[[ $(uname -s) == Darwin ]] || { echo 'macOS is required to build Plutus.app' >&2; exit 1; }
export MACOSX_DEPLOYMENT_TARGET=14.0

build_options=()
if [[ -n "${PLUTUS_BUILD_SMOKE_VERSION:-}" ]]; then
  : "${PLUTUS_UPDATER_PUBKEY:?The updater smoke build needs a test public key}"
  : "${PLUTUS_UPDATER_TEST_URL:?The updater smoke build needs a loopback feed}"
  config=$(node -e 'console.log(JSON.stringify({
    version: process.env.PLUTUS_BUILD_SMOKE_VERSION,
    plugins: { updater: { dangerousInsecureTransportProtocol: true } }
  }))')
  build_options=(--features updater-smoke --config "$config")
else
  [[ -z "${PLUTUS_UPDATER_TEST_URL:-}" ]] || { echo 'A test feed requires an updater smoke build' >&2; exit 1; }
fi
npm run tauri -- build --target universal-apple-darwin --bundles app --no-sign ${build_options[@]+"${build_options[@]}"} -- --locked

for target in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo build --locked --release --manifest-path ledger/Cargo.toml --target "$target" --bin plutus
done
mkdir -p "$(dirname "$app")"
ditto src-tauri/target/universal-apple-darwin/release/bundle/macos/Plutus.app "$app"
cli="$app/Contents/Helpers/plutus"
mkdir -p "$(dirname "$cli")"
lipo -create ledger/target/{aarch64,x86_64}-apple-darwin/release/plutus -output "$cli"
codesign --force --sign - "$cli"
codesign --force --sign - "$app"
codesign --verify --deep --strict --verbose=2 "$app"
executable=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$app/Contents/Info.plist")
for binary in "$app/Contents/MacOS/$executable" "$cli"; do
  lipo "$binary" -verify_arch arm64 x86_64
done
