# Zenterm v1.8.3 Specification — Flush-Left PAGE Bar & Live `zenpi` `50.168` DeepSeek + GPT Verification (`b3ehive v3.3`)

> **Canon ID**: `C-ZT-V183-SPEC`
> **Protocol**: `b3ehive v3.3` (`b3ehive-blueprint-stack/v1`, Anti-Cartesian 3-Layer Stack: `1 Master` + `2 Platforms` + `3 Isolated Leaves`, `dag_ordered`, empirical `est_loc`, blocking per-item oracles)
> **Governs**: `term#TRM-017`, `chrome#CHR-024`, `top#MST-021`
> **Related Decisions**: [`OPEN_DECISIONS.md#DEC-18`](OPEN_DECISIONS.md), [`OPEN_DECISIONS.md#DEC-19`](OPEN_DECISIONS.md)
> **Non-Regression**: Preserves every accepted `v1.0`–`v1.8.2` `[x]` receipt, `#![forbid(unsafe_code)]`, zero localhost TCP, secret redaction, `v1.8.0` click-drag fix (`CHR-021`), `v1.8.2` rail pane close `×` & hidden mode pill (`DEC-17`), and `zenterm × zenpi` dual-repo federation (`gate_synergy_blueprints.sh`).

---

## 1. Motivation & Forensic Diagnosis

Two concrete operational defects surfaced in `v1.8.2`:

1. **Layer-2 PAGE Strip Left-Edge Alignment Defect (`CHR-024`, `DEC-18`)**:
   - In `targets/chrome/crates/zenterm-two-layer-tabbar/src/view/l2.rs` (`render_l2`), Layer 2 computed `target = m.connector_x(l1.active_dot_x, max_conn)` and `tabs_x = m.l2_tabs_x(conn_x.floor())`, indenting the entire PAGE row horizontally to align beneath the active Layer-1 TAB's accent dot (`104 px` on TAB 1 on macOS, `240+ px` on TAB 2, `380+ px` on TAB 3+).
   - **User Impact**: Wastes leading horizontal space in the PAGE row, leaves a jarring blank void on the left edge, and shifts every PAGE tab horizontally whenever the user switches Layer-1 TABs.
   - **Root Fix**: Permanently pin Layer-2 PAGE tabs flush-left at `m.l2_tabs_leading()` (`8.0 px` = `s.sm`, symmetrical with `inset_trailing = 8.0 px` and leaving `2.0 px` inside the `6.0 px` left inverse-radius flare of active `Main` so zero pixels clip at `x = 0`), removing the L1-dot indentation and `└` connector offset. The connected active Layer-1 card silhouette (`p.l2` fill with concave flares) already visually parents the Layer-2 strip without indenting PAGE tabs.

2. **`zenterm` Live & Hermetic Verification of `zenpi` Running `192.168.50.168:18080` DeepSeek & GPT Series Models (`TRM-017` + `MST-021`, `DEC-19`)**:
   - Forensic inspection of `targets/term/crates/zenterm-durable-job/src/headless_agent.rs` and `app/zenterm-desktop/src/zenpi_bridge.rs` revealed three gaps when supervising a **real** `zenpi --mode headless` process against `192.168.50.168:18080` (`toklens-backend`):
     1. **Nested v2 Event & Terminal Response Parsing Gap (`TRM-017`)**: Real `zenpi --mode headless` emits nested v2 events (`{"type":"event","sequence":N,"request_id":"p1","event":{"type":"approval_request"|"tool_started"|"tool_finished"|"assistant_text_delta"|"turn_completed"|"turn_failed",...}}`) and terminal v1/v2 responses (`{"schema_version":1,"id":"p1","type":"response","command":"prompt","success":true|false,"data":{"assistant":{"content":...,"metadata":{"model":...}}},"error":...,"code":...}`). Previously `HeadlessAgentHandle::apply_stdout_line` only checked top-level `type`/`summary`, missing nested `zenpi` events and terminal assistant replies, and `send_prompt` / `shutdown` omitted `"id"` fields.
     2. **Per-Worker Env Propagation & Secret Redaction (`TRM-017` + `MST-021`)**: `ZenpiBridge::spawn_local` had no way to pass isolated per-worker environment variables (`ZENPI_BASE_URL`, `ZENPI_API_KEY`, `ZENPI_MODEL`, `ZENPI_WIRE_API`, `ZENPI_PROVIDER`, `NO_PROXY`, `HOME`), nor did `HeadlessEventRing` scrub configured secret values / bearer tokens before retaining lines.
     3. **No End-to-End Zenterm Probe Covering Both `50.168` Model Families (`MST-021`)**: `zenterm-desktop --probe` lacked a `zenpi-models` harness verifying real `zenpi` execution inside Zenterm (both via `ZenpiBridge` headless JSONL AND inside a real Zenterm PTY + VT `TermBlockView`) across both **DeepSeek series** (`deepseek-flash`, `deepseek-v4-pro` on `/v1/chat/completions` with reasoning + tool calls) and **GPT/Codex series** (`gpt-6.3-astra`, `gpt-6.2-sol` on `/responses` with reasoning + tool calls).

---

## 2. Detailed Engineering Contracts

### 2.1 `term#TRM-017` — Real `zenpi` v2 Headless Protocol & Secret-Redacted Supervision
- **Owned Paths**: `targets/term/crates/zenterm-durable-job/src/headless_agent.rs`, `verify/gates/gate_trm_v183_zenpi_protocol.sh`.
- **Requirements**:
  1. Preserve 100% compatibility with existing `TRM-016` flat JSONL tests (`status`, `approval_request`, `approval_resolved`, `heartbeat`, bounded ring, zero VT grid, clean reap).
  2. Parse real `zenpi` v2 nested `{"type":"event","sequence":N,"request_id":...,"event":{...}}` envelopes (extracting nested `event.type`: `approval_request`, `approval_resolved`, `tool_started`, `tool_finished`, `assistant_text_delta`, `turn_completed`, `turn_failed`, `error`).
  3. Parse real `zenpi` terminal `{"type":"response","id":...,"command":...,"success":true|false,"data":{"assistant":{"content":...,"metadata":{"model":...}}},"error":...,"code":...}`, recording per-request terminal outcomes (`HeadlessResponseOutcome`: `request_id`, `command`, `success`, `content`, `model`, `error`, `code`) and updating snapshot status (`Idle` on successful prompt response, `Red` on failure).
  4. Auto-assign monotonic deterministic request IDs (`zt-req-<N>`) on `send_prompt`, `send_steer`, `send_approve`, `send_resume`, `send_cancel`, `shutdown`, plus expose `send_prompt_with_id(&self, id: &str, text: &str)` and `wait_for_response(&self, id: &str, timeout: Duration) -> Option<HeadlessResponseOutcome>`.
  5. Redact any secret-like environment values passed in `HeadlessAgentConfig.env` (keys matching `*KEY*`, `*TOKEN*`, `*SECRET*`, `*PASSWORD*`) as well as `sk-*` bearer prefixes from every line pushed into `HeadlessEventRing` and `summary` before storage.
- **Oracle**: `verify/gates/gate_trm_v183_zenpi_protocol.sh`.

### 2.2 `chrome#CHR-024` — Flush-Left Layer-2 PAGE Bar
- **Owned Paths**: `targets/chrome/crates/zenterm-two-layer-tabbar/src/metrics.rs`, `targets/chrome/crates/zenterm-two-layer-tabbar/src/view/l1.rs`, `targets/chrome/crates/zenterm-two-layer-tabbar/src/view/l2.rs`, `targets/chrome/crates/zenterm-two-layer-tabbar/src/view/mod.rs`, `targets/chrome/crates/zenterm-two-layer-tabbar/src/view/paint.rs`, `targets/chrome/tests/closure/tests/closure/v183_page_left_align.rs`, `targets/chrome/tests/closure/tests/closure/main.rs`, `verify/gates/gate_chr_v183_page_left_align.sh`.
- **Requirements**:
  1. `ChromeMetrics::l2_inset = tokens.spacing.sm` (`8.0 px`, symmetrical with `inset_trailing = 8.0 px`), and `ChromeMetrics::l2_tabs_leading(&self) -> f32` returns `self.l2_inset.max(self.flare)` (`8.0 px`).
  2. `TwoLayerTabBar::render_l2` fixes `tabs_x = m.l2_tabs_leading()` unconditionally:
     - `vp_left = tabs_x - m.flare` (`2.0 px` >= `0.0`, keeping the `6.0 px` left concave flare of `Main` completely unclipped).
     - Removes L1-dot horizontal indentation (`connector_x` / `l2_tabs_x` shift) and `└` connector painting; `Main` (`l2-tab-0`) always sits flush-left regardless of which Layer-1 TAB is active (TAB 0, TAB 1, TAB 2, TAB 4, scrolled, fullscreen, macOS, Linux, Windows).
  3. Reclaim the full row width for L2 PAGE tabs (`avail = (width - tabs_x - m.inset_trailing - chip_reserve - buttons_w - add_gap).max(0.0)`), keeping `[+]`, `[▾ +wt]`, trailing CWD chip, overflow scroll/fades, `Main` pin at index 0, `CHR-019` inline rename, `CHR-021` click-drag guard, and `v1.8.2` right-rail close `×` 100% intact.
  4. Headless GPUI closure tests (`v183_page_left_align.rs`) verify exact `debug_bounds("l2-tab-0").origin.x` invariance (`<= 12.0 px`, delta `<= 0.5 px`) across activating L1 tabs `0..=4`, dragging L2 pages, and resizing window widths (`900 px` / `1280 px` / `1600 px`).
- **Oracle**: `verify/gates/gate_chr_v183_page_left_align.sh`.

### 2.3 `top#MST-021` — Zenterm `v1.8.3` `zenpi` `50.168` DeepSeek & GPT Probe, Blueprint Optimization & Release
- **Owned Paths**: `app/zenterm-desktop/src/zenpi_bridge.rs`, `app/zenterm-desktop/src/probe/zenpi_models.rs`, `app/zenterm-desktop/src/probe/mod.rs`, `app/zenterm-desktop/src/lib.rs`, `app/zenterm-desktop/tests/desktop.rs`, `app/zenterm-desktop/tests/synergy_interop.rs`, `app/zenterm-desktop/tests/zenpi_50168_models.rs`, `Cargo.toml`, `Cargo.lock`, `README.md`, `docs/COMMUNITY_TESTING.md`, `blueprints/V183_PAGE_LEFT_AND_ZENPI_50168_SPEC.md`, `blueprints/OPEN_DECISIONS.md`, `blueprints/README.md`, `blueprints/00_Master_Blueprint.md`, `verify/gates/gate_mst_v183_release.sh`.
- **Requirements**:
  1. `ZenpiBridge::spawn_local_with_env` & `ZenpiBridge::send_prompt_and_wait` supervise real `zenpi --mode headless` workers with isolated per-worker env vars (`ZENPI_BASE_URL`, `ZENPI_API_KEY`, `ZENPI_MODEL`, `ZENPI_WIRE_API`, `ZENPI_PROVIDER`, `NO_PROXY`, `HOME`) while guaranteeing zero secrets in snapshots, logs, or SQLite.
  2. `zenterm-desktop --probe zenpi-models` exercises **real `zenpi`** inside Zenterm across BOTH:
     - **Path A (`ZenpiBridge` Headless JSONL)** and **Path B (Real Zenterm `TermBlockView` + `PtyBackend` PTY/VT pane)**,
     - **Hermetic loopback mode (default when `ZT_ZENPI_50168_LIVE!=1`)**: local loopback `50.168`-faithful mock gateway serving BOTH DeepSeek `/v1/chat/completions` (`deepseek-flash`, `deepseek-v4-pro`, SSE reasoning + tool call + multi-turn) AND GPT `/responses` (`gpt-6.3-astra`, `gpt-6.2-sol`, SSE reasoning + `function_call` + multi-turn), guaranteeing 100% deterministic CI verification with zero network/key dependencies.
     - **Live `192.168.50.168:18080` mode (`ZT_ZENPI_50168_LIVE=1`)**: targets `http://192.168.50.168:18080` (`DeepSeek`: `deepseek-flash`, `deepseek-v4-pro` via `/v1` `chat_completions`; `GPT`: `gpt-6.3-astra`, `gpt-6.2-sol` via `/responses`), sourcing API keys strictly in-memory from `ZT_50168_DEEPSEEK_API_KEY` / `ZT_50168_GPT_API_KEY` or local user config (`~/.config/opencode/opencode.jsonc`, `~/.codex/auth.json`), verifying real single-turn + `read` tool-call + multi-turn recall + clean PTY/VT rendering with zero secret leakage.
  3. Clean `b3ehive v3.3` blueprint optimization: reconcile stale v3.0.0 headers in `blueprints/00_Master_Blueprint.md` & `blueprints/README.md`, refresh all 6 same-name `*_Gantt.md` files and `stack_ir.json`, pass `validate_blueprint_stack.py stack|boundaries`, `b3elean`, and dual-repo `gate_synergy_blueprints.sh`.
  4. Release `v1.8.3`: bump workspace version to `1.8.3`, update `README.md` & `docs/COMMUNITY_TESTING.md`, pass `verify/gates/gate_mst_v183_release.sh` (including live `ZT_ZENPI_50168_LIVE=1` run on this Mac against `192.168.50.168:18080`!), build & sign isolated `target/release-bundle-1.8.3`, commit, push `main`, tag `v1.8.3`, and publish GitHub Release `v1.8.3`.
