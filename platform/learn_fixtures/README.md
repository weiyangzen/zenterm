# zenterm learn fixtures (LRN-006): frozen behavioral and adversarial golden corpus

This corpus is **independently authored**. Every case was written from the zenterm learn notes
(`blueprints/learn/files/**`), the canon (`blueprints/learn/canon/`) and the frozen API contracts
(`.b3/leaf_contract.md`, `.b3/platform_contract.md`). Nothing here comes from WaveTerm source
or WaveTerm test files. The corpus is frozen by `MANIFEST.sha256`. A change means regenerating the
manifest, and that change needs master review.

Consumers replay these files mechanically:

| gate | replays |
|---|---|
| `verify/gates/gate_trm_vt.sh`, `gate_trm_closure.sh` (TRM-002/005) | `vt/`, plus `security/` surfaces `vt`, `osc16162`, `paste`, `link`, `cd` |
| `verify/gates/gate_plt_daemon_parity.sh` (PLT-007) | `layout/` (zenterm-layout), `hot_cwd/` (zenterm-cwd), `security/` surfaces `vfs`, `rpc`, `ssh_hostkey` |
| `verify/gates/gate_chr_closure.sh` (CHR-004) | `security/` surface `worktree_name` |
| `verify/gates/gate_fil_closure.sh` (FIL-004) | `security/` surfaces `vfs`, `markdown`, `svg` |

## Schema

The binding schema is `.b3/fixture_schema.md`. Each `*.json` file holds one case object (one case per
file, named after its `id`). Every case has a globally unique `id` and an `expect`. Control bytes are
JSON escapes such as `\u001b` (ESC) and `\u0007` (BEL). Only raw RPC frames, which are not UTF-8, use
a `*_b64` sibling field. An optional `note` field explains a case in prose. Consumers ignore it.

### `vt/`: behavioral VT streams
Each stream is fed to `zenterm_vt::Terminal::new(rows, cols, 1000, SanitizerPolicy::default())`,
either as one `input` or chunk by chunk from `input_chunks`.
- `expect.signals` is an ordered subsequence of `TermSignal`s. `kind` is one of `Cwd, Shell, ShellMeta, Prompt, ClipboardWrite, Title, Bell, ZtRequest, Blocked`. Optional fields are `path` (Cwd), `state`/`code` (Shell: `ready|running|exit`), `mark`/`exit` (Prompt: `A|B|C|D`), `text` (ClipboardWrite/Title) and `blocked` (`BlockedKind` variant name).
- `expect.lines` maps a viewport row to its exact text with trailing spaces trimmed. `expect.cursor` is `[row, col]`. `expect.no_signals` lists kinds that must not appear.
- Cases cover only unambiguous behaviour: text placement, CR/LF, autowrap, BEL, OSC 7 percent-decoding and rejection, OSC 133 A/B/C/D, OSC 16162 ready/running/exit/meta and in-band `zt`, OSC 52 write and readback block, OSC 0/2 titles, OSC 8 allow and deny, and sequences split across chunks. A BEL that terminates an OSC is not a `Bell`.

### `layout/`: `zenterm_layout` action replay
- `actions` is a list of `LayoutAction`s in the merged crate's exact serde form (tag `"action"`, snake_case, `"target": null` written out). Block ids are fixed UUID strings, and node ids are the crate's own (`insert` into an empty layout allocates node 0; each split allocates split id then leaf id).
- Actions are applied in order with `LayoutState::apply` on `LayoutState::new()`. If `expect.error` (a `LayoutError` variant name) is present, every action before the last one succeeds and the **last** one fails with that variant. All other `expect` keys then describe the state after the failed action, which `apply` leaves unchanged.
- `expect` keys: `leaf_count`, `focused`, `magnified`, optional `ephemeral`, `blocks` (tree order from `LayoutState::blocks()`), `root_ratio` (root split ratio, compare with 1e-6 tolerance), and `validate: "ok"` (`LayoutState::validate()` is `Ok`).

### `hot_cwd/`: 5-level resolution vectors over `zenterm_cwd::HotCwdBus`
- `home` is the argument to `HotCwdBus::new`.
- Each entry in `steps` has an `op` named after the bus method. Its arguments are named fields with the method's parameter names, in the crate's real serde form:
  `{"op":"set_context","ctx":ActiveContext}`, `{"op":"publish","u":TermStateUpdate}`, `{"op":"set_focus","block":id|null}`, `{"op":"remove_block","block":id}`.
- `expect` is compared against `bus.resolve()`. `level` is the snake_case `ResolutionLevel` (`focused_term, mru_term, tab_root, workspace_root, home`). `connection` is `ConnectionRef`'s `Display` form (`local`, `ssh://dev@build.lan:22`). `path` is the snapshot `cwd`, and `block` is the snapshot `block_id` or `null`.

### `security/`: adversarial corpus
Every case carries `threat` (`T-NN` from the threat model), `surface`, `payload` and `expect` (one of `reject|strip|cap|confirm|block`). Some cases add `must_not_contain`. Each surface is applied as follows:

| surface | applied as | expectation |
|---|---|---|
| `vt` | `Sanitizer::feed(payload)`, default policy | `block`/`reject`: at least one `Blocked(_)`. `cap`: `Blocked(Osc52Oversize)` and no `ClipboardWrite`. `strip`: no `must_not_contain` substring in the output bytes (true for every expect value) |
| `osc16162` | `Sanitizer::feed(payload)` | no `ZtRequest` whose `verb` (or `cmd`) is outside view/edit/notify/badge/focus. Malformed JSON produces no signal |
| `paste` | `sanitize_paste(payload, true)` | `text` contains neither `ESC[200~` nor `ESC[201~` nor any `must_not_contain`. `confirm`: `needs_confirm` |
| `link` | `link_verdict(payload, false)` | `reject`/`block`: `Deny`. `confirm`: not `Allow` |
| `vfs` | `safe_join(root, payload)` and a `LocalVfs::contained(root)` read of `root.join(payload)`, after building the optional `setup` (`files`, then `symlinks`; `@OUTSIDE@` is the temp dir that holds `root/` and `secret.txt`) | `reject`: both fail |
| `markdown` | `render_markdown(payload)` | no `Link{allowed:true}` with a scheme other than http/https/mailto/relative. Raw HTML never becomes an element |
| `svg` | `render_svg(payload, 512)` with `@PORT@` replaced by a local listener port | `block`: the listener receives zero connections |
| `worktree_name` | `validate_worktree_name(payload)` | `reject`: `Err` |
| `ssh_hostkey` | `KnownHosts::parse(known_hosts).verify(host, port, presented_key)` (payload repeats `presented_key`) | `reject`: `Mismatch` or `Revoked` |
| `rpc` | raw bytes from `payload_b64` written to a `zenterm_rpc` server connection, then write-shutdown (`payload` is a prose description) | `reject`: error reply or close, no method dispatched, the server keeps answering the next client |
| `cd` | `cd_command(shell, payload)` run by `/bin/sh` in a temp dir where `payload` exists as a directory | `reject`: the file named by `canary` is never created |

Some threats are controlled outside any replayable API, so their cases use **declarative surfaces**
(`ipc`, `log_redaction`, `config_scan`, `supply_chain`, `unsafe_audit`, `store`). They record the canonical
attack input and verdict for the owning gate (`gate_plt_daemon_parity.sh`, `gate_plt_workspace.sh`,
`gate_chr_workspace_model.sh`). The replay gates above skip unknown surfaces. For `log_redaction`,
`must_not_contain` lists the secret that must never reach a log line.

## Provenance

| group | motivated by |
|---|---|
| `vt/` text/CR/LF/wrap | `blueprints/learn/files/frontend/app/view/term/termwrap.ts_learn.md`, `.b3/leaf_contract.md` § zenterm-vt |
| `vt/` OSC 7 / 133 / 16162 | `files/frontend/app/view/term/osc-handlers.ts_learn.md`, `files/pkg/util/shellutil/shellintegration/*_learn.md`, `.b3/leaf_contract.md` § zenterm-shell-integration (OSC 16162 wire format), `platform/crates/zenterm-cwd` `osc7` rules |
| `vt/` OSC 52 / 8 / titles | `files/frontend/app/view/term/osc-handlers.ts_learn.md`, `files/frontend/app/view/term/term-links.ts_learn.md`, threat model T-02/T-03/T-04 |
| `layout/` | `files/frontend/layout/lib/layoutTree.ts_learn.md`, `layoutModel.ts_learn.md`, `layoutNode.ts_learn.md`, `files/pkg/wcore/layout.go_learn.md`; serde/API of merged `platform/crates/zenterm-layout` |
| `hot_cwd/` | `blueprints/ARCHITECTURE_SPEC.md` §5 (Mandate 1), `blueprints/05_Leaf_HotCwdFiles_Widgets_Blueprint.md` (DEC-05), `files/frontend/app/view/term/term-model.ts_learn.md`, `files/frontend/app/store/focusManager.ts_learn.md`, `files/pkg/remote/conncontroller/conncontroller.go_learn.md`; merged `platform/crates/zenterm-cwd` |
| `security/osc52`, `osc8`, `csi_reports`, `vt_dos` | threat model §1 rows T-02, T-03, T-04, T-14; `osc-handlers.ts_learn.md`, `term-links.ts_learn.md` |
| `security/paste` | T-05; `files/frontend/app/view/term/termwrap.ts_learn.md` (paste path) |
| `security/ssh` | T-06; `files/pkg/remote/sshclient.go_learn.md`, `conncontroller.go_learn.md`. Keys are fresh ed25519 keys generated with `ssh-keygen` for this corpus. Only public keys are stored, and hashed hosts use HMAC-SHA1 per the OpenSSH `|1|salt|hash` format |
| `security/vfs` | T-08; `files/pkg/remote/fileshare/wshfs/wshfs.go_learn.md`, `fsutil/fsutil.go_learn.md`, `fspath/fspath.go_learn.md` |
| `security/markdown` (markdown + svg) | T-09; `files/frontend/app/element/markdown.tsx_learn.md`, `files/frontend/app/view/preview/preview-markdown.tsx_learn.md` |
| `security/worktree` | T-10; canon `zenpi_two_layer_tabs.md` L2-06..L2-10, `.b3/leaf_contract.md` `validate_worktree_name` |
| `security/cd_inject` | T-13; `files/pkg/util/shellutil/shellquote.go_learn.md`, `.b3/leaf_contract.md` `cd_command`. Every payload (except the CR case, kept as defense in depth) creates the canary under at least one naive quoting scheme and never under correct POSIX single-quoting. Payloads never start with a bare metachar, so a broken implementation cannot fall back to `cd` with no argument and write into `$HOME` |
| `security/osc16162`, `security/ipc` | T-01; `files/pkg/wshutil/wshrpcio.go_learn.md`, `files/pkg/web/web.go_learn.md`, `files/pkg/authkey/authkey.go_learn.md`, `.b3/platform_contract.md` § zenterm-rpc (frame = 4-byte BE length + JSON, 8 MiB cap) |
| `security/secrets`, `supply_chain`, `unsafe`, `store` | T-07, T-11, T-12, T-15; `files/pkg/secretstore/secretstore.go_learn.md`, `files/pkg/wstore/wstore.go_learn.md`, canon `zenpi_two_layer_tabs.md` L1-21..L1-23 |

Validation at freeze time: every `layout/` and `hot_cwd/` case, and every `vfs`, `ssh_hostkey` and `rpc`
security case, was replayed by a throwaway program (outside the repo) against the merged crates
`zenterm-layout`, `zenterm-cwd`, `zenterm-fs`, `zenterm-conn` and `zenterm-rpc`, and all of them matched.
Mutating an expectation was confirmed to fail that replay. `vt/` expectations follow the
`zenterm-vt` contract semantics, because that crate did not exist at freeze time.

## Threat coverage

| threat | cases | surfaces | directory |
|---|---|---|---|
| T-01 daemon hijack / in-band control | 27 | rpc (10), osc16162 (15), ipc (2) | `security/ipc`, `security/osc16162` |
| T-02 OSC 52 readback + bomb | 5 | vt (4 block, 1 cap at 65537 bytes) | `security/osc52` |
| T-03 OSC 8 phishing | 16 | vt (6), link (10) | `security/osc8` |
| T-04 CSI 21t / reports / DECRQSS / colour query | 11 | vt | `security/csi_reports` |
| T-05 bracketed-paste escape | 8 | paste (3 strip, 5 confirm) | `security/paste` |
| T-06 SSH MITM | 7 | ssh_hostkey (5 Mismatch, 2 Revoked) | `security/ssh` |
| T-07 secrets in logs/config | 4 | log_redaction (3), config_scan (1) | `security/secrets` |
| T-08 VFS traversal + symlink escape | 10 | vfs | `security/vfs` |
| T-09 Markdown XSS / SVG fetch | 22 | markdown (14), svg (8) | `security/markdown` |
| T-10 worktree name injection | 24 | worktree_name | `security/worktree` |
| T-11 supply chain | 4 | supply_chain | `security/supply_chain` |
| T-12 unsafe drift | 3 | unsafe_audit | `security/unsafe` |
| T-13 busy-PTY cd injection | 15 | cd | `security/cd_inject` |
| T-14 parser DoS | 5 | vt (1 cap at 143360 bytes, 1 block, 3 strip) | `security/vt_dos` |
| T-15 store tampering | 3 | store | `security/store` |

Totals: `vt/` 29, `layout/` 18, `hot_cwd/` 21, `security/` 164.

`MANIFEST.sha256` lists `sha256  relative/path` for every file except itself. Regenerate it with
`(cd platform/learn_fixtures && find . -type f ! -name MANIFEST.sha256 | sed 's|^\./||' | LC_ALL=C sort | xargs shasum -a 256) > MANIFEST.sha256`.
