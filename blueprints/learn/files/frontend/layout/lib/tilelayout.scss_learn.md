# frontend/layout/lib/tilelayout.scss
- source_path: `frontend/layout/lib/tilelayout.scss`
- source_hash: `52beefd20ade75e69ac21ede67882b9ddec7eb7a98218b8c4091747b4822f0ef`
- disposition: port_p0 → plt:zenterm-layout
- depth: what

## What
Stylesheet for the tiling canvas. Defines three stacked absolutely-positioned layers inside `.tile-layout`: `.display-container` (real tiles), `.placeholder-container` (drop preview), and `.overlay-container` (invisible drop targets), each with its own z-index CSS variable. Styles `.resize-handle` with a centered `.line` that highlights on hover/drag, `.tile-node` / `.tile-leaf` / `.tile-preview` for tiles and drag previews, and `.magnified-node-backdrop` / `.ephemeral-node-backdrop` blur backdrops. Transform and size transitions are enabled only under the `.animate` class (duration from `--animation-time-s`); gaps come from `--gap-size-px`.

## Zenterm mapping
- `zenterm-window-shell` paints the same layer order in GPUI (tiles, drop preview, resize hit zones, magnify/ephemeral dim backdrop) using `zenterm-view-api` design tokens; animation is suppressed under macOS Reduce Motion. No CSS.
