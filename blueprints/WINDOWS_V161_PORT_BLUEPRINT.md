# Zenterm Windows v1.6.1 — 1:1 Port Blueprint

> **Document ID**: `WIN-PORT-161` · **Version Lock**: `1.6.1`  
> **Single Source of Truth (macOS Baseline)**: `weiyangzen/zenterm` tag `v1.6.1`, commit `8df585560663a07a65a889c04ca6988f521b726c`  
> **Normative macOS References**: `blueprints/00_Master_Blueprint.md` through `05_Leaf_HotCwdFiles_Widgets_Blueprint.md`, `ARCHITECTURE_SPEC.md`, `ENV_SETTINGS_SPEC.md`, `V12_FIXES_SPEC.md`, `V13_BENTO_REORDER_SPEC.md`, `V131_ENV_PASTE_SPEC.md`, `V14_ZT_AGENTIC_LAYOUT_SPEC.md`, `V141_FIXES_AND_INJECT_SPEC.md`, `V142_PASTE_UX_SPEC.md`, `V15_TERMIUS_REPLACE_SPEC.md`, `V161_TERMIUS_GRILL_HARDENING_SPEC.md`, `learn/canon/zenterm_security_threat_model.md`, `learn/canon/zenpi_two_layer_tabs.md`, `docs/SHORTCUTS.md`  
> **Shared Non-macOS Companion Spec**: `blueprints/LINUX_V161_PORT_BLUEPRINT.md` (shortcuts, AltGr input rules, client window controls, in-window `≡` menu, platform copy)  
> **Target Platform**: Windows 10/11 `x86_64-pc-windows-msvc` (DirectX 12 via GPUI `0.2.2`, DirectWrite fonts, ConPTY via `portable-pty 0.9`; reference host: `Panda@192.168.50.41`, `OpenSSH_for_Windows_9.5`; cross-compile check host: `192.168.50.220` via `cargo-xwin 0.24.2`)  
> **Rust Toolchain Lock**: `1.97.1` (`rust-toolchain.toml`), edition `2024`, workspace version `1.6.1`  
> **Blueprint Revision**: `rev 0 (2026-12-11)` — initial 1:1 contract from full 29-crate workspace audit prior to Windows port edits.

---

## 1. Mission, Non-Goals & Architectural Invariants

1. **macOS `v1.6.1` is the sole behavioral and visual reference.** Every desktop terminal capability, Termius-parity feature (`v1.5.0`–`v1.6.1`: encrypted Vault, group inheritance, Ed25519 keygen, `~/.ssh/config`, non-blocking multi-hop `russh`, fail-closed MITM verification, RFC 4256 2FA, `-L`/`-R`/`-D` tunnels, `.ztvault` Argon2id/AES-256-GCM CRDT sync, Hot-CWD explorer, Dual-Pane SFTP `64 KiB` queue, Serial `COM*`, Telnet cleartext banner, Snippets + Multi-Host parallel runner, Broadcast Input, Bento Grid, Workspace Templates, agentless remote SSH stats/processes), durable PTY job reattach (`zenterm-jobd.exe`), and `zt.exe` CLI orchestration is ported 1:1 onto Windows `x86_64-pc-windows-msvc` locked at version `1.6.1`.
2. **Occam factoring (zero duplicate crates/forks).** Reuse the exact 29-crate workspace; introduce only minimal `#[cfg(windows)]` modules inside existing crates and share non-macOS UI chrome/shortcut/copy helpers with Linux.
3. **Supply-chain & `unsafe` policy (`DEC-02`, `T-11`, `T-12`).**
   - Banned crates remain forbidden (`openssl-sys`, `wry`, `webkit2gtk`, `tauri`, `v8`, `deno_core`).
   - Reuse `windows-sys = "0.61"` (already in `Cargo.lock`, zero extraneous version proliferation).
   - Keep `unsafe` strictly inside thin, audited OS-boundary modules with `#![deny(unsafe_op_in_unsafe_fn)]` and a `// SAFETY:` comment within 3 lines above every `unsafe` site. Update `verify/lib/unsafe_allowlist.txt` explicitly only for the exact crates hosting Win32 FFI shims (`zenterm-pty`, `zenterm-secrets`, `zenterm-rpc`, `zenterm-durable-job`, and `zenterm-store` if NTFS hard-link count/DACL requires FFI — consolidating DACL helper inside `zenterm-secrets` or keeping `zenterm-rpc`/`zenterm-store` minimal so UI/core crates stay 100% `#![forbid(unsafe_code)]`).
   - Keep `zenterm-vault`, `zenterm-conn`, `zenterm-vt`, and `zenterm-fs` **100% UI-free** (`0` GPUI edges) and **`#![forbid(unsafe_code)]`**.
4. **Locked version.** Workspace `version` stays `"1.6.1"`. Release bundle is `zenterm-1.6.1-x86_64-windows.zip` (plus `.sha256`), containing `zenterm-desktop.exe`, `zenterm-jobd.exe`, `zt.exe`, icon/metadata, `LICENSE`, `NOTICE`, `README.md`, `docs/COMMUNITY_TESTING.md`.
5. **Known OS-intrinsic boundaries on Windows `v1.6.1`:**
   - **Mosh**: no official native Win32 `mosh` client exists; `find_mosh_binary` checks `mosh.exe` / `mosh` on `PATH` and prints a Windows-accurate diagnostic hinting at WSL2 (`wsl mosh`) when absent.
   - **Local POSIX `chmod`**: NTFS does not use `0o7777` mode bits; `LocalVfs::chmod` returns `FsError::Unsupported` with Dual-Pane UI toolbar disabling `chmod` on local Windows panes (while keeping `chmod` **fully enabled** for remote SFTP panes!).
   - **Code signing**: unsigned local/community test binaries unless `ZT_WIN_SIGN_PFX` is supplied (no Authenticode certificate provisioned on host).
   - **Host access note at rev 0**: `192.168.50.41` (`Panda`, `OpenSSH_for_Windows_9.5`, verified ED25519 `SHA256:R+iYKh+Rp0MbmeCgsZ8zmgf41hKzvu6Li60w7T4lyuU`) currently advertises `publickey` auth only; offline cross-compile via `cargo-xwin 0.24.2` runs on `192.168.50.220`, and the 3 mandatory live-host grill rounds execute on `192.168.50.41` once publickey/password access is enabled by the operator.

---

## 2. Win32 Core Subsystem Designs

### 2.1 Local IPC & Peer Authentication (`T-01`: `zenterm-rpc`, `zenterm-durable-job`)
- **Zero listening TCP or UDP ports.**
- **Transport**: Windows Named Pipes derived deterministically from the logical socket path passed by callers (no caller signature break!):
  - Pipe path format: `\\.\pipe\zenterm-<sanitized_stem>-<sha256_prefix_16_of_canonical_lowercase_path>`.
  - Server creates each instance with `CreateNamedPipeW`:
    - `PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED` (plus `FILE_FLAG_FIRST_PIPE_INSTANCE` on the initial bind to detect already-running listeners atomically and block pipe-squatting!).
    - `PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS` (blocks all SMB/network callers at the kernel boundary!).
    - `SECURITY_ATTRIBUTES` carrying an explicit **protected DACL** (`D:P(A;;GA;;;<CURRENT_USER_SID>)`) constructed from `OpenProcessToken` → `GetTokenInformation(TokenUser)` → `ConvertSidToStringSidW` → `ConvertStringSecurityDescriptorToSecurityDescriptorW` (with `LocalFree` RAII guard). No `Everyone`, `Users`, or `AUTHENTICATED USERS` ACE is ever granted.
    - Buffer sizes: `64 KiB` for `zenterm-rpc`; `1 MiB` (`1048576`) for `zenterm-durable-job` (matching macOS `tune_buffers`).
  - **Accept-time peer check**: after `ConnectNamedPipe` completes, call `GetNamedPipeClientProcessId` → open client process (`PROCESS_QUERY_LIMITED_INFORMATION`) → compare client token user SID byte-for-byte with server current user SID (via `EqualSid`) before reading a single byte. Close immediately on mismatch.
  - **Client connect & mutual auth**: call `CreateFileW` with `GENERIC_READ | GENERIC_WRITE | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION` (prevents server impersonation beyond identification!) and verify server process PID (`GetNamedPipeServerProcessId`) belongs to the same user SID before writing frames!
  - **Wakeable shutdown & full-duplex I/O**: use overlapped I/O with a manual-reset Win32 Event (`CreateEventW` + `WaitForMultipleObjects` on connect overlapped event + stop event) so `Drop` / shutdown wakes immediately with zero busy-wait polling. Wrap the connected pipe `HANDLE` in an owned `Arc<PipeHandle>` (duplex reads/writes using distinct per-call overlapped `OVERLAPPED` structs with thread-local/one-shot events — safe under concurrent reader and writer threads, matching `UnixStream::try_clone()` used in `zenterm-rpc/src/conn.rs` and `zenterm-durable-job/src/{client,outbox,server,wire}.rs`!).
  - **Marker file** (optional compatibility): keep parent directory created with owner-only DACL via `ensure_private_dir`; do not rely on filesystem mode bits for pipe access control.
  - **`PeerCred` contract**: keep `uid: u32` and `pid: Option<u32>` fields for Unix source compatibility, setting `uid = fnv1a_32(user_sid_bytes)` on Windows alongside `current_uid()` returning the same stable per-SID hash (so `expected_uid` equality tests work uniformly, while the kernel DACL + `EqualSid` enforce exact cryptographic/binary SID identity with zero 32-bit hash-collision reliance!).

### 2.2 OS Secret Store (`T-07`: `zenterm-secrets`)
- Backend: **Windows Credential Manager** (`CredReadW`, `CredWriteW`, `CredDeleteW`, `CredFree` via `windows-sys::Win32::Security::Credentials`).
- Target name encoding: `"zenterm." + service + "\x1f" + account` (actually avoid control char if disallowed by any tool; use `"zenterm." + service + "/" + percent_encode(account)` which is unambiguous, injective, readable in Windows Credential Manager, and checked against `CRED_MAX_GENERIC_TARGET_NAME_LENGTH` = 32767 UTF-16 units).
- Secret payload stored as UTF-8 bytes in `CRED_TYPE_GENERIC` with `CRED_PERSIST_LOCAL_MACHINE` (wait: use `CRED_PERSIST_LOCAL_MACHINE` or `CRED_PERSIST_ENTERPRISE`? Use `CRED_PERSIST_LOCAL_MACHINE` so credentials never leave the local machine without explicit user `.ztvault` export, matching `DEC-14` local-first invariant!), `UserName` = `account`.
- Zeroize the temporary secret buffer after `CredWriteW` and zeroize the copied `Vec<u8>` on UTF-8 validation error; always call `CredFree` on pointers returned by `CredReadW` even on early error returns.
- `ERROR_NOT_FOUND` (1168) maps to `Ok(None)` on `get` and `Ok(())` on `delete`.
- `CRED_MAX_CREDENTIAL_BLOB_SIZE` (5 × 512 = 2560 bytes): if an Ed25519/RSA PEM exceeds 2560 bytes, return a clear `SecretError::Backend("credential exceeds Windows Credential Manager 2560-byte limit")` or transparently chunk (`target#chunk0`, `target#chunk1`, storing chunk count header `zt-chunks:<n>`) so 4096-bit RSA OpenSSH PEM keys (`~3.3 KiB`) saved in Vault work 1:1 with macOS Keychain! **Design choice: implement clean chunking when `bytes.len() > 2400` bytes** (deleting orphan tail chunks on overwrite/delete).
- `KeychainStore::is_supported()` returns `true` on `cfg!(target_os = "windows")`.

### 2.3 Private Files, NTFS ACLs & Atomic Rename (`T-08`, `T-15`)
- **Fix all 5 open-handle `fs::rename` bugs** (guaranteed `ERROR_SHARING_VIOLATION` on Windows):
  1. `platform/crates/zenterm-config/src/env/write.rs:144`
  2. `platform/crates/zenterm-srv/src/env/index.rs:78`
  3. `targets/term/crates/zenterm-sh/src/fsops.rs:120`
  4. `targets/term/crates/zenterm-shell-integration/src/launch.rs:184`
  5. `targets/chrome/crates/zenterm-window-shell/src/ui_state.rs:168`
  Drop `f` (after `sync_all()`) cleanly before `fs::rename(&tmp, path)`. On Windows, if destination exists and is read-only or `rename` hits transient sharing/replace behavior, use `MoveFileExW(tmp, dst, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)` (or note Rust std `fs::rename` calls `SetFileInformationByHandle(FileRenameInfo)` with `ReplaceIfExists = true`, which works once the source handle is dropped as long as the dest isn't read-only or open).
- **Private directory & file ACLs**: shared helper (exported from `zenterm-secrets::win_acl` or `zenterm-rpc` — `zenterm-secrets` sits at the bottom of `platform/crates/` with almost zero deps, already in `unsafe_allowlist.txt`!) applying protected owner-only DACL `D:P(A;OICI;GA;;;<USER_SID>)` for dirs and `D:P(A;;GA;;;<USER_SID>)` for files via `SetNamedSecurityInfoW`. Also checks reparse-point attribute (`FILE_ATTRIBUTE_REPARSE_POINT`) to reject symlinked/junctioned config & store files/dirs (`T-15`).
- **`zenterm-fs` hardening on Windows**:
  - `os_hidden`: check `MetadataExt::file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0` (no `unsafe` required — `std::os::windows::fs::MetadataExt` is safe!).
  - `open_nofollow`: pass `OpenOptionsExt::custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)` (`0x0020_0000`) and verify the opened file metadata is not a reparse point (safe!).
  - `libc_eloop()`: return `1921` (`ERROR_CANT_RESOLVE_FILENAME`) on Windows.
  - `remove()`: on Windows, check `meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0` on `symlink_metadata` so directory junctions/symlinks invoke `fs::remove_dir` rather than failing `fs::remove_file`.
  - Strip verbatim `\\?\` prefix (`\\?\UNC\server\share` → `\\server\share`, `\\?\C:\...` → `C:\...`) via a helper `strip_verbatim_prefix` before displaying paths, comparing against `git worktree list`, or calling `glob::glob` (note `dunce = "1.0.5"` is already in `Cargo.lock`!).
  - `zenterm-store/src/secure_fs.rs`: reject reparse points on DB dir & files, apply owner-only DACL, strip `\\?\` prefix for SQLite if needed (and verify bundled SQLite `SQLITE_OPEN_NOFOLLOW` succeeds on NTFS).

### 2.4 ConPTY, Process Lifecycle & Durable Job Daemon (`zenterm-pty`, `zenterm-durable-job`, `app/zenterm-desktop`)
- **`zenterm-pty`**:
  - Gate `nix` dependency to `[target.'cfg(unix)'.dependencies]`.
  - On Windows (`#[cfg(windows)]`), `portable-pty 0.9` spawns via ConPTY. Assign the spawned child PID (when available) to an anonymous Win32 Job Object configured with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK` so closing/killing a pane reaps the entire grandchild tree (shells + subprocesses) cleanly without orphan processes (with graceful fallback to `child.kill()` if caller is already inside a non-nested job).
  - `process_alive(pid)` uses `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `GetExitCodeProcess(&mut code)` checking `code == STILL_ACTIVE` (259).
  - `procinfo.rs`: on Windows, return process executable stem via `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `QueryFullProcessImageNameW` (for `name(pid)`), and rely cleanly on OSC 7 / OSC 16162 for CWD (`cwd(pid)` returns `None` rather than fragile undocumented cross-process PEB reads, unless needed in Grill R1–R3).
  - `env.rs`: do not inject `LANG=en_US.UTF-8` on Windows (set nothing or honor user env; UTF-8 handled by ConPTY).
- **`zenterm-durable-job`**:
  - Gate `nix` dependency to `[target.'cfg(unix)'.dependencies]`.
  - `default_socket_path()` returns `%LOCALAPPDATA%\zenterm\jobs.sock` (falling back to `std::env::temp_dir().join("zenterm").join("jobs.sock")`), mapped by `zenterm-rpc`/jobd transport to a deterministic owner-only Named Pipe `\\.\pipe\zenterm-jobs-<hash>`.
  - `zenterm-jobd.rs` detach + `zenterm-sh/src/cmd/jobmanager.rs` detach + `app/zenterm-desktop/src/jobs.rs`: append `std::env::consts::EXE_SUFFIX` (`zenterm-jobd.exe`) and pass `creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW)` (`0x0000_0008 | 0x0000_0200 | 0x0800_0000`).
  - `process_exists(pid)` uses `OpenProcess` + `GetExitCodeProcess == STILL_ACTIVE`.
  - `zenterm-srv/src/main.rs`: replace `nix::sys::signal::SigSet` on Windows with `tokio::signal::ctrl_c()` (blocking on a tiny current-thread runtime or `SetConsoleCtrlHandler` channel) for clean shutdown.

### 2.5 Shells, Integration, Paths, WSL2 & SSH Agent
- **Default shell (`zenterm-term-view/src/local.rs:148-160`)**: on Windows, search `PATH` for `pwsh.exe`, then `powershell.exe`, then `std::env::var("COMSPEC")`, else `"cmd.exe"`. Start directory falls back to `dirs::home_dir()`, then `C:\` (never `"/"`).
- **Shell integration (`zenterm-shell-integration`)**:
  - `launch.rs`: for `ShellKind::Pwsh` on Windows, pass `-NoLogo -NoExit -ExecutionPolicy Bypass -File <rc>`? Wait: check if `-ExecutionPolicy Bypass -Command ". '<rc>'"` keeps dot-sourcing in the global interactive scope (yes! `-File` exits or scopes differently; `-NoLogo -NoExit -ExecutionPolicy Bypass -Command ". '<escaped_rc>'"` runs in global scope even when machine ExecutionPolicy is `Restricted`!). Also set `[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)` inside `zenterm.ps1`.
  - `scripts/zenterm.ps1`: add `OSC 16162;E;<token>;<base64 json>` exported-env delta emission (matching `zenterm.zsh`/`zenterm.bash`/`zenterm.fish`) so session restore parity works on PowerShell.
  - Add `ShellKind::Cmd` (`cmd` / `cmd.exe`): `cd_command` uses `cd /d "<path>"\r` (refusing empty, NUL, control chars, `"`, `%`, `!`, `&`, `|`, `<`, `>`, `^`, `\r`, `\n` — fail-closed against cmd metacharacter expansion `T-13`!). `quote_arg` double-quotes safely (refusing/stripping unsafe chars when quoting dropped paths).
- **OSC 7 normalization (`zenterm-cwd/src/osc7.rs`)**: when parsing `file://<host>/C:/...` (i.e. starts with `/<ASCII alpha>:` followed by `/` or end-of-string), strip the redundant RFC 8089 leading slash to `C:/...` (matches `zenterm.ps1` output and Windows `LocalVfs` expectations while never altering POSIX `/etc` or `/Users/...`).
- **WSL2 wiring**: wire `ConnectionRef::Wsl { distro, .. }` in `zenterm-term-view/src/channels.rs` to `SpawnSpec::wsl`; in `zenterm-conn/src/wsl.rs`, check `out.status.success()`, pass `CREATE_NO_WINDOW`, and strip leading UTF-16LE BOM `0xFEFF`.
- **Windows paths across all crates**:
  - `zenterm-files-model/src/path.rs` & `dual.rs`: support both POSIX roots (`/`) and Windows drive roots (`C:/` / `C:\`, canonical internal slash `/` or OS-consistent representation so `Local` on Windows normalizes `C:\Users\me` ↔ `C:/Users/me` cleanly with breadcrumbs `["C:", "Users", "me"]`, `parent("C:/") == None`, and drive root listing).
  - `zenterm-files-model/src/path.rs:validate_name`: reject `\`, `/`, `:`, `< > " | ? *`, trailing dot/space, and Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`9`, `LPT1`–`9`, with or without extensions) on all OSes (or Windows local targets; rejecting NUL/slashes everywhere and full NTFS reserved set on Windows prevents security/traversal bugs without breaking Unix dotfiles).
  - `zenterm-workspace-model/src/names.rs`: reject Windows reserved device names and compare `HEAD` case-insensitively (`eq_ignore_ascii_case`).
  - `zenterm-workspace-model/src/path.rs`: preserve POSIX-style normalization when `is_remote` (starts with `/` on Windows -> keep POSIX `/`), use `dunce::canonicalize` / verbatim-prefix stripping for local roots, and normalize paths identically in `layer2.rs:370` so `git worktree remove` matches Git's `C:/...` output.
  - `zenterm-workspace-model/src/git.rs`: on Windows use `creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW)`, extend `ENV_ALLOWLIST` with `SYSTEMROOT`, `WINDIR`, `USERPROFILE`, `TEMP`, `TMP`, `PATHEXT`, `COMSPEC`, `APPDATA`, `LOCALAPPDATA`, `HOMEDRIVE`, `HOMEPATH`, `PROGRAMFILES`, `SystemRoot`, and set `GIT_CONFIG_GLOBAL=NUL`.
  - `zenterm-files-model/src/git.rs`: add `CREATE_NO_WINDOW` on Windows and `.trim_end_matches(&['\r', '\n'][..])`.
  - Replace all remaining `std::env::var("HOME")` with `dirs::home_dir()` (`zenterm-srv/src/config.rs`, `zenterm-window-shell/src/view/mod.rs`, `zenterm-settings-view/src/lib.rs`, `zenterm-files-view/src/{view.rs,hot_link.rs}`, `zenterm-sh/src/cmd/connserver.rs`).
  - Replace `std::env::var("USER")` with `USER` → `USERNAME` fallback (`app/zenterm-desktop/src/conn_mgr.rs`, `app/zenterm-desktop/src/probe/hotcwd.rs`).
  - Handle both `/` and `\` in `zenterm-core/src/workspace.rs`, `zenterm-view-api/src/conn.rs` (strip `\\.\`), `zenterm-two-layer-tabbar/src/labels.rs`, `zenterm-window-shell/src/view/pane.rs`, `zenterm-term-view/src/session.rs`, `zenterm-files-view/src/{lib.rs,view.rs,dual_ui.rs,controller.rs,preview/mod.rs}`, `zenterm-fs/src/transfer.rs`, `zenterm-config/src/env/resolve.rs` (use `;` join on Windows + `~\`), `zenterm-conn/src/ssh_config.rs` (`~\` + strip verbatim `\\?\` before `glob::glob`), `zenterm-sh/src/cmd/{connserver,file,rcfiles}.rs`.
- **Windows OpenSSH Agent (`zenterm-conn`)**:
  - `src/session.rs`: under `#[cfg(windows)]`, implement `authenticate_agent` using `russh::keys::agent::client::AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent")` (falling back to `SSH_AUTH_SOCK` env var if user pointed to a custom named pipe).
  - `src/handler.rs`: under `#[cfg(windows)]`, implement `bridge_agent` forwarding over `tokio::net::windows::named_pipe::ClientOptions::new().open(&pipe)`.
- **CSPRNG (`T-07` / restore token)**: replace `/dev/urandom` manual read in `zenterm-term-view/src/restore.rs:220-234` and `app/zenterm-desktop/src/probe/hotcwd.rs:187` with `getrandom::fill` (already in `Cargo.lock`!).
- **Dangerous paste rules (`T-05`, `zenterm-vt/src/paste.rs`)**: add Windows/PowerShell destructive patterns (`Invoke-Expression` / `iex` piped from `iwr`/`irm`/`Invoke-WebRequest`/`Invoke-RestMethod`, `powershell` `-enc`/`-EncodedCommand`, `Remove-Item ... -Recurse -Force`, `rmdir /s`, `del /f /s`, `format <drive>:`, `diskpart`, `reg delete`).
- **`zt.rs` shell command (`app/zenterm-desktop/src/zt.rs:117`)**: on Windows map `shell_cmd` to `["cmd.exe", "/C", cmd]` (keeping `["/bin/sh", "-c", cmd]` on Unix).
- **`zenterm-side-widgets/src/processes.rs`**: protect PID `4` (`System`) in addition to `0`/`1` on Windows; return dedicated `SignalError::Unsupported` when `kill_with` returns `None` (map Terminate/Force Kill to `Signal::Kill` cleanly on Windows).
- **`zenterm-files-view/src/dual_ui.rs`**: disable `"chmod"` toolbar action when `cfg!(windows) && pane.connection.is_local()`, keeping it active for remote SFTP panes; always show error toast on `apply_chmod` failure.

### 2.6 UI, Chrome, Fonts, Reduce Motion, Subsystem & Packaging (Windows `v1.6.1`)
- **Shortcuts & AltGr**: share exact non-macOS shortcut contract from `LINUX_V161_PORT_BLUEPRINT.md` §5 (`Ctrl+Shift+C/V` enabled on Windows as well as Linux; bare `Ctrl+<letter>` passes to PTY; plain `Ctrl+C/V/A/S/Enter` in UI inputs; `Ctrl+Click` on OSC 8 hyperlinks; AltGr `Ctrl+Alt` characters pass cleanly).
- **Window chrome**: share `LNX-004` client chrome (34 px L1 + 30 px L2, 8 px left inset, `≡` app menu dropdown, right-aligned `−` / `□` / `×` with `WindowControlArea::{Min, Max, Close}`, right-click system window menu, `traffic_light_position: None`). Guard `WindowBackgroundAppearance::Blurred` with safe opaque fallback if needed during live DX12 verification on `50.41`.
- **Fonts**: `ui_family = "Segoe UI"`, `mono_family = "Cascadia Mono"`, fallback stack `["CaskaydiaMono Nerd Font", "JetBrainsMono Nerd Font", "Symbols Nerd Font Mono", "Cascadia Mono", "Consolas", "Microsoft YaHei UI", "Courier New"]`.
- **Reduce Motion (`zenterm-window-shell/src/motion.rs`)**: query animations setting cleanly on Windows (via `SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION)` or safe helper in `zenterm-secrets`/platform registry `HKCU\Control Panel\Desktop\WindowMetrics` / `ClientAreaAnimation` keeping `zenterm-window-shell` `#![forbid(unsafe_code)]`!).
- **Launch dir (`app/zenterm-desktop/src/app.rs:412`)**: filter Windows `System32` default shortcut cwd in addition to `"/"`.
- **Console subsystem (`app/zenterm-desktop/src/main.rs`)**: for `--probe` / `--golden` compatibility during automated verification and `ZT_FIRST_FRAME` logging, either attach parent console when invoked with flags or document subsystem behavior after Round 1 test on `192.168.50.41` (prefer keeping `windows_subsystem = "windows"` only if parent-console stdout attachment works cleanly without violating `#![forbid(unsafe_code)]` in `app/zenterm-desktop`).
- **Probes (`app/zenterm-desktop/src/probe/`)**: port `symlink` creation (`std::os::windows::fs::symlink_file` with graceful `ERROR_PRIVILEGE_NOT_HELD` note if Developer Mode is off), `perf.rs` (native echo helper via `cmd`/`powershell`/self-reexec rather than `/bin/sh -c 'stty raw -echo; exec cat'`), `security.rs` (listening TCP/UDP socket verification via PowerShell `Get-NetTCPConnection`/`netstat -ano` scoped to PID), and `hotcwd.rs` (`getrandom` token + `pwsh`/`powershell`/`cmd` command quoting).
- **Packaging (`packaging/windows/`)**:
  - Generate `packaging/windows/zenterm.ico` (multi-size 16/32/48/64/128/256 px PNG-embedded ICO derived directly from `packaging/linux/zenterm.png`).
  - Add `packaging/windows/build_windows_release.ps1` producing `target/release-bundle-windows-1.6.1/zenterm-1.6.1-x86_64-windows.zip` + `.sha256` (containing `zenterm-desktop.exe`, `zenterm-jobd.exe`, `zt.exe`, `LICENSE`, `NOTICE`, `README.md`, `docs/COMMUNITY_TESTING.md`).
  - Add `verify/gates/gate_windows_v161.ps1` running unit tests, `unsafe_audit.py`, `boundary_check.py`, `secret_scan.py`, banned-crate check, release build, Credential Manager live round-trip, Named Pipe zero-TCP/UDP check, `zt.exe --version`, GUI first-frame screenshot, and zip packaging.

---

## 3. Security Threat Model Parity (`T-01`..`T-15`)

| Threat | Windows `v1.6.1` Control | Verification on `192.168.50.41` |
|---|---|---|
| `T-01` IPC hijack | Named Pipe with `PIPE_REJECT_REMOTE_CLIENTS`, `FILE_FLAG_FIRST_PIPE_INSTANCE`, protected owner-SID DACL, accept-time `GetNamedPipeClientProcessId` + `EqualSid`, client-side `SECURITY_IDENTIFICATION` + `GetNamedPipeServerProcessId` + `EqualSid`; zero TCP/UDP | `cargo test -p zenterm-rpc` + `netstat -ano` scoped to PID |
| `T-02`–`T-04` VT controls | Shared pure-Rust `zenterm-vt` + `Ctrl+Click` OSC 8 via `cx.open_url` | `cargo test -p zenterm-vt` + `--probe security` |
| `T-05` Paste escape | Shared `zenterm-vt` + PowerShell/cmd destructive-paste patterns + `Ctrl+Shift+V` | `cargo test -p zenterm-vt -p zenterm-term-view` |
| `T-06` SSH MITM & agent | `russh` strict `known_hosts` (owner ACL), fail-closed MITM, `\\.\pipe\openssh-ssh-agent` (forwarding off by default) | `cargo test -p zenterm-conn` + loopback SSH test |
| `T-07` Secrets at rest | Windows Credential Manager (`CredReadW`/`CredWriteW`/`CredDeleteW`, `CRED_PERSIST_LOCAL_MACHINE`, chunked > 2400 B), `SecretString`, `getrandom` restore token, zero plaintext | Live CredMan round-trip unit test (including > 3 KiB PEM chunking) |
| `T-08` VFS traversal | `FILE_FLAG_OPEN_REPARSE_POINT`, `ERROR_CANT_RESOLVE_FILENAME`, drive/UNC normalization, reserved device name rejection, trash-first via `trash` crate | `cargo test -p zenterm-fs -p zenterm-files-model` |
| `T-09` Markdown/SVG XSS | Pure-Rust CommonMark + `resvg`, zero WebView/JS | `cargo test -p zenterm-file-preview` |
| `T-10` Git worktree injection | Charset + reserved device names + case-insensitive `HEAD`, argv-only `git`, `GIT_CONFIG_GLOBAL=NUL`, `CREATE_NO_WINDOW`, safe `ENV_ALLOWLIST`, verbatim-stripped comparison | `cargo test -p zenterm-workspace-model` |
| `T-11` Supply chain | `Cargo.lock`, `--locked`, reuses `windows-sys 0.61`, zero `openssl-sys`/WebView | `cargo tree` banned-crate check |
| `T-12` `unsafe` drift | Thin Win32 FFI shims strictly in allowlisted crates with `// SAFETY:` comments; UI/core crates stay `#![forbid(unsafe_code)]` | `python3 verify/lib/unsafe_audit.py` |
| `T-13` Busy-PTY `cd` | OSC 16162 `ready` gate; `Pwsh` `-LiteralPath` quoting; fail-closed `Cmd` quoting refusing metachars | `cargo test -p zenterm-shell-integration` |
| `T-14` VT DoS | Bounded parser (`alacritty_terminal`) | `cargo test -p zenterm-vt` |
| `T-15` Store tampering | Owner-only NTFS DACL, reparse-point rejection, `drop(f)` before atomic rename | `cargo test -p zenterm-store -p zenterm-config` |

---

## 4. Work Items (`WIN-001`..`WIN-014`)

| ID | Scope | Primary Crates / Paths |
|---|---|---|
| `WIN-001` | Windows Credential Manager (`CredReadW`/`WriteW`/`DeleteW`, chunking > 2400 B) + reusable Win32 owner-SID / protected-DACL / reparse-point helper (`win_acl`) | `platform/crates/zenterm-secrets/`, `verify/lib/unsafe_allowlist.txt` |
| `WIN-002` | Windows Named Pipe IPC backend + mutual owner-SID peer verification (`EqualSid`, `PIPE_REJECT_REMOTE_CLIENTS`, `FILE_FLAG_FIRST_PIPE_INSTANCE`) | `platform/crates/zenterm-rpc/` |
| `WIN-003` | Gate `nix` / `std::os::unix` in `zenterm-config`, `zenterm-store`, `zenterm-srv`; apply `win_acl`; fix open-handle `fs::rename` (all 5 sites across repo); Windows `ctrl_c` signal wait in `zenterm-srv/src/main.rs`; `;` `PATH` join + `~\` expansion | `platform/crates/zenterm-{config,store,srv}/`, `targets/term/crates/zenterm-{sh,shell-integration}/`, `targets/chrome/crates/zenterm-window-shell/` |
| `WIN-004` | `zenterm-fs` Windows hardening (`FILE_ATTRIBUTE_HIDDEN`, `FILE_FLAG_OPEN_REPARSE_POINT`, `ERROR_CANT_RESOLVE_FILENAME`, dir-junction removal, verbatim stripping, `transfer.rs` separator) + test `cfg(unix)` guards | `platform/crates/zenterm-fs/` |
| `WIN-005` | `zenterm-conn` Windows OpenSSH named-pipe agent (`session.rs` auth + `handler.rs` forwarding), `ssh_config.rs` `~\` & verbatim strip before `glob`, `known_hosts.rs` ACL, `wsl.rs` BOM strip + status check + `CREATE_NO_WINDOW`, `mosh.rs` `.exe` & hint | `platform/crates/zenterm-conn/` |
| `WIN-006` | `zenterm-pty` ConPTY Job Object process-tree kill, `OpenProcess` liveness, `QueryFullProcessImageNameW` process name, gate `nix` & `LANG=en_US.UTF-8` | `targets/term/crates/zenterm-pty/` |
| `WIN-007` | `zenterm-durable-job` Named Pipe transport + `zenterm-jobd.exe` detach `creation_flags` + `OpenProcess` `process_exists` + `%LOCALAPPDATA%\zenterm\jobs.sock` | `targets/term/crates/zenterm-durable-job/` |
| `WIN-008` | `zenterm-sh` Windows portability (`fsops.rs` metadata/mtime, `rcfiles.rs` `data_local_dir()`, `connserver.rs` `is_absolute()` + `home_dir()`, `file.rs` `zt://local/C:/...`, `jobmanager.rs` detach flags) | `targets/term/crates/zenterm-sh/` |
| `WIN-009` | `zenterm-shell-integration` (`ShellKind::Cmd` fail-closed quoting/cd, `Pwsh` `-ExecutionPolicy Bypass`, `zenterm.ps1` UTF-8 + `OSC 16162;E` env export, `win_acl`), `zenterm-cwd` OSC 7 `/C:/...` normalization, `zenterm-vt` PowerShell/cmd dangerous-paste rules, `getrandom` in `restore.rs` & `probe/hotcwd.rs` | `targets/term/crates/zenterm-{shell-integration,vt,term-view}/`, `platform/crates/zenterm-cwd/` |
| `WIN-010` | `zenterm-term-view` Windows shell detection (`pwsh.exe` → `powershell.exe` → `COMSPEC`), `ConnectionRef::Wsl` wiring, Windows monospace fallback chain, `Ctrl+Shift+C/V` + shared non-macOS shortcuts, path `\` tilde/header | `targets/term/crates/zenterm-term-view/`, `platform/crates/zenterm-{core,view-api}/` |
| `WIN-011` | `zenterm-workspace-model` `git.rs` (`CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW`, Windows `ENV_ALLOWLIST`, `GIT_CONFIG_GLOBAL=NUL`), verbatim strip vs Git slashes, remote POSIX root preservation, reserved device names + case-insensitive `HEAD`; `HOME`/`USER` fallback fixes across chrome/desktop | `targets/chrome/crates/zenterm-{workspace-model,two-layer-tabbar,window-shell,settings-view,hosts-view}/`, `app/zenterm-desktop/` |
| `WIN-012` | `zenterm-files-model` & `zenterm-files-view` Windows drive roots (`C:/`), breadcrumbs, `validate_name` NTFS/reserved-name defense, `git.rs` `CREATE_NO_WINDOW` + `\r\n`, `chmod` local-Windows guard + toast; `zenterm-side-widgets` PID 4 protection + `SignalError::Unsupported`; `zenterm-file-preview` test `cfg(unix)` | `targets/files/crates/*` |
| `WIN-013` | `app/zenterm-desktop` (`zenterm-jobd.exe` discovery + detach flags, `zt.rs` `cmd.exe /C`, `conn_mgr.rs` `USERNAME` fallback, `launch_dir()` `System32` filter, portable `probe/{perf,security,hotcwd}.rs`), Windows `zenterm.ico`, `packaging/windows/build_windows_release.ps1`, `verify/gates/gate_windows_v161.ps1` | `app/zenterm-desktop/`, `packaging/windows/`, `verify/gates/gate_windows_v161.ps1` |
| `WIN-014` | Offline `cargo-xwin check --target x86_64-pc-windows-msvc` on `192.168.50.220` + 3 full live-host self-test/grill/fix rounds on `Panda@192.168.50.41` | `verify/receipts/windows_v161_r{1,2,3}.log`, `blueprints/reports/windows_v161_grill_r{1,2,3}.md` |

---

## 5. 3-Round Grill Revision Log (`192.168.50.41`)

- **rev 0 (2026-12-11)**: Initial blueprint drafted from macOS `v1.6.1` (`8df585560663`) + full 29-crate audit. Note: user request item 4 typo ("fix linux v1.6.1 的 blueprint") is normalized to revising this Windows `v1.6.1` blueprint (propagating any shared cross-platform contract fix back to `LINUX_V161_PORT_BLUEPRINT.md`). Shared non-macOS UI fixes from Linux R1–R3 (`GR1-1`..`GR1-3`, `write_private_export_atomic`, `GR2-1` 640 px stacked Command Palette & 540 px Auth/MITM modal, `GR2-2` Settings `Paste bash` placeholder height + border, `GR2-3` narrow Files pane `Following` pill cap & filename ellipsis, `GR3-1` Command Palette `w_full()` Taffy/GPUI `flex_col` ellipsis width fix, `GR3-2` Files `Name` column `min_w(120 px)`) are pre-applied in shared workspace views prior to Windows Round 1.
- **rev 0 pre-flight cross-compile (`cargo-xwin 0.24.2` on `192.168.50.220`, 2026-12-11)**: All 29 crates + workspace tests passed `cargo xwin check --target x86_64-pc-windows-msvc --workspace --tests` (0 errors). Full PE32+ linking via `lld-link` succeeded for `zenterm-sh.exe` (release, `3.2 MB`), `zenterm-jobd.exe` (release, `2.6 MB`), and `zenterm-desktop.exe` (debug with runtime HLSL shaders, `105 MB`). Fixed 3 `cfg(windows)` items pre-flight: `#[derive(Debug)]` on `zenterm-rpc::transport::imp::OwnedHandle`, `u128::from(INFINITE - 1)` clamp on `transport.rs`, and `cfg(not(unix))` fallback `process_alive(self.pid)` in `zenterm-pty::foreground_pid()` (since `portable-pty`'s `MasterPty::process_group_leader()` is Unix-only). Documented two Windows native toolchain notes: (a) `aws-lc-sys v0.47.0` requires `nasm` on `PATH` (or `AWS_LC_SYS_NO_ASM=1`); (b) `gpui v0.2.2` release build invokes native Windows `fxc.exe` (`D3DCompile`) to generate `shaders_bytes.rs` (must run on native Windows `192.168.50.41`). Also queued for Windows Round 1 grill: evaluate embedding `packaging/windows/zenterm.ico` via existing `embed-resource` in `Cargo.lock` and GUI `windows_subsystem = "windows"` handling vs CLI probe stdout.
- **rev 1 (Round 1)**: _Pending execution on `192.168.50.41` (blocked on `publickey`-only OpenSSH config until operator authorizes key or password auth)._
- **rev 2 (Round 2)**: _Pending execution on `192.168.50.41`._
- **rev 3 (Round 3)**: _Pending execution on `192.168.50.41`._
