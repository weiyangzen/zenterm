# pkg/jobcontroller
- folder: `pkg/jobcontroller`

## What
A single large file, `jobcontroller.go`: the main-server (local) side of durable remote jobs. It persists `Job` objects and drives start, reconnect, stream resume and terminate over wsh routes to the remote job manager. It mirrors job output into the attached block's term file, reacts to connection, route and block-close events, auto-reconnects, prunes dead jobs, and defines the `term:durable` policy (`IsBlockTermDurable`).
Callers are blockcontroller's durable controller, shellexec (`StartRemoteShellJob`), wshserver handlers and the server init.

## How
- All durable state lives in the DB (`waveobj.Job`), and in-memory maps hold only connection status and stream ids. A server restart can therefore reconnect every running job. evidence: `pkg/jobcontroller/jobcontroller.go:650`, `pkg/jobcontroller/jobcontroller.go:92`
- Event-driven workers subscribe to route up/down, connection change and block close at init. evidence: `pkg/jobcontroller/jobcontroller.go:112`
- Resume protocol: prepare-connect at file size plus gap, then start-stream, then the output loop. evidence: `pkg/jobcontroller/jobcontroller.go:1204`
- Per-job single-flight for reconnect and terminate. evidence: `pkg/jobcontroller/jobcontroller.go:108`

## Why
### Split durable jobs into jobcontroller (local, stateful) and jobmanager (remote, minimal)
- driver: the remote half ships inside the `wsh` binary on arbitrary hosts and must stay small with no DB. The local half needs wstore, filestore, telemetry and events.
- alternatives: one package compiled into both binaries. Worse because wsh would link the SQLite store and the broker. A design with no persistent local state is worse too, because jobs could not be found again after an app restart.
- tradeoff: the protocol (start, prepare, start-stream, input, ack, terminate, reconnect) must be versioned across two binaries, and the job carries `WaveVersion`.
- significance: the local side is the authority for identity and policy, and the remote side is the authority for process and bytes. jobmanager imports no store packages, which is the boundary that keeps wsh slim.
- level: I (likely because jobmanager imports only baseds, unixutil, wavejwt, wshrpc and wshutil (no wstore/filestore), and it is linked only from `cmd/wsh/cmd/wshcmd-jobmanager.go:17`)

### Policy function shared with the frontend
- driver: whether a block is durable decides both the server controller type and the frontend UI (status badges, reconnect affordances).
- alternatives: the server computes it and pushes it to the frontend. Worse because the frontend needs it synchronously from meta and config atoms.
- tradeoff: logic is duplicated in Go and TypeScript, and the comment warns that they must stay in sync.
- significance: durability is resolved as block meta, then connection config, then global setting, with a default of true for remote. Local and WSL are never durable.
- level: V (`pkg/jobcontroller/jobcontroller.go:1347` "this function must be kept up to date with getBlockTermDurableAtom in frontend/app/store/global.ts")

## Zenterm mapping
- `zenterm-durable-job` owns the local supervisor and a protocol crate shared with `zt jobmanager`. Since zenterm has no JS UI, `is_durable()` is defined once in Rust and consumed by both the GPUI view and the supervisor.
- Job tokens are kept in `zenterm-secrets` (Keychain), job rows in `zenterm-store` (0600 WAL), and nothing secret is ever logged.
