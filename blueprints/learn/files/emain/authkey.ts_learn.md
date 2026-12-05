# emain/authkey.ts
- source_path: `emain/authkey.ts`
- source_hash: `c43a5df5a8154b4735947847ec9bbd2bd3b2cb7eb0314acea85cfaa3c336ce58`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: how

## What
Generates a per-launch random auth key, exposes it to renderers through a synchronous IPC channel (`get-auth-key`), exports the env var name used to pass it to wavesrv, and installs a session `onBeforeSendHeaders` hook that adds an `X-AuthKey` header to every request aimed at the wavesrv localhost HTTP and websocket endpoints. This is the only authentication between the Electron UI and the local Go backend.

## How
- Shared secret per launch: a UUID generated at module load; the same value goes to wavesrv via env and to the renderer via IPC — evidence: `emain/authkey.ts:9`
- Header injection at the network layer: every request matching the web or ws endpoint URL gets the header, so renderer code never handles it for normal fetches — evidence: `emain/authkey.ts:19`
- Renderer can still read the key synchronously (needed for the websocket client handshake) — evidence: `emain/authkey.ts:11`
- Injection must be configured per session: default session at startup and each tab view's session — evidence: `emain/authkey.ts:15`

## Zenterm mapping
- Removed entirely. Zenterm has no localhost http/websocket server: UI and core are one process, and external clients (`zt`) talk to `zenterm-srv` over a 0600 owner-only Unix domain socket whose peer UID is verified with `LOCAL_PEERCRED` (macOS) / `SO_PEERCRED` (Linux). No bearer secret exists to leak.
