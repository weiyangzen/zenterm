# frontend/app/block/blockutil.tsx
- source_path: `frontend/app/block/blockutil.tsx`
- source_hash: `23c4afff8a11ebb208855272ef7a2b2a3c01e8bf3f580ce406a77521e519202d`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Helpers for block headers: view → icon/name defaults; a mini markup parser (`processTitleString`) for title strings supporting `<icon:name>`, `<c:color>`/`<color:...>`, `<b>`, `<i>`; header icon rendering with color validation; `useTabBackground` (tab border colors, falling back to the configured background preset); header element renderers for declarative `HeaderElem` arrays (icon button, toggle, input, text, text button, nested div, menu button); `OptMagnifyButton`; and `computeConnColorNum` (cycling 8 connection colors by active connection number).

## How
- Title markup is parsed into React nodes with a tag stack; unknown tags are dropped, so no raw HTML is ever injected — evidence: `frontend/app/block/blockutil.tsx:83`
- Colors must match a strict regex (hex or bare word) before use, blocking CSS injection through meta — evidence: `frontend/app/block/blockutil.tsx:115`
- Same validation for icon colors — evidence: `frontend/app/block/blockutil.tsx:149`
- Tab border colors: direct tab meta wins, else the named background preset — evidence: `frontend/app/block/blockutil.tsx:183`
- Declarative header elements let views describe header UI as data, rendered recursively — evidence: `frontend/app/block/blockutil.tsx:247`
- Preview mode never wires input refs, so previews cannot capture input — evidence: `frontend/app/block/blockutil.tsx:195`
- Connection color index cycles 1..8 by active connection number — evidence: `frontend/app/block/blockutil.tsx:278`

## Zenterm mapping
- Header elements become a typed Rust enum (`HeaderItem`) supplied by `BlockViewFactory` views and drawn by zenterm-window-shell. Title markup, if kept, uses the same allowlist approach (no HTML); color names map to the curated OKLCH palette rather than arbitrary CSS colors.
