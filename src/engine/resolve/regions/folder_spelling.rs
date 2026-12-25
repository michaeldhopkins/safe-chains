//! The one spelling a folder is compared with the home, or with another folder, in.
//!
//! macOS gives one folder several names: `/var/x`, `/private/var/x` and
//! `/System/Volumes/Data/private/var/x`. A hook may report one while `HOME` carries another, so a
//! check that reads either as written gives that folder a different answer from its plain name.

use super::current_os;
use crate::pathctx::DATA_VOLUME;

/// A path in the short spelling. Its `..`, links and letter case are as written: the callers that
/// care have resolved them, and an admit must not fold case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Spelled(String);

impl Spelled {
    pub(crate) fn of(path: &str) -> Self {
        let path = path.to_string();
        Self(if current_os() == "macos" { crate::pathctx::system_spelling(path) } else { path })
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    /// What follows `folder` in this path: empty for the folder itself, `/…` below it, `None`
    /// outside it.
    pub(crate) fn after(&self, folder: &Spelled) -> Option<&str> {
        self.0
            .strip_prefix(folder.0.trim_end_matches('/'))
            .filter(|rest| rest.is_empty() || rest.starts_with('/'))
    }

    /// The names strictly below `folder`, without the leading slash, or `None`.
    pub(crate) fn below(&self, folder: &Spelled) -> Option<&str> {
        self.after(folder).and_then(|rest| rest.strip_prefix('/'))
    }
}

/// The home this decision is about, or `None` when `$HOME` cannot stand for one.
pub(crate) fn home() -> Option<Spelled> {
    crate::pathctx::home_dir().filter(|home| home.len() > 1).map(|home| Spelled::of(&home))
}

/// Whether `path` is `folder` or lies below it, however either is spelled.
pub(crate) fn holds(folder: &str, path: &str) -> bool {
    Spelled::of(path).after(&Spelled::of(folder)).is_some()
}

/// The names of `path` below the home, or `None` when it does not lie strictly inside it.
pub(crate) fn below_home(path: &str) -> Option<String> {
    Spelled::of(path).below(&home()?).map(str::to_string)
}

/// A path as macOS may open it: the data volume and `/private` prefixes dropped and letter case
/// ignored, since the disk ignores them. Two spellings that match this way may be one folder, which
/// is enough to refuse on and never enough to admit.
#[derive(Clone, Debug)]
pub(crate) struct AnyCase(String);

impl AnyCase {
    pub(crate) fn of(path: &str) -> Self {
        if current_os() != "macos" {
            return Self(path.to_string());
        }
        let mut rest = path;
        while let Some(tail) = after_prefix(rest, DATA_VOLUME) {
            rest = if tail.is_empty() { "/" } else { tail };
        }
        if let Some(tail) = after_prefix(rest, "/private")
            && ["/etc", "/tmp", "/var"].iter().any(|link| after_prefix(tail, link).is_some())
        {
            rest = tail;
        }
        Self(rest.to_string())
    }

    /// The path in the short spelling, lowercased: what two lists of places are compared in.
    pub(crate) fn key(&self) -> String {
        self.0.to_ascii_lowercase()
    }

    /// What follows `folder` in this path, as written: empty for the folder itself, `/…` below it,
    /// `None` outside it.
    pub(crate) fn after(&self, folder: &AnyCase) -> Option<&str> {
        let folder = folder.0.trim_end_matches('/');
        let head = self.0.get(..folder.len())?;
        let rest = self.0.get(folder.len()..)?;
        (head.eq_ignore_ascii_case(folder) && (rest.is_empty() || rest.starts_with('/'))).then_some(rest)
    }
}

/// What follows `prefix` in `path` in any letter case: empty, or starting with `/`.
fn after_prefix<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
    let head = path.get(..prefix.len())?;
    let rest = path.get(prefix.len()..)?;
    (head.eq_ignore_ascii_case(prefix) && (rest.is_empty() || rest.starts_with('/'))).then_some(rest)
}
