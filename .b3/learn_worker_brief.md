# Learn worker brief (LRN-002 / LRN-003 chunks) — zenterm

You are a worker in a b3ehive execution run. Repository: the git worktree you are in (a copy of `/Users/mac/Github/zenterm`). Master accepts; you only write notes and hand off.

## Source (read-only, external, clean-room)
- Upstream WaveTerm checkout: `~/.cache/zenterm-ref/waveterm` @ `2583a631` (v0.14.6-beta.1). READ ONLY. Never copy source into the repo.
- Manifest: `blueprints/learn/source_manifest.tsv` (cols: source_id, source_path, kind, bytes, source_hash, subset, group, owner_item, target_artifact, folder_artifact, mapping_mode, status).
- Disposition + Rust target + depth: `blueprints/learn/disposition_matrix.tsv` (cols: source_path, disposition, reason, rust_target, learn_depth, owner_item).
- Depth map: `blueprints/learn/depth_map.tsv`. Context: `blueprints/ARCHITECTURE_SPEC.md`, `blueprints/02_Platform_RustCore_Blueprint.md`, leaf blueprints `blueprints/0[345]_*.md`.

## Your output
For EVERY manifest row in your chunk (`mapping_mode == understand`), write exactly one note at its `target_artifact` path (`blueprints/learn/files/<source_path>_learn.md`). Also write the folder notes assigned to you at `blueprints/learn/<folder>/current_folder_learn.md`. Write nothing else (no edits to blueprints/*.md, verify/, tsv files).

Per-file note format (the depth comes from disposition_matrix `learn_depth`):

```
# <source_path>
- source_path: `<source_path>`
- source_hash: `<sha256 from manifest>`
- disposition: <disposition> → <rust_target>
- depth: <what|how|why>

## What
<purpose, entry points, data flow, dependencies, side effects, risks. 3-8 lines.>

## How            (required for depth how and why)
- <principle/invariant/failure handling/concurrency/perf technique> — evidence: `<source_path>:<line>`
  (3-8 bullets; EVERY bullet must contain `evidence: ` followed by a real path:line you checked)

## Why            (required for depth why only)
### <decision title>
- driver: ...
- alternatives: <realistic alternative> — worse because ...
- tradeoff: ...
- significance: <principle beyond this file; what breaks if changed>
- level: V (`<path:line>` or commit/doc citation) | I (likely because ...)
(2-5 decision entries)

## Zenterm mapping
- <which clean-room Rust crate absorbs which invariant; what zenterm hardens or drops (security: zero TCP/UDS+PEERCRED, strict known_hosts, OSC 52/8 hardening, zero-JS preview, etc.)> (1-4 bullets)
```

Folder note format (`current_folder_learn.md`): header with `- folder: \`<folder>\``, then `## What` (role of the folder, its files), `## How` (bullets with `evidence:` path:line), and for folders at depth `why` (see `depth_map.tsv` rows ending in `current_folder_learn.md`) a `## Why` section with `###` entries carrying the 5 fields — focused on decomposition: why these modules, these boundaries, this dependency direction — plus `## Zenterm mapping`.

## Rules
- Clean-room: describe behavior; never paste upstream code. Fenced code blocks max 8 lines (gate fails otherwise); prefer prose and identifiers.
- Evidence lines must be real: open the file and cite the actual line number.
- `level: V` only when a comment/doc/commit states the reason; cite it in backticks. Otherwise `level: I (likely because …)`.
- Keep notes compact: what ≈ 8-12 lines, how ≈ 15-30 lines, why ≈ 30-60 lines.
- Self-check before handoff: run `bash verify/gates/gate_lrn_backend.sh` (LRN-002 chunks) or `OWNER=LRN-003 bash verify/gates/gate_lrn_backend.sh` (LRN-003 chunks). It fails until ALL chunks of the item are merged, so for your own check filter its output to your paths, and run the depth checker directly on your notes:
  `python3 ~/.claude/skills/learn-cron-builder/scripts/check_depth.py --depth how --map blueprints/learn/depth_map.tsv blueprints/learn` (errors outside your chunk are other workers' pending work — ignore those; yours must be zero).
- Commit your notes in your worktree branch (`git add blueprints/learn && git commit -m "<item> chunk <X>: learn notes"`), then report: chunk id, files written count, folder notes written, check_depth result for your paths, and the branch name/commit sha.
