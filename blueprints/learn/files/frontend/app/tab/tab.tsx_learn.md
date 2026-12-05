# frontend/app/tab/tab.tsx
- source_path: `frontend/app/tab/tab.tsx`
- source_hash: `b5b5f9bd3758ca6b859a38b996e928fbb761ea2a865107e40027b10b57d8f648`
- disposition: replace_redesign → chrome:zenterm-two-layer-tabbar
- depth: how

## What
One horizontal tab in the top strip. `TabV` is the presentational component: the name, truncated to 14 code points; inline contentEditable rename on double-click; a badge cluster; a close button; a divider; and a new-tab grow animation. `TabInner`, exported as memoized `Tab`, binds it to data: it subscribes to the Tab wave object (name and `tab:flagcolor` meta), to the tab's badge atom, and to the tab model. It builds the context menu (`buildTabContextMenu`) and persists renames through `UpdateTabNameCommand`. Mousedown starts the parent's drag, and click selects.

## How
- Names are truncated by code points (spread into an array), not UTF-16 units, so emoji and CJK names are not split mid-surrogate — evidence: `frontend/app/tab/tab.tsx:72-74`
- Rename is length-capped while typing: once the name reaches 14 characters, keys other than editing/navigation keys are swallowed unless there is a selection to replace — evidence: `frontend/app/tab/tab.tsx:160-166`
- Rename commits on blur; an empty result reverts to the original name, and Escape restores it — evidence: `frontend/app/tab/tab.tsx:131-159`
- The flag color comes from user-settable meta and is validated by `validateCssColor` before it is used in a style. Invalid values become null, which prevents CSS injection — evidence: `frontend/app/tab/tab.tsx:242-251`
- After renaming, focus goes back to the layout node after 10ms, so typing returns to the terminal — evidence: `frontend/app/tab/tab.tsx:287-292`
- The rename trigger is exposed to external callers (context menu, keybinding) through a callback on the tab model that is registered and unregistered safely — evidence: `frontend/app/tab/tab.tsx:264-272`
- Close-button mousedown stops propagation so pressing close does not start a drag — evidence: `frontend/app/tab/tab.tsx:177-179`

## Zenterm mapping
- The `zenterm-two-layer-tabbar` Layer-2 tab keeps: grapheme-safe truncation and length caps, rename with revert on empty or Escape, validated color tokens (OKLCH palette only, no free CSS strings), close without starting a drag, and focus return to the hot terminal.
- It adds what Wave lacks: a `⎇ branch` pill for worktree tabs, a live CWD chip, and a busy/error dot.
