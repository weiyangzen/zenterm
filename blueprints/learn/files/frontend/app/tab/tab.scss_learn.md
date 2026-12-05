# frontend/app/tab/tab.scss
- source_path: `frontend/app/tab/tab.scss`
- source_hash: `2656c1e94b395decc53ce4ac17aa09b0b6a0f44ebf8eb1c18c5f63e4479ae272`
- disposition: replace_redesign → chrome:zenterm-two-layer-tabbar
- depth: what

## What
Styles for the horizontal `.tab`. The tab is absolutely positioned with a default 130px width and a height of 100% minus 3px. It has a 1px by 14px divider, a rounded inner background with a transition, and an `.active` state that raises the background and shows the close button. The name is centered and ellipsized, with a focused outline while being renamed. The close button is a 20px absolutely positioned control, hidden until hover. Sibling-selector rules hide dividers next to hovered or dragged tabs, gated by `body:not(.nohover)` (a code comment explains this prevents a stuck hover while a tab view is not mounted). The `.nohover` active-tab rule keeps the close button visible. An `expandWidthAndFadeIn` keyframe animates new tabs from two-thirds width to full width over 0.1s, using CSS variables set by `tab.tsx`.

## Zenterm mapping
- Becomes `zenterm-view-api::DesignTokens`-driven GPUI styling for Layer-2 tabs: a connected Chrome silhouette with a 6px top radius, 1px hairline dividers at 6-10% opacity, 120ms ease-out transitions that respect Reduce Motion, and close-on-hover. There is no free CSS.
