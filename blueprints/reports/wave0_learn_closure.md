# Wave-0 closure — 1:1 learn + security threat model (MST-002)

Date: 2026-12-05 · Master: in-session controller (`.b3/master.py`) · Reference: WaveTerm `2583a631` (read-only, `~/.cache/zenterm-ref/waveterm`), zenpi `833c508`.

## Coverage
- `blueprints/learn/source_manifest.tsv`: 1080 upstream files, each with sha256 (LRN-001).
- `disposition_matrix.tsv`: 100% classified. 518 rows in scope (275 backend under cmd/pkg/db via LRN-002, 243 frontend under emain/frontend via LRN-003); 562 `drop_out_of_scope`.
- 518 file notes + folder notes pass `check_depth.py` at the depth that `depth_map.tsv` assigns (33 why-depth files).
- Canon (LRN-004): zenpi two-layer tabs (Z-1..Z-10), visual craft tokens (dark/light, OKLCH accents, 34+30 px chrome), security threat model T-01..T-15.

## Transform contract (LRN-005)
- `traceability_index.tsv` maps all 518 in-scope rows to the 26 clean-room Rust crates. 417 P0/harden rows are mapped, with zero unmapped P0 gaps. `file_learn_index.tsv` has 518 rows and `folder_learn_index.tsv` 111.
- Non-author review (`rationale/review_sample.md`) sampled 23 why entries across 17 crates or notes: 13 upheld, 7 downgraded, 3 rejected. Master corrected the rejected entries R-02 (in-band channel scope), R-04 (upstream already blocks OSC 52 readback) and R-06 (MITM fail-closed is parity, not new hardening).
- Master DECIDEs: `rpc_auth=peercred_only` (T-01 token not added; rationale is in `canon/frozen_decisions.md`) and `unsafe_allowlist=pty,secrets`.

## Fixtures (LRN-006)
`platform/learn_fixtures/` holds 232 cases, frozen by `MANIFEST.sha256`:
- vt 29;
- layout 18;
- hot_cwd 21 (all 5 levels, zero focus steal, local↔ssh);
- security 164, covering every threat T-01..T-15 with at least 3 cases each. Surfaces: vt, osc16162, paste, link, vfs, markdown, svg, worktree_name, ssh_hostkey, rpc, cd, plus declarative surfaces.

The layout, hot_cwd, vfs, ssh_hostkey and rpc expectations were replayed against the merged platform crates. Replay is wired into the PLT-007, TRM-005, CHR-004, FIL-004 and MST-004 oracles.

## Decision
Every learn oracle re-runs green and every LRN item is `[x]`. **Wave-1 Rust builds are authorized.** The platform crates were built in parallel under `dag_ordered` admission, with acceptance held until this gate passes.
