#!/usr/bin/env bash
# FIL-008 oracle: Visibility-gated polling for FilesView, SysinfoView, and ProcessesView.
. "$(dirname "$0")/../lib/env.sh"

zt_crate_checks zenterm-files-view zenterm-side-widgets
zt_step "unsafe audit (files scale crates)" python3 verify/lib/unsafe_audit.py zenterm-files-view zenterm-side-widgets

grep -q "fn set_visible" targets/files/crates/zenterm-files-view/src/lib.rs \
  || zt_fail "FilesBlock must implement BlockView::set_visible"
grep -q "fn set_visible" targets/files/crates/zenterm-side-widgets/src/lib.rs \
  || zt_fail "WidgetBlock must implement BlockView::set_visible"
grep -q "if !self.visible" targets/files/crates/zenterm-files-view/src/view.rs \
  || zt_fail "FilesView::tick must gate on self.visible"
grep -q "if !self.visible" targets/files/crates/zenterm-side-widgets/src/views.rs \
  || zt_fail "SysinfoView::sample must gate on self.visible"
zt_ok "FilesView, SysinfoView, ProcessesView implement visibility-gated polling"

zt_validate_stack
echo "PASS gate_fil_v170_scale"
