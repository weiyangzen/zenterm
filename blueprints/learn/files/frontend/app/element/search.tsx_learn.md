# frontend/app/element/search.tsx
- source_path: `frontend/app/element/search.tsx`
- source_hash: `b6d8d8304c1031a94ab863cc66956470b61c336ec7ed983a9ba4995534cc12e2`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`SearchComponent`: floating find bar anchored to the top-right of a view (e.g. terminal scrollback, preview). Driven entirely by atoms supplied by the view model (`searchAtoms`: open, value, results index/count, regex, case-sensitive, whole-word, focusInput counter). Shows input, "i/N" results, previous/next and close buttons, and optional toggle buttons for case/whole-word/regex. Enter = next, Shift+Enter = previous; `Cmd+F` while open re-focuses the input via the counter.

## How
- All state lives in view-model atoms so keymodel can open/close/focus search without touching the component — evidence: `frontend/app/element/search.tsx:37`
- Re-focus is signalled by incrementing a counter atom (per-block, avoids global DOM queries) — evidence: `frontend/app/element/search.tsx:66`
- Custom offset middleware pins the bar inside the anchor's top-right, flipping when it would overflow — evidence: `frontend/app/element/search.tsx:76`
- Enter/Shift+Enter navigate results; default navigation wraps modulo result count — evidence: `frontend/app/element/search.tsx:117`
- Toggle buttons rendered only if the view supplies the corresponding atom — evidence: `frontend/app/element/search.tsx:152`

## Zenterm mapping
- zenterm-term-view floating `Cmd+F` search pill (top-right of the pane) with the same Enter/Shift+Enter, case/word/regex toggles and "i/N" count; state owned by the term view model. Plain `Ctrl+F` passes to the PTY.
