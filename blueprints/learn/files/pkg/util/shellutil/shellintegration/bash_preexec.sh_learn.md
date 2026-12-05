# pkg/util/shellutil/shellintegration/bash_preexec.sh
- source_path: `pkg/util/shellutil/shellintegration/bash_preexec.sh`
- source_hash: `956bae889b2babbaa79cd0145fa4ebbb92be7535ef37f661eec2dbd40fde3449`
- disposition: harden_port → term:zenterm-shell-integration
- depth: how

## What
A vendored copy of rcaloras/bash-preexec v0.6.0 (MIT, license header kept). It gives bash zsh-like `precmd_functions` and `preexec_functions` arrays. It installs a DEBUG trap that runs preexec hooks once per interactive command line, and puts `__bp_precmd_invoke_cmd` at the front of `PROMPT_COMMAND` to run precmd hooks before each prompt.
It saves any existing DEBUG trap as a preexec function, adjusts HISTCONTROL so the history-based command lookup works, and guards against double import. WaveTerm's bashrc uses it to emit OSC 16162 `C` before commands and `D`/`A`/OSC 7 at prompts. It requires bash ≥ 3.1.
Risks: the DEBUG trap adds a small cost to every simple command and conflicts with `extdebug` (the bashrc checks for that). It rewrites the user's PROMPT_COMMAND.

## How
- Version gate: it refuses to load on bash < 3.1. evidence: `pkg/util/shellutil/shellintegration/bash_preexec.sh:72`
- Import guard: the `bash_preexec_imported` / `__bp_imported` flags prevent a double install. The wave bashrc checks the same flag to decide whether integration is on. evidence: `pkg/util/shellutil/shellintegration/bash_preexec.sh:77`, `pkg/util/shellutil/shellintegration/bash_preexec.sh:80`
- Install via a self-removing PROMPT_COMMAND string, deferred to the first prompt so it runs after the user's rc has finished editing traps and PROMPT_COMMAND. evidence: `pkg/util/shellutil/shellintegration/bash_preexec.sh:100`
- The DEBUG trap calls `__bp_preexec_invoke_exec`, and any prior DEBUG trap is preserved as a preexec function. evidence: `pkg/util/shellutil/shellintegration/bash_preexec.sh:321`, `pkg/util/shellutil/shellintegration/bash_preexec.sh:324`
- PROMPT_COMMAND rewrite: the precmd invoker goes first and the existing commands follow. On bash ≥ 5.1 it uses array append for the interactive-mode marker. evidence: `pkg/util/shellutil/shellintegration/bash_preexec.sh:362`, `pkg/util/shellutil/shellintegration/bash_preexec.sh:364`
- HISTCONTROL sanitising: `ignorespace` and `ignoreboth` are removed so that `history 1` reliably returns the current command. evidence: `pkg/util/shellutil/shellintegration/bash_preexec.sh:114`

## Zenterm mapping
- Zenterm does not copy this file into its rc set (clean-room plus license hygiene). `zenterm-shell-integration` uses bash ≥ 4.4 `PS0` for command-start and `PROMPT_COMMAND` for prompt marks. Old bash degrades to prompt-only integration with an explicit `integration:partial` flag, and the process-cwd fallback covers cwd.
