//! Terminal monospace font resolution and explicit Nerd Font / PUA cascade list discovery.
//!
//! macOS CoreText does not perform a global installed-font scan for BMP Private Use Area
//! codepoints (`U+E000..=U+F8FF`) unless a covering font is explicitly present in
//! `kCTFontCascadeListAttribute` (or already cached on the current `CTLine`). By passing
//! user-configured and auto-discovered Nerd Font families through [`gpui::FontFallbacks`],
//! GPUI populates `kCTFontCascadeListAttribute` on every terminal font style (Regular, Bold,
//! Italic), preventing PUA icons from collapsing to `LastResort` (`[?]`) whenever a line has
//! no Plane-15 (`U+F0000..=U+FFFFD`) trigger glyph (GitHub Issue #1).

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use gpui::{FontFallbacks, TextSystem};
use parking_lot::Mutex;

/// Process-wide cache of installed system font family names (`TRM-015`).
/// Calling `TextSystem::all_font_names()` hits CoreText system-wide font enumeration
/// (~150–250 ms on macOS); caching the first non-empty list eliminates per-pane mount stalls
/// during virtualized scrolling and LRU hibernation wakeups.
type ResolvedFontCache = Mutex<HashMap<(String, Vec<String>), ResolvedMonoFont>>;

static INSTALLED_FONTS: OnceLock<Vec<String>> = OnceLock::new();
static RESOLVED_FONT_CACHE: OnceLock<ResolvedFontCache> = OnceLock::new();

/// Default platform monospace family used when the configured primary font is missing.
#[cfg(target_os = "macos")]
pub const DEFAULT_MONO_FAMILY: &str = "Menlo";
/// Default platform monospace family used when the configured primary font is missing.
#[cfg(target_os = "windows")]
pub const DEFAULT_MONO_FAMILY: &str = "Cascadia Mono";
/// Default platform monospace family used when the configured primary font is missing.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub const DEFAULT_MONO_FAMILY: &str = "DejaVu Sans Mono";

#[cfg(target_os = "macos")]
const PRIMARY_FALLBACKS: &[&str] = &[
    DEFAULT_MONO_FAMILY,
    "Menlo",
    "SF Mono",
    "Monaco",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "monospace",
];

#[cfg(target_os = "windows")]
const PRIMARY_FALLBACKS: &[&str] = &[
    DEFAULT_MONO_FAMILY,
    "Cascadia Mono",
    "Consolas",
    "Courier New",
    "Menlo",
    "CaskaydiaMono Nerd Font",
    "JetBrainsMono Nerd Font",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "monospace",
];

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const PRIMARY_FALLBACKS: &[&str] = &[
    DEFAULT_MONO_FAMILY,
    "JetBrains Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Noto Sans Mono",
    "Menlo",
    "JetBrainsMono Nerd Font",
    "monospace",
];

#[cfg(target_os = "windows")]
const PLATFORM_CASCADE_FALLBACKS: &[&str] = &[
    "CaskaydiaMono Nerd Font",
    "JetBrainsMono Nerd Font",
    "Symbols Nerd Font Mono",
    "Cascadia Mono",
    "Consolas",
    "Microsoft YaHei UI",
    "Courier New",
];

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const PLATFORM_CASCADE_FALLBACKS: &[&str] = &[
    "JetBrainsMono Nerd Font",
    "Symbols Nerd Font Mono",
    "JetBrains Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Noto Sans Mono",
    "Noto Sans CJK SC",
    "monospace",
];

/// Maximum number of auto-discovered fallback families appended after user-configured ones.
const MAX_AUTO_FALLBACKS: usize = 8;

/// Resolved primary monospace family and explicit CoreText/Fontconfig fallback cascade list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedMonoFont {
    pub primary: String,
    pub fallbacks: Option<FontFallbacks>,
}

/// Returns `true` if `name` is a symbol-only Nerd Font that lacks Latin glyphs (e.g. `'m'`)
/// and therefore must be used as a fallback rather than a primary terminal font.
pub fn is_symbol_only_font(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "symbols nerd font mono"
            | "symbols nerd font"
            | "nerdfontssymbolsonly"
            | "nerd fonts symbols only"
            | "powerlinesymbols"
            | "powerline symbols"
    )
}

/// Resolves a safe installed primary monospace family.
///
/// If `requested` is installed (case-insensitive match) and not symbol-only, returns the exact
/// installed family name. When `installed` is empty (headless/test text systems), keeps
/// `requested` unless it is empty or symbol-only. Otherwise falls back to
/// [`DEFAULT_MONO_FAMILY`] (or the first installed monospace fallback).
pub fn resolve_primary_family(installed: &[String], requested: &str) -> String {
    let req = requested.trim();
    if !req.is_empty() && !is_symbol_only_font(req) {
        if installed.is_empty() {
            return req.to_owned();
        }
        if let Some(exact) = installed.iter().find(|f| f.eq_ignore_ascii_case(req)) {
            return exact.clone();
        }
    }
    if installed.is_empty() {
        return DEFAULT_MONO_FAMILY.to_owned();
    }
    for candidate in PRIMARY_FALLBACKS {
        if let Some(exact) = installed.iter().find(|f| f.eq_ignore_ascii_case(candidate)) {
            return exact.clone();
        }
    }
    if !req.is_empty() && !is_symbol_only_font(req) {
        req.to_owned()
    } else {
        DEFAULT_MONO_FAMILY.to_owned()
    }
}

/// Classifies an installed font family into Nerd Font fallback priority tiers:
/// - Tier 0: dedicated symbol-only Nerd Fonts (`Symbols Nerd Font Mono`, `Symbols Nerd Font`).
/// - Tier 1: monospace Nerd Fonts (`*Nerd Font Mono*`, `*NerdFontMono*`, `* NFM`, `* NFM *`, `*NFM`).
/// - Tier 2: general Nerd Fonts (`*Nerd Font*`, `*NerdFont*`, `* NF`, `* NF *`, `* NFP`, `* NFP *`).
/// - Tier 3: Powerline fallback fonts (`PowerlineSymbols`, `Powerline Symbols`).
fn nerd_font_tier(name: &str) -> Option<u8> {
    let lower = name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if lower == "symbols nerd font mono" {
        return Some(0);
    }
    if lower == "symbols nerd font" || lower == "nerdfontssymbolsonly" || lower == "nerd fonts symbols only" {
        return Some(1);
    }
    if lower.contains("nerd font mono")
        || lower.contains("nerdfontmono")
        || lower.ends_with(" nfm")
        || lower.contains(" nfm ")
        || (lower.ends_with("nfm") && lower.len() > 3)
    {
        return Some(2);
    }
    if lower.contains("nerd font")
        || lower.contains("nerdfont")
        || lower.ends_with(" nf")
        || lower.contains(" nf ")
        || lower.ends_with(" nfp")
        || lower.contains(" nfp ")
    {
        return Some(3);
    }
    if lower == "powerlinesymbols" || lower == "powerline symbols" {
        return Some(4);
    }
    None
}

/// Builds the ordered, deduplicated fallback family list for `primary`.
///
/// 1. Starts with user-configured `configured` families (in user order, trimmed, excluding
///    `primary`). If `requested_primary` was a symbol-only Nerd Font, prepends it ahead of
///    auto-discovered fallbacks so its symbols are not lost.
/// 2. Appends auto-discovered Nerd Font / Powerline families from `installed` in deterministic
///    priority tier order (Tier 0 `Symbols Nerd Font Mono` → Tier 1 `Symbols Nerd Font` →
///    Tier 2 `*Nerd Font Mono*` / `*NFM` → Tier 3 `*Nerd Font*` / `*NF` → Tier 4
///    `PowerlineSymbols`), sorted alphabetically within each tier and capped at
///    [`MAX_AUTO_FALLBACKS`].
pub fn discover_nerd_fallbacks(installed: &[String], primary: &str, configured: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let primary_key = primary.trim().to_ascii_lowercase();
    if !primary_key.is_empty() {
        seen.insert(primary_key);
    }

    // 1. User-configured fallbacks (preserving order; matched to exact installed casing when present).
    for raw in configured {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }
        let resolved = installed
            .iter()
            .find(|f| f.eq_ignore_ascii_case(trimmed))
            .cloned()
            .unwrap_or_else(|| trimmed.to_owned());
        out.push(resolved);
    }

    // 2. Auto-discovered Nerd Fonts in priority tiers.
    let mut discovered: Vec<(u8, String)> = installed
        .iter()
        .filter_map(|name| {
            let trimmed = name.trim();
            let tier = nerd_font_tier(trimmed)?;
            Some((tier, trimmed.to_owned()))
        })
        .collect();
    discovered.sort_by(|(ta, a), (tb, b)| {
        ta.cmp(tb)
            .then_with(|| a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()))
    });

    let mut auto_added = 0usize;
    for (_, name) in discovered {
        if auto_added >= MAX_AUTO_FALLBACKS {
            break;
        }
        let key = name.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(name);
            auto_added += 1;
        }
    }

    #[cfg(not(target_os = "macos"))]
    for candidate in PLATFORM_CASCADE_FALLBACKS {
        let key = candidate.to_ascii_lowercase();
        if let Some(exact) = installed.iter().find(|f| f.eq_ignore_ascii_case(candidate))
            && seen.insert(key)
        {
            out.push(exact.clone());
        }
    }

    out
}

/// Resolves both primary monospace family and explicit `FontFallbacks` against `installed`.
pub fn resolve_mono_font_from_installed(
    installed: &[String],
    requested_primary: &str,
    configured_fallbacks: &[String],
) -> ResolvedMonoFont {
    let primary = resolve_primary_family(installed, requested_primary);
    let mut effective_configured: Vec<String> = Vec::with_capacity(configured_fallbacks.len() + 1);
    if is_symbol_only_font(requested_primary) {
        effective_configured.push(requested_primary.trim().to_owned());
    }
    effective_configured.extend(configured_fallbacks.iter().cloned());
    let fallbacks = discover_nerd_fallbacks(installed, &primary, &effective_configured);
    ResolvedMonoFont {
        primary,
        fallbacks: (!fallbacks.is_empty()).then(|| FontFallbacks::from_fonts(fallbacks)),
    }
}

/// Resolves primary monospace family and explicit `FontFallbacks` from the live GPUI [`TextSystem`].
/// Caches installed system font enumeration and resolved cascade lists process-wide (`TRM-015`).
pub fn resolve_mono_font(
    ts: &TextSystem,
    requested_primary: &str,
    configured_fallbacks: &[String],
) -> ResolvedMonoFont {
    let installed: &[String] = if let Some(cached) = INSTALLED_FONTS.get() {
        cached.as_slice()
    } else {
        let names = ts.all_font_names();
        if names.is_empty() {
            // Headless / test text systems return an empty list; do not lock the global cache.
            return resolve_mono_font_from_installed(&names, requested_primary, configured_fallbacks);
        }
        INSTALLED_FONTS.get_or_init(|| names).as_slice()
    };
    let key = (requested_primary.to_owned(), configured_fallbacks.to_vec());
    let cache = RESOLVED_FONT_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(hit) = cache.lock().get(&key) {
        return hit.clone();
    }
    let resolved = resolve_mono_font_from_installed(installed, requested_primary, configured_fallbacks);
    let mut guard = cache.lock();
    if guard.len() >= 128 {
        guard.clear();
    }
    guard.insert(key, resolved.clone());
    resolved
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(list: &[&str]) -> Vec<String> {
        list.iter().map(|v| (*v).to_owned()).collect()
    }

    #[test]
    fn ranks_nerd_fonts_by_tier_and_deduplicates_primary() {
        let installed = s(&[
            "Menlo",
            "Helvetica",
            "PowerlineSymbols",
            "MesloLGS NF",
            "Hack Nerd Font",
            "JetBrainsMono Nerd Font Mono",
            "FiraCode Nerd Font",
            "Symbols Nerd Font",
            "Symbols Nerd Font Mono",
            "CaskaydiaCove NFM",
        ]);
        let fb = discover_nerd_fallbacks(&installed, "Menlo", &[]);
        assert_eq!(
            fb,
            s(&[
                "Symbols Nerd Font Mono",
                "Symbols Nerd Font",
                "CaskaydiaCove NFM",
                "JetBrainsMono Nerd Font Mono",
                "FiraCode Nerd Font",
                "Hack Nerd Font",
                "MesloLGS NF",
                "PowerlineSymbols",
            ])
        );

        // Primary font is excluded from its own cascade list, user fallbacks come first.
        let fb2 = discover_nerd_fallbacks(
            &installed,
            "JetBrainsMono Nerd Font Mono",
            &s(&["Hack Nerd Font", "JetBrainsMono Nerd Font Mono", " "]),
        );
        assert_eq!(fb2[0], "Hack Nerd Font");
        assert_eq!(fb2[1], "Symbols Nerd Font Mono");
        assert!(
            !fb2.iter()
                .any(|f| f.eq_ignore_ascii_case("JetBrainsMono Nerd Font Mono"))
        );
    }

    #[test]
    fn missing_or_symbol_only_primary_falls_back_safely() {
        let installed = s(&["Menlo", "Symbols Nerd Font Mono", "JetBrainsMono Nerd Font"]);
        assert_eq!(resolve_primary_family(&installed, "NonExistentMono"), "Menlo");
        assert_eq!(resolve_primary_family(&installed, "menlo"), "Menlo");

        let resolved = resolve_mono_font_from_installed(&installed, "Symbols Nerd Font Mono", &[]);
        assert_eq!(resolved.primary, "Menlo");
        let list = resolved.fallbacks.expect("fallbacks").fallback_list().to_vec();
        assert_eq!(list[0], "Symbols Nerd Font Mono");
    }

    #[test]
    fn empty_installed_list_preserves_explicit_config() {
        let resolved =
            resolve_mono_font_from_installed(&[], "JetBrains Mono", &s(&["Symbols Nerd Font Mono"]));
        assert_eq!(resolved.primary, "JetBrains Mono");
        assert_eq!(
            resolved.fallbacks.expect("fallbacks").fallback_list(),
            &["Symbols Nerd Font Mono"]
        );
    }
}
