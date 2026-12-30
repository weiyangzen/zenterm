#!/usr/bin/env bash
# TRM-018 verification gate: zt call, pane pin|unpin|minimize|restore, tab pin|unpin|back, workspace pin|unpin|back.
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
cd "$ROOT"

echo "==> [TRM-018] Running zenterm-sh unit tests"
cargo test -p zenterm-sh --quiet

echo "==> [TRM-018] Checking clippy (-D warnings) on zenterm-sh"
cargo clippy -p zenterm-sh --all-targets -- -D warnings

echo "==> [TRM-018] Checking zenterm-sh binary help & static size budget (<= 6 MB)"
cargo build --release -p zenterm-sh --quiet
BIN="target/release/zenterm-sh"
"$BIN" --help | grep -q "call"
"$BIN" --help | grep -q "pane"
"$BIN" --help | grep -q "workspace"
SIZE=$(wc -c < "$BIN" | tr -d ' ')
echo "zenterm-sh release size: ${SIZE} bytes"
if (( SIZE > 6291456 )); then
  echo "ERROR: zenterm-sh exceeds 6 MB budget (${SIZE} bytes)" >&2
  exit 1
fi

echo "PASS: gate_trm_v184_grid_cli.sh"
