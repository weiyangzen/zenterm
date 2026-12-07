#!/usr/bin/env bash
# TRM-009 oracle: zt agentic layout CRUD (grid, close, move, layout tree|resize|balance|optimize,
# tab list|new|switch|close, placement/target/tab flags on run/term/view/edit/ssh, rich blocks),
# strictly UDS-only for mutating/layout ops, static musl <= 6 MB, non-regression gate_trm_wsh (V14 §2.2).
. "$(dirname "$0")/../lib/env.sh"

zt_crate_checks zenterm-sh
zt_step "unsafe audit (zenterm-sh)" python3 verify/lib/unsafe_audit.py zenterm-sh

zt_step "zt-min macOS build" cargo build -p zenterm-sh --profile zt-min
TD="$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys;print(json.load(sys.stdin)["target_directory"])')"
ZT="$TD/zt-min/zenterm-sh"
MAX=$((6*1024*1024))
SZ=$(stat -f %z "$ZT")
[ "$SZ" -le "$MAX" ] || zt_fail "macOS zenterm-sh $SZ > 6 MB"
zt_ok "macOS zenterm-sh = $SZ bytes"

for sub in grid close move layout tab; do
  "$ZT" "$sub" --help >/dev/null 2>&1 || zt_fail "subcommand $sub missing"
  OUT="$(ZENTERM_SOCK=/nonexistent/zt.sock "$ZT" "$sub" dummy 2>&1 || true)"
  echo "$OUT" | grep -q '16162' && zt_fail "zt $sub must never emit in-band OSC 16162"
done
for sub in run term view edit ssh; do
  "$ZT" "$sub" --help | grep -q -- '--placement' || zt_fail "zt $sub missing --placement flag"
  "$ZT" "$sub" --help | grep -q -- '--root-down' || zt_fail "zt $sub missing --root-down flag"
  "$ZT" "$sub" --help | grep -q -- '--target' || zt_fail "zt $sub missing --target flag"
done
zt_ok "all v1.4 layout CRUD subcommands and placement flags present and UDS-only"

for t in grid_parses_dims_cmds_and_specs_json close_move_and_layout_validate_and_send_uds_only tab_crud_routes_over_uds_only placement_flags_and_sync_zt_exec_reply; do
  out="$(cargo test -q -p zenterm-sh "$t" 2>&1 || true)"
  echo "$out" | grep -qE "test result: ok\. [1-9]" || { echo "$out" | tail -15; zt_fail "required test '$t' missing or failing"; }
done
zt_ok "required zenterm-sh v1.4 tests passing"

zt_step "non-regression gate_trm_wsh" bash verify/gates/gate_trm_wsh.sh
zt_validate_stack
echo "PASS gate_trm_zt_layout"
