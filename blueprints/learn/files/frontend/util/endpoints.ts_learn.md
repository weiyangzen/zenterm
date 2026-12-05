# frontend/util/endpoints.ts
- source_path: `frontend/util/endpoints.ts`
- source_hash: `f7e86b05eab79ca9fb2575d6bf0ee478ed4c16423945041edcbdc5df18942adf`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Lazily computes the base URLs of the local Go server: `http://<WAVE_SERVER_WEB_ENDPOINT>` for file
streaming/object fetches and `ws://<WAVE_SERVER_WS_ENDPOINT>` for the RPC WebSocket. The host:port values
come from environment variables (via `getEnv`, i.e. IPC to the Electron main process in the renderer).
Returns null in the preview window. Used by the object store, global file fetches, preview streaming,
term stickers, markdown image resolution, and by `emain` to scope auth-header injection.

## How
- Memoised with `lazy`, so the IPC/env lookup happens once per process — evidence: `frontend/util/endpoints.ts:11`
- Endpoints are plain-text `http://` and `ws://` on localhost, i.e. a TCP listener reachable by any local process — evidence: `frontend/util/endpoints.ts:13`
- Authentication is not in the URL; Electron injects an auth-key header for requests matching these endpoint prefixes — evidence: `emain/authkey.ts:17`
- Preview/mock windows short-circuit to null so components can run without a backend — evidence: `frontend/util/endpoints.ts:12`

## Zenterm mapping
- Eliminated: zenterm has zero TCP/HTTP listeners. UI and `zenterm-srv` share a process (or talk over a `0600` UDS with `LOCAL_PEERCRED`/`SO_PEERCRED` peer-UID verification in `zenterm-rpc`), so there is no endpoint URL, no bearer key in headers, and no localhost CSRF surface.
- File streaming becomes direct `zenterm-fs` reads into the preview pipeline.
