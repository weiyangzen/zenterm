#!/usr/bin/env bash
# MST-002 oracle: Wave-0 1:1 learn + security threat-model closure. Master re-runs every learn oracle.
. "$(dirname "$0")/../lib/env.sh"
for g in gate_lrn_manifest gate_lrn_backend gate_lrn_frontend gate_lrn_zenpi_canon gate_lrn_transform_contract gate_lrn_diff_fixtures; do
  zt_step "re-run $g" bash "verify/gates/$g.sh"
done
zt_step "check_depth over all learn notes" python3 "$HOME/.claude/skills/learn-cron-builder/scripts/check_depth.py" --depth how --map blueprints/learn/depth_map.tsv blueprints/learn
python3 - <<'PY'
import re,sys
s=open("blueprints/01_Learn_WaveTerm_1to1_Blueprint.md").read()
open_items=re.findall(r"^- \[[ _]\] \[(LRN-\d+)\]", s, re.M)
if open_items: print("FAIL: learn items not accepted:", open_items); sys.exit(1)
r=open("blueprints/reports/wave0_learn_closure.md").read()
for k in ["source_manifest","518","1080","T-01","LRN-006","Wave-1"]:
    if k not in r: print(f"FAIL: closure report lacks '{k}'"); sys.exit(1)
print("ok: all LRN items [x]; closure report present")
PY
echo "PASS gate_mst_wave0_learn"
