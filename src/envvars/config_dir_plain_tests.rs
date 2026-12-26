//! A folder in an environment value is approved only in its plainest spelling: a peer project the
//! agent may write to must not be admitted because of how its name, or a name inside it, is written.

use crate::pathctx::{PathCtx, Root, enter, enter_home};

const HOME: &str = "/Users/sc-rev";

fn allowed_in(home: &str, root: &str, cmd: &str) -> bool {
    let _home = enter_home(home.to_string());
    let _ctx = enter(PathCtx::new(Some(root.to_string()), Root::Known(root.to_string()), None));
    crate::command_verdict(cmd).is_allowed()
}

fn allowed(cmd: &str) -> bool {
    allowed_in(HOME, "/Users/sc-rev/projects/app", cmd)
}

fn approved_among(home: &str, root: &str, commands: &[String]) -> Vec<String> {
    commands.iter().filter(|cmd| allowed_in(home, root, cmd)).cloned().collect()
}

fn none_approved(home: &str, root: &str, commands: &[String]) {
    let approved = approved_among(home, root, commands);
    assert!(approved.is_empty(), "approved with project {root}:\n{}", approved.join("\n"));
}

#[test]
fn a_peer_spelled_with_a_folding_letter_is_not_a_config_folder() {
    let peer = "/Users/sc-rev/project\u{17F}/sib";
    let mut commands = vec![
        format!("HOME={peer} git log"),
        format!("HOME={peer} git status"),
        format!("HOME={peer} jj log"),
        format!("env HOME={peer} git log"),
        format!("export HOME={peer}; git log"),
        format!("HOME=/System/Volumes/Data{peer} git log"),
        "HOME=~/project\u{17F}/sib git log".to_string(),
        "HOME=/Users/sc-rev/project\u{17F} git log".to_string(),
    ];
    for variable in ["XDG_CONFIG_HOME", "GH_CONFIG_DIR", "CARGO_HOME", "DOCKER_CONFIG", "ZDOTDIR", "RUSTUP_HOME"] {
        commands.push(format!("{variable}={peer}/x git log"));
        commands.push(format!("{variable}={peer}/x ls"));
    }
    none_approved(HOME, "/Users/sc-rev/projects/app", &commands);
}

#[test]
fn a_peer_of_a_project_is_refused_whichever_side_is_spelled_outside_ascii() {
    for (root, value) in [
        ("work/app", "wor\u{212A}/sib"),
        ("proj\u{E9}/app", "proje\u{301}/sib"),
        ("proje\u{301}/app", "proj\u{E9}/sib"),
        ("proj\u{E9}/app", "proj\u{C9}/sib"),
        ("proj\u{E9}/app", "proj\u{E9}/sib"),
        ("\u{E9}/app", "\u{C9}/sib"),
        ("con\u{FB01}g/app", "config/sib"),
        ("project\u{17F}/app", "projects/sib"),
    ] {
        let root = format!("{HOME}/{root}");
        none_approved(HOME, &root, &[format!("HOME={HOME}/{value} git log"), format!("HOME=~/{value} git log")]);
    }
}

#[test]
fn a_home_value_that_is_not_written_plainly_is_refused() {
    let commands: Vec<String> = [
        "/System/Volumes/Data/Users/sc-rev", "/System/Volumes/Data/Users/sc-rev/.cache/x", "/USERS/sc-rev/.cache/x", "/Users/SC-REV",
        "/Users/sc-rev/./.cache", "/Users/sc-rev/projects/../.cache", "/Users/sc-rev//.cache", "/Users/sc-rev/r\u{E9}sum\u{E9}",
        "'/Users/sc-rev/a\u{1}b'",
    ]
    .iter()
    .map(|value| format!("HOME={value} git log"))
    .collect();
    none_approved(HOME, "/Users/sc-rev/projects/app", &commands);
}

#[test]
fn a_config_file_or_repository_that_is_not_written_plainly_is_refused() {
    let mut commands = Vec::new();
    for variable in ["GIT_DIR", "GIT_COMMON_DIR", "GIT_CONFIG_GLOBAL", "JJ_CONFIG"] {
        for value in ["/System/Volumes/Data/Users/sc-rev/projects/app/x", "/Users/sc-rev/projects/app/./x", "/Users/SC-REV/projects/app/x"]
        {
            commands.push(format!("{variable}={value} git log"));
        }
    }
    none_approved(HOME, "/Users/sc-rev/projects/app", &commands);
    for variable in ["GIT_DIR", "GIT_CONFIG_GLOBAL"] {
        assert!(allowed(&format!("{variable}=/Users/sc-rev/projects/app/x git log")), "{variable}");
    }
}

#[test]
fn a_plainly_written_folder_is_still_approved() {
    for value in ["/Users/sc-rev", "/Users/sc-rev/", "/Users/sc-rev/.cache/x", "~", "~/.config", "/Users/sc-rev/projects/app/.git"] {
        assert!(allowed(&format!("HOME={value} git log")), "{value}");
    }
    let home = "/Users/sc-r\u{E9}v";
    let root = "/Users/sc-r\u{E9}v/projects/app";
    for value in [home, "/Users/sc-r\u{E9}v/.cache/x", "~/.config", root] {
        assert!(allowed_in(home, root, &format!("HOME={value} git log")), "{value}");
    }
    let root = "/Users/sc-rev/proj\u{E9}/app";
    for value in [root.to_string(), format!("{root}/fixtures")] {
        assert!(allowed_in(HOME, root, &format!("HOME={value} git log")), "{value}");
    }
    assert!(allowed_in(HOME, "/work/u/proj", "HOME=/work/u/proj/fixtures git log"), "a project outside the home");
}

#[test]
fn a_frozen_name_inside_a_peer_is_refused_as_the_peer_is() {
    let mut commands = Vec::new();
    for inside in [".git", ".git/x", ".jj", ".envrc", ".envrc/x", ".hg", ".claude"] {
        for variable in ["HOME", "XDG_CONFIG_HOME", "CARGO_HOME"] {
            for command in ["git log", "git status"] {
                commands.push(format!("{variable}={HOME}/projects/sib/{inside} {command}"));
            }
        }
    }
    commands.push(format!("GIT_DIR={HOME}/projects/sib/.git git log"));
    none_approved(HOME, "/Users/sc-rev/projects/app", &commands);
}

#[test]
fn a_frozen_name_inside_a_granted_peer_stays_a_config_folder() {
    // Grants are matched against the process home, so this one cannot use a made-up home.
    let home = crate::process_home::var().expect("the grant case needs HOME");
    let root = format!("{home}/projects/app");
    crate::engine::resolve::regions::with_grants(&[(&format!("{home}/projects/sib"), true, true)], || {
        for value in ["sib", "sib/.git", "sib/cfg"] {
            assert!(allowed_in(&home, &root, &format!("HOME={home}/projects/{value} git log")), "{value}");
        }
        for value in ["other", "other/.git"] {
            assert!(!allowed_in(&home, &root, &format!("HOME={home}/projects/{value} git log")), "{value}");
        }
    });
}

#[test]
fn a_dot_worktrees_project_in_any_case_has_the_same_peers() {
    for root in [".worktrees/wt", ".WORKTREES/wt", ".Worktrees/wt"] {
        let root = format!("{HOME}/{root}");
        none_approved(HOME, &root, &[format!("HOME={HOME}/.worktrees/sib git log"), format!("HOME={HOME}/.WorkTrees/sib git log")]);
    }
}

#[test]
fn a_root_with_a_dot_component_answers_as_without_it() {
    let plain = "/Users/sc-rev/projects/app";
    let commands: Vec<String> = [
        "HOME=/Users/sc-rev/projects/sib git log", "HOME=/Users/sc-rev/projects/app git log", "HOME=/Users/sc-rev/.cache git log",
        "echo x > /Users/sc-rev/projects/sib/notes.txt", "cat /Users/sc-rev/projects/sib/notes.txt",
        "rm /Users/sc-rev/projects/app/notes.txt",
    ]
    .map(String::from)
    .to_vec();
    for root in [format!("{plain}/."), format!("{plain}/./"), "/Users/sc-rev/./projects//app".to_string()] {
        for cmd in &commands {
            assert_eq!(allowed_in(HOME, &root, cmd), allowed_in(HOME, plain, cmd), "{cmd} with root {root}");
        }
    }
}

/// Variables whose value is a path that is not a settings file or folder, so another spelling of the
/// project's own folder is judged as the plain one is.
const NOT_SETTINGS: &[&str] = &[
    "ANSIBLE_ACTION_PLUGINS", "ANSIBLE_BECOME_PLUGINS", "ANSIBLE_CACHE_PLUGINS", "ANSIBLE_CALLBACK_PLUGINS", "ANSIBLE_CLICONF_PLUGINS",
    "ANSIBLE_COLLECTIONS_PATH", "ANSIBLE_COLLECTIONS_PATHS", "ANSIBLE_CONNECTION_PLUGINS", "ANSIBLE_DOC_FRAGMENT_PLUGINS",
    "ANSIBLE_FILTER_PLUGINS", "ANSIBLE_HTTPAPI_PLUGINS", "ANSIBLE_INVENTORY_PLUGINS", "ANSIBLE_LIBRARY", "ANSIBLE_LOG_PATH",
    "ANSIBLE_LOOKUP_PLUGINS", "ANSIBLE_MODULE_UTILS", "ANSIBLE_NETCONF_PLUGINS", "ANSIBLE_PLAYBOOK_DIR", "ANSIBLE_ROLES_PATH",
    "ANSIBLE_STRATEGY_PLUGINS", "ANSIBLE_TERMINAL_PLUGINS", "ANSIBLE_TEST_PLUGINS", "ANSIBLE_VARS_PLUGINS", "AR", "AWKLIBPATH",
    "BASH_LOADABLES_PATH", "BORG_CACHE_DIR", "BORG_KEY_FILE", "BORG_REMOTE_PATH", "BUNDLE_GEMFILE", "CARGO", "CARGO_BUILD_ARTIFACT_DIR",
    "CARGO_BUILD_BUILD_DIR", "CARGO_BUILD_OUT_DIR", "CARGO_BUILD_TARGET_DIR", "CARGO_MUTANTS_OUTPUT", "CARGO_TARGET_DIR", "CC",
    "CC_MASM_ASM", "CLANG_PATH", "CLASSPATH", "CMAKE", "CMAKE_PREFIX_PATH", "CMAKE_TOOLCHAIN_FILE", "COMPILER_PATH",
    "CORECLR_PROFILER_PATH", "CROSS_COMPILE", "CXX", "DENO_DIR", "DEP_X_ROOT", "DEVELOPER_DIR", "DOTNET_STARTUP_HOOKS",
    "DYLD_FRAMEWORK_PATH", "DYLD_INSERT_LIBRARIES", "DYLD_LIBRARY_PATH", "EMCMAKE", "EMMAKE", "EM_BINARYEN_ROOT", "EM_CACHE",
    "EM_LLVM_ROOT", "FPATH", "FREI0R_PATH", "GCC_EXEC_PREFIX", "GCONV_PATH", "GEM_HOME", "GEM_PATH", "GETCONF_DIR",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_TRACEX", "GOROOT", "HELM_PLUGINS", "IPERF_OUTPUT",
    "JAVACMD", "JAVA_HOME", "JULIA_DEPOT_PATH", "JULIA_LOAD_PATH", "JUST_CYGPATH", "JUST_GLOBAL_FALLBACK_JUSTFILE", "JUST_JUSTFILE",
    "JUST_TEMPDIR", "JUST_WORKING_DIRECTORY", "LADSPA_PATH", "LANG", "LD", "LD_AUDIT", "LD_LIBRARY_PATH", "LD_PRELOAD", "LESSHISTFILE",
    "LIBRARY_PATH", "LIBCLANG_PATH", "LIBCLANG_STATIC_PATH", "LLD_REPRODUCE", "LLVM_CONFIG_PATH", "LOCPATH", "MAGIC", "MAKEFILES",
    "MALLOC_TRACE", "MANPATH", "MANSECT", "MODULE_PATH", "NLSPATH", "NODE_PATH", "NODE_REPL_EXTERNAL_MODULE", "NVCC", "OPENSSL_DIR",
    "OPENSSL_ENGINES", "OPENSSL_INCLUDE_DIR", "OPENSSL_LIB_DIR", "OPENSSL_MODULES", "PATH", "PERL5LIB", "PERLLIB", "PKG_CONFIG",
    "PKG_CONFIG_LIBDIR", "PKG_CONFIG_PATH", "PKG_CONFIG_SYSROOT_DIR", "PROTOC", "PYTEST_PLUGINS", "PYTHONHOME", "PYTHONPATH",
    "PYTHONPYCACHEPREFIX", "PYTHONUSERBASE", "RANLIB", "RSYNC_PARTIAL_DIR", "RUBYGEMS_GEMDEPS", "RUBYLIB", "RUSTC_ICE",
    "RUSTC_LOG_OUTPUT_TARGET", "RUSTFMT", "RUSTUP_TRACE_DIR", "RUST_TARGET_PATH", "SDKROOT", "SSLKEYLOGFILE", "SWIFT_DRIVER_X_LIB",
    "SWIFT_EXEC", "SYSROOT", "TASK_TEMP_DIR", "TERMINFO", "TERMINFO_DIRS", "TOOLCHAINS", "UV_PROJECT", "UV_PYTHON", "UV_WORKING_DIR",
    "UV_WORKING_DIRECTORY", "VIRTUAL_ENV", "WASI_SDK_PATH", "WASI_SYSROOT", "XCODE_TOOLCHAIN", "YARN_YARN_PATH", "fpath", "module_path",
    "npm_config_node_gyp", "npm_config_onload_script", "path",
];

/// The listed name whose rule a `HOST_`, `TARGET_` or per-target spelling takes.
fn listed_name(name: &str) -> &str {
    let base = name
        .strip_prefix("HOST_")
        .or_else(|| name.strip_prefix("TARGET_"))
        .or_else(|| name.strip_suffix("_X"));
    base.filter(|base| crate::envvars::TABLE.exact.contains_key(*base)).unwrap_or(name)
}

#[test]
fn every_variable_that_names_settings_needs_the_plain_spelling() {
    let table = &*crate::envvars::TABLE;
    let mut names: Vec<String> = table.exact.keys().cloned().collect();
    names.extend(table.globs.iter().map(|(before, after, _)| format!("{before}X{after}")));
    let root = "/Users/sc-rev/projects/app";
    let mut approved: Vec<String> = names
        .into_iter()
        .filter(|name| ["/./x", "//x"].iter().any(|tail| allowed(&format!("{name}={root}{tail} git log"))))
        .map(|name| listed_name(&name).to_string())
        .collect();
    approved.sort();
    approved.dedup();
    let mut listed: Vec<String> = NOT_SETTINGS.iter().map(ToString::to_string).collect();
    listed.sort();
    assert_eq!(approved, listed, "a path variable names settings (give it a plain-spelling shape) or is listed");
}

#[test]
fn a_settings_file_named_from_the_project_keeps_its_answer() {
    for value in ["./k", "k", "/Users/sc-rev/projects/app/k", "~/projects/app/.git"] {
        let plain = format!("KUBECONFIG={value} git log");
        let code = format!("CLASSPATH={value} git log");
        assert_eq!(allowed(&plain), allowed(&code), "{value}");
    }
    assert!(allowed("KUBECONFIG=./k git log"));
    assert!(allowed("KUBECONFIG=/Users/sc-rev/projects/app/k git log"));
    for value in ["/Users/sc-rev/projects/app/./k", "name=/Users/sc-rev/projects/app/./k", "./k:/Users/sc-rev/projects/app//k"] {
        assert!(!allowed(&format!("KUBECONFIG={value} git log")), "{value}");
    }
}

#[test]
fn coverage_process_start_and_maven_basedir_need_the_plain_spelling() {
    for cmd in [
        "COVERAGE_PROCESS_START=/System/Volumes/Data/Users/sc-rev/projects/app/c pytest",
        "COVERAGE_PROCESS_START=/Users/sc-rev/projects/app/./c pytest",
        "MAVEN_BASEDIR=/System/Volumes/Data/Users/sc-rev/projects/app mvn test",
        "MAVEN_BASEDIR=/Users/sc-rev/projects/app/./ mvn test",
    ] {
        assert!(!allowed(cmd), "approved: {cmd}");
    }
    for cmd in [
        "COVERAGE_PROCESS_START=./.coveragerc pytest",
        "COVERAGE_PROCESS_START=/Users/sc-rev/projects/app/c pytest",
        "MAVEN_BASEDIR=./ mvn test",
        "MAVEN_BASEDIR=/Users/sc-rev/projects/app mvn test",
    ] {
        assert!(allowed(cmd), "refused: {cmd}");
    }
}

#[test]
fn settings_values_are_judged_after_leading_blanks_and_for_each_word() {
    for cmd in [
        "OPENSSL_CONF=' /System/Volumes/Data/Users/sc-rev/projects/app/k' openssl version",
        "OPENSSL_CONF='\t/Users/sc-rev/projects/app/./k' openssl version",
        "KUBECONFIG=' /Users/sc-rev/projects/app//k' kubectl get pods",
        "KUBECONFIG='./a /System/Volumes/Data/Users/sc-rev/projects/app/k' kubectl get pods",
        "KUBECONFIG='./a name=/System/Volumes/Data/Users/sc-rev/projects/app/k' kubectl get pods",
        "KUBECONFIG='name= /System/Volumes/Data/Users/sc-rev/projects/app/k' kubectl get pods",
        "KUBECONFIG='./a\t/Users/sc-rev/projects/app/./k' kubectl get pods",
    ] {
        assert!(!allowed(cmd), "approved: {cmd}");
    }
    for cmd in
        ["OPENSSL_CONF=' /Users/sc-rev/projects/app/k' openssl version", "KUBECONFIG='./a /Users/sc-rev/projects/app/k' kubectl get pods"]
    {
        assert!(allowed(cmd), "refused: {cmd}");
    }
}

#[test]
fn a_non_ascii_project_folder_written_from_tilde_is_approved_like_its_absolute_spelling() {
    let cafe = "/Users/sc-rev/projects/caf\u{E9}";
    for (abs_cmd, tilde_cmd) in [
        (format!("GIT_DIR={cafe}/.git git log"), "GIT_DIR=~/projects/caf\u{E9}/.git git log"),
        (format!("HOME={cafe} git log"), "HOME=~/projects/caf\u{E9} git log"),
        (format!("HOME={cafe}/fixtures git log"), "HOME=~/projects/caf\u{E9}/fixtures git log"),
        (format!("KUBECONFIG={cafe}/k git log"), "KUBECONFIG=~/projects/caf\u{E9}/k git log"),
    ] {
        assert!(allowed_in(HOME, cafe, &abs_cmd), "absolute refused: {abs_cmd}");
        assert!(allowed_in(HOME, cafe, tilde_cmd), "tilde refused: {tilde_cmd}");
    }
    for bad in [
        "GIT_DIR=~/projects/cafe\u{301}/.git git log", "GIT_DIR=~/projects/CAF\u{C9}/.git git log",
        "GIT_DIR=~/projects/caf\u{E9}/./.git git log", "GIT_DIR=~/projects/caf\u{E9}-sib/.git git log",
        "GIT_DIR=~/projects/sib/.git git log",
    ] {
        assert!(!allowed_in(HOME, cafe, bad), "approved: {bad}");
    }
    let parent_non_ascii = "/Users/sc-rev/proj\u{E9}/app";
    assert!(allowed_in(HOME, parent_non_ascii, "HOME=~/proj\u{E9}/app git log"));
    assert!(!allowed_in(HOME, parent_non_ascii, "HOME=~/proj\u{E9}/sib git log"));
}

#[test]
fn an_all_non_ascii_parent_folder_does_not_make_unrelated_folders_siblings() {
    let root = "/Users/sc-rev/projects/проекты/app";
    assert!(allowed_in(HOME, root, "GIT_DIR=/Users/sc-rev/projects/repo/.git git log"));
    assert!(allowed_in(HOME, root, "HOME=/Users/sc-rev/projects/repo git log"));
    assert!(!allowed_in(HOME, root, "HOME=/Users/sc-rev/projects/проекты/sib git log"));
    assert!(!allowed_in(HOME, root, "HOME=/Users/sc-rev/projects/ПРОЕКТЫ/sib git log"));
}
