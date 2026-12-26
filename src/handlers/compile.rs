use crate::parse::Token;
use crate::pathgate::{self, Role};
use crate::policy::consumes_next_value;
use crate::registry::types::OwnedPolicy;
use crate::verdict::{SafetyLevel, Verdict};

const LLD_WRITE_SLASH: &[&str] = &["out", "pdb", "implib", "lldmap", "reproduce", "manifestfile", "def", "map"];
const LLD_COLON_OPTS: &[&str] = &[
    "subsystem", "machine", "entry", "opt", "incremental", "debug", "guard", "stack", "heap", "align", "base", "defaultlib",
    "nodefaultlib", "export", "merge", "section",
];
const LLD_BARE_SLASH: &[&str] = &[
    "nologo", "debug", "release", "dll", "fixed", "largeaddressaware", "nxcompat", "dynamicbase", "highentropyva", "tsaware", "verbose",
    "force", "profile", "time", "map", "lldmap",
];

fn has_path_markers(text: &str) -> bool {
    text.contains(['/', '\\', '@', '~', '$', '`']) || text.contains("..")
}

fn is_plain_word(text: &str) -> bool {
    !text.is_empty() && !text.contains("..") && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
}

fn is_emcc_value(v: &str) -> bool {
    if let Some(inner) = v.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return inner.trim().is_empty()
            || inner.split(',').all(|item| {
                let item = item.trim();
                let unquoted = item
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .or_else(|| item.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                    .unwrap_or(item);
                is_plain_word(unquoted)
            });
    }
    v.split(',').all(is_plain_word)
}

fn is_emcc_setting(text: &str) -> bool {
    let (name, val) = text.split_once('=').map_or((text, None), |(n, v)| (n, Some(v)));
    name.len() >= 2
        && name.as_bytes()[0].is_ascii_uppercase()
        && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        && val.is_none_or(is_emcc_value)
}

fn is_lower_dash(s: &str, extra: &[u8]) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || extra.contains(&b))
}

fn is_allowed_family(cmd: &str, token: &str) -> bool {
    if has_path_markers(token) || token.contains(',') {
        return false;
    }
    let gcc = matches!(cmd, "gfortran" | "flang" | "emcc");
    match token.as_bytes() {
        [b'-', b'O', ..] => {
            let r = &token[2..];
            (gcc || matches!(cmd, "gnatmake" | "nasm" | "yasm" | "llc" | "opt"))
                && (r.is_empty() || r.bytes().all(|b| b.is_ascii_digit()) || matches!(r, "s" | "z" | "g" | "fast" | "x" | "v"))
        }
        _ if token.starts_with("-gnat") => cmd == "gnatmake" && token.len() > 5 && token[5..].bytes().all(|b| b.is_ascii_alphanumeric()),
        [b'-', b'g', ..] => {
            (gcc || matches!(cmd, "gnatmake" | "as" | "nasm" | "yasm"))
                && token[2..].bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        }
        [b'-', b'W', ..] => (gcc || matches!(cmd, "as" | "nasm" | "yasm")) && is_lower_dash(&token[2..], b"+"),
        [b'-', b'w', b'+' | b'-', ..] => cmd == "nasm" && is_lower_dash(&token[3..], b""),
        [b'-', b'f', ..] => {
            gcc && !token[2..].starts_with("plugin")
                && !token[2..].starts_with("pass-plugin")
                && !token[2..].starts_with("use-ld")
                && is_lower_dash(&token[2..], b"")
        }
        [b'-', b'm', ..] => gcc && !token.starts_with("-mllvm") && !token.starts_with("-module-dir") && is_lower_dash(&token[2..], b""),
        _ => token.strip_prefix("-std=").is_some_and(|v| gcc && is_plain_word(v)),
    }
}

fn is_elf_origin_rpath(value: &str) -> bool {
    let rest = value.strip_prefix("$ORIGIN").or_else(|| value.strip_prefix("${ORIGIN}"));
    rest.is_some_and(|r| {
        (r.is_empty() || r.starts_with('/'))
            && !r.contains(['$', '`', '~', '@', '\\', '\0', '\n', '\r'])
            && !crate::cst::check::is_opaque_value(r)
    })
}

fn value_is_refused(cmd: &str, flag: &str, value: &str, raw_eq: Option<&str>) -> bool {
    if value.is_empty() || value.starts_with('@') {
        return true;
    }
    if cmd == "lld" && matches!(flag, "-rpath" | "--rpath") && is_elf_origin_rpath(value) {
        return false;
    }
    if let Some(role) = pathgate::declared_flag_role(cmd, flag).filter(|r| *r != Role::Ignore) {
        return pathgate::judge_flag_value(cmd, flag, role, value)
            || raw_eq.is_some_and(|raw| pathgate::judge_flag_value(cmd, flag, role, raw));
    }
    if flag == "-l" {
        return value.starts_with('-')
            || has_path_markers(value)
            || !value.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.:+-".contains(&b));
    }
    has_path_markers(value)
}

fn lld_colon_option(invoked: &str, name: &str, value: &str) -> bool {
    if invoked != "lld-link" || value.is_empty() || value.starts_with('@') {
        return false;
    }
    let lo = name.to_ascii_lowercase();
    match lo.as_str() {
        f if LLD_WRITE_SLASH.contains(&f) => !pathgate::judge_operand(Role::Write, value),
        "libpath" => !pathgate::judge_operand(Role::Read, value),
        f => LLD_COLON_OPTS.contains(&f) && !has_path_markers(value),
    }
}

fn slash_option_outcome(invoked: &str, token: &str) -> Option<bool> {
    if let Some((flag, value)) = token.split_once(':') {
        return Some(lld_colon_option(invoked, &flag[1..], value));
    }
    (invoked == "lld-link" && !token[1..].contains('/')).then(|| LLD_BARE_SLASH.contains(&token[1..].to_ascii_lowercase().as_str()))
}

fn operands_denied(cmd: &str, invoked: &str, tokens: &[Token], operands: &[&str], has_output: bool) -> bool {
    if matches!(cmd, "emar" | "llvm-ar") {
        return pathgate::handlers::ar_archive(tokens);
    }
    operands.iter().enumerate().any(|(idx, op)| {
        let role = match (cmd, invoked) {
            (_, "gnatprep") if idx == 1 => Role::Write,
            (_, "gnatchop") if operands.len() >= 2 && idx + 1 == operands.len() => Role::Write,
            ("llc" | "llvm-as" | "llvm-dis" | "llvm-strip", _) if !has_output => Role::Write,
            ("llvm-objcopy", _) if idx + 1 == operands.len() => Role::Write,
            ("llvm-ranlib", _) => Role::Write,
            _ => Role::Read,
        };
        pathgate::judge_operand(role, op)
    })
}

fn wl_passthrough_ok(parts: &[&str], has_outside_operand: bool) -> bool {
    if parts.is_empty() || parts.iter().any(|p| p.is_empty() || p.starts_with('@')) {
        return false;
    }
    let Some(policy) = crate::registry::command_policy("lld") else {
        return false;
    };
    let tokens: Vec<Token> = std::iter::once("ld.lld")
        .chain(parts.iter().copied())
        .map(|w| Token::from_raw(w.to_string()))
        .collect();
    dispatch_inner("lld", &tokens, policy, SafetyLevel::SafeWrite, &[], true, has_outside_operand).is_allowed()
}

fn is_safe_gnat_carg(token: &str) -> bool {
    is_allowed_family("gfortran", token)
        || is_allowed_family("gnatmake", token)
        || matches!(token, "-fPIC" | "-pipe" | "-pedantic" | "-w" | "-v")
}

fn consume_option(
    cmd: &str,
    invoked: &str,
    policy: &OwnedPolicy,
    write_flags: &[String],
    tokens: &[Token],
    i: usize,
    flags: &mut (bool, bool, bool),
    forbid_glued_outside: bool,
) -> Option<usize> {
    let token = tokens[i].as_str();
    if token.starts_with("-mllvm") || token.starts_with("--mllvm") {
        return None;
    }
    let has_s = |f: &str| policy.standalone.iter().any(|s| s == f);
    let has_v = |f: &str| policy.valued.iter().any(|v| v == f);
    let outside_next = || {
        forbid_glued_outside
            || tokens
                .get(i + 1)
                .map(Token::as_str)
                .is_some_and(|n| !n.starts_with('-') && (n.is_empty() || pathgate::judge_operand(Role::Exec, n)))
    };
    let mut note = |flag: &str, step: usize| {
        if !flags.1 && matches!(flag, "-o" | "-disable-output" | "--disable-output") {
            flags.0 = true;
        }
        flags.2 |= write_flags.iter().any(|w| w == flag);
        step
    };
    if cmd == "emcc" && token == "-s" {
        return tokens.get(i + 1).map(Token::as_str).filter(|v| is_emcc_setting(v)).map(|_| 2);
    }
    if cmd == "emcc" && token.strip_prefix("-s").is_some_and(is_emcc_setting) {
        return Some(1);
    }
    if has_v(token) && !has_s(token) {
        let next = tokens.get(i + 1);
        let val = next.map(Token::as_str)?;
        return ((consumes_next_value(next) || val == "-") && !value_is_refused(cmd, token, val, None)).then(|| note(token, 2));
    }
    if has_s(token) {
        return Some(note(token, 1));
    }
    if let Some((flag, val)) = token.split_once('=').filter(|(f, _)| has_v(f)) {
        let raw_eq = (flag.len() == 2 && flag.starts_with('-')).then_some(&token[2..]);
        return (!value_is_refused(cmd, flag, val, raw_eq)).then(|| note(flag, 1));
    }
    if cmd == "lld"
        && let Some((flag, val)) = token.split_once(':')
    {
        let ok = if has_v(flag) {
            !value_is_refused(cmd, flag, val, None)
        } else {
            let name = flag.trim_start_matches('-');
            !name.is_empty() && lld_colon_option(invoked, name, val)
        };
        return ok.then(|| note(flag, 1));
    }
    if invoked == "lld-link" && !token.starts_with("--") && LLD_BARE_SLASH.contains(&token[1..].to_ascii_lowercase().as_str()) {
        return Some(1);
    }
    if is_allowed_family(cmd, token) {
        return Some(1);
    }
    if policy.tolerance.single_dash_words || token.starts_with("--") || token.len() <= 2 {
        return None;
    }
    if token[1..].bytes().all(|b| std::str::from_utf8(&[b'-', b]).is_ok_and(has_s)) {
        return (matches!(cmd, "emar" | "llvm-ar") || !outside_next()).then_some(1);
    }
    if cmd == "lld" && (token == "-map" || token.starts_with("-map=")) {
        return None;
    }
    let f = policy
        .valued
        .iter()
        .filter(|f| f.starts_with('-') && !f.starts_with("--") && f.len() < token.len() && token.starts_with(f.as_str()))
        .max_by_key(|f| f.len())?;
    let (flag, rest) = (&token[..f.len()], &token[f.len()..]);
    if flag == "-l" && (token.starts_with("-load") || token.starts_with("-lto") || token.starts_with("-lazy")) {
        return None;
    }
    let llvm_single_dash = matches!(cmd, "lld" | "llc" | "opt") || cmd.starts_with("llvm-");
    if llvm_single_dash && flag.len() == 2 && flag != "-l" && !rest.starts_with(['.', '/', '~', '=']) {
        return None;
    }
    let bad = rest.strip_prefix('=').map_or_else(
        || {
            rest.starts_with('-')
                || (flag.len() == 2 && !rest.starts_with(['.', '/']) && (rest.contains('~') || rest.contains("..")))
                || (rest.contains('=') && !(matches!(flag, "-D" | "-d") && cmd != "gnatmake"))
                || value_is_refused(cmd, flag, rest, None)
                || (rest.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) && outside_next())
        },
        |val| value_is_refused(cmd, flag, val, Some(rest)),
    );
    (!bad).then(|| note(flag, 1))
}

pub(crate) fn dispatch(cmd: &str, tokens: &[Token], policy: &OwnedPolicy, base_level: SafetyLevel, write_flags: &[String]) -> Verdict {
    dispatch_inner(cmd, tokens, policy, base_level, write_flags, false, false)
}

fn dispatch_inner(
    cmd: &str,
    tokens: &[Token],
    policy: &OwnedPolicy,
    base_level: SafetyLevel,
    write_flags: &[String],
    wl_mode: bool,
    forbid_glued_outside: bool,
) -> Verdict {
    if tokens.len() == 1 {
        return if policy.bare { Verdict::Allowed(base_level) } else { Verdict::Denied };
    }
    if policy.max_positional == Some(0) {
        return if tokens[1..].iter().all(|t| policy.standalone.iter().any(|s| s == t.as_str())) {
            Verdict::Allowed(base_level)
        } else {
            Verdict::Denied
        };
    }
    let invoked = tokens.first().map_or(cmd, |t| t.command_name());
    let (mut flags, mut operands, mut wl_parts, mut i, mut in_cargs) = ((false, false, false), Vec::new(), Vec::new(), 1, false);
    while i < tokens.len() {
        let token = tokens[i].as_str();
        if in_cargs {
            if token == "-margs" {
                in_cargs = false;
                i += 1;
                continue;
            }
            if is_safe_gnat_carg(token) {
                i += 1;
                continue;
            }
            return Verdict::Denied;
        }
        if invoked == "gnatmake" && token == "-cargs" {
            in_cargs = true;
            i += 1;
            continue;
        }
        if !wl_mode
            && matches!(cmd, "gfortran" | "flang" | "emcc")
            && let Some(rest) = token.strip_prefix("-Wl,")
        {
            if rest.is_empty() {
                return Verdict::Denied;
            }
            let parts: Vec<&str> = rest.split(',').collect();
            if parts.iter().any(|p| p.is_empty() || p.starts_with('@')) {
                return Verdict::Denied;
            }
            wl_parts.extend(parts);
            i += 1;
            continue;
        }
        match token {
            "--" => flags.1 = true,
            t if t.starts_with('/') => match slash_option_outcome(invoked, t) {
                Some(true) => {}
                Some(false) => return Verdict::Denied,
                None => operands.push(t),
            },
            t if !t.starts_with('-') || t == "-" => operands.push(t),
            _ => match consume_option(cmd, invoked, policy, write_flags, tokens, i, &mut flags, forbid_glued_outside) {
                Some(step) => {
                    i += step;
                    continue;
                }
                None => return Verdict::Denied,
            },
        }
        i += 1;
    }
    if !wl_parts.is_empty() && !wl_passthrough_ok(&wl_parts, operands.iter().any(|op| pathgate::judge_operand(Role::Exec, op))) {
        return Verdict::Denied;
    }
    let denied_operands = if wl_mode {
        operands.iter().any(|op| pathgate::judge_operand(Role::Exec, op))
    } else {
        operands_denied(cmd, invoked, tokens, &operands, flags.0)
    };
    if policy.max_positional.is_some_and(|max| operands.len() > max) || denied_operands {
        return Verdict::Denied;
    }
    Verdict::Allowed(if flags.2 { SafetyLevel::SafeWrite } else { base_level })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn family_matcher_never_accepts_path_markers_or_plugin_flags(
            cmd in prop::sample::select(vec!["gfortran", "flang", "emcc", "gnatmake", "nasm", "yasm", "lld", "llc", "opt"]),
            bad in prop::sample::select(vec![
                "-fplugin=x", "-fplugin-arg-foo", "-fpass-plugin=x", "-fuse-ld=lld", "-wrapper", "-B/tmp/x",
                "-specs=/tmp/x", "-load", "-Wl,-Map,/etc/x", "-Wall/x", "-f/tmp", "-m~", "-std=../x",
                "-gnat../x", "-sPRE_JS=/tmp/x", "-sEXPORTED_FUNCTIONS=@/tmp/x", "-specs",
            ]),
        ) {
            prop_assert!(!is_allowed_family(cmd, bad), "{cmd} {bad}");
            if let Some(rest) = bad.strip_prefix("-s") { prop_assert!(!is_emcc_setting(rest), "emcc -s {bad}"); }
        }

        #[test]
        fn unlisted_windows_slash_options_are_always_refused(
            invoked in prop::sample::select(vec!["gfortran", "emcc", "lld-link", "ld.lld", "nasm"]),
            flag in "/[A-Za-z]{2,10}",
            value in "(/etc/x|/tmp/evil|foo\\.out)",
        ) {
            let lo = flag[1..].to_ascii_lowercase();
            prop_assume!(invoked != "lld-link" || (!LLD_WRITE_SLASH.contains(&lo.as_str()) && !LLD_COLON_OPTS.contains(&lo.as_str()) && lo != "libpath"));
            prop_assert_eq!(slash_option_outcome(invoked, &format!("{flag}:{value}")), Some(false));
        }
    }
}
