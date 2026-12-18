use crate::engine::facet::{Capability, LocalLocus, Operation, Profile, Reversibility, Scale};
use crate::parse::{Token, has_unknown_content};
use crate::verdict::{SafetyLevel, Verdict};

pub(crate) fn alarm_exec_inner(tokens: &[Token]) -> Option<&[Token]> {
    if tokens.get(1).is_none_or(|t| t.as_str() != "-e") {
        return None;
    }
    let program = tokens.get(2)?;
    if has_unknown_content(program.as_str()) || !is_alarm_exec(program.as_str()) {
        return None;
    }
    let rest = tokens.get(3..).filter(|rest| !rest.is_empty())?;
    match rest.first().map(Token::as_str) {
        Some("--") => {
            let cmd = &rest[1..];
            (!cmd.is_empty()).then_some(cmd)
        }
        Some(cmd) if !cmd.starts_with('-') => Some(rest),
        _ => None,
    }
}

pub(crate) fn alarm_exec_profile(inner: &[Token]) -> Profile {
    let rendered = shell_words::join(inner.iter().map(Token::as_str));
    let verdict = crate::command_verdict(&rendered);
    let because = format!("runs `{rendered}`");
    if let Some(profile) = crate::engine::resolve::resolve(inner)
        && crate::engine::bridge::project(&profile) == verdict
    {
        return annotate(profile, &because);
    }
    match verdict {
        Verdict::Denied => denied(because),
        Verdict::Allowed(level) => from_legacy(level, because),
    }
}

fn annotate(mut profile: Profile, because: &str) -> Profile {
    if profile.capabilities.is_empty() {
        return denied(because.to_string());
    }
    for cap in &mut profile.capabilities {
        if !cap.because.contains(because) {
            cap.because = if cap.because.is_empty() { because.to_string() } else { format!("{because} — {}", cap.because) };
        }
    }
    profile
}

fn denied(because: String) -> Profile {
    let mut c = Capability::new(Operation::Destroy);
    c.scale = Scale::Unbounded;
    c.reversibility = Reversibility::Irreversible;
    c.locus.local = LocalLocus::Machine;
    c.because = because;
    Profile::of(vec![c])
}

fn from_legacy(level: SafetyLevel, because: String) -> Profile {
    let mut c = Capability::new(match level {
        SafetyLevel::Inert | SafetyLevel::SafeRead => Operation::Observe,
        SafetyLevel::SafeWrite => Operation::Create,
    });
    c.locus.local = match level {
        SafetyLevel::Inert => LocalLocus::Process,
        SafetyLevel::SafeRead | SafetyLevel::SafeWrite => LocalLocus::Worktree,
    };
    c.because = because;
    Profile::of(vec![c])
}

fn is_alarm_exec(program: &str) -> bool {
    let mut body = program.trim_ascii();
    if let Some(stripped) = body.strip_suffix(';') {
        body = stripped.trim_ascii_end();
    }
    let Some(after_alarm) = body.strip_prefix("alarm") else {
        return false;
    };
    if !after_alarm.starts_with(|c: char| c.is_ascii_whitespace()) {
        return false;
    }
    let after_alarm = after_alarm.trim_ascii_start();
    let digits = after_alarm.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || after_alarm.as_bytes()[..digits].iter().all(|&b| b == b'0') {
        return false;
    }
    let Some(after_semi) = after_alarm[digits..].trim_ascii_start().strip_prefix(';') else {
        return false;
    };
    let Some(after_exec) = after_semi.trim_ascii_start().strip_prefix("exec") else {
        return false;
    };
    after_exec.starts_with(|c: char| c.is_ascii_whitespace()) && after_exec.trim_ascii() == "@ARGV"
}

#[cfg(test)]
mod tests {
    use crate::is_safe_command;

    fn check(cmd: &str) -> bool {
        is_safe_command(cmd)
    }

    safe! {
        alarm_exec_cargo_test: "perl -e 'alarm 20; exec @ARGV' cargo test --lib x::",
        alarm_exec_cargo_test_after_double_dash: "perl -e 'alarm 20; exec @ARGV' -- cargo test --lib x::",
        alarm_exec_trailing_semicolon: "perl -e 'alarm 20; exec @ARGV;' cargo test --lib x::",
        alarm_exec_surrounding_whitespace: "perl -e '  alarm 20; exec @ARGV  ' cargo test --lib x::",
    }

    denied! {
        alarm_exec_rm_root: "perl -e 'alarm 20; exec @ARGV' rm -rf /",
        alarm_exec_system: "perl -e 'alarm 20; system @ARGV' cargo test --lib x::",
        alarm_exec_extra_statement: "perl -e 'alarm 20; exec @ARGV; print 1' cargo test --lib x::",
        alarm_exec_non_integer: "perl -e 'alarm 20.0; exec @ARGV' cargo test --lib x::",
        alarm_exec_plus_n: "perl -e 'alarm +20; exec @ARGV' cargo test --lib x::",
        alarm_exec_missing_n: "perl -e 'alarm; exec @ARGV' cargo test --lib x::",
        alarm_exec_zero: "perl -e 'alarm 0; exec @ARGV' cargo test --lib x::",
        alarm_exec_zero_padded: "perl -e 'alarm 00; exec @ARGV' cargo test --lib x::",
        alarm_exec_two_programs: "perl -e 'alarm 20; exec @ARGV' -e 'print 1' cargo test --lib x::",
        alarm_exec_flag_i: "perl -i -e 'alarm 20; exec @ARGV' cargo test --lib x::",
        alarm_exec_flag_n: "perl -n -e 'alarm 20; exec @ARGV' cargo test --lib x::",
        alarm_exec_flag_w: "perl -w -e 'alarm 20; exec @ARGV' cargo test --lib x::",
        alarm_exec_call_form: "perl -e 'alarm 20; exec(@ARGV)' cargo test --lib x::",
        alarm_exec_second_semicolon: "perl -e 'alarm 20; exec @ARGV;;' cargo test --lib x::",
    }

    #[test]
    fn alarm_exec_follows_the_inner_command() {
        for inner in [
            "cargo test --lib x::", "rm -rf x", "rm -rf /", "rm -rf ./node_modules", "git commit -F ~/.ssh/id_rsa", "unknown-cmd",
            "sudo id", "curl https://example.com",
        ] {
            let wrapped = format!("perl -e 'alarm 20; exec @ARGV' {inner}");
            assert_eq!(crate::command_verdict(&wrapped), crate::command_verdict(inner), "{wrapped}");
            let dashed = format!("perl -e 'alarm 20; exec @ARGV' -- {inner}");
            assert_eq!(crate::command_verdict(&dashed), crate::command_verdict(inner), "{dashed}");
        }
    }

    #[test]
    fn alarm_exec_explain_names_the_inner_command() {
        let approved = crate::facet_breakdown("perl -e 'alarm 20; exec @ARGV' cargo test --lib x::", false);
        assert!(approved.contains("cargo test --lib x::"), "{approved}");
        assert!(!approved.contains("no inspectable"), "{approved}");
        let refused = crate::facet_breakdown("perl -e 'alarm 20; exec @ARGV' rm -rf /", false);
        assert!(refused.contains("rm -rf /"), "{refused}");
        assert!(refused.contains("refused at"), "{refused}");
        let unresolvable = crate::facet_breakdown("perl -e 'alarm 20; exec @ARGV' unknown-cmd", false);
        assert!(unresolvable.contains("unknown-cmd"), "{unresolvable}");
        assert!(unresolvable.contains("refused at"), "{unresolvable}");
    }

    proptest::proptest! {
        #[test]
        fn the_deadline_wrapper_verdict_is_the_inner_commands(
            n in 1u32..100_000,
            gap in proptest::sample::select(vec![" ", "  ", "\t"]),
            trailing in proptest::bool::ANY,
            dashdash in proptest::bool::ANY,
            pad in proptest::sample::select(vec!["", " ", "\t"]),
            cmd in proptest::sample::select(vec![
                "cargo test --lib x::",
                "rm -rf /",
                "rm -rf x",
                "rm -rf ./node_modules",
                "git status",
                "echo hi",
                "unknown-cmd",
                "sudo id",
            ]),
        ) {
            let semi = if trailing { ";" } else { "" };
            let between = if dashdash { " -- " } else { " " };
            let program = format!("{pad}alarm{gap}{n};{gap}exec{gap}@ARGV{semi}{pad}");
            let wrapped = format!("perl -e '{program}'{between}{cmd}");
            proptest::prop_assert_eq!(crate::command_verdict(&wrapped), crate::command_verdict(cmd), "{}", wrapped);
        }

        #[test]
        fn anything_but_the_deadline_program_stays_refused(
            body in proptest::sample::select(vec![
                "alarm 20; system @ARGV",
                "alarm 20; exec @ARGV; print 1",
                "alarm 20.0; exec @ARGV",
                "alarm +20; exec @ARGV",
                "alarm; exec @ARGV",
                "alarm 0; exec @ARGV",
                "alarm 00; exec @ARGV",
                "alarm 20; exec(@ARGV)",
                "alarm 20; exec @ARGV;;",
                "system @ARGV",
            ]),
        ) {
            let cmd = format!("perl -e '{body}' cargo test --lib x::");
            proptest::prop_assert!(!crate::is_safe_command(&cmd), "{}", cmd);
        }

        #[test]
        fn a_flag_before_the_one_liner_does_not_delegate(
            flag in proptest::sample::select(vec!["-i", "-n", "-w", "-p", "-l", "-a", "-c"]),
        ) {
            let cmd = format!("perl {flag} -e 'alarm 20; exec @ARGV' cargo test --lib x::");
            proptest::prop_assert!(!crate::is_safe_command(&cmd), "{}", cmd);
        }

        #[test]
        fn a_second_e_program_does_not_delegate(extra in "[a-z]{1,8}") {
            let cmd = format!("perl -e 'alarm 20; exec @ARGV' -e '{extra}' cargo test --lib x::");
            proptest::prop_assert!(!crate::is_safe_command(&cmd), "{}", cmd);
        }

        #[test]
        fn a_single_argument_with_shell_metacharacters_does_not_approve(
            sep in proptest::sample::select(vec![";", "|", "&&", "||", "`", "\n", " "]),
            cmd in proptest::sample::select(vec!["ps", "fd", "rg", "df", "uname", "whoami", "echo", "ls", "pwd", "cat", "true"]),
        ) {
            let payload = format!("'a{sep}rm -rf ~ #{sep}/{cmd}'");
            let line = format!("perl -e 'alarm 20; exec @ARGV' {payload}");
            proptest::prop_assert!(!crate::is_safe_command(&line), "{line}");
            let dashed = format!("perl -e 'alarm 20; exec @ARGV' -- {payload}");
            proptest::prop_assert!(!crate::is_safe_command(&dashed), "{dashed}");
        }

        #[test]
        fn a_flag_after_the_one_liner_is_never_extracted_as_an_inner_command(
            flag in proptest::sample::select(vec!["-e", "-w", "-n", "-p", "-i", "-Mfoo", "-Ilib", "--foo", "-"]),
        ) {
            let tokens = vec![
                super::Token::from_test("perl"),
                super::Token::from_test("-e"),
                super::Token::from_test("alarm 20; exec @ARGV"),
                super::Token::from_test(flag),
                super::Token::from_test("ls"),
            ];
            proptest::prop_assert!(super::alarm_exec_inner(&tokens).is_none(), "{}", flag);
            let line = format!("perl -e 'alarm 20; exec @ARGV' {flag} ls");
            let breakdown = crate::facet_breakdown(&line, false);
            proptest::prop_assert!(!breakdown.contains(&format!("runs `{flag}")), "{}", breakdown);
        }
    }
}
