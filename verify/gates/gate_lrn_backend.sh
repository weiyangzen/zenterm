#!/usr/bin/env bash
# LRN-002 oracle (also reused by LRN-003 with OWNER=LRN-003): 1:1 understand notes.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; cd "$ROOT"
OWNER="${OWNER:-LRN-002}"
CHECK_DEPTH="$HOME/.claude/skills/learn-cron-builder/scripts/check_depth.py"
OWNER="$OWNER" python3 - <<'PY'
import os, sys, re, fnmatch, pathlib
OWNER=os.environ["OWNER"]; L="blueprints/learn"
TOPS={"LRN-002":("cmd","pkg","db"),"LRN-003":("emain","frontend")}[OWNER]
def fail(m): print("FAIL:",m); sys.exit(1)
rows=[l.rstrip("\n").split("\t") for l in list(open(f"{L}/source_manifest.tsv"))[1:]]
mine=[r for r in rows if r[7]==OWNER and r[10]=="understand"]
if not mine: fail("no rows")
rules=[l.rstrip("\n").split("\t")[:2] for l in open(f"{L}/depth_map.tsv") if l.strip() and not l.startswith("#")]
expected=set()
bad=[]
for r in mine:
    p,h,t=r[1],r[4],r[8]
    expected.add(t)
    if not os.path.isfile(t) or os.path.getsize(t)<200: bad.append(f"missing/short note {t}"); continue
    s=open(t,encoding="utf-8").read()
    if p not in s or h not in s: bad.append(f"note lacks source_path+source_hash {t}")
    for blk in re.findall(r"```.*?```", s, re.S):
        if blk.count("\n")>9: bad.append(f"code block >8 lines (clean-room: describe, do not copy) {t}")
folders=[g.split("/current_folder_learn.md")[0] for g,_ in rules if g.endswith("/current_folder_learn.md") and g.split("/")[0] in TOPS]
for f in folders:
    t=f"{L}/{f}/current_folder_learn.md"
    if not os.path.isfile(t) or os.path.getsize(t)<200: bad.append(f"missing folder note {t}")
# no extra per-file artifacts outside the manifest
for top in TOPS:
    base=pathlib.Path(L,"files",top)
    if base.exists():
        for f in base.rglob("*_learn.md"):
            if str(f) not in expected: bad.append(f"extra artifact {f}")
if bad:
    print("\n".join(bad[:40])); fail(f"{len(bad)} coverage problems")
print(f"ok: {len(mine)} file notes + {len(folders)} folder notes present, 1:1, hashes cited")
PY
# depth check over exactly this owner's trees
ROOTS=()
if [ "$OWNER" = "LRN-002" ]; then T="cmd pkg db"; else T="emain frontend"; fi
TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
mkdir -p "$TMP/learn/files"
for t in $T; do
  ln -s "$ROOT/blueprints/learn/files/$t" "$TMP/learn/files/$t"
  ln -s "$ROOT/blueprints/learn/$t" "$TMP/learn/$t"
done
# rglob does not follow symlinks reliably; copy instead
rm -rf "$TMP/learn"; mkdir -p "$TMP/learn/files"
for t in $T; do cp -R "blueprints/learn/files/$t" "$TMP/learn/files/$t"; cp -R "blueprints/learn/$t" "$TMP/learn/$t"; done
python3 "$CHECK_DEPTH" --depth how --map blueprints/learn/depth_map.tsv "$TMP/learn"
echo "PASS gate_lrn_$( [ "$OWNER" = LRN-002 ] && echo backend || echo frontend )"
