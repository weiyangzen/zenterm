#!/usr/bin/env bash
set -euo pipefail

# Install Zenterm's 100% ToS-compliant Antigravity (agy) `/btw` auto-takeover hook
# into `~/.config/zenterm/hooks/agy_btw_hook.py` and register it in `~/.gemini/config/hooks.json`.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SRC_HOOK="${SCRIPT_DIR}/agy_btw_hook.py"
DST_DIR="$HOME/.config/zenterm/hooks"
DST_HOOK="${DST_DIR}/agy_btw_hook.py"
HOOKS_JSON="$HOME/.gemini/config/hooks.json"

mkdir -p "$DST_DIR" "$(dirname "$HOOKS_JSON")"
cp -f "$SRC_HOOK" "$DST_HOOK"
chmod 755 "$DST_HOOK"

python3 - "$HOOKS_JSON" "$DST_HOOK" <<'PY'
import json, os, sys

hooks_path, hook_script = sys.argv[1], sys.argv[2]
data = {}
if os.path.isfile(hooks_path):
    with open(hooks_path, "r", encoding="utf-8") as f:
        raw = f.read().strip()
        if raw:
            data = json.loads(raw)
if not isinstance(data, dict):
    raise SystemExit(f"Unexpected non-object JSON in {hooks_path}")

data["zenterm-btw-takeover"] = {
    "enabled": True,
    "Stop": [
        {
            "type": "command",
            "command": f"python3 {hook_script}",
            "timeout": 5,
        }
    ],
}

tmp = hooks_path + ".tmp"
with open(tmp, "w", encoding="utf-8") as f:
    json.dump(data, f, indent=2, ensure_ascii=False)
    f.write("\n")
os.replace(tmp, hooks_path)
print(f"Installed hook -> {hook_script}")
print(f"Registered zenterm-btw-takeover in {hooks_path}")
PY
