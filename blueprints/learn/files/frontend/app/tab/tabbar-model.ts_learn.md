# frontend/app/tab/tabbar-model.ts
- source_path: `frontend/app/tab/tabbar-model.ts`
- source_hash: `d535278e3b60923f7ad69e5fe9fcfb65bfe8167fb4df8073ccaf1ce524cc6d56`
- disposition: replace_redesign → chrome:zenterm-two-layer-tabbar
- depth: how

## What
An empty lazy singleton class, `TabBarModel`, with a private constructor and `getInstance()`. It holds no state and no methods. It is a placeholder for future tab-bar-wide state, and all real tab-bar state currently lives in `TabBar` component state and refs. Nothing depends on it in a meaningful way.

## How
- A private constructor plus a static `getInstance` enforce one instance per renderer, the same pattern as `WorkspaceLayoutModel` — evidence: `frontend/app/tab/tabbar-model.ts:7-14`
- No fields or behaviour: the drag, width and scroll state of the strip stays inside the React component — evidence: `frontend/app/tab/tabbar-model.ts:4-15`

## Zenterm mapping
- `zenterm-two-layer-tabbar` gets a real model entity (Layer-1 and Layer-2 selection, drag state, overflow offset) backed by `zenterm-workspace-model`, instead of state living in view code.
