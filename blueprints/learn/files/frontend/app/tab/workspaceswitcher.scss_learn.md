# frontend/app/tab/workspaceswitcher.scss
- source_path: `frontend/app/tab/workspaceswitcher.scss`
- source_hash: `45b5f84ebc1ee90760b196469df4d8ab0b6a03b3f0f9c173c498096bba7283b5`
- disposition: replace_redesign → chrome:zenterm-two-layer-tabbar
- depth: what

## What
Styles for the workspace switcher. The button is a 22px pill with 12px padding showing only a 15px workspace icon on a 10%-text-color background, so the only chrome footprint of all workspaces is one small icon. The popover content is 256px wide with rounded corners and a modal shadow. Inside it the scrollable list is capped at a 400px max height, followed by a title row, an actions footer with a separator, and the expandable menu rows. The current workspace row is highlighted through `--workspace-color`, and edit and window icons sit on the right. These styles make concrete how workspaces are compressed into one icon plus a hidden list.

## Zenterm mapping
- Replaced by the `zenterm-two-layer-tabbar` Layer-1 strip (34px). Every workspace is a visible Chrome-like tab with an accent dot, alias and `!N` badge, overflowing horizontally. No popover is needed for the common switch path.
