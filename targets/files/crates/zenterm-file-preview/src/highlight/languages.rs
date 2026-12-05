//! Static grammar registry: canonical names, aliases, file-name rules and the
//! official highlight/injection queries shipped by each `tree-sitter-<lang>` crate.

use tree_sitter::Language;

/// One supported grammar.
pub(crate) struct LangDef {
    /// Canonical name (what [`crate::supported_languages`] reports and what
    /// [`crate::classify`] puts into `PreviewKind::Code { lang }`).
    pub name: &'static str,
    /// Extra names accepted by [`crate::highlight`] (Markdown fence tags etc.).
    pub aliases: &'static [&'static str],
    /// Lower-case file extensions (without the dot).
    pub extensions: &'static [&'static str],
    /// Exact file names (case-sensitive), e.g. `Makefile`, `.zshrc`.
    pub file_names: &'static [&'static str],
    /// Grammar constructor.
    pub language: fn() -> Language,
    /// Highlight query parts, concatenated in order (base grammars first for
    /// grammars whose queries extend another, e.g. C++ over C).
    pub highlights: &'static [&'static str],
    /// Injection query (empty when the crate ships none).
    pub injections: &'static str,
    /// Locals query (empty when the crate ships none or it is incompatible).
    pub locals: &'static str,
}

/// Every grammar, in display order.
pub(crate) static LANGS: &[LangDef] = &[
    LangDef {
        name: "rust",
        aliases: &["rs"],
        extensions: &["rs"],
        file_names: &[],
        language: || tree_sitter_rust::LANGUAGE.into(),
        highlights: &[tree_sitter_rust::HIGHLIGHTS_QUERY],
        injections: tree_sitter_rust::INJECTIONS_QUERY,
        locals: "",
    },
    LangDef {
        name: "python",
        aliases: &["py", "python3", "py3"],
        extensions: &["py", "pyi", "pyw"],
        file_names: &[".xonshrc", "SConstruct", "SConscript"],
        language: || tree_sitter_python::LANGUAGE.into(),
        highlights: &[tree_sitter_python::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "javascript",
        aliases: &["js", "jsx", "node", "mjs", "cjs"],
        extensions: &["js", "mjs", "cjs", "jsx"],
        file_names: &[],
        language: || tree_sitter_javascript::LANGUAGE.into(),
        highlights: &[
            tree_sitter_javascript::HIGHLIGHT_QUERY,
            tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
        ],
        injections: tree_sitter_javascript::INJECTIONS_QUERY,
        locals: tree_sitter_javascript::LOCALS_QUERY,
    },
    LangDef {
        name: "typescript",
        aliases: &["ts", "mts", "cts"],
        extensions: &["ts", "mts", "cts"],
        file_names: &[],
        language: || tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        highlights: &[
            tree_sitter_typescript::HIGHLIGHTS_QUERY,
            tree_sitter_javascript::HIGHLIGHT_QUERY,
        ],
        injections: tree_sitter_javascript::INJECTIONS_QUERY,
        locals: tree_sitter_javascript::LOCALS_QUERY,
    },
    LangDef {
        name: "tsx",
        aliases: &[],
        extensions: &["tsx"],
        file_names: &[],
        language: || tree_sitter_typescript::LANGUAGE_TSX.into(),
        highlights: &[
            tree_sitter_typescript::HIGHLIGHTS_QUERY,
            tree_sitter_javascript::HIGHLIGHT_QUERY,
            tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
        ],
        injections: tree_sitter_javascript::INJECTIONS_QUERY,
        locals: tree_sitter_javascript::LOCALS_QUERY,
    },
    LangDef {
        name: "json",
        aliases: &["jsonc", "json5", "jsonl"],
        extensions: &[
            "json",
            "jsonc",
            "json5",
            "geojson",
            "jsonl",
            "ndjson",
            "webmanifest",
        ],
        file_names: &[
            ".babelrc",
            ".eslintrc",
            ".prettierrc",
            "composer.lock",
            "flake.lock",
        ],
        language: || tree_sitter_json::LANGUAGE.into(),
        highlights: &[tree_sitter_json::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "go",
        aliases: &["golang"],
        extensions: &["go"],
        file_names: &[],
        language: || tree_sitter_go::LANGUAGE.into(),
        highlights: &[tree_sitter_go::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "c",
        aliases: &["h"],
        extensions: &["c", "h"],
        file_names: &[],
        language: || tree_sitter_c::LANGUAGE.into(),
        highlights: &[tree_sitter_c::HIGHLIGHT_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "cpp",
        aliases: &["c++", "cxx", "cc", "hpp", "hxx"],
        extensions: &[
            "cc", "cpp", "cxx", "c++", "hh", "hpp", "hxx", "h++", "ino", "ipp", "tpp",
        ],
        file_names: &[],
        language: || tree_sitter_cpp::LANGUAGE.into(),
        highlights: &[tree_sitter_cpp::HIGHLIGHT_QUERY, tree_sitter_c::HIGHLIGHT_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "bash",
        aliases: &["sh", "shell", "zsh", "ksh", "shellscript", "console"],
        extensions: &["sh", "bash", "zsh", "ksh", "command", "bats"],
        file_names: &[
            ".bashrc",
            ".bash_profile",
            ".bash_logout",
            ".bash_aliases",
            ".profile",
            ".zshrc",
            ".zshenv",
            ".zprofile",
            ".zlogin",
            ".zlogout",
            ".envrc",
            "PKGBUILD",
        ],
        language: || tree_sitter_bash::LANGUAGE.into(),
        highlights: &[tree_sitter_bash::HIGHLIGHT_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "html",
        aliases: &["htm", "xhtml"],
        extensions: &["html", "htm", "xhtml"],
        file_names: &[],
        language: || tree_sitter_html::LANGUAGE.into(),
        highlights: &[tree_sitter_html::HIGHLIGHTS_QUERY],
        injections: tree_sitter_html::INJECTIONS_QUERY,
        locals: "",
    },
    LangDef {
        name: "css",
        aliases: &[],
        extensions: &["css"],
        file_names: &[],
        language: || tree_sitter_css::LANGUAGE.into(),
        highlights: &[tree_sitter_css::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "java",
        aliases: &[],
        extensions: &["java"],
        file_names: &[],
        language: || tree_sitter_java::LANGUAGE.into(),
        highlights: &[tree_sitter_java::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "ruby",
        aliases: &["rb"],
        extensions: &["rb", "rake", "gemspec", "ru", "erb-rb"],
        file_names: &[
            "Gemfile",
            "Rakefile",
            "Vagrantfile",
            "Brewfile",
            "Podfile",
            "Fastfile",
        ],
        language: || tree_sitter_ruby::LANGUAGE.into(),
        highlights: &[tree_sitter_ruby::HIGHLIGHTS_QUERY],
        injections: "",
        locals: tree_sitter_ruby::LOCALS_QUERY,
    },
    LangDef {
        name: "toml",
        aliases: &[],
        extensions: &["toml"],
        file_names: &["Cargo.lock", "Pipfile", "poetry.lock", "uv.lock"],
        language: || tree_sitter_toml_ng::LANGUAGE.into(),
        highlights: &[tree_sitter_toml_ng::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "yaml",
        aliases: &["yml"],
        extensions: &["yaml", "yml"],
        file_names: &[".clang-format", ".clangd"],
        language: || tree_sitter_yaml::LANGUAGE.into(),
        highlights: &[tree_sitter_yaml::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "lua",
        aliases: &[],
        extensions: &["lua"],
        file_names: &[],
        language: || tree_sitter_lua::LANGUAGE.into(),
        highlights: &[tree_sitter_lua::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "php",
        aliases: &[],
        extensions: &["php", "phtml", "php3", "php4", "php5", "phps"],
        file_names: &[],
        language: || tree_sitter_php::LANGUAGE_PHP.into(),
        highlights: &[tree_sitter_php::HIGHLIGHTS_QUERY],
        injections: tree_sitter_php::INJECTIONS_QUERY,
        locals: "",
    },
    LangDef {
        name: "c_sharp",
        aliases: &["csharp", "c#", "cs"],
        extensions: &["cs", "csx"],
        file_names: &[],
        language: || tree_sitter_c_sharp::LANGUAGE.into(),
        highlights: &[tree_sitter_c_sharp::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "regex",
        aliases: &["regexp"],
        extensions: &[],
        file_names: &[],
        language: || tree_sitter_regex::LANGUAGE.into(),
        highlights: &[tree_sitter_regex::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "make",
        aliases: &["makefile", "mk"],
        extensions: &["mk", "mak", "make"],
        file_names: &["Makefile", "makefile", "GNUmakefile"],
        language: || tree_sitter_make::LANGUAGE.into(),
        highlights: &[tree_sitter_make::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "elixir",
        aliases: &["ex", "exs"],
        extensions: &["ex", "exs"],
        file_names: &["mix.lock"],
        language: || tree_sitter_elixir::LANGUAGE.into(),
        highlights: &[tree_sitter_elixir::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "zig",
        aliases: &[],
        extensions: &["zig", "zon"],
        file_names: &[],
        language: || tree_sitter_zig::LANGUAGE.into(),
        highlights: &[tree_sitter_zig::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "nix",
        aliases: &[],
        extensions: &["nix"],
        file_names: &[],
        language: || tree_sitter_nix::LANGUAGE.into(),
        highlights: &[tree_sitter_nix::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "diff",
        aliases: &["patch", "udiff"],
        extensions: &["diff", "patch", "rej"],
        file_names: &[],
        language: || tree_sitter_diff::LANGUAGE.into(),
        highlights: &[tree_sitter_diff::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "xml",
        aliases: &["plist", "xsd", "xsl", "rss", "atom"],
        extensions: &[
            "xml",
            "plist",
            "xsd",
            "xsl",
            "xslt",
            "rss",
            "atom",
            "csproj",
            "fsproj",
            "vcxproj",
            "xaml",
            "storyboard",
            "xib",
            "wsdl",
            "kml",
            "gpx",
            "opml",
        ],
        file_names: &[],
        language: || tree_sitter_xml::LANGUAGE_XML.into(),
        highlights: &[tree_sitter_xml::XML_HIGHLIGHT_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "dtd",
        aliases: &[],
        extensions: &["dtd"],
        file_names: &[],
        language: || tree_sitter_xml::LANGUAGE_DTD.into(),
        highlights: &[tree_sitter_xml::DTD_HIGHLIGHT_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "r",
        aliases: &["rscript"],
        extensions: &["r", "rprofile"],
        file_names: &[".Rprofile"],
        language: || tree_sitter_r::LANGUAGE.into(),
        highlights: &[tree_sitter_r::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "cmake",
        aliases: &[],
        extensions: &["cmake"],
        file_names: &["CMakeLists.txt"],
        language: || tree_sitter_cmake::LANGUAGE.into(),
        highlights: &[tree_sitter_cmake::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "proto",
        aliases: &["protobuf"],
        extensions: &["proto"],
        file_names: &[],
        language: || tree_sitter_proto::LANGUAGE.into(),
        highlights: &[tree_sitter_proto::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "ini",
        aliases: &["dosini", "cfg", "editorconfig", "gitconfig"],
        extensions: &["ini", "cfg", "conf", "desktop", "service", "properties"],
        file_names: &[".gitconfig", ".editorconfig", ".npmrc", ".gitmodules", "config"],
        language: || tree_sitter_ini::LANGUAGE.into(),
        highlights: &[tree_sitter_ini::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "sql",
        aliases: &["psql", "mysql", "sqlite", "plsql"],
        extensions: &["sql", "psql", "ddl", "dml"],
        file_names: &[],
        language: || tree_sitter_sequel::LANGUAGE.into(),
        highlights: &[tree_sitter_sequel::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "erlang",
        aliases: &["erl"],
        extensions: &["erl", "hrl", "escript", "app.src"],
        file_names: &["rebar.config"],
        language: || tree_sitter_erlang::LANGUAGE.into(),
        highlights: &[tree_sitter_erlang::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "ocaml",
        aliases: &["ml"],
        extensions: &["ml"],
        file_names: &[],
        language: || tree_sitter_ocaml::LANGUAGE_OCAML.into(),
        highlights: &[tree_sitter_ocaml::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "ocaml_interface",
        aliases: &["mli"],
        extensions: &["mli"],
        file_names: &[],
        language: || tree_sitter_ocaml::LANGUAGE_OCAML_INTERFACE.into(),
        highlights: &[tree_sitter_ocaml::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "scala",
        aliases: &["sbt", "sc"],
        extensions: &["scala", "sc", "sbt"],
        file_names: &[],
        language: || tree_sitter_scala::LANGUAGE.into(),
        highlights: &[tree_sitter_scala::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "objc",
        aliases: &["objective-c", "objectivec", "obj-c"],
        extensions: &["m"],
        file_names: &[],
        language: || tree_sitter_objc::LANGUAGE.into(),
        highlights: &[tree_sitter_objc::HIGHLIGHTS_QUERY, tree_sitter_c::HIGHLIGHT_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "dart",
        aliases: &[],
        extensions: &["dart"],
        file_names: &[],
        language: || tree_sitter_dart::LANGUAGE.into(),
        highlights: &[tree_sitter_dart::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "gleam",
        aliases: &[],
        extensions: &["gleam"],
        file_names: &[],
        language: || tree_sitter_gleam::LANGUAGE.into(),
        highlights: &[tree_sitter_gleam::HIGHLIGHT_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "elm",
        aliases: &[],
        extensions: &["elm"],
        file_names: &[],
        language: || tree_sitter_elm::LANGUAGE.into(),
        highlights: &[tree_sitter_elm::HIGHLIGHTS_QUERY],
        injections: "",
        locals: "",
    },
    LangDef {
        name: "glsl",
        aliases: &["vert", "frag"],
        extensions: &["glsl", "vert", "frag", "geom", "comp", "tesc", "tese", "vs", "fs"],
        file_names: &[],
        language: || tree_sitter_glsl::LANGUAGE_GLSL.into(),
        highlights: &[tree_sitter_glsl::HIGHLIGHTS_QUERY, tree_sitter_c::HIGHLIGHT_QUERY],
        injections: "",
        locals: "",
    },
];

/// Find a grammar by canonical name or alias (ASCII case-insensitive).
pub(crate) fn lookup(name: &str) -> Option<(usize, &'static LangDef)> {
    let name = name.trim();
    LANGS.iter().enumerate().find(|(_, l)| {
        l.name.eq_ignore_ascii_case(name) || l.aliases.iter().any(|a| a.eq_ignore_ascii_case(name))
    })
}

/// Detect the grammar for a path from its file name / extension.
pub(crate) fn detect_by_path(path: &str) -> Option<&'static LangDef> {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    if let Some(l) = LANGS.iter().find(|l| l.file_names.contains(&file)) {
        return Some(l);
    }
    let lower = file.to_ascii_lowercase();
    // Longest-suffix match so `app.src` wins over `src`.
    let mut best: Option<(&'static LangDef, usize)> = None;
    for l in LANGS {
        for ext in l.extensions {
            let n = ext.len();
            if lower.len() > n + 1
                && lower.ends_with(ext)
                && lower.as_bytes()[lower.len() - n - 1] == b'.'
                && best.is_none_or(|(_, m)| n > m)
            {
                best = Some((l, n));
            }
        }
    }
    best.map(|(l, _)| l)
}

/// Detect the grammar from a `#!` interpreter line.
pub(crate) fn detect_by_shebang(head: &[u8]) -> Option<&'static LangDef> {
    let line = head.strip_prefix(b"#!")?;
    let end = line.iter().position(|&b| b == b'\n').unwrap_or(line.len());
    let line = std::str::from_utf8(&line[..end]).ok()?;
    let mut words = line.split_whitespace();
    let mut prog = words.next()?.rsplit('/').next()?;
    if prog == "env" {
        prog = words.find(|w| !w.starts_with('-'))?;
    }
    let prog = prog.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    let name = match prog {
        "sh" | "bash" | "zsh" | "ksh" | "dash" | "ash" => "bash",
        "python" => "python",
        "node" | "nodejs" | "deno" | "bun" => "javascript",
        "ruby" => "ruby",
        "lua" | "luajit" => "lua",
        "php" => "php",
        "Rscript" => "r",
        "escript" => "erlang",
        "elixir" => "elixir",
        "make" => "make",
        _ => return None,
    };
    lookup(name).map(|(_, l)| l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for l in LANGS {
            assert!(seen.insert(l.name), "duplicate {}", l.name);
            for a in l.aliases {
                assert!(seen.insert(a), "duplicate alias {a}");
            }
        }
    }

    #[test]
    fn path_detection() {
        assert_eq!(detect_by_path("/x/main.rs").map(|l| l.name), Some("rust"));
        assert_eq!(detect_by_path("a/B.TSX").map(|l| l.name), Some("tsx"));
        assert_eq!(detect_by_path("Makefile").map(|l| l.name), Some("make"));
        assert_eq!(detect_by_path("/h/.zshrc").map(|l| l.name), Some("bash"));
        assert_eq!(detect_by_path("x/foo.app.src").map(|l| l.name), Some("erlang"));
        assert_eq!(detect_by_path("Cargo.lock").map(|l| l.name), Some("toml"));
        assert!(detect_by_path("rs").is_none());
        assert!(detect_by_path("notes.txt").is_none());
    }

    #[test]
    fn shebang_detection() {
        assert_eq!(
            detect_by_shebang(b"#!/usr/bin/env python3\n").map(|l| l.name),
            Some("python")
        );
        assert_eq!(
            detect_by_shebang(b"#!/bin/zsh -f\necho").map(|l| l.name),
            Some("bash")
        );
        assert_eq!(
            detect_by_shebang(b"#!/usr/bin/env -S node --x").map(|l| l.name),
            Some("javascript")
        );
        assert!(detect_by_shebang(b"#!/usr/bin/perl").is_none());
        assert!(detect_by_shebang(b"echo").is_none());
    }

    #[test]
    fn lookup_aliases() {
        assert_eq!(lookup("RS").map(|(_, l)| l.name), Some("rust"));
        assert_eq!(lookup("c++").map(|(_, l)| l.name), Some("cpp"));
        assert!(lookup("brainfuck").is_none());
    }
}
