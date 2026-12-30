# zenterm keyboard shortcuts

Normative source: `blueprints/V12_FIXES_SPEC.md` §2 and `ARCHITECTURE_SPEC.md` §5.2. Three owners
share the keyboard, and their bindings never collide:

1. **Terminal pane** (`zenterm-term-view`): editing keys that become bytes for the shell, or
   view actions on the focused terminal.
2. **Chrome and panes** (`zenterm-two-layer-tabbar` grammar, routed by `zenterm-window-shell`):
   the TABs (Layer 1), PAGEs (Layer 2) and pane canvas.
3. **App menu** (`zenterm-window-shell/src/window.rs`): GPUI key bindings for app-level
   actions.

Terminal supremacy: every chord without `⌘` reaches the focused terminal. The only exceptions
are `⌃⇥` / `⌃⇧⇥` (next / previous PAGE, DECIDE `ctrl_tab_exception=chrome`). The legacy terminal
encoding cannot tell `⌃⇥` from `⇥`, so no terminal program loses a key. Unbound `⌘`+letter
chords are not sent to the PTY.

TAB is the first row (code: `Workspace`). PAGE is the second row (code: `Tab`).

References:
- **WaveTerm**: `frontend/app/store/keymodel.ts` (global keys) and
  `frontend/app/view/term/term-model.ts` (terminal keys).
- **iTerm2**: default key bindings (Shell, View and Window menus, Natural Text Editing preset).

## Terminal pane (`zenterm-term-view`, TRM-007)

A unit test on the encoder or the action asserts each row.

| Keys (macOS) | Effect | Bytes / action | Reference |
|---|---|---|---|
| `⌘←` / `⌘→` | line start / end | `0x01` / `0x05` | WaveTerm `term-model.ts` (`Cmd:ArrowLeft` / `Cmd:ArrowRight`); iTerm2 Natural Text Editing |
| `⌥←` / `⌥→` | word back / forward | `ESC b` / `ESC f` | iTerm2 Natural Text Editing; Terminal.app |
| `⌘⌫` | delete to line start | `0x15` | iTerm2 |
| `⌥⌫` | delete previous word | `0x17` | iTerm2 |
| `⌘⌦` (`fn⌘⌫`) | delete to line end | `0x0b` | iTerm2 |
| `⌥⌦` (`fn⌥⌫`) | delete next word | `ESC d` | iTerm2 |
| `⇧↩` | newline inside agent prompts | `0x0a`, or kitty `CSI 13;2u` when the app enabled kitty keyboard disambiguation | WaveTerm `term:shiftenternewline` (default on) |
| `⌘↑` / `⌘↓` | previous / next prompt | scroll to the OSC 133 / 16162 prompt mark | ARCHITECTURE_SPEC §5.2 |
| `⇧Home` / `⇧End`, `⌘Home` / `⌘End` | scrollback top / bottom | view scroll, no bytes | WaveTerm `term-model.ts` (`Shift:Home`, `Cmd:Home`) |
| `⌘=` (`⌘+`) / `⌘-` / `⌘0` | font larger / smaller / reset | per pane, persisted in `spec.meta["term:fontsize"]`, 8–32 pt | iTerm2; WaveTerm `term:fontsize` |
| Linux `Ctrl+Shift+C` / `Ctrl+V` (`Ctrl+Shift+V`, `Shift+Insert`) | copy / paste | clipboard actions (`Ctrl+V` falls back to `0x16` when clipboard is empty or image-only) | WaveTerm `term-model.ts` |

- The editing rows work the same in the primary and alternate screens, as in iTerm2 and
  WaveTerm.
- `⌥←` / `⌥→` / `⌥⌫` / `⌥⌦` send these bytes whether or not Option is Meta, because arrows and
  deletes never compose characters.
- `⌘F` (scrollback search) and `⌘↑` / `⌘↓` appear in the chrome grammar below, but the shell
  passes them to the focused block.

## Chrome and panes (`zenterm-two-layer-tabbar::keys::all_bindings()`)

This table matches `all_bindings()` exactly: `bindings()` (every chord holds `⌘`) followed by
`ctrl_exceptions()`. The closure test `shortcuts_doc_matches_bindings`
(`targets/chrome/tests/closure/tests/closure/shortcuts.rs`, run by
`verify/gates/gate_chr_keys.sh`) parses the rows below and checks both ways:

- **Keys**: `KeyChord::label()`, with modifiers in macOS menu order (`⌃⌥⇧⌘`). For example, the
  spec's `⌘⌥←` is written `⌥⌘←` here. `` `X1` … `X9` `` stands for nine chords.
- **Route**: the `Debug` form of `ChromeRoute`. A row with one route and several keys maps every
  key to that route (`0..=8` counts along a `…` range). A row with one route per key pairs them
  in order.

| Keys | Effect | Route | Reference |
|---|---|---|---|
| `⌥⌘1` … `⌥⌘9` | activate TAB 1–9 | `L1(Jump(0..=8))` | ARCHITECTURE_SPEC §5.2 (canon Z-3) |
| `⌥⌘[` / `⌥⌘]` | previous / next TAB | `L1(Prev)` / `L1(Next)` | ARCHITECTURE_SPEC §5.2 |
| `⇧⌘O` | open a folder / SSH host as a new TAB | `L1(OpenFolder)` | ARCHITECTURE_SPEC §5.2 |
| `⌥⇧⌘←` / `⌥⇧⌘→` | move the active TAB left / right | `L1(MoveLeft)` / `L1(MoveRight)` | ARCHITECTURE_SPEC §5.2 |
| `⌥⌘W` | close the active TAB | `L1(Close)` | canon K-04 |
| `⌘1` … `⌘9` | activate PAGE 1–9 | `L2(Jump(0..=8))` | WaveTerm `keymodel.ts` (`Cmd:1`…`Cmd:9`); iTerm2 |
| `⇧⌘[` / `⇧⌘]` | previous / next PAGE | `L2(Prev)` / `L2(Next)` | WaveTerm `keymodel.ts` (`Shift:Cmd:[` / `Shift:Cmd:]`); iTerm2 |
| `⌃⇥` / `⌃⇧⇥` | next / previous PAGE (the only Ctrl chords the chrome takes) | `L2(Next)` / `L2(Prev)` | Chrome, iTerm2, Terminal.app |
| `⌘T` | new terminal PAGE | `L2(NewTermTab)` | WaveTerm `keymodel.ts` (`Cmd:t`); iTerm2 |
| `⇧⌘T` | new `git worktree` PAGE | `L2(NewWorktreeTab)` | ARCHITECTURE_SPEC §5.2 |
| `⌘W` | close the focused pane (its space goes to the rest of the row / column in proportion); the last pane closes the PAGE, and the last pane of `Main` closes the TAB | `L2(CloseActive)` | WaveTerm `keymodel.ts` (`Cmd:w`, `genericClose`); iTerm2 |
| `⇧⌘W` | close the active PAGE | `L2(ClosePage)` | WaveTerm `keymodel.ts` (`Cmd:Shift:w`, `simpleCloseStaticTab`) |
| `⇧⌘←` / `⇧⌘→` | move the active PAGE left / right (`Main` stays first; dragging a PAGE does the same) | `L2(MoveLeft)` / `L2(MoveRight)` | iTerm2 (Move Tab Left / Right) |
| `⌘D` / `⇧⌘D` | split right / down (inherits the hot CWD) | `Pane(SplitRight)` / `Pane(SplitDown)` | WaveTerm `keymodel.ts` (`Cmd:d` / `Shift:Cmd:d`); iTerm2 |
| `⌘M` | magnify / restore the focused pane | `Pane(Magnify)` | WaveTerm `keymodel.ts` (`Cmd:m`) |
| `⇧⌘↩` | magnify / restore the focused pane (alias of `⌘M`) | `Pane(Magnify)` | iTerm2 (Maximize Active Pane) |
| `⌘E` | open / focus the hot-CWD files view | `Pane(OpenFiles)` | ARCHITECTURE_SPEC §5.2 |
| `⌘F` | scrollback search (block-owned) | `Pane(Search)` | WaveTerm `keymodel.ts` (`Cmd:f`); iTerm2 |
| `⌘↑` / `⌘↓` | previous / next prompt (block-owned) | `Pane(PromptPrev)` / `Pane(PromptNext)` | iTerm2 (marks); ARCHITECTURE_SPEC §5.2 |
| `⌘]` / `⌘[` | focus the next / previous pane in layout order (wraps) | `Pane(FocusNext)` / `Pane(FocusPrev)` | iTerm2 (Select Next / Previous Pane); WaveTerm `keymodel.ts` block switching (`Ctrl:Shift:c{Digit}`) |
| `⌥⌘←` / `⌥⌘→` / `⌥⌘↑` / `⌥⌘↓` | focus the neighbouring pane in that direction (`zenterm-layout` pane rects) | `Pane(FocusDir(Left))` / `Pane(FocusDir(Right))` / `Pane(FocusDir(Up))` / `Pane(FocusDir(Down))` | iTerm2 (Select Split Pane on Left / Right / Above / Below) |
| `⇧⌘E` | balance every pane ("even out"; also View ▸ Balance Panes; double-click a divider balances its row / column) | `Pane(Balance)` | tmux `select-layout -E`; V13_BENTO_REORDER_SPEC §2.2 |
| `⇧⌘K` | open Quick Connect / Command Palette (Vault hosts, SSH/Telnet/Serial/Mosh Quick Connect, tunnels, snippets, templates, broadcast) | `Pane(CommandPalette)` | V15_TERMIUS_REPLACE_SPEC §2.4 (collision-free next to terminal `⌘K` clear scrollback) |

Notes:

- WaveTerm binds `Cmd:]` / `Cmd:[` to tab switching and `Ctrl:Shift:Arrows` to directional
  block focus. zenterm already switches PAGEs with `⇧⌘[` / `⇧⌘]` and `⌃⇥`, so `⌘]` / `⌘[`
  follow iTerm2 and cycle panes.
- `Ctrl:Shift:Arrows` would take chords away from the terminal, so directional focus uses
  iTerm2's `⌥⌘Arrows` (DECIDE `pane_nav=cmd_opt_arrows`). Layer 1 only uses `⌥⇧⌘←` / `⌥⇧⌘→`.
- Pane navigation skips the ephemeral overlay (Settings, previews). While an overlay is open, it
  keeps the keyboard. A magnified pane is restored first, so the newly focused pane is visible.
- Out of scope: `⌘N` (zenterm has a single window) and bare `F2` (TUIs use it).

## App menu (`zenterm-window-shell/src/window.rs`)

GPUI key bindings installed with the menus. None of them overlaps the chrome grammar.

| Keys (macOS) | Effect | Menu | Reference |
|---|---|---|---|
| `⌘Q` | quit zenterm | zenterm ▸ Quit zenterm | macOS HIG |
| `⌘H` | hide zenterm | zenterm ▸ Hide zenterm | macOS HIG |
| `⌥⌘H` | hide other apps | zenterm ▸ Hide Others | macOS HIG |
| `⌘,` (Linux / Windows: `Ctrl+,` and `⌘,`) | open Settings | zenterm ▸ Settings… | macOS HIG; iTerm2 |
| `⌃⌘F` | enter / leave full screen | View ▸ Enter Full Screen | macOS HIG; iTerm2 |
| `⌘\` | collapse / expand the widget rail | View ▸ Toggle Widget Rail | zenterm |

The Edit menu items (Copy, Paste, Select All, Find…) have no key equivalents of their own. The
focused block's own bindings handle `⌘C` / `⌘V` / `⌘A` / `⌘F`, and the menu sends the same chord
to that block. Shell ▸ (Open Folder…, New Terminal Tab, New Worktree Tab, Split Right, Split
Down, Close Pane) and View ▸ Zoom Pane run the chrome actions above.
