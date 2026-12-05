# pkg/util/shellutil/shellintegration/zsh_zshrc.sh
- source_path: `pkg/util/shellutil/shellintegration/zsh_zshrc.sh`
- source_hash: `1c6ae1fd465011becba4b194f9b27397722426a9198a1b5d23eccb3a38b5b5e4`
- disposition: harden_port → term:zenterm-shell-integration
- depth: how

## What
The zsh integration core, loaded as `$ZDOTDIR/.zshrc` with ZDOTDIR pointing at the wave dir. Steps:
1. Prepend the wsh bin dir to PATH, redeem the swap token (`source <(wsh token "$WAVETERM_SWAPTOKEN" zsh)`), then unset the token.
2. Source the user's `~/.zshrc` unless the user changed ZDOTDIR, then re-ensure PATH.
3. Load wsh completions if compinit ran, and repoint HISTFILE away from the wave dir.
4. Install hooks that emit escape sequences (all BEL-terminated, all suppressed under tmux or screen):
   - OSC 7 `file://localhost<urlencoded PWD>` on the first prompt and on every `chpwd`.
   - OSC 16162 `M` (shell, version, uname, omz, completion mode) on the first prompt.
   - `D;{exitcode}` before every later prompt, `A` at each prompt start.
   - `C;{cmd64}` in preexec with the base64 command line (over 8 KiB is replaced by a placeholder).
   - `I;{inputempty}` from zle hooks when the edit buffer flips between empty and non-empty.
Risks: the full command text (possibly with secrets typed inline) is sent to the terminal and persisted. The OSC 7 host is always `localhost`, even on SSH.

## How
- OSC 7 emission points: the `chpwd` hook, plus once from the first `precmd`. Zsh needs no per-prompt OSC 7 because chpwd covers every directory change. evidence: `pkg/util/shellutil/shellintegration/zsh_zshrc.sh:142`, `pkg/util/shellutil/shellintegration/zsh_zshrc.sh:91`
- OSC 7 payload: `file://localhost` plus the PWD with `% space # ? & ; +` percent-encoded, or `omz_urlencode` when oh-my-zsh is present. evidence: `pkg/util/shellutil/shellintegration/zsh_zshrc.sh:75`, `pkg/util/shellutil/shellintegration/zsh_zshrc.sh:33`
- OSC 16162 prompt lifecycle: `$?` is captured first thing in precmd. `D` (exit code) is skipped before the first prompt, and `A` (prompt start) is emitted every time. evidence: `pkg/util/shellutil/shellintegration/zsh_zshrc.sh:79`, `pkg/util/shellutil/shellintegration/zsh_zshrc.sh:83`, `pkg/util/shellutil/shellintegration/zsh_zshrc.sh:93`
- OSC 16162 `M` handshake on the first prompt carries shell metadata and `integration:true`, which the frontend uses to trust the integration. evidence: `pkg/util/shellutil/shellintegration/zsh_zshrc.sh:89`
- Command start `C`: the command line is base64-encoded (newlines stripped) so arbitrary bytes cannot inject escape sequences. Over 8192 bytes it is replaced with a size note. evidence: `pkg/util/shellutil/shellintegration/zsh_zshrc.sh:101`, `pkg/util/shellutil/shellintegration/zsh_zshrc.sh:107`
- Multiplexer guard: every hook returns early when TMUX/STY is set or TERM is tmux* or screen*, because inner panes would emit for the wrong pane. evidence: `pkg/util/shellutil/shellintegration/zsh_zshrc.sh:29`
- Token hygiene: `WAVETERM_SWAPTOKEN` is unset right after redemption, so child processes do not inherit it. evidence: `pkg/util/shellutil/shellintegration/zsh_zshrc.sh:5`
- Edge-triggered input-empty reports through `add-zle-hook-widget` on line-init and pre-redraw, emitted only on change. evidence: `pkg/util/shellutil/shellintegration/zsh_zshrc.sh:123`, `pkg/util/shellutil/shellintegration/zsh_zshrc.sh:135`

## Zenterm mapping
- `zenterm-shell-integration` ships a clean-room zsh script with the same hook points (chpwd and first-precmd OSC 7, precmd D/A, preexec C), and adds standard OSC 133 A/B/C/D alongside OSC 16162 for compatibility.
- The OSC 7 host becomes the real `$HOST`. `zenterm-cwd` matches it against the pane's connection and ignores mismatches (a defence against spoofed cwd from remote output). The first valid OSC 7 sets `shell:hascurcwd=true` and stops the process-cwd fallback.
- Privacy: `C` carries the command only when the user opts into command history capture, and is otherwise sent without the payload. The `zenterm-vt` sanitizer caps OSC 16162 payload length and parses it as strict JSON.
