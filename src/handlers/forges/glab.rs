//! GitLab CLI dispatch. All flag-policy data and sub × action
//! allowlists live in `commands/forges/glab.toml`. The handler is the
//! matrix routing logic plus the always-safe-bare-subs check and
//! delegation to gh's API sub-handler for `glab api`.
use crate::parse::Token;
use crate::registry;
use crate::verdict::Verdict;

pub fn is_safe_glab(tokens: &[Token]) -> Verdict {
    if tokens.len() < 2 {
        return Verdict::Denied;
    }
    if let Some(v @ Verdict::Allowed(_)) = registry::try_fallback_grammar("glab", tokens) {
        return v;
    }
    if let Some(v) = registry::try_sub_dispatch("glab", tokens) {
        return v;
    }
    registry::try_matrix_dispatch("glab", tokens).unwrap_or(Verdict::Denied)
}

#[cfg(test)]
pub(super) const REGISTRY: &[crate::handlers::CommandEntry] = &[crate::handlers::CommandEntry::Paths {
    cmd: "glab",
    bare_ok: false,
    paths: &[
        "glab mr list", "glab mr view 123", "glab mr diff 123", "glab issue list", "glab issue view 456", "glab ci list", "glab ci status",
        "glab release list", "glab label list", "glab milestone list", "glab snippet view 1", "glab variable list", "glab repo list",
        "glab repo view owner/repo", "glab cluster list", "glab deploy-key list", "glab gpg-key list", "glab incident list",
        "glab iteration list", "glab schedule list", "glab ssh-key list", "glab stack list", "glab auth status",
        "glab api projects/1/merge_requests",
    ],
}];

#[cfg(test)]
mod tests {
    use crate::is_safe_command;

    fn check(cmd: &str) -> bool {
        is_safe_command(cmd)
    }

    safe! {
        glab_mr_list: "glab mr list",
        glab_mr_list_state: "glab mr list --state opened",
        glab_mr_list_author: "glab mr list --author user",
        glab_mr_list_label: "glab mr list --label bug",
        glab_mr_list_output: "glab mr list --output json",
        glab_mr_view: "glab mr view 123",
        glab_mr_view_comments: "glab mr view 123 --comments",
        glab_mr_diff: "glab mr diff 123",
        glab_mr_diff_color: "glab mr diff 123 --color always",
        glab_mr_diff_raw: "glab mr diff 123 --raw",
        glab_issue_list: "glab issue list",
        glab_issue_list_state: "glab issue list --state opened",
        glab_issue_view: "glab issue view 456",
        glab_ci_status: "glab ci status",
        glab_ci_list: "glab ci list",
        glab_release_list: "glab release list",
        glab_label_list: "glab label list",
        glab_milestone_list: "glab milestone list",
        glab_snippet_view: "glab snippet view 1",
        glab_variable_list: "glab variable list",
        glab_auth_status: "glab auth status",
        glab_version: "glab --version",
        glab_version_subcommand: "glab version",
        glab_check_update: "glab check-update",
        glab_api_get_implicit: "glab api projects/1/merge_requests",
        glab_api_explicit_get: "glab api projects/1/issues -X GET",
        glab_mr_list_assignee_short: "glab mr list -a alice",
        glab_mr_list_assignee_short_eq: "glab mr list -a=alice",
        glab_mr_list_assignee_short_glued: "glab mr list -axxx",
        glab_mr_list_group_short: "glab mr list -g mygroup",
        glab_mr_list_group_short_eq: "glab mr list -g=mygroup",
        glab_mr_list_group_short_glued: "glab mr list -gxxx",
        glab_issue_list_assignee_short: "glab issue list -a alice",
        glab_ci_list_updated_after_short: "glab ci list -a 2026-01-01",
        glab_ci_list_updated_after_relative_short: "glab ci list -a -7d",
        glab_repo_list_all_short: "glab repo list -a",
        glab_repo_list_mine_short: "glab repo list -m",
        glab_repo_list_group_short: "glab repo list -g mygroup",
        glab_repo_list_group_short_glued: "glab repo list -gxxx",
        glab_mr_view_page_short: "glab mr view 123 -p 2",
        glab_mr_view_page_short_eq: "glab mr view 123 -p=2",
        glab_mr_view_page_short_glued: "glab mr view 123 -p2",
        glab_ci_view_pipelineid_short: "glab ci view -p 12345",
    }

    denied! {
        glab_api_post_denied: "glab api projects/1/issues -X POST",
        glab_api_field_denied: "glab api projects/1/issues -f title=x",
        glab_version_with_extra_denied: "glab version --extra",
        glab_check_update_with_extra_denied: "glab check-update --extra",
        glab_repo_list_a_with_unknown_flag_denied: "glab repo list -a --web",
        glab_repo_list_a_with_value_denied: "glab repo list -a alice",
        glab_repo_list_a_eq_denied: "glab repo list -a=alice",
        glab_repo_list_a_glued_denied: "glab repo list -axxx",
        glab_repo_list_a_negative_denied: "glab repo list -a -1",
        glab_repo_list_m_with_unknown_flag_denied: "glab repo list -m --web",
        glab_repo_list_m_with_value_denied: "glab repo list -m v1",
        glab_repo_list_m_eq_denied: "glab repo list -m=v1",
        glab_repo_list_m_glued_denied: "glab repo list -mxxx",
        glab_repo_list_m_negative_denied: "glab repo list -m -1",
    }

    #[test]
    fn handler_policy_short_flag_arities_are_disjoint() {
        let toks = |words: &[&str]| words.iter().map(|w| crate::parse::Token::from_test(w)).collect::<Vec<_>>();
        let strict = crate::policy::FlagTolerance::strict();

        let (list_s, list_v) = crate::registry::handler_policy_flag_sets("glab", "list").expect("glab list policy");
        for flag in ["-a", "-g"] {
            assert!(!list_s.iter().any(|f| f == flag), "glab list must not declare {flag} standalone");
            assert!(list_v.iter().any(|f| f == flag), "glab list must declare {flag} valued");
            assert_eq!(crate::policy::count_positionals(&toks(&["list", flag, "val"]), list_s, list_v, strict), Some(0));
            assert_eq!(crate::policy::count_positionals(&toks(&["list", &format!("{flag}xxx")]), list_s, list_v, strict), Some(0));
        }

        let (view_s, view_v) = crate::registry::handler_policy_flag_sets("glab", "view").expect("glab view policy");
        assert!(!view_s.iter().any(|f| f == "-p"), "glab view must not declare -p standalone");
        assert!(view_v.iter().any(|f| f == "-p"), "glab view must declare -p valued");
        assert_eq!(crate::policy::count_positionals(&toks(&["view", "123", "-p", "2"]), view_s, view_v, strict), Some(1));
        assert_eq!(crate::policy::count_positionals(&toks(&["view", "123", "-p2"]), view_s, view_v, strict), Some(1));

        let (repo_s, repo_v) = crate::registry::handler_policy_flag_sets("glab", "repo_list").expect("glab repo_list policy");
        for flag in ["-a", "-m"] {
            assert!(repo_s.iter().any(|f| f == flag), "glab repo_list must declare {flag} standalone");
            assert!(!repo_v.iter().any(|f| f == flag), "glab repo_list must not declare {flag} valued");
            assert_eq!(crate::policy::count_positionals(&toks(&["list", flag, "val"]), repo_s, repo_v, strict), Some(1));
        }
        assert!(!repo_s.iter().any(|f| f == "-g"), "glab repo_list must not declare -g standalone");
        assert!(repo_v.iter().any(|f| f == "-g"), "glab repo_list must declare -g valued");
    }

    #[test]
    fn short_option_arities_match_glab_per_subcommand() {
        for parent in ["mr", "issue", "incident", "ci"] {
            for form in ["-a val", "-a=val", "-axxx", "-a -7d"] {
                assert!(check(&format!("glab {parent} list {form}")), "{form} must allow on {parent} list");
            }
            assert!(!check(&format!("glab {parent} list -a --web")), "-a --web must deny on {parent} list");
        }
        for parent in ["mr", "issue", "incident", "iteration", "label", "repo", "variable"] {
            for form in ["-g grp", "-g=grp", "-gxxx"] {
                assert!(check(&format!("glab {parent} list {form}")), "{form} must allow on {parent} list");
            }
            assert!(!check(&format!("glab {parent} list -g --web")), "-g --web must deny on {parent} list");
        }
        for parent in ["mr", "issue", "incident", "ci"] {
            for form in ["-p 2", "-p=2", "-p2"] {
                assert!(check(&format!("glab {parent} view 123 {form}")), "{form} must allow on {parent} view");
            }
            assert!(!check(&format!("glab {parent} view 123 -p --web")), "-p --web must deny on {parent} view");
        }
        for flag in ["-a", "-m"] {
            assert!(check(&format!("glab repo list {flag}")), "{flag} must allow bare on repo list");
            for bad in [format!("{flag} --web"), format!("{flag}=val"), format!("{flag} val"), format!("{flag}xxx"), format!("{flag} -1")] {
                assert!(!check(&format!("glab repo list {bad}")), "{bad} must deny on repo list");
            }
        }
    }
}
