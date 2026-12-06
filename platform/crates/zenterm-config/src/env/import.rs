//! [`parse_bash`]: pasted bash / `.env` text → env-layer entries with line-level lint
//! (`blueprints/V131_ENV_PASTE_SPEC.md` §2.1).
//!
//! Nothing is executed: the text is tokenized (quotes, escapes, `$NAME`, `\`-newline, `;`) and
//! the assignment statements are translated to the layer schema so that [`super::resolve`]
//! (which expands only `${NAME}` and `$$`) yields what bash would export. Everything else is
//! reported and skipped: an Error drops only its own statement.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use super::resolve::LayerKind;
use super::schema::{EnvLayer, EnvOp, MAX_ENTRIES, MAX_VALUE_BYTES, is_protected, is_valid_name};

/// Largest paste accepted (bytes).
pub const MAX_PASTE_BYTES: usize = 256 * 1024;

/// How serious a [`Diagnostic`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// The statement is not imported.
    Error,
    /// Imported with a caveat, or a non-env statement that was skipped.
    Warning,
    /// For information only.
    Info,
}

impl Severity {
    /// `"error"`, `"warning"` or `"info"`.
    pub fn label(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
        }
    }
}

/// One lint finding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// 1-based line of the statement.
    pub line: usize,
    pub severity: Severity,
    /// Stable code (`cmd-subst`, `not-env`, …; see the spec table).
    pub code: &'static str,
    pub message: String,
}

/// One variable the paste sets.
#[derive(Clone, PartialEq, Eq)]
pub struct ImportedVar {
    /// Line of the last statement that set it.
    pub line: usize,
    /// Target layer from a `# @global|@tab|@page` marker; `None` = the selected scope.
    pub layer: Option<LayerKind>,
    pub name: String,
    /// `Set` / `Unset` / `Prepend` / `Append` (never `Secret`). For a secret, the `Set` value is
    /// the literal value (not schema-escaped): it goes to the keychain verbatim.
    pub op: EnvOp,
    /// Store the value in the keychain.
    pub secret: bool,
}

impl fmt::Debug for ImportedVar {
    /// Secret values never reach logs.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let op = if self.secret {
            EnvOp::Set(super::SECRET_MASK.into())
        } else {
            self.op.clone()
        };
        f.debug_struct("ImportedVar")
            .field("line", &self.line)
            .field("layer", &self.layer)
            .field("name", &self.name)
            .field("op", &op)
            .field("secret", &self.secret)
            .finish()
    }
}

/// The result of [`parse_bash`]: variables in first-set order, diagnostics in line order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Import {
    pub vars: Vec<ImportedVar>,
    pub diagnostics: Vec<Diagnostic>,
}

impl Import {
    /// Number of Error diagnostics.
    pub fn errors(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count()
    }

    /// The entries that land in `layer` when the selected scope is `current` (secrets as
    /// [`EnvOp::Secret`] markers).
    pub fn for_layer(&self, layer: LayerKind, current: LayerKind) -> EnvLayer {
        let mut out = BTreeMap::new();
        for v in self.vars.iter().filter(|v| v.layer.unwrap_or(current) == layer) {
            let op = if v.secret { EnvOp::Secret } else { v.op.clone() };
            out.insert(v.name.clone(), op);
        }
        EnvLayer(out)
    }
}

/// Secret-like names (case-insensitive): `*TOKEN*`, `*SECRET*`, `*PASSWORD*`, `*PASSWD*`,
/// `*CREDENTIAL*`, `*API_KEY*`, `*PRIVATE*`, `*_KEY`.
pub fn is_secret_like(name: &str) -> bool {
    let n = name.to_ascii_uppercase();
    [
        "TOKEN",
        "SECRET",
        "PASSWORD",
        "PASSWD",
        "CREDENTIAL",
        "API_KEY",
        "PRIVATE",
    ]
    .iter()
    .any(|s| n.contains(s))
        || n.ends_with("_KEY")
}

// ----- lexer ---------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
enum Piece {
    /// Literal text; `quoted` when it came from inside quotes or an escape.
    Lit { text: String, quoted: bool },
    /// `$NAME` / `${NAME}`.
    Var(String),
    /// An unquoted `~` meaning `$HOME`.
    Tilde,
}

type Word = Vec<Piece>;

#[derive(Debug, Default)]
struct Stmt {
    line: usize,
    words: Vec<Word>,
    /// First problem found while lexing (`code`, message).
    err: Option<(&'static str, String)>,
    /// An unquoted control operator (`&&`, `|`, `>`, …) was seen.
    operator: bool,
}

#[derive(Debug)]
enum Item {
    Stmt(Stmt),
    Marker { layer: LayerKind },
    Unterminated { line: usize },
}

fn marker(comment: &str) -> Option<LayerKind> {
    match comment.trim().to_ascii_lowercase().as_str() {
        "@global" => Some(LayerKind::Global),
        "@tab" => Some(LayerKind::Tab),
        "@page" => Some(LayerKind::Page),
        _ => None,
    }
}

fn is_name_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}
fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

struct Lexer {
    cs: Vec<char>,
    i: usize,
    line: usize,
    items: Vec<Item>,
    stmt: Stmt,
    word: Word,
    in_word: bool,
    /// Only whitespace since the last newline.
    line_start: bool,
}

impl Lexer {
    fn new(src: &str) -> Self {
        Self {
            cs: src.chars().collect(),
            i: 0,
            line: 1,
            items: Vec::new(),
            stmt: Stmt {
                line: 1,
                ..Stmt::default()
            },
            word: Vec::new(),
            in_word: false,
            line_start: true,
        }
    }

    fn peek(&self, k: usize) -> Option<char> {
        self.cs.get(self.i + k).copied()
    }

    fn push_char(&mut self, c: char, quoted: bool) {
        self.in_word = true;
        if let Some(Piece::Lit { text, quoted: q }) = self.word.last_mut()
            && *q == quoted
        {
            text.push(c);
            return;
        }
        self.word.push(Piece::Lit {
            text: c.to_string(),
            quoted,
        });
    }

    fn push_str(&mut self, s: &str, quoted: bool) {
        s.chars().for_each(|c| self.push_char(c, quoted));
        // An empty quoted string ("") still makes a word.
        if s.is_empty() {
            self.in_word = true;
            self.word.push(Piece::Lit {
                text: String::new(),
                quoted,
            });
        }
    }

    fn error(&mut self, code: &'static str, message: impl Into<String>) {
        if self.stmt.err.is_none() {
            self.stmt.err = Some((code, message.into()));
        }
        self.in_word = true;
    }

    fn flush_word(&mut self) {
        if self.in_word {
            let w = std::mem::take(&mut self.word);
            self.stmt.words.push(w);
            self.in_word = false;
        }
    }

    fn end_stmt(&mut self) {
        self.flush_word();
        let next = Stmt {
            line: self.line,
            ..Stmt::default()
        };
        let s = std::mem::replace(&mut self.stmt, next);
        if !s.words.is_empty() || s.err.is_some() || s.operator {
            self.items.push(Item::Stmt(s));
        }
    }

    /// Whether an unquoted `~` at the cursor means `$HOME`: at the start of a word or right after
    /// an unquoted `=` / `:`, and followed by `/`, `:` or the end of the word.
    fn tilde_here(&self) -> bool {
        let after_ok = match self.peek(1) {
            None => true,
            Some(c) => matches!(c, '/' | ':' | ' ' | '\t' | '\n' | ';' | '\r'),
        };
        let before_ok = match self.word.last() {
            None => true,
            Some(Piece::Lit { text, quoted: false }) => text.ends_with('=') || text.ends_with(':'),
            _ => false,
        };
        after_ok && before_ok
    }

    /// Skip a balanced `(…)` starting at the cursor (on the `(`), counting lines.
    fn skip_parens(&mut self) {
        let mut depth = 0usize;
        while let Some(c) = self.peek(0) {
            self.i += 1;
            match c {
                '(' => depth += 1,
                ')' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return;
                    }
                }
                '\n' => self.line += 1,
                _ => {}
            }
        }
    }

    /// Skip to the next backtick (cursor just after the opening one).
    fn skip_backticks(&mut self) {
        while let Some(c) = self.peek(0) {
            self.i += 1;
            match c {
                '`' => return,
                '\n' => self.line += 1,
                _ => {}
            }
        }
    }

    /// A `$` at the cursor (outside single quotes).
    fn dollar(&mut self, quoted: bool) {
        match self.peek(1) {
            Some('(') => {
                let arith = self.peek(2) == Some('(');
                self.i += 1;
                self.skip_parens();
                if arith {
                    self.error("arith", "arithmetic `$((…))` is not evaluated; paste the number");
                } else {
                    self.error(
                        "cmd-subst",
                        "command substitution `$(…)` is not run; paste the value instead",
                    );
                }
            }
            Some('{') => {
                let start = self.i + 2;
                let mut j = start;
                while j < self.cs.len() && self.cs[j] != '}' && self.cs[j] != '\n' {
                    j += 1;
                }
                let body: String = self.cs[start..j.min(self.cs.len())].iter().collect();
                let closed = j < self.cs.len() && self.cs[j] == '}';
                self.i = if closed { j + 1 } else { j };
                if closed && is_valid_name(&body) {
                    self.in_word = true;
                    self.word.push(Piece::Var(body));
                } else if closed && is_special(&body) {
                    self.error(
                        "special-param",
                        format!("`${{{body}}}` is a shell parameter, not a variable"),
                    );
                } else {
                    self.error(
                        "param-op",
                        format!("`${{{body}…` uses a parameter operator; paste the resulting value"),
                    );
                }
            }
            Some(c) if is_name_start(c) => {
                let start = self.i + 1;
                let mut j = start;
                while j < self.cs.len() && is_name_char(self.cs[j]) {
                    j += 1;
                }
                let name: String = self.cs[start..j].iter().collect();
                self.i = j;
                self.in_word = true;
                self.word.push(Piece::Var(name));
            }
            Some(c) if c.is_ascii_digit() || "@*#?$!-".contains(c) => {
                self.i += 2;
                self.error(
                    "special-param",
                    format!("`${c}` is a shell parameter, not a variable"),
                );
            }
            _ => {
                self.i += 1;
                self.push_char('$', quoted);
            }
        }
    }

    /// `"…"` (cursor on the opening quote). Returns `false` when unterminated.
    fn double_quoted(&mut self) -> bool {
        self.i += 1;
        let mut any = false;
        loop {
            let Some(c) = self.peek(0) else { return false };
            match c {
                '"' => {
                    self.i += 1;
                    if !any {
                        self.push_str("", true);
                    }
                    return true;
                }
                '\\' => match self.peek(1) {
                    Some('\n') => {
                        self.i += 2;
                        self.line += 1;
                    }
                    Some(e @ ('$' | '`' | '"' | '\\')) => {
                        self.i += 2;
                        self.push_char(e, true);
                        any = true;
                    }
                    _ => {
                        self.i += 1;
                        self.push_char('\\', true);
                        any = true;
                    }
                },
                '$' if matches!(self.peek(1), Some('\'' | '"')) => {
                    self.i += 1;
                    self.push_char('$', true);
                    any = true;
                }
                '$' => {
                    self.dollar(true);
                    any = true;
                }
                '`' => {
                    self.i += 1;
                    self.skip_backticks();
                    self.error(
                        "cmd-subst",
                        "command substitution `` `…` `` is not run; paste the value instead",
                    );
                    any = true;
                }
                '\n' => {
                    self.i += 1;
                    self.line += 1;
                    self.push_char('\n', true);
                    any = true;
                }
                c => {
                    self.i += 1;
                    self.push_char(c, true);
                    any = true;
                }
            }
        }
    }

    /// `$'…'` (cursor on the `$`). Returns `false` when unterminated.
    fn ansi_quoted(&mut self) -> bool {
        self.i += 2;
        let mut text = String::new();
        loop {
            let Some(c) = self.peek(0) else { return false };
            self.i += 1;
            match c {
                '\'' => break,
                '\\' => {
                    let Some(e) = self.peek(0) else { return false };
                    self.i += 1;
                    match e {
                        'n' => text.push('\n'),
                        't' => text.push('\t'),
                        'r' => text.push('\r'),
                        '\\' | '\'' | '"' => text.push(e),
                        other => {
                            if other == '\n' {
                                self.line += 1;
                            }
                            self.error("ansi-escape", format!("`\\{other}` inside $'…' is not supported"));
                        }
                    }
                }
                '\n' => {
                    self.line += 1;
                    text.push('\n');
                }
                c => text.push(c),
            }
        }
        self.push_str(&text, true);
        true
    }

    fn run(mut self) -> Vec<Item> {
        while let Some(c) = self.peek(0) {
            let start_line = self.line;
            match c {
                '\n' => {
                    self.end_stmt();
                    self.i += 1;
                    self.line += 1;
                    self.stmt.line = self.line;
                    self.line_start = true;
                    continue;
                }
                ' ' | '\t' | '\r' => {
                    self.flush_word();
                    self.i += 1;
                    continue;
                }
                ';' => {
                    self.end_stmt();
                    self.i += 1;
                }
                '#' if !self.in_word => {
                    let mut j = self.i + 1;
                    while j < self.cs.len() && self.cs[j] != '\n' {
                        j += 1;
                    }
                    let text: String = self.cs[self.i + 1..j].iter().collect();
                    if self.line_start
                        && self.stmt.words.is_empty()
                        && let Some(layer) = marker(&text)
                    {
                        self.items.push(Item::Marker { layer });
                    }
                    self.i = j;
                }
                '&' | '|' | '<' | '>' => {
                    self.flush_word();
                    self.stmt.operator = true;
                    self.i += 1;
                }
                '\\' => match self.peek(1) {
                    Some('\n') => {
                        self.i += 2;
                        self.line += 1;
                    }
                    Some(e) => {
                        self.i += 2;
                        self.push_char(e, true);
                    }
                    None => self.i += 1,
                },
                '\'' => {
                    let mut j = self.i + 1;
                    while j < self.cs.len() && self.cs[j] != '\'' {
                        j += 1;
                    }
                    if j >= self.cs.len() {
                        self.items.push(Item::Unterminated { line: start_line });
                        return self.items;
                    }
                    let text: String = self.cs[self.i + 1..j].iter().collect();
                    self.line += text.matches('\n').count();
                    self.push_str(&text, true);
                    self.i = j + 1;
                }
                '"' => {
                    if !self.double_quoted() {
                        self.items.push(Item::Unterminated { line: start_line });
                        return self.items;
                    }
                }
                '$' if self.peek(1) == Some('\'') => {
                    if !self.ansi_quoted() {
                        self.items.push(Item::Unterminated { line: start_line });
                        return self.items;
                    }
                }
                '$' if self.peek(1) == Some('"') => {
                    self.i += 1;
                    if !self.double_quoted() {
                        self.items.push(Item::Unterminated { line: start_line });
                        return self.items;
                    }
                }
                '$' => self.dollar(false),
                '`' => {
                    self.i += 1;
                    self.skip_backticks();
                    self.error(
                        "cmd-subst",
                        "command substitution `` `…` `` is not run; paste the value instead",
                    );
                }
                '~' if self.tilde_here() => {
                    self.i += 1;
                    self.in_word = true;
                    self.word.push(Piece::Tilde);
                }
                c => {
                    self.i += 1;
                    self.push_char(c, false);
                }
            }
            self.line_start = false;
        }
        self.end_stmt();
        self.items
    }
}

fn is_special(body: &str) -> bool {
    !body.is_empty()
        && (body.chars().all(|c| c.is_ascii_digit())
            || matches!(body, "@" | "*" | "#" | "?" | "$" | "!" | "-"))
}

/// The plain text of a word that is a single unquoted literal (command names, flags).
fn plain(w: &Word) -> Option<&str> {
    match w.as_slice() {
        [Piece::Lit { text, quoted: false }] => Some(text),
        _ => None,
    }
}

/// `NAME=…` / `NAME+=…`: the name, whether it appends, and the value pieces.
fn split_assignment(w: &Word) -> Option<(String, bool, Word)> {
    let Some(Piece::Lit { text, quoted: false }) = w.first() else {
        return None;
    };
    let eq = text.find('=')?;
    let (mut name, append) = (&text[..eq], false);
    let append = if let Some(n) = name.strip_suffix('+') {
        name = n;
        true
    } else {
        append
    };
    if name.is_empty() || !name.chars().all(is_name_char) {
        return None;
    }
    let mut value: Word = Vec::new();
    let rest = &text[eq + 1..];
    if !rest.is_empty() {
        value.push(Piece::Lit {
            text: rest.to_owned(),
            quoted: false,
        });
    }
    value.extend(w[1..].iter().cloned());
    Some((name.to_owned(), append, value))
}

// ----- translation -----------------------------------------------------------------------------

/// A value part after lexing, before schema encoding.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    /// Literal text (encoded with `$` → `$$`).
    Text(String),
    /// `${NAME}`.
    Ref(String),
    /// Already schema-encoded text (a substituted earlier value).
    Raw(String),
    /// `$HOME` from an unquoted `~`.
    Tilde,
}

type Seg = Vec<Part>;

/// Split value pieces into `:`-separated segments.
fn segments(value: &Word) -> Vec<Seg> {
    let mut segs: Vec<Seg> = vec![Vec::new()];
    for p in value {
        match p {
            Piece::Lit { text, .. } => {
                let mut parts = text.split(':');
                if let Some(first) = parts.next()
                    && !first.is_empty()
                {
                    segs.last_mut()
                        .expect("segment")
                        .push(Part::Text(first.to_owned()));
                }
                for more in parts {
                    segs.push(Vec::new());
                    if !more.is_empty() {
                        segs.last_mut()
                            .expect("segment")
                            .push(Part::Text(more.to_owned()));
                    }
                }
            }
            Piece::Var(n) => segs.last_mut().expect("segment").push(Part::Ref(n.clone())),
            Piece::Tilde => segs.last_mut().expect("segment").push(Part::Tilde),
        }
    }
    segs
}

/// Schema text of a segment (`as_item`: `~` stays `~` at an item start).
fn encode(seg: &Seg, as_item: bool) -> String {
    let mut out = String::new();
    for (i, p) in seg.iter().enumerate() {
        match p {
            Part::Text(t) => out.push_str(&t.replace('$', "$$")),
            Part::Ref(n) => {
                out.push_str("${");
                out.push_str(n);
                out.push('}');
            }
            Part::Raw(r) => out.push_str(r),
            Part::Tilde if as_item && i == 0 => out.push('~'),
            Part::Tilde => out.push_str("${HOME}"),
        }
    }
    out
}

fn encode_all(segs: &[Seg]) -> String {
    segs.iter()
        .map(|s| encode(s, false))
        .collect::<Vec<_>>()
        .join(":")
}

/// The literal value when it holds no references at all.
fn literal(segs: &[Seg]) -> Option<String> {
    let mut out = Vec::new();
    for s in segs {
        let mut t = String::new();
        for p in s {
            match p {
                Part::Text(x) => t.push_str(x),
                _ => return None,
            }
        }
        out.push(t);
    }
    Some(out.join(":"))
}

fn is_self(seg: &Seg, name: &str) -> bool {
    matches!(seg.as_slice(), [Part::Ref(n)] if n == name)
}

/// Bash-equivalent text of a prior op of `name`, used when a later statement refers to it.
fn as_set_text(op: &EnvOp, name: &str) -> String {
    let me = format!("${{{name}}}");
    match op {
        EnvOp::Set(v) => v.clone(),
        EnvOp::Unset | EnvOp::Secret => String::new(),
        EnvOp::Prepend(p) => format!("{}:{me}", p.join(":")),
        EnvOp::Append(a) => format!("{me}:{}", a.join(":")),
    }
}

#[derive(Clone, Debug)]
struct Entry {
    line: usize,
    op: EnvOp,
    secret: bool,
}

struct Builder {
    /// Per target (None = selected scope): name → entry.
    layers: HashMap<Option<LayerKind>, BTreeMap<String, Entry>>,
    /// First-set order of (target, name).
    order: Vec<(Option<LayerKind>, String)>,
    diags: Vec<Diagnostic>,
}

impl Builder {
    fn diag(&mut self, line: usize, severity: Severity, code: &'static str, message: impl Into<String>) {
        self.diags.push(Diagnostic {
            line,
            severity,
            code,
            message: message.into(),
        });
    }

    fn check_name(&mut self, line: usize, name: &str) -> bool {
        if !is_valid_name(name) {
            self.diag(
                line,
                Severity::Error,
                "bad-name",
                format!("`{name}` is not a valid variable name"),
            );
            false
        } else if is_protected(name) {
            self.diag(
                line,
                Severity::Error,
                "protected",
                format!("`{name}` is reserved by zenterm"),
            );
            false
        } else {
            true
        }
    }

    fn put(&mut self, target: Option<LayerKind>, line: usize, name: &str, op: EnvOp, secret: bool) {
        let layer = self.layers.entry(target).or_default();
        if let Some(prev) = layer.get(name) {
            let prev_line = prev.line;
            self.diag(
                line,
                Severity::Info,
                "overrides",
                format!("`{name}` overrides line {prev_line}"),
            );
        } else if layer.len() >= MAX_ENTRIES {
            self.diag(
                line,
                Severity::Error,
                "too-many",
                format!("a layer holds at most {MAX_ENTRIES} variables"),
            );
            return;
        } else {
            self.order.push((target, name.to_owned()));
        }
        let layer = self.layers.entry(target).or_default();
        layer.insert(name.to_owned(), Entry { line, op, secret });
    }

    fn unset(&mut self, target: Option<LayerKind>, line: usize, name: &str) {
        if self.check_name(line, name) {
            self.put(target, line, name, EnvOp::Unset, false);
        }
    }

    fn assign(&mut self, target: Option<LayerKind>, line: usize, name: &str, append: bool, value: &Word) {
        if !self.check_name(line, name) {
            return;
        }
        let mut value = value.clone();
        if append {
            value.insert(0, Piece::Var(name.to_owned()));
        }
        let mut segs = segments(&value);
        let prev = self
            .layers
            .get(&target)
            .and_then(|l| l.get(name))
            .map(|e| e.op.clone());
        // References to other names set earlier in the same layer: the resolver would read the
        // outer layers, bash reads the pasted value.
        for seg in &mut segs {
            for p in seg.iter_mut() {
                let Part::Ref(n) = p else { continue };
                if n == name {
                    continue;
                }
                let Some(e) = self.layers.get(&target).and_then(|l| l.get(n.as_str())).cloned() else {
                    continue;
                };
                match e.op {
                    EnvOp::Set(v) if !e.secret => *p = Part::Raw(v),
                    EnvOp::Unset => *p = Part::Raw(String::new()),
                    _ => {
                        let n = n.clone();
                        self.diag(
                            line,
                            Severity::Warning,
                            "same-layer-ref",
                            format!(
                                "`${n}` is set earlier in the same layer; it resolves from the outer layers"
                            ),
                        );
                    }
                }
            }
        }
        let selfs: Vec<usize> = (0..segs.len()).filter(|&i| is_self(&segs[i], name)).collect();
        let self_anywhere = segs
            .iter()
            .flatten()
            .any(|p| matches!(p, Part::Ref(n) if n == name));
        let n = segs.len();
        let pure = |at: usize| {
            selfs == [at]
                && segs
                    .iter()
                    .flatten()
                    .filter(|p| matches!(p, Part::Ref(x) if x == name))
                    .count()
                    == 1
        };
        let items = |segs: &[Seg], skip: usize, b: &mut Self| -> Vec<String> {
            let mut out = Vec::new();
            for (i, s) in segs.iter().enumerate() {
                if i == skip {
                    continue;
                }
                if s.is_empty() {
                    b.diag(
                        line,
                        Severity::Warning,
                        "empty-path-item",
                        "empty path item dropped",
                    );
                    continue;
                }
                out.push(encode(s, true));
            }
            out
        };
        let op = if n == 1 && pure(0) {
            self.diag(
                line,
                Severity::Info,
                "no-op",
                format!("`{name}=${name}` changes nothing"),
            );
            return;
        } else if n > 1 && pure(n - 1) {
            let new = items(&segs, n - 1, self);
            match prev {
                Some(EnvOp::Prepend(p)) => EnvOp::Prepend(new.into_iter().chain(p).collect()),
                Some(ref o @ (EnvOp::Set(_) | EnvOp::Unset | EnvOp::Append(_))) => {
                    let mut all = new;
                    let base = as_set_text(o, name);
                    if !base.is_empty() {
                        all.push(base);
                    }
                    EnvOp::Set(all.join(":"))
                }
                _ if new.is_empty() => return,
                _ => EnvOp::Prepend(new),
            }
        } else if n > 1 && pure(0) {
            let new = items(&segs, 0, self);
            match prev {
                Some(EnvOp::Append(a)) => EnvOp::Append(a.into_iter().chain(new).collect()),
                Some(ref o @ (EnvOp::Set(_) | EnvOp::Unset | EnvOp::Prepend(_))) => {
                    let base = as_set_text(o, name);
                    let mut all = Vec::new();
                    if !base.is_empty() {
                        all.push(base);
                    }
                    all.extend(new);
                    EnvOp::Set(all.join(":"))
                }
                _ if new.is_empty() => return,
                _ => EnvOp::Append(new),
            }
        } else {
            if self_anywhere && let Some(o) = &prev {
                let base = as_set_text(o, name);
                for seg in &mut segs {
                    for p in seg.iter_mut() {
                        if matches!(p, Part::Ref(x) if x == name) {
                            *p = Part::Raw(base.clone());
                        }
                    }
                }
            }
            let secret = is_secret_like(name) && literal(&segs).is_some_and(|l| !l.is_empty());
            if secret {
                let lit = literal(&segs).unwrap_or_default();
                if lit.len() > MAX_VALUE_BYTES {
                    self.diag(
                        line,
                        Severity::Error,
                        "too-long",
                        format!("value longer than {MAX_VALUE_BYTES} bytes"),
                    );
                    return;
                }
                self.diag(
                    line,
                    Severity::Info,
                    "secret",
                    format!("`{name}` is stored in the keychain"),
                );
                self.put(target, line, name, EnvOp::Set(lit), true);
                return;
            }
            EnvOp::Set(encode_all(&segs))
        };
        let too_long = match &op {
            EnvOp::Set(v) => v.len() > MAX_VALUE_BYTES,
            EnvOp::Prepend(v) | EnvOp::Append(v) => v.iter().any(|s| s.len() > MAX_VALUE_BYTES),
            _ => false,
        };
        if too_long {
            self.diag(
                line,
                Severity::Error,
                "too-long",
                format!("value longer than {MAX_VALUE_BYTES} bytes"),
            );
            return;
        }
        self.put(target, line, name, op, false);
    }
}

/// README pastes: drop Markdown fence lines (```` ``` ````, `~~~`) and a leading `$ ` / `% `
/// prompt, keeping the line count.
fn strip_readme(src: &str) -> String {
    src.split('\n')
        .map(|l| {
            let t = l.trim_start();
            if t.starts_with("```") || t.starts_with("~~~") {
                ""
            } else if let Some(rest) = t.strip_prefix("$ ").or_else(|| t.strip_prefix("% ")) {
                rest
            } else {
                l
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Words that open / close a compound command or function body.
const OPENERS: &[&str] = &["if", "for", "while", "until", "case", "select", "{"];
const CLOSERS: &[&str] = &["fi", "done", "esac", "}"];

/// Parse pasted bash / `.env` text. Never runs anything.
pub fn parse_bash(src: &str) -> Import {
    let mut b = Builder {
        layers: HashMap::new(),
        order: Vec::new(),
        diags: Vec::new(),
    };
    if src.len() > MAX_PASTE_BYTES {
        b.diag(
            1,
            Severity::Error,
            "too-long",
            format!("the paste is larger than {} KiB", MAX_PASTE_BYTES / 1024),
        );
        return Import {
            vars: Vec::new(),
            diagnostics: b.diags,
        };
    }
    let src = strip_readme(src);
    let mut target: Option<LayerKind> = None;
    let mut depth = 0usize;
    for item in Lexer::new(&src).run() {
        let s = match item {
            Item::Marker { layer, .. } => {
                target = Some(layer);
                continue;
            }
            Item::Unterminated { line } => {
                b.diag(
                    line,
                    Severity::Error,
                    "unterminated",
                    "unclosed quote; the rest of the paste is ignored",
                );
                continue;
            }
            Item::Stmt(s) => s,
        };
        let line = s.line;
        let first = s.words.first().and_then(plain).unwrap_or("");
        // Block structure: `{` / `f() {` open, `}` / `fi` / `done` / `esac` close.
        let opens = OPENERS.contains(&first) || s.words.iter().skip(1).any(|w| plain(w) == Some("{"));
        if CLOSERS.contains(&first) {
            depth = depth.saturating_sub(1);
            continue;
        }
        if depth > 0 || matches!(first, "then" | "do" | "else" | "elif") {
            if opens {
                depth += 1;
            }
            b.diag(
                line,
                Severity::Warning,
                "not-env",
                "inside an if / loop / function: skipped",
            );
            continue;
        }
        if opens {
            depth += 1;
            b.diag(
                line,
                Severity::Warning,
                "not-env",
                format!("`{first}` is not an environment variable: skipped"),
            );
            continue;
        }
        // Classify.
        let (kind, args): (&str, &[Word]) = if s.words.first().and_then(split_assignment).is_some() {
            ("assign", &s.words[..])
        } else {
            (first, &s.words[1..])
        };
        let env_stmt = matches!(kind, "assign" | "export" | "unset" | "declare" | "typeset");
        if !env_stmt {
            let what = if first.is_empty() { "this line" } else { first };
            b.diag(
                line,
                Severity::Warning,
                "not-env",
                format!("`{what}` is not an environment variable: skipped"),
            );
            continue;
        }
        if let Some((code, msg)) = s.err {
            b.diag(line, Severity::Error, code, msg);
            continue;
        }
        if s.operator {
            b.diag(
                line,
                Severity::Error,
                "operator",
                "only plain assignments, `export` and `unset` are imported (no `&&`, `|`, redirections)",
            );
            continue;
        }
        let flags: Vec<&str> = args
            .iter()
            .filter_map(plain)
            .filter(|a| a.starts_with('-'))
            .collect();
        let operands: Vec<&Word> = args
            .iter()
            .filter(|w| !plain(w).is_some_and(|a| a.starts_with('-')))
            .collect();
        match kind {
            "assign" => {
                if s.words.iter().any(|w| split_assignment(w).is_none()) {
                    b.diag(
                        line,
                        Severity::Warning,
                        "not-env",
                        "an assignment before a command only applies to that command: skipped",
                    );
                    continue;
                }
                for w in &s.words {
                    let (name, append, value) = split_assignment(w).expect("assignment");
                    b.assign(target, line, &name, append, &value);
                }
            }
            "declare" | "typeset" if !flags.iter().any(|f| f.contains('x')) => {
                b.diag(
                    line,
                    Severity::Warning,
                    "not-env",
                    format!("`{kind}` without `-x` does not export: skipped"),
                );
            }
            "export" if flags.iter().any(|f| f.contains('p') || f.contains('f')) => {
                b.diag(line, Severity::Info, "export-only", "nothing to import");
            }
            "unset" if flags.iter().any(|f| f.contains('f')) => {
                b.diag(
                    line,
                    Severity::Warning,
                    "not-env",
                    "`unset -f` removes a function: skipped",
                );
            }
            _ => {
                let unexport = kind == "unset" || (kind == "export" && flags.iter().any(|f| f.contains('n')));
                for w in operands {
                    if unexport {
                        match plain(w) {
                            Some(n) => {
                                let n = n.split('=').next().unwrap_or(n).to_owned();
                                b.unset(target, line, &n);
                            }
                            None => b.diag(line, Severity::Error, "bad-name", "`unset` needs plain names"),
                        }
                    } else if let Some((name, append, value)) = split_assignment(w) {
                        b.assign(target, line, &name, append, &value);
                    } else if let Some(n) = plain(w) {
                        if b.check_name(line, n) {
                            b.diag(
                                line,
                                Severity::Info,
                                "export-only",
                                format!("`export {n}` keeps the inherited value: nothing to import"),
                            );
                        }
                    } else {
                        b.diag(line, Severity::Error, "bad-name", "not a variable name");
                    }
                }
            }
        }
    }
    let mut vars = Vec::new();
    for (target, name) in &b.order {
        if let Some(e) = b.layers.get(target).and_then(|l| l.get(name)) {
            vars.push(ImportedVar {
                line: e.line,
                layer: *target,
                name: name.clone(),
                op: e.op.clone(),
                secret: e.secret,
            });
        }
    }
    b.diags.sort_by_key(|d| d.line);
    Import {
        vars,
        diagnostics: b.diags,
    }
}

// ----- to_bash -------------------------------------------------------------------------------

/// Bash double-quoted form of schema text: `${NAME}` stays a reference, `$$` and any other
/// `$` become a literal `\$`.
fn quote_schema(s: &str) -> String {
    let mut out = String::from("\"");
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if c == '$' {
            if let Some(r) = rest.strip_prefix("$$") {
                out.push_str("\\$");
                rest = r;
                continue;
            }
            if let Some(body) = rest.strip_prefix("${")
                && let Some(end) = body.find('}')
                && is_valid_name(&body[..end])
            {
                out.push_str(&rest[..end + 3]);
                rest = &body[end + 1..];
                continue;
            }
            out.push_str("\\$");
            rest = &rest[1..];
            continue;
        }
        if matches!(c, '"' | '\\' | '`') {
            out.push('\\');
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out.push('"');
    out
}

fn quote_item(item: &str) -> String {
    if item == "~" {
        "~".into()
    } else if let Some(rest) = item.strip_prefix("~/") {
        if rest.is_empty() {
            "~/".into()
        } else {
            format!("~/{}", quote_schema(rest))
        }
    } else {
        quote_schema(item)
    }
}

impl EnvLayer {
    /// The layer as bash (`export` / `unset` lines, name order). Secrets become comments (their
    /// values live in the keychain). For layers whose `Set` values use only `${NAME}` and `$$`,
    /// `parse_bash(&l.to_bash())` gives the layer back.
    pub fn to_bash(&self) -> String {
        let mut out = String::new();
        for (name, op) in &self.0 {
            let line = match op {
                EnvOp::Set(v) => format!("export {name}={}", quote_schema(v)),
                EnvOp::Unset => format!("unset {name}"),
                EnvOp::Prepend(items) => {
                    let v: Vec<String> = items.iter().map(|i| quote_item(i)).collect();
                    format!("export {name}={}:\"${{{name}}}\"", v.join(":"))
                }
                EnvOp::Append(items) => {
                    let v: Vec<String> = items.iter().map(|i| quote_item(i)).collect();
                    format!("export {name}=\"${{{name}}}\":{}", v.join(":"))
                }
                EnvOp::Secret => {
                    format!("# {name} is a secret (kept in the keychain); paste its value to change it")
                }
            };
            out.push_str(&line);
            out.push('\n');
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(src: &str) -> EnvLayer {
        parse_bash(src).for_layer(LayerKind::Global, LayerKind::Global)
    }
    fn set(v: &str) -> EnvOp {
        EnvOp::Set(v.into())
    }
    fn codes(src: &str) -> Vec<(usize, &'static str)> {
        parse_bash(src)
            .diagnostics
            .iter()
            .map(|d| (d.line, d.code))
            .collect()
    }

    #[test]
    fn statements_and_quoting() {
        let l = layer(
            "#!/bin/bash\nexport A=1 B='two words'\nC=\"x $A \\$y\" # trailing\ndeclare -x D=$'a\\tb'\nunset E; export -n F\nexport G\n",
        );
        assert_eq!(l.0["A"], set("1"));
        assert_eq!(l.0["B"], set("two words"));
        assert_eq!(
            l.0["C"],
            set("x 1 $$y"),
            "same-layer A substituted, literal $ escaped"
        );
        assert_eq!(l.0["D"], set("a\tb"));
        assert_eq!(l.0["E"], EnvOp::Unset);
        assert_eq!(l.0["F"], EnvOp::Unset);
        assert!(!l.0.contains_key("G"));
    }

    #[test]
    fn path_self_reference_becomes_prepend_or_append() {
        let l = layer(
            "export PATH=\"$HOME/.cargo/bin:$PATH\"\nexport PATH=~/bin:$PATH\nMANPATH=$MANPATH:/opt/man\nX+=:/tail\n",
        );
        assert_eq!(
            l.0["PATH"],
            EnvOp::Prepend(vec!["~/bin".into(), "${HOME}/.cargo/bin".into()])
        );
        assert_eq!(l.0["MANPATH"], EnvOp::Append(vec!["/opt/man".into()]));
        assert_eq!(l.0["X"], EnvOp::Append(vec!["/tail".into()]));
        let l = layer("P=/a\nP=/b:$P\nQ=a${Q}b\n");
        assert_eq!(l.0["P"], set("/b:/a"));
        assert_eq!(l.0["Q"], set("a${Q}b"));
    }

    #[test]
    fn tilde_in_set_values_is_home() {
        assert_eq!(layer("A=~/x\nB='~/y'\n").0["A"], set("${HOME}/x"));
        assert_eq!(layer("B='~/y'\n").0["B"], set("~/y"));
    }

    #[test]
    fn lint_codes() {
        let src = "A=$(whoami)\nB=`id`\nC=$((1+2))\nD=${X:-y}\nE=$1\nalias ll='ls -l'\nexport TERM=x\nexport ZENTERM_X=1\nexport A-B=1\nF=1 && G=2\nH=$'\\q'\nexport I\nJ=$J\nsource ~/.zshrc\n";
        assert_eq!(
            codes(src),
            vec![
                (1, "cmd-subst"),
                (2, "cmd-subst"),
                (3, "arith"),
                (4, "param-op"),
                (5, "special-param"),
                (6, "not-env"),
                (7, "protected"),
                (8, "protected"),
                (9, "bad-name"),
                (10, "operator"),
                (11, "ansi-escape"),
                (12, "export-only"),
                (13, "no-op"),
                (14, "not-env"),
            ]
        );
        assert!(parse_bash(src).vars.is_empty());
    }

    #[test]
    fn errors_drop_only_their_statement() {
        let i = parse_bash("A=1\nB=$(date)\nC=3\neval \"$(pyenv init -)\"\n");
        let names: Vec<_> = i.vars.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["A", "C"]);
        assert_eq!(i.errors(), 1);
        assert_eq!(codes("eval \"$(pyenv init -)\"\n"), vec![(1, "not-env")]);
    }

    #[test]
    fn blocks_are_skipped() {
        let i = parse_bash("if [ -d /x ]; then\n  export A=1\nfi\nf() {\n  export B=2\n}\nexport C=3\n");
        let names: Vec<_> = i.vars.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["C"]);
    }

    #[test]
    fn secrets_and_markers() {
        let i = parse_bash(
            "export OPENAI_API_KEY=sk-abc\nGH_TOKEN=$OTHER\n# @page\nexport RUST_LOG=debug\n# @tab\nexport T=1\n",
        );
        let v = &i.vars;
        assert!(
            v[0].secret && v[0].op == set("sk-abc") && v[0].layer.is_none(),
            "{v:?}"
        );
        assert!(!format!("{v:?}").contains("sk-abc"), "Debug masks secrets");
        assert!(!v[1].secret, "a pure reference is not a secret value");
        assert_eq!(v[2].layer, Some(LayerKind::Page));
        assert_eq!(v[3].layer, Some(LayerKind::Tab));
        assert_eq!(
            i.for_layer(LayerKind::Global, LayerKind::Global).0["OPENAI_API_KEY"],
            EnvOp::Secret
        );
        assert_eq!(i.for_layer(LayerKind::Page, LayerKind::Global).0.len(), 1);
        assert!(
            is_secret_like("aws_secret_access_key")
                && is_secret_like("ANTHROPIC_KEY")
                && !is_secret_like("KEYBOARD")
        );
    }

    #[test]
    fn continuation_unterminated_and_size() {
        assert_eq!(layer("export A=one\\\ntwo\n").0["A"], set("onetwo"));
        assert_eq!(
            layer("export A=\"multi\nline\"\nB=2\n").0["A"],
            set("multi\nline")
        );
        let i = parse_bash("A=1\nB='open\nC=3\n");
        assert_eq!(codes("A=1\nB='open\nC=3\n"), vec![(2, "unterminated")]);
        assert_eq!(i.vars.len(), 1);
        let big = "A=".to_owned() + &"x".repeat(MAX_PASTE_BYTES);
        assert_eq!(codes(&big), vec![(1, "too-long")]);
        let long = format!("A={}\n", "x".repeat(MAX_VALUE_BYTES + 1));
        assert_eq!(codes(&long), vec![(1, "too-long")]);
    }

    #[test]
    fn to_bash_round_trips() {
        let l = layer(
            "export A='it''s \"q\" `b` \\\\ $HOME'\nexport PATH=~/.cargo/bin:/opt/bin:$PATH\nM=$M:~/man\nunset X\nexport Y=\"${A}/z\"\n",
        );
        let again = parse_bash(&l.to_bash()).for_layer(LayerKind::Global, LayerKind::Global);
        assert_eq!(again, l, "{}", l.to_bash());
    }
}
