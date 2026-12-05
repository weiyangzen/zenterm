//! Tree-sitter syntax highlighting.
//!
//! Grammars are compiled into the binary (official `tree-sitter-<lang>` crates,
//! C only — no dynamic loading). Each [`HighlightConfiguration`] is built lazily
//! on first use and cached for the process lifetime, so the idle cost of a
//! language that is never previewed is just its static parse tables.

mod languages;

use std::cell::RefCell;
use std::ops::Range;
use std::sync::{LazyLock, OnceLock};
use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter};

use languages::{LANGS, LangDef, lookup};
pub(crate) use languages::{detect_by_path, detect_by_shebang};

/// Sources larger than this are not highlighted (rendered plain instead).
pub const MAX_HIGHLIGHT_BYTES: usize = 4 * 1024 * 1024;

/// Semantic token class; the view maps each to a `DesignTokens` syntax color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HighlightKind {
    /// Reserved words and control flow (`fn`, `if`, `return`, `import`).
    Keyword,
    /// Function / method names (definitions and calls).
    Function,
    /// Macro names (`println!`, `#define`).
    Macro,
    /// Type names, including builtin types.
    Type,
    /// Constants, booleans, `nil`/`None`, enum variants.
    Constant,
    /// Numeric literals.
    Number,
    /// String and character literals.
    String,
    /// Escape sequences inside strings.
    Escape,
    /// Comments (including doc comments).
    Comment,
    /// Variables and parameters.
    Variable,
    /// Builtin variables such as `self` / `this`.
    VariableBuiltin,
    /// Struct fields, object keys, properties.
    Property,
    /// Operators.
    Operator,
    /// Brackets, delimiters, separators.
    Punctuation,
    /// Markup tags (HTML/XML element names).
    Tag,
    /// Attributes / annotations / decorators.
    Attribute,
    /// Constructors (`Some`, class instantiation).
    Constructor,
    /// Labels and lifetimes.
    Label,
    /// Module / namespace names.
    Module,
    /// Embedded code delimiters (e.g. `${ … }`).
    Embedded,
    /// Headings / emphasis / links in markup-like grammars.
    Markup,
}

/// Capture names recognised by every configuration and their token class.
/// tree-sitter-highlight picks the longest dotted prefix, so `function.builtin`
/// falls back to `function` when not listed.
const CAPTURES: &[(&str, HighlightKind)] = {
    use HighlightKind as K;
    &[
        ("attribute", K::Attribute),
        ("annotation", K::Attribute),
        ("decorator", K::Attribute),
        ("boolean", K::Constant),
        ("character", K::String),
        ("character.special", K::Escape),
        ("comment", K::Comment),
        ("conditional", K::Keyword),
        ("constant", K::Constant),
        ("constant.builtin", K::Constant),
        ("constant.macro", K::Macro),
        ("constructor", K::Constructor),
        ("define", K::Macro),
        ("delimiter", K::Punctuation),
        ("embedded", K::Embedded),
        ("escape", K::Escape),
        ("exception", K::Keyword),
        ("field", K::Property),
        ("float", K::Number),
        ("function", K::Function),
        ("function.macro", K::Macro),
        ("include", K::Keyword),
        ("keyword", K::Keyword),
        ("label", K::Label),
        ("macro", K::Macro),
        ("markup", K::Markup),
        ("method", K::Function),
        ("module", K::Module),
        ("namespace", K::Module),
        ("number", K::Number),
        ("operator", K::Operator),
        ("parameter", K::Variable),
        ("preproc", K::Macro),
        ("property", K::Property),
        ("punctuation", K::Punctuation),
        ("punctuation.special", K::Embedded),
        ("repeat", K::Keyword),
        ("storageclass", K::Keyword),
        ("string", K::String),
        ("string.escape", K::Escape),
        ("string.special", K::String),
        ("symbol", K::Constant),
        ("tag", K::Tag),
        ("tag.attribute", K::Attribute),
        ("text", K::Markup),
        ("type", K::Type),
        ("type.builtin", K::Type),
        ("variable", K::Variable),
        ("variable.builtin", K::VariableBuiltin),
        ("variable.parameter", K::Variable),
        ("variable.member", K::Property),
    ]
};

/// Lazily built configuration per entry of [`LANGS`]; `None` if the query failed
/// to compile (logged once, the language then renders plain).
static CONFIGS: LazyLock<Vec<OnceLock<Option<HighlightConfiguration>>>> =
    LazyLock::new(|| LANGS.iter().map(|_| OnceLock::new()).collect());

thread_local! {
    static HIGHLIGHTER: RefCell<Highlighter> = RefCell::new(Highlighter::new());
}

fn build_config(def: &LangDef) -> Option<HighlightConfiguration> {
    let highlights = def.highlights.join("\n");
    match HighlightConfiguration::new(
        (def.language)(),
        def.name,
        &highlights,
        def.injections,
        def.locals,
    ) {
        Ok(mut cfg) => {
            let names: Vec<&str> = CAPTURES.iter().map(|(n, _)| *n).collect();
            cfg.configure(&names);
            Some(cfg)
        }
        Err(e) => {
            tracing::warn!(lang = def.name, error = %e, "highlight query failed to compile");
            None
        }
    }
}

fn config_at(idx: usize) -> Option<&'static HighlightConfiguration> {
    CONFIGS[idx].get_or_init(|| build_config(&LANGS[idx])).as_ref()
}

fn config_for(lang: &str) -> Option<&'static HighlightConfiguration> {
    lookup(lang).and_then(|(i, _)| config_at(i))
}

/// Canonical names of every language [`highlight`] understands.
pub fn supported_languages() -> Vec<&'static str> {
    LANGS.iter().map(|l| l.name).collect()
}

/// Canonical language name for `name` (canonical or alias, e.g. `"rs"` → `"rust"`).
pub fn canonical_language(name: &str) -> Option<&'static str> {
    lookup(name).map(|(_, l)| l.name)
}

/// Highlight `src` as `lang` (canonical name or alias).
///
/// Returns non-overlapping, ascending byte ranges into `src`, each tagged with
/// its innermost token class; unhighlighted text is simply absent. Unknown
/// languages, sources over [`MAX_HIGHLIGHT_BYTES`] and parse failures yield an
/// empty vector (the caller renders plain text).
pub fn highlight(lang: &str, src: &str) -> Vec<(Range<usize>, HighlightKind)> {
    if src.is_empty() || src.len() > MAX_HIGHLIGHT_BYTES {
        return Vec::new();
    }
    let Some(cfg) = config_for(lang) else {
        return Vec::new();
    };
    HIGHLIGHTER.with(|h| {
        // A re-entrant borrow cannot happen (no callbacks into user code), but
        // fall back to a fresh highlighter rather than panic if it ever did.
        match h.try_borrow_mut() {
            Ok(mut h) => run(&mut h, cfg, src),
            Err(_) => run(&mut Highlighter::new(), cfg, src),
        }
    })
}

fn run(h: &mut Highlighter, cfg: &HighlightConfiguration, src: &str) -> Vec<(Range<usize>, HighlightKind)> {
    // A closure (not the fn item) so the injection lookup does not force `'static` onto `h`/`src`.
    #[allow(clippy::redundant_closure)]
    let events = match h.highlight(cfg, src.as_bytes(), None, |name| config_for(name)) {
        Ok(ev) => ev,
        Err(e) => {
            tracing::debug!(error = %e, "highlight failed");
            return Vec::new();
        }
    };
    let mut out: Vec<(Range<usize>, HighlightKind)> = Vec::new();
    let mut stack: Vec<HighlightKind> = Vec::new();
    for ev in events {
        match ev {
            Ok(HighlightEvent::HighlightStart(hl)) => {
                stack.push(CAPTURES.get(hl.0).map_or(HighlightKind::Variable, |c| c.1));
            }
            Ok(HighlightEvent::HighlightEnd) => {
                stack.pop();
            }
            Ok(HighlightEvent::Source { start, end }) => {
                let Some(&kind) = stack.last() else { continue };
                if start >= end {
                    continue;
                }
                match out.last_mut() {
                    Some((r, k)) if *k == kind && r.end == start => r.end = end,
                    _ => out.push((start..end, kind)),
                }
            }
            Err(e) => {
                tracing::debug!(error = %e, "highlight aborted");
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_compiles_and_highlights() {
        let mut failed = Vec::new();
        for (i, l) in LANGS.iter().enumerate() {
            if config_at(i).is_none() {
                failed.push(l.name);
            }
        }
        assert!(failed.is_empty(), "queries failed to compile: {failed:?}");
        assert!(supported_languages().len() >= 25);
    }

    #[test]
    fn rust_tokens() {
        let src = "// hi\nfn main() { let x = \"s\"; }";
        let hl = highlight("rust", src);
        let kind_of = |needle: &str| {
            let at = src.find(needle).unwrap();
            hl.iter()
                .find(|(r, _)| r.start <= at && at < r.end)
                .map(|(_, k)| *k)
        };
        assert_eq!(kind_of("// hi"), Some(HighlightKind::Comment));
        assert_eq!(kind_of("fn"), Some(HighlightKind::Keyword));
        assert_eq!(kind_of("main"), Some(HighlightKind::Function));
        assert_eq!(kind_of("\"s\""), Some(HighlightKind::String));
        // Ranges are ascending and non-overlapping.
        assert!(hl.windows(2).all(|w| w[0].0.end <= w[1].0.start));
    }

    #[test]
    fn common_languages_produce_expected_tokens() {
        let cases: &[(&str, &str, &str, HighlightKind)] = &[
            (
                "typescript",
                "const x: number = 1;",
                "number",
                HighlightKind::Type,
            ),
            (
                "typescript",
                "const x: number = 1;",
                "const",
                HighlightKind::Keyword,
            ),
            ("tsx", "const a = <div/>;", "div", HighlightKind::Tag),
            (
                "cpp",
                "#include <x>\nint main() { return 0; }",
                "return",
                HighlightKind::Keyword,
            ),
            (
                "cpp",
                "#include <x>\nint main() { return 0; }",
                "int",
                HighlightKind::Type,
            ),
            (
                "python",
                "def f():\n    return 'a'",
                "def",
                HighlightKind::Keyword,
            ),
            (
                "go",
                "package main\nfunc main() {}",
                "func",
                HighlightKind::Keyword,
            ),
            ("bash", "echo \"hi\" # c", "# c", HighlightKind::Comment),
            ("json", "{\"a\": 1}", "1", HighlightKind::Number),
            ("yaml", "a: 'b'", "'b'", HighlightKind::String),
            ("toml", "[x]\na = true", "true", HighlightKind::Constant),
            ("sql", "SELECT 1 FROM t", "SELECT", HighlightKind::Keyword),
            ("objc", "@interface A\n@end", "@interface", HighlightKind::Keyword),
            ("glsl", "uniform float t;", "float", HighlightKind::Type),
        ];
        for (lang, src, needle, want) in cases {
            let hl = highlight(lang, src);
            let at = src.find(needle).unwrap();
            let got = hl
                .iter()
                .find(|(r, _)| r.start <= at && at < r.end)
                .map(|(_, k)| *k);
            assert_eq!(got, Some(*want), "{lang}: {needle:?} in {hl:?}");
        }
    }

    #[test]
    fn aliases_and_unknown() {
        assert!(!highlight("rs", "fn a() {}").is_empty());
        assert!(highlight("klingon", "fn a() {}").is_empty());
        assert!(highlight("rust", "").is_empty());
        assert_eq!(canonical_language("py"), Some("python"));
    }

    #[test]
    fn html_injects_javascript() {
        let src = "<script>const a = 1;</script>";
        let hl = highlight("html", src);
        let at = src.find("const").unwrap();
        assert!(
            hl.iter()
                .any(|(r, k)| r.start <= at && at < r.end && *k == HighlightKind::Keyword),
            "{hl:?}"
        );
    }

    #[test]
    fn oversize_is_plain() {
        let big = "a".repeat(MAX_HIGHLIGHT_BYTES + 1);
        assert!(highlight("rust", &big).is_empty());
    }
}
