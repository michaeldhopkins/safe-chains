//! The fixed protected places a workspace root meets, computed once per root and home.

use super::{
    FoldKind, Frozen, REGIONS, Spelled, comparable, fixed_place, fold_for_protection, holds_a_home, protection_or_ancestor_covers,
    role_is_protective, under,
};

#[cfg(test)]
thread_local! {
    static REGION_SCANS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn take_region_scans() -> u64 {
    REGION_SCANS.with(|c| c.replace(0))
}

pub(super) type RootKey = (String, Option<String>, &'static str);
pub(super) type Places = Option<Vec<(String, bool)>>;
pub(super) struct RootProtections {
    pub(super) plain: Places,
    pub(super) folded: Places,
    pub(super) root_folds: bool,
}
thread_local! {
    pub(super) static ROOT_PROTECTION_CACHE: std::cell::RefCell<Option<(RootKey, Option<RootProtections>)>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn root_protections(root: &str, home: Option<&str>) -> Option<RootProtections> {
    let root_cmp = comparable(root);
    if holds_a_home(&root_cmp, home) || protection_or_ancestor_covers(Spelled::of(root).as_str()) {
        return None;
    }
    let root_folded = fold_for_protection(&root_cmp, FoldKind::SystemLinks);
    let home_folded = home.map(|h| fold_for_protection(h, FoldKind::SystemLinks).into_owned());
    let root_folds = root_folded.as_ref() != root_cmp;
    let plain = places_the_root_meets(&root_cmp, home);
    let folded = if root_folds || home_folded.as_deref() != home {
        places_the_root_meets(&root_folded, home_folded.as_deref())
    } else {
        plain.clone()
    };
    Some(RootProtections { plain, folded, root_folds })
}

fn places_the_root_meets(root_cmp: &str, home: Option<&str>) -> Places {
    let mut places = Vec::new();
    for node in REGIONS.nodes.iter().filter(|n| n.applies_here() && role_is_protective(&n.role)) {
        let Some((place, sub)) = fixed_place(&node.matcher) else { continue };
        #[cfg(test)]
        REGION_SCANS.with(|c| c.set(c.get().saturating_add(1)));
        let (place, subtree) = match (place.strip_prefix('~'), home) {
            (Some(rest), Some(h)) => (comparable(&format!("{h}{rest}")), sub || node.role.frozen == Frozen::Rebind),
            (Some(_), None) => return None,
            (None, _) => (comparable(&place), sub || node.role.frozen == Frozen::Rebind),
        };
        if under(&place, root_cmp) || (subtree && under(root_cmp, &place)) {
            places.push((place, subtree));
        }
    }
    Some(places)
}

pub(super) fn covers_path(places: Option<&[(String, bool)]>, path: &str) -> bool {
    places.is_none_or(|places| places.iter().any(|(place, subtree)| (*subtree && under(path, place)) || under(place, path)))
}
