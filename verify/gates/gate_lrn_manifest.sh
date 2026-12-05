#!/usr/bin/env bash
# LRN-001 oracle: 1:1 manifest over the pinned external WaveTerm reference.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; cd "$ROOT"
python3 - <<'PY'
import os, subprocess, hashlib, sys, fnmatch
REF=os.path.expanduser("~/.cache/zenterm-ref/waveterm")
L="blueprints/learn"
def fail(m): print("FAIL:",m); sys.exit(1)
head=subprocess.run(["/usr/bin/git","-C",REF,"rev-parse","HEAD"],capture_output=True,text=True).stdout.strip()
if head!="2583a631b799234aa378f2ed9c3afbbf2b9558af": fail("ref not pinned")
files=[f for f in subprocess.run(["/usr/bin/git","-C",REF,"ls-files"],capture_output=True,text=True).stdout.split("\n") if f]
rows=[l.rstrip("\n").split("\t") for l in open(f"{L}/source_manifest.tsv")][1:]
paths=[r[1] for r in rows]
if len(paths)!=len(set(paths)): fail("duplicate manifest rows")
if set(paths)!=set(files): fail(f"manifest != ref files ({len(set(files)-set(paths))} missing, {len(set(paths)-set(files))} extra)")
ids=[r[0] for r in rows]
if len(ids)!=len(set(ids)): fail("duplicate source_id")
for r in rows:
    h=hashlib.sha256(open(os.path.join(REF,r[1]),"rb").read()).hexdigest()
    if h!=r[4]: fail(f"hash mismatch {r[1]}")
disp={l.split("\t")[0]:l.rstrip("\n").split("\t") for l in list(open(f"{L}/disposition_matrix.tsv"))[1:]}
ALLOWED={"harden_port","redesign_clean","port_p0","port_p1","clean_port","replace_redesign","drop_out_of_scope"}
if set(disp)!=set(paths): fail("disposition rows != manifest rows")
for p,d in disp.items():
    if d[1] not in ALLOWED: fail(f"bad disposition {p}: {d[1]}")
    if d[4] not in ("what","how","why"): fail(f"bad depth {p}")
by={r[1]:r for r in rows}
for p,r in by.items():
    if disp[p][1]=="drop_out_of_scope":
        if r[8]!="-" or r[10]!="audit_only": fail(f"dropped row has artifact {p}")
    else:
        if r[8]!=f"{L}/files/{p}_learn.md": fail(f"bad target_artifact {p}")
        if r[7] not in ("LRN-002","LRN-003"): fail(f"bad owner {p}")
# depth map consistency
rules=[l.rstrip("\n").split("\t")[:2] for l in open(f"{L}/depth_map.tsv") if l.strip() and not l.startswith("#")]
def depth(rel):
    d="what"
    for g,v in rules:
        if fnmatch.fnmatch(rel,g): d=v
    return d
for p,d in disp.items():
    if d[1]!="drop_out_of_scope" and depth(f"files/{p}_learn.md")!=d[4]: fail(f"depth_map disagrees for {p}")
txt=open(f"{L}/route_decision.md").read()
if txt.count("DECIDE ")<5: fail("route_decision lacks DECIDE lines")
inscope=sum(1 for d in disp.values() if d[1]!="drop_out_of_scope")
print(f"ok: {len(rows)} rows, {inscope} in scope, hashes verified")
print("PASS gate_lrn_manifest")
PY
