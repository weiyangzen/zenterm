# frontend/app/modals/typeaheadmodal.scss
- source_path: `frontend/app/modals/typeaheadmodal.scss`
- source_hash: `b985ea00faef26b73039f9412484d8438197f361e8e4952c76c91cad839a7328`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Styles for the typeahead popover: absolutely positioned transparent backdrop and popover layered with dedicated z-index tokens, 6 px radius with modal border token, borderless input row with a hairline separator below when suggestions exist, scrollable suggestion list with 4 px-rounded rows, highlighted selected row and hover state for non-selected rows, group headers and icon slots.

## How
- Popover and backdrop are absolute (relative to the block), not fixed — evidence: `frontend/app/modals/typeaheadmodal.scss:15`
- Selected row has its own style distinct from hover — evidence: `frontend/app/modals/typeaheadmodal.scss:88`

## Zenterm mapping
- Popover radius, hairline separators and selection highlight become zenterm-view-api design tokens used by the connection picker in zenterm-window-shell.
