# Linux v1.6.1 — Grill Report Round 2 (`192.168.50.220`)

- **Date**: 2026-12-11 · **Host**: `sansha@192.168.50.220` (Ubuntu 24.04.4 LTS `x86_64`, 32 CPUs, 92 GiB RAM, Mesa `25.2.8` lavapipe)
- **macOS Reference**: `v1.6.1` (`8df585560663a07a65a889c04ca6988f521b726c`)
- **Blueprint Updated**: `blueprints/LINUX_V161_PORT_BLUEPRINT.md` `rev 1` → `rev 2` (shared modal/settings/files layout invariants propagated to `blueprints/WINDOWS_V161_PORT_BLUEPRINT.md`)
- **Raw Receipt**: `verify/receipts/linux_v161_r2.log`

## 1. Round 2 Verification Summary & Round 1 Fix Regression

| Check | Result |
|---|---|
| `verify/gates/gate_linux_v161.sh` (all 8 stages) | **PASS** (`PASS gate_linux_v161`) |
| `cargo test --workspace` | **PASS** (exit 0, 0 failures) |
| `linux_missing_bus_fails_closed` (`--ignored`) | **PASS** (`SecretError::Unavailable`, zero plaintext fallback) |
| Release tarball `zenterm-1.6.1-x86_64-linux.tar.gz` | 26 MB (`971a6d02bd271dc423ce432c3336c9688d02e9b2e14878ab8a62e797482154be`, `sha256sum -c` OK) |
| Daemon / jobd sockets & network exposure | `0600` `$XDG_RUNTIME_DIR/zenterm/jobs.sock`, zero TCP/UDP sockets opened |
| Cold start (`Xvfb` + `openbox` normal bash) | `main_to_run_ms=82.2`, `server_ready_ms=82.2`, `window_open_ms=118.5`, `first_frame_ms=119.0` |
| Idle RSS (`LP_NUM_THREADS=4` lavapipe) | `227,604 KiB` (~222 MiB, within ≤ 260 MB lavapipe budget) |
| Live X11 shortcuts (`xdotool`) | `leaves_initial=1` → `Ctrl+Shift+D` → `2` → `Ctrl+Alt+D` → `3` → `Ctrl+Shift+E` → `4` |
| Bare `Ctrl+C` terminal supremacy | **PASS** (`^C` sent to bash, `sleep 25` terminated: `before=3 after=2`) |
| `zenterm-jobd` crash survival | **PASS** (`jobd_pid=3403818 alive_after_sigkill=yes sock=yes` after `kill -9 zenterm-desktop`) |
| `--probe stress` (`10×5×4 = 200` mounted panes) | `ZT_STRESS_P95_FRAME_MS=16.0` (`p50=16.0 p95=16.0 p99=16.0 max=16.0 n=156`; `switch_ms p50=2.1 p95=2.4 max=3.0`) |
| Round 1 visual fixes (`GR1-1`..`GR1-4`, 7 screenshots) | **PASS** — zero duplicate window controls on SSD Openbox, bright opaque light L1 tabbar, unclipped `local / … / Github / zenterm` breadcrumb, `≡` app-menu dropdown renders cleanly with right-aligned Linux shortcuts |
| Live unlocked `oo7` Secret Service (`linux_secret_service_live_round_trip`) | **FAIL** in R2 harness — `Default_5fkeyring` alias resolved but remained `Locked = true` under headless `printf "" \| gnome-keyring-daemon --unlock` (`GR2-4`) |

## 2. Adversarial Findings & Fixes Applied

| ID | Severity | Finding (Observed Evidence) | Fix Applied |
|---|---|---|---|
| **GR2-1** | Red | **Command Palette (`Ctrl+Shift+K`, `r2_command_palette.png`) severe row text overlap & input hint overflow.** At `w=560 px`, the query placeholder lacked `flex_1 min_w_0 overflow_hidden whitespace_nowrap text_ellipsis` and `"↵ run · esc close"` lacked `flex_none whitespace_nowrap`, pushing the hint outside the white card onto the dim scrim; each row laid out `title` and `subtitle` side-by-side without truncation bounds, causing pixel-on-pixel collision under wider Linux font metrics. Auth/TOFU/MITM modal width (`480 px`) was also tight for `Presented: SHA256:<43 chars>` in `DejaVu Sans Mono`. | In `targets/chrome/crates/zenterm-window-shell/src/view/overlays.rs`: widened `command-palette-card` to `640 px` (`max_h 480 px`, `overflow_hidden`), added `.gap().min_w_0().overflow_hidden()` + `.flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis()` on the query display and `.flex_none().whitespace_nowrap()` on `"↵ run · esc close"`, and refactored each row to leading `.flex_none()` category badge + `.flex_1().min_w_0().flex_col()` stacked `title` and muted `subtitle` (both single-line ellipsized). Widened `auth-modal-card` to `540 px` with `.overflow_hidden()` so full SHA-256 fingerprints stay intact and unclipped without ellipsis. |
| **GR2-2** | Red | **Settings `Paste bash` placeholder last line clipped vertically (`r2_settings.png`).** `render_paste()` clamped `visible` to `MIN_LINES = 4` even when displaying the 5-line `PLACEHOLDER`, and omitted the `2 px` top/bottom `border_1()` height inside border-box sizing, slicing `export RUST_LOG=debug` horizontally in half. | In `targets/chrome/crates/zenterm-settings-view/src/view/paste.rs`: sized `visible` from `PLACEHOLDER.split('\n').count().clamp(MIN_LINES, MAX_LINES)` while `text.is_empty() && !focused`, and added `+ 2.0` px for `border_1()`. |
| **GR2-3** | Yellow | **Narrow 1/3-width Files pane (~410 px) toolbar overflow & hard-clipped filenames (`r2_split_and_files.png`).** Long Linux prompt titles (`sansha@sansha-MotherBoard-Series: ~/src/zenterm`) let the `Following …` pill expand to ~190 px, clipping `⇄ Dual` to `⇄ Du` and pushing the filter magnifier off-screen; row filename `div` lacked `flex_1 min_w(0)` inside its flex wrapper so truncated names (`blueprin`, `Cargo.lo`) clipped without `…`. | In `targets/files/crates/zenterm-files-view/src/view.rs`: capped the `Following <label>` text span at `max_w(px(112.0))` with `min_w(0).overflow_hidden().whitespace_nowrap().text_ellipsis()`, tightened `toolbar()` horizontal padding/gap (`th.space(1) + px(2.0)`, `overflow_hidden`), and added `flex_1 min_w(px(0.0))` on `row()`'s filename label so GPUI renders proper ellipsis `…`. |
| **GR2-4** | Red | **Live `oo7` Secret Service test lacked verified unlocked round-trip & diagnostic error message.** `busctl` confirmed `Default_5fkeyring` resolved as `default` alias with `Locked = true`, proving fail-closed rejection worked, while bare `assert!(KeychainStore::is_supported_runtime())` masked the underlying `SecretError`. | In `platform/crates/zenterm-secrets/src/keychain.rs`: added dedicated `#[ignore]` test `linux_locked_collection_fails_closed` asserting `SecretError::Backend` mentioning `"locked"`, and enriched `linux_secret_service_live_round_trip` failure panic to print the probe `SecretError`. Round 3 executes all three real D-Bus tests: missing bus, locked collection, and genuinely unlocked `org.freedesktop.secrets` `default` collection round-trip (Unicode + rotate + delete). |
| **GR2-5** | Yellow | **Coverage gaps deferred to Round 3: composited X11 CSD, Wayland `wl_seat`, HostsView visual audit, and static musl `zt`.** R2 tested uncomposited Openbox (SSD) and had not yet installed `picom`, `sway` (`grim`), or verified HostsView/Dual-Pane visuals or `x86_64-unknown-linux-musl` `zenterm-sh`. | Round 3 installs `picom`, `sway`, `grim`, and `musl-tools` on `50.220`, visually verifies `r3_command_palette.png`, `r3_settings.png`, `r3_split_and_files.png`, `r3_hosts_view.png`, `r3_csd_picom.png` (client `− □ ×`), and `r3_wayland_sway.png` (real Wayland frame with `wl_seat`), and checks static musl `zenterm-sh` packaging. |
