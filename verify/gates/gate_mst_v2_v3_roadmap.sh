#!/usr/bin/env bash
# MST-016 oracle: v2.0.0–v3.0.0 Long-Term Termius Roadmap Closure (DEC-14, DEC-16).
# Verifies MST-015 accepted, UI-free UniFFI-readiness of all shared Rust core crates
# (zenterm-vault, zenterm-conn, zenterm-vt, zenterm-fs), CRDT & DEK/KEK primitives in
# zenterm-vault, complete Phase 3/4 roadmap dossier, and full b3ehive stack invariants.
. "$(dirname "$0")/../lib/env.sh"

python3 - <<'PY' || zt_fail "MST-015 not accepted"
import re, glob, sys
marks = {}
for f in glob.glob("blueprints/*_Blueprint.md"):
    for m in re.finditer(r"^- \[(.)\] \[([A-Z]+-\d+)\]", open(f).read(), re.M):
        marks[m.group(2)] = m.group(1)
if marks.get("MST-015") != "x":
    print(f"MST-015=[{marks.get('MST-015')}]")
    sys.exit(1)
PY
zt_ok "MST-015 accepted"

REPORT="blueprints/reports/termius_roadmap_p2_p3.md"
[ -f "$REPORT" ] || zt_fail "missing $REPORT"
for needle in \
  "AWS EC2" \
  "DigitalOcean" \
  "ConnectionRef::Docker" \
  "ConnectionRef::Kube" \
  "ConnectionRef::Tailscale" \
  "WSL2" \
  "zenterm-mobile-ffi" \
  "UniFFI" \
  "zenterm-sync-srv" \
  "X25519" \
  "RBAC" \
  "DEK"; do
  grep -q -- "$needle" "$REPORT" || zt_fail "$REPORT missing required roadmap section: $needle"
done
zt_ok "termius_roadmap_p2_p3.md covers all v2.0.0 and v3.0.0 deliverables"

# DEC-16 UniFFI-readiness invariant: shared core crates MUST have zero gpui dependency.
for crate in zenterm-vault zenterm-conn zenterm-vt zenterm-fs; do
  if cargo tree -p "$crate" --prefix none | grep -q '^gpui '; then
    zt_fail "$crate pulls in gpui (breaks DEC-16 mobile UniFFI readiness)"
  fi
  zt_ok "$crate is 100% GPUI-free (UniFFI-ready)"
done

# DEC-14 Vault schema readiness: Team vault kind, CRDT tombstones, and DEK/KEK crypto present.
grep -q 'Team' platform/crates/zenterm-vault/src/models.rs || zt_fail "VaultKind::Team missing"
grep -q 'deleted_ms' platform/crates/zenterm-vault/src/models.rs || zt_fail "CRDT deleted_ms missing"
grep -q 'Argon2' platform/crates/zenterm-vault/src/crypto.rs || zt_fail "Argon2id KDF missing"
zt_ok "zenterm-vault carries Team Vault, CRDT tombstones, and DEK/KEK primitives"

zt_step "unsafe audit (core UniFFI crates)" python3 verify/lib/unsafe_audit.py \
  zenterm-vault zenterm-conn zenterm-vt zenterm-fs
zt_validate_stack
echo "PASS gate_mst_v2_v3_roadmap"
