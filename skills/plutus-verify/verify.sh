#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
cargo test --locked --manifest-path ledger/Cargo.toml --features cloudkit
cargo build --locked --manifest-path ledger/Cargo.toml --example verify_ui --bin plutus
npm run build
node skills/plutus-verify/browser.mjs
if [[ $(uname -s) == Darwin ]]; then
  cargo check --locked --manifest-path src-tauri/Cargo.toml --features cloudkit
fi
