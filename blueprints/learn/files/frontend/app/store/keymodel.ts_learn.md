# frontend/app/store/keymodel.ts
- source_path: `frontend/app/store/keymodel.ts`
- source_hash: `ab100e50e542c09751878f6f014cd1d7788d83dc3ba74b84ff012775505a5faf`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
Global keyboard model for the renderer. Registers app-level bindings (`registerGlobalKeys`: tab switch/next/prev, new block, split, close block/tab, magnify, block navigation by direction or number, search open/close, Escape pops modals, AI panel toggle, terminal multi-input, `Ctrl:Shift:s` chord + arrow to split), tells Electron which keys to intercept from webviews, and dispatches keydowns (`appHandleKeyDown`): chord state → global map → focused block's `keyDownHandler`. Also handles the Ctrl+Shift hint overlay, re-injected keys from Electron, and close semantics (last block closes the tab, honoring `tab:confirmclose`).

## How
- Dispatch order: active chord, chord starters, global bindings, then the focused block's view model — evidence: `frontend/app/store/keymodel.ts:425`
- Chords time out (`CHORD_TIMEOUT`) and an invalid second key is consumed rather than leaked — evidence: `frontend/app/store/keymodel.ts:434`
- Duplicate native events (re-injected from Electron) are de-duplicated by identity — evidence: `frontend/app/store/keymodel.ts:421`
- Block dispatch is suppressed while a modal is open or a real text input has focus (dummy-focus inputs excepted) — evidence: `frontend/app/store/keymodel.ts:104`
- Closing the last block routes through tab close so the confirm-close setting is respected — evidence: `frontend/app/store/keymodel.ts:166`
- New terminals inherit `cmd:cwd` and connection from the focused term block — evidence: `frontend/app/store/keymodel.ts:366`
- `Cmd+F` does not steal `Ctrl+F` from terminals (reserved by shells) — evidence: `frontend/app/store/keymodel.ts:706`
- Ctrl+Shift hint display is delayed 400 ms to avoid flicker — evidence: `frontend/app/store/keymodel.ts:82`

## Zenterm mapping
- GPUI action/keymap system in zenterm-window-shell implements the ARCHITECTURE_SPEC §5.2 grammar (`Cmd+Opt+1..9` workspaces, `Cmd+1..9` tabs, `Cmd+D`/`Cmd+Shift+D` split inheriting Hot-CWD, `Cmd+M` zoom, `Cmd+E` files, `Cmd+F` search); all plain `Ctrl+*` chords pass straight to the PTY.
- Keep: modal-open suppression, last-pane-closes-tab with confirm, cwd/connection inheritance (via zenterm-cwd), chord timeout with consumed invalid key.
