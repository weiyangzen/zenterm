#!/usr/bin/env bash
# CHR-023 oracle: Headless Agent Dashboard & interactive Sugiyama DAG canvas in WindowShell.
. "$(dirname "$0")/../lib/env.sh"

zt_crate_checks zenterm-window-shell
zt_step "unsafe audit (window-shell)" python3 verify/lib/unsafe_audit.py zenterm-window-shell

for f in agent_dashboard.rs dag_canvas.rs; do
  if grep -rnE 'rgb\(0x|rgba\(0x|hsla\([0-9]' "targets/chrome/crates/zenterm-window-shell/src/view/$f" | grep -v '^\s*//'; then
    zt_fail "hard-coded colors in $f (use DesignTokens)"
  fi
done
zt_ok "token-driven styling in agent_dashboard.rs & dag_canvas.rs"

CL=targets/chrome/tests/closure
zt_step "closure: v180 agent dashboard & DAG suite" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path "$CL/Cargo.toml" -- --test-threads=1 v180_agent_dashboard
zt_validate_stack
echo "PASS gate_chr_v180_agent_dashboard"
