# pkg/util/shellutil/shellintegration/bash_bashrc.sh
- source_path: `pkg/util/shellutil/shellintegration/bash_bashrc.sh`
- source_hash: `1782d88a53001b71f81971f962dfa47c0b54ecd3006530cb216aed40927bd8de`
- disposition: harden_port → term:zenterm-shell-integration
- depth: how

## What
The bash integration, loaded through `bash --rcfile <wave>/.bashrc`. Because `--rcfile` cannot be combined with `-l`, it reproduces login semantics itself: source `/etc/profile`, add the wsh bin dir to PATH, redeem the swap token with `eval`, unset it, then source the first of `~/.bash_profile`, `~/.bash_login` or `~/.profile`, re-ensure PATH, and add wsh completions.
It bails out (emitting OSC 16162 `M;{"integration":false}`) when `extdebug` is on or bash-preexec cannot load. Otherwise it sources the vendored `bash_preexec.sh` and registers precmd and preexec functions:
- On the first prompt: `M` with shell, version and uname.
- On later prompts: `D;{exitcode}`.
- On every prompt: OSC 7 and then `A`.
- In preexec: `C;{cmd64}`.
Risks: the same command-text exposure as zsh. `~/.bashrc` is sourced only if the user's profile sources it, which matches login-shell semantics.

## How
- OSC 7 emission point: every prompt from precmd, because bash has no chpwd hook (the comment says so). evidence: `pkg/util/shellutil/shellintegration/bash_bashrc.sh:92`, `pkg/util/shellutil/shellintegration/bash_bashrc.sh:93`
- OSC 7 payload: `file://localhost` plus the PWD percent-encoded for `% space # ? & ; +`. evidence: `pkg/util/shellutil/shellintegration/bash_bashrc.sh:63`, `pkg/util/shellutil/shellintegration/bash_bashrc.sh:78`
- OSC 16162 order inside precmd: `M` on the first prompt or `D` with the captured `$?` afterwards, then OSC 7, then `A`. evidence: `pkg/util/shellutil/shellintegration/bash_bashrc.sh:82`, `pkg/util/shellutil/shellintegration/bash_bashrc.sh:88`, `pkg/util/shellutil/shellintegration/bash_bashrc.sh:94`
- Explicit "integration off" signals: extdebug and a missing preexec each emit `M;{"integration":false}` and return. The frontend then knows prompt marks are unavailable. evidence: `pkg/util/shellutil/shellintegration/bash_bashrc.sh:34`, `pkg/util/shellutil/shellintegration/bash_bashrc.sh:50`
- Login emulation order: `/etc/profile`, then PATH, then token, then the first user profile found, then PATH again (profiles often clobber PATH). evidence: `pkg/util/shellutil/shellintegration/bash_bashrc.sh:3`, `pkg/util/shellutil/shellintegration/bash_bashrc.sh:17`, `pkg/util/shellutil/shellintegration/bash_bashrc.sh:25`
- Command start `C`: base64 with an 8 KiB cap, as in zsh. evidence: `pkg/util/shellutil/shellintegration/bash_bashrc.sh:103`, `pkg/util/shellutil/shellintegration/bash_bashrc.sh:109`
- Multiplexer guard on every hook. evidence: `pkg/util/shellutil/shellintegration/bash_bashrc.sh:59`

## Zenterm mapping
- `zenterm-shell-integration` keeps per-prompt OSC 7 for bash (cheap and correct) and the explicit `integration:false` signal. That signal feeds `zenterm-cwd`, which turns on the `proc_pidinfo` / `/proc/<fg_pid>/cwd` fallback for that pane.
- Prefer bash 5.1+ `PROMPT_COMMAND` arrays and `PS0` for preexec when available, and fall back to the vendored preexec only on older bash. The OSC 7 host is the real hostname, validated by `zenterm-cwd`.
