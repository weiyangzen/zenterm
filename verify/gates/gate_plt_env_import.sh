#!/usr/bin/env bash
# PLT-010 oracle (headless): bash paste import for env layers (blueprints/V131_ENV_PASTE_SPEC.md §2.1).
# The importer never runs anything; this gate uses a real bash only as the oracle, on fixed
# fixtures, with a fixed inherited HOME / PATH (env -i), and compares what bash exports with what
# the importer + `resolve` produce.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
CR="zenterm-config"
zt_crate_checks $CR
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py $CR
F=platform/crates/zenterm-config/src/env/import.rs
[ -f $F ] || zt_fail "missing $F"
grep -qE "std::process|Command::new" $F && zt_fail "the importer must never start a process"
grep -q "pub use import::" platform/crates/zenterm-config/src/env/mod.rs || zt_fail "import API not exported"
zt_ok "importer present, exported, starts no process"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-config = { path = "@ROOT@/platform/crates/zenterm-config" }
EOF
cat > "$T/t.rs" <<'EOF'
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::process::Command;
use zenterm_config::env::{self, EnvLayer, EnvOp, LayerKind, Severity, parse_bash};

const G: LayerKind = LayerKind::Global;
const INHERITED: [(&str, &str); 3] = [("HOME", "/h"), ("PATH", "/usr/bin:/bin"), ("MANPATH", "/usr/share/man")];

/// What bash exports after `set -a; source fixture` with a fixed inherited environment.
fn bash_env(src: &str) -> HashMap<String, String> {
    let dir = tempfile_dir();
    let f = dir.join("fixture.sh");
    std::fs::write(&f, src).unwrap();
    let mut cmd = Command::new("/bin/bash");
    cmd.env_clear();
    for (k, v) in INHERITED { cmd.env(k, v); }
    let out = cmd.args(["--noprofile", "--norc", "-c", "set -a; . \"$1\"; env -0", "_"]).arg(&f).output().unwrap();
    assert!(out.status.success(), "bash failed: {}", String::from_utf8_lossy(&out.stderr));
    let _ = std::fs::remove_dir_all(&dir);
    out.stdout.split(|b| *b == 0).filter(|l| !l.is_empty()).filter_map(|l| {
        let s = String::from_utf8_lossy(l).into_owned();
        let (k, v) = s.split_once('=')?;
        Some((k.to_owned(), v.to_owned()))
    }).collect()
}

fn tempfile_dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("zt-import-{}-{:?}", std::process::id(), std::thread::current().id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// What the importer + resolver give for every name the paste touches.
fn zenterm_env(src: &str) -> (HashMap<String, Option<String>>, env::Import) {
    let imp = parse_bash(src);
    let layer = imp.for_layer(G, G);
    let secrets: HashMap<String, String> = imp.vars.iter().filter(|v| v.secret)
        .map(|v| (v.name.clone(), match &v.op { EnvOp::Set(s) => s.clone(), _ => unreachable!() })).collect();
    let inherited: HashMap<&str, &str> = INHERITED.into_iter().collect();
    let r = env::resolve(&|k| inherited.get(k).map(|v| v.to_string()), &[(G, &layer)],
        &|_, n| secrets.get(n).cloned(), Path::new("/h"));
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    (r.vars.into_iter().map(|v| (v.name, v.value)).collect(), imp)
}

fn agree_with_bash(src: &str) {
    let want = bash_env(src);
    let (got, imp) = zenterm_env(src);
    assert!(!got.is_empty());
    for (name, value) in &got {
        assert_eq!(value.as_ref(), want.get(name), "{name} differs from bash for:\n{src}\nimport: {imp:?}");
    }
}

const ZSHRC: &str = r#"# from a .zshrc
export PATH="$HOME/.cargo/bin:$PATH"
export PATH=~/bin:$PATH
export MANPATH=$MANPATH:~/man:/opt/man
export EDITOR=nvim GOPATH=~/go
export GOBIN="$GOPATH/bin"
export RUST_LOG='info,zenterm=debug'
export OPENAI_API_KEY=sk-test-123
export GREETING=$'hello\tworld'
export QUOTED="a \"b\" \$c \\d `printf x`"
export LONGLINE=one\
two
export LANG=en_US.UTF-8; export LC_ALL=$LANG
unset MANPAGER
export XS=a; export XS=$XS:b; export XS=c:$XS
export EMPTY=
export SPACED="  padded  "
"#;

const DOTENV: &str = "DATABASE_URL=postgres://u:p@localhost:5432/db\nREDIS_URL='redis://localhost:6379'\nGH_TOKEN=ghp_abc\nDEBUG=1\nPORT=8080\n";

#[test]
fn zshrc_fixture_matches_bash() {
    // The backticks inside double quotes are a command substitution: drop that one line for bash.
    let src = ZSHRC.replace("export QUOTED=\"a \\\"b\\\" \\$c \\\\d `printf x`\"\n", "export QUOTED=\"a \\\"b\\\" \\$c \\\\d\"\n");
    agree_with_bash(&src);
    let (_, imp) = zenterm_env(&src);
    let l = imp.for_layer(G, G);
    assert_eq!(l.0["PATH"], EnvOp::Prepend(vec!["~/bin".into(), "${HOME}/.cargo/bin".into()]));
    assert_eq!(l.0["MANPATH"], EnvOp::Append(vec!["~/man".into(), "/opt/man".into()]));
    assert_eq!(l.0["OPENAI_API_KEY"], EnvOp::Secret);
    assert_eq!(l.0["MANPAGER"], EnvOp::Unset);
    assert_eq!(imp.errors(), 0, "{:?}", imp.diagnostics);
    // With the command substitution kept, only that statement is an Error.
    let imp = parse_bash(ZSHRC);
    let errs: Vec<_> = imp.diagnostics.iter().filter(|d| d.severity == Severity::Error).map(|d| (d.line, d.code)).collect();
    assert_eq!(errs, vec![(10, "cmd-subst")]);
    assert!(!imp.vars.iter().any(|v| v.name == "QUOTED"));
}

#[test]
fn dotenv_fixture_matches_bash() {
    agree_with_bash(DOTENV);
    let imp = parse_bash(DOTENV);
    assert_eq!(imp.vars.iter().filter(|v| v.secret).map(|v| v.name.as_str()).collect::<Vec<_>>(), ["GH_TOKEN"]);
    assert!(!format!("{imp:?}").contains("ghp_abc"), "Debug never shows secret values");
}

#[test]
fn readme_snippet_skips_commands_and_blocks() {
    let src = "$ export FOO=1\n```bash\nexport API_URL=https://api.example.com\nalias k=kubectl\nif [ -f ~/.local ]; then\n  export INSIDE=1\nfi\nsource ~/.cargo/env\neval \"$(direnv hook zsh)\"\nexport AFTER=ok\n```\n";
    let imp = parse_bash(src);
    let names: Vec<_> = imp.vars.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["FOO", "API_URL", "AFTER"], "fences ignored, the `$ ` prompt stripped");
    assert_eq!(imp.errors(), 0, "non-env lines are warnings: {:?}", imp.diagnostics);
    assert!(imp.diagnostics.iter().filter(|d| d.code == "not-env").count() >= 5);
}

#[test]
fn every_lint_code_with_its_line() {
    let src = "A=$(whoami)\nB=$((1+1))\nC=${X:-d}\nD=$@\nE='open";
    let got: Vec<_> = parse_bash(src).diagnostics.iter().map(|d| (d.line, d.code, d.severity)).collect();
    assert_eq!(got, vec![
        (1, "cmd-subst", Severity::Error), (2, "arith", Severity::Error), (3, "param-op", Severity::Error),
        (4, "special-param", Severity::Error), (5, "unterminated", Severity::Error),
    ]);
    let got: Vec<_> = parse_bash("export TERM=x\nexport 1A=2\nF=1 | cat\nG=$'\\x41'\nexport H\nI=$I\nJ=1\nJ=2\nK=:/a:$K\nL=1\nM=$L:$PATHX\n")
        .diagnostics.iter().map(|d| (d.line, d.code)).collect();
    assert_eq!(got, vec![(1, "protected"), (2, "bad-name"), (3, "operator"), (4, "ansi-escape"), (5, "export-only"),
        (6, "no-op"), (8, "overrides"), (9, "empty-path-item")]);
    let mut many = String::new();
    for i in 0..=256 { many.push_str(&format!("V{i}=1\n")); }
    let imp = parse_bash(&many);
    assert_eq!(imp.vars.len(), 256);
    assert_eq!(imp.diagnostics.iter().map(|d| (d.line, d.code)).collect::<Vec<_>>(), vec![(257, "too-many")]);
}

#[test]
fn markers_route_to_layers_and_same_layer_refs_are_substituted() {
    let src = "export A=global\n# @tab\nexport B=tab\nexport C=$B/x\n# @page\nexport D=page\nexport E=$A\n";
    let imp = parse_bash(src);
    assert_eq!(imp.for_layer(LayerKind::Global, LayerKind::Page).0.keys().collect::<Vec<_>>(), Vec::<&String>::new());
    let tab = imp.for_layer(LayerKind::Tab, LayerKind::Global);
    assert_eq!(tab.0["C"], EnvOp::Set("tab/x".into()), "same-layer reference substituted");
    let page = imp.for_layer(LayerKind::Page, LayerKind::Global);
    assert_eq!(page.0["E"], EnvOp::Set("${A}".into()), "a reference to another layer resolves at spawn");
    assert_eq!(imp.for_layer(LayerKind::Global, LayerKind::Global).0["A"], EnvOp::Set("global".into()));
}

/// Fixed-seed LCG.
struct Lcg(u64);
impl Lcg { fn next(&mut self, n: u64) -> u64 { self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (self.0 >> 33) % n } }

fn text(r: &mut Lcg, item: bool) -> String {
    const ATOMS: [&str; 14] = ["a", "Z", " ", "\"", "\\", "`", "'", "/", "é", "$$", "${HOME}", "${USER}", ".", "-"];
    let mut s = String::new();
    if item && r.next(4) == 0 { s.push_str(["~", "~/"][r.next(2) as usize]); }
    for _ in 0..r.next(6) + usize::from(item) as u64 {
        s.push_str(ATOMS[r.next(ATOMS.len() as u64) as usize]);
        if !item && r.next(9) == 0 { s.push_str([":", "\n"][r.next(2) as usize]); }
    }
    s
}

#[test]
fn to_bash_round_trips_on_random_layers() {
    let mut r = Lcg(0x5eed_1310);
    for case in 0..400 {
        let mut m = BTreeMap::new();
        for i in 0..r.next(8) + 1 {
            let op = match r.next(4) {
                0 => EnvOp::Set(text(&mut r, false)),
                1 => EnvOp::Unset,
                2 => EnvOp::Prepend((0..r.next(3) + 1).map(|_| text(&mut r, true)).collect()),
                _ => EnvOp::Append((0..r.next(3) + 1).map(|_| text(&mut r, true)).collect()),
            };
            m.insert(format!("V{i}"), op);
        }
        let l = EnvLayer(m);
        l.validate().unwrap();
        let bash = l.to_bash();
        let back = parse_bash(&bash);
        assert_eq!(back.errors(), 0, "case {case}: {:?}\n{bash}", back.diagnostics);
        assert_eq!(back.for_layer(G, G), l, "case {case}:\n{bash}");
    }
    // Secrets become comments: nothing to import, value never written.
    let s = EnvLayer(BTreeMap::from([("TOKEN".to_owned(), EnvOp::Secret)]));
    assert!(s.to_bash().starts_with("# TOKEN is a secret"));
    assert!(parse_bash(&s.to_bash()).vars.is_empty());
}
EOF
sed -i '' 's/^zenterm-config = .*/&\ntempfile = "3"/' "$T/deps.toml"
zt_blackbox plt_env_import "$T/deps.toml" "$T/t.rs"
zt_step "non-regression gate_plt_env" bash verify/gates/gate_plt_env.sh
zt_validate_stack
echo "PASS gate_plt_env_import"
