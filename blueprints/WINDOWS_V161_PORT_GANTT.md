# Zenterm Windows v1.6.1 — Port Execution Gantt

Locked baseline: macOS `v1.6.1` (`8df585560663`) · Cross-compile host: `192.168.50.220` (`cargo-xwin`) · Target host: `Panda@192.168.50.41`.

```mermaid
flowchart LR
    B0["Baseline Audit & Rev 0 Blueprint\n(8df585560663)"] --> W1["WIN-001\nCredMan + win_acl"]
    W1 --> W2["WIN-002\nNamed Pipe RPC + EqualSid"]
    W1 --> W3["WIN-003\nConfig/Store/Srv + Rename Fixes"]
    B0 --> W4["WIN-004\nFS Hardening"]
    W1 --> W5["WIN-005\nSSH Named-Pipe Agent + WSL"]
    B0 --> W6["WIN-006\nConPTY Job Object + procinfo"]
    W2 --> W7["WIN-007\nDurable Job Named Pipe"]
    W6 --> W7
    W7 --> W8["WIN-008\nzt CLI Windows"]
    W1 --> W9["WIN-009\nCmd/Pwsh + OSC7 + getrandom"]
    W7 --> W10["WIN-010\nTermView Shell/WSL/Shortcuts"]
    W9 --> W10
    B0 --> W11["WIN-011\nWorkspace Git + Chrome Env"]
    W4 --> W12["WIN-012\nFiles Drive Roots + SideWidgets"]
    W8 --> W13["WIN-013\nDesktop, Probes, ICO & Packager"]
    W10 --> W13
    W11 --> W13
    W12 --> W13
    W3 --> W13
    W5 --> W13
    W13 --> XW["cargo-xwin MSVC Check\n(50.220)"]
    XW --> R1["Round 1 on 50.41\nTest -> Grill -> Fix BP -> Fix Code"]
    R1 --> R2["Round 2 on 50.41\nTest -> Grill -> Fix BP -> Fix Code"]
    R2 --> R3["Round 3 on 50.41\nTest -> Grill -> Fix BP -> Fix Code"]
    R3 --> DONE["Windows v1.6.1 Green & Archived"]
```

| Wave | Items | Key Deliverable | Status |
|---|---|---|---|
| W0 — Freeze & Audit | 29-crate audit, `WINDOWS_V161_PORT_BLUEPRINT.md` rev 0 | Spec locked to `1.6.1` | Done |
| W1 — Win32 Security Primitives | `WIN-001`, `WIN-002`, `WIN-003`, `WIN-004`, `WIN-005` | CredMan, `win_acl`, Named Pipe IPC, rename fixes, FS reparse guard, SSH pipe agent | Pending |
| W2 — PTY, Jobd & Shells | `WIN-006`, `WIN-007`, `WIN-008`, `WIN-009`, `WIN-010` | ConPTY Job Object, `zenterm-jobd.exe`, `zt.exe`, `Cmd`/`Pwsh`, OSC 7, `getrandom` | Pending |
| W3 — Chrome, Files & Packaging | `WIN-011`, `WIN-012`, `WIN-013` | `git worktree` Win32 env, drive-letter explorer, desktop probes, `zenterm.ico`, packager | Pending |
| W4 — Cross-Compile Check | `WIN-014` (xwin) | Clean `x86_64-pc-windows-msvc` compilation on `50.220` | Pending |
| W5 — Grill Loop R1–R3 | `WIN-014` (R1–R3 on `50.41`) | `windows_v161_grill_r{1,2,3}.md`, `windows_v161_r{1,2,3}.log`, Blueprint `rev 1–3`, `zenterm-1.6.1-x86_64-windows.zip` | Blocked on `50.41` SSH pubkey |
