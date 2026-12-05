# pkg/genconn/wsl-impl.go
- source_path: `pkg/genconn/wsl-impl.go`
- source_hash: `b447a9b4325381fce9817f7d2f7052c1a94982d829ae349e59875c2cb9e55d4c`
- disposition: harden_port → plt:zenterm-conn
- depth: how

## What
The WSL implementation of `genconn.ShellClient`. `WSLShellClient` wraps a `*wsl.Distro`. `MakeWSLProcessController` builds the hard-quoted `sh -c` string and creates a `wsl.WslCmd` (gowsl on Windows; nil on other OSes). The controller mirrors the SSH one: start once, pipes only before Start, Wait once, Kill. Used by wslconn platform detection.

## How
- The command is built at construction time with `context.Background()`, so cancellation depends on an explicit `Kill` (ProcessContextWait does this) and not on ctx. evidence: `pkg/genconn/wsl-impl.go:43`, `pkg/genconn/wsl-impl.go:48`
- A nil command is checked: on non-Windows the stub returns nil and the constructor turns that into an error instead of a nil dereference. evidence: `pkg/genconn/wsl-impl.go:49`
- Start-once and pipe-before-start guards under a mutex, the same as the SSH controller. evidence: `pkg/genconn/wsl-impl.go:66`, `pkg/genconn/wsl-impl.go:103`
- Kill sends a hard process kill to the `wsl.exe` child if it has started, and does nothing otherwise. Wait is cached with `sync.Once`. evidence: `pkg/genconn/wsl-impl.go:92`, `pkg/genconn/wsl-impl.go:79`

## Zenterm mapping
- The `zenterm-conn` WSL2 bridge backend spawns `wsl.exe -d <distro> -- sh -c <quoted>` via tokio `Command` with `kill_on_drop(true)`, so ctx and drop cancel it. It is compiled only for Windows targets (`cfg(windows)`), and other platforms get no stub.
