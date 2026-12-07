#!/usr/bin/env bash
# CHR-012 oracle: WindowShell agentic layout CRUD, SplitRootDown/Right, atomic 2x6 bento grid,
# zero-restart LayoutControl::Optimize reflow, clean close reaping, live geometry queries (V14 §2.3).
. "$(dirname "$0")/../lib/env.sh"

zt_crate_checks zenterm-window-shell
zt_step "unsafe audit (window-shell)" python3 verify/lib/unsafe_audit.py zenterm-window-shell
zt_step "chrome closure: agentic_layout" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" \
  cargo test --manifest-path targets/chrome/tests/closure/Cargo.toml \
  atomic_2x6_grid_root_down_zero_restart_optimize_and_close -- --test-threads=1

zt_step "non-regression gate_chr_bento" bash verify/gates/gate_chr_bento.sh
zt_validate_stack
echo "PASS gate_chr_agentic_layout"
