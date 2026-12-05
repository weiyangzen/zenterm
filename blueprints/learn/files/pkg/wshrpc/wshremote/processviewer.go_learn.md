# pkg/wshrpc/wshremote/processviewer.go
- source_path: `pkg/wshrpc/wshremote/processviewer.go`
- source_hash: `336ad41b49f8d24e00bd86b75412ac0554b1d7f196f748cbe7a9277a71bea351`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
Backend for the process-viewer widget, run inside the remote (or local) wsh connserver. A singleton `procCache` lazily starts a background sampler that snapshots all processes once per second (gopsutil + `procinfo`), computes per-pid CPU% from deltas, resolves uids to usernames, and stops after 60 s without requests. `RemoteProcessListCommand` filters (text search), sorts, paginates (start/limit capped at 500) and can reuse a per-widget cached pid order for stable scrolling; `KeepAlive` requests only refresh timers. `RemoteProcessSignalCommand` sends a named signal to a pid (Windows: SIGINT → interrupt, SIGTERM/SIGKILL → Kill).
Risks: signal targets any pid the OS lets the wsh user signal, with no start-time check against pid reuse; per-widget order map is keyed by caller-supplied widget ids.

## How
- Demand-driven sampler: first request starts the loop and waits (ctx-cancellable) for the first snapshot; the loop self-terminates and clears all caches after `ProcCacheIdleTimeout` with no requests — evidence: `pkg/wshrpc/wshremote/processviewer.go:78`, `pkg/wshrpc/wshremote/processviewer.go:171`
- Single-writer design: CPU samples, epoch and uid cache are touched only by the loop goroutine; the mutex protects just the published snapshot and widget orders — evidence: `pkg/wshrpc/wshremote/processviewer.go:49`, `pkg/wshrpc/wshremote/processviewer.go:204`
- CPU% needs two epochs; samples not seen in the current epoch are evicted, bounding the map to live pids — evidence: `pkg/wshrpc/wshremote/processviewer.go:208`
- Each snapshot has an 8 s collection timeout so a hung /proc read cannot wedge the loop — evidence: `pkg/wshrpc/wshremote/processviewer.go:247`
- Response size bounded: limit clamped to `ProcViewerMaxLimit` (500), start clamped into range; pids gone since the order was computed are returned with `Gone` — evidence: `pkg/wshrpc/wshremote/processviewer.go:545`, `pkg/wshrpc/wshremote/processviewer.go:31`
- Widget pid orders expire lazily on read after the idle timeout and are dropped wholesale when the loop idles; no count cap while active — evidence: `pkg/wshrpc/wshremote/processviewer.go:150`, `pkg/wshrpc/wshremote/processviewer.go:539`
- Signal path parses the signal name against an allowlist then signals the raw pid without verifying process identity (contrast job terminate, which checks create time) — evidence: `pkg/wshrpc/wshremote/processviewer.go:593`, `pkg/util/unixutil/unixutil_unix.go:84`

## Zenterm mapping
- Process viewer is optional for zenterm; if kept, the sampler pattern (lazy start, idle stop, single-writer) moves to a `zenterm-srv` service exposed over `zenterm-rpc`.
- Signal RPC requires (pid, start_time) and re-verifies before `kill`, rejects pid ≤ 1, and is limited to processes of the verified peer UID.
- Widget-order cache gets a fixed capacity (LRU).
