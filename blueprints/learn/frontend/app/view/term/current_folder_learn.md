# frontend/app/view/term
- folder: `frontend/app/view/term`
- depth: why

## What
The terminal block view. Layers:
- View model: `term-model.ts` (`TermViewModel`: atoms, status subscriptions, key/paste policy, restart, menus, multi-input), `term-wsh.tsx` (per-block wsh RPC endpoint: scrollback queries, vdom contexts), `shellblocking.ts` (interactive-program heuristic).
- Engine wrapper: `termwrap.ts` (`TermWrap` around xterm.js: addons, file-subject output, snapshot restore, input, resize, paste), `fitaddon.ts` (vendored fit), `osc-handlers.ts` (OSC 7 / 52 / 16162), `term-links.ts` (link click/hover policy), `termutil.ts` (clipboard, theme, buffer text, quoting).
- React view: `term.tsx` (creates TermWrap, search, overlays), `termtheme.ts`, `term-tooltip.tsx`, `termsticker.tsx`, `ijson.tsx` (experimental rich output), styles `term.scss`, `xterm.css`.
- Tests: `osc-handlers.test.ts`, `term-links.test.ts`, `term-tooltip.test.tsx`.

## How
- Dependency direction: view creates the wrapper and stores it in the model's `termRef`; the wrapper never imports the model (it receives callbacks via options) — evidence: `frontend/app/view/term/term.tsx:316`
- Escape-sequence semantics live in standalone functions taking `(data, blockId, loaded, termWrap)`, registered by the wrapper per OSC number — evidence: `frontend/app/view/term/termwrap.ts:174`
- All side effects toward the backend go through wsh RPC (ControllerInput, SetMeta, SetRTInfo), never direct PTY access — evidence: `frontend/app/view/term/term-model.ts:511`
- Backend-initiated requests enter via the block-scoped RPC client — evidence: `frontend/app/view/term/term-wsh.tsx:21`
- Link policy is injected into the wrapper as pure callbacks, making it unit-testable — evidence: `frontend/app/view/term/termwrap.ts:147`

## Why
### Separate xterm wrapper from the block view model
- driver: the xterm.js instance must be recreated on font/settings changes while the model (subscriptions, RPC route, status) must persist for the block's lifetime.
- alternatives: model owns xterm directly — worse because each re-creation would also tear down subscriptions and routes.
- tradeoff: a mutable `termRef` bridge and duplicated state (shell integration atoms live on TermWrap but are read by the model).
- significance: zenterm keeps the split as `zenterm-vt` (long-lived grid, survives view rebuilds) vs `zenterm-term-view` (GPUI element), but with the grid owning state rather than the renderer.
- level: I (likely because `term.tsx` re-creates TermWrap in an effect keyed on settings while the model persists, `frontend/app/view/term/term.tsx:345`)

### OSC handling as standalone functions, not inside the wrapper class
- driver: escape-sequence semantics are policy (security limits, cwd normalization, shell state) that should be reviewable and testable apart from rendering.
- alternatives: inline closures in TermWrap's constructor — worse because the 380-line policy would be untestable without a DOM terminal.
- tradeoff: handlers still reach into TermWrap atoms and global store, so isolation is partial (only `isClaudeCodeCommand` is tested).
- significance: zenterm moves this policy entirely into the VT core (`zenterm-vt` sanitizer) so it applies before any renderer sees bytes.
- level: I (likely because `osc-handlers.ts` exports pure-ish functions imported by `termwrap.ts`, `frontend/app/view/term/termwrap.ts:38`)

### Security policy at the frontend edge
- driver: in Wave the frontend is the only component that parses the VT stream (wavesrv just stores bytes).
- alternatives: sanitize in wavesrv — not possible without a second VT parser in Go.
- tradeoff: protections depend on the renderer: headless consumers (wsh scrollback, cached snapshots) and library defaults (OSC 8 schemes, window ops) are outside Wave's explicit control.
- significance: this is the reason zenterm's DEC-02 places the sanitizer in `zenterm-vt` (fail-closed defaults), uniform for every pane and every consumer.
- level: V (`blueprints/03_Leaf_TermEngine_Wsh_Blueprint.md` DECIDE security_sanitizer_in_vt_core: relying on frontend checks leaks data on headless or fast streams)

## Zenterm mapping
- `zenterm-vt`: grid + parser + sanitizer (OSC 52 cap 64 KiB and `?` block, OSC 8 allowlist + control-char strip, `CSI 21 t`/`18 t`/DECRQSS block, `ESC[201~` spoof strip) + OSC 7/133/16162 prompt index publishing to `zenterm-cwd`.
- `zenterm-term-view`: GPUI pane implementing `BlockViewFactory` (search pill, OSC 8 hover tooltip + confirm, dangerous-paste toast, gutter ticks). `zenterm-shell-integration` owns rc scripts and `shellblocking` logic. Stickers, ijson and vdom are dropped (zero JS, zero HTML).
