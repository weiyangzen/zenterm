# pkg/remote/conncontroller/conncontroller.go
- source_path: `pkg/remote/conncontroller/conncontroller.go`
- source_hash: `2a82d291091bec55e75c030a3f5af2f511bea0c6051fbbace54fbbdf590a120d`
- disposition: harden_port → plt:zenterm-conn
- depth: why

## What
The stateful SSH connection lifecycle. A global registry maps each `remote.SSHOpts` to a singleton `SSHConn`.
- State: a status (`init` / `connecting` / `connected` / `disconnected` / `error`), a health value (`good` / `degraded` / `stalled`), the `*ssh.Client`, a remote domain-socket listener, the connserver session, wsh flags and errors, and a `ConnMonitor`.
- Connect: `Connect` calls `remote.ConnectToClient`, installs a monitor, and starts a `waitForDisconnect` goroutine. It then runs `tryEnableWsh`:
  - asks the user for permission to install wsh, via userinput;
  - opens a reverse-forwarded remote UDS (`/tmp/waveterm-<rand>.sock`);
  - starts `wsh connserver`, installing or upgrading the wsh binary when its version check fails;
  - hands the connserver a JWT over stdin;
  - waits for the connserver's router registration.
- Persistence: identity files and `conn:wshenabled` are written to `connections.json`.
- Helpers: `EnsureConnection` (connect on demand), `DisconnectClient`, and connection listing from `~/.ssh/config`.
- Side effects: telemetry events, conn-change events on the bus, and a remote binary install into the user's home.
- Risks: there is no auto-reconnect. The remote `/tmp` socket is protected only by a 64-bit random name and sshd's bind mask. A JWT crosses ssh stdin. A fixed 300ms sleep is used as a readiness hack.

## How
- Two locks. `lock` guards the struct fields. `lifecycleLock` serializes Connect, Close and disconnect handling. Connect is refused while the status is already connecting or connected. evidence: `pkg/remote/conncontroller/conncontroller.go:77`, `pkg/remote/conncontroller/conncontroller.go:736`
- Close order: cancel the monitor, then close the ssh client first, then the listener, then the controller session. Each step is timed and logged if it takes over 100ms. evidence: `pkg/remote/conncontroller/conncontroller.go:210`, `pkg/remote/conncontroller/conncontroller.go:213`
- Lifecycle: one goroutine blocks on `client.Wait()`, then sets `disconnected` (it keeps an `error` status and the first error string) and cleans up. Nothing retries. Callers reconnect through `EnsureConnection` only from `init`/`disconnected`; `error` is returned to the caller as-is. evidence: `pkg/remote/conncontroller/conncontroller.go:999`, `pkg/remote/conncontroller/conncontroller.go:1017`, `pkg/remote/conncontroller/conncontroller.go:1131`
- wsh channel: `client.ListenUnix("/tmp/waveterm-<16hex>.sock")` asks the remote sshd for a streamlocal reverse forward. The listener is served by `RunWshRpcOverListener`, which also feeds monitor activity. No local TCP port is opened. evidence: `pkg/remote/conncontroller/conncontroller.go:283`, `pkg/remote/conncontroller/conncontroller.go:285`, `pkg/remote/conncontroller/conncontroller.go:307`
- Connserver bootstrap: a single hard-quoted `sh -c` script prints `wsh version` or `not-installed <uname -sm>`, then execs connserver. The version line has a 30s read timeout. An outdated wsh is installed, restarted once, and re-verified. The JWT is written to stdin only when connserver asks for it. Route registration waits 5s, plus a fixed 300ms sleep. evidence: `pkg/remote/conncontroller/conncontroller.go:97`, `pkg/remote/conncontroller/conncontroller.go:490`, `pkg/remote/conncontroller/conncontroller.go:517`, `pkg/remote/conncontroller/conncontroller.go:577`
- Degrade, not fail: every wsh failure returns a typed `NoWshCode`. The SSH connection still succeeds without wsh, and the result is persisted. evidence: `pkg/remote/conncontroller/conncontroller.go:868`, `pkg/remote/conncontroller/conncontroller.go:980`
- Install consent: a userinput confirm prompt, with a checkbox that turns off future prompts globally. The answer is written to connections.json / settings.json. evidence: `pkg/remote/conncontroller/conncontroller.go:620`, `pkg/remote/conncontroller/conncontroller.go:650`
- Stale-monitor guard: a health update is applied only if the reporting client is still the current one, and only a change fires an event. evidence: `pkg/remote/conncontroller/conncontroller.go:1046`

## Why
### Separate field lock from lifecycle lock
- driver: UI status reads (`DeriveConnStatus`, GetAllConnStatus) must never block behind a connect that can sit in 60s passphrase or host-key prompts.
- alternatives: a single mutex. Worse because every status poll and event would freeze for the length of the prompt.
- tradeoff: needs naming conventions (`_withlifecyclelock`) and a documented lock order with ConnMonitor (conn.lock comes before cm.lock).
- significance: slow, interactive lifecycle work is kept apart from fast state reads. In zenterm an actor plus a watch channel removes the lock pair entirely.
- level: V (`pkg/remote/conncontroller/conncontroller.go:77` field comments "protects the fields in the struct" / "protects the lifecycle from concurrent calls")

### A disconnect is a soft state, and reconnect is caller-driven
- driver: drops are usually transient. Reconnecting may need interactive auth or host-key prompts, which must not pop up unbidden.
- alternatives: a background retry loop. Worse because it causes repeated prompts and can trigger auth lockouts or fail2ban.
- tradeoff: panes stay dead until a user action or the next `EnsureConnection`. The monitor's "stalled" state is only an indicator.
- significance: keeping `error` sticky (not overwritten by a later disconnect) preserves the root cause for the UI.
- level: V (`pkg/remote/conncontroller/conncontroller.go:1014` "disconnects happen for a variety of reasons … typically transient … so we just set the status to disconnected")

### Close the client before the listener
- driver: on a dead network, closing the listener sends SSH packets that can block forever.
- alternatives: tear down in reverse creation order. Worse because close hangs on a stalled link.
- tradeoff: the listener and session see abrupt EOFs instead of graceful shutdown.
- significance: teardown has to be safe on a half-dead transport. Zenterm drops the russh handle first for the same reason.
- level: V (`pkg/remote/conncontroller/conncontroller.go:210` "this MUST go first … can block on a dead network conn")

### Auto-installed remote helper, reached over a reverse-forwarded UDS, optional
- driver: rich features (remote file browsing, RPC, `wsh` commands) without opening TCP ports, and the terminal must keep working where wsh cannot run.
- alternatives: SFTP plus plain exec, which covers less. A TCP remote forward is worse because any local user on the remote host could reach it.
- tradeoff: it pushes and executes a binary in the remote home with user privileges. Socket safety depends on sshd `StreamLocalBindMask` and a random name. Bootstrap needs a JWT and a sleep.
- significance: optional enrichment must never gate the core connection. Zenterm keeps that, but drops the remote binary push.
- level: I (likely because every failure branch at `pkg/remote/conncontroller/conncontroller.go:885`–`915` returns a `WshCheckResult` with a NoWshCode instead of an error)

## Zenterm mapping
- `zenterm-conn` has a `ConnManager` with one tokio actor per host. It owns the russh `Handle`, with the state enum `Init|Connecting|Connected|Disconnected|Error` published on a `watch` channel, so there are no lock pairs. The error cause stays sticky.
- Reconnect: keepalive-detected drops trigger bounded exponential-backoff reconnect only when no interaction is needed (agent or Keychain creds, and the known host is unchanged). Otherwise the UI shows a prompt. The host key is re-verified fail-closed on every reconnect.
- No auto-pushed remote binary by default, and no remote `/tmp` listener. Remote files go through `zenterm-fs` over russh-sftp, and helper traffic, if ever needed, uses exec-channel stdio. Locally there are zero TCP listeners; IPC is a 0600 UDS + PEERCRED. No JWT goes into a remote process.
- Install and other consent prompts go through the zenterm prompt broker. Per-host choices are stored without secrets, and telemetry carries only error codes, never hosts or users.
