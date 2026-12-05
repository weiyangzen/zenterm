# frontend/app/block/connectionbutton.tsx
- source_path: `frontend/app/block/connectionbutton.tsx`
- source_hash: `ddc7d7a6dff50528c7aede7b414ff6c9ce9336757491c868f6d1c9dd64d6f602`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Header connection indicator/button. Shows a laptop icon for local (with `user@host` display name in term headers, or "Git Bash"), or an arrows icon plus connection name for remote, colored by state: per-connection palette color when connected, warning + animated dots while connecting, error + slash on error (tooltip includes error text), grey + slash when disconnected, warning + signal-slash when health is degraded/stalled. Clicking opens the change-connection typeahead. A "wsh not installed" icon appears for connected remotes without wsh.

## How
- State → (color, icon, tooltip) mapping in one precedence chain: connecting, error, disconnected, degraded/stalled — evidence: `frontend/app/block/connectionbutton.tsx:65`
- Connected remotes get a stable color from the active connection number — evidence: `frontend/app/block/connectionbutton.tsx:30`
- Disconnected/error indicated by an overlaid slash toggled via opacity (no layout shift) — evidence: `frontend/app/block/connectionbutton.tsx:127`
- wsh-missing warning shown only for connected non-local connections — evidence: `frontend/app/block/connectionbutton.tsx:106`
- Click opens the typeahead by flipping a per-block atom — evidence: `frontend/app/block/connectionbutton.tsx:34`

## Zenterm mapping
- zenterm-window-shell header connection chip fed by zenterm-conn status (connecting / connected / degraded / stalled / error / host-key-mismatch). Add a distinct hard-fail state for `known_hosts` mismatch; never show raw secrets in tooltips.
