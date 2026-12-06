#!/usr/bin/env bash
# CHR-008 oracle (headless): TAB / PAGE drag reorder (blueprints/V13_BENTO_REORDER_SPEC.md §2.1, §3).
# The interaction suite drives the real TwoLayerTabBar inside the real window shell on the GPUI
# test platform (TestAppContext: no real window, no focus stealing) with pointer events through
# the platform path: press, move, release; Esc; release outside the strip; Main pinned; keyboard
# PAGE move; order persisted in the store.
. "$(dirname "$0")/../lib/env.sh"
CR="zenterm-two-layer-tabbar zenterm-window-shell"
zt_crate_checks $CR
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py $CR

# Root-cause fix: the drop target uses the unclamped pointer position (V13 §3).
S=targets/chrome/crates/zenterm-two-layer-tabbar/src
grep -q "drop_index(slots, p.index, free_x, pin_lo)" $S/view/strip.rs || zt_fail "release must target the unclamped position"
grep -q "drop_index(&slots, p.index, free_x, pin_lo)" $S/view/strip.rs || zt_fail "live preview must target the unclamped position"
grep -q "fn strip_ends_are_reachable_and_two_equal_tabs_swap" $S/geometry.rs || zt_fail "missing the end-slot regression unit test"
grep -q "fn cancel_drag" $S/view/mod.rs || zt_fail "no Esc cancel"
grep -q '`⇧⌘←` / `⇧⌘→`' docs/SHORTCUTS.md || zt_fail "docs/SHORTCUTS.md lacks the PAGE move chord"
zt_ok "root-cause fix, Esc cancel and docs present"

CL=targets/chrome/tests/closure
F=$CL/tests/closure/reorder.rs
[ -f "$F" ] || zt_fail "missing $F"
grep -q "^mod reorder;" $CL/tests/closure/main.rs || zt_fail "reorder not registered in the closure suite"
for t in dragging_a_tab_right_moves_it dragging_a_page_right_moves_it two_equal_tabs_swap_and_the_order_persists release_outside_the_strip_still_commits escape_cancels_a_drag click_or_tiny_move_never_reorders main_page_stays_first cmd_shift_arrows_move_the_active_page; do
  grep -q "fn $t" "$F" || zt_fail "closure suite lacks test '$t'"
done
grep -q "open_main_window" "$F" && grep -q "TestAppContext" "$F" && grep -q "simulate_mouse_down" "$F" \
  || zt_fail "the suite must drive the real shell on the GPUI test platform with pointer events"
zt_step "closure: reorder interaction suite (headless)" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path $CL/Cargo.toml -- --test-threads=1 reorder
zt_step "closure suite (non-regression)" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path $CL/Cargo.toml -- --test-threads=1
zt_step "non-regression gate_chr_keys" bash verify/gates/gate_chr_keys.sh
zt_validate_stack
echo "PASS gate_chr_reorder"
