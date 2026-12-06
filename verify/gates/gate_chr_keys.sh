#!/usr/bin/env bash
# CHR-006 oracle (headless): chrome and pane shortcut gaps (blueprints/V12_FIXES_SPEC.md §2, chrome
# table). Ctrl+Tab / Ctrl+Shift+Tab next / previous PAGE (the single Ctrl exception), Cmd+] / Cmd+[
# pane cycling, Cmd+Opt+Arrows directional focus over zenterm-layout rects, Cmd+Shift+W close PAGE,
# Cmd+Shift+Enter magnify alias; the CHR-004 collision proof extended; docs/SHORTCUTS.md checked
# against all_bindings(). Pure unit / closure tests: opens no windows.
. "$(dirname "$0")/../lib/env.sh"
CR="zenterm-two-layer-tabbar zenterm-window-shell"
zt_crate_checks $CR
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py $CR

K=targets/chrome/crates/zenterm-two-layer-tabbar/src/keys.rs
for sym in "fn ctrl_exceptions" "fn all_bindings" "fn route_chrome" "ClosePage" "FocusNext" "FocusPrev" "FocusDir(PaneDir"; do
  grep -q "$sym" "$K" || zt_fail "tabbar grammar lacks $sym"
done
grep -q "route_chrome" targets/chrome/crates/zenterm-window-shell/src/keys.rs || zt_fail "window shell must plan chords through route_chrome"
grep -q "fn focus_pane" targets/chrome/crates/zenterm-window-shell/src/view/mod.rs || zt_fail "window shell lacks pane focus navigation"
zt_ok "grammar and shell entry points present"

D=docs/SHORTCUTS.md
[ -s "$D" ] || zt_fail "missing $D"
for s in "## Terminal pane" "## Chrome and panes" "## App menu" "keymodel.ts" "term-model.ts" "iTerm2" "ctrl_tab_exception=chrome" "pane_nav=cmd_opt_arrows"; do
  grep -q "$s" "$D" || zt_fail "$D lacks \"$s\""
done
zt_ok "$D sections and references present"

CL=targets/chrome/tests/closure
for t in zero_shortcut_collision v12_chrome_bindings_plan shortcuts_doc_matches_bindings; do
  grep -q "fn $t" $CL/tests/closure/shortcuts.rs || zt_fail "closure suite lacks test '$t'"
done
zt_step "closure: collision proof + docs/SHORTCUTS.md vs all_bindings()" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path $CL/Cargo.toml -- --test-threads=1 shortcuts
zt_step "closure suite (non-regression)" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path $CL/Cargo.toml -- --test-threads=1
zt_validate_stack
echo "PASS gate_chr_keys"
