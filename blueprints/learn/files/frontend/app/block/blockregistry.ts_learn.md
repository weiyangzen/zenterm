# frontend/app/block/blockregistry.ts
- source_path: `frontend/app/block/blockregistry.ts`
- source_hash: `9dff70cfe855eb89c906d93ded74e00ebd7bcb42d35b794f540d130925e13bb4`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Static registry mapping a block's `view` meta string to a ViewModel class: `term`, `preview`, `web`, `waveai`, `cpuplot`/`sysinfo`, `vdom`, `tips`, `help`, `launcher`, `tsunami`, `aifilediff`, `waveconfig`, `processviewer`. `makeViewModel(blockId, view, nodeModel, tabModel, waveEnv)` instantiates the class or falls back to a minimal default view model (icon/name only, no component) for unknown views.

## How
- Open-ended dispatch by string key; unknown views degrade to a placeholder model instead of failing — evidence: `frontend/app/block/blockregistry.ts:58`
- Uniform constructor contract `{blockId, nodeModel, tabModel, waveEnv}` for every view — evidence: `frontend/app/block/blockregistry.ts:60`
- Aliasing: two view names share one model (`cpuplot` and `sysinfo`) — evidence: `frontend/app/block/blockregistry.ts:28`
- Default model derives icon/name from the view string helpers — evidence: `frontend/app/block/blockregistry.ts:42`

## Zenterm mapping
- Direct ancestor of zenterm-view-api `BlockViewFactory`: zenterm-desktop registers factories (`term` from zenterm-term-view, `files` from zenterm-files-view, optional `sysinfo`/`processes`) keyed by view name; the shell never imports leaf crates. `web`, `waveai`, `vdom`, `tsunami`, `aifilediff` are dropped (zero JS/WebView). Unknown views render a native placeholder.
