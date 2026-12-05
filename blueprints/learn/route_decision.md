# Learn Route Decision (`LRN-001`)

Source: external read-only `~/.cache/zenterm-ref/waveterm` @ `2583a631b799234aa378f2ed9c3afbbf2b9558af` (`v0.14.6-beta.1`), 1080 tracked files. Mode: `understand` (1:1 per file + per folder) feeding `transform` contracts (`LRN-005`).

## Coverage

- `source_manifest.tsv`: one row per tracked file (`WT-0001..WT-1080`), sha256 of the pinned blob.
- `disposition_matrix.tsv`: every row classified into exactly one of `harden_port`, `redesign_clean`, `port_p0`, `port_p1`, `clean_port`, `replace_redesign`, `drop_out_of_scope`.
- In scope (needs a 1:1 note): 518 files (`LRN-002`: `cmd/`, `pkg/`, `db/`; `LRN-003`: `emain/`, `frontend/`). Dropped (audit only, no note): 562 files.
- Per-file note path: `blueprints/learn/files/<source_path>_learn.md`. Folder note path: `blueprints/learn/<folder>/current_folder_learn.md` for every ancestor folder of an in-scope file.

## Decisions

- DECIDE learn_mode=understand_then_transform because zenterm is a clean-room rewrite (`DEC-01`) that needs invariants, not code; else a code-to-code transform would import upstream structure.
- DECIDE per_file_depth=how_default_with_why_for_33_core_files because `why` on all 518 files exceeds the `loc<4500` budget per item while the 33 listed core files (store, RPC, PTY, SSH, layout, OSC, tabbar, preview, Electron main) carry the decisions zenterm must re-justify; else raise budgets and deepen all `harden_port` files.
- DECIDE folder_depth=why_for_harden_redesign_port_p0_replace because folder notes explain decomposition and boundaries, which is where zenterm's crate split is decided; else `how` for all folders.
- DECIDE test_style_asset_files=what because `_test.go`, `.test.ts`, `.scss`, `.css`, `.json` rows document fixtures and styling rather than decisions; else `how`.
- DECIDE drop_scope=tsunami_vdom_waveapp_builder_aiusechat_aipanel_telemetry_wcloud_onboarding_webview_codegen_docs_assets_ci because `DEC-03` cuts them and they hold no terminal/layout/files invariant; else audit them at `what` depth in a later revision.
- DECIDE upstream_tests_dropped=audit_only because `LRN-006` fixtures are authored independently from behavior notes, never copied; else port selected cases as fixtures with provenance rows.
- DECIDE route=in_session_subagents_high_reasoning because why-depth notes need careful reading and the run substrate is in-session (`frozen_decisions.md`); else cron+tmux relay.
- DECIDE depth_root=blueprints/learn because one `check_depth.py --map depth_map.tsv blueprints/learn` run then covers file, folder, and rationale notes; else run per subtree with separate maps.
