#!/usr/bin/env bash
# LRN-005 oracle: clean-room Rust transform contract over 100% of in-scope WaveTerm rows.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; cd "$ROOT"
L=blueprints/learn
CHECK_DEPTH="$HOME/.claude/skills/learn-cron-builder/scripts/check_depth.py"
for f in target_contract.md mapping_policy.tsv validation_policy.md traceability_index.tsv file_learn_index.tsv folder_learn_index.tsv; do
  [ -s "$L/$f" ] || { echo "FAIL: missing $L/$f"; exit 1; }
done
[ -d "$L/rationale" ] || { echo "FAIL: missing $L/rationale/"; exit 1; }
python3 - <<'PY'
import sys, os, re, fnmatch
L="blueprints/learn"
def fail(m): print("FAIL:", m); sys.exit(1)
tc=open(f"{L}/target_contract.md").read().lower()
for f in ["source contract","target contract","source scope","output root","mapping policy","validation policy","traceability policy","rollback policy","completion gate"]:
    if f not in tc: fail(f"target_contract.md lacks field '{f}'")
CRATES={"zenterm-view-api","zenterm-core","zenterm-store","zenterm-wps","zenterm-rpc","zenterm-secrets","zenterm-config","zenterm-layout","zenterm-cwd","zenterm-conn","zenterm-fs","zenterm-srv",
 "zenterm-pty","zenterm-shell-integration","zenterm-durable-job","zenterm-vt","zenterm-sh","zenterm-term-view",
 "zenterm-workspace-model","zenterm-two-layer-tabbar","zenterm-window-shell",
 "zenterm-files-model","zenterm-file-preview","zenterm-files-view","zenterm-side-widgets","zenterm-desktop"}
MODES={"one_to_one","one_to_many","many_to_one","generated_support"}
rows=[l.rstrip("\n").split("\t") for l in list(open(f"{L}/source_manifest.tsv"))[1:]]
inscope={r[1]:r for r in rows if r[10]=="understand"}
disp={l.split("\t")[0]:l.rstrip("\n").split("\t") for l in list(open(f"{L}/disposition_matrix.tsv"))[1:]}
def tsv(name):
    lines=[l.rstrip("\n").split("\t") for l in open(f"{L}/{name}") if l.strip()]
    return lines[0], lines[1:]
h,tr=tsv("traceability_index.tsv")
need=["source_path","source_hash","disposition","target_crates","mapping_mode","invariants","note"]
for c in need:
    if c not in h: fail(f"traceability_index.tsv lacks column {c}")
ix={c:i for i,c in enumerate(h)}
seen=set()
for r in tr:
    p=r[ix["source_path"]]
    if p not in inscope: fail(f"traceability row outside in-scope manifest: {p}")
    if p in seen: fail(f"duplicate traceability row {p}")
    seen.add(p)
    if r[ix["source_hash"]]!=inscope[p][4]: fail(f"hash mismatch {p}")
    crates=[c.strip() for c in r[ix["target_crates"]].split(",") if c.strip()]
    if not crates or any(c not in CRATES for c in crates): fail(f"unknown/empty target crate for {p}: {crates}")
    if r[ix["mapping_mode"]] not in MODES: fail(f"bad mapping_mode {p}")
    if len(r[ix["invariants"]].strip())<12: fail(f"invariants too thin for {p}")
    if not os.path.isfile(r[ix["note"]]): fail(f"note missing {r[ix['note']]}")
missing=set(inscope)-seen
if missing: fail(f"{len(missing)} in-scope rows unmapped, e.g. {sorted(missing)[:3]}")
p0={p for p in inscope if disp[p][1] in ("harden_port","redesign_clean","port_p0","replace_redesign")}
print(f"ok: traceability 1:1 over {len(inscope)} in-scope rows ({len(p0)} P0/harden rows mapped)")
h,fl=tsv("file_learn_index.tsv")
fl_paths={r[h.index("source_path")] for r in fl}
if fl_paths!=set(inscope): fail(f"file_learn_index != in-scope rows ({len(set(inscope)-fl_paths)} missing)")
h,fo=tsv("folder_learn_index.tsv")
rules=[l.split("\t")[0] for l in open(f"{L}/depth_map.tsv") if l.endswith("\tcurrent_folder_learn.md\n") or "/current_folder_learn.md\t" in l]
folders={g.split("/current_folder_learn.md")[0] for g in rules}
fo_paths={r[h.index("folder")] for r in fo}
if fo_paths!=folders: fail(f"folder_learn_index != folder set ({len(folders-fo_paths)} missing)")
h,mp=tsv("mapping_policy.tsv")
for c in ["source_glob","target_crates","mapping_mode","disposition","rationale"]:
    if c not in h: fail(f"mapping_policy.tsv lacks column {c}")
# every crate that receives rows has a rationale note
used=set()
for r in tr: used.update(c.strip() for c in r[ix["target_crates"]].split(","))
for c in used:
    if not os.path.isfile(f"{L}/rationale/{c}_rationale.md"): fail(f"missing rationale/{c}_rationale.md")
# non-author review sample
rv=f"{L}/rationale/review_sample.md"
if not os.path.isfile(rv): fail("missing rationale/review_sample.md (non-author review)")
t=open(rv).read()
n=len(re.findall(r"^\|\s*R-\d+", t, re.M))
if n<12: fail(f"review sample has {n} rows (<12)")
if not re.search(r"reviewer:\s*\S+", t) or not re.search(r"author[s]?:\s*\S+", t): fail("review_sample must name reviewer and author(s)")
rvw=re.search(r"reviewer:\s*(\S+)", t).group(1); aut=re.search(r"author[s]?:\s*([^\n]+)", t).group(1)
if rvw in aut: fail("reviewer must be non-author")
for v in re.findall(r"^\|\s*R-\d+[^\n]*", t, re.M):
    if not re.search(r"\b(upheld|downgraded|rejected)\b", v): fail(f"review row lacks verdict: {v[:60]}")
print("ok: contract files, indexes, rationale, non-author review")
PY
python3 "$CHECK_DEPTH" --depth how "$L/rationale"
echo "PASS gate_lrn_transform_contract"
