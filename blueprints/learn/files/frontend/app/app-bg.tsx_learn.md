# frontend/app/app-bg.tsx
- source_path: `frontend/app/app-bg.tsx`
- source_hash: `81dd111b99ad1d9d8557c1a898398eb5115352018ea6100a1d7fb407e224592e`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`AppBackground`: an absolutely positioned, pointer-transparent div behind the whole window that paints
the per-tab background (colour, gradient or image). It resolves the background from the tab's
`tab:background` meta key, looking up a named preset in config when present and otherwise using the
tab's own meta, and converts it to CSS via `computeBgStyleFromMeta` (default opacity 0.5).
On non-macOS platforms with Electron's Window Controls Overlay it also measures the title-bar area and
tells the main process where the native caption buttons sit, so they can be recoloured.
Dependencies: `WaveEnv` (for testable atom access), WOS tab object, `waveutil`, resize observer.

## How
- Background resolution precedence: named config preset referenced by tab meta wins, else raw tab meta — evidence: `frontend/app/app-bg.tsx:26`
- Atom access goes through a narrowed `WaveEnvSubset` type so the component can be rendered with a mock environment in previews/tests — evidence: `frontend/app/app-bg.tsx:14`
- Overlay geometry update is debounced to 30 ms and re-run on resize observer callbacks — evidence: `frontend/app/app-bg.tsx:29`
- Platform gate: Window Controls Overlay sync runs only off-macOS and only when the browser API exists — evidence: `frontend/app/app-bg.tsx:32`
- The layer is non-interactive and placed on the lowest z-index token, so it never steals input — evidence: `frontend/app/app-bg.tsx:58`

## Zenterm mapping
- `zenterm-window-shell` paints the window backdrop natively (macOS `NSVisualEffectView` vibrancy behind Layer 1, stepped surface luminance below) from `DesignTokens`; no arbitrary per-tab CSS background/images (smaller surface, no remote image fetch).
- Caption-button overlay syncing is unnecessary: GPUI owns the title bar and reserves traffic-light insets on the 34 px Layer-1 rail.
