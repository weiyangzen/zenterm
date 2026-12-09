# 01_Learn_WaveTerm_1to1 — Read-Only Gantt Projection

> **READ-ONLY PROJECTION** generated from `blueprints/01_Learn_WaveTerm_1to1_Blueprint.md` (`blueprint_id: learn`, `sha256: a5f1bfc90a998d32`).
> Do not edit manually or parse back as authority (b3ehive Law 1).

- Items: **7** | Accepted `[x]`: **7** | Submitted `[_]`: **0** | Open `[ ]`: **0** | Total Est LOC: **460**

| Layer | Mark | ID | Title | Est / Budget | Depends On | Oracle |
|:---:|:---:|:---:|---|:---:|---|---|
| `L0` | `[x]` | `LRN-001` | Lock 1:1 `blueprints/learn/source_manifest.tsv` over external read-only WaveTerm reference (`2583a631`), classify 100% of rows in `disposition_matrix.tsv` (`harden_port`/`redesign_clean`/`port_p0`/`port_p1`/`replace_redesign`/`drop_out_of_scope` per locked `DEC-03`), and freeze `depth_map.tsv` + `route_decision.md` | `loc<2500` | `[top#MST-001]` | `verify/gates/gate_lrn_manifest.sh` |
| `L1` | `[x]` | `LRN-002` | Execute 1:1 `understand` pass (`what`/`how`/`why` per `depth_map.tsv`) on external WaveTerm Go backend (`cmd/wavesrv`, `cmd/wsh`, `pkg/`, `db/migrations-wstore`), documenting all concurrency, PTY/durable-job, SSH, RPC, and security-surface findings under `blueprints/learn/files/{cmd,pkg,db}/` + folder notes, passing `check_depth.py` | `loc<4500` | `[LRN-001]` | `verify/gates/gate_lrn_backend.sh` |
| `L1` | `[x]` | `LRN-003` | Execute 1:1 `understand` pass (`what`/`how`/`why` per `depth_map.tsv`) on external WaveTerm Electron & React frontend (`emain/`, `frontend/layout/`, `frontend/app/tab/`, `frontend/app/workspace/`, `frontend/app/view/term/`, `frontend/app/view/preview/`, `frontend/app/store/`), explicitly tracing the `defwidget@files` `"~"` defect, single-row `WorkspaceSwitcher` bottleneck, and Electron/WebView security surfaces | `loc<4500` | `[LRN-001]` | `verify/gates/gate_lrn_frontend.sh` |
| `L1` | `[x]` | `LRN-004` | Execute `canon` + `why`-depth learn pass over `zenpi`'s two-layer workspace/worktree tab architecture (`src/project_workspace.rs`, `src/directory_picker.rs`, `src/tui.rs` L3520–4080 & L10510–10790) and freeze both the **Zenterm Visual Craft & Design Token Canon** ("做漂亮点") and the **Zenterm Security Threat-Model Canon** (UDS/`PEERCRED`, OSC 52/8/CSI-21t, bracketed-paste, SSH MITM, zero-JS preview) | `loc<3000` | `[LRN-001]` | `verify/gates/gate_lrn_zenpi_canon.sh` |
| `L1` | `[x]` | `LRN-005` | Author clean-room Rust `transform`-mode contracts (`target_contract.md`, `mapping_policy.tsv`, `validation_policy.md`, `traceability_index.tsv`, `rationale/`, `file_learn_index.tsv`, `folder_learn_index.tsv`) mapping 100% of in-scope WaveTerm rows to clean-room Rust crates with zero unmapped P0 gaps, and pass non-author `review` on sampled `why`-depth `[V]`/`[I]` entries | `loc<4000` | `[LRN-002, LRN-003, LRN-004]` | `verify/gates/gate_lrn_transform_contract.sh` |
| `L1` | `[x]` | `LRN-006` | Build Frozen Behavioral & Adversarial Security Golden Fixture Suite (`platform/learn_fixtures/`): VT/OSC 7/52/8/133/16162 streams, binary `LayoutState` action replay traces, 5-level hot-CWD transition vectors, AND security attack corpora (OSC 52 `?` exfil & `> 64 KiB` bombs, OSC 8 `javascript:`/`file:` spoof links, `CSI 21 t` leaks, `\x1b[201~` bracketed-paste escape injections, `../../` & symlink VFS escapes, Markdown `<script>` XSS payloads, bad SSH host keys) | `loc<3500` | `[LRN-005]` | `verify/gates/gate_lrn_diff_fixtures.sh` |
| `L1` | `[x]` | `LRN-007` | Termius 1:1 `learn` Dossier, Gap vs Difference Matrix & Normative Replacement Spec (`blueprints/learn/termius/`, `blueprints/V15_TERMIUS_REPLACE_SPEC.md`, GitHub Issue `#2`): lock `source_manifest.tsv` (`T-SRC-01..10`) across all Termius official docs and Zenterm `v1.4.2` (`a9d6e16`) codebase ground truth; map all 34 Termius capabilities 1:1 in `gap_diff_matrix.tsv` (`ADVANTAGE` / `GAP` / `DIFFERENCE`); document `what`/`how`/`why` depth in `termius_1to1_dossier.md`; lock operator rulings `DEC-09..DEC-16` in `OPEN_DECISIONS.md` and freeze the phased `v1.5.0`–`v3.0.0` normative spec (`C-ZT-TERMIUS-SPEC`) | `460 / loc<1500` | `[LRN-006]` | `verify/gates/gate_lrn_termius.sh` |

```mermaid
flowchart LR
    LRN_001["LRN-001 [x]"]
    LRN_002["LRN-002 [x]"]
    LRN_003["LRN-003 [x]"]
    LRN_004["LRN-004 [x]"]
    LRN_005["LRN-005 [x]"]
    LRN_006["LRN-006 [x]"]
    LRN_007["LRN-007 [x]"]
    LRN_001 --> LRN_002
    LRN_001 --> LRN_003
    LRN_001 --> LRN_004
    LRN_002 --> LRN_005
    LRN_003 --> LRN_005
    LRN_004 --> LRN_005
    LRN_005 --> LRN_006
    LRN_006 --> LRN_007
```
