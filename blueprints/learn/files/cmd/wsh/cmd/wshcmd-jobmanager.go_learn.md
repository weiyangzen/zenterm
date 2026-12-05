# cmd/wsh/cmd/wshcmd-jobmanager.go
- source_path: `cmd/wsh/cmd/wshcmd-jobmanager.go`
- source_hash: `04b5d3308deede8b2209246c0005c6141a24ff51d7de40505caa949a3de0c1b6`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
Hidden `wsh jobmanager --jobid <uuid> --clientid <uuid>` turns the `wsh` binary into a long-lived **durable job manager** daemon on the target host (local or remote). It owns a job's PTY/process so the job survives disconnects of the app or connection. Bootstrap contract: the server's public key in env `WAVETERM_PUBLICKEY` (base64), a one-line `<label>:<token>` job access token on stdin (read within 5 s), and an already-open "ready" pipe on fd 3 used to signal readiness. It then calls `jobmanager.SetupJobManager` and parks the main goroutine forever.
Side effects: a detached process that persists after the launching shell exits. Security relies on the public key to verify the server and on the stdin token to authenticate the client.

## How
- Both ids must be UUIDs, so malformed input cannot reach paths or socket names — evidence: `cmd/wsh/cmd/wshcmd-jobmanager.go:40`
- Secrets are split across channels: the public key (not secret) comes via env, and the auth token comes via stdin, so it never appears in `ps` or `/proc/<pid>/environ` — evidence: `cmd/wsh/cmd/wshcmd-jobmanager.go:50`
- The token read runs in a goroutine and is raced against a 5 s context, so a launcher that never writes cannot hang the daemon — evidence: `cmd/wsh/cmd/wshcmd-jobmanager.go:111`
- Token format is validated with a label prefix and must be non-empty — evidence: `cmd/wsh/cmd/wshcmd-jobmanager.go:96`
- Readiness handshake on inherited fd 3, checked with a stat before use, lets the parent wait without polling — evidence: `cmd/wsh/cmd/wshcmd-jobmanager.go:68`
- After setup the main goroutine blocks forever, and the work runs in background goroutines — evidence: `cmd/wsh/cmd/wshcmd-jobmanager.go:79`

## Zenterm mapping
- `zt jobmanager` (TRM-003) is the remote and local entry point of `zenterm-durable-job`. It keeps the stdin token (never argv/env), the fd-3 readiness pipe and the UUID validation. It listens on a `0600` UDS in a `0700` per-user runtime dir and checks PEERCRED, and the job token is single-use and bound to the client id.
- Remote reattach goes through the `russh` mux to that UDS (streamlocal forwarding), never through a TCP port. Shutdown is explicit (job exit or idle TTL), not a block-forever process.
