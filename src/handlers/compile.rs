use crate::parse::Token;

const COMPILER_COMMANDS: &[&str] = &[
    "as", "emar", "emcc", "emconfigure", "flang", "gfortran", "gnatmake", "llc", "lld", "lli", "llvm-ar", "llvm-as", "llvm-config",
    "llvm-cov", "llvm-cxxfilt", "llvm-dis", "llvm-dwp", "llvm-libtool-darwin", "llvm-link", "llvm-mc", "llvm-nm", "llvm-objcopy",
    "llvm-objdump", "llvm-pdbutil", "llvm-profdata", "llvm-readobj", "llvm-size", "llvm-strip", "llvm-symbolizer", "llvm-undname",
    "llvm-xray", "nasm", "opt", "rust-lld", "tcc", "yasm",
];

const PASSTHROUGH_PREFIXES: &[&str] = &[
    "-Xclang", "-Xflang", "-Xpreprocessor", "-Xassembler", "-Xlinker", "-Xdemangler", "-Wl,", "-Wp,", "-Wa,", "-mllvm", "-cargs", "-bargs",
    "-largs", "-wrapper", "-fplugin", "-dumpdir", "-dumpbase", "-pass-remarks-output", "-specs", "--specs",
];

const LLD_WRITE_SLASH_FLAGS: &[&str] = &["/out", "/pdb", "/implib", "/lldmap", "/reproduce", "/manifestfile", "/def"];

const LLD_COLON_OPTIONS: &[&str] = &[
    "/subsystem", "/machine", "/entry", "/opt", "/incremental", "/debug", "/guard", "/stack", "/heap", "/align", "/base", "/defaultlib",
    "/nodefaultlib", "/export", "/merge", "/section",
];

const LLD_BARE_SLASH_OPTIONS: &[&str] = &[
    "/nologo", "/debug", "/release", "/dll", "/fixed", "/largeaddressaware", "/nxcompat", "/dynamicbase", "/highentropyva", "/tsaware",
    "/verbose", "/force", "/profile", "/time",
];

pub(crate) fn is_compiler_command(cmd: &str) -> bool {
    COMPILER_COMMANDS.contains(&cmd)
}

fn names_outside_project(text: &str) -> bool {
    text.is_empty()
        || text.contains(['~', '$', '`'])
        || text.contains("..")
        || !crate::engine::resolve::execute_file_verdict(text).is_allowed()
}

fn has_path_markers(text: &str) -> bool {
    text.contains(['/', '\\', '~', '$', '`']) || text.contains("..")
}

fn is_plain_lib_name(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('-')
        && !has_path_markers(text)
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'+' | b'-'))
}

fn is_exact_listed_flag(cmd: &str, flag: &str) -> bool {
    crate::registry::policy::declares_standalone(cmd, flag) || crate::registry::policy::declares_valued(cmd, flag)
}

fn is_standalone_short_cluster(cmd: &str, token: &str) -> bool {
    let Some(rest) = token.strip_prefix('-').filter(|r| !r.starts_with('-') && r.len() > 1) else {
        return false;
    };
    rest.bytes().all(|b| {
        let buf = [b'-', b];
        std::str::from_utf8(&buf).is_ok_and(|flag| crate::registry::policy::declares_standalone(cmd, flag))
    })
}

fn is_path_bearing_short_flag(cmd: &str, short_flag: &str) -> bool {
    match short_flag {
        "-o" | "-I" | "-L" | "-J" | "-Z" | "-i" => true,
        "-D" => cmd == "gnatmake",
        "-l" => matches!(cmd, "nasm" | "yasm"),
        "-E" => cmd == "yasm",
        "-e" => matches!(cmd, "llvm-dwp" | "llvm-symbolizer"),
        "-P" => cmd == "gnatmake",
        _ => false,
    }
}

fn refuses_flag_value(cmd: &str, flag: &str, value: &str) -> bool {
    if flag.len() == 2 && is_path_bearing_short_flag(cmd, flag) {
        return false;
    }
    if matches!(
        flag,
        "-MF"
            | "-of"
            | "-oF"
            | "-aI"
            | "-aO"
            | "-Map"
            | "--Map"
            | "-dependency-file"
            | "--dependency-file"
            | "-reproduce"
            | "--reproduce"
            | "-plugin"
            | "--plugin"
            | "-load"
            | "-load-pass-plugin"
            | "-syslibroot"
            | "-instr-profile"
            | "--instr-profile"
            | "-object"
            | "--object"
            | "-output-dir"
            | "--output-dir"
            | "-output"
            | "--output"
            | "-pdb"
            | "--pdb"
            | "-instr_map"
            | "--instr_map"
            | "--exe"
            | "--obj"
            | "--MD"
    ) {
        return false;
    }
    if flag == "-l" {
        return !is_plain_lib_name(value);
    }
    has_path_markers(value)
}

fn refuses_slash_option(invoked: &str, token: &str) -> bool {
    if let Some((flag, value)) = token.split_once(':') {
        if invoked != "lld-link" {
            return true;
        }
        let lower = flag.to_ascii_lowercase();
        if LLD_WRITE_SLASH_FLAGS.contains(&lower.as_str()) {
            return names_outside_project(value);
        }
        if lower == "/libpath" {
            return !crate::engine::resolve::read_content_verdict(value).is_allowed();
        }
        if LLD_COLON_OPTIONS.contains(&lower.as_str()) {
            return has_path_markers(value);
        }
        return true;
    }
    if invoked == "lld-link" && !token[1..].contains('/') {
        let lower = token.to_ascii_lowercase();
        return !LLD_BARE_SLASH_OPTIONS.contains(&lower.as_str());
    }
    false
}

fn refuses_passthrough(cmd: &str, token: &str) -> bool {
    if PASSTHROUGH_PREFIXES.iter().any(|prefix| token == *prefix || token.starts_with(prefix)) {
        return true;
    }
    if token.starts_with("-B") {
        let allowed_b = (cmd == "lld" && matches!(token, "-Bstatic" | "-Bdynamic" | "-Bsymbolic"))
            || (matches!(cmd, "llvm-objcopy" | "llvm-size") && token == "-B");
        if !allowed_b {
            return true;
        }
    }
    if token.starts_with("-load") {
        let allowed_load = cmd == "opt"
            && (matches!(token, "-load" | "-load-pass-plugin") || token.starts_with("-load=") || token.starts_with("-load-pass-plugin="));
        if !allowed_load {
            return true;
        }
    }
    false
}

fn refuses_glued_short_value(cmd: &str, token: &str, next: Option<&str>) -> bool {
    let short_flag = &token[..2];
    let rest = &token[2..];
    if let Some(val) = rest.strip_prefix('=') {
        return refuses_flag_value(cmd, short_flag, val);
    }
    if rest.contains('=') && !(short_flag == "-D" && cmd != "gnatmake") {
        return true;
    }
    if is_path_bearing_short_flag(cmd, short_flag) {
        if !rest.starts_with(['.', '/']) && rest.contains('/') {
            return true;
        }
    } else if refuses_flag_value(cmd, short_flag, rest) {
        return true;
    }
    let looks_like_word_flag = rest.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
    looks_like_word_flag && next.is_some_and(names_outside_project)
}

pub(crate) fn refuses_compiler_args(cmd: &str, tokens: &[Token]) -> bool {
    let invoked = tokens.first().map_or(cmd, |t| t.command_name());
    let mut i = 1;
    while i < tokens.len() {
        let token = tokens[i].as_str();
        if token == "--" {
            break;
        }
        if token.starts_with('/') {
            if refuses_slash_option(invoked, token) {
                return true;
            }
            i += 1;
            continue;
        }
        if !token.starts_with('-') || token == "-" {
            i += 1;
            continue;
        }
        if cmd == "rust-lld" && token == "-flavor" {
            i += 2;
            continue;
        }
        if refuses_passthrough(cmd, token) {
            return true;
        }
        if is_exact_listed_flag(cmd, token) {
            let takes_val =
                crate::registry::policy::declares_valued(cmd, token) && !crate::registry::policy::declares_standalone(cmd, token);
            if takes_val {
                if let Some(next) = tokens.get(i + 1).map(Token::as_str)
                    && refuses_flag_value(cmd, token, next)
                {
                    return true;
                }
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if let Some((flag, val)) = token.split_once('=')
            && is_exact_listed_flag(cmd, flag)
        {
            if refuses_flag_value(cmd, flag, val) {
                return true;
            }
            i += 1;
            continue;
        }
        if is_standalone_short_cluster(cmd, token) {
            if tokens.get(i + 1).map(Token::as_str).is_some_and(names_outside_project) {
                return true;
            }
            i += 1;
            continue;
        }
        if !token.starts_with("--") && token.len() > 2 && crate::registry::policy::declares_valued(cmd, &token[..2]) {
            if refuses_glued_short_value(cmd, token, tokens.get(i + 1).map(Token::as_str)) {
                return true;
            }
            i += 1;
            continue;
        }
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn compiler_command_list_covers_every_file_under_commands_compile() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("commands/compile");
        let mut names = Vec::new();
        for entry in std::fs::read_dir(&dir).expect("read commands/compile") {
            let path = entry.expect("entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                continue;
            }
            let doc: toml::Value = toml::from_str(&std::fs::read_to_string(&path).expect("read")).expect("parse");
            for cmd in doc.get("command").and_then(toml::Value::as_array).expect("commands") {
                names.push(cmd.get("name").and_then(toml::Value::as_str).expect("name").to_string());
            }
        }
        names.sort();
        let expected: Vec<String> = COMPILER_COMMANDS.iter().map(|s| (*s).to_string()).collect();
        assert_eq!(names, expected);
    }

    proptest! {
        #[test]
        fn passthrough_options_are_refused_for_every_compiler(
            cmd in prop::sample::select(COMPILER_COMMANDS),
            flag in prop::sample::select(PASSTHROUGH_PREFIXES),
            arg in "[a-zA-Z0-9_./-]{1,12}",
        ) {
            let separate = vec![Token::from_raw((*cmd).to_string()), Token::from_raw((*flag).to_string()), Token::from_raw(arg.clone())];
            prop_assert!(refuses_compiler_args(cmd, &separate));
            let attached = vec![Token::from_raw((*cmd).to_string()), Token::from_raw(format!("{flag}{arg}"))];
            prop_assert!(refuses_compiler_args(cmd, &attached));
        }

        #[test]
        fn unlisted_windows_slash_options_are_always_refused(
            cmd in prop::sample::select(COMPILER_COMMANDS),
            flag in "/[A-Za-z]{2,10}",
            value in "(/etc/x|/tmp/evil|foo\\.out)",
        ) {
            let lower = flag.to_ascii_lowercase();
            prop_assume!(
                cmd != "lld"
                    || (!LLD_WRITE_SLASH_FLAGS.contains(&lower.as_str())
                        && !LLD_COLON_OPTIONS.contains(&lower.as_str())
                        && lower != "/libpath")
            );
            let tokens = vec![Token::from_raw((*cmd).to_string()), Token::from_raw(format!("{flag}:{value}"))];
            prop_assert!(refuses_compiler_args(cmd, &tokens));
        }
    }
}
