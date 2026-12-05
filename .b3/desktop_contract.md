# MST-004 desktop assembly contract — frozen by master

Crate `app/zenterm-desktop` (package `zenterm-desktop`, binary `zenterm-desktop`), a workspace member (`"app/*"`).
Thin: ≤ 1,500 non-comment LOC. It only wires existing crates: no new domain logic. Logic that is missing
belongs in its owning crate (the master routes such fixes as repair work).

## Normal launch
1. Init gpui `Application`; load `zenterm-config` (settings + widgets, watched).
2. Start the daemon in-process (`zenterm-srv` in-process API) on `zenterm_config::paths::socket_path()` (0600, PEERCRED), sharing the store, the HotCwdBus and the WPS broker with the UI.
3. Build a `BlockViewRegistry` with `TermViewFactory`, `FilesViewFactory`, `PreviewViewFactory`, `SysinfoFactory`, `ProcessesFactory`.
4. `zenterm_window_shell::open_main_window(cx, ShellDeps { .. })`; restore workspaces/tabs/layouts from the store; on first run create one workspace at the launch directory (or `$HOME` when launched from Finder) whose Main tab holds one terminal block.
5. Print `ZT_FIRST_FRAME` (stdout, flushed) when the first frame has painted.
6. macOS menus (App/Edit/View/Window), Quit = last-workspace guard semantics, theme follows system appearance unless overridden.

## Probe mode: `zenterm-desktop --probe <name>` (real window + real srv + real factories, temp `ZENTERM_HOME` honoured)
Each probe prints its `ZT_*` lines on stdout and exits 0 on success, non-zero on failure.
| probe | does | prints |
|---|---|---|
| `latency` | focus a terminal running `cat` in raw mode; inject ≥ 200 key events through the window's real key dispatch; time from dispatch to the painted frame containing the echoed glyph | `ZT_P95_US=<n>` |
| `flood` | terminal runs `cat` of a pre-generated 100 MB file; time from start until the last byte is parsed and a frame painted | `ZT_FLOOD_MS=<n>` |
| `stress` | build 10 workspaces × 5 tabs × 4 panes (terminals may run a light idle process); cycle tabs/workspaces for ≥ 2 s measuring frame times | `ZT_STRESS_LAYOUT=10x5x4`, `ZT_STRESS_P95_FRAME_MS=<n>` |
| `hotcwd` | split: terminal + files. Local: shell `cd` → files pane location updated. SSH: same through a loopback in-process russh server whose session runs a local shell with zenterm shell integration. Keyboard focus must stay in the terminal | `ZT_HOTCWD_LOCAL_MS=<n>`, `ZT_HOTCWD_SSH_MS=<n>`, `ZT_FOCUS_STEAL=0` |
| `security` | replay `platform/learn_fixtures/security` through the assembled blocks: vt/osc16162 via PTY output into a term block, paste via the term paste path, link via the link click path, vfs/markdown/svg via files/preview blocks | `ZT_SECURITY_CASES=<n>`, `ZT_SECURITY_FAILURES=0` |
| `ime` | drive the term block's `EntityInputHandler` with marked text `你` then commit `你好`; read bytes written to the PTY | `ZT_IME_COMMIT=你好` |

## Golden mode: `zenterm-desktop --golden main --theme dark|light`
Same protocol as `.b3/leaf_contract.md` "Golden scenes" (opaque 1280×800, deterministic, prints `ZT_GOLDEN_READY`): two workspaces (one SSH-styled), Main tab active with a split of a terminal (fixed replayed content, no live shell) and a files pane over an embedded fixture tree, one GitWorktree tab with a branch pill. Baselines: `app/zenterm-desktop/tests/golden/main-{dark,light}.png`, approved by master in `verify/golden_approved/desktop.sha256`.

## Budgets (oracle `verify/gates/gate_mst_desktop_e2e.sh`)
Cold start to first frame ≤ 100 ms (best of 5), idle RSS ≤ 45 MB after 3 s, zero TCP/UDP sockets, socket 0600, key-to-photon p95 ≤ 4 ms, 100 MB flood < 1 s, stress p95 frame ≤ 16.7 ms, hot-CWD sync ≤ 100 ms local and SSH with zero focus steal, security corpus 0 failures, CJK IME commit.

## zt request events (from TRM-003)
`zenterm-sh` publishes push requests to the daemon as `event.publish` with topic `zt:<verb>` (`zt:view`, `zt:edit`, `zt:notify`, `zt:badge`, `zt:focus`, `zt:term`, `zt:run`, `zt:ssh`, `zt:meta.set`). Payload: the same JSON as the in-band form (`verb`, plus `path`, `kind`, `url`, `body`, `title`, `icon`, `target`, `argv`, `shell_cmd` as applicable) and `block` from `ZENTERM_BLOCK`. In-band `OSC 16162;zt;{json}` arrives as `TermSignal::ZtRequest` with the same JSON. The desktop subscribes to `zt:**` and handles both paths identically through `ShellHostApi` (view/edit → open preview block, notify → toast, badge → header badge, focus → focus block, term/run/ssh → new term block, meta.set → block meta).
