#!/usr/bin/env bash
# CHR-020 oracle: Linux CSD 8-direction window resize & Windows top-edge WM_NCHITTEST resize fix —
# pure resize geometry module (`resize.rs`), transparent `.occlude()` perimeter resize strips
# calling `window.start_window_resize(edge)` strictly on floating `Decorations::Client` windows,
# subtle `1 px` `hairline_strong` CSD frame, and Windows `win_top_resize_inset` for `WindowControlArea`.
. "$(dirname "$0")/../lib/env.sh"

zt_crate_checks zenterm-window-shell zenterm-two-layer-tabbar
zt_step "unsafe audit (window-shell + tabbar)" python3 verify/lib/unsafe_audit.py zenterm-window-shell zenterm-two-layer-tabbar

if grep -rnE 'rgb\(0x|rgba\(0x|hsla\([0-9]' targets/chrome/crates/zenterm-two-layer-tabbar/src | grep -v '^\s*//' | grep -vi test; then
  zt_fail "hard-coded colors in zenterm-two-layer-tabbar/src (use DesignTokens)"
fi
if grep -rnE 'rgb\(0x|rgba\(0x|hsla\([0-9]' targets/chrome/crates/zenterm-window-shell/src | grep -v '^\s*//' | grep -vi test; then
  zt_fail "hard-coded colors in zenterm-window-shell/src (use DesignTokens)"
fi
zt_ok "token-driven styling"

# Static CHR-020 invariants
[ -f targets/chrome/crates/zenterm-window-shell/src/resize.rs ] \
  || zt_fail "missing targets/chrome/crates/zenterm-window-shell/src/resize.rs"
grep -q "forbid(unsafe_code)" targets/chrome/crates/zenterm-window-shell/src/resize.rs \
  || zt_fail "resize.rs must forbid unsafe_code"
grep -q "pub const fn active_resize_edges" targets/chrome/crates/zenterm-window-shell/src/resize.rs \
  || zt_fail "resize.rs must export active_resize_edges"
grep -q "pub fn resize_edge_at" targets/chrome/crates/zenterm-window-shell/src/resize.rs \
  || zt_fail "resize.rs must export resize_edge_at"
grep -q "start_window_resize" targets/chrome/crates/zenterm-window-shell/src/view/render.rs \
  || zt_fail "WindowShell::render must wire window.start_window_resize(edge)"
grep -q "Decorations::Client" targets/chrome/crates/zenterm-window-shell/src/view/render.rs \
  || zt_fail "CSD resize handles must be gated on Decorations::Client"
grep -q "win_top_resize_inset" targets/chrome/crates/zenterm-two-layer-tabbar/src/view/l1.rs \
  || zt_fail "l1.rs must offset Windows WindowControlArea hitboxes via win_top_resize_inset"
zt_ok "static CHR-020 invariants"

CL=targets/chrome/tests/closure
zt_step "closure: v171 rename & resize suite" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path "$CL/Cargo.toml" -- --test-threads=1 v171_rename_resize

zt_step "non-regression gate_chr_tabbar" bash verify/gates/gate_chr_tabbar.sh
zt_step "non-regression gate_chr_keys" bash verify/gates/gate_chr_keys.sh
zt_validate_stack
echo "PASS gate_chr_v171_resize"
