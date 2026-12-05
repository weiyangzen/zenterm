# frontend/app/element/emojibutton.tsx
- source_path: `frontend/app/element/emojibutton.tsx`
- source_hash: `491db99a075392d28d7c0e3a3ee9786486c670bef808829f3adc218566dabb74`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`EmojiButton`: toggle-style reaction button showing an emoji or icon, styled with accent colors when clicked, and playing a 600 ms "fly-up" copy of the content when it transitions to clicked (unless suppressed). Used for feedback/reaction UIs (e.g. AI response rating).

## How
- Fly-up animation only on the false→true transition, tracked with a previous-value ref — evidence: `frontend/app/element/emojibutton.tsx:26`
- Animation element auto-removed after 600 ms — evidence: `frontend/app/element/emojibutton.tsx:28`
- Icon takes precedence over emoji when both given — evidence: `frontend/app/element/emojibutton.tsx:33`

## Zenterm mapping
- Dropped: reaction/feedback UI belongs to the AI panel, which zenterm does not ship.
