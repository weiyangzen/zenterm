# frontend/app/view/term/osc-handlers.ts
- source_path: `frontend/app/view/term/osc-handlers.ts`
- source_hash: `d9307231237cce4df6a0aace778e35e8a1a3ecfb42170f8a126682cbacd72019`
- disposition: port_p0 → term:zenterm-vt+zenterm-term-view
- depth: why

## What
Handlers that `TermWrap` registers on the xterm.js parser for three OSC numbers: OSC 7 (cwd report), OSC 52 (clipboard write), and OSC 16162 (Wave's own shell-integration channel with commands A prompt-start, C command-start with base64 command, M shell metadata, D exit code, I input-empty, R reset alternate screen). Effects: set block meta `cmd:cwd` and runtime info (`shell:hascurcwd`, `shell:state`, `shell:lastcmd`, `shell:lastcmdexitcode`, `shell:type`, `shell:integration`, ...) through wavesrv RPC; write the system clipboard; register prompt markers; update TermWrap atoms (integration status, last command, Claude Code detection); record telemetry for recognised commands. OSC 8 and OSC 133 are not handled here (OSC 8 goes to xterm.js's built-in link handler; OSC 133 is ignored, Wave uses 16162 instead).

## How
- Ownership semantics: every handler returns true even for invalid input so no later handler sees the sequence — evidence: `frontend/app/view/term/osc-handlers.ts:139`
- Replay guard: all handlers are no-ops until the terminal has finished loading cached output, so replayed history does not re-trigger clipboard writes or cwd updates — evidence: `frontend/app/view/term/osc-handlers.ts:142`
- OSC 52 limits: raw length cap 128 KiB, decoded cap 75 KiB checked twice (base64 estimate, then actual UTF-8 bytes), selector length cap 10, and the `?` read query is refused — evidence: `frontend/app/view/term/osc-handlers.ts:172`
- OSC 52 focus policy is configurable (`term:osc52`, default `always`; `focus` requires both window and block focus) — evidence: `frontend/app/view/term/osc-handlers.ts:145`
- OSC 7: length cap 1024, must parse as a `file:` URL, path is percent-decoded and normalized (double slash, Windows drive, UNC); the URL host is ignored. It then sets `cmd:cwd` and `shell:hascurcwd = true` — evidence: `frontend/app/view/term/osc-handlers.ts:237`
- RPC side effects are deferred with a zero-delay timer so the parser callback never awaits I/O — evidence: `frontend/app/view/term/osc-handlers.ts:264`
- OSC 16162 C: state becomes `running-command`; commands over 8 KiB are replaced by a placeholder, otherwise decoded and checked for Claude Code; exit code reset — evidence: `frontend/app/view/term/osc-handlers.ts:113`
- OSC 16162 A registers an xterm marker at the prompt line (auto-removed on dispose) used later for "last command output" extraction; R forces exit from the alternate screen — evidence: `frontend/app/view/term/osc-handlers.ts:312`

## Why
### Custom OSC 16162 instead of standard OSC 133 (FinalTerm) marks
- driver: Wave needs more than prompt/command boundaries: shell type/version, integration flag, the command text itself, input-empty state, and an alt-screen reset.
- alternatives: OSC 133 A/B/C/D plus OSC 633-style extensions — worse for Wave because metadata and command text would need extra ad hoc sequences and parsers.
- tradeoff: only Wave's own rc scripts emit it; third-party prompts that emit OSC 133 get no integration.
- significance: `shell:state` and `shell:lastcmd` drive AI-agent gating and badges; zenterm must parse both 133 (interop) and 16162 (parity) into one prompt-marker model.
- level: V (`aiprompts/wave-osc-16162.md` documents A/C/M/D/I/R purposes, cited at `frontend/app/view/term/osc-handlers.ts:25`)

### Refuse OSC 52 clipboard query
- driver: a remote host or malicious output could read the local clipboard by sending the query form.
- alternatives: answer the query (xterm default-ish behaviour in some terminals) — worse because it exfiltrates secrets over SSH.
- tradeoff: tools relying on clipboard read (some tmux/vim setups) silently get nothing.
- significance: read-back of local state from untrusted output is the core escape-sequence threat class; zenterm makes the block unconditional and adds a lower size cap.
- level: V (`frontend/app/view/term/osc-handlers.ts:171` comment: clipboard query is not supported for security, prevents clipboard theft)

### OSC 7 drives both cwd meta and `shell:hascurcwd`
- driver: the backend needs to know when the shell itself reports its cwd, so it can stop guessing from the process.
- alternatives: always poll the foreground process cwd — worse because it is wrong for SSH/WSL and when the shell is inside a subshell.
- tradeoff: cwd is trusted from terminal output (any program can emit OSC 7 and redirect "current dir").
- significance: zenterm-cwd's resolution chain treats OSC 7 as the top-priority source and disables OS fallback when `hascurcwd` is set; OSC 7 host must be checked against the connection.
- level: I (likely because the handler sets `shell:hascurcwd` in the same step as `cmd:cwd`, `frontend/app/view/term/osc-handlers.ts:271`)

### Handlers gated on `loaded`
- driver: on reattach the terminal replays cached and file output; side-effecting OSCs in history must not fire again.
- alternatives: strip OSCs from caches — worse because the serialized screen would lose state.
- tradeoff: OSCs that arrive during the load window are dropped.
- significance: zenterm's durable-job reattach must apply the same "replay is inert" rule.
- level: I (likely because every handler checks `loaded` first and TermWrap flips it only after `loadInitialTerminalData`)

## Zenterm mapping
- `zenterm-vt` Terminal Security Sanitizer (fail-closed, in the VT core so every pane is covered): OSC 52 write cap 64 KiB (stricter than 75 KiB) and unconditional `?` block, optional focus-only policy; OSC 8 scheme allowlist (`https`/`http`/`mailto`, `file` only with confirm) plus control-char strip, which upstream lacks; hard block of `CSI 21 t`, `CSI 18 t`, DECRQSS readback.
- OSC 7 (with host check), OSC 133 and OSC 16162 A/C/M/D/I/R parse into a prompt marker index and publish `(cwd, shell_state, last_cmd, exit)` to `zenterm-cwd`; `shell:hascurcwd` disables the `proc_pidinfo` fallback.
- Replay inertness is preserved for durable-job reattach; telemetry hooks are dropped.
