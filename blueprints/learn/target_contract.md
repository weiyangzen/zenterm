# LRN-005 Transform Contract: WaveTerm invariants to the clean-room Rust crate set

Mode: `transform` (learn-cron-builder), fed by the `understand` pass (`LRN-002`, `LRN-003`) and the canon (`LRN-004`). This is a behavior-to-behavior contract. It names which zenterm crate absorbs, hardens, or drops each upstream file's invariants. It carries no upstream code, and nothing below is a code-to-code translation.

## Source contract

- Reference: external read-only checkout `~/.cache/zenterm-ref/waveterm` @ `2583a631b799234aa378f2ed9c3afbbf2b9558af` (`v0.14.6-beta.1`), 1080 tracked files, frozen by `LRN-001` (`blueprints/learn/route_decision.md`).
- Identity of a source row = (`source_path`, `source_hash`) from `blueprints/learn/source_manifest.tsv`. The sha256 is of the pinned blob. If any hash in `traceability_index.tsv` disagrees with the manifest, the contract is invalid.
- Classification per row = `blueprints/learn/disposition_matrix.tsv` (`harden_port`, `redesign_clean`, `port_p0`, `port_p1`, `clean_port`, `replace_redesign`, `drop_out_of_scope`). Its `rust_target` column is the coarse LRN-001 hint.
- The knowledge input is the 1:1 note per file, `blueprints/learn/files/<source_path>_learn.md` (518 notes), plus the folder notes `blueprints/learn/<folder>/current_folder_learn.md` (111 folders). Each note's `## Zenterm mapping` section is the normative statement this contract indexes.
- Upstream code is never read during the transform. Only the notes are read, and the notes already paraphrase behavior with `path:line` citations.

## Target contract

The target is the frozen clean-room crate set below (26 crates). Public APIs are fixed by `.b3/platform_contract.md` (platform), `.b3/leaf_contract.md` (leaves), and `blueprints/ARCHITECTURE_SPEC.md` §1 (topology). This contract maps invariants only to these names. It introduces no new crates.

| layer | root | crates |
|---|---|---|
| platform (`plt`) | `platform/crates/` | `zenterm-view-api`, `zenterm-core`, `zenterm-store`, `zenterm-wps`, `zenterm-rpc`, `zenterm-secrets`, `zenterm-config`, `zenterm-layout`, `zenterm-cwd`, `zenterm-conn`, `zenterm-fs`, `zenterm-srv` |
| term leaf | `targets/term/crates/` | `zenterm-pty`, `zenterm-shell-integration`, `zenterm-durable-job`, `zenterm-vt`, `zenterm-sh`, `zenterm-term-view` |
| chrome leaf | `targets/chrome/crates/` | `zenterm-workspace-model`, `zenterm-two-layer-tabbar`, `zenterm-window-shell` |
| files leaf | `targets/files/crates/` | `zenterm-files-model`, `zenterm-file-preview`, `zenterm-files-view`, `zenterm-side-widgets` |
| app (master) | `app/` | `zenterm-desktop` |

Fixed boundary rules that every mapping respects:
- `leaf ↛ leaf` and `platform ↛ leaf`. Cross-leaf interaction goes only through `zenterm-view-api`.
- `#![forbid(unsafe_code)]` everywhere. The only allowlisted exceptions are `zenterm-pty` and `zenterm-secrets`, and every unsafe block carries `// SAFETY:`.
- Zero TCP listeners.
- Local IPC is a `0600` UDS in a `0700` dir with a kernel peer-uid check.
- Strict SSH `known_hosts`.
- Secrets live only in the OS keychain.

## Source scope

- In scope: every manifest row with `mapping_mode == understand`, which is **518 rows**.
  - `LRN-002` backend: `cmd/server`, `cmd/wsh`, `pkg/**`, `db/**`.
  - `LRN-003` frontend/shell: `emain/**`, `frontend/**`.
- Disposition mix of the in-scope rows: `harden_port` 120, `redesign_clean` 56, `port_p0` 33, `port_p1` 51, `clean_port` 50, `replace_redesign` 208.
- Out of scope: the 562 `audit_only` rows (`drop_out_of_scope`: tsunami, vdom, waveapp/builder, AI chat, telemetry, wcloud, onboarding, webview, codegen, docs, assets, CI). They are accounted for in `disposition_matrix.tsv` and get no target. They are not in the traceability index, because the gate rejects rows outside the in-scope manifest.
- Some in-scope rows have the drop outcome. They are files whose behavior zenterm deliberately removes, such as the HTTP/WS server, Electron IPC, the Monaco worker, and telemetry migrations. They stay in the index, with an `invariants` value that begins `drop:`. The value names the crate that carries the replacement lesson, for example "pty bytes never a command channel" in `zenterm-rpc`.

## Output root

All transform artifacts live under `blueprints/learn/`:

| artifact | purpose |
|---|---|
| `target_contract.md` | this file |
| `mapping_policy.tsv` | glob-level rules: `source_glob, target_crates, mapping_mode, disposition, rationale` |
| `traceability_index.tsv` | one row per in-scope source row (518): `source_path, source_hash, disposition, target_crates, mapping_mode, invariants, note` |
| `validation_policy.md` | how each crate's absorbed invariants are proven |
| `rationale/<crate>_rationale.md` | per-crate What / How (evidence-cited transform principles) / Why (decision records) |
| `rationale/review_sample.md` | non-author review of sampled Why entries (written by a separate reviewer, not the author of this contract) |
| `file_learn_index.tsv` | `source_path, note, depth, status` for all 518 rows |
| `folder_learn_index.tsv` | `folder, note, depth, status` for all 111 folders listed in `depth_map.tsv` |

The Rust code produced later lives at the target roots in the "Target contract" table, owned by the PLT/TRM/CHR/FIL/MST items and not by `LRN-005`.

## Mapping policy

1. **Unit.** One traceability row per in-scope source file. A row may name several crates. `target_crates` is comma-separated and ordered primary-first.
2. **Derivation.** Crates come from the note's `## Zenterm mapping` section, using the following procedure:
   1. Take the crates named in the first mapping bullet. These are primary.
   2. Add the LRN-001 `rust_target` hint crates whenever the disposition is `harden_port`, `redesign_clean`, `port_p0`, `port_p1`, or `clean_port`, unless the row is a pure drop.
   3. Add any other crates the section names.
   4. Normalize informal aliases: `zenterm-workspace` becomes `zenterm-workspace-model`, `zenterm-vfs` becomes `zenterm-fs`, and `zenterm-term` becomes `zenterm-term-view`.
   5. Cap the list at five crates.
   6. For `replace_redesign` frontend rows, the LRN-001 hint is the coarse catch-all `zenterm-window-shell`. In that case the note-named owner supersedes the hint. For example, markdown rendering goes to `zenterm-file-preview`, and styles go to `zenterm-view-api` tokens.
3. **Modes.** `mapping_mode` is one of the following values:
   - `one_to_one`: one source file maps to one coherent module of one crate. Examples are the broker, the secret store, the daemon entrypoint, and other why-depth single-owner files.
   - `one_to_many`: one source file's invariants split across two or more crates.
   - `many_to_one`: many source files collapse into one crate surface, for example the ~49 CLI subcommand files becoming one `zt` command table.
   - `generated_support`: the source does not map to a Rust module. These are upstream tests (`_test.go`, `.test.ts[x]`), stylesheets and assets (`.scss`, `.css`, `.svg`), TypeScript declarations (`.d.ts`), and code-generated stubs (`gotypes.d.ts`, `waveevent.d.ts`, `services.ts`, `wshclientapi.ts`, `wshclient.go`, both `metaconsts.go`). They inform LRN-006 fixtures, `DesignTokens` values, or serde types, and are never translated.
4. **Rule precedence.** `mapping_policy.tsv` rules match `source_path` with Python `fnmatch`, where `*` also crosses `/`. Later rules win. In a rule, `inherit` means the row keeps its owner crate or disposition from `traceability_index.tsv`. Where a glob rule and a traceability row disagree, the traceability row wins, because it is the per-file refinement and the policy is the summary.
5. **Clean-room rule.** Invariants are restated in zenterm vocabulary, for example "replace-not-merge subscribe" or "atomic `apply`: state unchanged on error". No upstream code, identifiers-as-code, or comments are copied. Upstream symbol names may appear only as prose references to the behavior being learned.
6. **Hardening over parity.** If an upstream behavior conflicts with the threat model (`blueprints/learn/canon/zenterm_security_threat_model.md` T-01..T-15) or with the canon, the canon wins. The row's `invariants` then begins `harden:` or `drop:`, never `absorb:`.

## Validation policy

Summary (details in `validation_policy.md`):
- Every crate is validated by its owning item's oracle `verify/gates/gate_*.sh`, black-box against the frozen public API, plus the LRN-006 fixture corpora under `platform/learn_fixtures/`.
- Adversarial security cases have `expect` ∈ `reject|strip|cap|confirm|block`, mapped to threat rows T-01..T-15.
- Visual crates also pass golden-screenshot gates (`zenterm_visual_craft_tokens.md` §14).
- An invariant counts as "absorbed" only when a red/green fixture or gate assertion exercises it. Prose alone does not count.

## Traceability policy

- `traceability_index.tsv` is 1:1 with the 518 in-scope rows: no duplicates, no extras, every `source_hash` equal to the manifest, every `note` path existing.
- Columns:
  - `invariants` is a ≥ 12 character statement prefixed with one of these tags:
    - `absorb:` keeps the behavior.
    - `harden:` keeps the behavior with a security or robustness delta.
    - `redesign:` keeps the intent with a new shape.
    - `drop:` removes the behavior, naming the lesson kept.
    - `test-parity:` marks an upstream test replaced by independently authored fixtures.
  - `note` points back to the 1:1 note. The note's `path:line` citations point to the pinned blob.
- Downstream code commits must cite the crate's rationale file or traceability rows in PR descriptions. LRN-006 fixtures carry provenance pointing to the note, never to upstream test code.
- Reverse direction: every crate that receives at least one row has `rationale/<crate>_rationale.md`. All 26 crates receive rows.
- Generation: the indexes were generated by a script kept outside the repo, which reads the manifest, the disposition matrix, the depth map, and each note's `## Zenterm mapping`. Weak rows were then repaired by hand: thin down-migration and asset invariants were rewritten, and alias crate names were normalized. Regenerating the indexes must reproduce the same row set and hashes.

## Rollback policy

- Contract artifacts are plain files in one commit, `LRN-005: clean-room transform contract`. Rollback is `git revert` of that commit. Downstream items (`LRN-006`, PLT/TRM/CHR/FIL) depend on `LRN-005`, so a revert reopens them in the DAG rather than leaving them half-specified.
- A per-row correction (wrong crate, weak invariant) is a forward edit to `traceability_index.tsv`, plus the matching `mapping_policy.tsv` rule if the glob summary changes. It must keep the gate green and needs no revert.
- If the manifest is re-pinned (a new upstream SHA), this contract is invalidated as a whole. The hash check fails closed, and the transform reruns over the new `understand` notes. Rows are never patched one hash at a time.
- If a rationale Why entry is downgraded or rejected by the non-author review (`rationale/review_sample.md`), the decision is edited, or the level is lowered from V to I. The traceability mapping stands unless the reviewer disputes the crate assignment itself.

## Completion gate

`verify/gates/gate_lrn_transform_contract.sh` must pass. It checks the following:
1. This file contains all nine contract fields.
2. Traceability is 1:1 over the 518 in-scope rows, with hash equality, known crate names, valid modes, invariants of at least 12 characters, and existing notes. All 417 P0/harden rows (`harden_port`, `redesign_clean`, `port_p0`, `replace_redesign`) are mapped, so no P0 row is unmapped.
3. `file_learn_index.tsv` covers exactly the in-scope rows, and `folder_learn_index.tsv` covers exactly the 111 folders.
4. `mapping_policy.tsv` has the required columns.
5. Every receiving crate has a rationale file.
6. `rationale/review_sample.md` has at least 12 `R-NN` rows with upheld/downgraded/rejected verdicts, and its reviewer is not one of its authors.
7. `check_depth.py --depth how blueprints/learn/rationale` passes. In addition, every rationale file passes `--depth why`.
