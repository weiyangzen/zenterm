#!/usr/bin/env python3
"""Audit #![forbid(unsafe_code)] across every workspace crate (DEC-02).
Non-allowlisted crates: every crate root (lib.rs, main.rs, src/bin/*.rs) carries
`#![forbid(unsafe_code)]`, Cargo.toml opts into `[lints] workspace = true`, and no
source contains `unsafe`. Allowlisted crates: every `unsafe` use has `// SAFETY:` within 3 lines above.
usage: unsafe_audit.py [crate-name ...]   (default: all workspace crates)
"""
import json, pathlib, re, subprocess, sys
root = pathlib.Path(__file__).resolve().parents[2]
allow = {l.strip() for l in (root / "verify/lib/unsafe_allowlist.txt").read_text().splitlines() if l.strip() and not l.startswith("#")}
meta = json.loads(subprocess.run(["cargo", "metadata", "--no-deps", "--format-version", "1"], cwd=root, capture_output=True, text=True, check=True).stdout)
want = set(sys.argv[1:])
errs, n = [], 0
UNSAFE = re.compile(r"\bunsafe\s*(\{|fn\b|impl\b|extern\b|trait\b)")
for pkg in meta["packages"]:
    name = pkg["name"]
    if want and name not in want: continue
    n += 1
    man = pathlib.Path(pkg["manifest_path"]); crate = man.parent
    man_txt = man.read_text()
    if name in allow:
        has_ws = re.search(r"\[lints\]\s*\n\s*workspace\s*=\s*true", man_txt)
        has_deny = (
            re.search(r"\[lints\.rust\][\s\S]*?unsafe_code\s*=\s*\"(deny|forbid)\"", man_txt)
            and re.search(r"\[lints\.rust\][\s\S]*?unused_must_use\s*=\s*\"deny\"", man_txt)
        )
        if not (has_ws or has_deny):
            errs.append(f"{name}: allowlisted Cargo.toml must inherit workspace lints or deny unsafe_code + unused_must_use")
    elif not re.search(r"\[lints\]\s*\n\s*workspace\s*=\s*true", man_txt):
        errs.append(f"{name}: Cargo.toml lacks `[lints] workspace = true`")
    for t in pkg["targets"]:
        if not set(t["kind"]) & {"lib", "bin", "proc-macro"}: continue
        src = pathlib.Path(t["src_path"]); txt = src.read_text()
        if name in allow:
            if not re.search(r"#!\[(deny|forbid)\(unsafe_code\)\]", txt) and "#![allow(unsafe_code)]" not in txt:
                errs.append(f"{name}: allowlisted root {src.name} must declare #![deny(unsafe_code)] and opt in per module")
        elif "#![forbid(unsafe_code)]" not in txt:
            errs.append(f"{name}: {src.relative_to(root)} lacks #![forbid(unsafe_code)]")
    for f in crate.rglob("*.rs"):
        if "target" in f.parts: continue
        lines = f.read_text().splitlines()
        for i, l in enumerate(lines):
            code = l.split("//")[0]
            if UNSAFE.search(code):
                if name not in allow:
                    errs.append(f"{name}: unsafe in non-allowlisted crate {f.relative_to(root)}:{i+1}")
                elif not any("SAFETY:" in lines[j] for j in range(max(0, i - 3), i + 1)):
                    errs.append(f"{name}: unsafe without // SAFETY: at {f.relative_to(root)}:{i+1}")
for e in errs: print("ERROR:", e)
print(f"unsafe audit: {n} crate(s), {len(errs)} error(s); allowlist={sorted(allow)}")
sys.exit(1 if errs else 0)
