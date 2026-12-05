#!/usr/bin/env bash
# LRN-004 oracle: zenpi two-layer canon + visual-craft token canon + security threat-model canon.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; cd "$ROOT"
C=blueprints/learn/canon
fail(){ echo "FAIL: $*"; exit 1; }
for f in zenpi_two_layer_tabs.md zenterm_visual_craft_tokens.md zenterm_security_threat_model.md; do
  [ -s "$C/$f" ] || fail "missing $C/$f"
done
Z=$C/zenpi_two_layer_tabs.md
grep -q '833c508' "$Z" || fail "zenpi canon not pinned to 833c508"
N=$(grep -oE '(project_workspace|tui|directory_picker)\.rs:[0-9]+' "$Z" | sort -u | wc -l | tr -d ' ')
[ "$N" -ge 15 ] || fail "zenpi canon cites only $N distinct zenpi file:line anchors (<15)"
for k in 'OpenOutcome' 'Selected' 'last' 'worktree' 'Layer.?1' 'Layer.?2' 'close'; do grep -qiE "$k" "$Z" || fail "zenpi canon lacks '$k'"; done
# every cited anchor must point to an existing line in the pinned zenpi tree
python3 - "$Z" <<'PY'
import re,sys,os
s=open(sys.argv[1]).read(); base="/Users/mac/_from_50.14/Github/zenpi/src"
for f,l in set(re.findall(r'((?:project_workspace|tui|directory_picker)\.rs):(\d+)',s)):
    n=sum(1 for _ in open(os.path.join(base,f),errors="ignore"))
    if int(l)<1 or int(l)>n: print(f"FAIL: anchor {f}:{l} beyond EOF {n}"); sys.exit(1)
print("ok: zenpi anchors resolve")
PY
V=$C/zenterm_visual_craft_tokens.md
for k in '34 ?px' '30 ?px' 'OKLCH' 'Sage' 'Cobalt' 'Amber' 'Orchid' 'Teal' 'Coral' 'hairline' '120 ?ms' 'tabular' 'Reduce Motion' '1\.5 ?px' '60 ?%' 'Dark' 'Light'; do
  grep -qiE "$k" "$V" || fail "visual canon lacks '$k'"
done
S=$C/zenterm_security_threat_model.md
for k in 'PEERCRED' '0600' 'OSC 52' 'OSC 8' '21 ?t' '201~' 'known_hosts' 'symlink' 'XSS|<script>' 'worktree' 'cargo-deny' 'Keychain'; do
  grep -qiE "$k" "$S" || fail "threat model lacks '$k'"
done
T=$(grep -cE '^\| *T-[0-9]+' "$S" || true)
[ "$T" -ge 10 ] || fail "threat model has $T threat rows (<10 'T-NN' rows)"
grep -qE 'gate_[a-z_]+\.sh' "$S" || fail "threat model rows must name blocking gates"
echo "PASS gate_lrn_zenpi_canon"
