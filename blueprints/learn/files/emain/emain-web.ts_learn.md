# emain/emain-web.ts
- source_path: `emain/emain-web.ts`
- source_hash: `53c4602553142c8d98f78694d2089ac44323ef2f59cbdc9af9ee9904532d70a7`
- disposition: replace_redesign → chrome:zenterm-window-shell+app:zenterm-desktop
- depth: how

## What
Helpers for backend-driven inspection of web blocks. `getWebContentsByBlockId` asks the active tab renderer (via IPC with a random one-shot response channel) for the webContents id of the `<webview>` belonging to a block. `webGetSelector` runs `querySelector`/`querySelectorAll` inside that webview via `executeJavaScript` and returns outerHTML/innerHTML, used by the `webselector` wsh command.

## How
- Request/response over IPC with a random channel name and a 2 s timeout — evidence: `emain/emain-web.ts:10`
- Code injection into guest pages: the selector is escaped and interpolated into a JS expression executed in the webview — evidence: `emain/emain-web.ts:60`
- Selector escaping handles backslash, quotes and control whitespace before interpolation — evidence: `emain/emain-web.ts:27`

## Zenterm mapping
- Removed: no webview, no `executeJavaScript`, and no wsh command can read web content. Equivalent automation targets terminal scrollback through `zenterm-vt` APIs over 0600 UDS RPC.
