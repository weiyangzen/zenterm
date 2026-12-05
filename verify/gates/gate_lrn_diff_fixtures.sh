#!/usr/bin/env bash
# LRN-006 oracle: frozen behavioral + adversarial security golden fixture suite (platform/learn_fixtures/).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; cd "$ROOT"
F=platform/learn_fixtures
[ -s "$F/README.md" ] || { echo "FAIL: missing $F/README.md"; exit 1; }
python3 - <<'PY'
import json, os, re, sys, glob, hashlib
F="platform/learn_fixtures"
def fail(m): print("FAIL:", m); sys.exit(1)
readme=open(f"{F}/README.md").read()
for k in ["independently authored","schema","provenance","T-01"]:
    if k.lower() not in readme.lower(): fail(f"README lacks '{k}'")
def load_dir(d, minimum):
    files=sorted(glob.glob(f"{F}/{d}/**/*.json", recursive=True))
    if len(files)<minimum: fail(f"{d}: {len(files)} fixtures (<{minimum})")
    out=[]
    ids=set()
    for f in files:
        try: j=json.load(open(f))
        except Exception as e: fail(f"invalid JSON {f}: {e}")
        cases=j if isinstance(j,list) else [j]
        for c in cases:
            if "id" not in c or "expect" not in c: fail(f"{f}: case lacks id/expect")
            if c["id"] in ids: fail(f"duplicate id {c['id']}")
            ids.add(c["id"]); out.append((f,c))
    return out
vt=load_dir("vt",5)
blob=json.dumps([c for _,c in vt])
for osc in ["]7;","]52;","]8;","]133;","]16162;"]:
    if osc not in blob: fail(f"vt fixtures lack OSC {osc[1:-1]}")
lay=load_dir("layout",3)
for f,c in lay:
    if not isinstance(c.get("actions"),list) or not c["actions"]: fail(f"{f}: layout fixture lacks actions")
hc=load_dir("hot_cwd",3)
levels=set()
for f,c in hc:
    if not isinstance(c.get("steps"),list): fail(f"{f}: hot_cwd fixture lacks steps")
    levels.add(c["expect"].get("level"))
for lv in ["focused_term","mru_term","tab_root","workspace_root","home"]:
    if lv not in levels: fail(f"hot_cwd fixtures never expect level {lv}")
sec=load_dir("security",30)
threats={}
for f,c in sec:
    t=c.get("threat")
    if not t or not re.match(r"T-\d\d$",t): fail(f"{f}: security case lacks threat T-NN")
    if c.get("expect") not in ("reject","strip","cap","confirm","block"): fail(f"{f}: bad expect {c.get('expect')}")
    if "payload" not in c: fail(f"{f}: security case lacks payload")
    threats.setdefault(t,0); threats[t]+=1
tm=open("blueprints/learn/canon/zenterm_security_threat_model.md").read()
declared=set(re.findall(r"^\|\s*(T-\d\d)\s*\|", tm, re.M))
for t in sorted(declared):
    if threats.get(t,0)<2: fail(f"threat {t} has {threats.get(t,0)} fixture(s) (<2)")
must=[("52;c;?","osc52 readback"),("201~","bracketed paste escape"),("javascript:","osc8 javascript"),("[21t","csi 21t"),("../","path traversal"),("<script","markdown xss")]
sb=json.dumps([c for _,c in sec])
for k,label in must:
    if k not in sb: fail(f"security corpus lacks {label} payload ({k})")
big=[c for _,c in sec if c.get("expect")=="cap"]
if not big: fail("no >64 KiB OSC 52 bomb (expect=cap) case")
# digest manifest freezes the corpus
man=f"{F}/MANIFEST.sha256"
if not os.path.isfile(man): fail("missing MANIFEST.sha256")
want={}
for line in open(man):
    if line.strip():
        h,p=line.split(None,1); want[p.strip()]=h
allf=sorted(p for p in glob.glob(f"{F}/**/*", recursive=True) if os.path.isfile(p) and not p.endswith("MANIFEST.sha256"))
for p in allf:
    rel=os.path.relpath(p,F)
    h=hashlib.sha256(open(p,"rb").read()).hexdigest()
    if want.get(rel)!=h: fail(f"MANIFEST mismatch for {rel}")
if set(want)!={os.path.relpath(p,F) for p in allf}: fail("MANIFEST lists files that do not exist / misses files")
print(f"ok: vt={len(vt)} layout={len(lay)} hot_cwd={len(hc)} security={len(sec)} threats={len(threats)}; manifest frozen")
PY
# clean-room: fixtures must not embed upstream source text
if grep -rlE 'package (main|wshrpc|wps)|import \{ .* \} from|func [A-Z][A-Za-z]+\(' platform/learn_fixtures >/dev/null; then echo "FAIL: upstream source text in fixtures"; exit 1; fi
echo "PASS gate_lrn_diff_fixtures"
