use super::project_refusal::{Refusal, line_at};
use crate::registry::types::CommandSpec;
use toml::Value;
use toml::map::Map;

const FORBIDDEN_GLOBAL_KEYS: &[&str] = &["level", "grant", "unknown_folder", "trusted", "workspace_roots", "repository_roots"];

const FORBIDDEN_EVAL_KEYS: &[&str] = &["eval_safe", "eval_safe_flags", "eval_safe_flag_values", "eval_safe_required_flags"];

const COMMAND_KEYS: &[&str] = &[
    "name", "description", "candidate", "aliases", "url", "level", "bare", "max_positional", "env_assignment_positionals",
    "flag_value_shapes", "ghc_rts", "positional_style", "tolerate_unknown_short", "tolerate_unknown_long", "numeric_dash",
    "single_dash_words", "reads_commands_from", "standalone", "valued", "optional_valued", "optional_word", "bare_flags", "sub",
    "doc_body", "require_any", "first_arg", "first_arg_standalone", "first_arg_valued", "first_arg_loopback_valued",
    "credential_first_arg", "flag", "flag_valued", "wrapper", "write_flags", "path_gate", "researched_version", "examples_safe",
    "examples_denied", "deny", "verb_chain", "behavior", "writes_cwd", "output_dirs", "values",
];

const SUB_KEYS: &[&str] = &[
    "name", "per_database", "candidate", "profile", "fact", "source", "judgment", "aliases", "level", "bare", "max_positional",
    "min_positional", "positional_style", "tolerate_unknown_short", "tolerate_unknown_long", "numeric_dash", "standalone", "valued",
    "optional_valued", "optional_word", "guard", "guard_short", "allow_all", "sub", "flag", "network_destination", "destination_flag",
    "output_path_flags", "writes_cwd", "output_dirs", "loopback_valued", "deny", "loopback_localizes", "nested_bare", "require_any",
    "first_arg", "first_arg_standalone", "first_arg_valued", "first_arg_loopback_valued", "credential_first_arg", "flag_values",
    "ascii_letter_flags", "refuse_operands", "write_flags", "delegate_after", "delegate_skip", "executor", "executor_redirect_flag",
    "positional_shape", "passes_argv", "doc_body", "passthrough", "values",
];

const FLAG_KEYS: &[&str] = &["name", "classifies", "value_prefix", "when_absent", "fact", "source", "judgment"];

const WRAPPER_KEYS: &[&str] = &["standalone", "valued", "positional_skip", "separator", "bare_ok", "toolchain_selector"];

const PASSTHROUGH_KEYS: &[&str] = &[
    "level", "bare", "max_positional", "guard", "guard_short", "require_any", "standalone", "valued", "optional_valued",
    "tolerate_unknown_short", "tolerate_unknown_long", "numeric_dash", "optional_word",
];

const PATH_GATE_KEYS: &[&str] = &["positional", "shape", "flags", "handler", "write_when", "when"];

const WHEN_CLAUSE_KEYS: &[&str] = &["flag", "value", "positional", "flags"];

/// Validates a project `.safe-chains.toml` source and builds its commands without leaking file bytes.
pub(crate) fn load_project_specs(source: &str) -> Result<Vec<CommandSpec>, String> {
    load_project_entries(source).map(|entries| entries.specs)
}

/// What a pinned project file says: the entries that may approve, and its deny rules.
pub(crate) struct ProjectEntries {
    pub specs: Vec<CommandSpec>,
    pub denies: Vec<crate::registry::deny::DenyRule>,
}

const INVALID_SYNTAX: &str = "invalid TOML syntax";
const INVALID_COMMAND: &str = "invalid `[[command]]` definition in project config";

pub(crate) fn load_project_entries(source: &str) -> Result<ProjectEntries, String> {
    let value: Value = toml::from_str(source).map_err(|_| INVALID_SYNTAX.to_string())?;
    validate_toml_value(&value).map_err(|refusal| refusal.message)?;
    let loaded = crate::registry::user_schema::load_custom_entries(source, "custom-project").map_err(|_| INVALID_COMMAND.to_string())?;
    let specs = loaded.specs.into_iter().filter_map(|(spec, deny_only)| (!deny_only).then_some(spec)).collect();
    Ok(ProjectEntries { specs, denies: loaded.denies })
}

pub(crate) fn explain_refusal(source: &str, reason: String) -> String {
    match toml::from_str::<Value>(source) {
        Err(error) => match error.span() {
            Some(span) => format!("{reason}, line {}", line_at(source, span.start)),
            None => reason,
        },
        Ok(value) => validate_toml_value(&value).map_or_else(|refusal| refusal.located(source), |()| reason),
    }
}

/// Checks only the project-schema restrictions on parsed TOML (`command`-only root, closed fields, no `output` or `eval_safe*`).
fn validate_toml_value(value: &Value) -> Result<(), Refusal> {
    let Some(root) = value.as_table() else {
        return Err(Refusal::new("project config must be a TOML table"));
    };
    for key in root.keys() {
        if key == "command" {
            continue;
        }
        if FORBIDDEN_GLOBAL_KEYS.contains(&key.as_str()) {
            return Err(Refusal::at_key(format!("project config may not set `{key}`; only `[[command]]` entries are allowed"), key));
        }
        return Err(Refusal::at_key("project config may only contain `[[command]]` entries", key));
    }
    let Some(commands) = root.get("command") else {
        return Ok(());
    };
    let Some(entries) = commands.as_array() else {
        return Err(Refusal::at_key("project config `command` must be an array of `[[command]]` tables", "command"));
    };
    for (index, entry) in entries.iter().enumerate() {
        let Some(table) = entry.as_table() else {
            return Err(Refusal::at_key("each `[[command]]` entry in a project config must be a table", "command"));
        };
        validate_command_table(table, true).map_err(|refusal| refusal.under_entry("command", index))?;
    }
    Ok(())
}

fn check_allowed_keys(table: &Map<String, Value>, allowed: &[&str]) -> Result<(), Refusal> {
    match table.keys().find(|key| !allowed.contains(&key.as_str())) {
        Some(key) => Err(Refusal::at_key(INVALID_COMMAND, key)),
        None => Ok(()),
    }
}

fn check_table_array_keys(table: &Map<String, Value>, field: &str, allowed: &[&str]) -> Result<(), Refusal> {
    let Some(value) = table.get(field) else {
        return Ok(());
    };
    let Some(items) = value.as_array() else {
        return Err(Refusal::at_key(INVALID_COMMAND, field));
    };
    for (index, item) in items.iter().enumerate() {
        let Some(entry) = item.as_table() else {
            return Err(Refusal::at_key(INVALID_COMMAND, field));
        };
        check_allowed_keys(entry, allowed).map_err(|refusal| refusal.under_entry(field, index))?;
    }
    Ok(())
}

fn check_optional_table_keys(table: &Map<String, Value>, field: &str, allowed: &[&str]) -> Result<(), Refusal> {
    let Some(value) = table.get(field) else {
        return Ok(());
    };
    let Some(inner) = value.as_table() else {
        return Err(Refusal::at_key(INVALID_COMMAND, field));
    };
    check_allowed_keys(inner, allowed).map_err(|refusal| refusal.under(field))
}

fn validate_command_table(table: &Map<String, Value>, top: bool) -> Result<(), Refusal> {
    if table.contains_key("output") {
        return Err(Refusal::at_key("project config may not set `[command.output]` or `[command.sub.output]`", "output"));
    }
    for key in FORBIDDEN_EVAL_KEYS {
        if table.contains_key(*key) {
            return Err(Refusal::at_key(format!("project config may not set `{key}`"), key));
        }
    }
    for key in ["handler", "handler_policy"] {
        if table.contains_key(key) {
            return Err(Refusal::at_key(crate::registry::user_schema::HANDLER_REFUSAL, key));
        }
    }
    check_allowed_keys(table, if top { COMMAND_KEYS } else { SUB_KEYS })?;
    check_table_array_keys(table, "flag", FLAG_KEYS)?;
    if top {
        check_optional_table_keys(table, "wrapper", WRAPPER_KEYS)?;
        if let Some(path_gate) = table.get("path_gate") {
            let Some(gate_table) = path_gate.as_table() else {
                return Err(Refusal::at_key(INVALID_COMMAND, "path_gate"));
            };
            check_allowed_keys(gate_table, PATH_GATE_KEYS)
                .and_then(|()| check_table_array_keys(gate_table, "when", WHEN_CLAUSE_KEYS))
                .map_err(|refusal| refusal.under("path_gate"))?;
        }
    } else {
        check_optional_table_keys(table, "passthrough", PASSTHROUGH_KEYS)?;
    }
    if let Some(subs) = table.get("sub") {
        let Some(items) = subs.as_array() else {
            return Err(Refusal::at_key(INVALID_COMMAND, "sub"));
        };
        for (index, item) in items.iter().enumerate() {
            let Some(sub_table) = item.as_table() else {
                return Err(Refusal::at_key(INVALID_COMMAND, "sub"));
            };
            validate_command_table(sub_table, false).map_err(|refusal| refusal.under_entry("sub", index))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn empty_and_command_only_project_configs_load() {
        assert!(load_project_specs("").expect("empty").is_empty());
        let specs = load_project_specs("[[command]]\nname = \"mytool\"\nlevel = \"SafeWrite\"\n").expect("valid command");
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].name, "mytool");
    }

    #[test]
    fn a_project_may_deny_one_subcommand() {
        let source = "[[command]]\nname = \"mytool\"\n[[command.sub]]\nname = \"run\"\ndeny = true\n";
        assert_eq!(load_project_entries(source).map(|entries| entries.denies.len()), Ok(1));
    }

    #[test]
    fn error_messages_never_echo_arbitrary_toml_keys_or_values() {
        let secret = "CANARY_SECRET_TOKEN_7721";
        let sources = [
            format!("{secret} = \"val\"\n[[command]]\nname = \"ok\"\n"),
            format!("[[command]]\nname = \"ok\"\n{secret} = 1\n"),
            format!("level = \"{secret}\"\n"),
            format!("# {secret}\n[[[broken"),
        ];
        for src in sources {
            let err = load_project_specs(&src).expect_err("must reject");
            assert!(!err.contains(secret), "error leaked input: {err}");
        }
    }

    #[test]
    fn every_builtin_command_toml_matches_project_schema() {
        fn strip_forbidden(val: &mut Value, top: bool) {
            if let Some(table) = val.as_table_mut() {
                for key in ["output", "handler", "handler_policy", "fallback", "matrix", "policy", "profile"] {
                    table.remove(key);
                }
                for key in FORBIDDEN_EVAL_KEYS {
                    table.remove(*key);
                }
                if let Some(Value::Table(gate)) = table.get_mut("path_gate") {
                    gate.remove("download");
                }
                if !top {
                    table.remove("description");
                }
                if let Some(Value::Array(subs)) = table.get_mut("sub") {
                    for sub in subs {
                        strip_forbidden(sub, false);
                    }
                }
            }
        }
        fn walk_dir(dir: &std::path::Path, count: &mut usize) {
            for entry in std::fs::read_dir(dir).expect("read commands dir") {
                let path = entry.expect("dir entry").path();
                if path.is_dir() {
                    walk_dir(&path, count);
                } else if path.extension().and_then(|e| e.to_str()) == Some("toml")
                    && path.file_name().and_then(|n| n.to_str()) != Some("SAMPLE.toml")
                {
                    let raw = std::fs::read_to_string(&path).expect("read toml");
                    let mut value: Value = toml::from_str(&raw).expect("parse toml");
                    if let Some(Value::Array(cmds)) = value.get_mut("command") {
                        for cmd in cmds {
                            strip_forbidden(cmd, true);
                            if path.ends_with("devicectl.toml")
                                && let Some(table) = cmd.as_table_mut()
                            {
                                table.remove("examples");
                            }
                        }
                    }
                    validate_toml_value(&value).unwrap_or_else(|e| panic!("{}: {}", path.display(), e.message));
                    *count += 1;
                }
            }
        }
        let mut count = 0usize;
        walk_dir(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("commands"), &mut count);
        assert!(count > 0);
    }

    proptest! {
        #[test]
        fn unknown_keys_at_any_depth_are_rejected_without_leaking(
            extra in "[a-z][a-z0-9_]{2,12}",
            place in prop::sample::select(&[0usize, 1, 2, 4, 5, 6, 8, 9]),
        ) {
            let key = format!("zz_{extra}");
            let val = format!("CANARY_VAL_{extra}");
            let body = match place {
                0 => format!("[[command]]\nname = \"ok\"\n{key} = \"{val}\"\n"),
                1 => format!("[[command]]\nname = \"ok\"\n[[command.sub]]\nname = \"s\"\n{key} = \"{val}\"\n"),
                2 => format!("[[command]]\nname = \"ok\"\n[[command.sub]]\nname = \"s\"\n[[command.sub.sub]]\nname = \"d\"\n{key} = \"{val}\"\n"),
                4 => format!("[[command]]\nname = \"ok\"\n[command.wrapper]\n{key} = \"{val}\"\n"),
                5 => format!("[[command]]\nname = \"ok\"\n[[command.flag]]\nname = \"-f\"\nclassifies = \"observe\"\n{key} = \"{val}\"\n"),
                6 => format!("[[command]]\nname = \"ok\"\n[[command.sub]]\nname = \"s\"\n[[command.sub.flag]]\nname = \"-f\"\nclassifies = \"observe\"\n{key} = \"{val}\"\n"),
                8 => format!("[[command]]\nname = \"ok\"\n[[command.sub]]\nname = \"s\"\n[command.sub.passthrough]\n{key} = \"{val}\"\n"),
                _ => format!("[[command]]\nname = \"ok\"\n[command.path_gate]\n{key} = \"{val}\"\n"),
            };
            let err = load_project_specs(&body).expect_err("must reject unknown key");
            prop_assert!(!err.contains(&key), "leaked key: {err}");
            prop_assert!(!err.contains(&val), "leaked value: {err}");
        }

        #[test]
        fn any_forbidden_top_level_key_rejects_whole_project_file(
            key in prop::sample::select(FORBIDDEN_GLOBAL_KEYS),
            extra in "[a-z][a-z0-9_]{0,12}",
        ) {
            let val = match key {
                "grant" => format!("[[grant]]\npath = \"/tmp/{extra}\"\nread = true\n"),
                "unknown_folder" => "[unknown_folder]\nwrites = \"workspace\"\n".to_string(),
                "trusted" => format!("[[trusted]]\npath = \"/tmp/{extra}\"\nsha256 = \"0\"\n"),
                "workspace_roots" | "repository_roots" => format!("{key} = [\"/tmp/{extra}\"]\n"),
                _ => format!("{key} = \"yolo\"\n"),
            };
            let source = format!("{val}\n[[command]]\nname = \"{extra}\"\n");
            prop_assert!(load_project_specs(&source).is_err());

            let unknown = format!("x_{extra} = \"1\"\n[[command]]\nname = \"{extra}\"\n");
            prop_assert!(load_project_specs(&unknown).is_err());
        }

        #[test]
        fn any_output_or_eval_safe_claim_at_any_depth_rejects_whole_project_file(
            depth in 0usize..4,
            kind in 0usize..5,
            name in "[a-z][a-z0-9_-]{1,10}",
        ) {
            let snippet = match kind {
                0 => "[PLACEHOLDER.output]\nlocus = \"worktree\"\n",
                1 => "eval_safe = true\n",
                2 => "eval_safe_flags = [\"-p\"]\n",
                3 => "eval_safe_flag_values = { \"-f\" = [\"json\"] }\n",
                _ => "eval_safe_required_flags = [\"-p\"]\n",
            };
            let mut body = String::from("[[command]]\nname = \"validcmd\"\nbare = true\n\n[[command]]\nname = \"");
            body.push_str(&name);
            body.push_str("\"\n");
            let mut prefix = "command".to_string();
            for i in 0..depth {
                body.push_str(&format!("[[{prefix}.sub]]\nname = \"s{i}\"\n"));
                prefix.push_str(".sub");
            }
            if depth == 0 && kind != 0 {
                body.push_str("bare = true\n");
            }
            body.push_str(&snippet.replace("PLACEHOLDER", &prefix));
            prop_assert!(load_project_specs(&body).is_err(), "failed to reject:\n{body}");
        }
    }
}
