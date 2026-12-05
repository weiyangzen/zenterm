# pkg/wshrpc/wshremote
- folder: `pkg/wshrpc/wshremote`
- depth: why

## What
The "connserver" RPC implementation that runs inside `wsh` on the target machine (remote over SSH/WSL, or local), answering host-side commands routed from the main server.
- `wshremote.go` — `ServerImpl` state, misc handlers, persistent socket symlink, badge pid watch.
- `wshremote_file.go` — filesystem ops (copy, list, info, touch, move, mkdir, write, stream-read, delete).
- `wshremote_job.go` — spawn/reconnect/terminate durable job managers.
- `processviewer.go` — cached process listing and signals.
- `sysinfo.go` — 1 Hz CPU/memory telemetry via pubsub.

## How
- One receiver type implements the generated server interface for all host-side commands — evidence: `pkg/wshrpc/wshremote/wshremote.go:35`, `pkg/wshrpc/wshremote/wshremote.go:58`
- No filesystem root: paths are `~`-expanded and cleaned, symlinks followed — evidence: `pkg/wavebase/wavebase.go:151`, `pkg/wshrpc/wshremote/wshremote_file.go:339`
- Copy capped at 32 MiB by stat size — evidence: `pkg/wshrpc/wshremote/wshremote_file.go:31`
- Job managers attach as untrusted router links and must authenticate — evidence: `pkg/wshrpc/wshremote/wshremote_job.go:56`
- Telemetry published with persist history — evidence: `pkg/wshrpc/wshremote/sysinfo.go:59`

## Why
### Run host operations in a helper on the target, not via SFTP/exec from the client
- driver: Wave needs rich host semantics (mime detection, process lists, durable jobs, shell integration) uniformly across local, SSH and WSL.
- alternatives: SFTP + ad-hoc `exec` per operation — no process/job semantics, many round trips.
- tradeoff: a binary must be installed on every host (`~/.waveterm/bin/wsh`) and is a large remote attack surface with full user privileges.
- significance: zenterm prefers SFTP/`russh` without a resident helper (`PLT-006`), shrinking remote attack surface.
- level: I (likely because the same wsh binary already ran on the remote for shell integration)

### Split by concern into files on one receiver
- driver: file ops, jobs and process viewer evolve independently but share router/client state.
- alternatives: separate service types per concern — would need separate route registration.
- tradeoff: one large interface; any routed caller can invoke any handler.
- significance: zenterm should split host capabilities into separately authorized services.
- level: I (likely because Go method sets let files extend one type cheaply)

### Durable jobs via a separate job-manager process
- driver: commands must survive connserver/SSH disconnects and be re-attachable.
- alternatives: run commands as children of the connserver — they die with it.
- tradeoff: another socket, token hand-off, pid-reuse checks, and reconnection protocol.
- significance: pattern (stdin token, readiness fd, (pid, start_time) identity) informs `zenterm-pty` detach design.
- level: I (likely because reconnect handlers check `JobManagerStartTs` to survive pid reuse)

## Zenterm mapping
- Remote file access through the symlink-safe VFS (rooted resolution, no-follow), byte caps on streams, clamped modes.
- Any local helper socket is `0600` in a `0700` dir with `SO_PEERCRED`/`LOCAL_PEERCRED`; ids validated before path use; zero TCP.
