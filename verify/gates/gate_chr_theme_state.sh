#!/usr/bin/env bash
# CHR-011 oracle (headless): theme switch and crash-safe UI state
# (blueprints/V131_ENV_PASTE_SPEC.md §2.3). The suite drives the real window shell (and the real
# SettingsView) on the GPUI test platform (no real window, no focus stealing): the rail theme
# button, View ▸ Theme actions and Settings ▸ Appearance switch the theme live and write
# settings.toml at once (comments kept, 0600, System removes the key); the rail is written on
# toggle and the window bounds 300 ms after the last resize to ui-state.json (0600); a second app
# started over the same files without a quit ("crash") restores theme, rail and window; bounds
# off every display and a torn file fall back to defaults.
. "$(dirname "$0")/../lib/env.sh"
CR="zenterm-window-shell zenterm-settings-view"
zt_crate_checks $CR
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py $CR

S=targets/chrome/crates/zenterm-window-shell/src
for sym in "ThemeSystem" "ThemeLight" "ThemeDark" "ToggleTheme" 'name: "Theme"' "fn toggle_theme" "rail-theme" "Icon::Sun" "Icon::Moon" "observe_window_bounds" "BOUNDS_DEBOUNCE_MS: u64 = 300" "MIN_VISIBLE: f32 = 64.0" "pub state_file" "0o600" "fs::rename"; do
  grep -rqF -- "$sym" "$S" || zt_fail "window shell lacks $sym"
done
V=targets/chrome/crates/zenterm-settings-view/src
for sym in "HostRequest::SetTheme" "read_theme_pin" "settings-theme-" "const ABOUT_ITEM: usize = 3"; do
  grep -rqF -- "$sym" "$V" || zt_fail "settings view lacks $sym"
done
zt_ok "theme controls, ui-state file and Appearance section present"

CL=targets/chrome/tests/closure
F=$CL/tests/closure/theme_state.rs
[ -f "$F" ] || zt_fail "missing $F"
grep -q "^mod theme_state;" $CL/tests/closure/main.rs || zt_fail "theme_state not registered in the closure suite"
for t in rail_button_and_menu_switch_and_save_the_theme settings_appearance_switches_and_follows_the_rail theme_rail_and_window_survive_a_crash bad_state_falls_back_to_defaults; do
  grep -q "fn $t" "$F" || zt_fail "closure suite lacks test '$t'"
done
grep -q "TestAppContext" "$F" && grep -q "open_main_window" "$F" || zt_fail "the suite must run the real shell on the GPUI test platform"
grep -q "advance_clock" "$F" || zt_fail "the bounds debounce must be tested on the test clock"
zt_step "unit: ui_state" cargo test -q -p zenterm-window-shell ui_state
zt_step "closure: theme + crash-safe state suite (headless)" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path $CL/Cargo.toml -- --test-threads=1 theme_state
zt_step "non-regression: gate_chr_settings_paste" bash verify/gates/gate_chr_settings_paste.sh
zt_step "non-regression: gate_chr_bento" bash verify/gates/gate_chr_bento.sh
zt_step "non-regression: gate_chr_window_shell" bash verify/gates/gate_chr_window_shell.sh
zt_validate_stack
echo "PASS gate_chr_theme_state"
