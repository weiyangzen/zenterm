```yaml
blueprint_id: learn
role: platform
same_name_gantt: blueprints/01_Learn_WaveTerm_1to1_Gantt.md
stable_id_pattern: "^LRN-[0-9]{3}$"
```

# Platform Blueprint 1 — External Read-Only WaveTerm 1:1 `learn`, `zenpi` Craft & Security Threat Canon

> **Role**: `platform` (Knowledge, transformation contract, and adversarial test-fixture platform governed by `learn-cron-builder`: locked `source_manifest.tsv`, 1:1 file/folder `understand` notes at `what`/`how`/`why` depth, `zenpi` visual/interaction & security threat-model canon, clean-room Rust `transform` contracts, and frozen behavioral + exploit golden fixtures).
> **Clean-Room Rule (`DEC-01`)**: Reads strictly from the **external read-only reference** (`~/.cache/zenterm-ref/waveterm` pinned at `2583a631` / `v0.14.6-beta.1` and `/Users/mac/_from_50.14/Github/zenpi` @ `833c508`). ZERO upstream Go/Electron/TS source files are ever copied or committed into `zenkit-labs/zenterm`.

## Goal

Extract 100% of WaveTerm's proven terminal, layout, RPC, SSH, and shell-integration invariants (and explicitly catalog its security & UX weaknesses so Zenterm eliminates them by construction): lock a 1:1 `source_manifest.tsv` over the external WaveTerm reference (`LRN-001`), complete `what`/`how`/`why` 1:1 `understand` notes on backend (`LRN-002`) and frontend/shell (`LRN-003`), distill `zenpi`'s two-layer tab invariants + Zenterm's Visual Craft & Security Threat-Model Canon (`LRN-004`), freeze the clean-room Rust `transform` mapping & rationale contracts (`LRN-005`), and build the frozen behavioral + adversarial security golden fixture suite (`LRN-006`).

## Depth & Disposition Policy (`learn-cron-builder`, `DEC-03` Locked)

| External WaveTerm Area | Disposition | `learn_depth` | Clean-Room Outcome |
|---|---|---|---|
| `pkg/{waveobj,wstore,wps,wshrpc,wshutil,wconfig,secretstore,blockcontroller,shellexec,remote,wslconn,jobmanager,filestore}`, `db/migrations-wstore` | `harden_port` / `redesign_clean` | **`why`** (non-author `review`) | Absorb invariants; redesign cleanly in Rust with `0600` UDS+`PEERCRED`, strict SSH `known_hosts`, OS Keychain, clean 2-layer schema |
| `frontend/layout/`, `frontend/app/view/term/`, `frontend/app/view/preview/`, `frontend/app/tab/`, `frontend/app/workspace/widgets.tsx`, `frontend/app/store/` | `port_p0` / `replace_redesign` | **`why`** (non-author `review`) | Absorb layout/OSC invariants; eliminate `"file": "~"` defect & hidden workspace popover; design high-craft GPUI surfaces |
| `cmd/wsh/`, `emain/`, `frontend/app/view/{sysinfo,processviewer,codeeditor}/`, `pkg/util/` | `clean_port` / `port_p1` | **`how`** | Clean static Rust `zenterm-sh` (`zt`) + lightweight native side widgets |
| `tsunami/`, `pkg/vdom/`, `pkg/waveapp*`, `pkg/buildercontroller/`, `pkg/aiusechat/`, `frontend/app/aipanel/`, `pkg/telemetry/`, `pkg/wcloud/`, `frontend/app/onboarding/` | `drop_out_of_scope` | **`what`** (manifest audit only) | Accounted 1:1 in `disposition_matrix.tsv`; zero Rust porting cost, zero bloat |

## Checklist

- [x] [LRN-001] Lock 1:1 `blueprints/learn/source_manifest.tsv` over external read-only WaveTerm reference (`2583a631`), classify 100% of rows in `disposition_matrix.tsv` (`harden_port`/`redesign_clean`/`port_p0`/`port_p1`/`replace_redesign`/`drop_out_of_scope` per locked `DEC-03`), and freeze `depth_map.tsv` + `route_decision.md`
  - layer: L0
  - depends_on: [top#MST-001]
  - owned_paths: blueprints/learn/source_manifest.tsv, blueprints/learn/depth_map.tsv, blueprints/learn/route_decision.md, blueprints/learn/disposition_matrix.tsv, verify/gates/gate_lrn_manifest.sh
  - oracle: verify/gates/gate_lrn_manifest.sh
  - tier: T0
  - budget: loc<2500
  - capability: [waveterm-1to1-manifest]
  - canon: [C-B3EHIVE-CORE, C-WAVETERM-UPSTREAM]

- [x] [LRN-002] Execute 1:1 `understand` pass (`what`/`how`/`why` per `depth_map.tsv`) on external WaveTerm Go backend (`cmd/wavesrv`, `cmd/wsh`, `pkg/`, `db/migrations-wstore`), documenting all concurrency, PTY/durable-job, SSH, RPC, and security-surface findings under `blueprints/learn/files/{cmd,pkg,db}/` + folder notes, passing `check_depth.py`
  - layer: L1
  - depends_on: [LRN-001]
  - owned_paths: blueprints/learn/files/cmd/, blueprints/learn/files/pkg/, blueprints/learn/files/db/, blueprints/learn/cmd/, blueprints/learn/pkg/, blueprints/learn/db/, verify/gates/gate_lrn_backend.sh
  - oracle: verify/gates/gate_lrn_backend.sh
  - tier: T1
  - budget: loc<4500
  - capability: [waveterm-backend-learn]
  - canon: [C-WAVETERM-UPSTREAM, C-WAVE-OBJ]

- [x] [LRN-003] Execute 1:1 `understand` pass (`what`/`how`/`why` per `depth_map.tsv`) on external WaveTerm Electron & React frontend (`emain/`, `frontend/layout/`, `frontend/app/tab/`, `frontend/app/workspace/`, `frontend/app/view/term/`, `frontend/app/view/preview/`, `frontend/app/store/`), explicitly tracing the `defwidget@files` `"~"` defect, single-row `WorkspaceSwitcher` bottleneck, and Electron/WebView security surfaces
  - layer: L1
  - depends_on: [LRN-001]
  - owned_paths: blueprints/learn/files/emain/, blueprints/learn/files/frontend/, blueprints/learn/emain/, blueprints/learn/frontend/, verify/gates/gate_lrn_frontend.sh
  - oracle: verify/gates/gate_lrn_frontend.sh
  - tier: T1
  - budget: loc<4500
  - capability: [waveterm-frontend-learn]
  - canon: [C-WAVETERM-UPSTREAM, C-WAVE-PREVIEW, C-WAVE-TABBAR, C-WAVE-WS-SWITCH]

- [x] [LRN-004] Execute `canon` + `why`-depth learn pass over `zenpi`'s two-layer workspace/worktree tab architecture (`src/project_workspace.rs`, `src/directory_picker.rs`, `src/tui.rs` L3520–4080 & L10510–10790) and freeze both the **Zenterm Visual Craft & Design Token Canon** ("做漂亮点") and the **Zenterm Security Threat-Model Canon** (UDS/`PEERCRED`, OSC 52/8/CSI-21t, bracketed-paste, SSH MITM, zero-JS preview)
  - layer: L1
  - depends_on: [LRN-001]
  - owned_paths: blueprints/learn/canon/zenpi_two_layer_tabs.md, blueprints/learn/canon/zenterm_visual_craft_tokens.md, blueprints/learn/canon/zenterm_security_threat_model.md, verify/gates/gate_lrn_zenpi_canon.sh
  - oracle: verify/gates/gate_lrn_zenpi_canon.sh
  - tier: T1
  - budget: loc<3000
  - capability: [zenpi-ux-security-canon]
  - canon: [C-ZENPI-WS, C-ZENPI-TUI]

- [x] [LRN-005] Author clean-room Rust `transform`-mode contracts (`target_contract.md`, `mapping_policy.tsv`, `validation_policy.md`, `traceability_index.tsv`, `rationale/`, `file_learn_index.tsv`, `folder_learn_index.tsv`) mapping 100% of in-scope WaveTerm rows to clean-room Rust crates with zero unmapped P0 gaps, and pass non-author `review` on sampled `why`-depth `[V]`/`[I]` entries
  - layer: L1
  - depends_on: [LRN-002, LRN-003, LRN-004]
  - owned_paths: blueprints/learn/target_contract.md, blueprints/learn/mapping_policy.tsv, blueprints/learn/validation_policy.md, blueprints/learn/traceability_index.tsv, blueprints/learn/rationale/, blueprints/learn/file_learn_index.tsv, blueprints/learn/folder_learn_index.tsv, verify/gates/gate_lrn_transform_contract.sh
  - oracle: verify/gates/gate_lrn_transform_contract.sh
  - tier: T1
  - budget: loc<4000
  - capability: [rust-transform-contract]
  - canon: [C-WAVETERM-UPSTREAM]

- [x] [LRN-006] Build Frozen Behavioral & Adversarial Security Golden Fixture Suite (`platform/learn_fixtures/`): VT/OSC 7/52/8/133/16162 streams, binary `LayoutState` action replay traces, 5-level hot-CWD transition vectors, AND security attack corpora (OSC 52 `?` exfil & `> 64 KiB` bombs, OSC 8 `javascript:`/`file:` spoof links, `CSI 21 t` leaks, `\x1b[201~` bracketed-paste escape injections, `../../` & symlink VFS escapes, Markdown `<script>` XSS payloads, bad SSH host keys)
  - layer: L1
  - depends_on: [LRN-005]
  - owned_paths: platform/learn_fixtures/, verify/gates/gate_lrn_diff_fixtures.sh
  - oracle: verify/gates/gate_lrn_diff_fixtures.sh
  - tier: T1
  - budget: loc<3500
  - capability: [waveterm-security-fixtures]
  - canon: [C-WAVETERM-UPSTREAM]

- [x] [LRN-007] Termius 1:1 `learn` Dossier, Gap vs Difference Matrix & Normative Replacement Spec (`blueprints/learn/termius/`, `blueprints/V15_TERMIUS_REPLACE_SPEC.md`, GitHub Issue `#2`): lock `source_manifest.tsv` (`T-SRC-01..10`) across all Termius official docs and Zenterm `v1.4.2` (`a9d6e16`) codebase ground truth; map all 34 Termius capabilities 1:1 in `gap_diff_matrix.tsv` (`ADVANTAGE` / `GAP` / `DIFFERENCE`); document `what`/`how`/`why` depth in `termius_1to1_dossier.md`; lock operator rulings `DEC-09..DEC-16` in `OPEN_DECISIONS.md` and freeze the phased `v1.5.0`–`v3.0.0` normative spec (`C-ZT-TERMIUS-SPEC`)
  - layer: L1
  - depends_on: [LRN-006]
  - owned_paths: blueprints/learn/termius/, blueprints/V15_TERMIUS_REPLACE_SPEC.md, verify/gates/gate_lrn_termius.sh
  - oracle: verify/gates/gate_lrn_termius.sh
  - tier: T0
  - budget: loc<1500
  - est_loc: 460
  - estimate_basis: source_manifest.tsv + gap_diff_matrix.tsv + termius_1to1_dossier.md + V15_TERMIUS_REPLACE_SPEC.md + gate_lrn_termius.sh
  - capability: [termius-1to1-learn]
  - canon: [C-ZT-TERMIUS-SPEC]

## Decisions

- DECIDE external_readonly_waveterm_ref=cache_outside_zenterm_repo because `DEC-01` locks a clean-room private pure-Rust repo with zero upstream code retained, yet 1:1 `learn` still needs exact immutable SHA-256 traceability against `wavetermdev/waveterm` (`2583a631`); else committing WaveTerm into `zenterm` pollutes history and forces a messy deletion phase.
- DECIDE security_adversarial_fixtures_in_wave0=mandatory because security is a co-equal pillar with performance (`DEC-02`), so freezing concrete exploit payloads (OSC 52 `?`, paste escape, path traversal, MITM SSH, Markdown XSS) in `LRN-006` turns security requirements into deterministic red/green oracle tests for every Rust crate; else security degrades into unchecked prose.
- DECIDE drop_tsunami_and_waveai_at_manifest=true because `DEC-03` locks strict term-first scope, eliminating ~49k LOC of non-terminal Go-VDOM/AI/telemetry code and its security attack surface before a single Rust crate is created; else unnecessary scope delays v1.0 and bloats binary/memory footprint.
