# zenterm-sh rationale (LRN-005 transform)

## What

The static `zt` CLI (6 MB or less) with subcommands view, edit, run, term, ssh, file, blocks, meta, notify, badge, focus, connserver, jobmanager, rcfiles and version. It absorbs `cmd/wsh/*` and the remote halves of wshremote.

Traceability footprint: 53 rows in `blueprints/learn/traceability_index.tsv` name this crate (15 as primary owner).
Modes: `generated_support` 4, `many_to_one` 12, `one_to_many` 37. Dispositions: `clean_port` 50, `harden_port` 1, `port_p1` 1, `replace_redesign` 1.
Main upstream areas (rows): `cmd/wsh/cmd` (49), `cmd/wsh` (1), `frontend/app/block` (1), `frontend/app/view` (1), `pkg/blockcontroller` (1).

## How

- Behavior parity: about 49 subcommand files collapse into one command table, and each verb keeps its user-visible contract — evidence: `blueprints/learn/mapping_policy.tsv row cmd/wsh/cmd/*`
- Target idioms: the transport is `zenterm_rpc::RpcClient` on the UDS, with no tokio and no gpui in the tree — evidence: `.b3/leaf_contract.md:96`
- Security hardening: the in-band fallback is write-only (view, edit, notify, badge, focus) and nothing reads data back — evidence: `.b3/leaf_contract.md:96`
- Behavior fix: `zt tab` and `zt workspace` route to workspace-model commands with optimistic version checks — evidence: `blueprints/learn/files/cmd/wsh/cmd/wshcmd-tab.go_learn.md`
- Test parity: upstream CLI tests are replaced by independently authored parser tests — evidence: `blueprints/learn/files/cmd/wsh/cmd/setmeta_test.go_learn.md`
- Performance: the zt-min release profile stays at 6 MB or less on musl and macOS — evidence: `blueprints/ARCHITECTURE_SPEC.md:106`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (53 rows)

## Why

### Drop AI, web and WSL verbs
- driver: DEC-03 cuts the AI panel and the webview, and WSL is tier-2
- alternatives: keep stub verbs, which is worse because of a larger binary and attack surface
- tradeoff: scripts using those verbs break
- significance: the binary stays under 6 MB
- level: V (`blueprints/learn/files/cmd/wsh/cmd/wshcmd-web.go_learn.md` mapping: dropped)

### No async runtime in zt
- driver: the remote binary size budget is 6 MB or less
- alternatives: tokio, which is worse because of size and slower startup
- tradeoff: blocking I/O in the CLI
- significance: meets the size gate
- level: V (`.b3/leaf_contract.md:96` no tokio, no gpui)
