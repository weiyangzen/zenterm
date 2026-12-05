# pkg/wsl/wsl-win.go
- source_path: `pkg/wsl/wsl-win.go`
- source_hash: `f1bab91b03a12ea8a958f5c135284babbaa318dc30f652a40d4624fef09c01c0`
- disposition: harden_port → plt:zenterm-conn
- depth: how

## What
A Windows wrapper over `github.com/ubuntu/gowsl`. It re-exports `RegisteredDistros` and `DefaultDistro`, wraps `gowsl.Distro` as `Distro`, and wraps `gowsl.Cmd` as `WslCmd`. The wrapper adds pass-through Start, Run, Output and pipe calls, plus a shared Wait, ExitCode, GetProcess and Set* stdio. `GetDistro` and `GetDistroCmd` find a distro by name. This is the process layer under genconn's WSL backend and under wslconn's connserver.

## How
- Thin aliasing: the distro enumeration functions are the gowsl functions themselves. evidence: `pkg/wsl/wsl-win.go:18`
- Fail-fast on a nil context: `WslCommand` panics. Note that the struct's `lock` field is left nil and never used. evidence: `pkg/wsl/wsl-win.go:38`, `pkg/wsl/wsl-win.go:43`
- Shared Wait: a WaitGroup plus `sync.Once` let several goroutines wait for the same exit. On the error "not started", the Once is reset so Wait can be retried after Start. evidence: `pkg/wsl/wsl-win.go:68`, `pkg/wsl/wsl-win.go:75`
- Lookup is a linear scan of registered distros by exact name, with a not-found error. evidence: `pkg/wsl/wsl-win.go:128`, `pkg/wsl/wsl-win.go:134`

## Zenterm mapping
- The `zenterm-conn` WSL bridge (`cfg(windows)`) lists distros via `wsl.exe -l -q` (UTF-16 decoded) or the WSL API, and spawns tokio children whose exit status is shared through a `watch` or `OnceCell`. It isolates the unsafe-free process layer; any Win32 FFI needed lives only in `zenterm-pty`.
