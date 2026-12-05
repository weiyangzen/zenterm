# frontend/util/getenv.ts
- source_path: `frontend/util/getenv.ts`
- source_hash: `f0b922779d64a35023ee9f8dbc4a53b008ef358eff5f23373c3964e206b3960c`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`getEnv(name)` reads an environment variable from the host: in a browser window it calls the preload
API (synchronous IPC to the Electron main process); in Node (main process) it reads `process.env`
directly; otherwise null. Used by `endpoints.ts` (server host:port) and `isdev.ts` (dev flags).

## How
- Context dispatch: presence of `window` selects the IPC path, else `process.env` — evidence: `frontend/util/getenv.ts:23`
- Renderer has no direct env access (context isolation); values are proxied through the preload `getEnv` channel — evidence: `frontend/util/getenv.ts:24`
- Behaviour is documented in a doc comment (IPC when called from the browser) — evidence: `frontend/util/getenv.ts:17`

## Zenterm mapping
- Dropped. Rust code reads configuration through `zenterm-config` (env + file, resolved once at start) and passes typed values down; there is no script context that needs a proxied env reader. Note the upstream preload exposes arbitrary env reads to renderer JS; zenterm has no equivalent exposure.
