# pkg/wconfig
- folder: `pkg/wconfig`
- depth: why

## What
Configuration subsystem. `settingsconfig.go` holds the schema (`SettingsType`, `FullConfigType`, `ConnKeywords`, widget/theme/background types), the two-layer loader, and the key-validated writers. `filewatcher.go` is the fsnotify hot-reload singleton that publishes the full config over WPS and to in-process handlers. `metaconsts.go` holds generated `ConfigKey_*` constants. Subfolder `defaultconfig/` embeds the default JSON files. Depends on `wavebase` (dirs), `waveobj` (meta merge), `wps` (broadcast), `panichandler`; consumed by nearly every feature package and by wshserver set-config RPCs.

## How
- Defaults (embedded) then user dir, each with drop-in subdir files merged before the top-level part file — evidence: `pkg/wconfig/settingsconfig.go:658`
- Reflection over `FullConfigType` tags drives both loading and the set of watched subdirs — evidence: `pkg/wconfig/settingsconfig.go:704`
- Every config change re-reads everything and broadcasts the full config as one WPS event — evidence: `pkg/wconfig/filewatcher.go:113`
- Settings writes are schema-checked, connection writes are not — evidence: `pkg/wconfig/settingsconfig.go:880`
- Key constants are generated from the schema struct — evidence: `pkg/wconfig/metaconsts.go:4`

## Why
### Schema, watcher, and defaults split into separate files and a subpackage
- driver: defaults are data that must be embedded at compile time; Go `embed` needs the files under the package dir, so a tiny `defaultconfig` subpackage isolates the embed.
- alternatives: embed directly in `wconfig` — workable, but mixes generated JSON assets with schema code.
- tradeoff: one more package for a single declaration.
- significance: defaults remain replaceable data; zenterm keeps defaults as embedded files tested at build time.
- level: I (likely because `defaultconfig.go` contains only the embed directive)

### Struct-tag reflection as the single source of truth
- driver: adding a config part should only require adding a field to `FullConfigType`; loader, watcher subdirs, and codegen pick it up.
- alternatives: hand-written per-part loaders — more code and drift risk.
- tradeoff: reflection hides behavior (`merge`, `configfile` tags) and errors surface at runtime.
- significance: zenterm achieves the same with `serde` derive plus a schema generator, which is compile-time checked.
- level: I (likely because `ReadFullConfig` and `GetConfigSubdirs` iterate the same struct fields)

### Broadcast the whole config on every change
- driver: frontends hold a full config atom; sending everything is simplest and avoids diff logic.
- alternatives: per-key diffs — smaller events but more complex.
- tradeoff: every change ships all values, including plaintext `ai:apitoken` and `$ENV:` results, to every subscriber.
- significance: config events are a data-exfiltration surface. zenterm publishes typed, secret-free config snapshots in-process only (no remote subscribers).
- level: I (likely because `broadcast` publishes `WatcherUpdate{FullConfig}` with no filtering)

### Dependency direction wconfig → wps
- driver: the watcher pushes updates itself rather than having a coordinator poll it.
- alternatives: an observer interface injected from above — decoupled, but more wiring.
- tradeoff: config cannot be used without the pubsub package.
- significance: zenterm inverts this: `zenterm-config` exposes a watch channel and `zenterm-srv` bridges it onto `zenterm-wps`, keeping config a leaf crate.
- level: I (likely because `filewatcher.go` imports `wps` directly)

## Zenterm mapping
- `zenterm-config`: `serde` typed schema with `deny_unknown_fields`, embedded defaults plus user drop-ins, `notify` with debounce, per-file last-good, `ArcSwap` snapshot, 0600 atomic writes.
- Default files widget `"file": "$HOT_CWD"`; secrets referenced by name only; no `$ENV:` for secret-bearing keys; connection override keys schema-validated.
