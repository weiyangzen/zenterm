# frontend/app/element/expandablemenu.tsx
- source_path: `frontend/app/element/expandablemenu.tsx`
- source_hash: `c853d2f32df084a192c541b6e172899fc7a7352f329fdd3d167a70382ee282b1`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Accordion-style vertical menu: `ExpandableMenu` container (optional no-indent, single-open mode), `ExpandableMenuItem` rows, and `ExpandableMenuItemGroup` with a clickable `ExpandableMenuItemGroupTitle` that expands/collapses its content. Groups may be controlled (`isOpen` + `onToggle`) or uncontrolled (state in a module-global jotai atom keyed by a random group id). Used in settings/side panels.

## How
- Controlled vs uncontrolled decided by presence of `isOpen` — evidence: `frontend/app/element/expandablemenu.tsx:122`
- Uncontrolled open state lives in one global atom map keyed by per-instance random ids (never cleaned up) — evidence: `frontend/app/element/expandablemenu.tsx:116`
- Single-open mode replaces the whole map so only one group stays open — evidence: `frontend/app/element/expandablemenu.tsx:136`
- The title child is cloned with a wrapped onClick that also toggles — evidence: `frontend/app/element/expandablemenu.tsx:150`
- The container propagates `singleOpen` into group children — evidence: `frontend/app/element/expandablemenu.tsx:51`

## Zenterm mapping
- zenterm-window-shell disclosure/accordion element for the settings pane with expansion state owned by the parent view model (no global keyed map).
