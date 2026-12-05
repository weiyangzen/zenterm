# frontend/app/tab/vtab.tsx
- source_path: `frontend/app/tab/vtab.tsx`
- source_hash: `92ee8ec30c08aa854044958f1959574fea7b707ae36b790328618e1cf7b16b04`
- disposition: replace_redesign → chrome:zenterm-two-layer-tabbar
- depth: how

## What
A presentational row for the vertical (left) tab bar. It receives a `VTabItem` (id, name, badge or badges, flagColor) and callbacks for select, close, rename, context menu, hover, and the HTML5 drag events. It renders a 36px row with an active or hover highlight, a bottom divider, `TabBadges`, an ellipsized name that becomes contentEditable on double-click, and a close button that shows on hover. It does no data fetching (`VTabWrapper` in vtabbar.tsx binds it), so it can be server-rendered in tests.

## How
- The flag color is validated with `validateCssColor` and dropped on failure, so user meta can never inject arbitrary CSS — evidence: `frontend/app/tab/vtab.tsx:61-70`
- It uses native HTML5 DnD (`draggable` with dragstart/over/drop/end passed up to the parent), unlike the horizontal bar's mouse-math drag — evidence: `frontend/app/tab/vtab.tsx:150-161`
- Rename commits on blur only if the text actually changed, an empty result falls back to the original, and focus then returns to the layout node after 10ms — evidence: `frontend/app/tab/vtab.tsx:116-127`
- A single `badge` and the `badges` array are both accepted for compatibility and normalized to one array — evidence: `frontend/app/tab/vtab.tsx:59`
- Hover styling is suppressed while any reorder is in progress (`isReordering`), which stops hover flicker during drag — evidence: `frontend/app/tab/vtab.tsx:166-169`

## Zenterm mapping
- The vertical tab mode is dropped. zenterm's chrome is the fixed two-layer top bar. The rename semantics (commit only on change, revert on empty, refocus the terminal) and validated-color rule carry over to Layer-2 tabs in `zenterm-two-layer-tabbar`.
