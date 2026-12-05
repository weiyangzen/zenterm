# frontend/app/block/block.scss
- source_path: `frontend/app/block/block.scss`
- source_hash: `74fe1b7ad6172d07d42efa2568759fc4100cac94a544cee5e93ddbd4554654b0`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Styles for the block frame. Key rules: block container with rounded corners and clipping; content padding 5 px (removable); zero-size invisible dummy focus input; header with fixed `--header-height`, header font, bottom border and rounded top; view icon and secondary header elements at 0.5–0.7 opacity; magnified/ephemeral blocks get a translucent background with backdrop blur (defaults 0.6 opacity, 10 px blur, overridable by CSS variables); connection-status overlay floating under the header with heavy blur; `block-mask` absolute overlay with a 2 px transparent border that becomes `--accent-color` when the block is focused, and a 10%-alpha border when the block is alone or a preview; layout-mode mask shows a big number on a 50% background.

## How
- Focus ring = 2 px accent border on the mask overlay of the focused block — evidence: `frontend/app/block/block.scss:435`
- Single-block / preview focus is downgraded to a 10%-alpha border — evidence: `frontend/app/block/block.scss:440`
- Mask is pointer-transparent except when showing numbers/highlight — evidence: `frontend/app/block/block.scss:400`
- Magnified/ephemeral translucency + blur — evidence: `frontend/app/block/block.scss:278`
- No header dimming rule for unfocused blocks exists — evidence: `frontend/app/block/block.scss:77`

## Zenterm mapping
- Translated into zenterm-view-api design tokens consumed by zenterm-window-shell: `1.5 px` accent focus ring, hairline dividers at 6–10%, inactive header opacity `60%`, magnify/ephemeral frosted overlay respecting Reduce Motion. No CSS.
