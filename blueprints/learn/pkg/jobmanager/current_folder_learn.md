# pkg/jobmanager
- folder: `pkg/jobmanager`

## What
The remote-host daemon side of durable terminals, linked into `wsh` and started as `wsh jobmanager`.
- `jobmanager.go`: setup, the per-job Unix socket, start, reconnect and stream state.
- `mainserverconn.go`: authenticated RPC handlers for one socket client.
- `jobcmd.go`: the PTY child process and its exit, input, signal and resize handling.
- `streammanager.go`: ACK and window flow control from PTY to client.
- `cirbuf.go`: the absolute-position ring with backpressure or overwrite.
- `jobmanager_unix.go` / `jobmanager_windows.go`: daemonize, or an unsupported stub.
- `streammanager_test.go`: protocol tests.

## How
- Layering inside the folder: socket/RPC (mainserverconn), then manager state (jobmanager), then process (jobcmd) and bytes (streammanager over cirbuf). evidence: `pkg/jobmanager/mainserverconn.go:98`, `pkg/jobmanager/jobmanager.go:238`, `pkg/jobmanager/jobmanager.go:261`
- Process-global singleton `WshCmdJobManager`: one job per daemon process. evidence: `pkg/jobmanager/jobmanager.go:32`
- Platform split by build tags, and only unix daemonizes. evidence: `pkg/jobmanager/jobmanager_unix.go:4`, `pkg/jobmanager/jobmanager_windows.go:4`
- Linked only from the wsh command entry. evidence: `cmd/wsh/cmd/wshcmd-jobmanager.go:74`

## Why
### One job per daemon process
- driver: isolation. A crash, leak or OOM in one session's manager must not kill other sessions, and process identity (pid plus start time) identifies the job directly.
- alternatives: one multiplexing daemon per host. Worse because of the shared fate and a more complex auth and routing table.
- tradeoff: more processes and sockets per host, and a global singleton inside each daemon.
- significance: a crash affects only the session that crashed. If you merge jobs into one daemon, `JobManagerGone` semantics and terminate-by-pid break.
- level: I (likely because `SetupJobManager` configures a single global manager for one jobId `pkg/jobmanager/jobmanager.go:48` and the socket path is per-job)

### Bytes layer (cirbuf/streammanager) independent of RPC
- driver: flow control and resume must be testable without sockets, and must survive client swaps.
- alternatives: rely on the RPC transport's own buffering. Worse because it cannot address bytes by absolute sequence or resume after reconnect.
- tradeoff: a custom sliding-window protocol on top of an RPC that already has framing.
- significance: the `DataSender` interface is the seam that lets tests and reconnects swap the transport. The tests use fake senders.
- level: I (likely because `StreamManager` depends only on the `DataSender` interface `pkg/jobmanager/streammanager.go:23` and the tests drive it directly)

## Zenterm mapping
- `zenterm-durable-job` splits into a `proto` module (messages), `ring` and `pump` (pure, forbid unsafe, property-tested) and a `daemon` module used by `zt jobmanager`. PTY and setsid calls go to `zenterm-pty`'s audited shim.
- The socket gets a 0600 runtime dir plus a PEERCRED UID check before token auth, and travels over the russh channel, never TCP.
