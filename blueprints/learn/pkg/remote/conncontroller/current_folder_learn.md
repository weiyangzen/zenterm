# pkg/remote/conncontroller
- folder: `pkg/remote/conncontroller`
- depth: why

## What
The stateful SSH connection manager. It has two files:
- `conncontroller.go`: a global `SSHOpts` → `SSHConn` registry, the status machine (init/connecting/connected/disconnected/error), and connect/close/disconnect handling. It also covers wsh consent, install and connserver bootstrap over a reverse-forwarded remote UDS, persistence of connection settings, and connection listing from ssh_config.
- `connmonitor.go`: per-client keepalive and stall detection, reporting good/degraded/stalled health.

Consumers: block controllers and shellexec (`EnsureConnection`, `GetConn`), wshserver RPCs, wslconn (version-check helper).

## How
- The lifecycle runs under `lifecycleLock`, field reads under `lock`, and the monitor under its own `cm.lock`, in the documented order conn.lock before cm.lock. evidence: `pkg/remote/conncontroller/conncontroller.go:77`, `pkg/remote/conncontroller/connmonitor.go:17`
- A new monitor is created per client on every connect, replacing the old one, and exits once its client is no longer current. evidence: `pkg/remote/conncontroller/conncontroller.go:968`, `pkg/remote/conncontroller/connmonitor.go:168`
- Health flows from monitor to conn through one method that filters on client identity. evidence: `pkg/remote/conncontroller/conncontroller.go:1043`
- Reconnect is on demand through `EnsureConnection`. A disconnect is a soft state, with no retry loop. evidence: `pkg/remote/conncontroller/conncontroller.go:1131`, `pkg/remote/conncontroller/conncontroller.go:1020`

## Why
### Monitor as a separate type and file with a strict lock order
- driver: keepalive runs on its own goroutine and timers, and must never deadlock with UI status reads or lifecycle transitions.
- alternatives: inline keepalive fields and goroutines in SSHConn. Worse because it shares one lock across timers and a lifecycle that blocks on prompts.
- tradeoff: there are two objects whose lifetimes must stay in sync (Close nils the monitor, and the monitor checks the current client).
- significance: liveness detection is decoupled from lifecycle control: the monitor only reports, the controller decides. Zenterm keeps this split (keepalive task vs host actor).
- level: V (`pkg/remote/conncontroller/connmonitor.go:18` "CRITICAL: Methods that hold cm.lock must NEVER call into SSHConn (deadlock - violates ordering)")

### Package-level singleton registry keyed by SSHOpts
- driver: many blocks share one SSH connection to the same user@host:port, so connection setup, prompts and the wsh install happen once.
- alternatives: one connection per block. Worse because it means N auth prompts and N connserver installs.
- tradeoff: global mutable state, and entries are never evicted (the map only grows).
- significance: multiplexing panes over one authenticated transport matches zenterm's single `russh` mux serving both terminals and files.
- level: I (likely because `GetConn` always creates on first use, `pkg/remote/conncontroller/conncontroller.go:1086`, and all callers share the result)

### Lifecycle lives beside, not inside, the stateless SSH package
- driver: the lifecycle needs wps events, wconfig writes, telemetry and wshutil routing, which `remote` must not depend on.
- alternatives: put the lifecycle in `remote`. Worse because it would create import cycles with genconn and wshutil users and enlarge the security core.
- tradeoff: wslconn duplicates much of this file instead of sharing an abstraction.
- significance: dependencies point from lifecycle to transport, and the transport has no knowledge of UI or telemetry.
- level: I (likely because the conncontroller imports at `pkg/remote/conncontroller/conncontroller.go:26`–`40` include wps, telemetry, wshutil and wstore, which `remote` never imports)

## Zenterm mapping
- `zenterm-conn::manager`: one tokio actor per host, holding the russh handle, state on a `watch` channel, a sticky error cause, and a keepalive task (russh keepalive plus an input-urgency probe).
- Reconnect uses bounded backoff and happens silently only when no prompt is needed; host keys are re-verified fail-closed on every reconnect. The registry evicts idle hosts. There is no remote binary push or remote UDS, and local IPC is 0600 UDS + PEERCRED only.
