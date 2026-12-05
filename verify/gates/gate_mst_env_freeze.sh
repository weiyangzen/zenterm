#!/usr/bin/env bash
# MST-001 oracle: environment + decision freeze. Fails closed.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; cd "$ROOT"
export PATH="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
fail() { echo "FAIL: $*" >&2; exit 1; }
ok() { echo "ok: $*"; }

[ -d .git ] || fail "not a git repo"
ok "git repo at $ROOT"

# Decisions freeze
for d in 01 02 03 04 05 06 07 08; do
  grep -q "^| DEC-$d | LOCKED" blueprints/canon/frozen_decisions.md || fail "DEC-$d not frozen"
done
grep -q "LOCKED DEFAULT via MST-001" blueprints/OPEN_DECISIONS.md || fail "OPEN_DECISIONS DEC-07/08 not locked"
ok "DEC-01..DEC-08 frozen"

# External read-only refs
WT="$HOME/.cache/zenterm-ref/waveterm"
[ "$(/usr/bin/git -C "$WT" rev-parse HEAD)" = "2583a631b799234aa378f2ed9c3afbbf2b9558af" ] || fail "waveterm ref not pinned"
[ "$(/usr/bin/git -C /Users/mac/_from_50.14/Github/zenpi rev-parse --short=7 HEAD)" = "833c508" ] || fail "zenpi ref not pinned"
case "$(cd "$WT" && pwd -P)" in "$ROOT"*) fail "waveterm ref inside repo";; esac
ok "external refs pinned outside repo"

# Toolchain floor
ver() { printf '%s\n' "$@" | sort -V | head -1; }
RV="$(rustc --version | awk '{print $2}')"
[ "$(ver "$RV" 1.97.1)" = "1.97.1" ] || fail "rustc $RV < 1.97.1"
command -v cargo-deny >/dev/null || fail "cargo-deny missing"
command -v cargo-audit >/dev/null || fail "cargo-audit missing"
GV="$(go version | awk '{print $3}' | sed 's/go//')"
[ "$(ver "$GV" 1.26.5)" = "1.26.5" ] || fail "go $GV < 1.26.5 (external oracle)"
ok "rustc $RV, cargo-deny, cargo-audit, go $GV"

# Instruments ledger covers every required tool with a live version
for t in rustc cargo cargo-deny cargo-audit go git python3 xcrun lsof; do
  grep -q "^$t	" verify/instruments.tsv || fail "instruments.tsv missing $t"
done
ok "instruments.tsv complete"

# Clean-room: no upstream-language sources tracked anywhere in the repo
if git ls-files --cached --others --exclude-standard | grep -E '\.(go|tsx?|jsx?|scss|less)$' | grep -v '^blueprints/' | grep -q .; then
  fail "upstream-language source files present"
fi
ok "zero Go/TS/JS sources in repo"
echo "PASS gate_mst_env_freeze"
