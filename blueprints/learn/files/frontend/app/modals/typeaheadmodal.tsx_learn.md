# frontend/app/modals/typeaheadmodal.tsx
- source_path: `frontend/app/modals/typeaheadmodal.tsx`
- source_hash: `f59baa79f9b514555f96522e25c50c877d8f1bced9ce1eb5c90cab7592bb7965`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Generic in-block typeahead popover (`TypeAheadModal`): portal into the block element, transparent backdrop, search input with magnifier, and grouped/flat suggestion list with icons, colors and a selected row. Positions itself under the block header aligned to an anchor (e.g. the connection button), clamps width/left within the block, and sizes height to content up to 80% of the block. Exposes a `giveFocus` callback through a ref so the block can route focus into the input. Used by the change-connection picker.

## How
- Portal into the block, not the app root, so the popover is clipped to and moves with its pane — evidence: `frontend/app/modals/typeaheadmodal.tsx:259`
- Height = padding + border + input + sum of item heights, capped at 80% of block height — evidence: `frontend/app/modals/typeaheadmodal.tsx:140`
- Width fixed 300 px, shrunk to fit with 20 px margins; left aligned to the anchor then clamped inside the block — evidence: `frontend/app/modals/typeaheadmodal.tsx:157`
- Top offset equals the block header height — evidence: `frontend/app/modals/typeaheadmodal.tsx:196`
- Focus delegation via a ref-installed `giveFocus` that focuses the input — evidence: `frontend/app/modals/typeaheadmodal.tsx:182`
- Block size tracked with a 30 ms debounced observer — evidence: `frontend/app/modals/typeaheadmodal.tsx:105`

## Zenterm mapping
- zenterm-window-shell anchored popover element (GPUI `anchored`/deferred overlay) bound to the pane bounds; layout math done at paint time; keyboard navigation handled by GPUI actions.
