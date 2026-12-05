# frontend/app/view/term/shellblocking.ts
- source_path: `frontend/app/view/term/shellblocking.ts`
- source_hash: `df49fcc897f53acc6a783cd28221b5031191fbd0c12be374746bac64dedd0714`
- disposition: port_p0 → term:zenterm-vt+zenterm-term-view
- depth: how

## What
Pure heuristic `getBlockingCommand(lastCommand, inAltBuffer)`: returns the program name if the last command (from OSC 16162 C) is an interactive program that owns the terminal, else null. Used by the term model to explain why AI command injection is disabled. Lists: always-block TUIs/pagers/multiplexers/DB shells, bare REPLs (block only without args), shells (block only if interactive), and wrappers to skip (sudo, env, nohup, ...).

## How
- Alternate screen overrides everything: if the terminal is in the alt buffer the first word is returned — evidence: `frontend/app/view/term/shellblocking.ts:89`
- Wrapper stripping: leading wrappers like `sudo`/`env`/`time` are dropped and the program basename is used — evidence: `frontend/app/view/term/shellblocking.ts:81`
- Container attach/exec with a TTY flag (docker, podman, kubectl, lxc) counts as blocking — evidence: `frontend/app/view/term/shellblocking.ts:56`
- ssh/mosh/telnet block when a TTY is forced or no remote command is given — evidence: `frontend/app/view/term/shellblocking.ts:69`
- Shells block only when interactive (`-i`, `-l`, `--login`, `-s`, or no args); scripts and `-c` do not — evidence: `frontend/app/view/term/shellblocking.ts:38`
- REPLs block only when invoked bare — evidence: `frontend/app/view/term/shellblocking.ts:111`

## Zenterm mapping
- Ported to `zenterm-shell-integration` as a pure function feeding the pane's agent/busy badge and the guard for any automated command injection (e.g. from `zt`); the alt-screen signal comes from `zenterm-vt` directly.
