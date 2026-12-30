#!/usr/bin/env bash
# MST-022 verification gate: full v1.8.4 stack, tests, clippy, unsafe/boundary/secret audits,
# Windows/Linux CI manifests, v1.8.3 non-regression, and blueprint stack validation.
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
cd "$ROOT"

echo "==> [MST-022] [1/7] Running sub-item gates (PLT-020, CHR-025, CHR-026, TRM-018)"
bash verify/gates/gate_plt_v184_grid_primitives.sh
bash verify/gates/gate_chr_v184_tiered_tab_page_pin.sh
bash verify/gates/gate_chr_v184_grid_pin_min_call.sh
bash verify/gates/gate_trm_v184_grid_cli.sh

echo "==> [MST-022] [2/7] Running zenterm-desktop tests & clippy (-D warnings)"
cargo test -p zenterm-desktop --quiet
cargo clippy -p zenterm-desktop --all-targets -- -D warnings

echo "==> [MST-022] [3/7] Checking workspace version == 1.8.4 & multi-OS release workflows"
grep -q '^version = "1.8.4"' Cargo.toml
test -f .github/workflows/release-linux.yml
test -f .github/workflows/release-windows.yml
grep -q 'release-windows' .github/workflows/release-windows.yml
grep -q 'build_windows_release.ps1' .github/workflows/release-windows.yml

echo "==> [MST-022] [4/7] Running unsafe, boundary, and secret audits"
python3 verify/lib/unsafe_audit.py
python3 verify/lib/boundary_check.py
python3 verify/lib/secret_scan.py \
  platform/crates/zenterm-core/src \
  platform/crates/zenterm-view-api/src \
  platform/crates/zenterm-store/src/blocks.rs \
  platform/crates/zenterm-layout/src \
  targets/chrome/crates/zenterm-workspace-model/src \
  targets/chrome/crates/zenterm-two-layer-tabbar/src \
  targets/chrome/crates/zenterm-window-shell/src/state.rs \
  targets/chrome/crates/zenterm-window-shell/src/view \
  targets/term/crates/zenterm-sh/src/cmd \
  app/zenterm-desktop/src/zt.rs \
  blueprints/V184_GRID_PIN_MINIMIZE_CALL_SPEC.md \
  .github/workflows/release-windows.yml \
  README.md

echo "==> [MST-022] [5/7] Checking dual-repo blueprint stack"
bash verify/gates/gate_synergy_blueprints.sh

echo "==> [MST-022] [6/7] Running v1.8.3 non-regression checks (zenpi-models loopback probe)"
cargo build --release -p zenterm-desktop --quiet
PROBE_HOME="$(mktemp -d)"
trap 'rm -rf "$PROBE_HOME"' EXIT
PROBE_OUT="$(ZENTERM_HOME="$PROBE_HOME/loopback" ZT_ZENPI_50168_LIVE=0 target/release/zenterm-desktop --probe zenpi-models 2>&1)"
echo "$PROBE_OUT"
echo "$PROBE_OUT" | grep -q '^ZT_ZENPI_MODELS_PASSED=4/4$'
echo "$PROBE_OUT" | grep -q '^ZT_ZENPI_PTY_VT=PASS '
echo "$PROBE_OUT" | grep -q '^ZT_ZENPI_SECRET_LEAK=0$'

echo "==> [MST-022] [7/7] Checking locked Cargo.lock"
cargo metadata --format-version 1 --locked >/dev/null

echo "PASS: gate_mst_v184_release.sh"
