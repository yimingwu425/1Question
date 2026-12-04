#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
source "$ROOT/scripts/dev-toolchain.sh"
export STUDY_PDFCRAFT_BIN="${STUDY_PDFCRAFT_BIN:-$ROOT/.toolchain/pdfcraft-cli/bin/pdfcraft-cli-0.20.0-macos-universal/pdfcraft-cli}"
DEV_PYTHON="${PYTHON:-python3}"
if [[ -z "${PYTHON:-}" && -z "${VIRTUAL_ENV:-}" && -x "$ROOT/.venv/bin/python" ]]; then
  DEV_PYTHON="$ROOT/.venv/bin/python"
fi
"$DEV_PYTHON" -c 'import jsonschema' || { echo '请将 PYTHON 指向安装了 jsonschema 的解释器。' >&2; exit 1; }
cargo test --locked --manifest-path server/Cargo.toml
cargo test --locked --manifest-path desktop/Cargo.toml
cargo build --locked --manifest-path server/Cargo.toml
export ONEQUESTION_BIN="${ONEQUESTION_BIN:-${CARGO_TARGET_DIR:-$ROOT/server/target}/debug/onequestion-core}"
"$DEV_PYTHON" tools/qpack_pipeline/test_qpack_pipeline.py -v
"$DEV_PYTHON" tools/qpack_pipeline/test_print_layout.py -v
npm --prefix web test
npm --prefix web run build
