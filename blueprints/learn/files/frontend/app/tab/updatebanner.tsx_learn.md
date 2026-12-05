# frontend/app/tab/updatebanner.tsx
- source_path: `frontend/app/tab/updatebanner.tsx`
- source_hash: `c4cd48da1bfbca06815531ca07226b6631c63ce0f09a2d8ee89638b674dc9a50`
- disposition: replace_redesign → chrome:zenterm-two-layer-tabbar
- depth: how

## What
A small pill at the right of the tab bar, and in the VTabBar header, that reflects the auto-updater status atom. It shows "Update" (clickable, calls `installAppUpdate`), "Downloading" or "Installing", and renders nothing for any other state. It marks itself as a no-drag region so it can be clicked inside the window drag area.

## How
- A status-to-label mapping with a null default hides the pill for idle, checking and error states — evidence: `frontend/app/tab/updatebanner.tsx:18-29`
- Only the `ready` state is actionable: the click handler is attached only then, so clicks during download or install do nothing — evidence: `frontend/app/tab/updatebanner.tsx:44-51`
- `WebkitAppRegion: no-drag` carves a clickable hole in the drag region — evidence: `frontend/app/tab/updatebanner.tsx:53`

## Zenterm mapping
- Optional in `zenterm-two-layer-tabbar` (right edge of Layer 1). If kept, apply the same rule: only a ready state is actionable, and the pill must not swallow window-drag outside its bounds.
