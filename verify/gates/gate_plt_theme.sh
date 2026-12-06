#!/usr/bin/env bash
# PLT-011 oracle (headless): the theme preference in the platform (blueprints/V131_ENV_PASTE_SPEC.md §2.3):
# write_theme / read_theme_pin over settings.toml and HostRequest::SetTheme.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
CR="zenterm-config zenterm-view-api"
zt_crate_checks $CR
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py $CR
grep -q "SetTheme(Option<crate::ThemeMode>)" platform/crates/zenterm-view-api/src/host.rs || zt_fail "HostRequest::SetTheme missing"
grep -q "SETTINGS_WRITE" platform/crates/zenterm-config/src/theme.rs && grep -q "SETTINGS_WRITE" platform/crates/zenterm-config/src/env/write.rs \
  || zt_fail "theme and env writers must share the settings.toml write lock"
zt_ok "SetTheme request and shared settings.toml write lock present"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-config = { path = "@ROOT@/platform/crates/zenterm-config" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api", features = ["gpui"] }
tempfile = "3"
EOF
cat > "$T/t.rs" <<'EOF'
use std::os::unix::fs::PermissionsExt;
use zenterm_config::env::{EnvLayer, EnvOp, read_global, write_global};
use zenterm_config::{Config, ThemeMode, read_theme_pin, write_theme};
use zenterm_view_api::host::HostRequest;

#[test]
fn pin_round_trips_through_the_settings_loader() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("cfg");
    assert_eq!(read_theme_pin(&dir), None, "missing directory: follow the OS");
    write_theme(&dir, Some(ThemeMode::Dark)).unwrap();
    let f = dir.join("settings.toml");
    assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(read_theme_pin(&dir), Some(ThemeMode::Dark));
    assert_eq!(Config::load(&dir).unwrap().settings.theme, ThemeMode::Dark, "the v1.0 loader reads the pin");
    write_theme(&dir, Some(ThemeMode::Light)).unwrap();
    assert_eq!(Config::load(&dir).unwrap().settings.theme, ThemeMode::Light);
    write_theme(&dir, None).unwrap();
    assert_eq!(read_theme_pin(&dir), None);
    assert!(!std::fs::read_to_string(&f).unwrap().contains("theme"));
}

#[test]
fn theme_and_env_writes_keep_each_other_and_comments() {
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("settings.toml");
    std::fs::write(&f, "# keep me\nfont_size = 14.0\n").unwrap();
    let mut l = EnvLayer::default();
    l.0.insert("A".into(), EnvOp::Set("1".into()));
    write_global(d.path(), &l).unwrap();
    write_theme(d.path(), Some(ThemeMode::Dark)).unwrap();
    write_global(d.path(), &l).unwrap();
    let t = std::fs::read_to_string(&f).unwrap();
    assert!(t.contains("# keep me") && t.contains("font_size = 14.0"), "{t}");
    assert_eq!(read_theme_pin(d.path()), Some(ThemeMode::Dark));
    assert_eq!(read_global(d.path()).unwrap(), l);
    let c = Config::load(d.path()).unwrap();
    assert_eq!((c.settings.theme, c.settings.font_size), (ThemeMode::Dark, 14.0));
    // Concurrent writers in one process never lose each other's key.
    std::thread::scope(|s| {
        for i in 0..8 {
            let dir = d.path();
            let l = l.clone();
            s.spawn(move || for _ in 0..20 {
                if i % 2 == 0 { write_theme(dir, Some(ThemeMode::Light)).unwrap() } else { write_global(dir, &l).unwrap() }
            });
        }
    });
    assert_eq!(read_theme_pin(d.path()), Some(ThemeMode::Light));
    assert_eq!(read_global(d.path()).unwrap(), l);
}

#[test]
fn broken_or_odd_files_never_pin() {
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("settings.toml");
    std::fs::write(&f, "theme = \"blue\"\n").unwrap();
    assert_eq!(read_theme_pin(d.path()), None);
    std::fs::write(&f, "theme = [").unwrap();
    assert_eq!(read_theme_pin(d.path()), None);
    assert!(write_theme(d.path(), Some(ThemeMode::Dark)).is_err(), "a broken file is not overwritten");
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "theme = [");
}

#[test]
fn hosts_receive_set_theme() {
    let reqs = [HostRequest::SetTheme(None), HostRequest::SetTheme(Some(ThemeMode::Dark))];
    assert!(matches!(reqs[1], HostRequest::SetTheme(Some(ThemeMode::Dark))));
}
EOF
zt_blackbox plt_theme "$T/deps.toml" "$T/t.rs"
zt_step "non-regression gate_plt_env" bash verify/gates/gate_plt_env.sh
zt_validate_stack
echo "PASS gate_plt_theme"
