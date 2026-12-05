# frontend/app/waveenv/mockboundary.tsx
- source_path: `frontend/app/waveenv/mockboundary.tsx`
- source_hash: `ad240626974d24eae382c8dedc8e75a815175d775bb8172c1a00699eaa8d7864`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`MockBoundary` renders `fallback` instead of `children` when the current window type is "preview"
(the component-preview server), letting components that cannot run against the mock environment
(e.g. they need a live terminal or backend) be swapped for a placeholder. In this revision no other
frontend file imports it; it is infrastructure for the preview/mocking effort alongside `WaveEnv`.

## How
- Decision is based on a window-type flag that is set once at startup and never changes, so the branch is stable for the component's lifetime — evidence: `frontend/app/store/windowtype.ts:4`
- Boundary is a plain conditional render with no state or effects (zero cost in production tab windows) — evidence: `frontend/app/waveenv/mockboundary.tsx:13`

## Zenterm mapping
- Dropped. Zenterm has no preview server; visual states are rendered headlessly by GPUI golden-screenshot tests (`CHR-004`) using mock `BlockViewFactory` stubs, so live-only views are substituted at the factory level rather than with a runtime boundary component.
