macro_rules! handler_module {
    ($($sub:ident),+ $(,)?) => {
        $(mod $sub;)+

        pub(crate) fn dispatch(cmd: &str, tokens: &[crate::parse::Token]) -> Option<crate::verdict::Verdict> {
            None$(.or_else(|| $sub::dispatch(cmd, tokens)))+
        }

        pub fn command_docs() -> Vec<crate::docs::CommandDoc> {
            let mut docs = Vec::new();
            $(docs.extend($sub::command_docs());)+
            docs
        }

        #[cfg(test)]
        pub(super) fn full_registry() -> Vec<&'static super::CommandEntry> {
            let mut v = Vec::new();
            $(v.extend($sub::REGISTRY);)+
            v
        }
    };
}

mod ancestor_code;
pub mod android;
mod cargo_doc_config;
mod cargo_runs_this;
pub(crate) mod compile;
pub mod coreutils;
pub mod df;
pub(crate) mod direct_script;
pub mod dotnet;
mod env_print;
pub mod fd;
mod followed_read;
pub mod forges;
mod func_export;
pub mod fuzzy;
pub mod hadolint;
pub mod interpreter;
pub mod jvm;
mod landing;
pub mod magick;
mod make_dirs;
mod make_text;
mod mise_global;
pub mod network;
pub mod node;
pub mod pandoc;
pub(crate) mod pattern_flags;
pub mod perl;
mod perl_load;
mod perl_regex;
pub mod php;
pub mod printf;
pub mod python;
mod response_files;
pub mod ruby;
pub mod safe_chains;
pub mod shell;
pub(crate) mod shell_text;
pub mod shellcheck;
#[cfg(test)]
mod signal_tests;
pub mod system;
pub mod tilt;
mod ulimit;
pub mod vcs;
pub mod wrappers;

use std::collections::HashMap;

use crate::parse::Token;
use crate::verdict::Verdict;

type HandlerFn = fn(&[Token]) -> Verdict;

pub fn custom_cmd_handlers() -> HashMap<&'static str, HandlerFn> {
    HashMap::from([
        ("gh", forges::gh::is_safe_gh as HandlerFn),
        ("bash", shell::is_safe_shell as HandlerFn),
        ("set", shell::is_safe_set as HandlerFn),
        ("zsh", shell::check_zsh as HandlerFn),
        ("glab", forges::glab::is_safe_glab as HandlerFn),
        ("interpreter", interpreter::check_interpreter as HandlerFn),
        ("magick", magick::is_safe_magick as HandlerFn),
        ("pandoc", pandoc::check_pandoc as HandlerFn),
        ("shellcheck", shellcheck::check_shellcheck as HandlerFn),
        ("hadolint", hadolint::check_hadolint as HandlerFn),
        ("awk", coreutils::awk::check_awk as HandlerFn),
        ("curl", network::is_safe_curl as HandlerFn),
        ("df", df::check_df as HandlerFn),
        ("fd", fd::check_fd as HandlerFn),
        ("php", php::is_safe_php as HandlerFn),
        ("open", system::open::check_open as HandlerFn),
        ("screen", system::screen::check_screen as HandlerFn),
        ("printf", printf::check_printf as HandlerFn),
        ("pytest", python::check_pytest as HandlerFn),
        ("rake", ruby::rake::check_rake as HandlerFn),
        ("ssh", system::ssh::check_ssh as HandlerFn),
        ("sysctl", system::sysctl::is_safe_sysctl as HandlerFn),
        ("safe_chains", safe_chains::check_safe_chains as HandlerFn),
        ("tilt", tilt::check_tilt as HandlerFn),
        ("ulimit", ulimit::check_ulimit as HandlerFn),
    ])
}

pub fn custom_sub_handlers() -> HashMap<&'static str, HandlerFn> {
    HashMap::from([
        ("bun_x", node::bun::check_bun_x as HandlerFn),
        ("bundle_config", ruby::bundle::check_bundle_config as HandlerFn),
        ("bundle_exec", ruby::bundle::check_bundle_exec as HandlerFn),
        ("gh_api", forges::gh::is_safe_gh_api as HandlerFn),
        ("git_config", vcs::git_config::check_git_config as HandlerFn),
        ("laravel_cache_clear", php::check_laravel_cache_clear as HandlerFn),
        ("plutil_convert", system::plutil::check_plutil_convert as HandlerFn),
        ("plutil_extract", system::plutil::check_plutil_extract as HandlerFn),
    ])
}

pub(crate) fn names_a_command(tokens: &[Token]) -> bool {
    tokens.first().is_some_and(|first| named_verdict(first.command_name(), tokens).is_some())
}

fn named_verdict(cmd: &str, tokens: &[Token]) -> Option<Verdict> {
    crate::registry::custom_dispatch(tokens).or_else(|| builtin_verdict(cmd, tokens))
}

/// The built-in reading of the line, with no entry asked.
pub(crate) fn builtin_verdict(cmd: &str, tokens: &[Token]) -> Option<Verdict> {
    shell::dispatch(cmd, tokens)
        .or_else(|| wrappers::dispatch(cmd, tokens))
        .or_else(|| node::dispatch(cmd, tokens))
        .or_else(|| jvm::dispatch(cmd, tokens))
        .or_else(|| android::dispatch(cmd, tokens))
        .or_else(|| system::dispatch(cmd, tokens))
        .or_else(|| perl::dispatch(cmd, tokens))
        .or_else(|| coreutils::dispatch(cmd, tokens))
        .or_else(|| fuzzy::dispatch(cmd, tokens))
        .or_else(|| vcs::dispatch(cmd, tokens))
        .or_else(|| crate::registry::toml_dispatch(tokens))
}

pub fn dispatch(tokens: &[Token]) -> Verdict {
    crate::registry::optional_word::judge(tokens, dispatch_leaf)
}

pub(crate) fn dispatch_leaf(tokens: &[Token]) -> Verdict {
    let cmd = crate::engine::resolve::invocation_name(&tokens[0]);
    let verdict = named_verdict(cmd, tokens).unwrap_or(Verdict::Denied);
    // Cross-cutting path-operand gate (audit fix): a legacy content-reader/writer must not
    // read/write a sensitive path just because its own handler ignored the operand's locus.
    // Canonicalize through the alias map (`gtee` → `tee`) so a Homebrew g-alias hits the same
    // role table its base name does — otherwise the alias sails past this gate (`gtee /etc/x`).
    let name = crate::registry::name_of(&tokens[0]);
    if verdict.is_allowed()
        && (crate::pathgate::should_deny(name, tokens)
            || crate::registry::custom_dispatch(tokens).is_some() && crate::pathgate::opened_path_denied(name, tokens))
    {
        return Verdict::Denied;
    }
    if verdict.is_allowed() && crate::envvars::cleared_env_refuses(crate::registry::canonical_name(cmd), tokens, verdict) {
        return Verdict::Denied;
    }
    if verdict.is_allowed() && refuses_its_arguments(tokens, verdict) {
        return Verdict::Denied;
    }
    verdict
}

/// Whether `name` runs the words after `--` and they are not approved.
pub(crate) fn runs_unreviewed_after_a_separator(name: &str, tokens: &[Token]) -> bool {
    match name {
        "leaks" => runs_after_the_separator(tokens, &["--atExit", "-atExit"]),
        "gotestsum" => gotestsum_runs_unreviewed(tokens),
        _ => false,
    }
}

/// `leaks --atExit -- CMD` runs CMD.
fn runs_after_the_separator(tokens: &[Token], flags: &[&str]) -> bool {
    let Some(at) = tokens.iter().position(|t| flags.contains(&t.as_str())) else {
        return false;
    };
    let Some(rel) = tokens[at + 1..].iter().position(|t| *t == "--") else {
        return tokens[1..at].iter().any(|t| *t == "--");
    };
    let words = &tokens[at + 1 + rel + 1..];
    !words.is_empty() && !runs_approved(&[], words)
}

/// gotestsum hands the words after `--` to `go test`, or with `--raw-command` runs them.
fn gotestsum_runs_unreviewed(tokens: &[Token]) -> bool {
    let Some(end) = tokens.iter().position(|t| *t == "--") else {
        return false;
    };
    let raw = tokens[..end].iter().any(|t| *t == "--raw-command");
    let program: &[&str] = if raw { &[] } else { &["go", "test"] };
    let words = &tokens[end + 1..];
    !words.is_empty() && !runs_approved(program, words)
}

fn runs_approved(program: &[&str], words: &[Token]) -> bool {
    let line = shell_words::join(program.iter().copied().chain(words.iter().map(Token::as_str)));
    crate::argv_verdict(&line).is_allowed()
}

pub(crate) fn refuses_its_arguments(tokens: &[Token], verdict: Verdict) -> bool {
    // Every handler asks [`landing::substitution_refused`], which calls the one decision
    // [`crate::cst::eval::substituted_word_may_land`] for each word. A tagged substitution does
    // not contain the untagged placeholder and is left to its claim.
    if landing::substitution_refused(tokens) {
        return true;
    }
    let reads_only = || matches!(verdict, Verdict::Allowed(level) if level <= crate::verdict::SafetyLevel::SafeRead);
    let Some(first) = tokens.first() else {
        return false;
    };
    let canonical = crate::registry::canonical_name(first.command_name());
    let specific = match canonical {
        "cargo" => {
            safe_chains::cargo_run_reaches_a_rule_change(tokens)
                || cargo_doc_config::sets_unvetted_config(tokens)
                || ancestor_code::cargo_loads_config_out_of_sight()
        }
        "rails" => ancestor_code::rails_loads_a_binstub_out_of_sight() || ruby::rake::rails_settings_refused(tokens),
        "rspec" | "parallel_test" | "cucumber" => {
            !crate::pathctx::rails_env::settings_are_safe(&[], crate::pathctx::rails_env::RubySettingsMode::TestOrTestDb)
        }
        "chmod" => coreutils::chmod_mode::sets_an_id_bit(tokens),
        "mkdir" => coreutils::chmod_mode::mkdir_mode_sets_an_id_bit(tokens),
        "rsync" => {
            coreutils::chmod_mode::rsync_chmod_sets_an_id_bit(tokens)
                || coreutils::rsync_remote::refuses_its_remote_options(tokens)
                || coreutils::rsync_shell::names_a_program_to_run(tokens)
        }
        "git" => vcs::git::runs_in_a_repository_outside_the_project(tokens, reads_only()),
        name @ ("branchdiff" | "tig" | "hg" | "git-lfs" | "gitleaks" | "jj" | "jjpr") => {
            vcs::git::opens_a_repository_outside_the_project(name, tokens, reads_only())
        }
        "bundle" => ruby::gemfile::loads_a_gemfile_out_of_sight(tokens),
        "make" => {
            make_text::evaluates_text_from_the_line(tokens)
                || make_dirs::moves_its_folder_out_of_sight(tokens)
                || make_dirs::moves_into_an_unreviewed_folder(tokens)
        }
        "mise" => env_print::prints_the_environment(tokens) || mise_global::sets_an_audited_variable_globally(tokens),
        "export" | "declare" => {
            env_print::prints_the_environment(tokens)
                || func_export::exports_a_function(tokens)
                || func_export::defines_a_function_from_a_file(tokens)
        }
        "ps" => env_print::prints_the_environment(tokens),
        "envsubst" => env_print::envsubst_substitutes_a_secret(&tokens[1..]),
        "pax" => coreutils::archive_extract::extracts(tokens) || coreutils::stdin_names::reads_names_it_cannot_check(tokens),
        "cpio" => {
            coreutils::archive_extract::extracts(tokens)
                || coreutils::stdin_names::reads_names_it_cannot_check(tokens)
                || coreutils::archive_extract::opens_a_remote_archive(tokens)
        }
        "zip" => coreutils::stdin_names::reads_names_it_cannot_check(tokens),
        "ditto" | "xar" | "xip" | "ptar" | "ptargrep" | "7z" => coreutils::archive_extract::extracts(tokens),
        "man" | "apropos" | "manpath" => shell_text::man_evaluates_a_word(tokens),
        "zless" | "zmore" => shell_text::splits_a_flag(tokens) || shell_text::hands_flags_to_another_pager(tokens),
        "zcmp" | "bzcmp" => shell_text::splits_a_flag(tokens),
        "bash" | "sh" | "zsh" | "dash" | "ksh" => direct_script::runs_packaged_or_frozen(tokens),
        name => runs_unreviewed_after_a_separator(name, tokens),
    };
    specific
        || (response_files::hands_over_a_response_file(crate::registry::canonical_name(first.command_name()), tokens)
            && crate::cst::approved_by_an_entry(tokens).is_none())
        || followed_read::follows_a_secret(tokens)
}

pub fn handler_docs() -> Vec<crate::docs::CommandDoc> {
    let mut docs = Vec::new();
    docs.extend(node::command_docs());
    docs.extend(jvm::command_docs());
    docs.extend(android::command_docs());
    docs.extend(system::command_docs());
    docs.extend(coreutils::command_docs());
    docs.extend(fuzzy::command_docs());
    docs.extend(shell::command_docs());
    docs.extend(wrappers::command_docs());
    docs.extend(vcs::command_docs());
    docs.extend(crate::registry::toml_command_docs());
    docs
}

#[cfg(test)]
#[derive(Debug)]
pub(crate) enum CommandEntry {
    Custom { cmd: &'static str, valid_prefix: Option<&'static str> },
    Paths { cmd: &'static str, bare_ok: bool, paths: &'static [&'static str] },
}

#[cfg(test)]
fn full_registry() -> Vec<&'static CommandEntry> {
    let mut entries = Vec::new();
    entries.extend(forges::full_registry());
    entries.extend(jvm::full_registry());
    entries.extend(android::full_registry());
    entries.extend(network::REGISTRY);
    entries.extend(coreutils::full_registry());
    entries.extend(fuzzy::full_registry());
    entries
}

/// Whether safe-chains has a built-in rule for the command `name`: a handler or a TOML entry,
/// leaving out the user's own entries. `suggest` and `safe-chains config add` ask this before
/// drafting an entry, because an entry would replace the built-in rule (custom entries are
/// consulted first). The docs list some handlers under combined names (`bash / sh`), so a name
/// list missed them and `config add 'bash -c x'` drafted an override for bash.
pub(crate) fn is_built_in(name: &str) -> bool {
    let tokens = [Token::from_raw(name.to_string())];
    let cmd = crate::engine::resolve::invocation_name(&tokens[0]);
    shell::dispatch(cmd, &tokens).is_some()
        || wrappers::dispatch(cmd, &tokens).is_some()
        || node::dispatch(cmd, &tokens).is_some()
        || jvm::dispatch(cmd, &tokens).is_some()
        || android::dispatch(cmd, &tokens).is_some()
        || system::dispatch(cmd, &tokens).is_some()
        || perl::dispatch(cmd, &tokens).is_some()
        || coreutils::dispatch(cmd, &tokens).is_some()
        || fuzzy::dispatch(cmd, &tokens).is_some()
        || vcs::dispatch(cmd, &tokens).is_some()
        || crate::registry::toml_dispatch(&tokens).is_some()
}
#[cfg(test)]
mod tests {
    use super::*;

    const UNKNOWN_FLAG: &str = "--xyzzy-unknown-42";
    const UNKNOWN_SUB: &str = "xyzzy-unknown-42";

    fn check_entry(entry: &CommandEntry, failures: &mut Vec<String>) {
        match entry {
            CommandEntry::Custom { cmd, valid_prefix } => {
                let base = valid_prefix.unwrap_or(cmd);
                let test = format!("{base} {UNKNOWN_FLAG}");
                if crate::is_safe_command(&test) {
                    failures.push(format!("{cmd}: accepted unknown flag: {test}"));
                }
            }
            CommandEntry::Paths { cmd, bare_ok, paths } => {
                if !bare_ok && crate::is_safe_command(cmd) {
                    failures.push(format!("{cmd}: accepted bare invocation"));
                }
                let test = format!("{cmd} {UNKNOWN_SUB}");
                if crate::is_safe_command(&test) {
                    failures.push(format!("{cmd}: accepted unknown subcommand: {test}"));
                }
                for path in *paths {
                    let test = format!("{path} {UNKNOWN_FLAG}");
                    if crate::is_safe_command(&test) {
                        failures.push(format!("{path}: accepted unknown flag: {test}"));
                    }
                }
            }
        }
    }

    #[test]
    fn all_commands_reject_unknown() {
        let registry = full_registry();
        let mut failures = Vec::new();
        for entry in &registry {
            check_entry(entry, &mut failures);
        }
        assert!(failures.is_empty(), "unknown flags/subcommands accepted:\n{}", failures.join("\n"));
    }

    #[test]
    fn process_substitution_safe_inner() {
        let safe =
            ["echo <(cat ./data.txt)", "grep pattern <(ls)", "diff <(sort a.txt) <(sort b.txt)", "comm -23 file.txt <(sort other.txt)"];
        for cmd in &safe {
            assert!(crate::is_safe_command(cmd), "safe process substitution rejected: {cmd}");
        }
    }

    #[test]
    fn process_substitution_unsafe_inner() {
        let unsafe_cmds = ["echo >(rm -rf /)", "diff <(sort a.txt) <(rm -rf /)"];
        for cmd in &unsafe_cmds {
            assert!(!crate::is_safe_command(cmd), "unsafe process substitution approved: {cmd}");
        }
    }
}
