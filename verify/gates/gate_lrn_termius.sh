#!/usr/bin/env bash
# LRN-007 oracle: verifies 1:1 Termius learn dossier, source manifest, gap/difference matrix,
# locked DEC-09..DEC-16 operator rulings, and normative V15_TERMIUS_REPLACE_SPEC parity.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

for f in \
  blueprints/learn/termius/source_manifest.tsv \
  blueprints/learn/termius/gap_diff_matrix.tsv \
  blueprints/learn/termius/termius_1to1_dossier.md \
  blueprints/V15_TERMIUS_REPLACE_SPEC.md \
  blueprints/OPEN_DECISIONS.md; do
  [ -s "$f" ] || { echo "FAIL: missing or empty $f"; exit 1; }
done

python3 - <<'PY'
import csv, pathlib, re, sys

src_path = pathlib.Path("blueprints/learn/termius/source_manifest.tsv")
mat_path = pathlib.Path("blueprints/learn/termius/gap_diff_matrix.tsv")
doc_path = pathlib.Path("blueprints/learn/termius/termius_1to1_dossier.md")
spec_path = pathlib.Path("blueprints/V15_TERMIUS_REPLACE_SPEC.md")
dec_path = pathlib.Path("blueprints/OPEN_DECISIONS.md")

with src_path.open() as f:
    sources = list(csv.DictReader(f, delimiter="\t"))
src_ids = {r["id"] for r in sources}
assert len(sources) >= 10, f"expected >=10 source rows, got {len(sources)}"

with mat_path.open() as f:
    rows = list(csv.DictReader(f, delimiter="\t"))
assert len(rows) >= 30, f"expected >=30 1:1 feature rows, got {len(rows)}"

valid_cls = {"ADVANTAGE", "GAP", "DIFFERENCE", "GAP+DIFFERENCE"}
for i, r in enumerate(rows, 2):
    assert r["source_id"] in src_ids, f"line {i}: unknown source_id {r['source_id']}"
    assert r["classification"] in valid_cls, f"line {i}: invalid classification {r['classification']}"
    assert r["blueprint_item"].strip(), f"line {i}: empty blueprint_item"
    assert r["decision_id"].strip(), f"line {i}: empty decision_id"

doc = doc_path.read_text()
for heading in ("## 1. What", "## 2. How", "## 3. Why"):
    assert heading in doc, f"dossier missing depth section {heading}"

dec = dec_path.read_text()
for n in range(9, 17):
    tag = f"DEC-{n:02d}"
    assert tag in dec, f"OPEN_DECISIONS.md missing {tag}"
    assert tag in doc, f"dossier missing {tag}"

spec = spec_path.read_text()
for item in ("PLT-014", "PLT-015", "PLT-016", "TRM-012", "TRM-013", "CHR-014", "CHR-015", "FIL-005", "FIL-006", "MST-014", "MST-015", "MST-016"):
    assert item in spec, f"V15_TERMIUS_REPLACE_SPEC.md missing {item}"

print(f"ok: LRN-007 verified ({len(sources)} canon sources, {len(rows)} 1:1 feature rows, DEC-09..DEC-16 locked)")
PY
echo "PASS gate_lrn_termius"
