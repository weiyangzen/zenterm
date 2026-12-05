# pkg/genconn/genconn.go
- source_path: `pkg/genconn/genconn.go`
- source_hash: `c03c427068c193cb2756d99b70a78744e0f773a3127bd81dada0675a346a5c18`
- disposition: harden_port → plt:zenterm-conn
- depth: how

## What
A transport-neutral layer for running non-interactive commands (used for platform detection and wsh install) over SSH or WSL.
- `ShellClient` creates a `ShellProcessController`, which offers Start, Wait, Kill and the optional stdin/stdout/stderr pipes.
- `CommandSpec{Cmd, Env, Cwd}` describes the command; `BuildShellCommand` turns it into a hard-quoted `sh -c` string.
- `RunSimpleCommand` captures stdout and stderr; `ProcessContextWait` kills the process on ctx cancel; there are sync-buffer helpers.
- It also carries a context key holding the originating blockId, which `userinput` uses to route prompts to the right window.

## How
- Context-carried origin: `ContextWithConnData` attaches the blockId only when it is non-empty, and `GetConnData` returns nil on a missing key or nil ctx. evidence: `pkg/genconn/genconn.go:27`, `pkg/genconn/genconn.go:34`
- Quoting: env names must match `^[A-Za-z_][A-Za-z0-9_]*$` and values are hard-quoted; the cwd is hard-quoted into `cd … &&`; the whole string is hard-quoted again for `sh -c`. The `Cmd` text itself is trusted as written. evidence: `pkg/genconn/genconn.go:141`, `pkg/genconn/genconn.go:150`, `pkg/genconn/genconn.go:154`
- Cancellation: Wait runs in a goroutine. Ctx done calls `Kill()` and returns `ctx.Err()`, so a stuck remote command cannot hang the caller. evidence: `pkg/genconn/genconn.go:106`
- Capture: the pipes are requested before Start, two copier goroutines fill sync buffers, and a WaitGroup joins them after the process exits so no output is lost. evidence: `pkg/genconn/genconn.go:72`, `pkg/genconn/genconn.go:87`, `pkg/genconn/genconn.go:101`
- Perf nit: the env-name regex is compiled on every call. evidence: `pkg/genconn/genconn.go:158`

## Zenterm mapping
- `zenterm-conn` defines a `RemoteExec` trait (russh exec channel, WSL `wsl.exe` child) taking an argv-based `CommandSpec`. Quoting is centralized in the shell-quote module, and env names are validated with a `static` compiled pattern.
- Cancellation drops the channel or kills the child via a tokio `select!`. The pane origin is passed explicitly in the request, not as an untyped ctx value.
