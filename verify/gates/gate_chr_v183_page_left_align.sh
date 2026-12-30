#!/usr/bin/env bash
# CHR-024 oracle: Layer-2 PAGE bar sits permanently flush-left (8.0 px) independent of
# which Layer-1 TAB is active, across window resizes and L2 drag reorder.
. "$(dirname "$0")/../lib/env.sh"

zt_crate_checks zenterm-two-layer-tabbar zenterm-window-shell
zt_step "unsafe audit (tabbar + window-shell)" python3 verify/lib/unsafe_audit.py zenterm-two-layer-tabbar zenterm-window-shell

grep -q "pub fn l2_tabs_leading" targets/chrome/crates/zenterm-two-layer-tabbar/src/metrics.rs \
  || zt_fail "ChromeMetrics::l2_tabs_leading missing"
grep -q "let tabs_x = m.l2_tabs_leading();" targets/chrome/crates/zenterm-two-layer-tabbar/src/view/l2.rs \
  || zt_fail "render_l2 must anchor tabs_x to m.l2_tabs_leading()"
if grep -q "paint::connector" targets/chrome/crates/zenterm-two-layer-tabbar/src/view/l2.rs; then
  zt_fail "render_l2 must not paint L1-dot connector offset"
fi
zt_ok "static CHR-024 invariants"

CL=targets/chrome/tests/closure
zt_step "closure: v183 flush-left page bar suite" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path "$CL/Cargo.toml" -- --test-threads=1 v183_page_left_align
zt_step "non-regression: v182 rail close & mode hide" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path "$CL/Cargo.toml" -- --test-threads=1 v182_rail_close_and_mode_hide
zt_step "non-regression: v180 click-vs-drag" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path "$CL/Cargo.toml" -- --test-threads=1 v180_click_drag
zt_step "non-regression: tabbar blackbox gate" bash verify/gates/gate_chr_tabbar.sh

zt_validate_stack
echo "PASS gate_chr_v183_page_left_align"
