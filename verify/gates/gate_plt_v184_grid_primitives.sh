#!/usr/bin/env bash
# PLT-020 verification gate: persistent pin/minimize/grid-number & cross-page block move primitives.
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
cd "$ROOT"

echo "==> [PLT-020] Running unit tests for zenterm-core, zenterm-view-api, zenterm-store, zenterm-layout"
cargo test -p zenterm-core -p zenterm-view-api -p zenterm-store -p zenterm-layout --quiet

echo "==> [PLT-020] Checking clippy (-D warnings) on platform crates"
cargo clippy -p zenterm-core -p zenterm-view-api -p zenterm-store -p zenterm-layout --all-targets -- -D warnings

echo "PASS: gate_plt_v184_grid_primitives.sh"
