# 00_Master — Read-Only Gantt Projection

> **READ-ONLY PROJECTION** generated from `blueprints/00_Master_Blueprint.md` (`blueprint_id: top`, `sha256: 9cf550ef661b807d`).
> Do not edit manually or parse back as authority (b3ehive Law 1).

- Items: **10** | Accepted `[x]`: **9** | Submitted `[_]`: **0** | Open `[ ]`: **1** | Total Est LOC: **1,150**

| Layer | Mark | ID | Title | Est / Budget | Depends On | Oracle |
|:---:|:---:|:---:|---|:---:|---|---|
| `L0` | `[x]` | `MST-001` | Bootstrap private clean-room `zenkit-labs/zenterm` repo at `/Users/mac/Github/zenterm`, finalize `DEC-01..DEC-08` freeze receipt (`blueprints/canon/frozen_decisions.md`), pin external read-only WaveTerm (`2583a631` @ `~/.cache/zenterm-ref/waveterm`) & `zenpi` (`833c508`) reference paths, pin Rust `1.97.1+` + `cargo-deny` + `cargo-audit` + Go `1.26.5` (external oracle only), and record host tools in `verify/instruments.tsv` | `loc<1200` | `—` | `verify/gates/gate_mst_env_freeze.sh` |
| `L1` | `[x]` | `MST-002` | Wave-0 1:1 Learn & Security Threat-Model Closure Gate: master re-runs `learn` coverage (`source_manifest.tsv` 100% accounted), `check_depth.py`, non-author `why` review, Rust clean-room transform contract (`learn#LRN-005`), and behavioral + adversarial security golden fixtures (`learn#LRN-006`) before authorizing Wave-1 Rust builds | `loc<1000` | `[MST-001, learn#LRN-005, learn#LRN-006]` | `verify/gates/gate_mst_wave0_learn.sh` |
| `L3` | `[x]` | `MST-003` | Wave-1 All-Leaf Closure, Security Audit & Visual Craft Gate: verify `term#TRM-005`, `chrome#CHR-004`, and `files#FIL-004` independent closure gates, run workspace-wide `cargo-deny` + `cargo-audit` + `#![forbid(unsafe_code)]` allowlist audit, confirm Dark/Light golden UI snapshots, and pass `b3ehive validate boundaries` (`0` sibling/reverse/Rule-of-Two violations) | `loc<1000` | `[MST-002, term#TRM-005, chrome#CHR-004, files#FIL-004]` | `verify/gates/gate_mst_wave1_leaves.sh` |
| `L4` | `[x]` | `MST-004` | Assemble thin `app/zenterm-desktop/` pure-Rust GPUI binary wiring `zenterm-srv` + `chrome` shell + `term` and `files` `BlockViewFactory` registrations, and pass full cross-leaf Performance + Security + Craft E2E Acceptance (`<= 100 ms` cold start, `<= 45 MB` idle RSS, `<= 4 ms` key-to-photon, `100 MB` flood `< 1.0 s`, 10-workspace × 5-tab × 4-pane stress, live local+SSH hot-CWD sync `<= 100 ms` with zero focus steal, zero TCP ports bound, OSC 52/8/paste/SSH-MITM/path-traversal exploit rejections, CJK IME, and Dark/Light golden renders) | `loc<3500` | `[MST-003]` | `verify/gates/gate_mst_desktop_e2e.sh` |
| `L4` | `[x]` | `MST-005` | Final Zenterm v1.0 Signed Release & Closure: build signed macOS ARM64 `.app`/`.dmg` + Linux desktop + stripped static `musl` `zenterm-sh` (`<= 6 MB`) release bundles, generate CycloneDX SBOM & final `cargo-audit`/`cargo-deny` security receipt, verify zero upstream legacy files in repo, re-run full `b3ehive validate stack|boundaries|export-ir`, and publish v1.0 closure report | `loc<2500` | `[MST-004]` | `verify/gates/gate_stack_all.sh` |
| `L4` | `[x]` | `MST-006` | Assemble Zenterm v1.1 (`blueprints/ENV_SETTINGS_SPEC.md`): register the `settings` factory in `app/zenterm-desktop`, give the window shell its env sources (live config dir + `zenterm-secrets`), wire the daemon event pumps on the first frame **or** 500 ms after the window opens (§9, idempotent), add `packaging/author.env` and export it from `packaging/build_release.sh` and both CI workflows, bump the workspace to `1.1.0`, extend the Linux smoke workflow to require `ZT_FIRST_FRAME` on at least one display setup, and pass a headless assembly gate (fmt/clippy/tests, env end-to-end through the in-process daemon, deny/audit/unsafe/secret scan, release build) | `loc<1500` | `[MST-005, plt#PLT-008, term#TRM-006, chrome#CHR-005]` | `verify/gates/gate_mst_v11_assembly.sh` |
| `L4` | `[ ]` | `MST-007` | Operator test session and Zenterm v1.1.0 release: the operator fills `packaging/author.env`; in one operator-scheduled GUI session, render and approve the `settings-env`/`settings-about` Dark/Light goldens and run the desktop probes listed in `docs/COMMUNITY_TESTING.md`; then rebuild, publish GitHub pre-release `v1.1.0` (macOS dmg + `zt` + SBOM + SHA256SUMS; Linux tarball from CI) and record the v1.1 closure report | `loc<800` | `[MST-006]` | `verify/gates/gate_mst_v11_release.sh` |
| `L4` | `[x]` | `MST-008` | Assemble Zenterm v1.2 (`blueprints/V12_FIXES_SPEC.md`): `app/zenterm-desktop` starts `zenterm-jobd` (detached, own process group) when its socket does not answer, uses the durable backend for local terminals unless `term.durable = false`, honours `term.resume_agents`, kills and removes its jobs on a normal quit only (a crash leaves them running), shows the restore toasts; packaging ships `zenterm-jobd` in `.app` `Contents/MacOS/` and the Linux tarball; `docs/COMMUNITY_TESTING.md` gains the v1.2 crash-recovery and shortcut probes; workspace bumped to `1.2.0`; headless assembly gate: holder start/discovery, headless crash (child killed without quit hooks) → restart reattaches the live job with a fake agent still running, normal quit leaves zero jobs, packaging contents, fmt/clippy/tests/deny/audit/unsafe/secret scan, release build | `700 / loc<1500` | `[MST-006, term#TRM-007, term#TRM-008, chrome#CHR-006, chrome#CHR-007]` | `verify/gates/gate_mst_v12_assembly.sh` |
| `L4` | `[x]` | `MST-009` | Assemble Zenterm v1.3 (`blueprints/V13_BENTO_REORDER_SPEC.md` §2.3): workspace `1.3.0`; release build `Zenterm-1.3.0-arm64.dmg` / `Zenterm.app` (with `zenterm-jobd`); `docs/COMMUNITY_TESTING.md` v1.3 probes (drag TAB / PAGE, drag + snap a divider, double-click balance, window resize); headless assembly gate: dependencies accepted, crate checks, non-regression of every v1.2 gate plus `gate_plt_bento`, `gate_chr_reorder`, `gate_chr_bento`, deny / audit / unsafe / secret scan, release build + codesign + bundle contents, Linux compile check | `250 / loc<800` | `[MST-008, plt#PLT-009, chrome#CHR-008, chrome#CHR-009]` | `verify/gates/gate_mst_v13_assembly.sh` |
| `L4` | `[x]` | `MST-010` | Assemble and release Zenterm v1.3.1 (`blueprints/V131_ENV_PASTE_SPEC.md` §2.4): workspace `1.3.1`; release build `Zenterm-1.3.1-arm64.dmg` / `Zenterm.app` (with `zenterm-jobd`); desktop passes `ShellDeps::state_file` and reads the theme pin with `read_theme_pin`; `docs/COMMUNITY_TESTING.md` v1.3.1 paste + theme / crash-restore probes; headless assembly gate: dependencies accepted, crate checks, non-regression of every v1.1–v1.3 item gate plus `gate_plt_env_import`, `gate_plt_theme`, `gate_chr_settings_paste`, `gate_chr_theme_state`, deny / audit / unsafe / secret scan, release build + codesign + bundle contents, Linux compile check; then (operator-authorised) commit, push `main`, tag `v1.3.1`, GitHub pre-release with the macOS assets, notes covering v1.2 + v1.3 + v1.3.1 | `200 / loc<800` | `[MST-009, plt#PLT-010, plt#PLT-011, chrome#CHR-010, chrome#CHR-011]` | `verify/gates/gate_mst_v131_assembly.sh` |

```mermaid
flowchart LR
    MST_001["MST-001 [x]"]
    MST_002["MST-002 [x]"]
    MST_003["MST-003 [x]"]
    MST_004["MST-004 [x]"]
    MST_005["MST-005 [x]"]
    MST_006["MST-006 [x]"]
    MST_007["MST-007 [ ]"]
    MST_008["MST-008 [x]"]
    MST_009["MST-009 [x]"]
    MST_010["MST-010 [x]"]
    MST_001 --> MST_002
    MST_002 --> MST_003
    MST_003 --> MST_004
    MST_004 --> MST_005
    MST_005 --> MST_006
    MST_006 --> MST_007
    MST_006 --> MST_008
    MST_008 --> MST_009
    MST_009 --> MST_010
```
