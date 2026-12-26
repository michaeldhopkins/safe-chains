//! Behavioral profile resolver for `rustc` (`BehaviorHook::Rustc`).

use super::capability::{executes, observe_process, observes, observes_path, overwrites, worst};
use super::locus::{classify_locus, write_locus};
use super::path_verdicts::is_the_projects_own_code;
use crate::engine::facet::{Capability, ExecutionTrust, LocalLocus, Profile, Scale};
use crate::parse::Token;
use crate::policy::consumes_next_value;

const EMIT_KINDS: &[&str] = &["asm", "llvm-bc", "dep-info", "link", "llvm-ir", "metadata", "mir", "obj", "thin-link-bitcode"];
const CRATE_TYPES: &[&str] = &["bin", "lib", "rlib", "dylib", "cdylib", "staticlib", "proc-macro"];
const EDITIONS: &[&str] = &["2015", "2018", "2021", "2024", "future"];
const CAP_LINTS: &[&str] = &["allow", "warn", "force-warn", "deny", "forbid"];
const SAFE_CODEGEN_VALUE_REQUIRED: &[&str] = &["opt-level", "debuginfo", "codegen-units", "panic", "strip", "target-cpu", "target-feature"];
const SAFE_CODEGEN_VALUE_OPTIONAL: &[&str] =
    &["debug-assertions", "overflow-checks", "lto", "embed-bitcode", "force-frame-pointers", "prefer-dynamic"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Empty,
    Info,
    Compile,
    Mixed,
}

impl Mode {
    fn mark_info(&mut self) {
        *self = match *self {
            Self::Empty | Self::Info => Self::Info,
            Self::Compile | Self::Mixed => Self::Mixed,
        };
    }

    fn mark_compile(&mut self) {
        *self = match *self {
            Self::Empty | Self::Compile => Self::Compile,
            Self::Info | Self::Mixed => Self::Mixed,
        };
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EmitState {
    None,
    PathedOnly,
    HasUnpathed,
}

struct ParsedRustc<'a> {
    mode: Mode,
    has_output_file: bool,
    emit_state: EmitState,
    sources: Vec<&'a str>,
    write_paths: Vec<&'a str>,
    out_dirs: Vec<&'a str>,
    target_specs: Vec<&'a str>,
}

impl ParsedRustc<'_> {
    fn new() -> Self {
        Self {
            mode: Mode::Empty,
            has_output_file: false,
            emit_state: EmitState::None,
            sources: Vec::new(),
            write_paths: Vec::new(),
            out_dirs: Vec::new(),
            target_specs: Vec::new(),
        }
    }

    fn outputs_to_default_cwd(&self) -> bool {
        !self.has_output_file && self.out_dirs.is_empty() && !matches!(self.emit_state, EmitState::PathedOnly)
    }

    fn is_pure_info(&self) -> bool {
        self.mode == Mode::Info
            && self.sources.is_empty()
            && !self.has_output_file
            && self.out_dirs.is_empty()
            && self.write_paths.is_empty()
            && self.target_specs.is_empty()
    }
}

pub(super) fn resolve_rustc(tokens: &[Token]) -> Profile {
    let start = if tokens
        .get(1)
        .is_some_and(|t| t.as_str().strip_prefix('+').is_some_and(crate::envvars::is_toolchain_name))
    {
        2
    } else {
        1
    };
    let args = &tokens[start..];
    if args.is_empty() {
        return worst("rustc: bare invocation waits for input — worst-cased (§0)");
    }
    if args.iter().any(|t| t.as_str().starts_with('@')) {
        return worst("rustc: response file (@argfile) cannot be inspected — worst-cased (§0)");
    }
    let Some(parsed) = parse_args(args) else {
        return worst("rustc: unlisted flag or invalid option value — worst-cased (§0)");
    };
    if parsed.is_pure_info() {
        return observe_process("rustc: prints version, help, or error documentation and exits");
    }
    if parsed.mode == Mode::Info || parsed.mode == Mode::Mixed || parsed.sources.is_empty() {
        return worst("rustc: missing source file or mixed informational flag — worst-cased (§0)");
    }

    let mut caps: Vec<Capability> = Vec::new();
    for src in &parsed.sources {
        if *src == "-" {
            return worst("rustc: source from stdin can come from anywhere — worst-cased (§0)");
        }
        // A source decides what else the compiler reads and prints (`include!`), so it is judged
        // as code, by the rule `cargo --manifest-path` takes: the project's own, or asked about.
        if !is_the_projects_own_code(src) {
            return worst("rustc: the source is not the project's own — worst-cased (§0)");
        }
        caps.push(observes_path(src, Scale::Single, "rustc reads the source file"));
    }
    for spec_path in &parsed.target_specs {
        caps.push(executes(classify_locus(spec_path), ExecutionTrust::CallerFile, "rustc loads target specification"));
    }
    for dest in parsed.write_paths.iter().chain(parsed.out_dirs.iter()) {
        caps.push(overwrites(write_locus(dest), Scale::Single, false));
    }
    if parsed.outputs_to_default_cwd() {
        caps.push(overwrites(write_locus("."), Scale::Single, false));
    }
    Profile::of(caps)
}

fn parse_args(args: &[Token]) -> Option<ParsedRustc<'_>> {
    let mut out = ParsedRustc::new();
    let mut flags_done = false;
    let mut i = 0;
    while i < args.len() {
        let word = args[i].as_str();
        if !flags_done && word == "--" {
            flags_done = true;
            i += 1;
        } else if !flags_done && word.starts_with('+') {
            return None;
        } else if flags_done || word == "-" || !word.starts_with('-') {
            out.sources.push(word);
            i += 1;
        } else if word.starts_with("--") {
            i += parse_long(args, i, &mut out)?;
        } else {
            i += parse_short_cluster(args, i, &mut out)?;
        }
    }
    Some(out)
}

fn next_arg(args: &[Token], idx: usize) -> Option<&str> {
    let tok = args.get(idx)?;
    consumes_next_value(Some(tok)).then_some(tok.as_str()).filter(|s| !s.is_empty())
}

fn parse_long<'a>(args: &'a [Token], i: usize, out: &mut ParsedRustc<'a>) -> Option<usize> {
    let raw = args[i].as_str();
    let (flag, eq_val) = raw.split_once('=').map_or((raw, None), |(f, v)| (f, Some(v)));
    match (flag, eq_val) {
        ("--help" | "--version", None) => {
            out.mode.mark_info();
            return Some(1);
        }
        ("--verbose", None) => return Some(1),
        ("--test", None) => {
            out.mode.mark_compile();
            return Some(1);
        }
        ("--help" | "--version" | "--verbose" | "--test", Some(_)) => return None,
        _ => {}
    }
    let (val, step) = match eq_val {
        Some(v) if !v.is_empty() => (v, 1),
        Some(_) => return None,
        None => (next_arg(args, i + 1)?, 2),
    };
    apply_long_valued(flag, val, out)?;
    Some(step)
}

fn apply_long_valued<'a>(flag: &str, val: &'a str, out: &mut ParsedRustc<'a>) -> Option<()> {
    match flag {
        "--out-dir" => out.out_dirs.push(val),
        "--emit" => apply_emit(val, out)?,
        "--edition" => {
            if !EDITIONS.contains(&val) {
                return None;
            }
            out.mode.mark_compile();
        }
        "--crate-type" => {
            if !val.split(',').all(|p| CRATE_TYPES.contains(&p)) {
                return None;
            }
            out.mode.mark_compile();
        }
        "--crate-name" => {
            if !val.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')) {
                return None;
            }
            out.mode.mark_compile();
        }
        "--cfg" | "--check-cfg" => {
            if val.contains(['\0', '$']) || crate::cst::check::is_opaque_value(val) {
                return None;
            }
            out.mode.mark_compile();
        }
        "--allow" | "--warn" | "--force-warn" | "--deny" | "--forbid" => {
            if !is_lint_spec(val) {
                return None;
            }
            out.mode.mark_compile();
        }
        "--cap-lints" => {
            if !CAP_LINTS.contains(&val) {
                return None;
            }
            out.mode.mark_compile();
        }
        "--color" => {
            if !matches!(val, "auto" | "always" | "never") {
                return None;
            }
            out.mode.mark_compile();
        }
        "--error-format" => {
            if !matches!(val, "human" | "json" | "short") {
                return None;
            }
            out.mode.mark_compile();
        }
        "--json" => {
            if !val.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ',' | ':')) {
                return None;
            }
            out.mode.mark_compile();
        }
        "--diagnostic-width" => {
            if !val.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            out.mode.mark_compile();
        }
        "--explain" => {
            if !val.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')) {
                return None;
            }
            out.mode.mark_info();
        }
        "--target" => {
            if !is_plain_triple(val) {
                out.target_specs.push(val);
            }
            out.mode.mark_compile();
        }
        _ => return None,
    }
    Some(())
}

fn parse_short_cluster<'a>(args: &'a [Token], i: usize, out: &mut ParsedRustc<'a>) -> Option<usize> {
    let raw = args[i].as_str();
    let tail = raw.strip_prefix('-').filter(|t| !t.is_empty() && t.is_ascii())?;
    let bytes = tail.as_bytes();
    let mut k = 0;
    while k < bytes.len() {
        let b = bytes[k];
        match b {
            b'h' | b'V' => {
                out.mode.mark_info();
                k += 1;
            }
            b'v' => k += 1,
            b'g' | b'O' => {
                out.mode.mark_compile();
                k += 1;
            }
            b'o' | b'A' | b'W' | b'D' | b'F' | b'C' => {
                let glued = &tail[k + 1..];
                let (val, step) = if glued.is_empty() { (next_arg(args, i + 1)?, 2) } else { (glued, 1) };
                apply_short_valued(b, val, out)?;
                return Some(step);
            }
            _ => return None,
        }
    }
    Some(1)
}

fn apply_short_valued<'a>(flag: u8, val: &'a str, out: &mut ParsedRustc<'a>) -> Option<()> {
    match flag {
        b'o' => {
            out.has_output_file = true;
            if let Some(after) = val.strip_prefix('=') {
                if after.is_empty() {
                    return None;
                }
                out.write_paths.push(after);
            }
            out.write_paths.push(val);
        }
        b'A' | b'W' | b'D' | b'F' => {
            if !is_lint_spec(val) {
                return None;
            }
            out.mode.mark_compile();
        }
        b'C' => {
            if !is_safe_codegen_opt(val) {
                return None;
            }
            out.mode.mark_compile();
        }
        _ => return None,
    }
    Some(())
}

fn apply_emit<'a>(spec: &'a str, out: &mut ParsedRustc<'a>) -> Option<()> {
    for part in spec.split(',') {
        if part.is_empty() {
            return None;
        }
        if let Some((kind, path)) = part.split_once('=') {
            if !EMIT_KINDS.contains(&kind) || path.is_empty() {
                return None;
            }
            if out.emit_state == EmitState::None {
                out.emit_state = EmitState::PathedOnly;
            }
            out.write_paths.push(path);
        } else {
            if !EMIT_KINDS.contains(&part) {
                return None;
            }
            out.emit_state = EmitState::HasUnpathed;
        }
    }
    Some(())
}

fn is_lint_spec(val: &str) -> bool {
    !val.starts_with('-') && val.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':' | ','))
}

fn is_plain_triple(val: &str) -> bool {
    !val.ends_with(".json")
        && !val.contains(['/', '\\', '.', '~', '$'])
        && val.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}

fn is_safe_codegen_opt(val: &str) -> bool {
    let (key, opt_val) = val.split_once('=').map_or((val, None), |(k, v)| (k, Some(v)));
    if SAFE_CODEGEN_VALUE_REQUIRED.contains(&key) {
        return opt_val
            .is_some_and(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | ',')));
    }
    if SAFE_CODEGEN_VALUE_OPTIONAL.contains(&key) {
        return opt_val.is_none_or(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')));
    }
    false
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn toks(words: &[&str]) -> Vec<Token> {
        words.iter().map(|w| Token::from_raw((*w).to_string())).collect()
    }

    fn resolve_line(line: &str) -> crate::verdict::Verdict {
        let words: Vec<&str> = line.split_whitespace().collect();
        let profile = resolve_rustc(&toks(&words));
        crate::engine::bridge::project(&profile)
    }

    proptest! {
        #[test]
        fn every_write_flag_spelling_places_its_target_identically(
            target in prop::sample::select(vec![
                "out", ".scratch/out", "missing_sub/out", "../../x", "/etc/passwd", "~/.ssh/authorized_keys", ".git/hooks/pre-commit", ".envrc", "$OUT",
            ]),
            kind in prop::sample::select(vec!["asm", "dep-info", "link", "llvm-bc", "llvm-ir", "metadata", "mir", "obj", "thin-link-bitcode"]),
        ) {
            let o_space = resolve_line(&format!("rustc -o {target} x.rs"));
            let o_glued = resolve_line(&format!("rustc -o{target} x.rs"));
            let dir_space = resolve_line(&format!("rustc --out-dir {target} x.rs"));
            let dir_eq = resolve_line(&format!("rustc --out-dir={target} x.rs"));
            let emit_space = resolve_line(&format!("rustc --emit {kind}={target} x.rs"));
            let emit_eq = resolve_line(&format!("rustc --emit={kind}={target} x.rs"));
            prop_assert_eq!(o_space, o_glued);
            prop_assert_eq!(o_space, dir_space);
            prop_assert_eq!(dir_space, dir_eq);
            prop_assert_eq!(emit_space, emit_eq);
            prop_assert_eq!(o_space, emit_eq);
        }

        #[test]
        fn disallowed_codegen_and_exec_flags_always_deny(
            flag in prop::sample::select(vec![
                "-C linker=/tmp/evil",
                "-Clinker=/tmp/evil",
                "-Clinker /tmp/evil",
                "-C link-arg=-fuse-ld=/tmp/evil",
                "-C link-args=-v",
                "-C incremental=./inc",
                "-C profile-generate=./prof",
                "-C save-temps",
                "--codegen opt-level=3",
                "--codegen=linker=/tmp/evil",
                "-Z macro-backtrace",
                "-Zunpretty=expanded",
                "--extern proc=/tmp/lib.dylib",
                "--extern=proc=/tmp/lib.dylib",
                "-L /tmp/deps",
                "-Ldependency=/tmp/deps",
                "-l foo",
                "@argfile",
                "--sysroot /tmp/sys",
                "--sysroot=/tmp/sys",
                "--print sysroot",
                "--print link-args=/tmp/out",
            ]),
        ) {
            prop_assert_eq!(resolve_line(&format!("rustc {flag} x.rs")), crate::verdict::Verdict::Denied);
        }
    }
}
