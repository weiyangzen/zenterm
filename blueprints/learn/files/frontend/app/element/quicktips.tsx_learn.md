# frontend/app/element/quicktips.tsx
- source_path: `frontend/app/element/quicktips.tsx`
- source_hash: `ae9d1750a118aeb5b38d3892b348bedede352a02d2e5a7939bcf523d77a8526b`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`QuickTips`: static onboarding/help content listing key bindings (magnify, close, new tab/block, AI panel, tab switching, block navigation, splits and split chord) and `wsh` commands (view, edit, etc.) with styled key caps and icons. `KeyBinding` renders a binding declaration such as `Cmd:Shift:d` or `Ctrl:Shift:s + Arrows` into platform-aware key caps (⌘ Cmd on macOS, Alt elsewhere). Shown in the tips view and onboarding.

## How
- Binding declarations are split into chords on `+` and parts on `:` — evidence: `frontend/app/element/quicktips.tsx:35`
- Platform mapping: `Cmd` renders as ⌘ on macOS and Alt on other platforms — evidence: `frontend/app/element/quicktips.tsx:44`
- Content is hard-coded and must be kept in sync manually with keymodel bindings — evidence: `frontend/app/element/quicktips.tsx:110`

## Zenterm mapping
- Replaced by a keyboard-shortcut cheat sheet generated from the actual GPUI keymap in zenterm-window-shell (single source of truth, ARCHITECTURE_SPEC §5.2 grammar), and `zt --help` for helper commands.
