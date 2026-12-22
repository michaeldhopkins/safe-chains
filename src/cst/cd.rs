//! Where a statement-level `cd` takes the shell, for cwd tracking.
//!
//! bash looks a relative name up in CDPATH before the working directory, unless it starts with `/`,
//! `.` or `..`, so once CDPATH may be set `cd tools` can land anywhere a CDPATH entry holds a `tools`.
//! Such a target is left unresolved, and the caller then treats the working directory as unknown.
//! CDPATH counts as set when the command line sets it, or when the environment safe-chains itself
//! runs in holds it, which is often the shell the agent runs commands in. zsh also reads the
//! lowercase array `cdpath`, tied to it.

use super::{Cmd, Pipeline, Script, SimpleCmd, Word, WordPart};

thread_local! {
    static CDABLE_VARS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) struct CdableVarsGuard(bool);

impl Drop for CdableVarsGuard {
    fn drop(&mut self) {
        CDABLE_VARS.with(|cell| cell.set(self.0));
    }
}

pub(crate) fn enter_cdable_vars(script: &Script) -> CdableVarsGuard {
    let on = names_cdable_vars(&script.to_string()) || script.any_simple(&mut simple_sets_cdable_vars);
    CDABLE_VARS.with(|cell| CdableVarsGuard(cell.replace(cell.get() || on)))
}

fn names_cdable_vars(text: &str) -> bool {
    let folded: String = text.chars().filter(|c| *c != '_').map(|c| c.to_ascii_lowercase()).collect();
    folded.contains("cdablevars")
}

fn simple_sets_cdable_vars(s: &SimpleCmd) -> bool {
    let expanded: Vec<String> = s.words.iter().flat_map(Word::expand).collect();
    if s.env.iter().any(|(name, _)| names_cdable_vars(name)) || expanded.iter().any(|w| names_cdable_vars(w)) {
        return true;
    }
    const PREFIXES: &[&str] = &["builtin", "command", "time", "-p", "--", "exec", "noglob", "nocorrect", "-"];
    let Some(at) = expanded.iter().position(|w| !PREFIXES.contains(&w.as_str())) else {
        return false;
    };
    let cmd = expanded[at].rsplit('/').next().unwrap_or(&expanded[at]);
    if !matches!(cmd, "set" | "setopt" | "unsetopt" | "shopt") {
        return false;
    }
    if s.words.iter().any(|w| plain_literal(w).is_none()) {
        return true;
    }
    expanded[at + 1..]
        .iter()
        .any(|w| w.starts_with('-') && !w.starts_with("--") && w[1..].contains('T'))
}

fn plain_literal(word: &Word) -> Option<String> {
    if word.0.is_empty() {
        return None;
    }
    let mut out = String::new();
    for part in &word.0 {
        let WordPart::Lit(s) = part else {
            return None;
        };
        out.push_str(s);
    }
    if out.contains(['$', '*', '?', '[', ']', '{', '}', '`', '\\'])
        || out.contains("__SAFE_CHAINS_")
        || super::opaque::glob::word_has_extended_glob(word)
    {
        return None;
    }
    (word.expand().as_slice() == [out.as_str()]).then_some(out)
}

pub(super) fn shadows_cd_or_time(name: &str) -> bool {
    matches!(name, "cd" | "time" | "pushd" | "popd")
}

pub(super) fn cd_target(pipeline: &Pipeline) -> Option<(String, bool)> {
    let [Cmd::Simple(s)] = pipeline.commands.as_slice() else {
        return None;
    };
    if !s.env.is_empty() || !s.redirs.is_empty() || super::functions::any_defined() {
        return None;
    }
    let [cmd, target] = s.words.as_slice() else {
        return None;
    };
    if plain_literal(cmd).as_deref() != Some("cd") {
        return None;
    }
    let target = pwd_spelling(target).or_else(|| plain_literal(target))?;
    if target.starts_with('-') || (target.starts_with('~') && target != "~" && !target.starts_with("~/")) {
        return None;
    }
    (!searches_cdpath(&target, cdpath_in_scope() || CDABLE_VARS.with(std::cell::Cell::get))).then_some((target, false))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum CwdEffect {
    #[default]
    Stay,
    Move,
    ExtendedGlob,
}

impl CwdEffect {
    pub(super) fn record_shadow(&mut self, name: &str) {
        if shadows_cd_or_time(name) {
            *self = (*self).max(Self::Move);
        }
    }
}

pub(super) fn worst_effects() -> super::check::ShellEffects {
    super::check::ShellEffects { cwd: CwdEffect::ExtendedGlob, ..Default::default() }
}

pub(super) fn record_cwd_effect(simple: &super::SimpleCmd, out: &mut CwdEffect) -> bool {
    let effect = cwd_effect(simple);
    if effect == CwdEffect::Stay {
        return false;
    }
    *out = (*out).max(effect);
    true
}

pub(super) fn promote_for_cwd(items: &[Word], before: CwdEffect, out: &mut CwdEffect) {
    if *out > before && items.iter().any(super::opaque::glob::word_has_extended_glob) {
        *out = CwdEffect::ExtendedGlob;
    }
}

pub(super) fn cwd_effect(simple: &super::SimpleCmd) -> CwdEffect {
    let mut idx = 0;
    while let Some(word) = simple.words.get(idx) {
        let mut expanded = word.expand();
        let evaluated = word.eval();
        let braced = expanded.as_slice() != [evaluated.as_str()];
        if !expanded.contains(&evaluated) {
            expanded.push(evaluated);
        }
        if expanded.iter().any(|w| {
            let base = w.rsplit('/').next().unwrap_or(w);
            matches!(base, "cd" | "pushd" | "popd")
                || ((idx > 0 || braced) && super::functions::ever_defined(base))
                || (base == "time" && (super::functions::names_a_function("time") || super::functions::ever_defined("time")))
                || w.contains(['$', '*', '?'])
                || (w.contains('[') && w.contains(']'))
                || w.contains("__SAFE_CHAINS_")
        }) || super::opaque::glob::word_has_extended_glob(word)
        {
            return if simple.words[idx + 1..].iter().any(super::opaque::glob::word_has_extended_glob) {
                CwdEffect::ExtendedGlob
            } else {
                CwdEffect::Move
            };
        }
        if expanded.iter().any(|w| matches!(w.rsplit('/').next().unwrap_or(w), "alias" | "hash")) {
            let aliases_cd = simple.words[idx + 1..].iter().any(|arg| {
                let v = arg.eval();
                v.contains('=') || v.contains("cd") || v.contains("time") || v.contains("pushd") || v.contains("popd")
            });
            return if aliases_cd { CwdEffect::Move } else { CwdEffect::Stay };
        }
        let is_wrapper = expanded
            .iter()
            .any(|w| matches!(w.rsplit('/').next().unwrap_or(w), "time" | "command" | "builtin" | "env"));
        if !is_wrapper {
            return CwdEffect::Stay;
        }
        idx += 1;
        while let Some(next) = simple.words.get(idx) {
            if next.expand().iter().any(|w| super::functions::ever_defined(w)) {
                return CwdEffect::Move;
            }
            let text = next.eval();
            if text == "--" {
                idx += 1;
                break;
            }
            if text.starts_with('-') || text.contains('=') {
                idx += 1;
            } else {
                break;
            }
        }
    }
    CwdEffect::Stay
}

fn pwd_spelling(word: &Word) -> Option<String> {
    let text = expandable_text(word)?;
    let mapped = map_pwd(&text)?;
    (crate::pathctx::expand_vars(&text, false).as_ref() == text).then_some(mapped)
}

fn expandable_text(word: &Word) -> Option<String> {
    let mut out = String::new();
    expandable_into(word, &mut out)?;
    Some(out)
}

fn expandable_into(word: &Word, out: &mut String) -> Option<()> {
    for part in &word.0 {
        match part {
            WordPart::Lit(s) => out.push_str(s),
            WordPart::DQuote(inner) => expandable_into(inner, out)?,
            _ => return None,
        }
    }
    Some(())
}

fn map_pwd(dir: &str) -> Option<String> {
    for (var, as_path) in [("$PWD", "."), ("${PWD}", ".")] {
        if let Some(rest) = dir.strip_prefix(var)
            && (rest.is_empty() || rest.starts_with('/'))
            && !rest.contains(['$', '*', '?', '[', ']', '{', '}', '`', '\\'])
            && !rest.contains("__SAFE_CHAINS_")
        {
            return Some(format!("{as_path}{rest}"));
        }
    }
    None
}

fn cdpath_in_scope() -> bool {
    crate::pathctx::expand_vars("$CDPATH", false) != "$CDPATH"
        || crate::pathctx::expand_vars("$cdpath", false) != "$cdpath"
        || std::env::var_os("CDPATH").is_some_and(|v| !v.is_empty())
}

fn searches_cdpath(target: &str, cdpath_set: bool) -> bool {
    let anchored =
        target.starts_with(['/', '~']) || target == "." || target == ".." || target.starts_with("./") || target.starts_with("../");
    cdpath_set && !anchored
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn cdpath_redirects_only_an_unanchored_name(name in "[a-z][a-z0-9_.-]{0,8}", prefix in prop::sample::select(vec!["", "/", "~/", "./", "../"])) {
            let target = format!("{prefix}{name}");
            prop_assert!(!searches_cdpath(&target, false), "{target} without CDPATH");
            prop_assert_eq!(searches_cdpath(&target, true), prefix.is_empty(), "{}", target);
        }

        #[test]
        fn set_minus_t_turns_on_cdable_vars_for_unanchored_cd(
            pre in prop::sample::select(vec!["", "e", "eu"]),
            post in prop::sample::select(vec!["", "u", "o pipefail"]),
            target in "[a-z][a-z0-9]{0,6}",
            anchored in prop::sample::select(vec!["./", "../", "/tmp/"]),
        ) {
            let unanchored_cmd = format!("set -{pre}T{post}; cd {target}");
            let script = crate::cst::parse(&unanchored_cmd).expect("parse");
            let _guard = enter_cdable_vars(&script);
            let Cmd::Simple(_) = &script.0[1].pipeline.commands[0] else {
                panic!("expected simple cd");
            };
            prop_assert!(cd_target(&script.0[1].pipeline).is_none(), "{unanchored_cmd}");

            let anchored_cmd = format!("set -{pre}T{post}; cd {anchored}{target}");
            let anchored_script = crate::cst::parse(&anchored_cmd).expect("parse");
            prop_assert!(cd_target(&anchored_script.0[1].pipeline).is_some(), "{anchored_cmd}");
        }
    }

    #[test]
    fn the_dot_directories_never_search_cdpath() {
        for target in [".", "..", "./", "../x"] {
            assert!(!searches_cdpath(target, true), "{target}");
        }
        assert!(searches_cdpath("$X", true), "an unexpanded target fails closed");
    }
}
