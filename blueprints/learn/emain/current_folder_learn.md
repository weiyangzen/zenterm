# emain
- folder: `emain`
- depth: why

## What
The Electron main process of WaveTerm. Modules:
- Orchestration: `emain.ts` (startup ordering, quit protocol, backend events, signals), `emain-activity.ts` (lifecycle flags, counters), `emain-events.ts` (typed global bus), `launchsettings.ts` (pre-backend settings).
- Windows and tabs: `emain-window.ts` (`WaveBrowserWindow`, action queue, workspaces, quake window), `emain-tabview.ts` (`WaveTabView` per tab, LRU cache, hot spare, navigation guards), `emain-builder.ts` (builder windows), `emain-menu.ts` (native and context menus), `emain-util.ts` (nav guards, bounds, zoom, keys), `emain-platform.ts` (paths, dirs, platform getters).
- Renderer bridge: `preload.ts` (contextBridge `api` for Wave's UI), `preload-webview.ts` (preload for `<webview>` guests), `emain-ipc.ts` (ipcMain handlers), `emain-web.ts` (DOM queries in webviews).
- Backend link: `emain-wavesrv.ts` (spawn/supervise wavesrv, endpoint discovery), `authkey.ts` (localhost auth header), `emain-wsh.ts` (main process as wsh RPC route: notifications, safeStorage encryption).
- Misc: `emain-log.ts` (file logger), `updater.ts` (electron-updater).

## How
- Startup: wavesrv is spawned and its `WAVESRV-ESTART` line awaited before Electron windows exist; then auth injection, ipc handlers, RPC client, hot spare, relaunch of persisted windows — evidence: `emain/emain.ts:394`
- Each tab is a `WebContentsView` with `preload` and `webviewTag: true`; `nodeIntegration`, `contextIsolation` and `sandbox` are not set anywhere in `emain/`, so Electron's defaults (no node integration, context isolation on, sandboxed renderer) are relied upon implicitly — evidence: `emain/emain-tabview.ts:139`
- The renderer gets capabilities only through `contextBridge.exposeInMainWorld("api", ...)` wrapping ipcRenderer calls, about 65 functions including synchronous `getAuthKey` and `getEnv` — evidence: `emain/preload.ts:7`
- ipc handlers execute on behalf of any sender without origin checks; e.g. `open-external` passes any string to `shell.openExternal` — evidence: `emain/emain-ipc.ts:196`
- `<webview>` guests (web block) get `preload-webview` which exposes nothing and only forwards image context-menu and trusted mouse back/forward events — evidence: `emain/preload-webview.ts:30`
- No `will-attach-webview` hardening exists; webview popups are denied and re-dispatched to the renderer, and iframe navigation is filtered by frame name (`webview`, `pdfview`, `tsunami:<port>`) — evidence: `emain/emain-tabview.ts:317`
- Backend reachability: wavesrv listens on `127.0.0.1` ephemeral ports for http and websocket (`pkg/web/web.go:427`); endpoints are discovered from stderr and an `X-AuthKey` header is injected into every request to them — evidence: `emain/authkey.ts:19`
- The main process itself joins the wsh RPC bus over that localhost websocket and serves `safeStorage` encrypt/decrypt to wavesrv — evidence: `emain/emain-wsh.ts:84`

## Why
### Electron main process as a thin shell around a Go backend
- driver: reuse Go for PTY, SSH, storage and the wsh router (shared with remote `wsh`), and React for UI.
- alternatives: Node-native backend inside main — worse because it duplicates the Go stack and its remote agent; a native UI — not chosen because the product is built on web tech (webviews, markdown, vdom).
- tradeoff: three runtimes (Go, Node main, Chromium renderers) linked by localhost http/websocket, ipc and stderr; each link is an attack and latency surface.
- significance: zenterm's whole architecture inverts this: one Rust process, pure GPUI, no JS, so none of the bridges exist.
- level: I (likely because `emain.ts` does no terminal or file work itself and waits on `getWaveSrvReady` before creating windows, `emain/emain.ts:398`)

### Module boundaries follow Electron object types (window, tab view, ipc, menu, backend)
- driver: Electron exposes BaseWindow, WebContentsView, ipcMain, Menu and child_process as separate APIs with separate lifecycles.
- alternatives: one module per feature (workspace, tab, terminal) — worse in Electron because each feature touches all object types.
- tradeoff: features like "close tab" span `preload.ts` -> `emain-window.ts` ipc -> action queue -> wavesrv RPC -> `emain-tabview.ts`.
- significance: zenterm decomposes by domain instead (`zenterm-workspace-model`, `zenterm-two-layer-tabbar`, `zenterm-window-shell`), since GPUI has no process split forcing type-based modules.
- level: I (likely because tab/workspace ipc handlers live in `emain-window.ts` while tab view creation lives in `emain-tabview.ts`, `emain/emain-window.ts:786`)

### Dependency direction: emain.ts orchestrates, window depends on tabview, everything depends on wavesrv RPC
- driver: wavesrv owns state (windows, workspaces, tabs, layout); main only mirrors it into Electron objects.
- alternatives: main owns window state and pushes to backend — worse because CLI (`wsh`) and other windows also mutate state through wavesrv.
- tradeoff: every UI action waits on an RPC round trip and backend events must be routed back (`electron:newwindow`, `electron:updateactivetab`).
- significance: zenterm keeps "store is source of truth" (`zenterm-store` via `zenterm-srv`) but with in-process calls; external `zt` requests use 0600 UDS + PEERCRED RPC.
- level: V (`emain/emain-window.ts:573` comment: the action queue serializes operations that update the window contents view)

### Security posture relies on Electron defaults plus a shared-secret localhost API
- driver: renderers must reach wavesrv directly for streaming (terminal output, files), which is simplest over localhost http + websocket.
- alternatives: route all data through ipc in main — worse for throughput; UDS from renderer — not available to sandboxed Chromium.
- tradeoff: any local process that obtains the auth key (env var `WAVETERM_AUTH_KEY` of wavesrv, `getEnv`/`getAuthKey` from a compromised renderer) can drive the backend, i.e. run commands; webview and remote content run inside a Chromium/V8 stack with a large CVE surface; ipc handlers trust their payloads.
- significance: this is the threat model zenterm removes: no webview, no preload/contextBridge/ipc, no nodeIntegration/sandbox/contextIsolation settings to get wrong (there is no renderer), and no localhost http/websocket to wavesrv — replaced by a 0600 Unix domain socket with kernel PEERCRED UID verification.
- level: I (likely because `authkey.ts` is the only access control on the localhost endpoints and `webPreferences` sets no explicit hardening, `emain/emain-tabview.ts:139`)

## Zenterm mapping
- webview: removed. Zenterm is pure GPUI with no Chromium and no embedded browser; OSC 8/URL opens go to the system browser after the `zenterm-vt` scheme allowlist.
- preload / contextBridge / ipc: removed. No JS renderer exists, so UI actions are direct Rust calls in `zenterm-desktop`; there are no string-keyed channels, no renderer-supplied ids, and no env or secret exposure to content.
- nodeIntegration / sandbox / contextIsolation: not applicable. There is no renderer process or JS execution (zero-JS preview, pure-Rust markdown), so these settings cannot be misconfigured; `#![forbid(unsafe_code)]` applies outside the allowlisted OS shims.
- localhost http / websocket to wavesrv: removed. Zero TCP listeners (gate-checked via socket audit); `zenterm-srv` is in-process or a daemon reachable only via a 0600 UDS + `LOCAL_PEERCRED`/`SO_PEERCRED` UID check, with no auth key in env.
- Kept semantics: window shell (vibrancy, bounds restore, quake hotkey, close confirm), native menus, serialized last-intent-wins workspace/tab switching, single instance, flush-before-quit.
