# emain/emain-wavesrv.ts
- source_path: `emain/emain-wavesrv.ts`
- source_hash: `886eb9635d97946a77edf7bf3c149004abe7c4a135c14fa934a902b4e9ab84d9`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: how

## What
Spawns and supervises the Go backend `wavesrv` as a child process. Builds its environment (app paths, Electron exec path, auth key, data/config dirs, original XDG desktop), spawns it, logs stdout, and parses stderr for control lines: `WAVESRV-ESTART` (localhost ws and web endpoints, version, build time; resolves the ready promise) and `WAVESRV-EVENT:` (JSON events for the main process, e.g. new window). If wavesrv exits, the app quits (unless an update is installing).

## How
- Endpoint discovery over stderr: wavesrv binds ephemeral localhost ports and prints them; the main process parses them with a regex and stores them in env vars that renderers read — evidence: `emain/emain-wavesrv.ts:110`
- Malformed start line is fatal: the app quits rather than run without a backend — evidence: `emain/emain-wavesrv.ts:113`
- Secret handoff via environment: the auth key goes into the child's env — evidence: `emain/emain-wavesrv.ts:70`
- Backend death = app death: on child exit the app force-quits, except during update install — evidence: `emain/emain-wavesrv.ts:80`
- Readiness is a promise resolved by the start line, awaited by `appMain` before creating windows — evidence: `emain/emain-wavesrv.ts:123`
- Side channel for backend-to-main events piggybacks on stderr lines with a prefix — evidence: `emain/emain-wavesrv.ts:126`

## Zenterm mapping
- `zenterm-srv` is linked into `zenterm-desktop` (same binary) or runs as a headless daemon that listens only on a 0600 UDS with PEERCRED UID checks: zero TCP ports, no endpoint parsing from stderr, no secret in env. Backend events are typed in-process channels.
