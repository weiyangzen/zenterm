#!/usr/bin/env bash
# harvest BRANCH [ITEM]: merge a worker branch; auto-resolve Cargo.lock; optionally mark ITEM [_].
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$HOME/.cargo/bin:$PATH"
B="$1"; ITEM="${2:-}"
if ! git merge -q --no-edit "$B" -m "harvest $B${ITEM:+ ($ITEM)}" 2>/dev/null; then
  C="$(git diff --name-only --diff-filter=U)"
  if [ "$C" = "Cargo.lock" ]; then
    git checkout --ours Cargo.lock; cargo metadata --format-version 1 >/dev/null; git add Cargo.lock
    git commit -qm "harvest $B${ITEM:+ ($ITEM)}"
  else
    echo "CONFLICT in: $C"; exit 1
  fi
fi
cargo metadata --format-version 1 >/dev/null && git add Cargo.lock && git diff --cached --quiet || git commit -qm "lock refresh after $B"
if [ -n "$ITEM" ]; then python3 .b3/master.py submit "$ITEM"; git add -A; git commit -qm "$ITEM submitted"; fi
echo "harvested $B"
