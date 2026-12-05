# pkg/util/shellutil/shellutil.go
- source_path: `pkg/util/shellutil/shellutil.go`
- source_hash: `8c79a075799f413fff3134b78e8312804a9b920e722b8a227f7447a3aaead98e`
- disposition: harden_port → term:zenterm-shell-integration
- depth: why

## What
The shell knowledge base for WaveTerm. It covers:
- Embedding all integration scripts with `go:embed` (zsh zshenv/zprofile/zshrc/zlogin, bash bashrc plus the vendored bash-preexec, fish, pwsh).
- Writing them into `<waveHome>/shell/{zsh,bash,fish,pwsh}` (`InitRcFiles`), with the `WSHBINDIR` and `PATHSEP` template params hard-quoted per shell.
- Copying the versioned `wsh` binary into `<waveData>/bin` (`InitCustomShellStartupFiles`, once).
- Detecting the local shell: Windows pwsh/powershell; macOS `dscl . -read /Users/<u> UserShell`, then `$SHELL`, then `/bin/bash`; Git Bash discovery on Windows.
- Classifying shell type from the path basename and probing versions with a 2 s timeout.
- Env helpers (`WaveshellLocalEnvVars`, `UpdateCmdEnv` with replace/delete semantics).
- Merging zsh history back into `~/.zsh_history` on macOS.
- `GetTerminalResetSeq`, the escape sequence that restores the terminal after a shell dies, and `FormatOSC`.
Risks: rc dirs are 0755, so integration scripts are world-readable. Shell type detection uses substring matching (any basename containing "bash").

## How
- Integration dirs are fixed, space-free relative paths (`shell/zsh` etc.), because they are spliced into remote command strings unquoted. evidence: `pkg/util/shellutil/shellutil.go:78`
- Template params are hard-quoted per target language (POSIX vs PowerShell) before being substituted into rc templates. evidence: `pkg/util/shellutil/shellutil.go:386`
- Idempotent init: `sync.Once` around startup-file generation, called at boot and again before each local shell spawn. evidence: `pkg/util/shellutil/shellutil.go:269`, `pkg/util/shellutil/shellutil.go:273`
- The wsh binary is installed by atomic rename-copy, so a running shell never executes a half-written binary. evidence: `pkg/util/shellutil/shellutil.go:456`
- Authoritative macOS login shell from Directory Services (`dscl`) rather than `$SHELL`, which may be inherited from a launcher. 2 s timeout, falling back to `/bin/bash`. evidence: `pkg/util/shellutil/shellutil.go:119`
- `UpdateCmdEnv` replaces existing keys in place, removes keys set to the empty string, and appends new ones. evidence: `pkg/util/shellutil/shellutil.go:234`
- Terminal reset covers SGR reset, cursor show, wrap on, mouse modes 9/1000/1002/1003/1006/1007 off, focus events off, bracketed paste off, sync output off, plus a private OSC 16162 `R` to leave alt-screen state. evidence: `pkg/util/shellutil/shellutil.go:625`
- OSC formatting uses BEL as terminator (`ESC ] n ; parts BEL`), the same framing the rc scripts use. evidence: `pkg/util/shellutil/shellutil.go:646`

## Why
### Ship integration as generated rc files in a private dir, chained to user dotfiles
- driver: OSC 7, OSC 16162 and the PATH addition must be present in every pane on local and remote hosts, without editing user-owned files and with versioned updates.
- alternatives: ask users to add a source line (opt-in). Worse because most users never do, so cwd tracking and prompt marks are missing by default.
- tradeoff: four shells need four different chaining tricks (ZDOTDIR shims, `--rcfile` that re-sources profiles, fish `-C`, pwsh `-File`). Files are rewritten on every start.
- significance: the terminal owns `~/.waveterm/shell/*` and the user's dotfiles stay untouched and still load. That is why zenterm can ship hot-CWD on by default.
- level: I (likely because `InitRcFiles` writes only under waveHome `pkg/util/shellutil/shellutil.go:357` and every script sources the user's originals)

### Reset terminal modes in-band after a shell dies
- driver: a TUI killed mid-session (vim, htop, an ssh drop) leaves mouse reporting, bracketed paste or alt screen enabled, and the next shell prompt in the same pane is then unusable.
- alternatives: reset the emulator state directly in the frontend. Worse because the scrollback file would replay the broken modes on reload. An in-band sequence makes replay correct too.
- tradeoff: a fixed list that has to grow with new modes, such as kitty keyboard flags (not included).
- significance: the restart path must restore a sane terminal state in the persisted stream itself. If you drop it, a reloaded scrollback captures mice and breaks paste.
- level: V (`pkg/util/shellutil/shellutil.go:626` per-line comments name each mode being disabled)

### Classify shells by basename substring
- driver: shells live at many paths (`/opt/homebrew/bin/zsh`, `bash.exe`, `pwsh-preview`), and remote detection only returns a path.
- alternatives: run the shell and query `$0` or version. Worse because it costs latency on every spawn and fails on remote hosts without wsh.
- tradeoff: false positives (a `rbash` wrapper counts as bash, though that is acceptable), and unknown shells get no integration at all.
- significance: the integration choice must be cheap and offline. Unknown shells fall back to plain `-l -i` without OSC, which is why the cwd fallback matters.
- level: I (likely because `GetShellTypeFromShellPath` uses `strings.Contains` on `filepath.Base` `pkg/util/shellutil/shellutil.go:465`)

## Zenterm mapping
- `zenterm-shell-integration` embeds clean-room rc scripts (`include_str!`), writes them atomically into a 0700 dir (`~/.zenterm/shell/<shell>/`, files 0600 or 0644 as needed) and chains to user dotfiles the same way. Template params use the same per-shell hard quoting.
- The reset sequence moves to `zenterm-vt` as a native "reset modes" action applied both to the live grid and to the stored stream, extended with kitty keyboard pop and OSC 133 state.
- Shell detection reuses the dscl → `$SHELL` → `/bin/zsh` chain on macOS (zsh as the modern default). Unknown shells get an explicit "no integration" pane state so `zenterm-cwd` turns on the OS process-cwd fallback.
