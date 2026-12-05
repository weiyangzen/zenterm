# zenterm-view-api rationale (LRN-005 transform)

## What

The single cross-leaf contract: ids, `ConnectionRef`, `HotCwdSnapshot`, `BlockViewFactory`/`ShellHostApi`/`BlockCommand`, and the versioned `DesignTokens`. Upstream areas are the block registry and view-model interface, the environment-injection boundary (`waveenv`), and every stylesheet whose values become tokens.

Traceability footprint: 30 rows in `blueprints/learn/traceability_index.tsv` name this crate (23 as primary owner).
Modes: `generated_support` 21, `many_to_one` 1, `one_to_many` 8. Dispositions: `harden_port` 1, `port_p0` 2, `replace_redesign` 27.
Main upstream areas (rows): `frontend/app/element` (12), `frontend/app/block` (4), `frontend/app/modals` (2), `frontend/app` (2), `frontend/app/tab` (2), `frontend/app/view` (2), `frontend/app/waveenv` (1), `frontend/layout/lib` (1).

## How

- Behavior parity: the per-view factory registry keyed by view name is kept, as a trait object that each leaf implements, so the shell never imports a leaf — evidence: `blueprints/learn/files/frontend/app/block/blockregistry.ts_learn.md`
- Target idioms over literal translation: an untyped view-model interface and global env injection become narrow Rust traits (`ShellHostApi`, `BlockViewFactory`), and drop means dispose — evidence: `blueprints/learn/files/frontend/types/custom.d.ts_learn.md`
- Visual craft: theme variables, Tailwind setup and per-widget SCSS collapse into one `DesignTokens` struct (OKLCH accents, 4 px grid, 120 ms motion); no hex in views — evidence: `blueprints/learn/canon/zenterm_visual_craft_tokens.md:168`
- Incremental verifiability: the crate builds without gpui (feature-gated), so headless platform crates and gates can depend on it — evidence: `platform/crates/zenterm-view-api/src/lib.rs:4`
- Test parity: token and boundary rules are checked by the workspace gate and by goldens, not by ported CSS tests — evidence: `blueprints/learn/validation_policy.md`
- Security hardening: leaf isolation through this crate is what the boundary scanner enforces (T-11/T-12 policy surface) — evidence: `blueprints/learn/canon/zenterm_security_threat_model.md:23`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (30 rows)

## Why

### Trait inversion instead of a shared global environment
- driver: three leaves must cooperate (term emits cwd, files consumes it, chrome hosts both) without importing each other
- alternatives: a global app object like the upstream env/atom store, which is worse because any view could reach any state and leaf isolation could not be checked
- tradeoff: each new cross-leaf capability needs a trait method and a contract bump
- significance: the `leaf ↛ leaf` rule becomes mechanically checkable
- level: V (`blueprints/ARCHITECTURE_SPEC.md:11` trait and design-token inversion in zenterm-view-api)

### Stylesheets become typed tokens
- driver: upstream styling is spread over dozens of SCSS files, with values that drift per widget
- alternatives: port the CSS values per widget crate, which is worse because the three leaves would diverge visually
- tradeoff: designers edit Rust constants, and golden screenshots must be refreshed on every token change
- significance: visual harmony is guaranteed by construction
- level: V (`blueprints/learn/canon/zenterm_visual_craft_tokens.md:168` DesignTokens shape)
