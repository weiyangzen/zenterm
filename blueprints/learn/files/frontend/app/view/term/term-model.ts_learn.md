# frontend/app/view/term/term-model.ts
- source_path: `frontend/app/view/term/term-model.ts`
- source_hash: `1fd6c30456bb0cc94e9bf91cf1434d02cf1aad0e96c87191d9e055245daeebea`
- disposition: port_p0 → term:zenterm-vt+zenterm-term-view
- depth: why

## What
`TermViewModel`, the block view model for `view = "term"`. Owns derived atoms for header (icon, name, text, end buttons), font size, theme, transparency, bracketed-paste-mode (BPM) setting, connection status, controller status (`controllerstatus` events), durable job status (`block:jobstatus` events), term mode (`term` vs `vdom` overlay), and the `TermWshClient` RPC route. Implements input routing (`sendDataToController`, multi-input broadcast), the terminal keydown policy (scroll keys, Cmd-arrow line nav, Shift-Enter newline, Ctrl-V/Ctrl-Shift-V native paste, Ctrl-Shift-C copy, Cmd-K clear, Enter-to-restart), focus, restart (force or with durability), shell-integration status button (with `getBlockingCommand`), and context/settings menus. `getAllBasicTermModels` enumerates terminals for multi-input.

## How
- Input is always sent to the backend as base64 in a ControllerInput RPC keyed by block id; the frontend never writes to a PTY directly — evidence: `frontend/app/view/term/term-model.ts:509`
- Multi-input broadcasts keystrokes to every other "basic" terminal (not vdom, not `cmd` controller) — evidence: `frontend/app/view/term/term-model.ts:500`
- Controller and job status updates are version-gated: older versions/timestamps are ignored, so out-of-order events cannot regress state — evidence: `frontend/app/view/term/term-model.ts:563`
- Status bootstraps with a one-shot fetch and then a scoped event subscription, the same pattern for controller status and job status — evidence: `frontend/app/view/term/term-model.ts:338`
- Keydown policy runs before xterm: model shortcuts consume first, then platform mappings (Cmd-Left/Right become Ctrl-A/Ctrl-E), then app-level keys; unhandled keys reach the terminal — evidence: `frontend/app/view/term/term-model.ts:705`
- Paste entry points differ by platform: Ctrl-V paste only on Windows by default (configurable), Ctrl-Shift-V always, both via native paste so the capture-phase handler in TermWrap runs — evidence: `frontend/app/view/term/term-model.ts:680`
- BPM toggle is live: changing the setting flips xterm `ignoreBracketedPasteMode` without recreating the terminal — evidence: `frontend/app/view/term/term-model.ts:382`
- Enter on an exited (`done`) or `init` shell restarts the controller; restart is debounced by an `isRestarting` flag — evidence: `frontend/app/view/term/term-model.ts:769`
- AI gating: when `running-command`, the button reports the blocking interactive program (alt-screen or known TUI/REPL/ssh) using `getBlockingCommand` — evidence: `frontend/app/view/term/term-model.ts:435`

## Why
### Model/view split with a view-model per block
- driver: the block framework needs a uniform interface (header, menus, focus, key handling) across all view types while the terminal object lives and dies with React mounts.
- alternatives: keep all state in the React component — worse because RPC routes, subscriptions and multi-input need a stable object independent of re-renders.
- tradeoff: two-way references (`termRef` from model into TermWrap) and many atoms to keep consistent.
- significance: zenterm's `BlockViewFactory` trait (`zenterm-view-api`) mirrors this: a per-pane model object that outlives frames and owns subscriptions.
- level: I (likely because the model registers an RPC route and subscriptions in its constructor and unregisters them in `dispose`, `frontend/app/view/term/term-model.ts:592`)

### All input through the controller RPC
- driver: the PTY lives in wavesrv (local, SSH, WSL, durable jobs); the renderer is a remote client.
- alternatives: direct PTY handle in Electron main — worse because SSH/durable sessions and wsh routing would need a second path.
- tradeoff: every keystroke is base64 + JSON RPC over the localhost websocket, adding latency.
- significance: zenterm keeps one input path but makes it in-process (GPUI -> `zenterm-pty` writer) for the <= 4 ms key-to-photon target; remote clients use 0600 UDS RPC.
- level: I (likely because `sendDataToController` is the only writer and TermWrap forwards `onData` to it)

### Version-gated status atoms
- driver: status arrives from both an initial fetch and a push stream; they can race.
- alternatives: last-write-wins — worse because a stale fetch result could overwrite a newer pushed status (e.g. showing "running" after exit).
- tradeoff: requires the backend to version every status.
- significance: the same monotonic-version rule applies to zenterm's `HotCwdChanged`/job events.
- level: I (likely because both handlers compare `version`/`versionts` before setting, `frontend/app/view/term/term-model.ts:551`)

### Blocking-command heuristic for AI agent gating
- driver: Wave AI must not inject commands while a TUI, pager, REPL or interactive ssh owns the terminal.
- alternatives: rely only on shell integration state — worse because `running-command` does not distinguish `make` (safe to wait) from `vim` (never inject).
- tradeoff: a hardcoded command list that misses unknown TUIs (alt-screen check partly compensates).
- significance: zenterm's CLI agent badge (`claude`/`codex`/`zenpi`/`opencode`) and any automation must respect the same "foreground interactive program" rule.
- level: I (likely because the title text says AI integration is disabled while inside the blocking command)

## Zenterm mapping
- `zenterm-term-view` implements `BlockViewFactory` for `term`: pane model owns PTY handle, status (version-gated), durability, focus, and the key policy (Cmd-arrow nav, Shift-Enter, Cmd-K, Enter-to-restart).
- Paste paths converge on one sanitizer: strip embedded `ESC[200~`/`ESC[201~` and C0 controls, confirm multi-line/dangerous pastes; BPM toggle kept.
- `getBlockingCommand` logic feeds the CLI agent badge and `zenterm-cwd` state; multi-input kept as an explicit broadcast mode. vdom overlay dropped.
