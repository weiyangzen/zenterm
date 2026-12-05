# frontend/util/util.ts
- source_path: `frontend/util/util.ts`
- source_hash: `7b3dfc73e48963ef23fc15867d84d830db1827b2ad4e94ee9fdcfb137249df33`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
The renderer's grab-bag utility module (about 540 lines, imported almost everywhere). Groups:
string/connection predicates (`isBlank`, local/WSL/SSH connection-name classification,
`makeConnRoute`); base64 conversions; numeric clamping (`boundNumber`); structural equality
(`jsonDeepEqual`, `deepCompareReturnPrev` for referential stability); Font Awesome icon class building;
async helpers (`fireAndForget`, synchronous promise-state peeking, `sleep`); jotai helpers (loadable
unwrap, null-safe `useAtomValueSafe`, throttled/debounced atoms); `lazy` memoisation; settings prefix
filtering and `mergeMeta` (namespaced metadata merge with section-clear semantics); grapheme counting;
byte escaping; Tailwind `cn`; data-URL parsing; relative-time formatting; display-order sorting.

## How
- Connection naming convention: blank or `local`/`local:*` is local, `wsl://` is WSL, everything else is SSH — evidence: `frontend/util/util.ts:15`
- Referential stability: a WeakMap keyed by caller returns the previous object when the new value is JSON-equal, preventing needless React re-renders — evidence: `frontend/util/util.ts:71`
- Namespaced metadata merge: a `section:*` key set truthy clears the section and all `section:` sub-keys before applying the update; null values delete keys — evidence: `frontend/util/util.ts:372`
- Prefix scoping for both settings and meta (`key == prefix` or `prefix:`-prefixed) lets views read one namespace, e.g. all `term:` keys — evidence: `frontend/util/util.ts:323`
- Synchronous promise inspection via a WeakMap side table, so render code can show a default until resolution without suspense — evidence: `frontend/util/util.ts:192`
- `lazy` caches the first result forever (ignores later arguments) — evidence: `frontend/util/util.ts:250`
- Grapheme counting constructs a new `Intl.Segmenter` per call, and keyutil calls it per keystroke — evidence: `frontend/util/util.ts:335`
- Errors in fire-and-forget tasks are only console-logged — evidence: `frontend/util/util.ts:178`

## Zenterm mapping
- Split by owner instead of one grab-bag: connection-name parsing to `zenterm-conn` (typed `ConnId` enum: Local / Ssh / Wsl), config prefix/merge semantics to `zenterm-config` (typed layered overrides replace `mergeMeta` string keys), equality comes free from `#[derive(PartialEq)]`.
- Async helpers map to GPUI tasks with explicit error routing to a toast/log surface (no silently dropped futures); grapheme handling uses `unicode-segmentation` with a reused segmenter in `zenterm-vt`/text inputs.
