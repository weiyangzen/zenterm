//! CHR-010: the Settings → Environment **Paste bash** box (`blueprints/V131_ENV_PASTE_SPEC.md`
//! §2.2), driven headlessly through the real window shell and `SettingsView` on the GPUI test
//! platform: clicks and keys go through the platform event path, the clipboard is the test
//! platform's.
use crate::settings_env::{Page, Wiring, daemon, env_of, open_page, recording_page, row};
use gpui::ClipboardItem;
use serde_json::json;
use std::sync::Arc;
use zenterm_settings_view::PasteState;
use zenterm_settings_view::model::{RpcEnvBackend, ScopeKind};
use zenterm_window_shell::SplitRight;

const ZSHRC: &str = "# from .zshrc
export EDITOR=nvim
export GREETING='hello world'
export NOW=$(date)
alias ll='ls -l'
# @page
export RUST_LOG=debug
";

impl Page {
    fn paste(&mut self) -> PasteState {
        self.state().paste
    }

    /// Click into the box, put `text` on the clipboard and `⌘V` it.
    fn paste_text(&mut self, text: &str) {
        self.click("settings-paste-box");
        assert!(self.paste().focused, "a click focuses the paste box");
        self.cx
            .update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned())));
        self.key("cmd-v");
        self.cx.run_until_parked();
    }
}

fn diag(p: &PasteState, code: &str) -> Vec<(usize, &'static str)> {
    p.diagnostics
        .iter()
        .filter(|d| d.2 == code)
        .map(|d| (d.0, d.1))
        .collect()
}

fn names(p: &PasteState) -> Vec<(String, &'static str, &'static str)> {
    p.preview.iter().map(|r| (r.0.clone(), r.1, r.4)).collect()
}

#[test]
fn paste_lints_previews_and_imports_into_every_layer() {
    let (b, mut p, _cfg) = recording_page();
    p.scope(ScopeKind::Global);
    p.paste_text(ZSHRC);

    // Live lint and preview.
    let s = p.paste();
    assert_eq!(s.text, ZSHRC.replace("\r\n", "\n"));
    assert_eq!(diag(&s, "cmd-subst"), vec![(4, "error")], "{:?}", s.diagnostics);
    assert_eq!(diag(&s, "not-env"), vec![(5, "warning")], "{:?}", s.diagnostics);
    assert_eq!(
        names(&s),
        vec![
            ("EDITOR".to_owned(), "GLOBAL", "new"),
            ("GREETING".to_owned(), "GLOBAL", "new"),
            ("RUST_LOG".to_owned(), "PAGE", "new"),
        ],
        "lines before a marker go to the selected scope, # @page to the PAGE"
    );
    assert_eq!(s.importable, 3);
    assert!(
        b.sets.lock().unwrap().is_empty(),
        "nothing is saved before Import"
    );

    // ⌘↩ imports: one env.set per touched layer.
    p.key("cmd-enter");
    let s = p.paste();
    assert_eq!(
        b.sets_for("global"),
        vec![json!({"EDITOR": "nvim", "GREETING": "hello world"})]
    );
    assert_eq!(b.sets_for("tab:"), vec![json!({"RUST_LOG": "debug"})]);
    assert!(b.sets_for("ws:").is_empty(), "the TAB was not touched");
    assert_eq!(s.status.as_deref(), Some("Imported 3 → GLOBAL 2 · PAGE 1"));
    assert_eq!(s.text, "export NOW=$(date)", "only the line with an error stays");
    assert_eq!(diag(&s, "cmd-subst"), vec![(1, "error")]);
    assert_eq!(s.importable, 0);
    assert_eq!(
        p.rows(),
        vec![row("EDITOR", "nvim"), row("GREETING", "hello world")]
    );
    p.scope(ScopeKind::Page);
    assert_eq!(p.rows(), vec![row("RUST_LOG", "debug")]);
    assert!(p.settings_block().is_some(), "the overlay stays open");
}

#[test]
fn import_merges_and_marks_new_changed_same() {
    let (b, mut p, _cfg) = recording_page();
    p.scope(ScopeKind::Global);
    p.add("KEEP", "me");
    p.add("EDITOR", "vim");
    let before = b.sets_for("global").len();

    p.paste_text("export EDITOR=nvim\nexport KEEP=me\nexport NEW=1\n");
    let s = p.paste();
    assert_eq!(
        names(&s),
        vec![
            ("EDITOR".to_owned(), "GLOBAL", "changed"),
            ("KEEP".to_owned(), "GLOBAL", "same"),
            ("NEW".to_owned(), "GLOBAL", "new"),
        ]
    );
    assert_eq!(s.importable, 2);

    // The button imports too; rows not in the paste stay.
    p.click("settings-paste-import");
    let sets = b.sets_for("global");
    assert_eq!(sets.len(), before + 1, "one save for the whole import");
    assert_eq!(
        b.layer("global"),
        Some(json!({"KEEP": "me", "EDITOR": "nvim", "NEW": "1"}))
    );
    assert_eq!(p.paste().text, "");

    // Importing the same again changes nothing.
    p.paste_text("export EDITOR=nvim\n");
    assert_eq!(names(&p.paste()), vec![("EDITOR".to_owned(), "GLOBAL", "same")]);
    p.key("cmd-enter");
    assert_eq!(
        b.sets_for("global").len(),
        before + 1,
        "no write for an identical paste"
    );
}

#[test]
fn typing_editing_keys_escape_and_clear() {
    let (b, mut p, _cfg) = recording_page();
    p.scope(ScopeKind::Global);
    p.click("settings-paste-box");
    p.typing("export A=1");
    p.key("enter");
    p.typing("export B=22");
    p.key("backspace");
    p.key("up end");
    p.typing("0");
    let s = p.paste();
    assert_eq!(s.text, "export A=10\nexport B=2");
    assert_eq!(names(&s).len(), 2);
    p.key("down cmd-backspace");
    assert_eq!(p.paste().text, "export A=10\n");

    // Esc leaves the box (the overlay stays); keys no longer type into it.
    p.key("escape");
    let s = p.paste();
    assert!(!s.focused);
    assert!(
        p.settings_block().is_some(),
        "Esc in the box does not close Settings"
    );
    p.typing("zzz");
    assert_eq!(p.paste().text, "export A=10\n");

    // A row edit takes the keyboard from the box.
    p.click("settings-paste-box");
    p.click("settings-add-variable");
    assert!(!p.paste().focused);
    p.typing("ROW");
    p.key("enter");
    assert_eq!(p.paste().text, "export A=10\n");
    assert_eq!(b.layer("global"), Some(json!({"ROW": ""})));

    p.click("settings-paste-clear");
    assert_eq!(p.paste().text, "");
    assert_eq!(p.paste().importable, 0);
}

#[test]
fn markers_for_missing_layers_and_secrets() {
    let (b, mut p, _cfg) = recording_page();
    p.scope(ScopeKind::Tab);
    p.paste_text("export OPENAI_API_KEY=sk-test-123\n# @global\nexport PAGER=less\n");
    let s = p.paste();
    assert_eq!(
        names(&s),
        vec![
            ("OPENAI_API_KEY".to_owned(), "TAB", "new"),
            ("PAGER".to_owned(), "GLOBAL", "new"),
        ]
    );
    let secret = &s.preview[0];
    assert_eq!(secret.3, "••••", "secret values are masked in the preview");
    assert!(
        !format!("{:?}", s.preview).contains("sk-test-123"),
        "the secret never appears in the preview"
    );
    p.key("cmd-enter");
    let tab = b.layer("ws:").expect("TAB saved");
    assert_eq!(tab["OPENAI_API_KEY"]["secret"], json!(true), "{tab}");
    assert_eq!(b.layer("global"), Some(json!({"PAGER": "less"})));
}

#[test]
fn copy_as_bash_round_trips() {
    let (b, mut p, _cfg) = recording_page();
    p.scope(ScopeKind::Global);
    p.paste_text("export A='x y'\nexport PATH=\"$HOME/bin:$PATH\"\nunset LESS\n");
    p.key("cmd-enter");
    let first = b.layer("global").expect("saved");
    p.click("settings-copy-bash");
    let bash =
        p.cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()))
            .expect("Copy as bash wrote the clipboard");
    assert!(bash.contains("export A="), "{bash}");
    assert_eq!(p.paste().status.as_deref(), Some("Copied GLOBAL as bash"));

    // Pasting the copy into an empty PAGE layer gives the same entries.
    p.scope(ScopeKind::Page);
    p.paste_text(&bash);
    assert!(
        p.paste().diagnostics.iter().all(|d| d.1 != "error"),
        "{:?}",
        p.paste().diagnostics
    );
    p.key("cmd-enter");
    assert_eq!(b.layer("tab:"), Some(first));
}

#[test]
fn imported_layers_persist_and_reach_new_terminals() {
    let d = tempfile::tempdir().expect("tempdir");
    let server = daemon(d.path());
    let store = server.store();
    let config_dir = d.path().join("config");
    let mut p = open_page(Wiring {
        backend: Arc::new(RpcEnvBackend::new(server.socket_path().to_path_buf())),
        store: store.clone(),
        config_dir: config_dir.clone(),
        secrets: Arc::new(zenterm_secrets::MemoryStore::default()),
    });
    p.scope(ScopeKind::Global);
    p.paste_text("export ZT_G=g\n# @tab\nexport ZT_T=t\n# @page\nexport ZT_P=p\n");
    p.key("cmd-enter");
    assert_eq!(
        p.paste().status.as_deref(),
        Some("Imported 3 → GLOBAL 1 · TAB 1 · PAGE 1")
    );
    assert_eq!(
        zenterm_config::env::read_global(&config_dir)
            .expect("settings.toml")
            .to_json(),
        json!({"ZT_G": "g"})
    );
    let ws = store.list_workspaces().expect("workspaces");
    assert_eq!(ws[0].meta.get("env"), Some(&json!({"ZT_T": "t"})));
    let tabs = store.list_tabs(&ws[0].id).expect("tabs");
    assert_eq!(tabs[0].meta.get("env"), Some(&json!({"ZT_P": "p"})));

    p.click_scrim();
    p.cx.dispatch_action(SplitRight);
    p.cx.run_until_parked();
    let env = env_of(p.terms.borrow().last().expect("new terminal"));
    for (k, v) in [("ZT_G", "g"), ("ZT_T", "t"), ("ZT_P", "p")] {
        assert_eq!(env.get(k).map(String::as_str), Some(v), "{k}");
    }
    drop(p);
    server.shutdown();
}
