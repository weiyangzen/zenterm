# frontend/layout/lib/utils.ts
- source_path: `frontend/layout/lib/utils.ts`
- source_hash: `4dfbdc8647b2c1ed99ad8490acf1054a6f7ec4b3cd3e0a61a790872cfcfdaa1f`
- disposition: port_p0 → plt:zenterm-layout
- depth: how

## What
Pure geometry helpers: `reverseFlexDirection` (row <-> column), `determineDropDirection` (cursor point inside a node rect -> one of 9 `DropDirection`s), `setTransform` (rect -> absolute CSS translate3d style with optional rounding and z-index), `getCenter`, and `navigateDirectionToOffset` (arrow direction -> unit vector). Stateless; used by the tree ops, the model, and the drop overlay.

## How
- Center zone: a point inside the middle fifth on both axes (2/5..3/5) returns `Center`, which the tree turns into a swap — evidence: `frontend/layout/lib/utils.ts:24`
- Quadrant by diagonals: the rect is cut by its two diagonals; the signs of two cross-product expressions pick Top/Right/Bottom/Left, and a point exactly on a diagonal yields undefined — evidence: `frontend/layout/lib/utils.ts:31`
- Outer band: within the outer fifth near any edge, 4 is added to produce the `OuterX` variant (insert at the grandparent level instead of beside the node) — evidence: `frontend/layout/lib/utils.ts:54`
- Points outside the rect return undefined, so the caller clears the pending action — evidence: `frontend/layout/lib/utils.ts:21`
- Pixel snapping: positions floor and sizes ceil so adjacent tiles never leave sub-pixel seams; translate3d keeps motion on the compositor — evidence: `frontend/layout/lib/utils.ts:68`
- Encoding depends on enum numeric order (Top=0..Left=3, Outer variants = +4, Center = 8) — evidence: `frontend/layout/lib/types.ts:29`

## Zenterm mapping
- `zenterm-layout::geometry` ports `drop_direction(rect, point) -> Option<DropDirection>` exactly (center fifth, diagonal quadrant, outer-fifth band) as a pure function with property tests mirroring `tests/utils.test.ts`; pixel snapping happens in `zenterm-window-shell` at the GPUI scale factor.
