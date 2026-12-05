# frontend/app/element/magnify.tsx
- source_path: `frontend/app/element/magnify.tsx`
- source_hash: `01a8389e2c1e02403218a927ce13e0f503230ffc4f01ea3ae85f701bfdeae010`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`MagnifyIcon`: renders the magnify SVG asset inside a wrapper whose `enabled` class drives an animated state change (arrows rotate between "expand" and "collapse"). Used by the block header magnify toggle (`OptMagnifyButton`).

## How
- State expressed purely by an `enabled` class; animation lives in CSS — evidence: `frontend/app/element/magnify.tsx:14`

## Zenterm mapping
- zenterm-window-shell header magnify icon (`Cmd+M`) drawn as a vector icon with a short rotation transition disabled under Reduce Motion.
