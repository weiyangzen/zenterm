# frontend/app/asset/workspace.svg
- source_path: `frontend/app/asset/workspace.svg`
- source_hash: `c0b276a126240471265ed9bcea3c476bfda3777627c6dea9880ebf6553f039ea`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
16x16 four-circle "workspace" glyph at 80 % white opacity, rendered by
`frontend/app/tab/workspaceswitcher.tsx` on the workspace-switcher button of Wave's single-row tab bar,
where workspaces are hidden behind a popover.

## Zenterm mapping
- Superseded by the always-visible Layer-1 rail in `zenterm-two-layer-tabbar`: workspaces are 34 px pills with OKLCH accent dots, so a dedicated switcher glyph and popover are unnecessary.
