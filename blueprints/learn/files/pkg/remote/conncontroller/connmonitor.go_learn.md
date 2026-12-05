# pkg/remote/conncontroller/connmonitor.go
- source_path: `pkg/remote/conncontroller/connmonitor.go`
- source_hash: `e7879c4f5fb28f91c45a531ed489a3d0d1c7ac0146b9d5b4f94cc69e2192cdc1`
- disposition: harden_port → plt:zenterm-conn
- depth: how

## What
A per-client SSH liveness monitor. `MakeConnMonitor(conn, client)` starts one goroutine with a 5s ticker. It tracks three atomic timestamps:
- `LastActivityTime`: set by any RPC listener traffic, connserver output, or keepalive reply.
- `LastInputTime`: set by user keystrokes via `NotifyInput`.
- `KeepAliveSentTime`: when the outstanding keepalive was sent.

When the link has been idle long enough it sends `keepalive@openssh.com` with want-reply. It reports health back to the `SSHConn` as good, degraded, or stalled. It never closes or reconnects the connection; that is left to the controller and the UI.

## How
- Lock order: `conn.lock` is taken before `cm.lock`. Code holding `cm.lock` must never call into SSHConn. Health status is set only with `cm.lock` released. evidence: `pkg/remote/conncontroller/connmonitor.go:17`, `pkg/remote/conncontroller/connmonitor.go:55`
- Adaptive thresholds. The connection counts as "urgent" if there was input in the last 10s. A keepalive is sent after 10s idle (1s if urgent). The link is marked stalled once a keepalive has been in flight longer than 10s (5s if urgent). evidence: `pkg/remote/conncontroller/connmonitor.go:73`, `pkg/remote/conncontroller/connmonitor.go:141`, `pkg/remote/conncontroller/connmonitor.go:149`
- At most one keepalive is in flight, guarded by a flag. A reply marks the link Good. A send error only logs, so a broken link shows up as stalled rather than as a false-good. evidence: `pkg/remote/conncontroller/connmonitor.go:81`, `pkg/remote/conncontroller/connmonitor.go:121`
- Input-triggered probe: input arrives on a 1-slot channel (non-blocking send). If no activity follows within 1s, the link is marked Degraded and a check runs immediately. evidence: `pkg/remote/conncontroller/connmonitor.go:68`, `pkg/remote/conncontroller/connmonitor.go:176`
- Self-termination: the loop exits when the conn's current client is no longer this one, or when the context is cancelled by Close. Health writes carry this client, so a stale monitor cannot overwrite the status of a newer connection. evidence: `pkg/remote/conncontroller/connmonitor.go:168`, `pkg/remote/conncontroller/connmonitor.go:56`, `pkg/remote/conncontroller/connmonitor.go:194`

## Zenterm mapping
- `zenterm-conn` sets the russh client config `keepalive_interval`/`keepalive_max` for protocol-level liveness, plus an input-urgency probe in a `tokio::select!` over interval ticks and an input notify channel.
- Health is published on the per-host `watch` channel. Stalled past a bound feeds the reconnect policy: backoff and silent reconnect when no prompt is needed, never bypassing host-key verification.
