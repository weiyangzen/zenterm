# frontend/app/asset/dots-anim-4.svg
- source_path: `frontend/app/asset/dots-anim-4.svg`
- source_hash: `b512524d86db7c4555017ce6f33414e05225e93ab2e03e803da86e595dded6c9`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
12x12 three-dot loading indicator with an embedded `<style>` block: each circle loops opacity
0.4 -> 1 and scale 0.75 -> 1 over 0.8 s with staggered negative delays, producing a travelling pulse.
Used by `frontend/app/block/connectionbutton.tsx` as the "Connecting to <conn>" icon in block headers,
tinted with the warning fill. Because the animation lives inside the SVG, the app's reduced-motion
class (which only targets transitions) does not stop it.

## Zenterm mapping
- Replaced by a GPUI-drawn pulse in pane headers (`zenterm-window-shell`) using the `DesignTokens` warning colour; it honours OS Reduce Motion (static dot when enabled), which the SVG version did not.
