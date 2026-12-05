# frontend/util/focusutil.ts
- source_path: `frontend/util/focusutil.ts`
- source_hash: `4534a998e586bc8c3a63bf96002e8a414f0e58e862336ea0bfed7c237f0ac645`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
DOM helpers for mapping browser focus/selection back to Wave blocks: `findBlockId` walks ancestors for a
`data-blockid` attribute; `focusedBlockId` returns the block owning the active element or, failing
that, the block containing a non-collapsed text selection; `hasSelection` reports a non-empty
selection; `getElemAsStr` renders an element as `tag#id.class [blockid8]` for focus debug logs.
Used by the key model and focus manager to decide which block receives commands.

## How
- Block identity is recovered from the DOM by ancestor walk on a data attribute, i.e. the DOM tree is the source of truth for "which block is focused" — evidence: `frontend/util/focusutil.ts:9`
- Two-signal focus resolution: active element first, then the anchor of a live text selection (so selecting text in a non-focusable view still targets that block) — evidence: `frontend/util/focusutil.ts:56`
- Text nodes are normalised to their parent element before lookup — evidence: `frontend/util/focusutil.ts:59`
- Debug formatter truncates block ids to 8 chars for readable logs — evidence: `frontend/util/focusutil.ts:38`

## Zenterm mapping
- Focus is explicit state, not inferred from the DOM: `zenterm-layout` keeps the focused node and a focus stack (`focused_node_id_stack`), and GPUI `FocusHandle`s map one-to-one to panes in `zenterm-window-shell`.
- The same focus stack feeds `zenterm-cwd::HotCwdResolver` (focused term first, then MRU term), so files-follow never depends on DOM selection heuristics.
