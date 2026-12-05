# pkg/wslconn/wslconn.go
- source_path: `pkg/wslconn/wslconn.go`
- source_hash: `897da5fd1fc56e527117f3ce7dd0cbc1ce709ee7b52c497cd97c3badccee17ff`
- disposition: harden_port → plt:zenterm-conn
- depth: how

## What
The WSL counterpart of conncontroller. A global registry maps each distro name to a `WslConn`, which holds the status (same five states), the `*wsl.Distro`, the connserver `WslCmd`, the wsh flags and errors, and a cancel func.

`Connect` resolves the distro and then runs `tryEnableWsh`:
- an install-consent prompt via userinput;
- a fixed remote socket path (no listener);
- `StartConnServer`, which runs `wsh connserver --router` with stdio as the RPC transport;
- install via `CpWshToRemote` when the version check fails.

Also provides `EnsureConnection`, `Reconnect` (Close then Connect) and `DisconnectClient`. There is no health monitor and no host-key or auth step, since trust is the local Windows user.

## How
- One lock for both fields and lifecycle. Unlike SSHConn there is no lifecycle lock, and Connect only checks the status flag. evidence: `pkg/wslconn/wslconn.go:51`, `pkg/wslconn/wslconn.go:494`
- Stdio transport: connserver runs in router mode, and its stdout lines and stdin pipe are served by `HandleStdIOClient`. The domain socket name is a constant, used only so that connserver knows where to listen inside the distro. evidence: `pkg/wslconn/wslconn.go:72`, `pkg/wslconn/wslconn.go:337`, `pkg/wslconn/wslconn.go:214`
- Close keeps the distro running (other apps may use it). It cancels the connserver ctx and clears the client reference. evidence: `pkg/wslconn/wslconn.go:166`, `pkg/wslconn/wslconn.go:169`
- Disconnect-detection bug: `waitForDisconnect` is started before `tryEnableWsh` sets `ConnController`, so it usually returns at once. `HasWaiter` is never set to true, so the wait in Close never waits. Real termination handling lives in the connserver `cmd.Wait` goroutine, which only clears the wsh state. evidence: `pkg/wslconn/wslconn.go:682`, `pkg/wslconn/wslconn.go:705`, `pkg/wslconn/wslconn.go:149`, `pkg/wslconn/wslconn.go:313`
- The version handshake is shared with SSH (`conncontroller.IsWshVersionUpToDate`): a 30s version read, install then restart, a 5s route-registration wait and a 300ms sleep. evidence: `pkg/wslconn/wslconn.go:289`, `pkg/wslconn/wslconn.go:295`, `pkg/wslconn/wslconn.go:342`
- Failures degrade to no-wsh, with a reason string persisted to connections.json. The connection still counts as connected. evidence: `pkg/wslconn/wslconn.go:587`, `pkg/wslconn/wslconn.go:650`

## Zenterm mapping
- The `zenterm-conn` WSL2 bridge is a `WslHost` actor that uses the same state enum and `watch` channel as SSH hosts. Liveness comes from the child process exit (tokio `Child::wait`) and is published reliably, with no racy waiter flag.
- Transport is the stdio of a `wsl.exe` child; there is no socket in the distro and no TCP. Files go through the `zenterm-fs` WSL provider with canonical containment. No remote helper is auto-installed without consent.
