# frontend/app/element/input.tsx
- source_path: `frontend/app/element/input.tsx`
- source_hash: `f3b585d855703d65cf4516567dc0e9bfeb8370d038cb9918d98a75a417a4c35c`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Text input primitives: `Input` (controlled or uncontrolled, optional numeric-only filter, auto-select on focus, max length, placeholder, focus/blur callbacks), `InputGroup` (bordered wrapper that tracks focus of its child input to show a focused ring) and `InputLeftElement`/`InputRightElement` decorations (e.g. search icon). Used by typeahead modals, search, emoji palette and settings.

## How
- Numeric mode rejects any change containing non-digits — evidence: `frontend/app/element/input.tsx:107`
- Works controlled or uncontrolled: internal state only when no `value` prop — evidence: `frontend/app/element/input.tsx:111`
- Group focus ring driven by a `manageFocus` callback injected into the child by cloning — evidence: `frontend/app/element/input.tsx:31`
- Optional select-all on focus — evidence: `frontend/app/element/input.tsx:119`

## Zenterm mapping
- zenterm-window-shell `TextInput` GPUI element (with IME support via GPUI input handler), optional digit filter, select-all on focus, and leading/trailing icon slots; focus ring from tokens.
