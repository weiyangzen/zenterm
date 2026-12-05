# pkg/authkey
- folder: `pkg/authkey`
- depth: why

## What
Single file `authkey.go`: holds the per-launch bearer key handed over by Electron through `WAVETERM_AUTH_KEY` and validates the `X-AuthKey` header on wavesrv's loopback HTTP and WS listeners. It is the ONLY authentication for those two TCP listeners.

## How
- Read-once from env, then unset — evidence: `pkg/authkey/authkey.go:29`
- Header-only check with plain string comparison — evidence: `pkg/authkey/authkey.go:18`

## Why
### Tiny leaf package for the key
- driver: both `web` (HTTP + WS) and `main` need the key; a dependency-free leaf avoids cycles and keeps the secret in one place.
- alternatives: keep it in `web` — `main` and future listeners would import the HTTP server.
- tradeoff: a mutable package-global set once at startup; tests must set it.
- significance: zenterm has no such global; identity is per-connection from the kernel (PEERCRED), so nothing secret is process-global.
- level: I (likely because two listeners plus `main` share it; usage at `pkg/web/web.go:416` and `pkg/web/ws.go:258`)

### Shared secret rather than OS identity
- driver: loopback TCP cannot reveal the peer UID; Chromium cannot use UDS.
- alternatives: UDS + SO_PEERCRED / LOCAL_PEERCRED — what zenterm does, impossible for an Electron renderer.
- tradeoff: renderer compromise = key compromise; no constant-time compare; no rotation.
- significance: removing the browser removes the reason for the bearer key.
- level: I (likely because Electron injects the header for both endpoints, `emain/authkey.ts:15`)

## Zenterm mapping
- Dropped from `plt:zenterm-rpc`; replaced by UDS `0600` + PEERCRED UID equality. Any surviving token is a `SecretString`, compared constant-time, never in env or logs.
