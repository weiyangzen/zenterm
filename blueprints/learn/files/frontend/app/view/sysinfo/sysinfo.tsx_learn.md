# frontend/app/view/sysinfo/sysinfo.tsx
- source_path: `frontend/app/view/sysinfo/sysinfo.tsx`
- source_hash: `6a92d464466306d3b0cc13d02fcbe4d87c29428b48ba9b1c0357fe95d4c6347d`
- disposition: port_p1 → files:zenterm-side-widgets
- depth: how

## What
Block view `sysinfo`: live CPU / memory time-series graphs for one connection (local or remote). `SysinfoViewModel` owns jotai atoms for the data window, selected plot type, number of points and connection status; `SysinfoView` renders one `SingleLinePlot` (Observable Plot SVG) per metric.
Data source: the backend (local `wavesrv` or remote `wsh`) runs a 1 Hz sampler that publishes `sysinfo` wave events scoped by connection name with `Persist: 1024` (`pkg/wshrpc/wshremote/sysinfo.go`). On mount the view backfills from `EventReadHistoryCommand`, then appends live events via `waveEventSubscribeSingle`.
Plot types: `CPU`, `Mem`, `CPU + Mem`, `All CPU` (per-core `cpu:N`), selected from the settings menu and persisted into block meta (`sysinfo:type`, `graph:metrics`). History length = `graph:numpoints` meta, default 120 points (2 minutes at 1 Hz).
Dependencies: `@observablehq/plot`, `htl`, `dayjs`, the wps event bus, `TabRpcClient`, connection-status atoms. Side effects: one event subscription per mounted block; SVG rebuilt on every sample.
Risks: whole SVG regenerated every second per block (CPU/GC cost); `addContinuousDataAtom` pushes into the existing array in place before filtering (mutates jotai state); nothing renders until the connection is `connected`.

## How
- History window is time-based, not count-based: points older than `latestTs - 1000 * (numPoints + 1)` are dropped on every append — evidence: `frontend/app/view/sysinfo/sysinfo.tsx:181`
- Default window is 120 points, overridable per block by `graph:numpoints` meta (non-positive values fall back) — evidence: `frontend/app/view/sysinfo/sysinfo.tsx:194`
- Gap rendering: when backfilled samples are more than 2 s apart, NaN "blank" items are inserted so the line breaks instead of interpolating across downtime — evidence: `frontend/app/view/sysinfo/sysinfo.tsx:163`
- Backfill: `loadInitialData` reads persisted history from the backend event store with `maxitems = numPoints`, scoped by connection name — evidence: `frontend/app/view/sysinfo/sysinfo.tsx:258`
- Live updates subscribe to `sysinfo` events for the connection scope; a sample arriving more than 2 s after the last point triggers a full reload instead of an append (resync after sleep/disconnect) — evidence: `frontend/app/view/sysinfo/sysinfo.tsx:376`
- Producer side: 1 Hz loop publishing CPU+mem values with a persisted ring of 1024 events per scope — evidence: `pkg/wshrpc/wshremote/sysinfo.go:59`
- Plot type → metric list mapping; `All CPU` enumerates and numerically sorts the `cpu:N` keys of the latest sample — evidence: `frontend/app/view/sysinfo/sysinfo.tsx:61`
- Rendering uses Observable Plot line + area + rule + dot marks, sized from a debounced (300 ms) container measurement — evidence: `frontend/app/view/sysinfo/sysinfo.tsx:418`

## Zenterm mapping
- `zenterm-side-widgets` (Rust, GPUI): sampler in the core (`sysinfo` crate locally; the same RPC over the SSH channel for remote) feeds a fixed-capacity, time-indexed ring buffer (120 points default, NaN gaps kept). Plots are drawn as native GPUI paths with no SVG or JS heap, and only the dirty plot is redrawn.
- Keep these semantics: connection-scoped streams, history backfill on open, a gap over 2 s triggers a resync, plot type persisted per block in block meta.
- Drop in-place mutation of shared state: the widget model owns the ring buffer and exposes an immutable snapshot per frame.
