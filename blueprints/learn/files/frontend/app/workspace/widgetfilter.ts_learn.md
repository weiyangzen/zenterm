# frontend/app/workspace/widgetfilter.ts
- source_path: `frontend/app/workspace/widgetfilter.ts`
- source_hash: `d1b8fc4630522613fa60abe05a884490fc05ce4a242b376dc01dc1e9076099ac`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
A single pure predicate, `shouldIncludeWidgetForWorkspace(widget, workspaceId)`, that decides whether a widget-config entry appears in the rail for the current workspace. A widget with no `workspaces` array, or an empty one, is global. Otherwise it shows only when the current workspace id is in the list. It has no side effects and no dependencies. Its only caller is `widgets.tsx`. The file exists separately so the predicate can be unit-tested without React.

## How
- Treats a missing or non-array `workspaces` field, or an empty list, as "show everywhere", which keeps old widgets.json files working — evidence: `frontend/app/workspace/widgetfilter.ts:5-6`
- Fails closed when the workspace id is unknown: a scoped widget is hidden if `workspaceId` is null or undefined — evidence: `frontend/app/workspace/widgetfilter.ts:6`
- Matching is exact string membership against workspace OIDs (UUIDs), not names, so renaming a workspace does not break scoping — evidence: `frontend/app/workspace/widgetfilter.ts:6`
- Applied before sorting in the rail, so filtering never disturbs `display:order` — evidence: `frontend/app/workspace/widgets.tsx:382-385`

## Zenterm mapping
- `zenterm-window-shell` keeps a fixed term-first rail, so per-workspace widget scoping is not needed for v1. If it returns, the same fail-closed, id-keyed (not name-keyed) predicate rule carries over, scoped to Layer-1 workspace ids from `zenterm-workspace-model`.
