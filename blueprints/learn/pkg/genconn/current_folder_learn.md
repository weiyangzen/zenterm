# pkg/genconn
- folder: `pkg/genconn`
- depth: why

## What
A transport-neutral layer for non-interactive commands.
- `genconn.go` defines the `ShellClient` and `ShellProcessController` interfaces, `CommandSpec`, `BuildShellCommand` (hard-quoted `sh -c`), `RunSimpleCommand`, `ProcessContextWait`, and a ctx key carrying the originating blockId.
- `ssh-impl.go` implements this over x/crypto ssh sessions.
- `wsl-impl.go` implements it over `pkg/wsl` commands.

Consumers: remote/connutil, conncontroller, wslconn, and userinput (for the ctx blockId).

## How
- The interfaces live in `genconn.go`, and both implementations assert compliance at compile time. evidence: `pkg/genconn/genconn.go:51`, `pkg/genconn/ssh-impl.go:15`, `pkg/genconn/wsl-impl.go:15`
- Command quoting happens in one place for both transports. evidence: `pkg/genconn/genconn.go:137`
- The package depends only downward: on `pkg/wsl`, x/crypto ssh, shellutil and syncbuf. evidence: `pkg/genconn/wsl-impl.go:12`, `pkg/genconn/genconn.go:15`
- userinput imports genconn for the ctx key, which keeps prompt routing independent of the transport. evidence: `pkg/userinput/userinput.go:86`

## Why
### One exec abstraction for SSH and WSL
- driver: platform detection and wsh install run the same steps on both transports.
- alternatives: separate per-transport helpers. These still partly exist (wslconn duplicates `GetClientPlatform`), which shows the cost of not sharing.
- tradeoff: the lowest common denominator: no signals, and Kill means closing the session or killing the process.
- significance: transport-neutral exec lets higher layers ignore whether a host is SSH or WSL. Zenterm's `RemoteExec` trait covers both.
- level: V (`pkg/genconn/genconn.go:4` "generic connection code (WSL + SSH)")

### Put the blockId ctx key in genconn, not in userinput or conncontroller
- driver: userinput must find the requesting window, but the connection layers create the ctx. A low-level shared package avoids cycles.
- alternatives: put the key in userinput. Worse because remote and wslconn would import userinput just for a ctx key, though they already do for prompts.
- tradeoff: genconn mixes an exec abstraction with a UI routing concern.
- significance: cross-cutting ctx keys should live at the lowest common dependency.
- level: I (likely because `userinput.determineScopes` reads `genconn.GetConnData`, `pkg/userinput/userinput.go:86`)

## Zenterm mapping
- `zenterm-conn::exec::RemoteExec`: a russh exec channel or a WSL `wsl.exe` tokio child, argv-based with centralized quoting, cancelled on drop. The pane origin is passed as an explicit typed field, not as a ctx value.
