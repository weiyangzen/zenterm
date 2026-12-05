# Platform worker brief — zenterm (PLT-002..PLT-006)

You are a worker in a b3ehive execution run building zenterm: a clean-room, pure-Rust (GPUI) terminal-first desktop app focused on performance, security and visual craft. Master accepts; you implement and hand off.

Read first (in your worktree): `.b3/platform_contract.md` (THE API you must implement exactly), `blueprints/02_Platform_RustCore_Blueprint.md` (your item), `blueprints/ARCHITECTURE_SPEC.md` §2–3, `blueprints/learn/canon/zenterm_security_threat_model.md`, and your item's oracle `verify/gates/gate_plt_*.sh` (read it to know exactly what is checked — it contains master-authored black-box tests compiled against the contract; NEVER edit it or anything in `verify/`, `blueprints/`, root `Cargo.toml`, `deny.toml`).

Useful upstream understanding notes (behavior to learn from, never copy code): `blueprints/learn/files/pkg/**` and folder notes `blueprints/learn/pkg/**/current_folder_learn.md`.

Environment:
- `export PATH="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"` (cargo is not on PATH by default). Rust 1.97.1, edition 2024. Network is available for crates.io.
- Use a private target dir to avoid lock contention with other workers: `export CARGO_TARGET_DIR=$PWD/target` (default inside your worktree is fine).
- The workspace members glob is `platform/crates/*`, so a new crate dir with Cargo.toml is picked up automatically.
- Write files with the Write/Edit tools (shell heredocs may be blocked in worktrees).

Quality bar: production-grade, idiomatic Rust; small focused modules; doc comments on public items; unit tests in-crate for every non-trivial behavior; `cargo fmt`; `cargo clippy -p <crate> --all-targets -- -D warnings` clean; no `unwrap()` on fallible I/O outside tests; `#![forbid(unsafe_code)]` at crate root; `[lints] workspace = true`.

Definition of done: `bash verify/gates/<your gate>.sh` prints `PASS ...` in your worktree. Then `git add -A platform/crates Cargo.lock && git commit -m "<ITEM>: <summary>"` and report: item id, crates + LOC, gate output tail, commit sha/branch, and any contract ambiguity you resolved (and how).
