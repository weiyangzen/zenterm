# pkg/web/web.go
- source_path: `pkg/web/web.go`
- source_hash: `3ca89d348db00e6b6d91ffc00f177bc42e2087d03b5c0448cea2e9cd41fcaaae`
- disposition: harden_port → plt:zenterm-rpc
- depth: why

## What
wavesrv's loopback HTTP server plus listener factories. `MakeTCPListener` binds `127.0.0.1:0` (kernel-chosen port); `MakeUnixListener` removes any stale `wave.sock`, binds it, then chmods it 0700. `RunWebServer` mounts a gorilla/mux router: streaming routes `/wave/stream-local-file`, `/wave/stream-file[/...]`, `/api/post-chat-message` (AI), then `/wave/file`, `/wave/service`, `/wave/aichat` and `/vdom/{uuid}/{path}` behind a 21 s `http.TimeoutHandler`, and `/schema/` (JSON schemas) with NO auth wrapper. Every other route goes through `WebFnWrap`: panic recovery, `Cache-Control: no-cache` unless caching allowed, OPTIONS short-circuit without auth, then `X-AuthKey` validation. Dev mode adds a permissive CORS layer reflecting any `Origin` with credentials.
Handlers: `/wave/service` JSON-RPC-ish dispatch into `service.CallService` (reflection over the service map); `/wave/file` reads filestore blobs (zone UUID validated); `/wave/stream-local-file` serves ANY local path via `http.ServeFile` after `~` expansion (no root/jail); `/wave/stream-file` streams `wsh://` URIs through the RPC stream broker.
Risks: arbitrary local file read for any holder of the auth key; no request body size cap on `/wave/service` (`io.ReadAll`); pprof-like exposure absent here but schema endpoint is unauthenticated; dev CORS reflects arbitrary origins.

## How
- TCP bind is loopback-only with port 0, so no fixed port and no external interface — evidence: `pkg/web/web.go:427`
- UDS: remove stale path, listen, then chmod 0700 (permission applied after bind; error ignored) — evidence: `pkg/web/web.go:443`
- Auth gate: OPTIONS passes without auth, everything else needs a valid `X-AuthKey` → 401 otherwise — evidence: `pkg/web/web.go:411`
- Panics in handlers become HTTP 500 or JSON error bodies via `PanicHandler` — evidence: `pkg/web/web.go:391`
- Streaming routes registered before the `/wave/` prefix so they bypass the buffering TimeoutHandler; streaming handlers also clear the write deadline — evidence: `pkg/web/web.go:454`
- Server limits: 5 s read, 21 s write, 60 000-byte headers; no `MaxBytesReader` on bodies — evidence: `pkg/web/web.go:497`
- Local file streaming: `~` expansion then `http.ServeFile` on the raw path; `no404` mode swaps a 404 for a transparent GIF via a 404-swallowing writer — evidence: `pkg/web/web.go:223`
- Remote streaming: byte-range parsed and validated, a stream reader (256 KiB window) created on the bare RPC client, cancelled when the request context ends — evidence: `pkg/web/web.go:275`

## Why
### Single auth wrapper around every handler
- driver: one choke point guarantees no route forgets the auth check, plus uniform panic-to-error and caching headers.
- alternatives: per-handler checks — easy to miss on a new route (note `/schema/` is mounted without it).
- tradeoff: any route not using the wrapper is silently public; CORS preflight is answered unauthenticated.
- significance: zenterm equivalent is "authenticate at accept, not per request": PEERCRED at UDS accept makes every subsequent frame authenticated.
- level: V (`pkg/web/web.go:410` "Handle CORS preflight OPTIONS requests without auth validation")

### TimeoutHandler only for non-streaming routes
- driver: the stdlib timeout handler buffers the whole response, which stalls streaming downloads.
- alternatives: global write timeout only — would cut long streams; no timeout — slowloris on service calls.
- tradeoff: two routers and ordering-sensitive registration.
- significance: zenterm frames stream over one UDS with per-request deadlines and flow control (stream broker windows), no HTTP buffering layer.
- level: V (`pkg/web/web.go:454` "Streaming routes must be registered before the /wave/ prefix catch-all to bypass TimeoutHandler")

### Serving arbitrary local paths over HTTP to the renderer
- driver: the Chromium preview needs URLs for images/media/PDF of any file the user opens; HTTP range support comes free with `ServeFile`.
- alternatives: IPC-chunked reads into blobs — more code; a custom protocol handler in Electron.
- tradeoff: the backend becomes a whole-disk file server guarded only by the auth key; no jail, no symlink policy.
- significance: zenterm renders previews natively (zero-JS), reads go through the symlink-safe VFS in-process; nothing serves files over a socket.
- level: I (likely because the webview needs `src=` URLs; inferred from `pkg/web/web.go:456`)

### Loopback TCP with ephemeral port
- driver: renderer must reach the backend; port 0 avoids conflicts and makes ports unpredictable.
- alternatives: fixed port — collisions and easy targeting; UDS — unreachable from Chromium.
- tradeoff: still reachable by every local process/user; relies on the bearer key.
- significance: zenterm opens zero TCP sockets (PLT-007 lsof gate).
- level: I (likely because port 0 is the standard collision-free choice; `pkg/web/web.go:427`)

## Zenterm mapping
- `zenterm-rpc` drops the HTTP server entirely: `/wave/service` becomes typed RPC methods over length-prefixed frames on the `0600` UDS (or direct in-process calls from GPUI); `/wave/file` and stream routes become stream-broker RPCs with bounded windows.
- Hardens: per-frame max length enforced before allocation (replacing unbounded `io.ReadAll`), UDS created with restrictive umask in a `0700` dir (no chmod race), PEERCRED UID check, no unauthenticated endpoints, no CORS concept.
- File access only through the VFS with root/symlink checks (PLT-006); no "serve any path" primitive.
