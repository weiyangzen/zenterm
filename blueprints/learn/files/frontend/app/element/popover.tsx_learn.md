# frontend/app/element/popover.tsx
- source_path: `frontend/app/element/popover.tsx`
- source_hash: `10161d3fa4f43cc93f66a8d22265b225dfba0c6d61bafe5a5235b05e0186bc70`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Compound click-to-open popover built on floating-ui: `Popover` (state, positioning, click + dismiss interactions), `PopoverButton` (trigger; receives active state and reference props) and `PopoverContent` (rendered in a floating portal only when open). Supports placement (default bottom-start), offset (default 3), extra middleware and an `onDismiss` callback. Used by the emoji palette and other small pickers.

## How
- Children are identified by component type and cloned with injected refs/props (compound component pattern) — evidence: `frontend/app/element/popover.tsx:86`
- Content is not mounted at all while closed — evidence: `frontend/app/element/popover.tsx:96`
- Click toggles, outside click / Escape dismiss via floating-ui interactions — evidence: `frontend/app/element/popover.tsx:80`
- `onDismiss` fires only on close transitions — evidence: `frontend/app/element/popover.tsx:60`
- Position auto-updates while mounted — evidence: `frontend/app/element/popover.tsx:77`

## Zenterm mapping
- GPUI `anchored` + deferred overlay popover in zenterm-window-shell with click-outside/Escape dismissal; content built lazily only when open.
