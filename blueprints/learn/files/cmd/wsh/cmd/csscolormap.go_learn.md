# cmd/wsh/cmd/csscolormap.go
- source_path: `cmd/wsh/cmd/csscolormap.go`
- source_hash: `3805974ab448e9a4ed49a404411642c343bfe874816352d694980acb6cb33736`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
Static lookup table of the CSS named colors (lowercase name to `true`). Its only consumer is `wsh setbg`, which uses it to decide whether a bare word argument is a CSS color name and to validate color input before writing tab/block background meta. It has no logic and no side effects. It is a package-level map built at init.

## How
- A set modeled as a map from string to bool, giving O(1) membership checks — evidence: `cmd/wsh/cmd/csscolormap.go:6`
- Callers lowercase input before lookup, so the table stores only lowercase keys — evidence: `cmd/wsh/cmd/wshcmd-setbg.go:85`
- Used to tell a color name from an image path or URL when parsing `setbg` arguments — evidence: `cmd/wsh/cmd/wshcmd-setbg.go:148`

## Zenterm mapping
- If `zt setbg` survives (low priority), color parsing uses a small `const` phf/sorted-slice table or the `csscolorparser` crate behind a feature flag, and the GPUI theme layer validates colors server-side so no CSS string reaches a renderer.
