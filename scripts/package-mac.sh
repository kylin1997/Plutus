#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -s) == Darwin ]] || { echo 'macOS is required for DMG packaging' >&2; exit 1; }
export MACOSX_DEPLOYMENT_TARGET=14.0
bash skills/plutus-verify/verify.sh
work=$(mktemp -d)
stage="$work/image"
mountpoint="$work/mounted"
cleanup() {
  if mount | grep -Fq " on $mountpoint "; then
    hdiutil detach "$mountpoint" || return
  fi
  rm -rf "$work"
}
trap cleanup EXIT
mkdir -p "$stage" "$mountpoint" release
app="$stage/Plutus.app"
bash scripts/build-mac-app.sh "$app"
executable=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$app/Contents/Info.plist")
version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")
ln -s /Applications "$stage/Applications"
image="Plutus-$version-universal.dmg"
hdiutil create -volname Plutus -srcfolder "$stage" -format UDZO -ov "$work/$image"
hdiutil verify "$work/$image"
hdiutil attach -readonly -nobrowse -mountpoint "$mountpoint" "$work/$image"
ditto "$mountpoint/Plutus.app" "$work/Plutus.app"
codesign --verify --deep --strict "$work/Plutus.app"
if [[ "${GITHUB_ACTIONS:-}" == true ]]; then
  database="$HOME/Library/Application Support/com.plutus.ledger/ledger.sqlite"
  [[ ! -e "$database" ]] || { echo "Smoke test requires a clean runner" >&2; exit 1; }
  "$work/Plutus.app/Contents/MacOS/$executable" &
  app_pid=$!
  for i in {1..30}; do
    [[ -s "$database" ]] && break
    sleep 1
  done
  sleep 2
  kill -0 "$app_pid"
  "$work/Plutus.app/Contents/Helpers/plutus" summary --json > "$work/summary.json"
  node -e 'const data=require(process.argv[1]).data; require("node:assert").strictEqual(data.net_worth_minor,"0")' "$work/summary.json"
  kill "$app_pid"
  wait "$app_pid" || true
fi
hdiutil detach "$mountpoint"
if [[ -n "${PLUTUS_MAC_APP_OUTPUT:-}" ]]; then
  [[ ! -e "$PLUTUS_MAC_APP_OUTPUT" ]] || { echo 'App output already exists' >&2; exit 1; }
  ditto "$app" "$PLUTUS_MAC_APP_OUTPUT"
fi
mv "$work/$image" release/
cd release
shasum -a 256 "$image" > "$image.sha256"
shasum -a 256 -c "$image.sha256"
