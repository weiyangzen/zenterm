#!/usr/bin/env bash
# FIL-006 oracle: Remote SSH Live Server Stats & Process Monitor following HotCwdBus.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh

zt_crate_checks zenterm-side-widgets
zt_step "unsafe audit FIL-006" python3 verify/lib/unsafe_audit.py zenterm-side-widgets

grep -q "HybridSysSource" targets/files/crates/zenterm-side-widgets/src/remote.rs || zt_fail "missing HybridSysSource"
grep -q "HybridProcessProbe" targets/files/crates/zenterm-side-widgets/src/remote.rs || zt_fail "missing HybridProcessProbe"
zt_ok "FIL-006 remote SSH telemetry widget adapters verified"

echo "PASS gate_fil_v16_remote_stats"
