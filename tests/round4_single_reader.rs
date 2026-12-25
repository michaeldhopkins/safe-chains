//! Round 4 single-reader regression and property tests: command-line values, short clusters,
//! colon-delimited flag values, `--` as a flag value, fail-closed zsh pattern flags, dotnet
//! logger restrictions, and lowering `when` clauses.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use proptest::prelude::*;
use safe_chains::is_safe_command;

#[test]
fn command_line_values_refuse_splitter_divergence_and_steep_takes_one_program_path() {
    for line in [
        r#"gotestsum --post-run-command 'git log "\--output=/Users/x/.zshrc"'"#,
        r#"gotestsum --post-run-command 'git diff "\--output=/Users/x/.zshrc"'"#,
        r#"gotestsum --post-run-command 'find . -name x "\-exec" git push {} +'"#,
        r#"gotestsum --post-run-command 'find . -name x "\-fprint" /Users/x/.zshrc'"#,
        r#"gotestsum --post-run-command 'find . -name x "\-delete"'"#,
        r#"gotestsum --post-run-command '"\/tmp/evil"'"#,
        r#"gotestsum --post-run-command 'python3 "\/tmp/evil.py"'"#,
        r#"gotestsum --post-run-command 'bash "\/tmp/evil.sh"'"#,
        r#"gotestsum --post-run-command 'node "\/tmp/evil.js"'"#,
        r#"gotestsum --post-run-command 'sort in "\-o/Users/x/.zshrc"'"#,
        r#"gotestsum --post-run-command 'cat "..\/..\/..\/.ssh\/id_rsa"'"#,
        r#"gotestsum --post-run-command 'cat ".\./x"'"#,
        r#"restic --password-command 'find ~ -name y"-delete"' snapshots"#,
        r#"restic --password-command 'git log x"--output=/Users/x/.zshrc"' snapshots"#,
        r#"RESTIC_PASSWORD_COMMAND='find . -name x"-delete"' restic snapshots"#,
        r#"export RESTIC_PASSWORD_COMMAND='find . -name x"-delete"'; restic snapshots"#,
        r#"restic --password-command 'sort x"-o/Users/x/.zshrc"' snapshots"#,
        r#"restic --password-command 'sh"asum" ./payload' snapshots"#,
        r#"restic --password-command 'rg x"--pre=/tmp/evil" pat' snapshots"#,
        r#"restic --password-command 'rg pat x\--pre=/tmp/evil' snapshots"#,
        r#"restic --password-command 'find . -name x"-exec" /tmp/evil {} +' snapshots"#,
        r#"restic --password-command 'find . -name x"-delete"' snapshots"#,
        r#"restic --password-command 'git log --format=x"--output=/Users/x/.zshrc"' snapshots"#,
        "gotestsum --post-run-command 'echo \"ok\"'",
        "gotestsum --post-run-command 'echo $HOME'",
        "gotestsum --post-run-command 'echo *'",
        "gotestsum --post-run-command 'echo ~'",
        "gotestsum --post-run-command $'echo\\tok'",
        "gotestsum --post-run-command $'echo\\nok'",
        "restic --password-command 'echo \"ok\"' snapshots",
        "RESTIC_PASSWORD_COMMAND='echo \"ok\"' restic snapshots",
        "steep check --steep-command /tmp/evil",
    ] {
        assert!(!is_safe_command(line), "`{line}` was approved");
    }
    for safe in [
        "gotestsum --post-run-command 'echo done'",
        "gotestsum --post-run-command 'git log --format=%H'",
        "gotestsum --post-run-command ./bin/tool",
        "restic --password-command 'echo done' snapshots",
        "RESTIC_PASSWORD_COMMAND='echo done' restic snapshots",
        "steep check --steep-command steep",
        "steep check --steep-command ./bin/steep",
    ] {
        assert!(is_safe_command(safe), "`{safe}` was refused");
    }
}

#[test]
fn short_clusters_stop_at_the_first_valued_letter_and_refuse_unknown_letters() {
    for line in [
        "rspec -oO /tmp/evil_spec.rb",
        "rspec -oe /tmp/evil_spec.rb",
        "cucumber -of /tmp/evil.feature",
        "hugo new -fb /etc/evil.md",
        "webpack -to /tmp/evil.js",
        "sphinx-build -bd /tmp/evil out",
        "sphinx-build -bd /etc/evil",
        "wget -zO /etc/passwd https://example.com/a",
        "wget -qeuse_askpass=/tmp/evil https://example.com/a",
        "wget -qi./.env https://example.com/a",
        "wget -bqi./.env https://example.com/a",
        "wget -4i./.env https://example.com/a",
        "yt-dlp -qa./.env",
        "aria2c -qi./.env",
        "curl -#K./cfg https://example.com/a",
    ] {
        assert!(!is_safe_command(line), "`{line}` was approved");
    }
    for safe in [
        "wget -Oindex.html https://example.com/a",
        "wget -Ofile.zip https://example.com/a",
        "wget -Agif,png https://example.com/a",
        "wget -qOinstall.sh https://example.com/a",
        "wget -Pcache.d https://example.com/a",
        "wget -Uwget/1.21 https://example.com/a",
        "wget -ologfile.txt https://example.com/a",
        "yt-dlp -omedia.mp4 https://example.com/v",
        "yt-dlp -oaudio.mp3 https://example.com/v",
        "aria2c -ofile.iso https://example.com/a",
        "aria2c -dfiles.d https://example.com/a",
    ] {
        assert!(is_safe_command(safe), "`{safe}` was refused");
    }
}

#[test]
fn colon_glued_flag_values_are_judged_after_the_colon() {
    for line in [
        "dotnet build -o:/Users/x/evil",
        "dotnet publish -o:/Users/x/evil",
        "dotnet pack -o:/Users/x/evil",
        "dotnet test -d:/Users/x/.zshrc",
        "dotnet test -s:/tmp/evil.runsettings",
    ] {
        assert!(!is_safe_command(line), "`{line}` was approved");
    }
    for safe in ["dotnet build -o:./out", "dotnet test -d:./diag.log"] {
        assert!(is_safe_command(safe), "`{safe}` was refused");
    }
}

#[test]
fn double_dash_after_a_valued_flag_walks_both_readings() {
    for line in [
        "rsync --exclude -- -e /tmp/evil host:x b",
        "rsync --exclude -- --rsh=/tmp/evil host:x b",
    ] {
        assert!(!is_safe_command(line), "`{line}` was approved");
    }
    assert!(is_safe_command("rsync --exclude '*.tmp' a b"));
}

#[test]
fn zsh_pattern_flags_fail_closed_on_unknown_syntax_before_hash() {
    for line in [
        "match=./a; [[ /etc/passwd = (`:`#b)(*) ]]; cat $match",
        "match=./a; [[ /etc/passwd = (`true`#b)(*) ]]; cat $match",
        "match=./a; [[ /etc/passwd = ($@#b)(*) ]]; cat $match",
        "match=./a; [[ /etc/passwd = ($*#b)(*) ]]; cat $match",
        "match=./a; [[ /etc/passwd = ($1#b)(*) ]]; cat $match",
        "match=./a; [[ /etc/passwd = ($(echo $(:))#b)(*) ]]; cat $match",
        "match=./a; [[ /etc/passwd = ($(echo $(true))#b)(*) ]]; cat $match",
        "match=./a; [[ /etc/passwd = (${e:-${f}}#b)(*) ]]; cat $match",
        "match=./a; [[ /etc/passwd = (${${:-}}#b)(*) ]]; cat $match",
    ] {
        assert!(!is_safe_command(line), "`{line}` was approved");
    }
    assert!(is_safe_command("match=./a; [[ /etc/passwd = (\\#b)(*) ]]; rm -rf $match"));
}

#[test]
fn dotnet_logger_refuses_quotes_percent_and_second_semicolon() {
    for line in [
        "dotnet test -l 'trx;\"LogFileName\"=/etc/x'",
        "dotnet test -l \"trx;'LogFileName'=/etc/x\"",
        "dotnet test -l 'trx%3BLogFileName=/etc/x'",
        "dotnet test --logger 'trx%3BLogFileName=/etc/x'",
        "dotnet test -l 'trx;verbosity=detailed;LogFileName=/etc/x'",
        "dotnet test -l 'trx;verbosity=detailed;verbosity=normal'",
    ] {
        assert!(!is_safe_command(line), "`{line}` was approved");
    }
    for safe in [
        "dotnet test -l trx",
        "dotnet test -l 'trx;LogFileName=./out.trx'",
        "dotnet test --logger 'console;verbosity=detailed'",
    ] {
        assert!(is_safe_command(safe), "`{safe}` was refused");
    }
}

#[test]
fn lowering_when_clause_does_not_read_another_flags_value() {
    for line in [
        "dart format -l --output=show ~/notes.txt",
        "dart format --style --output=show ~/notes.txt",
        "dotnet format --severity --folder /tmp/evil.sln",
    ] {
        assert!(!is_safe_command(line), "`{line}` was approved");
    }
    assert!(is_safe_command("dart format -l 80 --output=show ~/notes.txt"));
}

fn restic_split(input: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut in_quote: Option<char> = None;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(q) = in_quote {
            if c == q {
                words.push(std::mem::take(&mut current));
                in_quote = None;
            } else if q == '"' && c == '\\' {
                current.push(chars.next()?);
            } else {
                current.push(c);
            }
        } else if c == '\'' || c == '"' {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            in_quote = Some(c);
        } else if c == '\\' {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            if let Some(next) = chars.next() {
                words.push(next.to_string());
            }
        } else if c.is_whitespace() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
        } else {
            current.push(c);
        }
    }
    if in_quote.is_some() {
        return None;
    }
    if !current.is_empty() {
        words.push(current);
    }
    Some(words)
}

proptest! {
    #[test]
    fn any_accepted_command_line_value_splits_identically_under_all_three_readers(
        arg in "[a-zA-Z0-9 ./_:=,@%+\\\"'\\\\$~*\t\n-]{0,16}",
    ) {
        let value = format!("echo {arg}");
        let quoted = value.replace('\'', "'\\''");
        let cmd = format!("gotestsum --post-run-command '{quoted}'");
        if is_safe_command(&cmd) {
            let by_shell = shell_words::split(&value).ok();
            let by_ws: Vec<String> = value.split_whitespace().map(str::to_string).collect();
            let by_restic = restic_split(&value);
            prop_assert_eq!(by_shell.as_ref(), Some(&by_ws), "shell_words vs whitespace disagreed on {:?}", value);
            prop_assert_eq!(by_restic.as_ref(), Some(&by_ws), "restic_split vs whitespace disagreed on {:?}", value);
        }
    }
}
