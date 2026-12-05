# pkg/util/shellutil/shellintegration
- folder: `pkg/util/shellutil/shellintegration`

## What
The rc script templates that make WaveTerm panes report cwd and prompt state.
- zsh: `zsh_zshenv.sh`, `zsh_zprofile.sh`, `zsh_zshrc.sh` and `zsh_zlogin.sh`, a ZDOTDIR chain where only zshrc does real work.
- bash: `bash_bashrc.sh` (`--rcfile` with login emulation) and `bash_preexec.sh` (vendored bash-preexec 0.6.0).
- fish: `fish_wavefish.sh` (`-C source`).
- pwsh: `pwsh_wavepwsh.sh` (`-File`, OSC 7 only).
Every script prepends the wsh bin dir to PATH, redeems and then unsets `WAVETERM_SWAPTOKEN`, and chains to the user's own startup files. Emission map:

| shell | OSC 7 when | OSC 16162 |
|---|---|---|
| zsh | chpwd and first prompt | M first, D/A every prompt, C preexec, I zle |
| bash | every prompt | M first, D/A every prompt, C preexec |
| fish | PWD change and first prompt | M first, D/A every prompt, C preexec |
| pwsh | every prompt | M only (integration:false) |

## How
- zsh OSC 7 on chpwd. evidence: `pkg/util/shellutil/shellintegration/zsh_zshrc.sh:142`
- bash OSC 7 on every prompt (no chpwd in bash). evidence: `pkg/util/shellutil/shellintegration/bash_bashrc.sh:92`
- fish OSC 7 on PWD variable change. evidence: `pkg/util/shellutil/shellintegration/fish_wavefish.sh:60`
- pwsh OSC 7 from the wrapped prompt. evidence: `pkg/util/shellutil/shellintegration/pwsh_wavepwsh.sh:51`
- All integration is suppressed under tmux or screen. evidence: `pkg/util/shellutil/shellintegration/zsh_zshrc.sh:30`, `pkg/util/shellutil/shellintegration/bash_bashrc.sh:60`
- The frontend turns OSC 7 into `cmd:cwd` meta plus the `shell:hascurcwd=true` rtinfo. evidence: `frontend/app/view/term/osc-handlers.ts:268`, `frontend/app/view/term/osc-handlers.ts:271`

## Why
### Private OSC 16162 instead of only OSC 133
- driver: WaveTerm wanted richer, structured prompt data (shell metadata, the command text, input-empty state) in one JSON-bearing channel.
- alternatives: standard OSC 133 A/B/C/D (FinalTerm, used by iTerm2, VS Code and kitty). Worse for metadata, but interoperable.
- tradeoff: a proprietary format that other terminals ignore, and that tools such as starship cannot target.
- significance: zenterm should emit both, and key prompt jumping off OSC 133 so standard prompts also work.
- level: I (likely because the `M` and `C` payloads carry JSON fields such as shellversion, omz, comp and cmd64 `pkg/util/shellutil/shellintegration/zsh_zshrc.sh:89` that OSC 133 has no slot for)

### Disable integration inside tmux/screen
- driver: inside a multiplexer, sequences from inactive panes would reach the outer terminal and corrupt cwd and prompt state.
- alternatives: DCS passthrough wrapping for tmux. Worse because it needs `allow-passthrough` and still cannot tell panes apart.
- tradeoff: tmux users get no cwd tracking from integration.
- significance: this is exactly the case zenterm's OS foreground-process cwd fallback exists for.
- level: I (likely because of the uniform `_waveterm_si_blocked` guard on TMUX/STY/TERM in every script `pkg/util/shellutil/shellintegration/fish_wavefish.sh:17`)

## Zenterm mapping
- `zenterm-shell-integration` ships clean-room scripts with the same emission points plus OSC 133. The OSC 7 host is the real hostname, which `zenterm-cwd` validates against the pane connection. The command payload is opt-in.
- `zenterm-vt`'s sanitizer caps OSC 7 and OSC 16162 lengths and rejects control characters in paths. The first valid OSC 7 sets `shell:hascurcwd`, which stops the `proc_pidinfo` / `/proc` polling in `zenterm-pty`.
