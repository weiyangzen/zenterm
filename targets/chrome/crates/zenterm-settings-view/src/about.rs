//! About: version, git hash, licence, repository and the build-time author contacts
//! (`ENV_SETTINGS_SPEC.md` §7–§8).

pub use crate::author_rules::{AUTHOR_VARS, validate_author_var};

/// The project repository (always shown first).
pub const REPOSITORY: &str = "https://github.com/weiyangzen/zenterm";
/// SPDX licence of the build.
pub const LICENSE: &str = "Apache-2.0";

/// What a contact is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContactKind {
    /// The project repository.
    Repository,
    /// Author's GitHub profile.
    GitHub,
    /// Author's LinkedIn profile.
    LinkedIn,
    /// Author's X (Twitter) profile.
    X,
    /// Author's WeChat ID (copy only).
    WeChat,
    /// Author's e-mail address (copy only).
    Email,
    /// Author's website.
    Website,
}

impl ContactKind {
    /// Row caption.
    pub fn caption(self) -> &'static str {
        match self {
            ContactKind::Repository => "Repository",
            ContactKind::GitHub => "GitHub",
            ContactKind::LinkedIn => "LinkedIn",
            ContactKind::X => "X",
            ContactKind::WeChat => "WeChat",
            ContactKind::Email => "Email",
            ContactKind::Website => "Website",
        }
    }
}

/// One About row. `url` is always `https://` (opened through the safe link path);
/// `copy_text` is offered with a Copy button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contact {
    pub kind: ContactKind,
    pub label: String,
    pub url: Option<String>,
    pub copy_text: Option<String>,
}

/// The compiled-in author values, in the §8 order (`NAME` first).
fn compiled() -> [(&'static str, Option<&'static str>); 7] {
    [
        ("ZENTERM_AUTHOR_NAME", option_env!("ZENTERM_AUTHOR_NAME")),
        ("ZENTERM_AUTHOR_GITHUB", option_env!("ZENTERM_AUTHOR_GITHUB")),
        ("ZENTERM_AUTHOR_LINKEDIN", option_env!("ZENTERM_AUTHOR_LINKEDIN")),
        ("ZENTERM_AUTHOR_X", option_env!("ZENTERM_AUTHOR_X")),
        ("ZENTERM_AUTHOR_WECHAT", option_env!("ZENTERM_AUTHOR_WECHAT")),
        ("ZENTERM_AUTHOR_EMAIL", option_env!("ZENTERM_AUTHOR_EMAIL")),
        ("ZENTERM_AUTHOR_WEBSITE", option_env!("ZENTERM_AUTHOR_WEBSITE")),
    ]
}

/// A compiled-in value that is non-empty and passes its rule (`build.rs` already refused
/// invalid ones; this is defence in depth).
fn value(key: &str) -> Option<&'static str> {
    compiled()
        .into_iter()
        .find(|(k, _)| *k == key)
        .and_then(|(_, v)| v)
        .map(str::trim)
        .filter(|v| !v.is_empty() && validate_author_var(key, v).is_ok())
}

/// The author's display name, if compiled in.
pub fn author_name() -> Option<&'static str> {
    value("ZENTERM_AUTHOR_NAME")
}

/// Repository first, then the compiled-in author contacts that are non-empty, in the §8
/// order.
pub fn contacts() -> Vec<Contact> {
    let mut out = vec![link(ContactKind::Repository, REPOSITORY)];
    let kinds = [
        ("ZENTERM_AUTHOR_GITHUB", ContactKind::GitHub),
        ("ZENTERM_AUTHOR_LINKEDIN", ContactKind::LinkedIn),
        ("ZENTERM_AUTHOR_X", ContactKind::X),
        ("ZENTERM_AUTHOR_WECHAT", ContactKind::WeChat),
        ("ZENTERM_AUTHOR_EMAIL", ContactKind::Email),
        ("ZENTERM_AUTHOR_WEBSITE", ContactKind::Website),
    ];
    for (key, kind) in kinds {
        let Some(v) = value(key) else { continue };
        out.push(match kind {
            ContactKind::WeChat | ContactKind::Email => Contact {
                kind,
                label: v.to_owned(),
                url: None,
                copy_text: Some(v.to_owned()),
            },
            _ => link(kind, v),
        });
    }
    out
}

/// A link contact labelled with the URL minus its scheme, `www.` and trailing slash.
fn link(kind: ContactKind, url: &str) -> Contact {
    let label = url.trim_start_matches("https://");
    let label = label.strip_prefix("www.").unwrap_or(label).trim_end_matches('/');
    Contact {
        kind,
        label: label.to_owned(),
        url: Some(url.to_owned()),
        copy_text: None,
    }
}

/// Everything the About section shows. [`AboutInfo::current`] is this build; golden scenes
/// pass a fixed one so renders do not depend on the commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AboutInfo {
    /// Crate (= workspace) version.
    pub version: String,
    /// Short git hash of the build.
    pub git_hash: String,
    /// Author display name.
    pub author: Option<String>,
    /// [`contacts`].
    pub contacts: Vec<Contact>,
}

impl AboutInfo {
    /// This build.
    pub fn current() -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            git_hash: env!("ZENTERM_BUILD_GIT_HASH").to_owned(),
            author: author_name().map(str::to_owned),
            contacts: contacts(),
        }
    }

    /// `Zenterm <version> (<git hash>)`.
    pub fn title(&self) -> String {
        format!("Zenterm {} ({})", self.version, self.git_hash)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules() {
        let v = validate_author_var;
        for (k, ok, bad) in [
            (
                "ZENTERM_AUTHOR_GITHUB",
                "https://github.com/a",
                "https://github.com/",
            ),
            (
                "ZENTERM_AUTHOR_LINKEDIN",
                "https://www.linkedin.com/in/a",
                "https://linkedin.com.evil/x",
            ),
            (
                "ZENTERM_AUTHOR_X",
                "https://twitter.com/a",
                "https://x.com.evil.tld/a",
            ),
            ("ZENTERM_AUTHOR_WECHAT", "abc_def", "abcde"),
            ("ZENTERM_AUTHOR_EMAIL", "a.b+c@mail.example.org", "a@b"),
            (
                "ZENTERM_AUTHOR_WEBSITE",
                "https://example.org:8443/x",
                "https://user@evil.org",
            ),
        ] {
            assert!(v(k, ok).is_ok(), "{k} {ok}");
            assert!(v(k, bad).is_err(), "{k} {bad}");
        }
        assert!(v("ZENTERM_AUTHOR_GITHUB", "https://github.com/a b").is_err());
        assert!(v("ZENTERM_AUTHOR_WECHAT", &format!("a{}", "b".repeat(20))).is_err());
        assert!(
            v("ZENTERM_AUTHOR_WECHAT", "16722544").is_ok(),
            "QQ / phone number"
        );
        assert!(v("ZENTERM_AUTHOR_WECHAT", "1234").is_err());
        assert!(v("ZENTERM_AUTHOR_WECHAT", &"1".repeat(16)).is_err());
        assert!(
            v("ZENTERM_AUTHOR_WECHAT", "1abcdef").is_err(),
            "mixed must start with a letter"
        );
        assert!(v("ZENTERM_AUTHOR_BOGUS", "x").is_err());
        assert!(v("ZENTERM_AUTHOR_EMAIL", "").is_ok(), "blank values are allowed");
    }

    #[test]
    fn repository_first_and_labels() {
        let c = contacts();
        assert_eq!(c[0].kind, ContactKind::Repository);
        assert_eq!(c[0].label, "github.com/weiyangzen/zenterm");
        assert!(
            c.iter()
                .all(|x| x.url.as_deref().is_none_or(|u| u.starts_with("https://")))
        );
        let info = AboutInfo::current();
        assert!(
            info.title()
                .starts_with(&format!("Zenterm {}", env!("CARGO_PKG_VERSION")))
        );
    }
}
