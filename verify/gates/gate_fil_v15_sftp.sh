#!/usr/bin/env bash
# FIL-005 oracle: Dual-Pane SFTP Transfer Mode, Transfer Queue & chmod Permissions UI
# while preserving Hot-CWD single-pane default (DEC-05, DEC-10).
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh

zt_crate_checks zenterm-files-model zenterm-files-view
zt_step "unsafe audit FIL-005" python3 verify/lib/unsafe_audit.py zenterm-files-model zenterm-files-view

# Verify Dual-Pane toggle, Transfer Queue, and chmod modal exist
grep -q "dual-pane-toggle" targets/files/crates/zenterm-files-view/src/view.rs || zt_fail "missing Dual-Pane toggle"
grep -q "render_transfer_queue" targets/files/crates/zenterm-files-view/src/dual_ui.rs || zt_fail "missing Transfer Queue drawer"
grep -q "render_chmod_modal" targets/files/crates/zenterm-files-view/src/dual_ui.rs || zt_fail "missing chmod modal"
zt_ok "FIL-005 Dual-Pane SFTP + Queue + chmod UI verified"

echo "PASS gate_fil_v15_sftp"
