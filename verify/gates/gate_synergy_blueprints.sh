#!/usr/bin/env bash
# Dual-repo b3ehive v3.3 blueprint stack & federated synergy validator.
# Validates:
#   1. zenterm main stack (stack + boundaries + export-ir)
#   2. ../zenpi lower stack (stack --strict-budget + boundaries --strict-budget + export-ir)
#   3. blueprints/federated_synergy_stack.json integrity (all referenced items & specs exist)
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ZT_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
ZENPI_ROOT="${ZENPI_ROOT:-$(cd "${ZT_ROOT}/../zenpi" && pwd)}"

B3_VALIDATOR="${B3_VALIDATOR:-$HOME/.claude/skills/execution-cron-builder/scripts/validate_blueprint_stack.py}"
if [[ ! -f "$B3_VALIDATOR" ]]; then
  echo "ERROR: validate_blueprint_stack.py not found at $B3_VALIDATOR" >&2
  exit 1
fi

echo "==> [1/4] Validating zenterm main blueprint stack (${ZT_ROOT})"
python3 "$B3_VALIDATOR" stack "${ZT_ROOT}/blueprints/blueprint_stack.json" --repo-root "$ZT_ROOT"
python3 "$B3_VALIDATOR" boundaries "${ZT_ROOT}/blueprints/blueprint_stack.json" --repo-root "$ZT_ROOT"
if [[ -f "${ZT_ROOT}/verify/scripts/boundary_check.py" ]]; then
  python3 "${ZT_ROOT}/verify/scripts/boundary_check.py" "$ZT_ROOT"
fi

echo "==> [2/4] Validating zenpi lower blueprint stack (${ZENPI_ROOT})"
if [[ ! -f "${ZENPI_ROOT}/blueprints/blueprint_stack.json" ]]; then
  echo "ERROR: zenpi lower stack manifest missing at ${ZENPI_ROOT}/blueprints/blueprint_stack.json" >&2
  exit 1
fi
python3 "$B3_VALIDATOR" stack "${ZENPI_ROOT}/blueprints/blueprint_stack.json" --repo-root "$ZENPI_ROOT" --strict-budget
python3 "$B3_VALIDATOR" boundaries "${ZENPI_ROOT}/blueprints/blueprint_stack.json" --repo-root "$ZENPI_ROOT" --strict-budget

echo "==> [3/4] Checking federated_synergy_stack.json cross-repo item & spec references"
python3 - "$ZT_ROOT" "$ZENPI_ROOT" "$B3_VALIDATOR" <<'PY'
import json
import pathlib
import subprocess
import sys

zt_root = pathlib.Path(sys.argv[1])
zenpi_root = pathlib.Path(sys.argv[2])
validator = sys.argv[3]

fed_path = zt_root / "blueprints" / "federated_synergy_stack.json"
fed = json.loads(fed_path.read_text(encoding="utf-8"))

def export_nodes(repo_root: pathlib.Path, manifest_rel: str) -> set[str]:
    out = subprocess.check_output(
        [sys.executable, validator, "export-ir", str(repo_root / manifest_rel), "--repo-root", str(repo_root)],
        text=True,
    )
    ir = json.loads(out)
    return {f"{n['blueprint_id']}#{n['item_id']}" for n in ir["nodes"]}

zt_nodes = export_nodes(zt_root, fed["master_stack"]["stack_manifest"])
errors = []

ms = fed["master_stack"]
for rel_key in ("stack_manifest", "master_blueprint", "synergy_spec"):
    if not (zt_root / ms[rel_key]).is_file():
        errors.append(f"master_stack.{rel_key} missing: {ms[rel_key]}")
if ms["master_entry_item"] not in zt_nodes:
    errors.append(f"master_entry_item not in zenterm IR: {ms['master_entry_item']}")
for item in ms["items"]:
    if item not in zt_nodes:
        errors.append(f"master_stack item missing from zenterm IR: {item}")

child_nodes_by_repo = {}
for cs in fed["child_stacks"]:
    croot = (zt_root / cs["repo_path"]).resolve()
    if cs["repo_id"] == "zenpi":
        croot = zenpi_root
    for rel_key in ("stack_manifest", "child_master_blueprint", "synergy_spec"):
        if not (croot / cs[rel_key]).is_file():
            errors.append(f"child[{cs['repo_id']}].{rel_key} missing: {croot / cs[rel_key]}")
    cnodes = export_nodes(croot, cs["stack_manifest"])
    child_nodes_by_repo[cs["repo_id"]] = cnodes
    if cs["child_master_item"] not in cnodes:
        errors.append(f"child[{cs['repo_id']}].child_master_item missing: {cs['child_master_item']}")
    for item in cs["items"]:
        if item not in cnodes:
            errors.append(f"child[{cs['repo_id']}] item missing from IR: {item}")

for contract in fed["shared_contracts"]:
    if contract["zenterm_owner"] not in zt_nodes:
        errors.append(f"contract {contract['name']} zenterm_owner missing: {contract['zenterm_owner']}")
    if contract["zenpi_owner"] not in child_nodes_by_repo.get("zenpi", set()):
        errors.append(f"contract {contract['name']} zenpi_owner missing: {contract['zenpi_owner']}")

for w in fed["execution_waves"]:
    for item in w["zenterm_items"]:
        if item not in zt_nodes:
            errors.append(f"wave {w['wave']} zenterm item missing: {item}")
    for item in w["zenpi_items"]:
        if item not in child_nodes_by_repo.get("zenpi", set()):
            errors.append(f"wave {w['wave']} zenpi item missing: {item}")

if errors:
    print("FEDERATED VALIDATION FAILED:", file=sys.stderr)
    for e in errors:
        print(f"  - {e}", file=sys.stderr)
    sys.exit(1)

print(
    f"FEDERATED VALIDATION OK: zenterm={len(zt_nodes)} nodes (synergy={len(ms['items'])}), "
    f"zenpi={len(child_nodes_by_repo['zenpi'])} nodes, contracts={len(fed['shared_contracts'])}, "
    f"waves={len(fed['execution_waves'])}"
)
PY

echo "==> [4/4] Verifying spec cross-links and same-name Gantt files"
test -f "${ZT_ROOT}/blueprints/V180_ZENPI_SYNERGY_SPEC.md"
test -f "${ZENPI_ROOT}/blueprints/ZENPI_V3_SYNERGY_SPEC.md"
echo "PASS: gate_synergy_blueprints.sh"
