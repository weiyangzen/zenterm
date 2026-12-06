#!/usr/bin/env bash
# CHR-007 oracle (headless): Settings "+ Variable" saves (blueprints/V12_FIXES_SPEC.md §3). The
# interaction suite drives the real SettingsView through the real window shell on the GPUI test
# platform (TestAppContext: no real window, no focus stealing): click "+ Variable", type, Tab,
# type, Enter; click elsewhere; switch scope; close (scrim, Cmd+W); leave the window; reopen;
# invalid rows; and GLOBAL / TAB / PAGE through an in-process zenterm-srv daemon (MemoryStore
# secrets) into settings.toml [env] and workspace / tab meta, resolved by a new terminal.
. "$(dirname "$0")/../lib/env.sh"
CR="zenterm-settings-view zenterm-window-shell"
zt_crate_checks $CR
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py $CR

# Root-cause fix: the ephemeral overlay occludes the scrim (a click inside it must not close it).
grep -q "occlude()" targets/chrome/crates/zenterm-window-shell/src/view/pane.rs || zt_fail "overlay pane must occlude the scrim"
V=targets/chrome/crates/zenterm-settings-view/src
for sym in "fn flush_all" "on_release" "on_app_quit" "observe_window_activation" "fn commit_on_press_elsewhere" "fn partial_entries"; do
  grep -rq "$sym" "$V" || zt_fail "settings view lacks $sym (commit-and-save on every exit path)"
done
zt_ok "root-cause fix and exit-path hooks present"

CL=targets/chrome/tests/closure
F=$CL/tests/closure/settings_env.rs
[ -f "$F" ] || zt_fail "missing $F"
grep -q "^mod settings_env;" $CL/tests/closure/main.rs || zt_fail "settings_env not registered in the closure suite"
for t in clicks_inside_the_overlay_never_close_it add_variable_type_tab_enter_saves every_exit_path_commits_and_saves invalid_rows_keep_input_and_show_their_reason layers_persist_through_the_real_daemon; do
  grep -q "fn $t" "$F" || zt_fail "closure suite lacks test '$t'"
done
grep -q "SettingsFactory::new" "$F" && grep -q "open_main_window" "$F" || zt_fail "the suite must mount the real factory in the real window shell"
grep -q "TestAppContext" "$F" || zt_fail "the suite must run on the GPUI test platform"
grep -q "zenterm_srv::Server::start_with" "$F" && grep -q "MemoryStore" "$F" || zt_fail "GLOBAL must go through an in-process daemon with MemoryStore secrets"
zt_step "closure: Settings interaction suite (headless)" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path $CL/Cargo.toml -- --test-threads=1 settings_env
zt_step "closure suite (non-regression)" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path $CL/Cargo.toml -- --test-threads=1
zt_validate_stack
echo "PASS gate_chr_settings_env"
