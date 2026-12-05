# frontend/app/tab/workspaceeditor.scss
- source_path: `frontend/app/tab/workspaceeditor.scss`
- source_hash: `733ddbbbec03690e3b4e9a3f1c5562fb6d1d8aa0bdcc558be52f02895a43fe63`
- disposition: replace_redesign → chrome:zenterm-two-layer-tabbar
- depth: what

## What
Styles for `.workspace-editor` inside the switcher popover. The input has vertical margins. `.color-selector` is an auto-fit grid of fixed 15px circles with an 18.5px gap and a bottom border separator, and the selected circle gets an outward ring drawn by a `:before` pseudo-element offset by 3px. `.icon-selector` is a matching grid of icon items with hover and selected states, and there is a centered wrapper for the delete button. It is purely visual.

## Zenterm mapping
- Replaced by a compact GPUI accent picker that uses the OKLCH palette tokens from `zenterm-view-api::DesignTokens`. The selected-ring affordance carries over, and the icon picker is dropped because workspaces are identified by an accent dot plus a folder alias.
