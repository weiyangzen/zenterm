#!/usr/bin/env bash
# MST-003 oracle: all-leaf closure + workspace-wide security audit + visual craft approvals + boundaries.
. "$(dirname "$0")/../lib/env.sh"
R=blueprints/reports/wave1_leaves_closure.md
[ -s "$R" ] || zt_fail "missing $R"
for k in TRM-005 CHR-004 FIL-004 cargo-deny cargo-audit unsafe golden boundaries; do grep -qi -- "$k" "$R" || zt_fail "$R lacks '$k'"; done
for g in trm_closure chr_closure fil_closure; do zt_step "leaf closure $g" bash verify/gates/gate_$g.sh; done
zt_step "cargo-deny (advisories bans licenses sources)" cargo deny --log-level error check
zt_step "cargo-audit" cargo audit -q
zt_step "workspace unsafe audit" python3 verify/lib/unsafe_audit.py
zt_step "secret scan" python3 verify/lib/secret_scan.py
for l in term chrome files; do [ -s verify/golden_approved/$l.sha256 ] || zt_fail "no approved $l goldens"
  grep -q -- '-dark.png' verify/golden_approved/$l.sha256 && grep -q -- '-light.png' verify/golden_approved/$l.sha256 || zt_fail "$l goldens must cover Dark and Light"; done
zt_ok "Dark/Light golden approvals for all leaves"
zt_validate_stack
echo "PASS gate_mst_wave1_leaves"
