# frontend/app/modals/conntypeahead.tsx
- source_path: `frontend/app/modals/conntypeahead.tsx`
- source_hash: `14565d92b9128b2e8e9c1dce4ceeef2596870bc09a87c0fcc918d2043e32b882`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`ChangeConnectionBlockModal`: the per-block connection picker opened from the header connection button. On open it fetches SSH connections (`ConnListCommand`) and WSL distros (`WslListCommand`, failures silent), then builds grouped suggestions from the typed filter: reconnect item, Local group (local host, Git Bash, WSL), Remote group (with per-connection color and status), disconnect item, "edit connections" (opens `connections.json` in a config block), and "<typed> (New Connection)". Selecting changes the block's `connection` meta (resetting `cmd:cwd` and moving `file` to `~`), then calls `ConnEnsureCommand`. Keyboard: Enter selects, Escape closes, arrows move.

## How
- Filtering by substring plus config flags: hidden connections removed, non-wsh connections removed when the view requires wsh — evidence: `frontend/app/modals/conntypeahead.tsx:34`
- Ordering by `display:order` config — evidence: `frontend/app/modals/conntypeahead.tsx:46`
- Free-text new connection offered only when the name matches no existing entry — evidence: `frontend/app/modals/conntypeahead.tsx:268`
- Switching connection resets cwd and repoints file to home before ensuring the connection — evidence: `frontend/app/modals/conntypeahead.tsx:360`
- Connect is attempted after meta change with a 60 s timeout; failures only logged (host-key/password prompts come back as `userinput` modals) — evidence: `frontend/app/modals/conntypeahead.tsx:366`
- Lists fetched only while open with 2 s timeouts and cleared on close — evidence: `frontend/app/modals/conntypeahead.tsx:328`
- Row index clamped when the filtered list shrinks — evidence: `frontend/app/modals/conntypeahead.tsx:468`
- Focus returns to the block after close via a delayed global refocus — evidence: `frontend/app/modals/conntypeahead.tsx:449`

## Zenterm mapping
- zenterm-window-shell connection picker over zenterm-conn's host list (from `~/.ssh/config` + zenterm-config), with the same groups, ordering and hidden flags. New free-text hosts go through strict `known_hosts` TOFU (native dialog) before any session starts; agent forwarding off by default.
- Switching a pane's connection updates zenterm-cwd (Hot-CWD resets to remote home) so a following `files` view re-syncs.
