# frontend/util/keyutil.ts
- source_path: `frontend/util/keyutil.ts`
- source_hash: `e4b9a6af4f0c4bea2a0a060ba45bafd205a381e27fb5194be35704f69a7cf3bc`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Platform-neutral keyboard abstraction for the renderer. It normalises DOM/React and Electron
`before-input-event` key events into one `WaveKeyboardEvent` shape (cmd/option/meta/alt/control/shift +
key/code), parses textual binding descriptions such as `Cmd:Shift:t` or `c{KeyA}` into a `KeyPressDecl`,
matches events against descriptions (`checkKeyPressed`), classifies "input" keys that an editable field
should own (`isInputEvent`), and converts plain/Ctrl keys into terminal byte sequences
(`keyboardEventToASCII`). Consumers: keymodel (global bindings), terminal view, inputs, modals.
Platform is a module-level mutable set once at bootstrap by `wave.ts`.
Risks: descriptions are re-parsed on every match; `isInputEvent` falls through returning undefined.

## How
- Logical "Cmd" is mapped to Meta on macOS but to Alt on Linux/Windows, and "Option" the reverse, so one binding table works cross-platform at the cost of stealing Alt from terminals off-mac — evidence: `frontend/util/keyutil.ts:78`
- The same Cmd/Option swap is applied when adapting raw events, keeping parse and match symmetric — evidence: `frontend/util/keyutil.ts:235`
- Matching is exact on every modifier: any extra or missing modifier rejects the binding (XOR helper `notMod`) — evidence: `frontend/util/keyutil.ts:130`
- Uppercase single letters imply Shift and comparison is case-folded, so `Shift:e`, `Shift:E` and `E` are equivalent — evidence: `frontend/util/keyutil.ts:117`
- `c{...}` syntax binds to physical `event.code` instead of the layout-dependent `event.key` — evidence: `frontend/util/keyutil.ts:6`
- Input-ownership heuristic: single grapheme without Alt/Meta/Ctrl, or a fixed list of editing chords, is treated as text input and must not trigger global shortcuts — evidence: `frontend/util/keyutil.ts:141`
- Terminal encoding: named keys map to fixed VT sequences; Ctrl+letter becomes the C0 control byte (uppercase code minus 64); Meta/Alt produce nothing — evidence: `frontend/util/keyutil.ts:311`
- Perf/robustness gap: each `checkKeyPressed` call re-parses the description string, and `isInputEvent` scans the whole map per keystroke — evidence: `frontend/util/keyutil.ts:181`

## Zenterm mapping
- `zenterm-two-layer-tabbar` shortcut router owns a precompiled, typed chord table (no string parsing at dispatch) with the non-colliding grammar from `ARCHITECTURE_SPEC.md` 5.2: `Cmd+Opt+*` = Layer 1 workspaces, `Cmd+*` / `Cmd+Shift+*` = Layer 2 tabs/splits, and every plain `Ctrl+*` chord passes unmodified to the PTY.
- Lesson kept: never silently alias Cmd to Alt off-mac (it steals terminal Meta); the Linux app modifier is a `CHR-002` design point. `CHR-004` asserts zero collision between L1, L2 and terminal `Ctrl+*`.
- Key-to-bytes encoding moves to `zenterm-term-view`/`zenterm-vt` (full xterm modifyOtherKeys / application-cursor aware), not a chrome utility; the "input event" heuristic is replaced by GPUI focus-scoped key contexts.
