# frontend/app/workspace/widgetfilter.test.ts
- source_path: `frontend/app/workspace/widgetfilter.test.ts`
- source_hash: `880f51d61259d2b3edf152c09c00c328e726e983a7f713c437d8b681bfac22a5`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
A vitest unit test for `shouldIncludeWidgetForWorkspace`. Case 1: widgets with a missing or empty `workspaces` list are included for any workspace id. Case 2: scoped widgets are included only for listed ids, excluded for unlisted ids, and excluded when the workspace id is null (the fail-closed path). The file has no fixtures beyond inline minimal `blockdef: { meta: {} }` objects and no side effects. It documents the contract that missing scope means global and an unknown workspace hides scoped widgets.

## Zenterm mapping
- If per-workspace rail scoping is reintroduced in `zenterm-window-shell`, carry these three cases over as Rust unit tests (global, listed or unlisted, unknown id fails closed).
