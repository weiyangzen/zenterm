# frontend/app/element/flyoutmenu.scss
- source_path: `frontend/app/element/flyoutmenu.scss`
- source_hash: `af00b35d6cf0e37042e6647e9423a5ef71a9685827b7409fcadd3450bed95e32`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Flyout menu look: absolute panel (z-index 1000), 125–400 px wide, 2 px padding, 4 px radius, 15%-white hairline border, #212121 background and soft shadow; menu items are 12 px text rows with 4/6 px padding, 2 px radius, ellipsized labels and hover highlight, plus submenu chevrons.

## How
- Width clamped between 125 and 400 px — evidence: `frontend/app/element/flyoutmenu.scss:8`
- Labels truncated with ellipsis — evidence: `frontend/app/element/flyoutmenu.scss:36`

## Zenterm mapping
- Native menus need no styling; in-window popup menus reuse the popover surface tokens.
