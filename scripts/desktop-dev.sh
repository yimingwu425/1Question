#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
source "$ROOT/scripts/dev-toolchain.sh"
export STUDY_ROOT="$ROOT"
(cd "$ROOT/web" && { [[ -d node_modules ]] || npm ci; } && npm run build)
cargo build --target-dir "$ROOT/server/target" --locked --manifest-path "$ROOT/server/Cargo.toml"
cargo run --locked --manifest-path "$ROOT/desktop/Cargo.toml"
