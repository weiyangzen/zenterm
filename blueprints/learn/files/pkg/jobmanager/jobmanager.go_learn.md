# pkg/jobmanager/jobmanager.go
- source_path: `pkg/jobmanager/jobmanager.go`
- source_hash: `df0a21839b6a888fc46def1ca13106db80c0484793e012dcad7626e01cd91deb`
- disposition: harden_port → term:zenterm-durable-job
- depth: why

## What
The remote-side durable job manager. It runs as a daemonized `wsh` process on the SSH host, one per job, and owns the job's PTY independently of the WaveTerm app and the SSH connection.
`SetupJobManager` stores the client and job IDs, the main server's JWT public key and the job auth token. It creates a `StreamManager` (PTY output ring) and an input reorder queue, opens a per-job Unix socket under `/tmp/waveterm-<uid>/`, starts the input worker, signals readiness on a ready-file fd, and daemonizes.
Connections arriving on the socket become `MainServerConn` RPC peers. After auth, the peer can `StartJob` (spawn the PTY via `MakeJobCmd`, attach the PTY reader to the stream manager, return the cmd and manager pid plus start timestamps), `PrepareConnect` (resume at a sequence with the window corked), `StartStream` (uncork) and send input.
Only one attached client and one stream client at a time: a new client kicks out the old one.
Risks: socket safety relies on the 0700 directory (an existing dir is not re-checked) and the default umask. Auth is by JWT and token rather than kernel peer credentials.

## How
- Single-writer job state: one mutex guards Cmd, attached client, stream client and pending stream meta. A second `StartJob` is rejected. evidence: `pkg/jobmanager/jobmanager.go:222`
- Reconnect is two-phase: `PrepareConnect` attaches the new stream at the client's last sequence with `RWnd=0` (corked) and reports exit/stream-done state. `StartStream` then attaches the writer and opens the real window. No bytes flow until the client has set up its reader. evidence: `pkg/jobmanager/jobmanager.go:330`, `pkg/jobmanager/jobmanager.go:353`
- Takeover semantics: connecting a stream client while one exists disconnects the old one (`ClientDisconnected` and detach of the old stream id). `SetAttachedClient` closes the previous attached client. Last connector wins. evidence: `pkg/jobmanager/jobmanager.go:174`, `pkg/jobmanager/jobmanager.go:211`
- Process identity returned as (pid, create-time) for both the cmd and the manager, so later terminate/reconnect requests can detect pid reuse. evidence: `pkg/jobmanager/jobmanager.go:275`, `pkg/jobmanager/jobmanager.go:293`
- Ordered input: inputs are queued by (InputSessionId, SeqNum) into a `QuickReorderQueue` (1000 entries, 100 ms reorder timeout) and drained by one goroutine into the PTY. evidence: `pkg/jobmanager/jobmanager.go:57`, `pkg/jobmanager/jobmanager.go:96`
- Ready handshake before daemonize: it writes `Wave-JobManagerStart` to the ready fd and closes it, so the launcher knows the socket exists before the process detaches. evidence: `pkg/jobmanager/jobmanager.go:74`
- Socket path: per-uid dir created 0700 under `/tmp`. Any stale socket is removed and the listener accepts in a loop. Each conn gets wsh RPC channels. evidence: `pkg/jobmanager/jobmanager.go:379`, `pkg/jobmanager/jobmanager.go:414`

## Why
### A separate daemon per job on the remote host
- driver: a shell must survive laptop sleep, network drops and app restarts. Only a process that is not a child of the SSH session (setsid, SIGHUP ignored) outlives the connection.
- alternatives: rely on tmux or screen on the remote. Worse because of an external dependency, a double terminal emulator, and loss of OSC integration (the integration scripts even disable themselves under tmux). A single multi-job daemon is the other option, and it is worse for blast radius: one crash kills every session.
- tradeoff: one process and one socket per job, cleanup complexity (pruning, TerminateOnReconnect), and unix-only support.
- significance: durability lives on the far side of the network, and the local side keeps only an identity (jobId, pid, start time) and a byte offset. If you move ownership local, reattach becomes impossible.
- level: I (likely because of `daemonize` (setsid + ignore SIGHUP) at `pkg/jobmanager/jobmanager_unix.go:20` and the unix-only guard at `pkg/jobmanager/jobmanager.go:49`)

### Corked prepare/start reconnect protocol
- driver: after a reconnect the client's file may hold N bytes while the ring has moved on. The server must agree on a resume sequence before sending, or bytes get duplicated or lost.
- alternatives: start streaming right away from the head of the ring. Worse because the client cannot yet know whether a gap occurred, and its reader may not be registered on the new route.
- tradeoff: an extra round trip on every reconnect.
- significance: sequence-addressed, window-gated streaming gives an exactly-once append to the local scrollback (or an explicit gap record). If you drop the cork, races show up as garbled replays.
- level: I (likely because `corkedStreamMeta.RWnd = 0` at `pkg/jobmanager/jobmanager.go:331` and the "call PrepareConnect first" error at `pkg/jobmanager/jobmanager.go:361`)

### Last connector wins
- driver: a stale half-open TCP/SSH connection may still look attached. A new connection from the real user must be able to take over without waiting for a timeout.
- alternatives: reject the second client until the first disconnects. Worse because half-open connections can linger for minutes and lock the user out.
- tradeoff: two app instances fight over one job, and each kicks the other.
- significance: fast recovery over exclusivity, because WaveTerm assumes a single owning client (the clientId is logged as owner).
- level: I (likely because of the log text "kicking out existing client" at `pkg/jobmanager/jobmanager.go:216`)

## Zenterm mapping
- `zenterm-durable-job` (forbid unsafe) ports the corked two-phase reconnect, (pid, start-time) identity and last-connector-wins as a pure state machine. The remote daemon is `zt jobmanager`, and `setsid`/PTY spawning calls into `zenterm-pty`'s audited shim.
- Hardening: the job socket lives in `$XDG_RUNTIME_DIR` (else a per-uid 0700 dir whose owner and mode are verified with `lstat`, with no symlink following). The socket file is 0600, and every connection is checked with `SO_PEERCRED`/`LOCAL_PEERCRED` UID before any RPC, in addition to the job token. The job token is a `SecretString` and never logged.
