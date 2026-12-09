#!/usr/bin/env bash
# TRM-013 oracle: Serial / Telnet (permanent red CLEARTEXT badge) / Mosh backends,
# Broadcast Input pane participation & border, and zt template/broadcast CLI.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh

zt_crate_checks zenterm-pty zenterm-term-view zenterm-sh
zt_step "unsafe audit TRM-013" python3 verify/lib/unsafe_audit.py zenterm-pty zenterm-term-view zenterm-sh

# Verify Telnet permanent cleartext warning & Broadcast guard exist in term-view
grep -q "CLEARTEXT · TELNET" targets/term/crates/zenterm-term-view/src/overlay.rs || zt_fail "missing permanent Telnet cleartext banner"
grep -q "BROADCAST · " targets/term/crates/zenterm-term-view/src/overlay.rs || zt_fail "missing Broadcast Input pill"
grep -q "HostRequest::BroadcastBytes" targets/term/crates/zenterm-term-view/src/view.rs || zt_fail "missing BroadcastBytes emission"
zt_ok "TRM-013 Telnet cleartext & Broadcast Input guards"

echo "PASS gate_trm_v16_channels"
