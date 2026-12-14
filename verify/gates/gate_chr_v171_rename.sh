#!/usr/bin/env bash
# CHR-019 oracle: Cross-platform Tab (L1) & Page (L2) inline rename overhaul —
# rich RenameBuffer (192-byte CJK cap, cursor/selection/word/line motions, bidi/control
# sanitization), GPUI EntityInputHandler (IME preedit + commit), ShapedLine horizontal-scroll
# rename_field with pointer caret/selection + click-outside commit + token-styled error popover,
# WindowShell capture-phase non-hijacking & immediate pane focus return on Enter/Escape.
. "$(dirname "$0")/../lib/env.sh"

zt_crate_checks zenterm-two-layer-tabbar zenterm-window-shell
zt_step "unsafe audit (tabbar + window-shell)" python3 verify/lib/unsafe_audit.py zenterm-two-layer-tabbar zenterm-window-shell

if grep -rnE 'rgb\(0x|rgba\(0x|hsla\([0-9]' targets/chrome/crates/zenterm-two-layer-tabbar/src | grep -v '^\s*//' | grep -vi test; then
  zt_fail "hard-coded colors in zenterm-two-layer-tabbar/src (use DesignTokens)"
fi
if grep -rnE 'rgb\(0x|rgba\(0x|hsla\([0-9]' targets/chrome/crates/zenterm-window-shell/src | grep -v '^\s*//' | grep -vi test; then
  zt_fail "hard-coded colors in zenterm-window-shell/src (use DesignTokens)"
fi
zt_ok "token-driven styling"

# Static CHR-019 invariants
grep -q "RENAME_BUFFER_MAX_BYTES: usize = 192" targets/chrome/crates/zenterm-two-layer-tabbar/src/labels.rs \
  || zt_fail "RENAME_BUFFER_MAX_BYTES must be raised to 192 for 48-char CJK/emoji titles"
grep -q "impl EntityInputHandler for TwoLayerTabBar" targets/chrome/crates/zenterm-two-layer-tabbar/src/view/mod.rs \
  || zt_fail "TwoLayerTabBar must implement EntityInputHandler for cross-platform IME"
grep -q "window.handle_input" targets/chrome/crates/zenterm-two-layer-tabbar/src/view/l1.rs \
  || zt_fail "rename_field must register window.handle_input during paint"
grep -q "on_mouse_down_out" targets/chrome/crates/zenterm-two-layer-tabbar/src/view/l1.rs \
  || zt_fail "rename_field must commit on click outside via on_mouse_down_out"
grep -q "rename-error-popover" targets/chrome/crates/zenterm-two-layer-tabbar/src/view/mod.rs \
  || zt_fail "inline rename must display validation error popover"
grep -q "RenameEnded" targets/chrome/crates/zenterm-two-layer-tabbar/src/events.rs \
  || zt_fail "TabBarEvent::RenameEnded missing"
grep -q "TabBarEvent::RenameEnded" targets/chrome/crates/zenterm-window-shell/src/view/mod.rs \
  || zt_fail "WindowShell must handle TabBarEvent::RenameEnded to refocus active pane"
grep -q "tabbar.read(cx).is_renaming()" targets/chrome/crates/zenterm-window-shell/src/view/mod.rs \
  || zt_fail "WindowShell::on_key_down must pass through keys while tabbar.is_renaming()"
zt_ok "static CHR-019 invariants"

CL=targets/chrome/tests/closure
zt_step "closure: v171 rename IME, editing, clipboard, capture-guard & focus-return suite" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path "$CL/Cargo.toml" -- --test-threads=1 v171_rename_resize

zt_step "non-regression gate_chr_tabbar" bash verify/gates/gate_chr_tabbar.sh
zt_step "non-regression gate_chr_keys" bash verify/gates/gate_chr_keys.sh
zt_validate_stack
echo "PASS gate_chr_v171_rename"
