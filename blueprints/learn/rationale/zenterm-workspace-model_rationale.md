# zenterm-workspace-model rationale (LRN-005 transform)

## What

The two-layer workspace and sub-tab engine: Layer-1 canonical-folder workspaces and Layer-2 term and git-worktree tabs, backed by the store. It absorbs `pkg/wcore/*`, `pkg/service/workspaceservice`, the workspace-related migrations and the frontend tab/wos models.

Traceability footprint: 26 rows in `blueprints/learn/traceability_index.tsv` name this crate (11 as primary owner).
Modes: `generated_support` 4, `many_to_one` 1, `one_to_many` 21. Dispositions: `clean_port` 3, `port_p0` 2, `redesign_clean` 8, `replace_redesign` 13.
Main upstream areas (rows): `pkg/wcore` (7), `frontend/app/tab` (4), `cmd/wsh/cmd` (3), `frontend/app/store` (3), `frontend/util` (2), `emain` (1), `frontend/app` (1), `frontend/app/workspace` (1).

## How

- Behavior parity: the active Layer-2 tab belongs to its Layer-1 workspace, and there is a single ordered tab list per workspace — evidence: `blueprints/learn/files/db/migrations-wstore/000010_merge_pinned_tabs.up.sql_learn.md`
- Target idioms: the blank-field workspace convention becomes an explicit Workspace schema (root_path, connection, alias, accent, order) — evidence: `blueprints/learn/files/pkg/wcore/workspace.go_learn.md`
- Canon parity: opening an existing path selects its workspace, the cap is 64 workspaces, and closing the last one requires quit confirmation — evidence: `blueprints/learn/canon/zenpi_two_layer_tabs.md:29`
- Security hardening: `validate_worktree_name` and argv-only git invocation (T-10) — evidence: `.b3/leaf_contract.md:108`
- Traceability: workspace service CRUD is `one_to_many` into model plus srv — evidence: `blueprints/learn/mapping_policy.tsv row pkg/service/workspaceservice/*`
- Test parity: a property test for tab reorder (permutation preserved) replaces the upstream CLI test — evidence: `blueprints/learn/files/cmd/wsh/cmd/wshcmd-tab_test.go_learn.md`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (26 rows)

## Why

### Workspace identity = canonical folder path
- driver: upstream workspaces are named containers that are unrelated to project folders, so duplicates are common
- alternatives: name-based identity, which is worse because the same project is opened twice and cwd cannot be resolved
- tradeoff: a folder rename changes the identity
- significance: the Layer-1 root feeds hot-CWD level 4
- level: V (`blueprints/learn/canon/zenpi_two_layer_tabs.md:29` Layer-1 identity)

### Worktree names validated by a strict regex and passed only as argv
- driver: worktree names are passed to git
- alternatives: shell out with quoting, which is worse because one bug means command injection
- tradeoff: some valid git ref names are refused
- significance: removes T-10
- level: V (`blueprints/learn/canon/zenterm_security_threat_model.md:22` T-10)
