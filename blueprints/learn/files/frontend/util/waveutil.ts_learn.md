# frontend/util/waveutil.ts
- source_path: `frontend/util/waveutil.ts`
- source_hash: `7b02386b6b2a0b4aab48a1bc4b84b4df60ee6035a53853230f1b47b12ccfb3cb`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Background and URI helpers. `processBackgroundUrls(cssText)` parses a user/config-supplied CSS
`background` value with css-tree, rewrites local file references (absolute paths, `~/`, Windows drive
paths, `file:///`) into authenticated stream URLs on the local web server, permits http/https/data URLs,
and rejects any other scheme (returns null). `computeBgStyleFromMeta` turns background meta (`bg`,
`bg:opacity`, `bg:blendmode`) into a React style object; `formatRemoteUri` builds `wsh://<conn>/<path>`.
Used by `app-bg.tsx` and block frames for tab/block backgrounds.

## How
- Sanitisation by parsing, not regex: the value is parsed into a CSS AST and every `url()` node is visited — evidence: `frontend/util/waveutil.ts:29`
- Scheme allow-list: http, https and data pass; relative `file://` is rejected; anything else marks the whole value unsafe — evidence: `frontend/util/waveutil.ts:58`
- Local paths are rewritten to go through the backend stream endpoint, so the renderer never loads `file://` directly — evidence: `frontend/util/waveutil.ts:11`
- Any unsafe URL invalidates the entire background (fail-closed) — evidence: `frontend/util/waveutil.ts:62`
- Errors in processing are caught and yield no background rather than breaking render — evidence: `frontend/util/waveutil.ts:86`
- Remaining exposure: remote http(s) backgrounds are allowed, i.e. config can cause outbound fetches — evidence: `frontend/util/waveutil.ts:34`

## Zenterm mapping
- Dropped: zenterm does not accept arbitrary CSS backgrounds; window surfaces come from `DesignTokens` + native vibrancy in `zenterm-window-shell`, eliminating the CSS-injection and remote-image-fetch surface instead of sanitising it.
- `wsh://` remote addressing maps to `zenterm-fs` connection-qualified paths (`(connection, path)` tuples), shared with the hot-CWD bus.
