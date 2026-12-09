#!/usr/bin/env bash
# TRM-012 oracle: Production SSH RemoteSession wiring, Auto-Reconnect,
# FillSnippet explicit trigger, 0600 Session Output Logging, and zt ssh/hosts/tunnel CLI.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh

zt_crate_checks zenterm-pty zenterm-term-view zenterm-sh
zt_step "unsafe audit TRM-012" python3 verify/lib/unsafe_audit.py zenterm-pty zenterm-term-view zenterm-sh

# Verify explicit FillSnippet never triggers automatically on PTY output
if grep -rn "FillSnippet" targets/term/crates/zenterm-term-view/src/session.rs | grep -v "//"; then
  zt_fail "FillSnippet must only execute on explicit BlockCommand, never on terminal output"
fi
zt_ok "TRM-012 explicit FillSnippet security boundary"

# Verify zt CLI subcommands help & parsing
zt_step "zt hosts/tunnel/ssh tests" cargo test -p zenterm-sh vault_cli
zt_step "session_log 0600 test" cargo test -p zenterm-term-view session_log

echo "PASS gate_trm_v15_ssh"
