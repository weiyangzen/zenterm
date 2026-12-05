#!/usr/bin/env python3
"""Cargo-level anti-Cartesian boundaries: platform never depends on targets/* or app/*;
a leaf (targets/<leaf>) never depends on a sibling leaf; app/ may depend on anything."""
import json, pathlib, subprocess, sys
root = pathlib.Path(__file__).resolve().parents[2]
meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1"], cwd=root, capture_output=True, text=True, check=True).stdout)
ws = set(meta["workspace_members"])
by_id = {p["id"]: p for p in meta["packages"]}
def zone(pkg):
    rel = pathlib.Path(pkg["manifest_path"]).parent.relative_to(root).parts
    if rel[0] == "platform": return ("platform", None)
    if rel[0] == "targets": return ("leaf", rel[1])
    if rel[0] == "app": return ("app", None)
    return ("other", None)
errs = []
for node in meta["resolve"]["nodes"]:
    if node["id"] not in ws: continue
    me = by_id[node["id"]]; z, leaf = zone(me)
    for dep in node["deps"]:
        if dep["pkg"] not in ws: continue
        d = by_id[dep["pkg"]]; dz, dleaf = zone(d)
        if z == "platform" and dz in ("leaf", "app"):
            errs.append(f"reverse edge: platform {me['name']} -> {dz} {d['name']}")
        if z == "leaf" and dz == "leaf" and dleaf != leaf:
            errs.append(f"sibling edge: {leaf}/{me['name']} -> {dleaf}/{d['name']}")
        if z == "leaf" and dz == "app":
            errs.append(f"reverse edge: leaf {me['name']} -> app {d['name']}")
for e in errs: print("ERROR:", e)
print(f"boundary check: {len(ws)} workspace crates, {len(errs)} violation(s)")
sys.exit(1 if errs else 0)
