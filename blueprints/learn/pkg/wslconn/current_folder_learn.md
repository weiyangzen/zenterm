# pkg/wslconn
- folder: `pkg/wslconn`
- depth: why

## What
The WSL connection lifecycle, a parallel of conncontroller for `wsl://<distro>` connections.
- `wslconn.go` holds the registry, the 5-state status, connect, close and reconnect, wsh consent and install, and a connserver running in `--router` mode with stdio as the RPC transport.
- `wsl-util.go` holds bash detection, platform detection and a 4-step templated wsh install.

There is no host-key, auth or keepalive layer: the trust boundary is the local Windows user.

## How
- It reuses conncontroller only for the wsh version comparison. evidence: `pkg/wslconn/wslconn.go:21`, `pkg/wslconn/wslconn.go:295`
- Transport is the stdio of the `wsl.exe` child, with no socket listener. evidence: `pkg/wslconn/wslconn.go:337`
- Exec goes through genconn and the wsl shim. evidence: `pkg/wslconn/wslconn.go:437`
- Close leaves the distro running. evidence: `pkg/wslconn/wslconn.go:170`

## Why
### A separate package that duplicates the SSH lifecycle instead of sharing an abstraction
- driver: WSL differs in transport (child stdio, not a reverse-forwarded UDS), trust (no auth or host keys) and teardown (never stop the distro).
- alternatives: a generic `Conn` interface with SSH and WSL implementations. That is better long-term, but it would have meant refactoring conncontroller.
- tradeoff: heavy duplication (status machine, consent prompt, install flow, `normalizeArch`), and the copies drift: WSL has one lock, no monitor, and a broken disconnect waiter.
- significance: copy-paste lifecycles drift apart. Zenterm uses one host actor generic over the transport backend.
- level: I (likely because `tryEnableWsh`, `getPermissionToInstallWsh` and `persistWshInstalled` are near-verbatim copies, compare `pkg/wslconn/wslconn.go:587` with `pkg/remote/conncontroller/conncontroller.go:868`)

### Depend on conncontroller, not the reverse
- driver: reuse the version check without conncontroller knowing about WSL.
- alternatives: move the version check to a shared leaf. Cleaner, but not done.
- tradeoff: WSL code pulls in the whole SSH controller package (and x/crypto) transitively.
- significance: dependencies point from the specialized controller to the primary one, never back.
- level: I (likely because the only conncontroller symbol used is `IsWshVersionUpToDate`, `pkg/wslconn/wslconn.go:295`)

## Zenterm mapping
- The `zenterm-conn` WSL2 bridge is a `WslBackend` under the same generic host actor, state `watch` and reconnect policy as SSH, with liveness from `Child::wait`.
- Files go through the `zenterm-fs` WSL provider with canonical containment. There are no sockets in the distro, no TCP, and no unconsented helper install.
