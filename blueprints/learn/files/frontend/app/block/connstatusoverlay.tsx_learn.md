# frontend/app/block/connstatusoverlay.tsx
- source_path: `frontend/app/block/connstatusoverlay.tsx`
- source_hash: `b4353686a945017f701ad216b7e9da52476017590e7156fb5c5a8df4a4383c24`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Floating banner under a block header for connection problems. Variants: (1) stalled connection — warning with "no activity for N" elapsed time (ticks every second) and a Disconnect button; (2) disconnected/connecting/error — status text, optional scrollable error details with copy button (only when wide enough), Reconnect button; (3) wsh error — message, "always disable wsh" (writes `conn:wshenabled=false` to connection config) and dismiss. Hidden while connected and healthy, in layout mode, or while the connection modal is open. Responsive to its own width.

## How
- Visibility rule: show for wsh error or stalled; otherwise hide in layout mode, when connected, or when the conn modal is open — evidence: `frontend/app/block/connstatusoverlay.tsx:220`
- Error details shown only when the overlay is at least 250 px wide and status is error — evidence: `frontend/app/block/connstatusoverlay.tsx:137`
- Reconnect calls connect with a 60 s timeout tagged with the block id for logs — evidence: `frontend/app/block/connstatusoverlay.tsx:143`
- Disabling wsh persists into connection config rather than block meta — evidence: `frontend/app/block/connstatusoverlay.tsx:152`
- Stalled elapsed time humanized (s, m, h+m, "more than a day") — evidence: `frontend/app/block/connstatusoverlay.tsx:17`
- Compact icon-only buttons under 350 px — evidence: `frontend/app/block/connstatusoverlay.tsx:185`

## Zenterm mapping
- zenterm-window-shell pane overlay driven by zenterm-conn status: stalled/disconnected/error banners with Reconnect/Disconnect. Host-key mismatch is a non-dismissable hard error with fingerprint shown (no "reconnect anyway"). Remote helper (`zenterm-sh`) install failure maps to the wsh-error variant.
