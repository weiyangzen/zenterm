# pkg/remote
- folder: `pkg/remote`
- depth: why

## What
The SSH transport layer and the root of the connection subtree.

Direct files:
- `sshclient.go`: stateless client construction, auth callbacks, the known_hosts TOFU and fail-closed callback, ProxyJump recursion, error classification.
- `connutil.go`: connection-name parsing, platform detection, wsh binary push.
- `sshagent_unix.go` / `sshagent_windows.go` plus their tests: platform-specific agent dial.

Subfolders:
- `conncontroller`: stateful lifecycle and keepalive monitor.
- `connparse`: pure URI parser.
- `fileshare`: remote file-system facade and helpers.

Consumers: conncontroller, wslconn (through conncontroller), shellexec, wshserver.

## How
- Dependency direction is downward: `conncontroller` imports `remote`, never the reverse, so the stateless dial and auth code has no lifecycle state. evidence: `pkg/remote/conncontroller/conncontroller.go:26`
- `remote` reaches the user only through `pkg/userinput` and reads secrets only through `pkg/secretstore`. It has no UI or bus types of its own. evidence: `pkg/remote/sshclient.go:30`, `pkg/remote/sshclient.go:32`
- Platform differences are confined to build-tagged files that define one unexported function each. evidence: `pkg/remote/sshagent_unix.go:1`, `pkg/remote/sshagent_windows.go:1`
- Remote command execution goes through the transport-neutral `genconn` interfaces, not raw sessions. evidence: `pkg/remote/connutil.go:62`, `pkg/remote/connutil.go:124`
- `connparse` depends only on wshrpc/wshutil and not on SSH, so file code can parse URIs without pulling in the transport. evidence: `pkg/remote/connparse/connparse.go:12`

## Why
### Split stateless SSH primitives (`remote`) from stateful lifecycle (`conncontroller`)
- driver: dialing, auth and host-key checks are pure functions of config plus prompts. The lifecycle (status, monitor, wsh bootstrap) is long-lived mutable state.
- alternatives: one package holding both. Worse because ProxyJump recursion and tests would drag in registries, locks and the event bus.
- tradeoff: some concepts live in two places (error codes in `remote`, statuses in `conncontroller`), and wslconn reaches into conncontroller for the version check.
- significance: the security-critical host-key and auth code is small and reviewable on its own. Zenterm keeps this as `zenterm-conn::{transport, manager}`.
- level: I (likely because `ConnectToClient` takes all state as parameters, `pkg/remote/sshclient.go:871`, while all mutable state lives in `SSHConn`)

### Platform agent dial via build tags, not runtime branching
- driver: the Windows agent is a named pipe (`go-winio`) and Unix uses a socket. Linking winio on Unix (or the reverse) is unwanted.
- alternatives: a `runtime.GOOS` switch. Worse because both dependencies get compiled into every build.
- tradeoff: there are two near-empty files plus two tests, and behavior differs (a 500ms timeout on Windows, none on Unix).
- significance: platform-specific I/O belongs at the leaves behind one signature. Zenterm uses `cfg(unix)`/`cfg(windows)` modules the same way.
- level: I (likely because both files define the same `dialIdentityAgent` signature, `pkg/remote/sshagent_unix.go:8`)

### Keep file-path parsing (`connparse`, `fileshare`) under `remote` but transport-free
- driver: file URIs name connections (`wsh://host/...`), so they belong with connection concepts, but the parsers must also run inside the remote connserver.
- alternatives: put the parsers inside wshfs. Worse because wshremote and the web handlers also need them without the RPC client.
- tradeoff: the package tree suggests SSH coupling that does not exist, and connparse still knows about `wsl://`.
- significance: leaf parsers have no dependencies and are unit-testable (connparse has 400+ lines of tests).
- level: I (likely because connparse imports no SSH package, `pkg/remote/connparse/connparse.go:12`)

## Zenterm mapping
- `zenterm-conn`: `transport` (russh dial, strict known_hosts SHA-256 fail-closed, TOFU only on first connect, agent auth with forwarding OFF, `SecretString` creds from the Keychain, ProxyJump) and `manager` (per-host actor, keepalive and reconnect). The WSL2 bridge is a sibling backend.
- `zenterm-fs`: the URI parsing and VFS providers, with canonical containment, O_NOFOLLOW, atomic writes and trash-first remove. There are zero TCP listeners, and `#![forbid(unsafe_code)]` applies in both crates.
