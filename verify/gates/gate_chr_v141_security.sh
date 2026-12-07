#!/usr/bin/env bash
# CHR-013 oracle: Settings -> Security opt-in `term.allow_pty_inject` double confirmation switch
# and WindowShell::set_typography propagation across theme switches (V141 §2.3).
. "$(dirname "$0")/../lib/env.sh"

zt_crate_checks zenterm-settings-view zenterm-window-shell
zt_step "unsafe audit (settings + shell)" python3 verify/lib/unsafe_audit.py zenterm-settings-view zenterm-window-shell

if grep -rnE 'rgb\(0x|rgba\(0x|hsla\([0-9]' targets/chrome/crates/zenterm-settings-view/src/view/security.rs | grep -v '^\s*//'; then
  zt_fail "hard-coded colors in security.rs (must use DesignTokens / Style)"
fi
zt_ok "security.rs token-driven styling"

zt_step "chrome closure: v141_security_switch" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" \
  cargo test --manifest-path targets/chrome/tests/closure/Cargo.toml \
  security_switch_requires_double_confirm_and_typography_persists_across_theme -- --test-threads=1

zt_step "non-regression theme_state + ui_state (headless)" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" \
  cargo test --manifest-path targets/chrome/tests/closure/Cargo.toml theme_state -- --test-threads=1
zt_step "non-regression gate_chr_settings_paste" bash verify/gates/gate_chr_settings_paste.sh
zt_step "non-regression gate_chr_bento" bash verify/gates/gate_chr_bento.sh
zt_validate_stack
echo "PASS gate_chr_v141_security"
