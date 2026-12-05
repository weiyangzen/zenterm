# pkg/shellexec/shellexec.go
- source_path: `pkg/shellexec/shellexec.go`
- source_hash: `824ae9c011ce2d007f7d2ebaaaa8e10dce3756c683bd52fb269088b8ca9f09e9`
- disposition: harden_port → term:zenterm-pty
- depth: why

## What
The process-spawning layer for terminal sessions. It turns `CommandOptsType` (interactive, login, cwd, shell path and options, swap token, force-JWT) into a running `ShellProc`, which wraps a `ConnInterface` plus a done channel and a once-guarded wait error. There are five spawn paths:
- `StartLocalShellProc`: creack/pty `StartWithSize` on a local exec.Cmd.
- `StartRemoteShellProc` and `StartRemoteShellProcNoWsh`: an x/crypto/ssh session with a requested PTY.
- `StartWslShellProc` and `StartWslShellProcNoWsh`: `wsl.exe -d <distro>` under a local PTY.
- `StartRemoteShellJob`: no PTY here. It builds cmd/args/env and asks `jobcontroller.StartJob` to spawn under a remote durable job manager.
Each path picks the shell (opts, then `conn:shellpath`, then the detected remote shell, then `/bin/bash`) and injects integration per shell type: bash `--rcfile`, zsh `ZDOTDIR`, fish `-C source`, pwsh `-NoExit -File`. It exports the packed swap token as `WAVETERM_SWAPTOKEN` and optionally the JWT.
Also: Snap XDG env repair from PAM files, cwd validation with a home fallback, and `RunSimpleCmdInPty` for one-shot commands.
Risks: the swap token, and in the WSL path the whole combined command including the token, are logged in plain text. Remote commands are assembled as unquoted strings (two TODOs mention this).

## How
- Close is idempotent and asynchronous: `KillGraceful(400ms)` first, then a goroutine waits and records the wait error exactly once through `sync.Once` + `close(DoneCh)`. The pty fd is closed after wait, except on Windows, where a double close crashes ConPTY. evidence: `pkg/shellexec/shellexec.go:57`, `pkg/shellexec/shellexec.go:75`
- Term size is validated everywhere: 0 rows or cols defaults to 24x80, and negative values are rejected before the PTY is allocated. evidence: `pkg/shellexec/shellexec.go:679`
- Local cwd fallback: if the requested cwd does not exist, the shell starts in `$HOME` instead of failing. evidence: `pkg/shellexec/shellexec.go:668`
- Integration injection without touching user dotfiles: bash gets `--rcfile` pointing at the wave bashrc (comment: login/interactive flags cannot be combined with rcfile), zsh gets `ZDOTDIR` set to the wave zsh dir, fish gets `-C "source wave.fish"`, and pwsh gets `-ExecutionPolicy Bypass -NoExit -File`. evidence: `pkg/shellexec/shellexec.go:599`, `pkg/shellexec/shellexec.go:623`
- Remote no-PTY plumbing: the SSH session's stdin/stdout/stderr are bound to two `os.Pipe` pairs wrapped as a `PipePty`, so remote sessions look like local PTYs to the controller. evidence: `pkg/shellexec/shellexec.go:120`, `pkg/shellexec/shellexec.go:420`
- The token is registered just before spawn: `AddTokenSwapEntry` runs right before the PTY or session starts, so the token is redeemable by the time the rc file calls `wsh token`. evidence: `pkg/shellexec/shellexec.go:686`, `pkg/shellexec/shellexec.go:461`
- Durable job env: the job path passes an explicit env map (TERM, ZDOTDIR, swap token, optional JWT) instead of a string prefix, because the remote job manager execs directly without `sh -c`. evidence: `pkg/shellexec/shellexec.go:543`
- Secret leak (anti-pattern): the token is logged at Info (`swaptoken: %s`), the packed token at Debug, and the WSL path logs the full combined command, which contains the token. evidence: `pkg/shellexec/shellexec.go:376`, `pkg/shellexec/shellexec.go:276`

## Why
### Inject shell integration via rcfile/ZDOTDIR redirection, not dotfile edits
- driver: integration (OSC 7, OSC 16162, PATH with wsh) must load in every pane without changing the user's `~/.bashrc` or `~/.zshrc`, and it must chain to them.
- alternatives: append a source line to user dotfiles (the iTerm2 and VS Code opt-in style). Worse because it is invasive, persists after uninstall, and breaks with managed dotfiles.
- tradeoff: each shell needs its own mechanism (bash cannot combine `-l` with `--rcfile`, so the wave bashrc sources the profile files itself). ZDOTDIR redirection needs the chain-back shims in the four zsh files.
- significance: the terminal owns only a private integration dir and the user's dotfiles stay authoritative. If you break the chain-back, user config silently stops loading.
- level: V (`pkg/shellexec/shellexec.go:600` comment "cant set -l or -i with --rcfile")

### Pass an opaque swap token through env instead of the payload
- driver: the env map and init script may hold secrets and be large, and the remote command line is visible to other users through `ps` and in auth logs.
- alternatives: inline `export K=V` statements in the start command. Worse because of quoting across four shells and exposure on argv.
- tradeoff: the token is itself a bearer credential, valid for 5 minutes and single-use, and upstream undermines this by logging it.
- significance: only references cross trust boundaries and payloads move over authenticated channels. Logging the reference brings back the risk the design was meant to remove.
- level: I (likely because only the packed token is exported at `pkg/shellexec/shellexec.go:638` while env/script stay server-side in the token map)

### Same ShellProc abstraction for local PTY, SSH session and WSL
- driver: the controller code (read, input and wait loops) should not branch on transport.
- alternatives: separate controllers per transport. Worse because the lifecycle logic would be duplicated three times.
- tradeoff: lowest-common-denominator semantics: SSH sessions cannot be killed gracefully (they just close), and WSL resize does nothing.
- significance: the transport-neutral PTY trait is what lets durable jobs, SSH and local panes share one terminal view.
- level: I (likely because every Start* returns the same `ShellProc{Cmd: ConnInterface}` shape, e.g. `pkg/shellexec/shellexec.go:692`)

## Zenterm mapping
- `zenterm-pty` provides `PtySpawner` with `Local` (audited `openpty` + `posix_spawn`/`fork` shim, `// SAFETY:` on every unsafe block), `Ssh` (russh channel `request_pty` over `zenterm-conn`) and `Wsl` backends behind a single `PtyHandle` trait. Close is idempotent through a `OnceCell` exit status.
- `zenterm-shell-integration` owns the rcfile/ZDOTDIR/`-C`/`-File` injection table and the private integration dir (0700). The cwd fallback moves to `zenterm-cwd` (hot CWD, else workspace root, else `~`).
- Hardening: the swap token becomes a `SecretString` that is never logged. No JWT goes into the env. Remote command strings are built from argv with per-shell hard quoting (see `shellquote.go` note) and never assembled ad hoc.
