# pkg/wconfig/filewatcher.go
- source_path: `pkg/wconfig/filewatcher.go`
- source_hash: `396744afd3a4bd6f1bedf183f91f612fa2653622d1f585748e64d870094de94b`
- disposition: harden_port → plt:zenterm-config
- depth: how

## What
Singleton hot-reload engine. On first `GetWatcher` it creates an `fsnotify` watcher on the config dir and each per-part subdirectory (`widgets/`, `presets/`, ...). `Start` loads the full config, publishes it, then runs an event loop: any create/write/remove/rename of a `*.json` file triggers a full `ReadFullConfig` and a broadcast. Broadcast = WPS `config` event (the entire `FullConfigType`, to all subscribed frontends) plus in-process handler callbacks, each in its own goroutine. Other Go code reads the cached config through `GetFullConfig`. Risks: no debounce (editor save storms cause repeated full reloads and broadcasts), subdirs created after startup are never watched, full config (including plaintext tokens and env substitutions) is published on every change.

## How
- Singleton via `sync.Once`; if fsnotify creation fails the instance stays nil and only a log line is emitted — evidence: `pkg/wconfig/filewatcher.go:38`
- Watches config dir plus subdirs computed from `FullConfigType` struct tags; missing subdirs are ignored, so dirs created later are not watched — evidence: `pkg/wconfig/filewatcher.go:53`
- Event loop runs in a goroutine wrapped by the panic handler, exits when either fsnotify channel closes — evidence: `pkg/wconfig/filewatcher.go:73`
- Filter: chmod-only events dropped; basename must match a strict `[A-Za-z0-9_@.-]+.json` pattern — evidence: `pkg/wconfig/filewatcher.go:159`
- No incremental reload or debounce: every qualifying event re-reads and re-merges every config part — evidence: `pkg/wconfig/filewatcher.go:170`
- Reload and broadcast happen while holding the watcher mutex, so readers block during a reload but never see a torn config — evidence: `pkg/wconfig/filewatcher.go:146`
- Fan-out: publishes a WPS `config` event then runs each registered handler in its own panic-guarded goroutine (no ordering guarantee between handlers) — evidence: `pkg/wconfig/filewatcher.go:130`

## Zenterm mapping
- `zenterm-config` uses `notify` (with `notify-debouncer-full`, ~100 ms) on the config dir recursively, so new subdirs are picked up; rename-into-place saves handled.
- Reload is per file with last-good retention; publish a typed, secret-free `ConfigChanged` on `zenterm-wps` and swap an `ArcSwap<Config>` so readers never block.
- Handler callbacks are panic-isolated tasks; watcher creation failure is surfaced as a startup error, not just a log line.
