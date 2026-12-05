# frontend/app/tab/tabbar.scss
- source_path: `frontend/app/tab/tabbar.scss`
- source_hash: `fe9718a6f0cc411250170477ff3058b3a5d740fdcfc8ad8f7bcd95ba12bc2cc3`
- disposition: replace_redesign → chrome:zenterm-two-layer-tabbar
- depth: what

## What
Styles for `.tab-bar-wrapper`, WaveTerm's **single** chrome row. It is a full-width flex row aligned to the bottom, with a 33px height scaled by the inverse zoom factor (`max(33px, 33px * zoomfactor-inv)`), a 20px backdrop blur over a 35% black background, and `-webkit-app-region: drag` on the whole row, with buttons and the inner `.tab-bar` set to no-drag. The tabs wrapper is 26px with a CSS-variable-driven width transition. There is a pinned-tab spacer and an `.add-tab` style, and the OverlayScrollbars theme is customized to a 2px handle. Every chrome element (switcher, tabs, `+`, banner) has to fit in this one 33px row.

## Zenterm mapping
- `zenterm-two-layer-tabbar` splits this into a 34px Layer 1 (macOS NSVisualEffectView frosted vibrancy, aligned with the traffic lights, holding workspaces) and a 30px Layer 2 (a step up in luminance, holding terms and worktrees), about 64px in total. The drag-region and no-drag-carve-out rules, and the thin overflow scroll handle, carry over.
