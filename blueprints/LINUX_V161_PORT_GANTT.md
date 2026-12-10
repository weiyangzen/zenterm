# Zenterm Linux v1.6.1 — Port Execution Gantt

Locked baseline: macOS `v1.6.1` (`8df585560663`) · Target host: `sansha@192.168.50.220` (Ubuntu 24.04.4 `x86_64`, 32 cores).

```mermaid
flowchart LR
    B0["Baseline Audit & Rev 0 Blueprint\n(8df585560663)"] --> L1["LNX-001\noo7 Secret Service"]
    B0 --> L2["LNX-002\nConfig/PTY/Jobd/0600 Hygiene"]
    B0 --> L3["LNX-003\nShortcuts & AltGr Parity"]
    B0 --> L9["LNX-009\nFix zenterm-vt & security_cd"]
    L3 --> L4["LNX-004\nClient Chrome & App Menu"]
    L1 --> L5["LNX-005\nFonts, Copy, ReduceMotion, Toast"]
    L3 --> L5
    L3 --> L6["LNX-006\nFail-Closed Linux Probes"]
    L4 --> L7["LNX-007\nDesktop Entry & Tarball Script"]
    L5 --> L8["LNX-008\ngate_linux_v161.sh"]
    L6 --> L8
    L7 --> L8
    L2 --> L8
    L9 --> L8
    L8 --> R1["Round 1 on 50.220\nTest -> Grill -> Fix BP -> Fix Code"]
    R1 --> R2["Round 2 on 50.220\nTest -> Grill -> Fix BP -> Fix Code"]
    R2 --> R3["Round 3 on 50.220\nTest -> Grill -> Fix BP -> Fix Code"]
    R3 --> DONE["Linux v1.6.1 Green & Archived"]
```

| Wave | Items | Key Deliverable | Status |
|---|---|---|---|
| W0 — Freeze & Audit | Baseline build, 29-crate audit, `LINUX_V161_PORT_BLUEPRINT.md` rev 0 | Spec locked to `1.6.1` | Done |
| W1 — Core & Security | `LNX-001`, `LNX-002`, `LNX-009` | `oo7` Secret Service, atomic `0600`, `zenterm-vt` resize & `dash` test fix | Pending |
| W2 — Chrome, UX & Probes | `LNX-003`, `LNX-004`, `LNX-005`, `LNX-006` | Shortcuts/AltGr, CSD window controls + `≡` menu, fonts/copy, fail-closed probes | Pending |
| W3 — Packaging & Gate | `LNX-007`, `LNX-008` | `build_linux_release.sh`, `install_user.sh`, `gate_linux_v161.sh` | Pending |
| W4 — Grill Loop R1 | `LNX-010` (R1) | `linux_v161_grill_r1.md`, `linux_v161_r1.log`, Blueprint `rev 1` | Pending |
| W5 — Grill Loop R2 | `LNX-010` (R2) | `linux_v161_grill_r2.md`, `linux_v161_r2.log`, Blueprint `rev 2` | Pending |
| W6 — Grill Loop R3 | `LNX-010` (R3) | `linux_v161_grill_r3.md`, `linux_v161_r3.log`, Blueprint `rev 3`, `zenterm-1.6.1-x86_64-linux.tar.gz` | Pending |
