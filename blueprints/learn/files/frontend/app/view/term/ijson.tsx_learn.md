# frontend/app/view/term/ijson.tsx
- source_path: `frontend/app/view/term/ijson.tsx`
- source_hash: `bdebb3473fc545d261df23553a85a16da6f69d3e375536b081518eecbbe0e8bf`
- disposition: port_p0 → term:zenterm-vt+zenterm-term-view
- depth: how

## What
Experimental "interactive JSON" renderer: converts a tree of `{tag, props, children}` nodes into React elements inside an iframe (`react-frame-component`). A fixed tag whitelist (div, span, headings, lists, a, img, form controls) maps to a generic HTML component; unknown tags render a placeholder. Event handler props are replaced with logging stubs. Appears to be a prototype for program-driven rich output in terminals.

## How
- Tag allowlist: only registered tags render; anything else becomes an "Unknown tag" div — evidence: `frontend/app/view/term/ijson.tsx:27`
- Event props (`on*`) never pass through; they are replaced by a stub that only logs — evidence: `frontend/app/view/term/ijson.tsx:38`
- Other props are passed verbatim (so `href`/`src` on `a`/`img` are not filtered) — evidence: `frontend/app/view/term/ijson.tsx:43`
- Rendering is isolated in an iframe frame to contain styles — evidence: `frontend/app/view/term/ijson.tsx:87`

## Zenterm mapping
- Dropped: zenterm executes no program-supplied markup (zero HTML/JS). Rich terminal output is limited to VT features and OSC 8 links through the `zenterm-vt` allowlist.
