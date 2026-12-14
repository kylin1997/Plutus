#!/bin/bash
set -euo pipefail

app="${1:?Specify the final signed Plutus.app}"
output="${2:?Specify the output directory}"
base_url="${3:?Specify the versioned asset base URL}"
: "${PLUTUS_UPDATER_PUBKEY:?Specify the updater public key embedded in the app}"
if [[ -z "${TAURI_SIGNING_PRIVATE_KEY:-}" && -z "${TAURI_SIGNING_PRIVATE_KEY_PATH:-}" ]]; then
  echo 'Set the Tauri updater private key before signing the update'
  exit 1
fi

root=$(cd "$(dirname "$0")/.." && pwd)
version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo 'The update requires a stable app version' >&2; exit 1; }
case "$base_url" in
  "https://github.com/kylin1997/Plutus/releases/download/v$version") ;;
  http://127.0.0.1:*) [[ "${PLUTUS_BUILD_SMOKE_VERSION:-}" == "$version" ]] || exit 1 ;;
  *) echo 'Use the versioned GitHub release URL' >&2; exit 1 ;;
esac
[[ -x "$app/Contents/Helpers/plutus" ]]
codesign --verify --deep --strict "$app"
mkdir -p "$output"
archive="$output/Plutus-$version-universal.app.tar.gz"
COPYFILE_DISABLE=1 tar -czf "$archive" -C "$(dirname "$app")" "$(basename "$app")"
"$root/node_modules/.bin/tauri" signer sign --app-version "$version" "$archive"

umask 077
verification=$(mktemp -d)
trap 'rm -rf "$verification"' EXIT
python3 - "$version" "$archive" "$base_url" "$verification" <<'PY'
from base64 import b64decode
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import sys

version, archive_path, base_url, verification_path = sys.argv[1:]
archive = Path(archive_path)
signature = archive.with_name(archive.name + ".sig").read_text().strip()
verification = Path(verification_path)
(verification / "public.key").write_bytes(b64decode(os.environ["PLUTUS_UPDATER_PUBKEY"].strip(), validate=True))
(verification / "archive.minisig").write_bytes(b64decode(signature, validate=True))
manifest = {
    "version": version,
    "notes": os.environ.get("PLUTUS_RELEASE_NOTES", ""),
    "pub_date": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "platforms": {"macos-universal": {"signature": signature, "url": f"{base_url}/{archive.name}"}},
}
(verification / "latest.json").write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n")
PY
minisign -V -q -m "$archive" -p "$verification/public.key" -x "$verification/archive.minisig"
cp "$verification/latest.json" "$output/latest.json"
