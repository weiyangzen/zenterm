# frontend/app/view/sysinfo
- folder: `frontend/app/view/sysinfo`
- depth: how

## What
A single-file folder: `sysinfo.tsx` holds both the view model (`SysinfoViewModel`) and the React view for the `sysinfo` block type. The block plots CPU / memory / per-core CPU time series for one connection. The data producer is outside this folder: a 1 Hz backend loop in `pkg/wshrpc/wshremote/sysinfo.go` publishes connection-scoped `sysinfo` wave events, and the event bus keeps the last 1024 of them. The folder consumes them in two phases: a history backfill RPC, then a live subscription.
Disposition: `port_p1` → `files:zenterm-side-widgets`.

## How
- Producer/consumer split over the event bus: the backend publishes persisted events and any number of views subscribe by connection scope, with no per-view polling — evidence: `pkg/wshrpc/wshremote/sysinfo.go:59`
- Two-phase load: backfill from event history, then append live events; a gap of more than 2 s re-runs the backfill — evidence: `frontend/app/view/sysinfo/sysinfo.tsx:376`
- Bounded, time-indexed window (default 120 points, overridable in block meta) — evidence: `frontend/app/view/sysinfo/sysinfo.tsx:194`
- View state (plot type, metrics, points) persists in block meta, so the layout restores the same graph — evidence: `frontend/app/view/sysinfo/sysinfo.tsx:302`

## Zenterm mapping
- `zenterm-side-widgets::sysinfo`: a core-side sampler (local plus remote over the SSH channel) feeding a ring buffer; the GPUI plot widget reads immutable snapshots. No SVG or JS. Idle widgets unsubscribe so the sampler can stop.
