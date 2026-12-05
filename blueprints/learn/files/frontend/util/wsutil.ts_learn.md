# frontend/util/wsutil.ts
- source_path: `frontend/util/wsutil.ts`
- source_hash: `81265291fd6605f860b9d4c8c7ee3d73d23288176e3925377162fcbfb5540da5`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`newWebSocket(url, headers)` returns either a Node `ws` WebSocket (main process, which can set custom
headers such as the auth key) or the browser `WebSocket` (renderer, which cannot set headers). Used by
`store/ws.ts` to open the RPC WebSocket to the local Go server.

## How
- Node `ws` is imported dynamically only when no `window` exists, documented as a Rollup workaround — evidence: `frontend/util/wsutil.ts:9`
- Header asymmetry: in the browser path the headers argument is ignored; the renderer relies on Electron injecting the auth header for the WS endpoint — evidence: `frontend/util/wsutil.ts:23`
- Import failure is logged and leaves the browser path as fallback — evidence: `frontend/util/wsutil.ts:13`

## Zenterm mapping
- Dropped. No WebSockets: in-process channels between UI and core, and `0600` UDS + peer-UID check (`zenterm-rpc`) for the `zt` CLI and remote helpers. Authentication is by kernel credentials, not a shared secret header.
