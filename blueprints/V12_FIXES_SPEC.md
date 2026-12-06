# Zenterm v1.2 fixes spec: shortcuts, Settings variables, crash recovery

Status: approved by the operator 2026-12-06 ("整理 1-3 的修复的 b3ehive v3 blueprint，补入之前 blueprint，然后改完").
Items: `term#TRM-007`, `chrome#CHR-006`, `chrome#CHR-007`, `term#TRM-008`, `top#MST-008`.
Revision kind: minor append (new ids only; accepted items stay `[x]` under non-regression).

## 1. Reported defects

1. **Classic shortcuts do nothing.** `zenterm-term-view::keys::encode_keystroke` returns `None` for every `Cmd+…`
   chord, so `⌘←`/`⌘→` never reach the shell. `⌘↑`/`⌘↓` are routed to the pane as `PromptPrev`/`PromptNext` but no
   handler exists. `⌥←`/`⌥→` send `CSI 1;3D`/`CSI 1;3C`, which zsh does not bind and prints as `;3D`. `⇧↩` sends `CR`, so
   agent prompts (Claude Code, Codex) cannot insert a newline. Font zoom does not exist. The WaveTerm 1:1 learn pass
   listed these keys (`frontend/app/view/term/term-model.ts`, `frontend/app/store/keymodel.ts`) and the port dropped
   them.
2. **Settings "+ Variable" does not save.** Adding a variable from the Environment section and typing a name and value
   leaves nothing persisted. The fix is located by a headless GPUI interaction test that drives the real `SettingsView`
   inside the real window shell (click, type, Tab, Enter, click elsewhere, switch scope), not by reading code.
3. **A crash loses every terminal.** Local panes are children of the GUI process, so a crash kills each shell and every
   agent running in it. On restart, panes come back without their working directory, their shell-exported environment
   or their agent session.

## 2. Shortcut table (normative)

Terminal pane (`TRM-007`, `zenterm-term-view`). Every row is asserted by a unit test on the encoder or the action.

| Keys (macOS) | Effect | Bytes / action | Reference |
|---|---|---|---|
| `⌘←` / `⌘→` | line start / end | `0x01` / `0x05` | WaveTerm `term-model.ts`; iTerm2 Natural Text Editing |
| `⌥←` / `⌥→` | word back / forward | `ESC b` / `ESC f` | iTerm2 Natural Text Editing; Terminal.app |
| `⌘⌫` | delete to line start | `0x15` | iTerm2 |
| `⌥⌫` | delete previous word | `0x17` | iTerm2 |
| `⌘⌦` (`fn⌘⌫`) | delete to line end | `0x0b` | iTerm2 |
| `⌥⌦` (`fn⌥⌫`) | delete next word | `ESC d` | iTerm2 |
| `⇧↩` | newline inside agent prompts | `0x0a`; kitty `CSI 13;2u` when the app enabled kitty keyboard disambiguation | WaveTerm `term:shiftenternewline` (default on) |
| `⌘↑` / `⌘↓` | previous / next prompt | scroll to the OSC 133 / 16162 prompt mark | ARCHITECTURE_SPEC §5.2 (already routed) |
| `⇧Home` / `⇧End`, `⌘Home` / `⌘End` | scrollback top / bottom | view scroll, no bytes | WaveTerm `term-model.ts` |
| `⌘=` (`⌘+`) / `⌘-` / `⌘0` | font larger / smaller / reset | per-pane, persisted in `spec.meta["term:fontsize"]`, 8–32 pt | iTerm2, WaveTerm `term:fontsize` |
| Linux `Ctrl+Shift+C` / `Ctrl+Shift+V` | copy / paste | clipboard actions | WaveTerm `term-model.ts` |

Rules:
- The editing rows apply in the primary and the alternate screen alike, as in iTerm2 and WaveTerm.
- `⌥←`/`⌥→`/`⌥⌫`/`⌥⌦` use these bytes whether or not Option is Meta: arrows and deletes never compose characters.
- Bare letters with `Cmd` stay app shortcuts. Unbound `Cmd+letter` chords are still not sent to the PTY.

Chrome and panes (`CHR-006`, `zenterm-two-layer-tabbar` grammar + `zenterm-window-shell`):

| Keys | Effect | Reference |
|---|---|---|
| `⌃⇥` / `⌃⇧⇥` | next / previous PAGE | Chrome, iTerm2, Terminal.app |
| `⌘]` / `⌘[` | next / previous pane (layout order) | WaveTerm `keymodel.ts` |
| `⌘⌥←→↑↓` | focus the neighbouring pane in that direction | iTerm2 |
| `⌘⇧W` | close the active PAGE | WaveTerm `keymodel.ts` |
| `⌘⇧↩` | magnify the focused pane (alias of `⌘M`) | iTerm2 |

- DECIDE `ctrl_tab_exception=chrome` (2026-12-06): `⌃⇥`/`⌃⇧⇥` are the only Ctrl chords the chrome takes. The legacy
  encoding cannot tell `⌃⇥` from `⇥`, so no terminal program loses a key. Every other Ctrl chord still reaches the PTY;
  the CHR-004 collision proof is extended, not relaxed.
- DECIDE `pane_nav=cmd_opt_arrows` (2026-12-06): WaveTerm's `Ctrl+Shift+Arrows` would break the terminal-supremacy
  rule. `⌘⌥Arrows` (iTerm2) is free, because Layer 1 uses only `⌘⌥⇧←/→`.
- Out of scope: `⌘N` (zenterm is single-window) and bare `F2` (TUIs use it).

`docs/SHORTCUTS.md` lists every binding (pane, chrome and app menu) with these references. The CHR-006 gate checks
that the table and `bindings()` agree.

## 3. Settings variables (`CHR-007`)

Required behaviour, each covered by a headless test against the real view mounted by the real window shell:

1. `+ Variable` adds a row and starts editing its name. Typed characters appear.
2. `Tab` moves to the value; `Enter` commits. The row is saved (`env.set`) as soon as it is valid. A name-only row saves
   as `NAME=""`.
3. Clicking anywhere else, switching scope, closing the page or leaving the window commits and saves too.
4. Reopening Settings (a fresh view) shows the saved row.
   - GLOBAL lands in `settings.toml` `[env]`.
   - TAB and PAGE land in workspace and tab meta.
   - A new terminal resolves the variable.
5. An invalid row shows its reason on the row and never discards what was typed.

**Root cause (found by the headless test, 2026-12-06):** Settings opens as the ephemeral overlay over a scrim whose
mouse-down closes the overlay (`zenterm-window-shell` `view/render.rs` `overlay-scrim`). The overlay pane did not
occlude, so GPUI delivered every press inside Settings to the scrim too. The page was unmounted before its own click
handler ran, and the open edit was dropped without `env.set`. Fix: the overlay pane occludes
(`view/pane.rs`, `.occlude()`). Hardening: every exit path saves, saves are sequenced, and each valid row saves even
when another row is invalid.

`⌃⇥`/`⌃⇧⇥` live in `ctrl_exceptions()`, next to `bindings()`. `all_bindings()` is the single table, so the accepted
CHR-002/CHR-004 assertions ("every `bindings()` chord holds ⌘") stay true.

## 4. Crash recovery (`TRM-008` + `MST-008`)

### 4.1 Durable local panes

- Local terminal panes run under the durable job holder `zenterm-jobd`. It is a separate process in its own process
  group, with a `0600` socket in a `0700` directory.
- The pane keeps its job id in `spec.meta["term:job"]`, which is persisted.
- If the GUI crashes, every shell, its children (agents included), its cwd and its exported environment keep running.
- On restart, a pane whose job is still alive reattaches. The output ring is replayed, then a resize makes full-screen
  programs redraw.
- Closing a pane kills and removes its job.
- A normal quit (`⌘Q`, last window closed) kills and removes every job this app owns. The holder then idle-exits.
- The desktop starts the holder if its socket does not answer. The binary ships next to the app binary: `.app`
  `Contents/MacOS/zenterm-jobd` and the Linux tarball.
- `settings.toml` `term.durable = false` restores in-process PTYs.
- DECIDE `durable_local_default=on` (2026-12-06): crash survival is the agentic-terminal requirement. The cost is one
  extra Unix-socket hop per read and write. It must keep the TRM-005 budgets: 100 MB flood `< 1.0 s` and key-to-PTY
  overhead `< 0.5 ms` p95, measured headless in the TRM-008 gate.

### 4.2 Respawn when the holder is gone

This covers reboots and a killed holder. Respawn restores:

1. **cwd.** The last reported cwd (`spec.cwd`, written on every OSC 7). It falls back to the hot-CWD chain, never `~`
   (DEC-05).
2. **Shell-exported environment.**
   - Shell integration (`zsh`, `bash`; `fish` best effort) reports, at each prompt and only when the set changed, the
     exported variables that differ from the spawn environment.
   - The report is `OSC 16162 ; E ; <token> ; <base64 json>`. `<token>` is a per-spawn random value passed in
     `ZENTERM_REPORT_TOKEN` (a protected name). Reports without the matching token are dropped, so a `cat`ed file
     cannot inject variables.
   - The delta is persisted in `spec.meta["term:env"]` (≤ 64 KiB) and applied after the layered env at respawn.
   - Never captured: protected names, `PWD`, `OLDPWD`, `SHLVL`, `_`, `TERM*`, `COLUMNS`, `LINES`, `DYLD_*`, `LD_*`, and
     secret-like names (`*TOKEN*`, `*SECRET*`, `*PASSWORD*`, `*PASSWD*`, `*CREDENTIAL*`, `*API_KEY*`, `*PRIVATE*`).
     Skipped names are counted, and the restore toast says how many were skipped.
   - DECIDE `env_capture_secret_policy=skip_secret_like` (2026-12-06): exported secrets survive a GUI crash through
     4.1, but are never written to disk.
3. **Agent session.**
   - While a pane runs `claude`, `codex`, `opencode` or `zenpi`, `spec.meta["term:agent"]` holds
     `{kind, session, flags}`. It is cleared when the shell returns to its prompt, so an agent that exited is never
     resumed.
   - After respawn, at the first ready prompt, the pane types the resume command.
   - The toast says `Resumed <kind> session <id8>`.

| Agent | Session id source | Resume command |
|---|---|---|
| `claude` | `--resume`/`-r`/`--session-id` on its command line. Otherwise the newest `$CLAUDE_CONFIG_DIR` (default `~/.claude`) `projects/<cwd with every non-alphanumeric char → '-'>/<uuid>.jsonl` modified after the agent started and not claimed by another pane. Re-checked every 10 s while running (`/resume` and `/clear` change it). | `claude --resume <uuid>` |
| `codex` | The newest `$CODEX_HOME` (default `~/.codex`) `sessions/**/rollout-*.jsonl` whose first line `session_meta.payload.cwd` equals the pane cwd, modified after the agent started and not claimed. Id from `payload.id`. | `codex resume <uuid>` |
| `opencode` | — | `opencode --continue` |
| `zenpi` | — | `zenpi -c` (newest session for the cwd) |

- Session ids must match `^[0-9a-fA-F-]{8,64}$`. Only allowlisted flags are kept, and each value must match
  `^[A-Za-z0-9._:/-]{1,64}$`:
  - `claude`: `--model`, `--permission-mode`, `--dangerously-skip-permissions`;
  - `codex`: `-m`/`--model`, `--full-auto`, `-s`/`--sandbox`, `-a`/`--ask-for-approval`,
    `--dangerously-bypass-approvals-and-sandbox`.
- Nothing else from the PTY stream is ever re-typed.
- DECIDE `agent_resume_scope=crash_and_quit` (2026-12-06): an agent running when the app stopped (crash or quit) is
  resumed on next launch. `settings.toml` `term.resume_agents = false` turns this off. Closing the pane forgets it.

### 4.3 Gates (headless; no window opens on the operator's desktop)

- **TRM-008:**
  - durable backend round trip;
  - GUI-side drop without quit keeps the job, and reattach replays the marker output;
  - holder killed → respawn at the recorded cwd with the env delta;
  - token-less env report rejected;
  - secret-like names skipped;
  - claude and codex session resolution against fixture session stores;
  - resume command typed once, with a fake `claude` on `PATH` that records its argv;
  - flood and latency budgets.
- **MST-008:**
  - the desktop starts and finds the holder;
  - a headless "crash" (process killed without quit hooks) followed by a restart reattaches a live job, and the
    fake agent is still running;
  - a normal quit leaves no jobs;
  - the `.app` and the Linux tarball contain `zenterm-jobd`;
  - full workspace fmt, clippy, tests, deny, audit, unsafe and secret scans.
