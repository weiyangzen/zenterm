# frontend/app/element/emojipalette.tsx
- source_path: `frontend/app/element/emojipalette.tsx`
- source_hash: `60d49a901e9468254f10fde86190b147f277e12e91cef0405dbf505d8ae1224a`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
`EmojiPalette`: a popover (ghost grey trigger button) containing a search input and a grid of emojis from a hard-coded list of ~200 named emojis; typing filters by name substring, clicking an emoji calls `onSelect`. Used for picking tab/workspace icons or reactions.

## How
- Static in-file emoji list with names used as search keys — evidence: `frontend/app/element/emojipalette.tsx:15`
- Case-insensitive filter by lowercasing the search term and substring match on name — evidence: `frontend/app/element/emojipalette.tsx:233`
- Built from shared Popover and Input primitives — evidence: `frontend/app/element/emojipalette.tsx:237`

## Zenterm mapping
- Dropped: workspace accents use the curated six-color palette (Sage, Cobalt, Amber, Orchid, Teal, Coral); the OS emoji picker is available in any text field.
