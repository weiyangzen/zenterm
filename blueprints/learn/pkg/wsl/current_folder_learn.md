# pkg/wsl
- folder: `pkg/wsl`
- depth: why

## What
A platform shim over Windows Subsystem for Linux.
- `wsl-win.go` (build tag `windows`) wraps `github.com/ubuntu/gowsl`: distro enumeration and lookup, plus `WslCmd`, which offers start, pipes, a shared Wait, exit status and process access.
- `wsl-unix.go` (`!windows`) provides stubs with identical identifiers that return errors or nil.

Consumers: genconn's WSL backend, wslconn, and shellexec (WSL shells).

## How
- Two files share the same exported API, selected by build tags. evidence: `pkg/wsl/wsl-win.go:1`, `pkg/wsl/wsl-unix.go:1`
- On Windows the gowsl functions are re-exported directly. evidence: `pkg/wsl/wsl-win.go:18`
- On Unix the stubs fail explicitly, and `WslCommand` returns nil, which callers check. evidence: `pkg/wsl/wsl-unix.go:20`, `pkg/wsl/wsl-unix.go:34`

## Why
### Isolate the gowsl dependency behind a local package with stubs
- driver: gowsl is Windows-only, but WSL connection code (wslconn, genconn) is compiled on every OS.
- alternatives: build-tag every consumer. Worse because it would scatter tags across three packages.
- tradeoff: the stubs fail at runtime, not at compile time, so callers need nil and error checks.
- significance: confine OS-specific dependencies to one leaf so the rest of the tree stays portable. Zenterm uses `cfg(windows)` modules but removes WSL code entirely on other OSes.
- level: I (likely because the Unix file comment says to "just use the regular cmd since it's similar enough", `pkg/wsl/wsl-unix.go:38`, i.e. the stubs exist only for type compatibility)

### A wrapper type for the command instead of the raw gowsl Cmd
- driver: several goroutines wait for the same process (the controller waiter and the I/O handler), and the raw Wait is single-use.
- alternatives: use `gowsl.Cmd` directly. Worse because a double Wait errors.
- tradeoff: a custom WaitGroup and Once dance, with an unused nil lock field.
- significance: process exit is broadcast state. Zenterm uses a `watch` channel or a `OnceCell` for the exit status.
- level: I (likely because `Wait` deliberately shares one result across callers, `pkg/wsl/wsl-win.go:68`)

## Zenterm mapping
- The `zenterm-conn` WSL2 bridge (`cfg(windows)`) lists distros and spawns `wsl.exe` children via tokio, with the exit status broadcast through a `watch` channel. It is `#![forbid(unsafe_code)]`, and any Win32 FFI is confined to `zenterm-pty`.
