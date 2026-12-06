#!/usr/bin/env bash
# MST-007 oracle (headless): operator test session done + Zenterm v1.1.0 published.
# Checks the evidence of the operator-scheduled GUI session (approved settings goldens), the
# filled author contacts, the published GitHub pre-release and its checksums. Opens no windows.
. "$(dirname "$0")/../lib/env.sh"
grep -qE '^- \[x\] \[MST-006\]' blueprints/00_Master_Blueprint.md || zt_fail "MST-006 not accepted"
A=packaging/author.env
python3 - "$A" <<'PY' || zt_fail "author.env: ZENTERM_AUTHOR_NAME and at least one contact must be filled"
import sys
vals = {}
for line in open(sys.argv[1]):
    line = line.strip()
    if line and not line.startswith("#") and "=" in line:
        k, v = line.split("=", 1); vals[k] = v.strip().strip('"')
contacts = [k for k in ("GITHUB", "LINKEDIN", "X", "WECHAT", "EMAIL", "WEBSITE") if vals.get(f"ZENTERM_AUTHOR_{k}")]
sys.exit(0 if vals.get("ZENTERM_AUTHOR_NAME") and contacts else 1)
PY
zt_ok "author contacts filled"
G=targets/chrome/crates/zenterm-settings-view/tests/golden; S=verify/golden_approved/settings.sha256
[ -s "$S" ] || zt_fail "settings goldens not approved ($S)"
for sc in settings-env settings-about; do for th in dark light; do
  grep -q "  $sc-$th.png$" "$S" || zt_fail "$S lacks $sc-$th.png"; [ -f "$G/$sc-$th.png" ] || zt_fail "missing $G/$sc-$th.png"; done; done
(cd "$G" && shasum -a 256 -c "$ZT_ROOT/$S" >/dev/null) || zt_fail "settings golden files differ from the approved hashes"
zt_ok "settings goldens (env/about × dark/light) approved and matching"
R=blueprints/reports/zenterm_v11_closure.md; [ -s "$R" ] || zt_fail "missing $R"
for k in "v1.1.0" GLOBAL TAB PAGE "new terminals" secret "known limitations" Linux golden; do grep -qi -- "$k" "$R" || zt_fail "$R lacks '$k'"; done
zt_ok "v1.1 closure report"
python3 - <<'PY' || zt_fail "GitHub pre-release v1.1.0 incomplete"
import json, subprocess, sys, hashlib, os
rel = json.loads(subprocess.check_output(["gh", "release", "view", "v1.1.0", "--repo", "weiyangzen/zenterm", "--json", "isPrerelease,assets"], text=True))
names = {a["name"] for a in rel["assets"]}
need = {"Zenterm-1.1.0-arm64.dmg", "zenterm-sh-aarch64-apple-darwin", "zenterm-sh-x86_64-unknown-linux-musl",
        "zenterm-sh-aarch64-unknown-linux-musl", "zenterm.cdx.json", "SHA256SUMS",
        "zenterm-1.1.0-x86_64-linux.tar.gz", "zenterm-1.1.0-x86_64-linux.tar.gz.sha256"}
missing = need - names
if missing: print("missing assets:", sorted(missing)); sys.exit(1)
if not rel["isPrerelease"]: print("v1.1.0 must be marked pre-release (community testing)"); sys.exit(1)
sums = subprocess.check_output(["gh", "release", "download", "v1.1.0", "--repo", "weiyangzen/zenterm", "-p", "SHA256SUMS", "-O", "-"], text=True)
want = dict(reversed(l.split()) for l in sums.splitlines() if l.strip())
local = "target/release-bundle/Zenterm-1.1.0-arm64.dmg"
got = hashlib.sha256(open(local, "rb").read()).hexdigest() if os.path.exists(local) else None
if want.get("Zenterm-1.1.0-arm64.dmg") != got: print("published dmg checksum does not match the local release bundle"); sys.exit(1)
print("ok: v1.1.0 pre-release with all assets; dmg checksum matches")
PY
zt_validate_stack
echo "PASS gate_mst_v11_release"
