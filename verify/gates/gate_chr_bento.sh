#!/usr/bin/env bash
# CHR-009 oracle (headless): bento-box panes in the window shell
# (blueprints/V13_BENTO_REORDER_SPEC.md §2.2). The closure suite drives the real WindowShell on
# the GPUI test platform (TestAppContext: no real window, no focus stealing) with keystrokes and
# pointer events through the platform path: proportional add / close, Main's last pane closes
# the TAB, divider drag (live, one persist), snap / ⌥, double-click and ⇧⌘E balance, window
# resize keeps proportions, minimum pane size, launcher grid fill.
. "$(dirname "$0")/../lib/env.sh"
CR="zenterm-two-layer-tabbar zenterm-window-shell"
zt_crate_checks $CR
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py $CR

# Wiring: every interactive change goes through the proportional engine actions (plt#PLT-009).
W=targets/chrome/crates/zenterm-window-shell/src
grep -q "LayoutAction::Add {" $W/state.rs || zt_fail "splits must use LayoutAction::Add"
grep -q "LayoutAction::Close {" $W/state.rs || zt_fail "closes must use LayoutAction::Close"
grep -q "LayoutAction::Place {" $W/state.rs || zt_fail "launchers must use LayoutAction::Place"
grep -q "self.place_spec(spec" $W/view/mod.rs || zt_fail "open_kind must place, not split"
grep -q "fn resize_live" $W/state.rs && grep -q "fn commit_layout" $W/state.rs || zt_fail "no live resize / single commit"
grep -q "pub const DIVIDER_HIT: f32 = 8.0;" $W/view/divider.rs || zt_fail "divider hit band must be 8 px"
grep -q "pub const DIVIDER_SNAP: f32 = 8.0;" $W/view/divider.rs || zt_fail "snap distance must be 8 px"
grep -q "pub const PANE_MIN: (f32, f32) = (120.0, 64.0);" $W/view/divider.rs || zt_fail "minimum pane must be 120 x 64"
grep -q "TabBarEvent::CloseWorkspace(ws)" $W/view/mod.rs || zt_fail "Main's last pane must route to the TAB close"
grep -q '"Balance Panes", BalancePanes' $W/window.rs || zt_fail "View ▸ Balance Panes missing"
grep -q '(chord(Mods::CmdShift, "e"), Pane(PaneAction::Balance))' targets/chrome/crates/zenterm-two-layer-tabbar/src/keys.rs \
  || zt_fail "⇧⌘E must balance"
grep -q '`⇧⌘E`.*`Pane(Balance)`' docs/SHORTCUTS.md || zt_fail "docs/SHORTCUTS.md lacks ⇧⌘E"
grep -q 'the last pane of `Main` closes the TAB' docs/SHORTCUTS.md || zt_fail "docs/SHORTCUTS.md ⌘W row not updated"
zt_ok "proportional add / close / place, divider constants, Main close, balance chord and docs wired"

CL=targets/chrome/tests/closure
F=$CL/tests/closure/bento.rs
[ -f "$F" ] || zt_fail "missing $F"
grep -q "^mod bento;" $CL/tests/closure/main.rs || zt_fail "bento not registered in the closure suite"
for t in cmd_d_three_times_gives_equal_quarters_and_focuses_each_new_pane \
  hand_sized_row_keeps_its_proportions_through_add_and_close closing_the_last_pane_of_main_closes_the_tab \
  closing_the_last_pane_of_a_page_closes_the_page divider_drag_is_live_and_persists_once_on_release \
  snap_to_thirds_and_halves_within_8px_and_not_beyond double_click_balances_the_chain_and_shift_cmd_e_balances_all \
  window_resize_rescales_every_pane_proportionally panes_never_shrink_below_the_minimum \
  launchers_fill_five_columns_then_rows; do
  grep -q "fn $t" "$F" || zt_fail "closure suite lacks test '$t'"
done
grep -q "open_bar" "$F" && grep -q "simulate_mouse_down" "$F" && grep -q "simulate_resize" "$F" \
  || zt_fail "the suite must drive the real shell on the GPUI test platform with pointer events and a resize"
zt_step "closure: bento interaction suite (headless)" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path $CL/Cargo.toml -- --test-threads=1 bento
zt_step "closure suite (non-regression)" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path $CL/Cargo.toml -- --test-threads=1
zt_step "non-regression gate_chr_reorder" bash verify/gates/gate_chr_reorder.sh
zt_step "non-regression gate_chr_keys" bash verify/gates/gate_chr_keys.sh
zt_step "non-regression gate_chr_settings_env" bash verify/gates/gate_chr_settings_env.sh
zt_validate_stack
echo "PASS gate_chr_bento"
