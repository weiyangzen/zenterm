# frontend/app/element/flyoutmenu.tsx
- source_path: `frontend/app/element/flyoutmenu.tsx`
- source_hash: `894e0f426373ca44461a36603be7e29f0213b9aef7b0ec692b3d6d579c3e64a1`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`FlyoutMenu`: in-renderer (non-native) dropdown menu with nested submenus. A trigger child toggles a floating menu (floating-ui, default bottom-start, dismiss on outside click/Escape) rendered in a portal; hovering an item with sub-items opens a `SubMenu` portal positioned beside it, flipping left/up when it would overflow the window. Supports custom `renderMenu`/`renderMenuItem` and reports open state via `onOpenChange`. Used by `MenuButton` and header menus.

## How
- Submenu visibility tracked by hierarchical keys (`0-2-1`); hovering opens the item's chain of ancestors and closes all other branches — evidence: `frontend/app/element/flyoutmenu.tsx:96`
- Submenu placement: right of the item, flipped to the left on right overflow, shifted up on bottom overflow — evidence: `frontend/app/element/flyoutmenu.tsx:66`
- Placement computed after a timeout so the submenu has measurable size; hidden until positioned — evidence: `frontend/app/element/flyoutmenu.tsx:52`
- Item click closes the whole menu before invoking the action — evidence: `frontend/app/element/flyoutmenu.tsx:129`
- Submenus are portaled to `document.body` to escape clipping — evidence: `frontend/app/element/flyoutmenu.tsx:299`

## Zenterm mapping
- Prefer native OS menus (NSMenu via GPUI) for context/dropdown menus in zenterm-window-shell; where an in-window menu is needed, a GPUI popup with the same "close then act" and overflow-flip rules.
