# pkg/wshrpc/wshremote/sysinfo.go
- source_path: `pkg/wshrpc/wshremote/sysinfo.go`
- source_hash: `71231620b4bbcb3d80f3e6d16af7bf9420633be352d0805066767bbf8c5d2d72`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
Per-connection system telemetry publisher. `RunSysInfoLoop` runs forever in the connserver, once per second sampling total and per-core CPU% and memory (total/available/used/free in GB) via gopsutil, packaging a `TimeSeriesData` and publishing a `sysinfo` pubsub event scoped to the connection name with `Persist: 1024`.
Consumers: the sysinfo graph widget subscribes to the connection scope and reads history on open.
Risks: unconditional 1 Hz publish whether or not anyone is subscribed; history retention requested by the publisher.

## How
- Telemetry is pushed through the generic event bus (fire-and-forget, `NoResponse`) rather than a dedicated RPC, so any subscriber to the connection scope receives it — evidence: `pkg/wshrpc/wshremote/sysinfo.go:61`
- Event scope is the connection name, letting one widget select a host and star-subscribers see all hosts — evidence: `pkg/wshrpc/wshremote/sysinfo.go:57`
- `Persist: 1024` gives late subscribers ~17 minutes of 1 s history, clamped by the broker's `MaxPersist` — evidence: `pkg/wshrpc/wshremote/sysinfo.go:59`, `pkg/wps/wps.go:200`
- Metric keys are flat strings, per-core keys suffixed `:<index>`; sampling errors silently omit the metric — evidence: `pkg/wshrpc/wshremote/sysinfo.go:34`, `pkg/wshrpc/wshremote/sysinfo.go:23`
- The loop has no stop condition; it ends only with the process (the deferred log is effectively for panics) — evidence: `pkg/wshrpc/wshremote/sysinfo.go:68`

## Zenterm mapping
- Out of core scope; if a sysinfo widget is kept, publish only while a subscriber exists (subscription-count-gated) and keep a fixed-capacity ring in `zenterm-wps`.
- Typed `SysInfo` event variant instead of free-form key map.
