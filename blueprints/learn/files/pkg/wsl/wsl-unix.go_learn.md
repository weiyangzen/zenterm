# pkg/wsl/wsl-unix.go
- source_path: `pkg/wsl/wsl-unix.go`
- source_hash: `fdcbe475e7c38d28901531abb16a2f3793beac56233219626d303117055bd72c`
- disposition: harden_port → plt:zenterm-conn
- depth: how

## What
Non-Windows stubs for the WSL API, so cross-platform code compiles: `WslName`, an empty `Distro`, and `WslCmd` (which embeds `exec.Cmd`). `RegisteredDistros`, `DefaultDistro`, `GetDistro` and `GetDistroCmd` return "not implemented" errors. `Distro.WslCommand` returns nil. The process and exit accessors return nil or -1. It has no runtime behavior beyond failing.

## How
- The build tag `!windows` pairs it with wsl-win.go, and both expose the same identifiers. evidence: `pkg/wsl/wsl-unix.go:1`
- Lookups fail with explicit errors rather than empty results, so wslconn connect reports a clear error. evidence: `pkg/wsl/wsl-unix.go:20`, `pkg/wsl/wsl-unix.go:77`
- `WslCommand` returns nil, and callers must nil-check it (genconn does). evidence: `pkg/wsl/wsl-unix.go:34`, `pkg/genconn/wsl-impl.go:49`
- `WslCmd` embeds `exec.Cmd`, so the Set*/pipe methods type-check against the Windows API without a real process. evidence: `pkg/wsl/wsl-unix.go:41`

## Zenterm mapping
- Zenterm uses `#[cfg(windows)]` modules in the `zenterm-conn` WSL bridge, so non-Windows builds do not compile WSL code at all and there are no runtime stubs. The UI hides WSL hosts off Windows.
