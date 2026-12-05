# frontend/app/view/term/termwrap.ts
- source_path: `frontend/app/view/term/termwrap.ts`
- source_hash: `ced6ad29bc6fcf731aca72d78c562ac011191eb0319ac5e56f6a54188c160be1`
- disposition: port_p0 → term:zenterm-vt+zenterm-term-view
- depth: why

## What
`TermWrap` wraps one xterm.js `Terminal` per terminal block. It loads addons (custom fit, search, serialize, web-links, optional WebGL), registers OSC 7/52/16162 handlers and CSI hooks (ED 3 and DEC mode 2026 synchronized output) for repaint scrolling, wires bell, key, drag-drop and paste handlers, subscribes to the block's `term` file in wavesrv for output, restores state from the `cache:term:full` serialized snapshot plus the tail of the PTY file, forwards input to the controller, reports size changes, and periodically caches serialized screen state back to wavesrv. Also holds prompt markers and shell-integration atoms used by the model.

## How
- Output path: the PTY stream is an append-only wavesrv file; appends arrive base64 over the websocket file subject and are written to xterm, tracking `ptyOffset` in the write callback — evidence: `frontend/app/view/term/termwrap.ts:469`
- Load ordering: subscribe to file events first, then fetch snapshot + tail; appends before `loaded` go to `heldData`, which is never replayed (the tail fetch is relied on instead) — evidence: `frontend/app/view/term/termwrap.ts:478`
- Snapshot restore temporarily resizes the terminal to the snapshot's size so reflow does not garble it, then resizes back — evidence: `frontend/app/view/term/termwrap.ts:522`
- Snapshot caching runs on idle every 5 s, only after 100 KiB of new output, serializing the screen with its `ptyOffset` and size — evidence: `frontend/app/view/term/termwrap.ts:581`
- Input: xterm `onData` is ignored until loaded, then sent to the controller and optionally mirrored to other terminals (multi-input) — evidence: `frontend/app/view/term/termwrap.ts:456`
- Resize: debounced 50 ms; fit computes rows/cols and only real changes are sent as a termsize ControllerInput; first resize triggers a controller resync — evidence: `frontend/app/view/term/termwrap.ts:563`
- Paste: a capture-phase paste listener extracts all clipboard items; images become temp files whose path is pasted, text goes through xterm `paste()` (which applies bracketed-paste wrapping); no Wave-side stripping of embedded paste-end markers or C0 controls — evidence: `frontend/app/view/term/termwrap.ts:619`
- Links: OSC 8 hyperlinks use xterm's `linkHandler` and plain URLs use WebLinksAddon; both open via `openLink` only with Cmd/Ctrl-click, with no scheme filter — evidence: `frontend/app/view/term/termwrap.ts:157`
- WebGL renderer is optional with DOM fallback, and context loss is handled — evidence: `frontend/app/view/term/termwrap.ts:351`

## Why
### PTY output as a persisted append-only file, with snapshot + tail restore
- driver: terminals must survive frontend reloads, tab switches and app restarts without losing scrollback, while the shell keeps running in wavesrv.
- alternatives: stream-only pipe to the renderer — worse because any reload loses history; full replay of the whole file — worse because startup cost grows unbounded.
- tradeoff: double storage (raw file + serialized snapshot), base64 over a websocket, and a small race window (`heldData` dropped) during load.
- significance: zenterm keeps the "durable output + snapshot offset" idea in `zenterm-durable-job` but streams bytes through a lock-free SPSC ring into `zenterm-vt` in-process, so there is no websocket hop or base64.
- level: I (likely because restore reads `cache:term:full` with `ptyoffset` meta then fetches `term` from that offset, `frontend/app/view/term/termwrap.ts:514`)

### Own fit addon and resize debounce
- driver: the stock fit addon reserves scrollbar width and resizes on every layout tick, causing SIGWINCH storms during layout animations.
- alternatives: stock addon with no debounce — worse because TUIs redraw repeatedly mid-animation.
- tradeoff: relies on xterm private internals (`_core`).
- significance: resize is a PTY-visible event; zenterm emits it once per settled size.
- level: V (`frontend/app/view/term/fitaddon.ts:6` comment: copy of the original xterm.js file with the scrollbar allowance removed)

### Scroll to bottom after synchronized repaint transactions
- driver: TUIs such as Claude Code clear scrollback (ED 3) inside DEC 2026 synchronized updates; xterm would otherwise leave the viewport scrolled up.
- alternatives: always auto-scroll on output — worse because it breaks reading scrollback while output arrives.
- tradeoff: heuristic window (2 s between clear and end of transaction).
- significance: zenterm-vt must support mode 2026 and treat clear-then-repaint as a "follow output" signal.
- level: I (likely because the CSI J and `?2026 h/l` hooks only set flags and scroll when a clear happened during the transaction, `frontend/app/view/term/termwrap.ts:235`)

### Paste via capture-phase handler and xterm paste()
- driver: support image paste (agents accept image paths) and avoid xterm's duplicate onData on paste.
- alternatives: let xterm handle the native paste event — worse because images would be ignored.
- tradeoff: text is trusted: no confirmation for multi-line paste and no stripping of embedded `ESC[201~`, so a crafted clipboard can break out of bracketed paste.
- significance: this is the bracketed-paste injection surface that zenterm closes.
- level: I (likely because the handler passes `data.text` straight to `paste()`, `frontend/app/view/term/termwrap.ts:620`)

## Zenterm mapping
- Replaced by native `zenterm-vt` (alacritty_terminal core, SPSC ring, dirty-line bitset) + `zenterm-term-view` (120 Hz GPUI, CoreText atlas). No xterm.js, no WebGL addon, no JS, no websocket file subscription.
- Paste: strip embedded `ESC[200~`/`ESC[201~` and C0 controls before bracketing, plus a confirmation toast for multi-line or dangerous-pattern pastes.
- Links: OSC 8 scheme allowlist (`https`/`http`/`mailto`; `file` needs confirm) with control-char strip and a hover tooltip showing the real URL; `CSI 21 t`/`18 t`/DECRQSS readback blocked in the VT core.
- Snapshot + offset restore lives in `zenterm-durable-job`; replay keeps OSC side effects inert; resize is emitted once the size has settled.
