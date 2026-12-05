# pkg/blockcontroller/durableshellcontroller.go
- source_path: `pkg/blockcontroller/durableshellcontroller.go`
- source_hash: `3f449b23de237fe1e1c6d9efcce1a472b2c6e75055eb778ca58fc085adc6eaa5`
- disposition: harden_port → term:zenterm-pty
- depth: how

## What
The controller used for durable shells on remote (SSH) connections. It owns no PTY. Instead it holds a `JobId` that refers to a remote job manager process, which survives disconnects, and it hands all I/O to `jobcontroller`.
`Start` reattaches to a running job if the block already has one. If the job manager is dead, it starts a new job only when `force` is set, and otherwise leaves the block unstarted. After that it always calls `jobcontroller.ReconnectJob`.
`startNewJob` resolves remote info (shell, home) via the connserver route, builds the swap token plus a JWT bound to the persistent remote socket name, and calls `shellexec.StartRemoteShellJob`.
Input is sent as `CommandJobInputData` with an input-session uuid and a monotonic sequence number. `Stop` acts only on destroy, by terminating and detaching the job.
Risks: status falls back to the last known value when the DB lookup fails. Local connections are rejected outright, so durability is remote-only.

## How
- Reattach-or-start decision: an existing jobId plus a manager in `running` state means reuse. A non-running manager with `force=false` leaves the block in `init` (no silent respawn). With `force=true` a new job replaces it. evidence: `pkg/blockcontroller/durableshellcontroller.go:150`
- Status is derived, not stored: `GetRuntimeStatus` asks jobcontroller for the manager status every time and caches `LastKnownStatus` only as a fallback when the lookup errors. evidence: `pkg/blockcontroller/durableshellcontroller.go:80`
- Input ordering: each controller instance gets a random `InputSessionId`, and every input carries `++inputSeqNum`. The remote `QuickReorderQueue` uses (session, seq) to restore order across async RPC delivery. evidence: `pkg/blockcontroller/durableshellcontroller.go:73`, `pkg/blockcontroller/durableshellcontroller.go:213`
- Stop semantics: a non-destroy stop (for example app shutdown) does nothing, so the remote job keeps running for later reattach. Only destroy (block closed) terminates it. evidence: `pkg/blockcontroller/durableshellcontroller.go:192`
- Durable is remote-only: local connection names are rejected at Start. evidence: `pkg/blockcontroller/durableshellcontroller.go:145`
- The new-job JWT is scoped to `GetPersistentRemoteSockName(clientId)`, a stable per-client remote socket rather than the per-session one, so wsh inside the durable shell keeps working after reconnects. evidence: `pkg/blockcontroller/durableshellcontroller.go:252`

## Zenterm mapping
- `zenterm-durable-job` (`#![forbid(unsafe_code)]`) absorbs the reattach-or-start rule, "only destroy kills the job", and the (session uuid, seq) input ordering. The remote half is `zt jobmanager` reached over the russh mux (`zenterm-conn`), with no JWT in the env.
- Zenterm extends durability to local panes as an option (daemon-held PTY in `zenterm-srv`), while keeping WaveTerm's default of remote-only durability.
