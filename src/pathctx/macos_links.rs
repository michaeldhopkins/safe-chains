//! Folding macOS-only system link and volume prefixes (`/System/Volumes/Data` and
//! `/private/{etc,var,tmp}`).

use std::borrow::Cow;

pub(crate) const DATA_VOLUME: &str = "/System/Volumes/Data";
pub(crate) const FIRMLINKS: [&str; 3] = ["/private/etc", "/private/var", "/private/tmp"];

/// Which macOS prefix spellings to fold.
#[derive(Clone, Copy, Debug)]
pub(crate) enum FoldKind {
    /// `/private/{etc,var,tmp}` only, matching ASCII case exactly.
    Firmlink,
    /// `/private/{etc,var,tmp}`, matching ASCII case-insensitively.
    FirmlinkIgnoreCase,
    /// Repeated `/System/Volumes/Data` prefixes followed by `/private/{etc,var,tmp}`, exact case.
    SystemLinks,
    /// Repeated `/System/Volumes/Data` prefixes followed by `/private/{etc,var,tmp}`, ASCII case-insensitive.
    SystemLinksIgnoreCase,
    /// Repeated `/System/Volumes/Data` prefixes only, ASCII case-insensitive.
    DataVolumeIgnoreCase,
}

/// Fold macOS system links when running on macOS; on other platforms, return `path` unchanged.
pub(crate) fn fold(path: &str, kind: FoldKind) -> Cow<'_, str> {
    if crate::engine::resolve::regions::current_os() != "macos" {
        return Cow::Borrowed(path);
    }
    fold_prefixes(path, kind)
}

/// Fold macOS system link prefixes regardless of host OS, used solely where recognizing a
/// protected or temporary spelling must never loosen on Linux.
pub(crate) fn fold_for_protection(path: &str, kind: FoldKind) -> Cow<'_, str> {
    fold_prefixes(path, kind)
}

fn fold_prefixes(path: &str, kind: FoldKind) -> Cow<'_, str> {
    let ignore_case = matches!(kind, FoldKind::FirmlinkIgnoreCase | FoldKind::SystemLinksIgnoreCase | FoldKind::DataVolumeIgnoreCase);
    let strip_data = matches!(kind, FoldKind::SystemLinks | FoldKind::SystemLinksIgnoreCase | FoldKind::DataVolumeIgnoreCase);
    let strip_firmlink = !matches!(kind, FoldKind::DataVolumeIgnoreCase);

    let mut rest = path;
    let mut changed = false;
    if strip_data {
        while let Some(after) = strip_component_prefix(rest, DATA_VOLUME, ignore_case) {
            rest = if after.is_empty() { "/" } else { after };
            changed = true;
            if rest == "/" {
                break;
            }
        }
    }
    if strip_firmlink && let Some(after) = strip_firmlink_prefix(rest, ignore_case) {
        return Cow::Owned(after.to_string());
    }
    if changed { Cow::Owned(rest.to_string()) } else { Cow::Borrowed(path) }
}

fn strip_component_prefix<'a>(path: &'a str, prefix: &str, ignore_case: bool) -> Option<&'a str> {
    let head = path.get(..prefix.len())?;
    let matches = if ignore_case { head.eq_ignore_ascii_case(prefix) } else { head == prefix };
    if !matches {
        return None;
    }
    let after = &path[prefix.len()..];
    (after.is_empty() || after.starts_with('/')).then_some(after)
}

fn strip_firmlink_prefix(path: &str, ignore_case: bool) -> Option<&str> {
    FIRMLINKS
        .iter()
        .any(|prefix| strip_component_prefix(path, prefix, ignore_case).is_some())
        .then(|| &path["/private".len()..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::resolve::regions::with_os;
    use proptest::prelude::*;

    #[test]
    fn macos_system_links_boundary_and_os_cases() {
        with_os("macos", || {
            assert_eq!(fold("/System/Volumes/Data", FoldKind::SystemLinks).as_ref(), "/");
            assert_eq!(fold("/System/Volumes/Data/", FoldKind::SystemLinks).as_ref(), "/");
            assert_eq!(fold("/System/Volumes/Data/home/u/projects/app", FoldKind::SystemLinks).as_ref(), "/home/u/projects/app");
            assert_eq!(fold("/System/Volumes/Data/System/Volumes/Data/private/tmp/app", FoldKind::SystemLinks).as_ref(), "/tmp/app");
            assert_eq!(fold("/private/tmp/app", FoldKind::SystemLinks).as_ref(), "/tmp/app");
            assert_eq!(fold("/private/etcetera", FoldKind::SystemLinks), Cow::Borrowed("/private/etcetera"));
            assert_eq!(fold("/System/Volumes/Dataless", FoldKind::SystemLinks), Cow::Borrowed("/System/Volumes/Dataless"));
            assert_eq!(fold("/PRIVATE/etc/shadow", FoldKind::FirmlinkIgnoreCase).as_ref(), "/etc/shadow");
            assert_eq!(fold("/PRIVATE/tmp/app", FoldKind::Firmlink), Cow::Borrowed("/PRIVATE/tmp/app"));
            assert_eq!(fold("/System/Volumes/Data/private/tmp/app", FoldKind::DataVolumeIgnoreCase).as_ref(), "/private/tmp/app");
        });
        with_os("linux", || {
            assert_eq!(
                fold("/System/Volumes/Data/home/u/projects/app", FoldKind::SystemLinks),
                Cow::Borrowed("/System/Volumes/Data/home/u/projects/app")
            );
            assert_eq!(fold("/private/tmp/app", FoldKind::SystemLinks), Cow::Borrowed("/private/tmp/app"));
            assert_eq!(fold("/private/etc/shadow", FoldKind::FirmlinkIgnoreCase), Cow::Borrowed("/private/etc/shadow"));
            assert_eq!(fold_for_protection("/System/Volumes/Data/tmp/app", FoldKind::DataVolumeIgnoreCase).as_ref(), "/tmp/app");
        });
    }

    fn kind_strategy() -> impl Strategy<Value = FoldKind> {
        prop::sample::select(vec![
            FoldKind::Firmlink,
            FoldKind::FirmlinkIgnoreCase,
            FoldKind::SystemLinks,
            FoldKind::SystemLinksIgnoreCase,
            FoldKind::DataVolumeIgnoreCase,
        ])
    }

    proptest! {
        #[test]
        fn non_macos_fold_is_identity(
            os in prop::sample::select(vec!["linux", "windows", "freebsd"]),
            prefix in prop::sample::select(vec![
                "",
                "/System/Volumes/Data",
                "/system/volumes/data",
                "/System/Volumes/Data/System/Volumes/Data",
                "/private/etc",
                "/private/var",
                "/private/tmp",
                "/PRIVATE/TMP",
                "/System/Volumes/Data/private/tmp",
            ]),
            tail in "(/[a-zA-Z0-9_.-]{1,8}){0,4}",
            kind in kind_strategy(),
        ) {
            let path = format!("{prefix}{tail}");
            let unchanged = with_os(os, || matches!(fold(&path, kind), Cow::Borrowed(p) if p == path));
            prop_assert!(unchanged);
        }

        #[test]
        fn macos_fold_only_strips_at_component_boundaries_and_is_idempotent(
            prefix in prop::sample::select(vec![
                "/System/Volumes/Data",
                "/private/etc",
                "/private/var",
                "/private/tmp",
            ]),
            layers in prop::sample::select(vec![
                "/System/Volumes/Data",
                "/System/Volumes/Data/System/Volumes/Data",
                "/private/etc",
                "/private/var",
                "/private/tmp",
                "/System/Volumes/Data/private/tmp",
            ]),
            glued in "[a-zA-Z]{1,4}",
            rest in "(/[a-zA-Z0-9_.-]{1,8}){1,3}",
            kind in kind_strategy(),
        ) {
            let boundary = format!("{layers}{rest}");
            let neighbour = format!("{prefix}{glued}{rest}");
            let (once, twice, neighbour_folded, mac_prot) = with_os("macos", || {
                let once = fold(&boundary, kind).into_owned();
                let twice = fold(&once, kind).into_owned();
                let neighbour_folded = fold(&neighbour, kind).into_owned();
                let mac_prot = fold_for_protection(&boundary, kind).into_owned();
                (once, twice, neighbour_folded, mac_prot)
            });
            prop_assert_eq!(once.as_str(), twice.as_str());
            prop_assert_eq!(neighbour_folded.as_str(), neighbour.as_str());
            prop_assert_eq!(mac_prot.as_str(), once.as_str());
            let linux_prot = with_os("linux", || fold_for_protection(&boundary, kind).into_owned());
            prop_assert_eq!(linux_prot.as_str(), once.as_str());
        }
    }
}
