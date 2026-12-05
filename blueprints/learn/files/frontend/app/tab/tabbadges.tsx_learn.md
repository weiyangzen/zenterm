# frontend/app/tab/tabbadges.tsx
- source_path: `frontend/app/tab/tabbadges.tsx`
- source_hash: `f553bfb4dbaa553c13b068422636458b74bf41d3e8c06750c6698a9ed853cc79`
- disposition: replace_redesign → chrome:zenterm-two-layer-tabbar
- depth: how

## What
A presentational component shared by the horizontal `Tab` and the vertical `VTab`. It merges the tab's badges (the shared badge store, fed by block or terminal notifications) with a synthetic flag badge built from the validated flag color, sorts them by priority, and renders the top badge as an icon plus up to two more as 4px colored dots. It is absolutely positioned at the left edge of the tab by default, and callers can override that with a className. It has no side effects.

## How
- The flag is folded into the same priority-sorted list as a priority-0 badge with a per-instance stable uuidv7 id, so a single code path ranks all indicators — evidence: `frontend/app/tab/tabbadges.tsx:19-27`
- Hard visual cap: one icon plus at most two dots (`slice(1, 3)`), which keeps the tab width predictable no matter how many badges exist — evidence: `frontend/app/tab/tabbadges.tsx:31-32`
- Renders nothing when there are no badges, so tabs without state have no reserved space — evidence: `frontend/app/tab/tabbadges.tsx:28-30`
- A missing badge color falls back to amber (`#fbbf24`) — evidence: `frontend/app/tab/tabbadges.tsx:37`

## Zenterm mapping
- `zenterm-two-layer-tabbar` keeps the "one ranked list, capped rendering" rule for Layer-1 `!N` badges (tabular-nums) and Layer-2 busy/error dots. Colors come only from the DesignTokens semantic palette.
