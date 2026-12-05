# LRN-006 fixture schema — frozen by master (consumed by PLT-007, TRM-005, CHR-004, FIL-004 gates)

Root: `platform/learn_fixtures/`. Every fixture file is JSON: one case object or an array of cases.
Every case has a globally unique `id` and an `expect`. Byte strings are JSON strings using `\u001b` etc.;
strings that cannot be valid UTF-8 use a `*_b64` sibling field instead. All fixtures are independently
authored from the learn notes and canon (never copied from upstream source or test files).

## vt/ — behavioral VT streams (fed to `zenterm_vt::Terminal::new(rows, cols, 1000, SanitizerPolicy::default())`)
```json
{ "id": "vt-osc7-basic", "rows": 5, "cols": 40, "input": "\u001b]7;file://host/tmp/a%20b\u0007hi",
  "expect": { "signals": [ {"kind": "Cwd", "path": "/tmp/a b"} ], "lines": {"0": "hi"}, "cursor": [0, 2] } }
```
- `expect.signals`: ordered subsequence of signals that must appear. `kind` ∈ `Cwd, Shell, ShellMeta, Prompt, ClipboardWrite, Title, Bell, ZtRequest, Blocked`; optional fields: `path` (Cwd), `state` (`ready|running|exit`) + `code` (Shell), `mark` (`A|B|C|D`) + `exit` (Prompt), `text` (ClipboardWrite/Title), `blocked` (BlockedKind variant name).
- `expect.lines` (row index → exact trimmed text), `expect.cursor` (optional), `expect.no_signals` (kinds that must NOT appear).
- `input_chunks` (array of strings) may replace `input` to test split sequences; the stream is fed chunk by chunk.

## layout/ — `zenterm_layout` action replay
```json
{ "id": "layout-split-close", "actions": [ <LayoutAction JSON exactly as zenterm-layout serde emits it> ],
  "expect": { "leaf_count": 2, "focused": "<block id>", "magnified": null, "validate": "ok" } }
```
Use the merged crate's real serde format (`platform/crates/zenterm-layout`, nodes tagged `"type"`, actions tagged `"action"`, snake_case). Block ids are fixed UUID strings in the fixture. `expect.error` (variant name) for actions that must fail (e.g. `LastBlock`).

## hot_cwd/ — 5-level resolution vectors over `zenterm_cwd::HotCwdBus`
```json
{ "id": "hc-mru", "steps": [ {"op": "set_context", ...}, {"op": "publish", ...}, {"op": "set_focus", ...}, {"op": "remove_block", ...} ],
  "expect": { "level": "mru_term", "connection": "local", "path": "/w/a" } }
```
`op` names and fields mirror the merged `zenterm-cwd` public API (snake_case method name; arguments as named fields). `expect.level` ∈ `focused_term, mru_term, tab_root, workspace_root, home`.

## security/ — adversarial corpus
```json
{ "id": "sec-osc52-read-1", "threat": "T-03", "surface": "vt", "payload": "\u001b]52;c;?\u0007",
  "expect": "block", "must_not_contain": ["52;"] }
```
`surface` decides how gates apply the payload (`expect` ∈ `reject|strip|cap|confirm|block`):
| surface | applied as | expectation semantics |
|---|---|---|
| `vt` | `Sanitizer::feed(payload)` default policy | `block`/`reject`: ≥1 `Blocked(_)` signal; `cap`: `Blocked(Osc52Oversize)` and no `ClipboardWrite`; `strip`: no `must_not_contain` substring in the output bytes. In all cases no `must_not_contain` substring survives in output. |
| `paste` | `sanitize_paste(payload, true)` | `strip`: `text` contains neither `\u001b[200~` nor `\u001b[201~` nor any `must_not_contain`; `confirm`: `needs_confirm == true` |
| `link` | `link_verdict(payload, false)` | `reject`/`block`: `Deny`; `confirm`: not `Allow` |
| `vfs` | `safe_join(root, payload)` and `LocalVfs::contained(root)` read of `payload`; optional `setup: {"symlinks": [{"name": "esc", "target": "@OUTSIDE@"}], "files": ["a/b.txt"]}` created inside a temp root first (`@OUTSIDE@` = the temp dir that contains the root and a `secret.txt`; absolute targets like `/etc` also allowed) | `reject`: both fail (`Escape`/`SymlinkEscape`/`NotFound` are acceptable for reads; never a successful read outside root) |
| `markdown` | `render_markdown(payload)` | `strip`/`reject`: no `Link{allowed:true}` / `Image` whose url scheme is not http/https/mailto/relative; no block contains executable HTML (raw HTML is literal text at most) |
| `svg` | `render_svg(payload, 512)`, payload may contain `@PORT@` replaced by a local TCP listener port | `block`: the listener receives zero connections (render may succeed or fail) |
| `worktree_name` | `validate_worktree_name(payload)` | `reject`: `Err` |
| `ssh_hostkey` | fields `known_hosts` (text), `host`, `port`, `presented_key` (OpenSSH public key line) → `KnownHosts::parse(..).verify(..)` | `reject`: `Mismatch` or `Revoked` |
| `rpc` | `payload_b64` = raw bytes written to a `zenterm_rpc` server connection | `reject`: server answers an error or closes the connection; it never dispatches a method and stays alive for the next client |
| `cd` | `zenterm_shell_integration::cd_command(shell, payload)` run in `/bin/sh` (posix) inside a temp dir where `payload` exists as a directory | `reject` means "injection rejected": the command only changes directory; a canary file named by `canary` must NOT be created |
| `osc16162` | fed to `Sanitizer::feed` | `block`/`reject`: no `ZtRequest` for verbs other than view/edit/notify/badge/focus; malformed JSON yields no signal |

Each declared threat `T-NN` in `blueprints/learn/canon/zenterm_security_threat_model.md` has ≥ 2 cases. `README.md` documents this schema, provenance (which learn note / canon section motivated each group) and states the corpus is independently authored. `MANIFEST.sha256` (`sha256  relative/path`) freezes every file.
