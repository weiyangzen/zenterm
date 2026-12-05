//! A deliberately tiny argument parser.
//!
//! `zt` must stay small enough to upload to remote hosts, so instead of a
//! general-purpose CLI framework each subcommand declares a static [`Spec`]
//! of the flags it accepts and receives a [`Matches`]. Supported syntax:
//! `--long value`, `--long=value`, `-s value`, boolean switches, and `--` to
//! end flag parsing. `-h`/`--help` and `--json` are understood everywhere.

use crate::error::CliError;

/// One accepted flag.
#[derive(Clone, Copy, Debug)]
pub struct Flag {
    /// Long name without the leading dashes (also the lookup key).
    pub long: &'static str,
    /// Optional one-letter alias.
    pub short: Option<char>,
    /// Whether the flag consumes a value.
    pub takes_value: bool,
}

impl Flag {
    /// A boolean switch.
    pub const fn switch(long: &'static str, short: Option<char>) -> Self {
        Self {
            long,
            short,
            takes_value: false,
        }
    }

    /// A flag that takes a value.
    pub const fn value(long: &'static str, short: Option<char>) -> Self {
        Self {
            long,
            short,
            takes_value: true,
        }
    }
}

/// The flags a subcommand accepts.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// Accepted flags.
    pub flags: &'static [Flag],
    /// Stop interpreting flags after the first positional (for `zt run cmd -x`).
    pub stop_at_positional: bool,
}

impl Spec {
    /// A spec that keeps parsing flags after positionals.
    pub const fn new(flags: &'static [Flag]) -> Self {
        Self {
            flags,
            stop_at_positional: false,
        }
    }
}

/// Parsed arguments of one subcommand.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Matches {
    /// Positional arguments in order.
    pub positionals: Vec<String>,
    values: Vec<(&'static str, String)>,
    switches: Vec<&'static str>,
    /// `-h` / `--help` was given.
    pub help: bool,
    /// `--json` was given.
    pub json: bool,
}

impl Matches {
    /// Last value of `long`, if given.
    pub fn value(&self, long: &str) -> Option<&str> {
        self.values
            .iter()
            .rev()
            .find(|(k, _)| *k == long)
            .map(|(_, v)| v.as_str())
    }

    /// Every value of a repeatable flag, in order.
    pub fn values<'a>(&'a self, long: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.values
            .iter()
            .filter(move |(k, _)| *k == long)
            .map(|(_, v)| v.as_str())
    }

    /// Whether switch `long` was given.
    pub fn flag(&self, long: &str) -> bool {
        self.switches.contains(&long)
    }

    /// Positional `i`, if present.
    pub fn pos(&self, i: usize) -> Option<&str> {
        self.positionals.get(i).map(String::as_str)
    }

    /// Fails with a usage error if more than `max` positionals were given.
    pub fn max_positionals(&self, max: usize, cmd: &str) -> Result<(), CliError> {
        match self.positionals.get(max) {
            Some(extra) => Err(CliError::Usage(format!("{cmd}: unexpected argument {extra:?}"))),
            None => Ok(()),
        }
    }
}

/// Parses `args` (everything after the subcommand name) against `spec`.
pub fn parse(spec: &Spec, cmd: &str, args: &[String]) -> Result<Matches, CliError> {
    let mut m = Matches::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let flags_done = spec.stop_at_positional && !m.positionals.is_empty();
        if flags_done || arg == "-" || !arg.starts_with('-') {
            m.positionals.push(arg.clone());
            continue;
        }
        if arg == "--" {
            m.positionals.extend(it.cloned());
            break;
        }
        let (flag, inline) = lookup(spec, cmd, arg)?;
        match flag {
            Lookup::Help => m.help = true,
            Lookup::Json => m.json = true,
            Lookup::Flag(f) if f.takes_value => {
                let v = match inline {
                    Some(v) => v.to_owned(),
                    None => it
                        .next()
                        .cloned()
                        .ok_or_else(|| CliError::Usage(format!("{cmd}: --{} needs a value", f.long)))?,
                };
                m.values.push((f.long, v));
            }
            Lookup::Flag(f) => {
                if inline.is_some() {
                    return Err(CliError::Usage(format!(
                        "{cmd}: --{} does not take a value",
                        f.long
                    )));
                }
                m.switches.push(f.long);
            }
        }
    }
    Ok(m)
}

enum Lookup {
    Help,
    Json,
    Flag(Flag),
}

fn lookup<'a>(spec: &Spec, cmd: &str, arg: &'a str) -> Result<(Lookup, Option<&'a str>), CliError> {
    let unknown = || CliError::Usage(format!("{cmd}: unknown flag {arg:?} (see `zt {cmd} --help`)"));
    if let Some(long) = arg.strip_prefix("--") {
        let (name, inline) = match long.split_once('=') {
            Some((n, v)) => (n, Some(v)),
            None => (long, None),
        };
        let found = match name {
            "help" => Lookup::Help,
            "json" => Lookup::Json,
            _ => Lookup::Flag(*spec.flags.iter().find(|f| f.long == name).ok_or_else(unknown)?),
        };
        return Ok((found, inline));
    }
    let short = arg.strip_prefix('-').unwrap_or(arg);
    let mut chars = short.chars();
    let (Some(c), rest) = (chars.next(), chars.as_str()) else {
        return Err(unknown());
    };
    let inline = (!rest.is_empty()).then_some(rest);
    if c == 'h' && inline.is_none() {
        return Ok((Lookup::Help, None));
    }
    let f = *spec
        .flags
        .iter()
        .find(|f| f.short == Some(c))
        .ok_or_else(unknown)?;
    if inline.is_some() && !f.takes_value {
        return Err(unknown());
    }
    Ok((Lookup::Flag(f), inline))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLAGS: &[Flag] = &[
        Flag::value("title", Some('t')),
        Flag::switch("silent", Some('s')),
        Flag::value("env", Some('e')),
    ];
    const SPEC: Spec = Spec::new(FLAGS);

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn long_short_inline_and_positionals() {
        let m = parse(
            &SPEC,
            "notify",
            &args(&["hello", "--title", "T", "-s", "--env=A=1", "-eB=2", "world"]),
        )
        .expect("parse");
        assert_eq!(m.positionals, ["hello", "world"]);
        assert_eq!(m.value("title"), Some("T"));
        assert!(m.flag("silent"));
        assert_eq!(m.values("env").collect::<Vec<_>>(), ["A=1", "B=2"]);
        assert!(!m.help && !m.json);
    }

    #[test]
    fn help_json_and_double_dash() {
        let m = parse(&SPEC, "x", &args(&["--json", "-h", "--", "--title", "-s"])).expect("parse");
        assert!(m.help && m.json);
        assert_eq!(m.positionals, ["--title", "-s"]);
        let m = parse(&SPEC, "x", &args(&["-"])).expect("dash");
        assert_eq!(m.positionals, ["-"]);
    }

    #[test]
    fn errors_are_usage_errors() {
        for bad in [
            &["--nope"][..],
            &["-z"],
            &["--title"],
            &["--silent=yes"],
            &["-sx"],
        ] {
            let e = parse(&SPEC, "x", &args(bad)).expect_err("must fail");
            assert!(matches!(e, CliError::Usage(_)), "{bad:?}");
        }
    }

    #[test]
    fn stop_at_positional_keeps_child_flags() {
        let spec = Spec {
            flags: FLAGS,
            stop_at_positional: true,
        };
        let m = parse(&spec, "run", &args(&["-s", "ls", "-la", "--title", "x"])).expect("parse");
        assert!(m.flag("silent"));
        assert_eq!(m.positionals, ["ls", "-la", "--title", "x"]);
    }

    #[test]
    fn last_value_wins_and_extra_positionals_fail() {
        let m = parse(&SPEC, "x", &args(&["-t", "a", "-t", "b", "p1", "p2"])).expect("parse");
        assert_eq!(m.value("title"), Some("b"));
        assert!(m.max_positionals(2, "x").is_ok());
        assert!(m.max_positionals(1, "x").is_err());
        assert_eq!(m.pos(1), Some("p2"));
        assert_eq!(m.pos(2), None);
    }
}
