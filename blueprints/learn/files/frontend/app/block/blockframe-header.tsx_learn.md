# frontend/app/block/blockframe-header.tsx
- source_path: `frontend/app/block/blockframe-header.tsx`
- source_hash: `5af2abc6e38dbf5331e5b67036a24d5b8f8d6b1e23707a76f3b87856b7536347`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Block header bar (`BlockFrame_Header`), also the drag handle for layout moves. Left: optional pre-icon button, view icon + name (overridable by `frame:icon`/`frame:title`), or for term headers a compact layout. Middle: connection button (for connection-managing views), durable-session shield flyover, badge icon, and header text elements (`frame:text` overrides view text; arrays render rich header elements; render errors show a copyable warning icon). Right (`HeaderEndIcons`): view-specific buttons, optional split buttons for terms, settings cog (context menu), magnify toggle or "add to layout" for ephemeral blocks, and close. Right-click opens the same context menu (magnify, copy block id, view items, close).

## How
- Header is the layout drag handle except in preview — evidence: `frontend/app/block/blockframe-header.tsx:234`
- Meta overrides win over view-model values for title/icon/text — evidence: `frontend/app/block/blockframe-header.tsx:236`
- Context menu composed of fixed items, view-provided items, then close — evidence: `frontend/app/block/blockframe-header.tsx:59`
- Magnify disabled when the tab has one leaf; after toggling, focus is restored after 50 ms — evidence: `frontend/app/block/blockframe-header.tsx:191`
- Split buttons clone the current block meta (inheriting connection/cwd) or default to a shell term — evidence: `frontend/app/block/blockframe-header.tsx:145`
- Badge shown only for term headers, color from badge or amber default — evidence: `frontend/app/block/blockframe-header.tsx:283`
- Magnify telemetry fires only on the transition into magnified — evidence: `frontend/app/block/blockframe-header.tsx:240`
- Header contains no focused/unfocused styling of its own; inactive state is not dimmed in WaveTerm — evidence: `frontend/app/block/blockframe-header.tsx:251`

## Zenterm mapping
- zenterm-window-shell header: `local · ~/path` connection + cwd path (from zenterm-cwd), badge, durable shield, magnify/close; brighter path text when active and the whole header at `60%` opacity when inactive (a zenterm addition — WaveTerm only colors the border).
- Split actions inherit Hot-CWD and connection via zenterm-cwd rather than copying raw meta. Telemetry dropped.
