# Leaf worker brief — zenterm (TRM / CHR / FIL)

You are a worker in a b3ehive execution run building zenterm: a clean-room, pure-Rust (GPUI) terminal-first desktop app whose pillars are performance, security and high visual craft ("做漂亮点"). Master accepts; you implement and hand off.

Read first (in your worktree):
- `.b3/leaf_contract.md` — the API you must implement (your crate's section is binding; add more as needed).
- `.b3/platform_contract.md` — platform crates you consume (zenterm-view-api, -core, -store, -wps, -rpc, -secrets, -config, -layout, -cwd, -conn, -fs, -srv). Some may still be landing; read their source under `platform/crates/` to see what exists.
- Your blueprint: `blueprints/03_Leaf_TermEngine_Wsh_Blueprint.md`, `blueprints/04_Leaf_TwoLayerChromeUI_Blueprint.md`, or `blueprints/05_Leaf_HotCwdFiles_Widgets_Blueprint.md`; plus `blueprints/ARCHITECTURE_SPEC.md` (§2 security, §3 performance, §4 craft, §5 behavior contracts).
- Canon: `blueprints/learn/canon/zenterm_visual_craft_tokens.md` (exact geometry/colors — implemented in `zenterm_view_api::DesignTokens`; read tokens from there, never hard-code hex), `blueprints/learn/canon/zenterm_security_threat_model.md`, `blueprints/learn/canon/zenpi_two_layer_tabs.md` (chrome).
- Upstream understanding notes (behavior only; never copy code): `blueprints/learn/files/**` and `blueprints/learn/**/current_folder_learn.md` for the areas your crate absorbs (see `blueprints/learn/disposition_matrix.tsv` column rust_target).
- Your item's oracle `verify/gates/gate_*.sh` (it contains master black-box tests compiled against the contract). NEVER edit `verify/`, `blueprints/`, `deny.toml`, or other leaves.

Workspace: root `Cargo.toml` members currently list `platform/crates/*`. If `"targets/*/crates/*"` is not in `members`, add exactly that one entry (the only root edit you may make). Leaf crates go under `targets/<leaf>/crates/<crate>/`. NEVER depend on, import, or even mention in text another leaf's root path (`targets/term`, `targets/chrome`, `targets/files` — the boundary scanner greps for these strings in sibling leaves; refer to them as "the term leaf" etc.).

GPUI: gpui 0.2.2 from crates.io with `runtime_shaders` (already configured as `gpui = { workspace = true }`). Learn the API from its source and examples at `~/.cargo/registry/src/index.crates.io-*/gpui-0.2.2/` (examples/ has input handling, uniform_list, text, painting, window options). There is no ready-made text editor widget; build what you need with `EntityInputHandler`, `canvas`/custom `Element`s, `paint_quad`, `Path`, `shape_line`. Windows render on this Mac (screen capture works), so you can run examples to look at your work: `screencapture -x -o -l<windowid> out.png` (see `verify/lib/golden.sh` + `verify/lib/zt_golden.swift` for window-id lookup) and view the PNG with your Read tool.

Environment: `export PATH="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"`; Rust 1.97.1 edition 2024; network OK. Use your worktree-local target dir. Write files with Write/Edit tools (heredocs may be blocked). `cargo zigbuild` + zig are installed for musl.

Quality bar: production-grade idiomatic Rust, small modules, doc comments, unit tests for every non-trivial behavior, `cargo fmt`, `cargo clippy -p <crate> --all-targets -- -D warnings`, `#![forbid(unsafe_code)]` (only zenterm-pty may be allowlisted with `// SAFETY:`), no unwrap on fallible I/O outside tests, no println in libraries (tracing). Performance matters (no per-frame allocations in hot render paths where avoidable, O(visible) rendering). Visual craft matters: follow the token canon precisely.

Definition of done: `bash verify/gates/<your gate>.sh` prints `PASS ...` in your worktree. Commit (`git add -A targets Cargo.toml Cargo.lock && git commit -m "<ITEM>: <summary>"`), and report: item id, crates + LOC, gate output tail, commit sha/branch, contract ambiguities you resolved, and for UI items the path of at least one screenshot you captured and looked at.
