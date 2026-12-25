use super::check::ShellEffects;
use super::{ListOp, Stmt};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Cwd {
    pub(super) path: Option<String>,
    pub(super) extended_glob: bool,
}

impl Cwd {
    pub(super) fn enter(&self) -> crate::pathctx::Guard {
        crate::pathctx::enter_cwd_with_glob(self.path.clone(), self.extended_glob)
    }

    pub(super) fn run<T>(&self, f: impl FnOnce() -> T) -> T {
        let _cwd = self.enter();
        f()
    }

    fn unresolved(extended_glob: bool) -> Self {
        Self { path: Some(crate::pathctx::UNRESOLVED_CWD.to_string()), extended_glob }
    }
}

const MAX_CANDIDATE_CWDS: usize = 4;
const EXTRA_START_WORK: u32 = 8;

fn union(parts: &[&[Cwd]]) -> Vec<Cwd> {
    let mut out: Vec<Cwd> = Vec::new();
    for cwd in parts.iter().flat_map(|p| p.iter()) {
        if let Some(existing) = out.iter_mut().find(|existing| existing.path == cwd.path) {
            existing.extended_glob |= cwd.extended_glob;
        } else {
            out.push(cwd.clone());
        }
    }
    if out.len() > MAX_CANDIDATE_CWDS {
        out = vec![Cwd::unresolved(out.iter().any(|cwd| cwd.extended_glob))];
    }
    out
}

pub(super) struct CwdFlow {
    pub(super) ok: Vec<Cwd>,
    pub(super) fail: Vec<Cwd>,
}

impl CwdFlow {
    pub(super) fn begin(path: Option<String>) -> CwdFlow {
        let cwd = Cwd { path, extended_glob: false };
        CwdFlow { ok: vec![cwd.clone()], fail: vec![cwd] }
    }

    pub(super) fn start(&self, previous: Option<ListOp>, ran_in: &[Cwd]) -> Vec<Cwd> {
        let starts = self.starts(previous, ran_in);
        if starts.len() > 1 && !super::check::charge_classify_work(EXTRA_START_WORK) {
            return vec![Cwd::unresolved(starts.iter().any(|cwd| cwd.extended_glob))];
        }
        starts
    }

    fn starts(&self, previous: Option<ListOp>, ran_in: &[Cwd]) -> Vec<Cwd> {
        match previous {
            Some(ListOp::And) => self.ok.clone(),
            Some(ListOp::Or) => self.fail.clone(),
            Some(ListOp::Amp) => union(&[&self.ok, &self.fail, ran_in]),
            Some(ListOp::Semi) | None => union(&[&self.ok, &self.fail]),
        }
    }

    pub(super) fn then(self, previous: Option<ListOp>, own: CwdFlow) -> CwdFlow {
        match previous {
            Some(ListOp::And) => CwdFlow { fail: union(&[&self.fail, &own.fail]), ok: own.ok },
            Some(ListOp::Or) => CwdFlow { ok: union(&[&self.ok, &own.ok]), fail: own.fail },
            _ => own,
        }
    }
}

pub(super) fn statement_flow(stmt: &Stmt, effects: &ShellEffects, starts: &[Cwd]) -> CwdFlow {
    let flow = unnegated_flow(stmt, effects, starts);
    if stmt.pipeline.bang { CwdFlow { ok: flow.fail, fail: flow.ok } } else { flow }
}

fn unnegated_flow(stmt: &Stmt, effects: &ShellEffects, starts: &[Cwd]) -> CwdFlow {
    let mut moved = false;
    let mut landed: Vec<Cwd> = Vec::new();
    for cwd in starts {
        let _cwd = cwd.enter();
        if let Some((target, physical)) = super::cd::cd_target(&stmt.pipeline) {
            moved = true;
            match crate::pathctx::join_cwd_candidates(cwd.path.as_deref(), &target, physical) {
                Some(dirs) if !dirs.is_empty() => {
                    for dir in dirs {
                        let unresolved = dir == crate::pathctx::UNRESOLVED_CWD;
                        landed.push(Cwd { path: Some(dir), extended_glob: cwd.extended_glob && unresolved });
                    }
                }
                _ => landed.push(Cwd { path: Some(crate::pathctx::UNRESOLVED_CWD.to_string()), extended_glob: cwd.extended_glob }),
            }
        }
    }
    if moved {
        return CwdFlow { ok: union(&[&landed]), fail: starts.to_vec() };
    }
    if effects.cwd != super::cd::CwdEffect::Stay {
        let unresolved = [Cwd::unresolved(effects.cwd == super::cd::CwdEffect::ExtendedGlob)];
        let anywhere = union(&[&unresolved, starts]);
        return CwdFlow { ok: anywhere.clone(), fail: anywhere };
    }
    CwdFlow { ok: starts.to_vec(), fail: starts.to_vec() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn cwd() -> impl Strategy<Value = Cwd> {
        prop_oneof![Just(None), "[a-c]{1,2}".prop_map(|name| Some(format!("/{name}")))].prop_map(|path| Cwd { path, extended_glob: false })
    }

    proptest! {
        #[test]
        fn a_union_keeps_every_folder_or_collapses_to_unknown(a in prop::collection::vec(cwd(), 0..4), b in prop::collection::vec(cwd(), 0..4)) {
            let merged = union(&[&a, &b]);
            let unknown = vec![Cwd::unresolved(false)];
            if merged != unknown {
                prop_assert!(merged.len() <= MAX_CANDIDATE_CWDS);
                for cwd in a.iter().chain(b.iter()) {
                    prop_assert!(merged.contains(cwd));
                }
            }
        }

        #[test]
        fn exactly_the_cap_of_distinct_folders_is_kept_and_one_more_collapses(names in prop::collection::hash_set("[a-z]{1,3}", 0..8)) {
            let folders: Vec<Cwd> = names.iter().map(|name| Cwd { path: Some(format!("/{name}")), extended_glob: false }).collect();
            let merged = union(&[&folders]);
            if folders.len() <= MAX_CANDIDATE_CWDS {
                prop_assert_eq!(merged.len(), folders.len());
            } else {
                prop_assert_eq!(merged, vec![Cwd::unresolved(false)]);
            }
        }

        #[test]
        fn an_or_keeps_the_successes_of_both_sides_and_the_failures_of_the_last(a in prop::collection::vec(cwd(), 1..2), b in prop::collection::vec(cwd(), 1..2), c in prop::collection::vec(cwd(), 1..2), d in prop::collection::vec(cwd(), 1..2)) {
            let after = CwdFlow { ok: a.clone(), fail: b }.then(Some(ListOp::Or), CwdFlow { ok: c.clone(), fail: d.clone() });
            prop_assert_eq!(after.fail, d);
            for cwd in a.iter().chain(c.iter()) {
                prop_assert!(after.ok.contains(cwd));
            }
        }

        #[test]
        fn a_flow_after_an_or_starts_only_from_failures(a in prop::collection::vec(cwd(), 1..3), b in prop::collection::vec(cwd(), 1..2)) {
            let flow = CwdFlow { ok: a, fail: b.clone() };
            prop_assert_eq!(flow.start(Some(ListOp::Or), &[]), b);
        }
    }
}
