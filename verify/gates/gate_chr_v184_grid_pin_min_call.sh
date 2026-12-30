#!/usr/bin/env bash
# CHR-026 verification gate: pane pin, minimize/restore dock, #N grid IDs, pinned-first optimize & Call for Grid.
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
cd "$ROOT"

echo "==> [CHR-026] Running zenterm-window-shell unit tests"
cargo test -p zenterm-window-shell --quiet

echo "==> [CHR-026] Running headless GPUI closure suite (v184_grid_pin_min_call + v183 non-regression)"
cargo test --manifest-path targets/chrome/tests/closure/Cargo.toml --test closure v184_grid_pin_min_call -- --test-threads=1
cargo test --manifest-path targets/chrome/tests/closure/Cargo.toml --test closure v183_page_left_align -- --test-threads=1

echo "==> [CHR-026] Checking clippy (-D warnings) on zenterm-window-shell & chrome closure"
cargo clippy -p zenterm-window-shell --all-targets -- -D warnings
cargo clippy --manifest-path targets/chrome/tests/closure/Cargo.toml --all-targets -- -D warnings -A clippy::assertions-on-constants

echo "PASS: gate_chr_v184_grid_pin_min_call.sh"
