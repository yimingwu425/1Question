#!/usr/bin/env bash
# Sourced by dev entry points after ROOT is set. Never install a toolchain.
if [[ -n "${CARGO_HOME:-}" && -x "$CARGO_HOME/bin/cargo" ]]; then
  export PATH="$CARGO_HOME/bin:$PATH"
elif ! command -v cargo >/dev/null && [[ -x "$ROOT/.toolchain/cargo/bin/cargo" ]]; then
  export CARGO_HOME="$ROOT/.toolchain/cargo"
  export RUSTUP_HOME="${RUSTUP_HOME:-$ROOT/.toolchain/rustup}"
  export PATH="$CARGO_HOME/bin:$PATH"
fi
command -v cargo >/dev/null || { echo '未找到 Cargo；请配置 PATH 或 CARGO_HOME。' >&2; exit 1; }
