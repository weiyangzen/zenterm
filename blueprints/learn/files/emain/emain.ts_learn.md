# emain/emain.ts
- source_path: `emain/emain.ts`
- source_hash: `af3fa4da5014d7aa13ab63e39f97a6b2da59c48dd1b3d8169d3fef5d64a69ed1`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: why

## What
Electron main-process entry point. Redirects `console.log` to the file logger, forces dark native theme, and runs `appMain`: apply launch settings (hardware acceleration), take the single-instance lock (a second launch opens a new window), spawn wavesrv and wait for its start line, wait for Electron ready, install auth-key header injection and IPC handlers, connect the main process to the wsh RPC bus, load full config, pre-create a hot-spare tab view, relaunch all persisted windows, start activity/telemetry timers, build menus and dock, configure the updater, and register activate/resume/global-hotkey handlers. Also handles backend events (`electron:newwindow`, `electron:closewindow`, `electron:updateactivetab`), quit confirmation, orderly wavesrv shutdown, and process signals.

## How
- Strict startup ordering: backend first, then Electron ready, then auth and IPC, then RPC, then windows — evidence: `emain/emain.ts:394`
- Single instance: a second launch does not start a second backend; it asks the running instance for a new window — evidence: `emain/emain.ts:382`
- Backend-to-main control events arrive over wavesrv's stderr channel and are dispatched by event type — evidence: `emain/emain.ts:87`
- Quit protocol: confirm (unless forced, already confirmed, or backend dead), hide windows, send SIGINT to wavesrv, then force-quit after 3 s at most — evidence: `emain/emain.ts:300`
- Windows has no SIGINT, so wavesrv is left to exit when its stdin closes — evidence: `emain/emain.ts:296`
- macOS keeps the app alive with no windows; `activate` reshows the quake window or creates a new one — evidence: `emain/emain.ts:430`
- System resume is forwarded to the backend so it can reconnect remotes — evidence: `emain/emain.ts:446`
- Unhandled exceptions from the updater's QUIC usage are ignored rather than crashing — evidence: `emain/emain.ts:345`

## Why
### Split into Electron main plus a separate Go backend process
- driver: PTYs, SSH, file system, storage and the wsh RPC router are implemented in Go (shared with the remote `wsh` binary); Electron is used only for the UI shell.
- alternatives: implement backend in Node within the main process — worse because Go code is shared with remote agents and Node PTY/SSH would duplicate it.
- tradeoff: the UI must reach the backend over localhost http + websocket with an auth key, plus a stderr side channel for control events and endpoint discovery.
- significance: this split creates the localhost attack surface; zenterm collapses it into one Rust binary (`zenterm-desktop` embedding `zenterm-srv`) with 0600 UDS + PEERCRED for external clients only.
- level: I (likely because `runWaveSrv` must complete and print `WAVESRV-ESTART` before any window is created, `emain/emain.ts:398`)

### Backend death implies app exit, and quit waits for backend shutdown
- driver: without wavesrv the UI is useless and could corrupt state by retrying; on quit, wavesrv must flush its database.
- alternatives: auto-restart wavesrv — worse because in-memory PTY state is lost anyway and could mislead users.
- tradeoff: a backend crash closes all windows abruptly; quitting can take up to 3 s.
- significance: zenterm keeps the "flush before exit" rule for SQLite WAL and durable jobs, but PTYs survive UI exit only when the headless `zenterm-srv` daemon mode is used.
- level: I (likely because the exit handler force-quits on child exit, `emain/emain-wavesrv.ts:84`, and `before-quit` waits up to 3 s for wavesrv, `emain/emain.ts:318`)

### Hot-spare tab view and window relaunch at startup
- driver: each tab is a full Chromium renderer that takes hundreds of ms to boot; pre-creating one hides that latency for the first new tab.
- alternatives: create renderers on demand — worse because every new tab would show a blank view while the frontend bundle loads.
- tradeoff: idle memory for an unused renderer, plus extra complexity (spare without window id).
- significance: zenterm's <= 100 ms cold start and <= 45 MB RSS targets come from removing this whole class of cost, not from pooling.
- level: I (likely because `ensureHotSpareTab` runs before `relaunchBrowserWindows`, `emain/emain.ts:417`)

### Single-instance lock routes second launches to a new window
- driver: two app instances would spawn two wavesrv processes contending for the same database.
- alternatives: allow multiple instances with separate data dirs — worse for users who expect one app.
- tradeoff: CLI arguments of the second launch are ignored (only a new window is created).
- significance: zenterm needs the same "one owner of the store" invariant; the UDS socket doubles as the instance lock.
- level: I (likely because the lock is taken before `runWaveSrv`, `emain/emain.ts:382`)

## Zenterm mapping
- `zenterm-desktop` main: single native binary, config loaded in-process, store opened (0600 WAL), PTY spawned on first frame, workspace restore in background; no child backend, no stderr protocol, no auth key, no ipc handlers, no preload.
- Keeps: single-instance via the 0600 UDS, quit confirmation, flush-before-exit, macOS stay-alive and reopen, resume notification to `zenterm-conn` for SSH reconnect, global hotkey (quake window).
