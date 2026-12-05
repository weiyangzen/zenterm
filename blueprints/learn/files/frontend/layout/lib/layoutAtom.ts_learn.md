# frontend/layout/lib/layoutAtom.ts
- source_path: `frontend/layout/lib/layoutAtom.ts`
- source_hash: `831844245305edd410e1e674b3cb02d878d8bef9f92b4c1da36129b6597fcace`
- disposition: port_p0 → plt:zenterm-layout
- depth: how

## What
Single helper `getLayoutStateAtomFromTab`: given a tab atom, reads the tab's `layoutstate` id and returns the WOS (wave object store) atom for the `layout` object. This bridges a Tab record to its persisted `LayoutState` (rootnode, focusednodeid, magnifiednodeid, leaforder, pendingbackendactions) synced from wavesrv. Returns undefined if the tab is not loaded yet.

## How
- Indirection by object reference: a Tab does not embed its layout; it stores an id and the layout is a separate WOS object of type `layout`, so frequent layout writes never rewrite the tab record — evidence: `frontend/layout/lib/layoutAtom.ts:10`
- Reactive lookup: the returned atom is the shared cached WOS atom, so subscribers see backend pushes (used to trigger `onBackendUpdate`) — evidence: `frontend/layout/lib/layoutAtom.ts:11`
- Missing-tab tolerance: early return when tab data is absent instead of throwing — evidence: `frontend/layout/lib/layoutAtom.ts:9`

## Zenterm mapping
- `zenterm-store` persists `LayoutState` as its own row keyed by tab id (0600 SQLite WAL); `zenterm-layout` takes and returns plain `LayoutState` values and never touches storage or reactive atoms.
