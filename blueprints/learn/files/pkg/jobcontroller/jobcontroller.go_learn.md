# pkg/jobcontroller/jobcontroller.go
- source_path: `pkg/jobcontroller/jobcontroller.go`
- source_hash: `051c469322801c5f333147315bbd385c7094932a290ea81035c049c86c1fb02c`
- disposition: harden_port → term:zenterm-durable-job
- depth: how

## What
The local (main server) half of durable jobs, about 1.6k lines. It persists a `Job` object for each remote job manager (connection, cmd/args/env, term size, auth token, pid and start timestamps, status init/running/done with a reason, exit info, stream done/error, attached block) and drives the lifecycle over wsh RPC routes.
The flow:
- `StartJob` mints a jobId, a 32-byte hex auth token and a JWT with MainServer and JobId claims. It inserts the DB row, attaches the block, creates a stream reader with a 64 KiB rwnd and a 10 MiB circular job output file, and sends `RemoteStartJobCommand` to the connserver.
- `runOutputLoop` appends the stream to the job file and mirrors it into the attached block's term file.
- `ReconnectJob` (deduplicated with singleflight) re-authenticates, waits for the job route, and calls `restartStreaming`, which resumes from file size plus recorded gap.
- Termination is coordinated through `TerminateOnReconnect` and happens only when both cmd-exited and stream-done are true.
Background workers: a connection-change reconciler (reconnect all jobs on conn up), route up/down handlers with rate-limited auto-reconnect, block-close termination, and a 2-pass job pruner.
Also here: `IsBlockTermDurable`, the policy that defaults durable to true for remote connections (block meta, then connection config, then global setting).
Risks: job env (including the swap token) is logged in plain text. Pruning and termination depend on DB polling.

## How
- Resume offset = local file size + `totalgap` meta. When the server reports a higher sequence, the difference is added to the gap total and the reader's next sequence moves forward. Lost bytes are counted, not hidden. evidence: `pkg/jobcontroller/jobcontroller.go:1238`, `pkg/jobcontroller/jobcontroller.go:1313`
- Exactly one reconnect or terminate per job at a time, via `singleflight.Group` keyed by jobId. evidence: `pkg/jobcontroller/jobcontroller.go:1052`, `pkg/jobcontroller/jobcontroller.go:932`
- Terminate intent survives disconnects: `TerminateOnReconnect=true` is written before the remote call. If the connection is down, the next reconnect terminates instead of resuming. evidence: `pkg/jobcontroller/jobcontroller.go:949`, `pkg/jobcontroller/jobcontroller.go:1080`
- Manager shutdown needs both conditions: the command has exited (`CmdExitTs != 0`) and the stream is done, so no output tail is lost. evidence: `pkg/jobcontroller/jobcontroller.go:906`
- Superseded streams stop on their own: each output loop compares its streamId with the current one in `jobStreamIds` and exits if replaced, so an old and a new loop never both append. evidence: `pkg/jobcontroller/jobcontroller.go:824`
- Connection reconcile is edge-triggered and coalesced: `actual` and `processed` flags per connection, a 1-slot kick channel, and one goroutine per pending transition. Re-kicks after each run catch flaps. evidence: `pkg/jobcontroller/jobcontroller.go:250`, `pkg/jobcontroller/jobcontroller.go:283`
- Auto-reconnect after route-down only if the SSH connection is still up after a 1 s delay, rate-limited to once per 30 s per job. evidence: `pkg/jobcontroller/jobcontroller.go:381`, `pkg/jobcontroller/jobcontroller.go:404`
- Two-pass pruning: a done, unattached job is deleted only if it was a candidate in two consecutive 1-minute sweeps. evidence: `pkg/jobcontroller/jobcontroller.go:317`, `pkg/jobcontroller/jobcontroller.go:334`
- Remote manager gone: if reconnect reports `JobManagerGone`, the job is marked done with reason gone and "[session gone]" is written to the terminal. evidence: `pkg/jobcontroller/jobcontroller.go:1123`
- Secret leak (anti-pattern): the start path logs the full env map, which contains `WAVETERM_SWAPTOKEN` and possibly the JWT. evidence: `pkg/jobcontroller/jobcontroller.go:717`

## Zenterm mapping
- `zenterm-durable-job` owns a `JobSupervisor` state machine (Init, Running{Connected|Disconnected}, Done{reason}) persisted in `zenterm-store` (0600 WAL). It ports gap accounting, the per-job single-flight, terminate-on-reconnect intent, the exit-and-stream-done rule and superseded-stream guards.
- Reconnect triggers come from `zenterm-conn` connection events over the in-process bus, not DB polling. Auto-reconnect keeps the delay and cooldown, and reconnect never bypasses the strict known_hosts check: a host key mismatch fails closed and leaves jobs disconnected, with no auto-accept.
- Env values and tokens are `SecretString` and never logged. The 32-byte job token is stored in the OS Keychain via `zenterm-secrets`, not in plaintext DB JSON.
