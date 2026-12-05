#!/usr/bin/env bash
# LRN-003 oracle: 1:1 frontend/emain notes + explicit defect/security traces.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; cd "$ROOT"
OWNER=LRN-003 bash verify/gates/gate_lrn_backend.sh
L=blueprints/learn
grep -qiE 'file.{0,6}~|"~"' "$L/files/frontend/app/workspace/widgets.tsx_learn.md" || { echo 'FAIL: widgets note does not trace the "file": "~" defect'; exit 1; }
grep -qi 'hot' "$L/files/frontend/app/workspace/widgets.tsx_learn.md" || { echo 'FAIL: widgets note lacks hot-CWD remedy'; exit 1; }
grep -qi 'workspaceswitcher\|WorkspaceSwitcher' "$L/frontend/app/tab/current_folder_learn.md" || { echo 'FAIL: tab folder note lacks WorkspaceSwitcher bottleneck'; exit 1; }
grep -qiE 'popover|single.row|one row|hidden' "$L/files/frontend/app/tab/workspaceswitcher.tsx_learn.md" || { echo 'FAIL: workspaceswitcher note lacks bottleneck analysis'; exit 1; }
for k in 'webview' 'preload|contextBridge|ipc' 'nodeIntegration|sandbox|contextIsolation' 'localhost|http|websocket'; do
  grep -qiE "$k" "$L/emain/current_folder_learn.md" || { echo "FAIL: emain folder note lacks security surface: $k"; exit 1; }
done
echo "ok: defect + security traces present"
echo "PASS gate_lrn_frontend"
