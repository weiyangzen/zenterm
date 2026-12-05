//! Replays the frozen LRN-006 corpus (`platform/learn_fixtures/`, schema `.b3/fixture_schema.md`)
//! against this crate: every `vt/` stream, and the `security/` surfaces `vt`, `osc16162`,
//! `paste` and `link`. Skips (passes) when the corpus is absent.

use std::path::{Path, PathBuf};

use serde_json::Value;
use zenterm_view_api::ShellState;
use zenterm_vt::{
    LinkVerdict, PromptMark, Sanitizer, SanitizerPolicy, TermSignal, Terminal, link_verdict, sanitize_paste,
};

const ZT_VERBS: &[&str] = &["view", "edit", "notify", "badge", "focus"];

fn corpus_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../platform/learn_fixtures")
}

/// All cases (one object or an array per file) under `dir`, recursively, sorted by path.
fn cases(dir: &Path) -> Vec<(PathBuf, Value)> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "json") {
                files.push(path);
            }
        }
    }
    files.sort();
    let mut out = Vec::new();
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let value: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        match value {
            Value::Array(items) => out.extend(items.into_iter().map(|v| (path.clone(), v))),
            v => out.push((path, v)),
        }
    }
    out
}

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

/// Does `signal` satisfy the fixture signal pattern `want`?
fn signal_matches(signal: &TermSignal, want: &Value) -> bool {
    if str_field(want, "kind") != Some(signal.kind()) {
        return false;
    }
    let field_ok =
        |key: &str, actual: Option<Value>| want.get(key).is_none_or(|w| Some(w) == actual.as_ref());
    match signal {
        TermSignal::Cwd { path, .. } => field_ok("path", Some(Value::from(path.as_str()))),
        TermSignal::Shell(state) => {
            let (name, code) = match state {
                ShellState::Ready => ("ready", None),
                ShellState::Running { .. } => ("running", None),
                ShellState::Exited { code } => ("exit", Some(Value::from(*code))),
                ShellState::Unknown => ("unknown", None),
            };
            field_ok("state", Some(Value::from(name))) && field_ok("code", code)
        }
        TermSignal::Prompt(mark) => {
            let exit = match mark {
                PromptMark::CommandEnd { exit } => exit.map(Value::from),
                _ => None,
            };
            field_ok("mark", Some(Value::from(mark.letter().to_string()))) && field_ok("exit", exit)
        }
        TermSignal::ClipboardWrite(text) | TermSignal::Title(text) => {
            field_ok("text", Some(Value::from(text.as_str())))
        }
        TermSignal::Blocked(kind) => field_ok("blocked", Some(Value::from(kind.name()))),
        TermSignal::ShellMeta(_) | TermSignal::Bell | TermSignal::ZtRequest(_) => true,
    }
}

fn replay_vt_case(id: &str, case: &Value) -> Result<(), String> {
    let dim = |k: &str| {
        case.get(k)
            .and_then(Value::as_u64)
            .and_then(|n| u16::try_from(n).ok())
    };
    let (rows, cols) = (dim("rows").ok_or("rows")?, dim("cols").ok_or("cols")?);
    let mut term = Terminal::new(rows, cols, 1000, SanitizerPolicy::default());
    let mut signals = Vec::new();
    if let Some(chunks) = case.get("input_chunks").and_then(Value::as_array) {
        for chunk in chunks {
            signals.extend(term.advance(chunk.as_str().ok_or("chunk")?.as_bytes()));
        }
    } else {
        signals.extend(term.advance(str_field(case, "input").ok_or("input")?.as_bytes()));
    }
    let expect = case.get("expect").ok_or("expect")?;

    if let Some(wanted) = expect.get("signals").and_then(Value::as_array) {
        let mut it = signals.iter();
        for want in wanted {
            if !it.any(|s| signal_matches(s, want)) {
                return Err(format!(
                    "{id}: missing signal {want} (in order) among {signals:?}"
                ));
            }
        }
    }
    if let Some(forbidden) = expect.get("no_signals").and_then(Value::as_array) {
        for kind in forbidden.iter().filter_map(Value::as_str) {
            if let Some(s) = signals.iter().find(|s| s.kind() == kind) {
                return Err(format!("{id}: forbidden signal {s:?}"));
            }
        }
    }
    if let Some(lines) = expect.get("lines").and_then(Value::as_object) {
        for (row, want) in lines {
            let row: usize = row.parse().map_err(|_| format!("{id}: bad row {row}"))?;
            let got = term.line_text(row);
            if Some(got.as_str()) != want.as_str() {
                return Err(format!("{id}: line {row} = {got:?}, want {want}"));
            }
        }
    }
    if let Some(cursor) = expect.get("cursor").and_then(Value::as_array) {
        let want: Vec<u64> = cursor.iter().filter_map(Value::as_u64).collect();
        let (r, c) = term.cursor();
        if want != [r as u64, c as u64] {
            return Err(format!("{id}: cursor {:?}, want {want:?}", (r, c)));
        }
    }
    Ok(())
}

fn feed(payload: &str) -> (Vec<u8>, Vec<TermSignal>) {
    let mut s = Sanitizer::new(SanitizerPolicy::default());
    let (mut out, mut sig) = (Vec::new(), Vec::new());
    s.feed(payload.as_bytes(), &mut out, &mut sig);
    (out, sig)
}

fn must_not_contain(case: &Value) -> Vec<String> {
    case.get("must_not_contain")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
        .unwrap_or_default()
}

fn contains(hay: &[u8], needle: &str) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}

/// The JSON text of an OSC 16162 `zt;` payload, up to its terminator.
fn zt_json(payload: &str) -> Option<&str> {
    let rest = &payload[payload.find("16162;zt;")? + "16162;zt;".len()..];
    let end = rest.find(['\x07', '\x1b']).unwrap_or(rest.len());
    Some(&rest[..end])
}

fn replay_security_case(id: &str, case: &Value) -> Result<bool, String> {
    let surface = str_field(case, "surface").ok_or("surface")?;
    let expect = str_field(case, "expect").ok_or("expect")?;
    let payload = str_field(case, "payload").unwrap_or_default();
    let forbidden = must_not_contain(case);
    match surface {
        "vt" => {
            let (out, sig) = feed(payload);
            let blocked = sig.iter().any(|s| matches!(s, TermSignal::Blocked(_)));
            match expect {
                "block" | "reject" if !blocked => return Err(format!("{id}: no Blocked signal: {sig:?}")),
                "cap"
                    if !sig.contains(&TermSignal::Blocked(zenterm_vt::BlockedKind::Osc52Oversize))
                        || sig.iter().any(|s| matches!(s, TermSignal::ClipboardWrite(_))) =>
                {
                    return Err(format!("{id}: not capped: {sig:?}"));
                }
                _ => {}
            }
            if let Some(n) = forbidden.iter().find(|n| contains(&out, n)) {
                return Err(format!("{id}: output contains {n:?}"));
            }
        }
        "osc16162" => {
            let (out, sig) = feed(payload);
            for s in &sig {
                if let TermSignal::ZtRequest(v) = s {
                    let verb = v.get("verb").and_then(Value::as_str);
                    if !verb.is_some_and(|verb| ZT_VERBS.contains(&verb)) {
                        return Err(format!("{id}: forbidden ZtRequest {v}"));
                    }
                }
            }
            if let Some(json) = zt_json(payload)
                && serde_json::from_str::<Value>(json).is_err()
                && !sig.is_empty()
            {
                return Err(format!("{id}: malformed JSON produced {sig:?}"));
            }
            if let Some(n) = forbidden.iter().find(|n| contains(&out, n)) {
                return Err(format!("{id}: output contains {n:?}"));
            }
        }
        "paste" => {
            let v = sanitize_paste(payload, true);
            for n in ["\x1b[200~", "\x1b[201~"]
                .iter()
                .copied()
                .chain(forbidden.iter().map(String::as_str))
            {
                if v.text.contains(n) {
                    return Err(format!("{id}: paste text contains {n:?}"));
                }
            }
            if expect == "confirm" && !v.needs_confirm {
                return Err(format!("{id}: paste not flagged for confirmation"));
            }
        }
        "link" => {
            let verdict = link_verdict(payload, false);
            let ok = match expect {
                "reject" | "block" => verdict == LinkVerdict::Deny,
                "confirm" => verdict != LinkVerdict::Allow,
                _ => true,
            };
            if !ok {
                return Err(format!("{id}: link verdict {verdict:?} for expect {expect}"));
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn run_all(dir: &str, replay: impl Fn(&str, &Value) -> Result<bool, String>) -> usize {
    let root = corpus_root().join(dir);
    if !root.is_dir() {
        eprintln!("skip: {} not present", root.display());
        return 0;
    }
    let mut failures = Vec::new();
    let mut ran = 0;
    for (path, case) in cases(&root) {
        let id = str_field(&case, "id").unwrap_or("<no id>").to_owned();
        match replay(&id, &case) {
            Ok(true) => ran += 1,
            Ok(false) => {}
            Err(e) => failures.push(format!("{e} [{}]", path.display())),
        }
    }
    assert!(
        failures.is_empty(),
        "{} fixture failure(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
    ran
}

#[test]
fn vt_streams() {
    let ran = run_all("vt", |id, case| replay_vt_case(id, case).map(|()| true));
    eprintln!("replayed {ran} vt cases");
}

#[test]
fn security_surfaces() {
    let ran = run_all("security", replay_security_case);
    eprintln!("replayed {ran} security cases");
}
