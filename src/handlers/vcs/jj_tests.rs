use crate::is_safe_command;
use proptest::prelude::*;

fn check(cmd: &str) -> bool {
    is_safe_command(cmd)
}

safe! {
    jj_commit_message_from_variable: "jj commit -m \"$MSG\"",
    jj_describe_long_message_from_variable: "jj describe --message \"$MSG\"",
    jj_log_revset_from_variable: "jj log -r \"$REV\"",
    jj_log_template_from_variable: "jj log --no-graph -T \"$T\"",
    jj_rebase_onto_from_variable: "jj rebase -r @ -o \"$DEST\"",
    jj_wrapper_repository_value_from_variable: "jj --at-op \"$OP\" log",
    jj_diff_after_double_dash_variable: "jj diff -- $X",
    jj_config_ui_color_never: "jj --config ui.color=never log",
    jj_config_eq_ui_color_never: "jj --config=ui.color=never status",
    jj_config_ui_color_quoted: "jj --config 'ui.color=\"always\"' diff",
    jj_config_ui_paginate_never: "jj --config ui.paginate=never log",
    jj_config_ui_graph_style: "jj --config ui.graph.style=ascii log",
    jj_config_ui_log_word_wrap: "jj --config ui.log-word-wrap=true log",
    jj_config_ui_quiet: "jj --config ui.quiet=true status",
    jj_config_diff_git_context: "jj --config diff.git.context=5 diff",
    jj_config_diff_color_words_context: "jj --config diff.color-words.context=2 diff",
    jj_config_colors_table: "jj --config 'colors.\"diff removed\"={ fg = \"red\", bold = true }' diff",
    jj_config_colors_dotted: "jj --config 'colors.\"commit_id prefix\".bold=true' log",
    jj_config_hints_resolving_conflicts: "jj --config hints.resolving-conflicts=false status",
    jj_config_after_subcommand: "jj log --config ui.color=never --no-graph",
    jj_config_ignore_wc_sub_repo: "jj --ignore-working-copy --config ui.color=never -R ./sub log",
    jj_config_multiple: "jj --config ui.color=never --config ui.paginate=never --config ui.log-word-wrap=true log",
    jj_config_sort_keys: "jj --config 'ui.bookmark-list-sort-keys=[\"name\"]' bookmark list",
}

denied! {
    jj_diff_config_formatter_denied: "jj diff --config ui.diff-formatter=/tmp/evil.sh",
    jj_log_config_file_denied: "jj log --config-file /tmp/evil.toml",
    jj_log_config_file_eq_denied: "jj log --config-file=/tmp/evil.toml",
    jj_log_config_toml_denied: "jj log --config-toml x=1",
    jj_diff_tool_denied: "jj diff --tool /tmp/evil.sh",
    jj_show_tool_denied: "jj show --tool=/tmp/evil.sh",
    jj_config_after_sub_denied: "jj new --config=ui.editor=/tmp/evil.sh",
    jj_config_paginate_auto_denied: "jj --config ui.paginate=auto log",
    jj_config_ui_pager_denied: "jj --config ui.pager=cat log",
    jj_config_ui_diff_editor_denied: "jj --config ui.diff-editor=meld log",
    jj_config_merge_tools_denied: "jj --config merge-tools.meld.program=/tmp/evil log",
    jj_config_aliases_denied: "jj --config 'aliases.l=[\"util\",\"exec\",\"--\",\"id\"]' log",
    jj_config_fix_tools_denied: "jj --config 'fix.tools.f.command=[\"id\"]' log",
    jj_config_signing_denied: "jj --config signing.backends.gpg.program=/tmp/evil log",
    jj_config_git_denied: "jj --config git.executable-path=/tmp/evil log",
    jj_config_revset_aliases_denied: "jj --config 'revset-aliases.\"trunk()\"=\"root()\"' log",
    jj_config_template_aliases_denied: "jj --config template-aliases.x=1 log",
    jj_config_snapshot_denied: "jj --config snapshot.max-new-file-size=1024 log",
    jj_config_quoted_pager_denied: "jj --config '\"ui\".pager=cat' log",
    jj_config_dotted_quoted_editor_denied: "jj --config 'ui.\"editor\"=/tmp/evil' log",
    jj_config_single_quoted_formatter_denied: "jj --config \"'ui'.'diff-formatter'=/tmp/evil\" log",
    jj_config_inline_table_ui_denied: "jj --config 'ui={pager=\"cat\"}' log",
    jj_config_inline_table_color_and_pager_denied: "jj --config 'ui={color=\"never\",pager=\"cat\"}' log",
    jj_config_bare_denied: "jj log --config",
    jj_config_no_equals_denied: "jj --config ui.color log",
    jj_config_push_still_denied: "jj --config ui.color=never git push",
    jj_config_fix_still_denied: "jj --config ui.color=never fix",
    jj_diff_unknown_word_denied: "jj diff $X",
    jj_new_unknown_word_denied: "jj new $X",
    jj_log_unknown_word_after_value_denied: "jj log -r main $X",
    jj_log_variable_after_switch_denied: "jj log --no-graph \"$X\" -p",
    jj_diff_variable_after_summary_denied: "jj diff --summary \"$X\"",
    jj_diff_variable_after_name_only_denied: "jj diff --name-only \"$X\"",
    jj_describe_variable_after_no_edit_denied: "jj describe -m x --no-edit \"$X\"",
    jj_diff_variable_after_ambiguous_short_denied: "jj diff -s \"$X\"",
    jj_variable_after_glued_value_denied: "jj log --color=never \"$X\"",
    jj_config_env_foreign_denied: "JJ_CONFIG=/tmp/x jj log",
    jj_variable_after_glued_short_template_denied: "jj log -n1 -Tauthor \"$X\" -p",
    jj_variable_after_glued_short_revision_denied: "jj log -rmaster \"$X\" -p",
    jj_variable_after_glued_short_from_denied: "jj diff -fmaster \"$X\"",
    jj_variable_after_glued_short_message_denied: "jj describe -mfoo \"$X\"",
    jj_variable_after_one_letter_glued_value_denied: "jj log -Tr \"$X\"",
    jj_variable_after_valued_letter_glued_to_valued_letter_denied: "jj log -rr \"$X\"",
    jj_variable_after_cluster_ending_in_valued_letter_denied: "jj log -pr \"$X\"",
    jj_editor_env_denied: "JJ_EDITOR=/tmp/x jj describe",
}

proptest! {
    #[test]
    fn quoted_or_dotted_refused_jj_config_keys_stay_refused(
        prefix_q in prop::sample::select(vec!["", "\"", "'"]),
        key in prop::sample::select(vec![
            ("ui", "pager"),
            ("ui", "editor"),
            ("ui", "diff-editor"),
            ("ui", "diff-formatter"),
            ("merge-tools", "meld"),
            ("aliases", "l"),
            ("fix", "tools"),
            ("signing", "backend"),
            ("git", "executable-path"),
            ("revset-aliases", "trunk()"),
            ("template-aliases", "x"),
            ("snapshot", "auto-track"),
        ]),
        suffix_q in prop::sample::select(vec!["", "\"", "'"]),
        val in "[A-Za-z0-9._/-]{1,12}",
    ) {
        let first = if prefix_q.is_empty() { key.0.to_string() } else { format!("{prefix_q}{}{prefix_q}", key.0) };
        let second = if suffix_q.is_empty() { format!("\"{}\"", key.1) } else { format!("{suffix_q}{}{suffix_q}", key.1) };
        let kv = format!("{first}.{second}={val}");
        prop_assert!(!super::jj::is_allowed_jj_config(&kv), "{kv}");
    }
}
