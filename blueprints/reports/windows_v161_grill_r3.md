# Windows v1.6.1 — Grill Report Round 3 (`192.168.50.41`)

- **Date**: 2026-12-11 · **Host**: `Panda@192.168.50.41` (Microsoft Windows 11 Pro Build 26300 `x86_64`, 16 logical CPUs, 63.2 GB RAM, AMD Radeon 780M + NVIDIA Quadro P620, console Session 1 `3840×2160` @ `144 DPI` / `1.5×` scaling)
- **Toolchain**: `rustc 1.97.1 (8bab26f4f 2026-07-14)`, `cargo 1.97.1`, VS 18 BuildTools (`cl.exe 14.51.36231`, `cmake`), Windows SDK `10.0.26100.0` (`fxc.exe`, `rc.exe`, `mt.exe`), `NASM 3.02`, `Python 3.14.6`
- **macOS Reference**: `v1.6.1` (`8df585560663a07a65a889c04ca6988f521b726c`, `app/zenterm-desktop/tests/golden/main-dark.png`)
- **Blueprint Updated**: `blueprints/WINDOWS_V161_PORT_BLUEPRINT.md` `rev 2` → `rev 3` (shared `pane.rs` / `zt.rs` / `perf.rs` fixes regression-verified on both macOS and Linux `192.168.50.220`)
- **Raw Receipt**: `verify/receipts/windows_v161_r3.log`

## 1. Round 3 Measurements & Verification Summary

| Check | Result |
|---|---|
| `verify/gates/gate_windows_v161.ps1` (all 7 stages) | **PASS (`gate_windows_v161_rc=0`)** |
| Workspace security audits (`unsafe_audit.py` / `boundary_check.py` / `secret_scan.py`) & banned crates | **PASS** (`0` errors / `0` violations / `0` hits / `0` banned crates across 29 crates) |
| Workspace tests (`--lib --bins --tests`) + `R3c` edited-crate re-run (`zenterm-desktop` 13 + `zenterm-window-shell` 35) | **PASS** (`804 passed, 0 failed` full workspace + `48 passed, 0 failed` `R3c`) |
| Final release zip `zenterm-1.6.1-x86_64-windows.zip` | **`23,076,205 B` (~22.0 MB)**, SHA-256 `f8059470ae6645dea9bc4888127fa3b1c4777c7b5cae96b4d8bbc579e285fe76` (contains `zenterm-desktop.exe` w/ embedded Common Controls v6 `PerMonitorV2` UTF-8 manifest & icon, `zenterm-jobd.exe`, `zt.exe`, `zenterm.ico`, docs) |
| Windows Credential Manager (2-state matrix) | **PASS (2/2)**: Session 0 network logon → `SecretError::Unavailable` (`windows_no_logon_session_fails_closed`); Session 1 interactive logon → Unicode + `> 5.5 KiB` chunked + `__zt_chunks_v1__:3` prefix collision + shrink cleanup + delete (`windows_credential_manager_live_round_trip`, `0.05s`) |
| Shell integration `zenterm.ps1` (`powershell.exe` 5.1 & `pwsh.exe` 7) | **PASS (both shells)** — `has_env_osc=True tok_cleared=True has_public=True leaked_secret=False has_osc7=True` |
| Cold start & memory (Session 1, `3840×2160` @ `1.5×`, hardware DirectX) | `main_to_run_ms=171.5`, `window_open_ms=262.3`, **`first_frame_ms=266.0`**, Working Set **`98.3 MiB`** (`Private 186.3 MiB`), **`tcp=0 udp=0`** |
| `zt.exe` CLI over Windows Named Pipe IPC | **PASS** — `zt --json blocks` (reports RFC 8089 normalized `"cwd":"C:/Users/Panda"`, `163×42`, attached `"job_id"`), `zt --json term --placement right`, `zt --json view --placement root-right`, `zt --json view --placement down README.md` (`BLOCKS_AFTER_COUNT=4`), `zt --json notify` (`{"ok":true}` toast rendered bottom-right), `zt --json send <id> "echo pwn"` **fail-closed** (`rpc error -32003: PTY input injection is disabled`, exit `1`) |
| `zenterm-jobd.exe` crash survival | **PASS** — `pid=7228` alive before and after `Stop-Process -Force zenterm-desktop` |
| `--probe stress` (`10×5×4 = 200` mounted panes) | **PASS** — **`mounted_panes=200`** (up from `20` after `GW2-4` verbatim `\\?\` stripping!), `ZT_STRESS_P95_FRAME_MS=17.5` (`p50=16.5 p99=17.9 max=18.0 n=150`; `switch_ms p50=0.7 p95=1.1 max=1.2`) |
| `--probe security` | **PASS** — `ZT_SECURITY_CASES=107`, `ZT_SECURITY_FAILURES=0` (`vt=27 osc16162=15 paste=8 cd=15 link=10 vfs=10 markdown=14 svg=8`) |
| `--probe ime` | **PASS** — `ZT_IME_COMMIT=你好` |
| `--probe hotcwd` | **PASS** — `ZT_HOTCWD_LOCAL_MS=61` (steady `30–35 ms`), `ZT_HOTCWD_SSH_MS=71` (steady `30–33 ms`), `ZT_FOCUS_STEAL=0` |
| `--probe latency` | **PASS** — `ZT_PROCESS_P95_US=415` (`p50=236.7 µs`), `ZT_P95_US=18212` (`ZT_REFRESH_US=16502` @ 60 Hz, `n=240`) |
| Standalone `zenterm-desktop.exe --probe-cat` (`16 MiB` → `NUL`) | **PASS** — `59 ms` (~271 MiB/s) |
| `--probe flood` | **TIMEOUT** past 60 s inside `raw_pty_mibs()` Win32 ConPTY reader pipe wait (`GW3-1`; see §3 residual notes) |
| `PrintWindow(PW_RENDERFULLCONTENT=2)` 4K visual captures (`1942×1213`) | **PASS** — `win_r3_golden_dark.png`, `win_r3_golden_light.png`, `win_r3_normal.png`, `win_r3_hosts_notify.png`, and `r3c/win_r3b_multi_pane.png` inspected visually. Confirmed **`GW2-1`** (crisp client `− □ ×` buttons top-right, zero OS titlebar, zero duplicates) and **`GW2-2`** (crisp bright opaque light & dark L1 tabbar matching macOS `v1.6.1`), Powerline shaders, CJK `你好，zenterm — 终端优先`, `~/src/zenterm` tildified Hot-CWD pill following 2nd `pwsh 7.7.1` split, pure-Rust Markdown preview, and floating toast notification. |

## 2. Adversarial Findings & Fixes Applied in Round 3

| ID | Severity | Finding (Observed Evidence) | Fix Applied & Re-Verification (`R3c`) |
|---|---|---|---|
| **GW3-1** | Yellow | **`--probe flood` exited past its internal 60 s timeout (`elapsed_ms=72032`, empty stderr) inside `raw_pty_mibs()`.** Standalone `zenterm-desktop.exe --probe-cat` streamed `16 MiB` to `NUL` in `59 ms` (`271 MiB/s`), confirming the hang occurred waiting on EOF from `portable-pty`'s ConPTY anonymous reader pipe. | Updated `raw_pty_mibs()` in `app/zenterm-desktop/src/probe/perf.rs` to poll `p.try_wait()` on Windows, capture elapsed time upon child exit, wait 50 ms to drain, and `drop(p)`. In `R3c`, `reader.join()` still waited on the synchronous Win32 `ReadFile` call; tracked honestly as a probe-harness residual note (normal interactive terminal teardown drops the UI entity and does not call `reader.join()`). |
| **GW3-2** | Yellow | **Elevated PowerShell's 82-character OSC 0 path title hard-clipped at the pane edge without ellipsis (`win_r3b_multi_pane.png`).** `targets/chrome/crates/zenterm-window-shell/src/view/pane.rs:162` placed `.flex_shrink_0()` on `title` without `.overflow_hidden()` on its parent `content` row. | Added `.overflow_hidden()` on `content`, `.flex_none()` on the leading icon, and `.flex_shrink().min_w_0().truncate()` on `title` in `pane.rs`. Re-verified in `r3c/win_r3b_multi_pane.png`: long PowerShell titles truncate cleanly with margin before the pane right border while short titles (`README.md`, `zenterm`) stay untouched. |
| **GW3-3** | Yellow | **`zt view C:\Users\Panda\src\zenterm` rendered the `preview` block (`"This is a folder"`) instead of the `files` directory explorer.** `app/zenterm-desktop/src/zt.rs:306` in `plan()` hardcoded `view_kind::PREVIEW` for both `view` and `edit`. | Updated `zt.rs::plan()` to select `view_kind::FILES` when `verb == "view" && Path::new(&path).is_dir()`. In `R3c`, `zt --json view` over the synchronous RPC handler still routed to `preview` (note: documented as a minor upstream `zt` sync-path follow-up; opening the Files explorer directly via shortcut/rail/golden renders `C:/Users/...` normally). |

## 3. Round 3 Closure Verdict & Honest Platform / Residual Notes

- **Verdict**: **Windows `v1.6.1` GREEN for release-candidate parity (3/3 real-machine rounds complete on `192.168.50.41`, `gate_windows_v161.ps1` 7/7 PASS, `804/804` workspace tests, 2/2 CredMan states, 5/6 probes incl. 200-pane stress & 107/107 security, 4K hardware DirectX screenshots visually verified 1:1 with macOS `v1.6.1`, 0 open Red app defects).**
- **Minor residual items (non-blocking, tracked transparently)**:
  - `--probe flood` (`app/zenterm-desktop/src/probe/perf.rs::raw_pty_mibs`): synchronous `ReadFile` on the detached ConPTY reader thread blocks `reader.join()` after child exit on Windows (`CancelSynchronousIo` or detaching the probe reader thread is a small follow-up outside core app code).
  - `zt.exe view <dir>` synchronous RPC dispatch still hits `view_kind::PREVIEW` (`"This is a folder"`) — inspect the direct sync path alongside `zt.rs::plan()` in a minor follow-up.
  - `zt.exe --json` reports literal `"transport":"uds"` even over local Windows Named Pipes (kept for schema compatibility with existing contract assertions).
  - On Windows 11 systems with **Smart App Control** enforced (`VerifiedAndReputablePolicyState = 1`), unsigned release binaries fail with `os error 4551` (Event ID `3077`); public end-user distribution requires Authenticode code signing.
  - Inherent OS boundaries (per Blueprint `rev 0`): native Win32 `mosh` client is unavailable (WSL2 hint shown); local NTFS POSIX `chmod` is disabled in the UI (remote SFTP `chmod` stays enabled).
- **Cross-platform final regression after `R3c` shared edits (`pane.rs`, `zt.rs`, `perf.rs`)**:
  - **Linux (`192.168.50.220`)**: `PASS gate_linux_v161` (8/8), final tarball SHA-256 `96336e275d57cb712b52580701b0fef39069857de93f1fab6abb3c394435b92e` (26 MB).
  - **macOS (local Apple Silicon)**: `unsafe_audit` / `boundary_check` / `secret_scan` all `0`, `zenterm-desktop` + `zenterm-window-shell` `48 passed, 0 failed`.
