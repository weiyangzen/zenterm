# frontend/app/store/tab-model.ts
- source_path: `frontend/app/store/tab-model.ts`
- source_hash: `5350a5dd788e10951231a8828f468fc617754f573eefd0ed41a950700f97c9df`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
`TabModel` per tab id: derived `tabAtom`, `tabNumBlocksAtom`, per-key tab meta atoms, a terminal multi-input toggle atom, and a rename callback slot. `getTabModelByTabId` caches models (or stores them in a mock env), `getActiveTabModel` reads `activeTabIdAtom`, and a React context (`TabModelContext`, `useTabModel`, `useTabModelMaybe`) scopes the model to a subtree.

## How
- Models cached per tab id; mock environments get an isolated cache — evidence: `frontend/app/store/tab-model.ts:55`
- Tab object source is pluggable (env WOS vs global WOS) for previews — evidence: `frontend/app/store/tab-model.ts:30`
- Per-key meta atoms memoized on the model — evidence: `frontend/app/store/tab-model.ts:41`
- Hook throws when used outside a provider, surfacing wiring bugs early — evidence: `frontend/app/store/tab-model.ts:84`

## Zenterm mapping
- Tabs are Layer-2 entries in zenterm-workspace-model (tab or git-worktree bound root); multi-input broadcast is a term-view feature keyed by tab. GPUI views receive the tab entity handle directly.
