# frontend/app/view/processviewer
- folder: `frontend/app/view/processviewer`
- depth: how

## What
A single-file folder: `processviewer.tsx` holds `ProcessViewerViewModel` and the virtualized table view for the `processviewer` block type, a `top`-like process list for the block's connection. The heavy work (enumerating processes, sorting, text search, windowing, signal delivery) runs in the backend `pkg/wshrpc/wshremote/processviewer.go`. That code runs locally or inside remote `wsh`, and the view reaches it through `RemoteProcessListCommand` / `RemoteProcessSignalCommand` routed by connection.
Disposition: `port_p1` → `files:zenterm-side-widgets`.

## How
- A thin client over server-side windowing: the view asks only for the rows around the viewport — evidence: `frontend/app/view/processviewer/processviewer.tsx:161`
- Polling with an epoch guard against out-of-order responses; the interval is user-selectable (default 2 s) — evidence: `frontend/app/view/processviewer/processviewer.tsx:125`
- Backend cache per widget with idle cleanup; a paused view keeps it alive with 10 s keepalives — evidence: `pkg/wshrpc/wshremote/processviewer.go:28`
- Signals are sent with no confirmation, on whatever connection the block targets — evidence: `frontend/app/view/processviewer/processviewer.tsx:395`

## Zenterm mapping
- `zenterm-side-widgets::procs`: keep server-side windowing, the epoch guard and idle cleanup. Every destructive signal needs a confirmation, and the backend checks pid plus start time to refuse a reused pid. Remote access only over the authenticated SSH channel (zero TCP).
