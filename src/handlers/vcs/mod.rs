pub(crate) mod git;
pub(crate) mod git_config;
pub(crate) mod jj;
#[cfg(test)]
mod jj_tests;

use crate::parse::Token;
use crate::verdict::Verdict;

pub(crate) fn dispatch(cmd: &str, tokens: &[Token]) -> Option<Verdict> {
    match cmd {
        "git" => Some(git::is_safe_git(tokens)),
        "jj" => Some(jj::is_safe_jj(tokens)),
        _ => None,
    }
}

pub fn command_docs() -> Vec<crate::docs::CommandDoc> {
    Vec::new()
}
