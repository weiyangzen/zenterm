#!/usr/bin/env python3
"""Fail if any given file/dir contains secret-looking material (zero plaintext secrets in logs).
usage: secret_scan.py PATH... [--needle LITERAL ...]"""
import pathlib, re, sys
args = sys.argv[1:]; needles = []
while "--needle" in args:
    i = args.index("--needle"); needles.append(args[i + 1]); del args[i:i + 2]
PATTERNS = [re.compile(p) for p in [
    r"-----BEGIN (OPENSSH|RSA|EC|DSA) PRIVATE KEY-----", r"(?i)password\s*[:=]\s*\S{4,}",
    r"ghp_[A-Za-z0-9]{30,}", r"sk-[A-Za-z0-9]{20,}", r"AKIA[0-9A-Z]{16}"]]
hits = []
for a in args:
    for f in ([pathlib.Path(a)] if pathlib.Path(a).is_file() else pathlib.Path(a).rglob("*")):
        if not f.is_file(): continue
        t = f.read_text(errors="ignore")
        for p in PATTERNS:
            if p.search(t): hits.append(f"{f}: pattern {p.pattern}")
        for n in needles:
            if n in t: hits.append(f"{f}: contains injected secret needle")
for h in hits: print("SECRET:", h)
print(f"secret scan: {len(hits)} hit(s)")
sys.exit(1 if hits else 0)
