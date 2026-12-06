#!/usr/bin/env bash
# CHR-010 oracle (headless): the Settings → Environment "Paste bash" box
# (blueprints/V131_ENV_PASTE_SPEC.md §2.2). The interaction suite drives the real SettingsView in
# the real window shell on the GPUI test platform (no real window, no focus stealing): click the
# box, ⌘V from the clipboard, live lint + preview (new / changed / same, masked secrets), ⌘↩ and
# the Import button (merge, one env.set per touched layer, error lines kept in the box),
# # @tab / # @page markers, typing / editing keys / Esc / Clear, Copy as bash round trip, and an
# in-process zenterm-srv daemon persisting GLOBAL / TAB / PAGE resolved by a new terminal.
. "$(dirname "$0")/../lib/env.sh"
CR="zenterm-settings-view"
zt_crate_checks $CR
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py $CR

V=targets/chrome/crates/zenterm-settings-view/src
for sym in "fn import_paste" "fn paste_key" "fn copy_layer_as_bash" "fn merge" "fn import_status" "fn to_bash" "parse_bash" '"no-layer"' '"secret-plain"' "settings-paste-box" "settings-paste-import" "settings-copy-bash"; do
  grep -rq -- "$sym" "$V" || zt_fail "settings view lacks $sym"
done
grep -q "settings-add-variable" "$V/view/env.rs" || zt_fail "+ Variable must stay as the secondary path"
for code in no-layer secret-plain; do
  grep -q "\`$code\`" blueprints/V131_ENV_PASTE_SPEC.md || zt_fail "lint code $code missing from the spec table"
done
zt_ok "paste box, merge, Copy as bash and view lint codes present"

CL=targets/chrome/tests/closure
F=$CL/tests/closure/settings_paste.rs
[ -f "$F" ] || zt_fail "missing $F"
grep -q "^mod settings_paste;" $CL/tests/closure/main.rs || zt_fail "settings_paste not registered in the closure suite"
for t in paste_lints_previews_and_imports_into_every_layer import_merges_and_marks_new_changed_same typing_editing_keys_escape_and_clear markers_for_missing_layers_and_secrets copy_as_bash_round_trips imported_layers_persist_and_reach_new_terminals; do
  grep -q "fn $t" "$F" || zt_fail "closure suite lacks test '$t'"
done
grep -q "cmd-v" "$F" && grep -q "write_to_clipboard" "$F" || zt_fail "the paste must go through the clipboard and ⌘V"
zt_step "closure: paste box suite (headless)" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path $CL/Cargo.toml -- --test-threads=1 settings_paste
zt_step "non-regression: gate_chr_settings_env" bash verify/gates/gate_chr_settings_env.sh
zt_step "non-regression: gate_chr_settings" bash verify/gates/gate_chr_settings.sh
zt_validate_stack
echo "PASS gate_chr_settings_paste"
