# cmd/server/main-server.go
- source_path: `cmd/server/main-server.go`
- source_hash: `f1657f4a39c33bfe01634b58250be9f2d89d010d6ab4538e1f6e91ef56399602`
- disposition: harden_port → plt:zenterm-srv
- depth: why

## What
Entry point of `wavesrv`, the Go backend daemon spawned by Electron. `main` installs the root RPC router, scrubs secrets from the environment (auth key, JWT, client/tab/block ids), creates data/db/config/presets/caches dirs, takes a single-instance file lock, opens filestore + SQLite object store, ensures initial objects and the JWT keypair (`wcore.InitMainServer`), wires the in-process main RPC client and the `conn:local` remote-impl client into the router, installs signal handlers, starts the config watcher and background loops (telemetry, diagnostic ping, counts, backup cleanup), then opens THREE listeners: two loopback TCP (HTTP web server + WebSocket server, kernel-chosen ephemeral ports on `127.0.0.1`) and one Unix domain socket (`<datadir>/wave.sock`, wsh RPC). It announces the TCP ports to Electron on stderr with a `WAVESRV-ESTART` line and then blocks in the web server.
Side effects: optional unauthenticated `net/http/pprof` listener on `localhost:<debug:pprofport>`; optional `.env` file loaded from `WAVETERM_ENVFILE` in `init`; shutdown on stdin EOF or signal; logs the data/config dir paths.
Risks: three listening sockets (two TCP) widen the local attack surface; pprof exposes heap/goroutine dumps without the auth key; the UDS is chmod-ed to 0700 only after bind (`pkg/web/web.go:443`) and accepts peers without a peer-credential check (authentication deferred to JWT in the RPC layer).

## How
- Root router is created and marked root before anything else so every later client registration has a routing target — evidence: `cmd/server/main-server.go:464`
- Secrets are pulled from env then unset so child shells never inherit them (auth key, wavebase/wcloud vars, leaked WAVETERM_JWT etc.) — evidence: `cmd/server/main-server.go:399`
- Single-instance guarantee via a lock file held for process life, kept reachable with `runtime.KeepAlive` — evidence: `cmd/server/main-server.go:504`
- Lifecycle tied to parent: a goroutine reads stdin and triggers shutdown on EOF; shutdown is `sync.Once`-guarded with a 5 s flush budget, then `os.Exit(0)` — evidence: `cmd/server/main-server.go:78`
- Every background goroutine defers `panichandler.PanicHandler` so one crash does not kill the daemon — evidence: `cmd/server/main-server.go:122`
- In-process clients are registered as TRUSTED leaves (main RPC + `conn:local`), unlike external socket clients which enter as untrusted links — evidence: `cmd/server/main-server.go:387`
- Listener bring-up order is web TCP, ws TCP, UDS; port discovery uses a stderr banner written with `fmt` rather than `log` — evidence: `cmd/server/main-server.go:590`
- Optional pprof server binds `localhost:<port>` on the default mux with no auth-key wrapper; the port is only range-checked — evidence: `cmd/server/main-server.go:450`

## Why
### Electron-supervised child process with stdin-EOF death
- driver: wavesrv must never outlive the Electron UI that owns its auth key; stdin closing is the one signal that works on all OSes even if the parent is SIGKILLed.
- alternatives: PID polling or PR_SET_PDEATHSIG / job objects — worse because platform-specific and racy on macOS.
- tradeoff: requires a pipe kept open by the parent; any accidental close shuts the daemon down.
- significance: zenterm-srv runs in-process with the GPUI app (or as a supervised child over UDS); lifecycle is ownership-based so no orphan daemon keeps sockets or keys alive.
- level: V (`cmd/server/main-server.go:99` "watch stdin, kill server if stdin is closed")

### Loopback TCP for the renderer, UDS for wsh
- driver: a Chromium renderer cannot speak Unix sockets, so the UI needs HTTP/WS; shell-side `wsh` needs a filesystem-scoped endpoint it can locate via env.
- alternatives: a single UDS for everything bridged through Electron main — worse for upstream because every UI byte would hop through the main process.
- tradeoff: two TCP ports reachable by any local user or process; protection reduces to a UUID header (`pkg/authkey`) while WS CheckOrigin is disabled.
- significance: this is the main local attack surface zenterm eliminates — zero TCP listeners; the UI is in-process GPUI and external clients connect only via `0600` UDS with a PEERCRED UID check.
- level: I (likely because a browser renderer cannot open AF_UNIX; inferred from the split at `cmd/server/main-server.go:590` vs `:601`)

### Scrub secrets from env at startup
- driver: every PTY child inherits wavesrv's environment; the auth key and stray JWT/ids would leak into user shells and their subprocesses.
- alternatives: pass secrets over a dedicated pipe fd — worse in upstream only because env was simpler with Electron `spawn`.
- tradeoff: the secret is still readable from the process environment during the pre-unset window and from the parent's env.
- significance: zenterm passes no secret in env at all; UDS peer credentials replace the shared key.
- level: V (`cmd/server/main-server.go:413` "Remove WAVETERM env vars that leak from prod => dev")

### Port announcement on stderr via fmt
- driver: Electron parses the child's stderr to learn the ephemeral ports; `log` output is prefixed and may be redirected.
- alternatives: write a port file in the data dir — worse because of stale files and extra race windows.
- tradeoff: protocol coupling through a log stream.
- significance: zenterm has no ports to announce; the UDS path is deterministic under a 0700 runtime dir.
- level: V (`cmd/server/main-server.go:610` "use fmt instead of log here to make sure it goes directly to stderr")

## Zenterm mapping
- `zenterm-srv` keeps: ordered startup (dirs → lock → store → keys → router → watchers), single-instance lock, once-guarded bounded shutdown flush, panic-isolated background tasks (Tokio task boundary + `catch_unwind`).
- Drops: both TCP listeners, the pprof HTTP endpoint (use tracing/`tokio-console` behind a dev feature, never a socket), telemetry/diagnostic loops, `.env` loading, stderr port banner.
- Hardens: sole IPC = UDS created inside a `0700` dir with restrictive umask before bind (no chmod-after-bind race), every accept checked by `LOCAL_PEERCRED`/`SO_PEERCRED` UID == own UID; no secrets in env; PLT-007 gate proves zero listening TCP via `lsof`.
