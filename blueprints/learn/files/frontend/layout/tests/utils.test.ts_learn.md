# frontend/layout/tests/utils.test.ts
- source_path: `frontend/layout/tests/utils.test.ts`
- source_hash: `838a9074010ba0c0b913447d60dd04739f32c762f386d8194663827c0eba2691`
- disposition: port_p0 → plt:zenterm-layout
- depth: what

## What
Vitest suite for geometry helpers. `determineDropDirection` is exercised on a fixed rect with points in each inner quadrant, each outer edge band, two points in the center fifth (Center), and one ambiguous point that must yield undefined. `reverseFlexDirection` checks the row/column toggle. Acts as the executable spec of the drop-zone partition.

## Zenterm mapping
- Becomes a table-driven test for `zenterm-layout::geometry::drop_direction` with the same coordinates, plus a property test that every in-rect point off the diagonals maps to exactly one direction.
