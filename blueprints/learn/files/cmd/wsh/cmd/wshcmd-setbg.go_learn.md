# cmd/wsh/cmd/wshcmd-setbg.go
- source_path: `cmd/wsh/cmd/wshcmd-setbg.go`
- source_hash: `ae5021d68c0878424cfc4e49519f1d0b415d399db1a59f96656192f60cf8fe29`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh setbg [--opacity f] [--tile|--center [--size s]] [--clear] [--print] [--border-color c] [--active-border-color c] (image-path|#hex|css-name)` sets a tab's (default ref `tab`) background and frame border colors through meta. It validates hex (`#RRGGBB`/`#RRGGBBAA`) and CSS names (via `csscolormap.go`). Image paths are home-expanded, absolutized and stat'ed, then accepted only if the detected MIME type is jpeg/png/gif/webp/svg, and turned into a CSS `url('...')` background string with tile, center or cover placement. Setting a background first clears the `bg:*` namespace and the legacy `tab:background`. `--print` shows the meta without applying it.
Risks: the `--size` flag and the path are interpolated into a CSS string. Only single quotes are escaped, so crafted values can inject CSS. The image path is a path on the caller's host, which is meaningless to a GUI on another machine when run remotely.

## How
- Background meta is replaced by namespace (`bg:*` = true clears all `bg:` keys before applying new ones) — evidence: `cmd/wsh/cmd/wshcmd-setbg.go:132`
- Opacity-only, clear-only and border-only invocations are supported without a positional argument, using `Changed` detection — evidence: `cmd/wsh/cmd/wshcmd-setbg.go:115`
- Strict hex validation: length 6 or 8 after `#`, and it must decode as hex — evidence: `cmd/wsh/cmd/wshcmd-setbg.go:71`
- MIME sniffing gates image files (not just the extension) — evidence: `cmd/wsh/cmd/wshcmd-setbg.go:166`
- The CSS string is built by interpolation with minimal escaping (an injection surface) — evidence: `cmd/wsh/cmd/wshcmd-setbg.go:176`
- Tile and center are mutually exclusive, enforced by the flag library — evidence: `cmd/wsh/cmd/wshcmd-setbg.go:63`

## Zenterm mapping
- Low priority. If ported, `zt setbg` sends a typed `Background{Color(Rgba) | Image{path, fit, opacity}}` and the GPUI renderer draws it natively. No CSS strings exist, so injection is impossible. Image paths must be local and are read and decoded by the app with size limits; remote `zt` cannot set image backgrounds.
