//! Variables whose value a shell or program runs, sources or loads, through every route that sets one.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::is_safe_command as ok;

/// Every way a line can give `name` a value in front of, or before, a command.
fn routes(name: &str, value: &str) -> Vec<String> {
    let v = format!("'{value}'");
    vec![
        format!("{name}={v} bash -c 'true'"),
        format!("{name}={v} sh -c 'true'"),
        format!("{name}+={v} bash -c 'true'"),
        format!("env {name}={v} bash -c 'true'"),
        format!("{name}={v}; bash -c 'true'"),
        format!("export {name}={v}; bash -c 'true'"),
        format!("declare -x {name}={v}; bash -c 'true'"),
        format!("typeset {name}={v}; true"),
        format!("readonly {name}={v}; true"),
        format!("read {name} <<< {v}; true"),
        format!("for {name} in {v}; do true; done"),
    ]
}

#[test]
fn a_value_that_is_run_or_expanded_asks_whatever_it_is() {
    for name in [
        "BASH_ENV", "NULLCMD", "READNULLCMD", "STTY", "MAILPATH", "TCLLIBPATH", "ERL_FLAGS", "ERL_AFLAGS", "ERL_ZFLAGS",
        "ELIXIR_ERL_OPTIONS",
    ] {
        for value in ["`unknown-program-zz`", "$(unknown-program-zz)", "./x.sh", "plain", "cat"] {
            for line in routes(name, value) {
                assert!(!ok(&line), "{line}");
            }
        }
    }
}

const PROGRAMS: &[&str] = &[
    "SUDO_ASKPASS", "SUDO_EDITOR", "SYSTEMD_EDITOR", "SYSTEMD_PAGER", "KUBE_EDITOR", "GH_EDITOR", "GH_BROWSER", "HGEDITOR", "HGMERGE",
    "SVN_EDITOR", "MYSQL_PAGER", "DIFFPROG", "RI_PAGER", "MAKE", "M4", "AUTOM4TE",
];

#[test]
fn a_program_value_is_judged_as_the_program() {
    for name in PROGRAMS {
        for line in routes(name, "unknown-program-zz") {
            assert!(!ok(&line), "{line}");
        }
        for line in [format!("{name}=cat ls"), format!("{name}= ls"), format!("env {name}=cat ls")] {
            assert!(ok(&line), "{line}");
        }
    }
}

#[test]
fn a_swift_compiler_value_is_only_the_swift_compiler() {
    for line in routes("SWIFT_EXEC", "cat") {
        assert!(!ok(&line), "{line}");
    }
    assert!(ok("SWIFT_EXEC=swiftc ls"));
}

const LOADED: &[&str] = &[
    "FPATH", "fpath", "MODULE_PATH", "module_path", "BASH_LOADABLES_PATH", "GCC_EXEC_PREFIX", "COMPILER_PATH", "AWKLIBPATH", "FREI0R_PATH",
    "LADSPA_PATH", "HELM_PLUGINS", "DOCKER_CONFIG", "MYSQL_HOME", "COMPOSER_HOME", "UV_CONFIG_FILE", "TERRAFORM_CONFIG",
];

#[test]
fn a_folder_or_file_code_is_loaded_from_must_be_the_projects_own() {
    for name in LOADED {
        for target in ["/tmp/x", "/opt/x", "~/x"] {
            for line in routes(name, target) {
                assert!(!ok(&line), "{line}");
            }
            let array = format!("{name}=({target}); ls");
            assert!(!ok(&array), "{array}");
            let appended = format!("{name}+=({target}); ls");
            assert!(!ok(&appended), "{appended}");
        }
    }
    for line in ["FPATH=./functions ls", "COMPILER_PATH=./tools gcc --version"] {
        assert!(ok(line), "{line}");
    }
}

#[test]
fn an_empty_value_and_a_mention_are_still_approved() {
    for line in
        ["BASH_ENV= ls", "ENV= ls", "echo \"$BASH_ENV\" $ENV", "printf '%s' NULLCMD", "ENVIRONMENT=production ls", "NODE_ENV=production ls"]
    {
        assert!(ok(line), "{line}");
    }
}

#[test]
fn a_function_taken_from_a_file_is_refused_in_every_flag_order() {
    for command in ["typeset", "declare"] {
        for flags in ["-fu", "-uf", "-f -u", "-u -f", "-fuU", "-gfu", "-U -f -u"] {
            for line in [format!("{command} {flags} ls; ls"), format!("{command} {flags} ls")] {
                assert!(!ok(&line), "{line}");
            }
        }
    }
    for line in ["typeset -f ls", "typeset -u NAME=x", "declare -F"] {
        assert!(ok(line), "{line}");
    }
}

#[test]
fn a_bare_word_for_env_names_at_most_a_project_file() {
    for line in
        ["ENV=production npm test", "ENV=test pytest", "export ENV=staging", "env ENV=test pytest", "ENV=pre_prod-2 ls", "ENV=staging; ls"]
    {
        assert!(ok(line), "{line}");
    }
    for value in ["$HOME", "`pwd`", "$(pwd)", "a/b", "/tmp/x", "~", "~x", ".", "./x", "..", "x.sh", "a b"] {
        for line in [format!("ENV='{value}' ls"), format!("env ENV='{value}' ls"), format!("export ENV='{value}'")] {
            assert!(!ok(&line), "{line}");
        }
    }
    for line in [
        "ENV=x sh", "ENV=x bash -c true", "ENV=x /bin/sh -c true", "env ENV=x zsh -c true", "ENV=x timeout 5 sh -c true",
        "ENV=x env dash -c true", "ENV+=x ls", "BASH_ENV=x ls", "BASH_ENV=production npm test", "export BASH_ENV=staging",
    ] {
        assert!(!ok(line), "{line}");
    }
}

#[test]
fn an_interpreter_or_prompt_config_is_judged_like_the_others() {
    for name in ["UV_PYTHON", "VIRTUAL_ENV", "STARSHIP_CONFIG"] {
        for target in ["/tmp/x", "/opt/x", "~/x"] {
            for line in routes(name, target) {
                assert!(!ok(&line), "{line}");
            }
        }
        assert!(ok(&format!("{name}= ls")), "{name}");
    }
    for line in ["UV_PYTHON=3.12 uv pip list", "VIRTUAL_ENV=.venv uv pip list", "starship prompt"] {
        assert!(ok(line), "{line}");
    }
}
