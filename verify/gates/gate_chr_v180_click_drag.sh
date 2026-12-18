#!/usr/bin/env bash
# CHR-021 oracle: Fix Two-Layer TabBar single-click accidental drag bug
# (same-frame MouseUp + pressed_button guard + 8 px horizontal-dominant threshold).
. "$(dirname "$0")/../lib/env.sh"

zt_crate_checks zenterm-two-layer-tabbar zenterm-window-shell
zt_step "unsafe audit (tabbar + window-shell)" python3 verify/lib/unsafe_audit.py zenterm-two-layer-tabbar zenterm-window-shell

# Static CHR-021 invariants
grep -q "drag_threshold: s.sm" targets/chrome/crates/zenterm-two-layer-tabbar/src/metrics.rs \
  || zt_fail "drag_threshold must be s.sm (8 px)"
grep -q "ev.pressed_button != Some(MouseButton::Left)" targets/chrome/crates/zenterm-two-layer-tabbar/src/view/mod.rs \
  || zt_fail "TwoLayerTabBar::on_drag_move must require held left button"
grep -q "ev.pressed_button != Some(MouseButton::Left)" targets/chrome/crates/zenterm-window-shell/src/view/divider.rs \
  || zt_fail "WindowShell::divider_move must require held left button"
grep -q "fn drag_to_point" targets/chrome/crates/zenterm-two-layer-tabbar/src/view/strip.rs \
  || zt_fail "StripState::drag_to_point missing"
zt_ok "static CHR-021 invariants"

CL=targets/chrome/tests/closure
zt_step "closure: v180 click-vs-drag suite" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path "$CL/Cargo.toml" -- --test-threads=1 v180_click_drag
zt_step "non-regression: reorder closure suite" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path "$CL/Cargo.toml" -- --test-threads=1 reorder

zt_validate_stack
echo "PASS gate_chr_v180_click_drag"
