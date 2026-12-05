# frontend/app/element/input.scss
- source_path: `frontend/app/element/input.scss`
- source_hash: `9e8427ca3b68f1fd69b78795bd75251961e75ed5871cb3a0963615f86eabd94b`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Form input look: full-width 12 px text, form background, 2 px border with 6 px radius, primary-colored border on focus, 75% opacity when disabled, error-colored border on error; `input-group` wrapper with the same border/background that shows the focus color when its inner input is focused, and decoration slots.

## How
- Focus = primary border color — evidence: `frontend/app/element/input.scss:16`
- Error state = error border color — evidence: `frontend/app/element/input.scss:24`

## Zenterm mapping
- Input border/focus/error/disabled values as zenterm-view-api tokens.
