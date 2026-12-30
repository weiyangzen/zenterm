#!/usr/bin/env bash
# CHR-025 verification gate: tiered TAB & PAGE pin, push-to-back, and same-tier mouse/keyboard reorder.
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
cd "$ROOT"

echo "==> [CHR-025] Running unit & integration tests for zenterm-workspace-model and zenterm-two-layer-tabbar"
cargo test -p zenterm-workspace-model -p zenterm-two-layer-tabbar --quiet

echo "==> [CHR-025] Checking clippy (-D warnings)"
cargo clippy -p zenterm-workspace-model -p zenterm-two-layer-tabbar --all-targets -- -D warnings

echo "PASS: gate_chr_v184_tiered_tab_page_pin.sh"
