# frontend/app/element/tooltip.tsx
- source_path: `frontend/app/element/tooltip.tsx`
- source_hash: `016427598e5c2ff94690202d76992f32c7d6af9030aba1aed5b5fd8799b03f02`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`Tooltip`: hover tooltip on floating-ui (default placement top, 10 px offset, flip and shift with 12 px padding) rendered in a portal with a 200 ms opacity fade. Supports `forceOpen` (programmatic display that hover cannot close), disabling hover, custom wrapper style, and delayed open/close timers so it does not flash on quick mouse passes.

## How
- Open/visible split with timers gives fade-in/out without unmount flicker — evidence: `frontend/app/element/tooltip.tsx:60`
- `forceOpen` overrides hover: closing via hover is ignored while forced — evidence: `frontend/app/element/tooltip.tsx:52`
- Transitions of `forceOpen` are tracked with a previous-value ref to open/close cleanly — evidence: `frontend/app/element/tooltip.tsx:79`
- Collision handling via flip + shift middleware — evidence: `frontend/app/element/tooltip.tsx:74`
- Hover interaction can be disabled — evidence: `frontend/app/element/tooltip.tsx:114`

## Zenterm mapping
- GPUI tooltip (`tooltip()` on elements) in zenterm-window-shell; used notably for the OSC 8 hover URL tooltip in zenterm-term-view (showing the real target before click-confirm). Fade disabled under Reduce Motion.
