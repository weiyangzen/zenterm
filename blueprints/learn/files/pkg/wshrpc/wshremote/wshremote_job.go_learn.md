# pkg/wshrpc/wshremote/wshremote_job.go
- source_path: `pkg/wshrpc/wshremote/wshremote_job.go`
- source_hash: `68e3a91e840ac4b45ed0f4ec60e6f3316ab26aa486c3a01de5782a5775bf24fb`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
Remote side of durable "jobs" (long-running commands that survive connection loss). `RemoteStartJobCommand` spawns `wsh jobmanager --jobid --clientid` as a detached child, hands it a job access token over stdin, waits up to 5 s for a ready line on an extra-fd pipe, then connects to the job manager's Unix socket, authenticates with the main-server JWT, waits for the job route to register on the router, and sends `StartJobCommand` (cmd, args, merged env, term size, stream meta). Reconnect/disconnect/terminate handlers re-attach to, detach from, or SIGTERM an existing job manager identified by (pid, start time).
Risks: job socket path is derived from caller-supplied job id; env from the caller overrides the connserver's initial env.

## How
- Secret hand-off avoids argv: the job access token is written to the child's stdin and stdin closed, the public key passed via environment, so neither appears in `ps` output — evidence: `pkg/wshrpc/wshremote/wshremote_job.go:177`, `pkg/wshrpc/wshremote/wshremote_job.go:154`
- Readiness via a dedicated pipe passed as an extra file descriptor; a marker line or EOF/timeout decides success, and the child is killed on failure — evidence: `pkg/wshrpc/wshremote/wshremote_job.go:156`, `pkg/wshrpc/wshremote/wshremote_job.go:217`, `pkg/wshrpc/wshremote/wshremote_job.go:243`
- The job manager connection is registered on the router as an untrusted link and must authenticate with the main-server JWT before its job route is accepted — evidence: `pkg/wshrpc/wshremote/wshremote_job.go:56`, `pkg/wshrpc/wshremote/wshremote_job.go:85`
- Route registration is awaited with a 500 ms deadline so a manager that authenticates but never announces its route is torn down — evidence: `pkg/wshrpc/wshremote/wshremote_job.go:92`
- Socket lives at `/tmp/waveterm-<uid>/<jobid>.sock`; job id is used verbatim in the filename — evidence: `pkg/wavebase/wavebase.go:480`, `pkg/wshrpc/wshremote/wshremote_job.go:46`
- PID-reuse guard: reconnect and terminate only act when the process create time equals the recorded start timestamp — evidence: `pkg/wshrpc/wshremote/wshremote_job.go:38`, `pkg/wshrpc/wshremote/wshremote_job.go:344`
- Idempotent teardown: cleanup is wrapped in `sync.Once` (close conn, unregister link, drop map entry) and reconnect closes any existing connection first — evidence: `pkg/wshrpc/wshremote/wshremote_job.go:58`, `pkg/wshrpc/wshremote/wshremote_job.go:305`
- Child stdout/stderr are drained line-by-line into the log to prevent pipe-buffer stalls (and may log anything the manager prints) — evidence: `pkg/wshrpc/wshremote/wshremote_job.go:185`

## Zenterm mapping
- Durable jobs are not in zenterm's first scope; the patterns kept for `zenterm-srv`/`zenterm-pty`: secrets via stdin/fd never argv, extra-fd readiness pipe, (pid, start_time) identity, `Once` teardown.
- Job sockets go in a `0700` per-user runtime dir (`$XDG_RUNTIME_DIR` / `~/Library/...`), `0600` socket, `SO_PEERCRED`/`LOCAL_PEERCRED` UID check in addition to token auth; job ids validated as UUIDs.
- Child log draining passes through the redaction layer so tokens printed by a child never reach logs.
