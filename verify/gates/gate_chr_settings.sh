#!/usr/bin/env bash
# CHR-005 oracle (headless): zenterm-settings-view + window-shell env wiring
# (blueprints/ENV_SETTINGS_SPEC.md §7-§8 "Testable surface"). Opens no windows: the golden
# example is only compiled here; it is rendered and approved in the operator session (MST-007).
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
C=targets/chrome/crates/zenterm-settings-view
[ -f "$C/Cargo.toml" ] && [ -f "$C/build.rs" ] && [ -f "$C/examples/golden.rs" ] || zt_fail "missing settings-view crate, build.rs or golden example"
CR="zenterm-settings-view zenterm-window-shell zenterm-two-layer-tabbar"
zt_crate_checks $CR
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py $CR
zt_step "golden example compiles (not run)" cargo build -q -p zenterm-settings-view --example golden
for k in NAME GITHUB LINKEDIN X WECHAT EMAIL WEBSITE; do
  grep -q "rerun-if-env-changed=ZENTERM_AUTHOR_$k" "$C/build.rs" || zt_fail "build.rs must rerun on ZENTERM_AUTHOR_$k"
done
# invalid author values fail the build and name the variable
LOG="$(mktemp)"
for bad in "ZENTERM_AUTHOR_GITHUB=http://github.com/x" "ZENTERM_AUTHOR_LINKEDIN=https://evil.example/in/x" "ZENTERM_AUTHOR_WECHAT=1bad" "ZENTERM_AUTHOR_X=https://x.com.evil.tld/a"; do
  if env "$bad" CARGO_TARGET_DIR="$ZT_ROOT/target/authorcheck" cargo check -q -p zenterm-settings-view >"$LOG" 2>&1; then zt_fail "build accepted invalid $bad"; fi
  grep -q "${bad%%=*}" "$LOG" || { tail -20 "$LOG"; zt_fail "build error must name ${bad%%=*}"; }
done
rm -f "$LOG"; zt_ok "invalid author variables fail the build, naming the variable"
grep -rqE '"cmd-,"' targets/chrome/crates/zenterm-window-shell/src || zt_fail "Cmd+, binding missing"
grep -rqE '"ctrl-,"' targets/chrome/crates/zenterm-window-shell/src || zt_fail "Ctrl+, (Linux) binding missing"
grep -rq "Environment…" targets/chrome/crates || zt_fail "TAB/PAGE context menu entry \"Environment…\" missing"
grep -rq "indicator_tooltip" targets/chrome/crates/zenterm-window-shell/src targets/chrome/crates/zenterm-two-layer-tabbar/src || zt_fail "ENV indicator not wired to indicator_tooltip"
grep -rq "Applies to new terminals. Running shells are not changed." "$C/src" || zt_fail "footer note missing"
zt_ok "entry points, indicator and footer note present"

T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-settings-view = { path = "@ROOT@/targets/chrome/crates/zenterm-settings-view" }
zenterm-window-shell = { path = "@ROOT@/targets/chrome/crates/zenterm-window-shell" }
zenterm-config = { path = "@ROOT@/platform/crates/zenterm-config" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api" }
zenterm-store = { path = "@ROOT@/platform/crates/zenterm-store" }
zenterm-core = { path = "@ROOT@/platform/crates/zenterm-core" }
zenterm-secrets = { path = "@ROOT@/platform/crates/zenterm-secrets" }
serde_json = "1"
tempfile = "3"
anyhow = "1"
EOF
cat > "$T/t.rs" <<'EOF'
use serde_json::json;
use zenterm_config::env::{EnvLayer, LayerKind};
use zenterm_settings_view::about::{self, ContactKind};
use zenterm_settings_view::model::{EnvEditor, RowOp, indicator_tooltip};

fn layer(v: serde_json::Value) -> EnvLayer { EnvLayer::from_json(&v).unwrap() }

#[test]
fn factory_kind() {
    use zenterm_view_api::BlockViewFactory;
    struct Null;
    impl zenterm_settings_view::model::EnvBackend for Null {
        fn get(&self, _: &str) -> anyhow::Result<EnvLayer> { Ok(EnvLayer::default()) }
        fn set(&self, _: &str, _: serde_json::Value) -> anyhow::Result<()> { Ok(()) }
    }
    let f = zenterm_settings_view::SettingsFactory::new(std::sync::Arc::new(Null));
    assert_eq!(f.kind(), "settings");
}

#[test]
fn editor_round_trip() {
    let l = layer(json!({"A": "1", "B": {"unset": true}, "P": {"prepend": ["/a", "/b"]}, "Q": {"append": ["/c"]}, "K": {"secret": true}}));
    let e = EnvEditor::from_layer(&l);
    let names: Vec<_> = e.rows().iter().map(|r| r.name.clone()).collect();
    assert_eq!(names, ["A", "B", "K", "P", "Q"]);
    let p = e.rows().iter().position(|r| r.name == "P").unwrap();
    assert!(matches!(e.rows()[p].op, RowOp::Prepend));
    assert_eq!(e.rows()[p].value, "/a:/b");
    let k = e.rows().iter().position(|r| r.name == "K").unwrap();
    assert!(e.rows()[k].secret);
    assert_eq!(e.display_value(k), "••••");
    // unchanged secret goes back as a marker only
    assert_eq!(e.to_entries().unwrap(), json!({"A": "1", "B": {"unset": true}, "K": {"secret": true}, "P": {"prepend": ["/a", "/b"]}, "Q": {"append": ["/c"]}}));
}

#[test]
fn editor_edits_and_validation() {
    let mut e = EnvEditor::from_layer(&EnvLayer::default());
    let i = e.add_row(); e.set_name(i, "API_KEY"); e.set_value(i, "sk-new"); e.set_secret(i, true);
    let j = e.add_row(); e.set_name(j, "PATH"); e.set_op(j, RowOp::Append); e.set_value(j, "/x:/y");
    assert_eq!(e.to_entries().unwrap(), json!({"API_KEY": {"secret": true, "value": "sk-new"}, "PATH": {"append": ["/x", "/y"]}}));
    assert_eq!(e.display_value(i), "••••");
    let bad1 = e.add_row(); e.set_name(bad1, "TERM"); e.set_value(bad1, "dumb");
    let bad2 = e.add_row(); e.set_name(bad2, "1X"); e.set_value(bad2, "v");
    let dup = e.add_row(); e.set_name(dup, "PATH"); e.set_value(dup, "/z");
    let errs = e.to_entries().unwrap_err();
    let rows: Vec<usize> = errs.iter().map(|(r, _)| *r).collect();
    assert!(rows.contains(&bad1) && rows.contains(&bad2) && rows.contains(&dup), "{errs:?}");
    assert!(!rows.contains(&i) && !rows.contains(&j));
    e.remove(dup); e.remove(bad2); e.remove(bad1);
    assert!(e.to_entries().is_ok());
}

#[test]
fn indicator_names_only() {
    assert_eq!(indicator_tooltip(&EnvLayer::default()), None);
    let t = indicator_tooltip(&layer(json!({"B": "secret-ish-value", "A": {"secret": true}}))).unwrap();
    assert!(t.contains('A') && t.contains('B'));
    assert!(!t.contains("secret-ish-value"));
}

#[test]
fn author_rules() {
    use about::validate_author_var as v;
    assert!(v("ZENTERM_AUTHOR_GITHUB", "https://github.com/someone").is_ok());
    assert!(v("ZENTERM_AUTHOR_GITHUB", "http://github.com/someone").is_err());
    assert!(v("ZENTERM_AUTHOR_GITHUB", "https://github.com.evil.tld/x").is_err());
    assert!(v("ZENTERM_AUTHOR_LINKEDIN", "https://www.linkedin.com/in/someone").is_ok());
    assert!(v("ZENTERM_AUTHOR_LINKEDIN", "https://linkedin.com/in/someone").is_ok());
    assert!(v("ZENTERM_AUTHOR_X", "https://x.com/someone").is_ok());
    assert!(v("ZENTERM_AUTHOR_X", "https://twitter.com/someone").is_ok());
    assert!(v("ZENTERM_AUTHOR_X", "javascript:alert(1)").is_err());
    assert!(v("ZENTERM_AUTHOR_WECHAT", "zen_dev01").is_ok());
    assert!(v("ZENTERM_AUTHOR_WECHAT", "1abcdef").is_err());
    assert!(v("ZENTERM_AUTHOR_WECHAT", "16722544").is_ok(), "QQ / phone number");
    assert!(v("ZENTERM_AUTHOR_WECHAT", "abc").is_err());
    assert!(v("ZENTERM_AUTHOR_EMAIL", "a@b.dev").is_ok());
    assert!(v("ZENTERM_AUTHOR_EMAIL", "nope").is_err());
    assert!(v("ZENTERM_AUTHOR_WEBSITE", "https://example.org/x").is_ok());
    assert!(v("ZENTERM_AUTHOR_WEBSITE", "file:///etc/passwd").is_err());
    assert!(v("ZENTERM_AUTHOR_NAME", "Zen Dev").is_ok());
    assert!(v("ZENTERM_AUTHOR_NAME", "bad\u{7}name").is_err());
    assert!(v("ZENTERM_AUTHOR_NAME", &"n".repeat(65)).is_err());
}

#[test]
fn contacts_from_compiled_values() {
    // This crate is compiled with the ZENTERM_AUTHOR_* values exported by the gate.
    let c = about::contacts();
    assert!(matches!(c[0].kind, ContactKind::Repository));
    assert_eq!(c[0].url.as_deref(), Some("https://github.com/weiyangzen/zenterm"));
    let kinds: Vec<_> = c.iter().map(|x| std::mem::discriminant(&x.kind)).collect();
    let pos = |k: ContactKind| kinds.iter().position(|d| *d == std::mem::discriminant(&k));
    assert!(pos(ContactKind::GitHub) < pos(ContactKind::WeChat), "§8 order");
    assert!(pos(ContactKind::LinkedIn).is_none(), "empty LinkedIn is hidden");
    let gh = c.iter().find(|x| matches!(x.kind, ContactKind::GitHub)).unwrap();
    assert_eq!(gh.url.as_deref(), Some("https://github.com/zt-gate-author"));
    let wc = c.iter().find(|x| matches!(x.kind, ContactKind::WeChat)).unwrap();
    assert_eq!((wc.url.clone(), wc.copy_text.as_deref()), (None, Some("zt_gate_wx")));
    assert_eq!(about::author_name(), Some("ZT Gate Author"));
}

#[test]
fn shell_resolves_block_env_fresh() {
    use zenterm_core::{AccentToken, ConnectionRef, Tab, TabKind, Workspace};
    use zenterm_secrets::{MemoryStore, SecretStore, SecretString};
    let d = tempfile::tempdir().unwrap();
    let store = zenterm_store::Store::open(&d.path().join("z.db")).unwrap();
    let cfg = d.path().join("config"); std::fs::create_dir_all(&cfg).unwrap();
    let mut w = Workspace::new("/proj", ConnectionRef::Local, AccentToken::Sage);
    w.meta.insert("env".into(), json!({"SHARED": "t", "W_SECRET": {"secret": true}}));
    store.put_workspace(&w).unwrap();
    let mut t = Tab::new(w.id.clone(), TabKind::Main, "main", "/proj");
    t.meta.insert("env".into(), json!({"P_ONLY": "p", "PATH": {"prepend": ["/page/bin"]}}));
    store.put_tab(&t).unwrap();
    let mem = MemoryStore::default();
    mem.set("dev.zenkit.zenterm.env", &format!("ws:{}/W_SECRET", w.id), &SecretString::from("ws-secret-v".to_string())).unwrap();
    let inh = |k: &str| (k == "PATH").then(|| "/usr/bin".to_string());
    std::fs::write(cfg.join("settings.toml"), "[env]\nSHARED = \"g\"\nG_ONLY = \"g\"\n").unwrap();
    let r = zenterm_window_shell::resolve_block_env(&store, &cfg, &mem, &t.id, &inh, std::path::Path::new("/home/u"));
    let get = |n: &str| r.vars.iter().find(|v| v.name == n).cloned();
    assert_eq!(get("G_ONLY").unwrap().value.as_deref(), Some("g"));
    assert_eq!(get("SHARED").unwrap().value.as_deref(), Some("t"));
    assert!(matches!(get("SHARED").unwrap().layer, LayerKind::Tab));
    assert_eq!(get("P_ONLY").unwrap().value.as_deref(), Some("p"));
    assert_eq!(get("PATH").unwrap().value.as_deref(), Some("/page/bin:/usr/bin"), "prepend sees the inherited PATH");
    assert_eq!(get("W_SECRET").unwrap().value.as_deref(), Some("ws-secret-v"));
    // GLOBAL is read fresh on every call
    std::fs::write(cfg.join("settings.toml"), "[env]\nG_ONLY = \"changed\"\n").unwrap();
    let r2 = zenterm_window_shell::resolve_block_env(&store, &cfg, &mem, &t.id, &inh, std::path::Path::new("/home/u"));
    assert_eq!(r2.vars.iter().find(|v| v.name == "G_ONLY").unwrap().value.as_deref(), Some("changed"));
}
EOF
export ZENTERM_AUTHOR_NAME="ZT Gate Author" ZENTERM_AUTHOR_GITHUB="https://github.com/zt-gate-author" ZENTERM_AUTHOR_LINKEDIN="" \
  ZENTERM_AUTHOR_X="https://x.com/zt_gate" ZENTERM_AUTHOR_WECHAT="zt_gate_wx" ZENTERM_AUTHOR_EMAIL="gate@example.org" ZENTERM_AUTHOR_WEBSITE=""
zt_blackbox chr_settings "$T/deps.toml" "$T/t.rs"
zt_validate_stack
echo "PASS gate_chr_settings"
