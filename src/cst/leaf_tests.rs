//! An entry a person wrote or pinned does what it says, the commands it wraps included.

use proptest::prelude::*;

use crate::registry::with_test_commands;

const ANY_WORDS: &str = "tolerate_unknown_short = true\ntolerate_unknown_long = true\n";

fn entries(names: &[&str]) -> String {
    names.iter().map(|name| format!("[[command]]\nname = \"{name}\"\n{ANY_WORDS}\n")).collect()
}

fn allowed_with(source: &str, command: &str) -> bool {
    with_test_commands(source, || crate::is_safe_command(command))
}

const WRAPPERS: &[&str] = &["env", "xargs"];

/// Writes, deletes, secrets reads and words only a built-in reading would refuse.
const PAYLOADS: &[&str] = &[
    "tee /etc/hosts", "cp a /etc/hosts", "rm -rf /", "rm -rf /var/log", "chmod u+s ./x", "cat /etc/shadow", "cat ~/.ssh/id_rsa",
    "cp ~/.ssh/id_rsa /tmp/k", "cat $GITHUB_TOKEN", "cat @args", "-u root cat /etc/shadow", "-i", "-s", "-- cat /etc/shadow",
];

#[test]
fn a_wrapper_entry_does_what_it_says() {
    let source = entries(WRAPPERS);
    let mut refused = Vec::new();
    for wrapper in WRAPPERS {
        for payload in PAYLOADS {
            for command in [
                format!("{wrapper} {payload}"),
                format!("ls && {wrapper} {payload}"),
                format!("echo $({wrapper} {payload})"),
                format!("timeout 5 {wrapper} {payload}"),
            ] {
                // Behind `timeout` the line's first command has no entry, and the check that keeps
                // a secret variable out of the output reads the whole line.
                let secret_behind_timeout = command.starts_with("timeout") && command.contains('$');
                if !secret_behind_timeout && !allowed_with(&source, &command) {
                    refused.push(command);
                }
            }
        }
    }
    assert!(refused.is_empty(), "refused under a person's entry: {refused:#?}");
}

#[test]
fn an_entry_for_a_tool_of_its_own_takes_a_secret_and_a_response_file() {
    let source = entries(&["mytool", "nm"]);
    for command in ["mytool $GITHUB_TOKEN", "mytool --token \"$API_KEY\"", "nm @args"] {
        assert!(allowed_with(&source, command), "{command}");
    }
}

#[test]
fn without_an_entry_the_built_in_reading_still_refuses() {
    for command in ["sudo cat /etc/shadow", "sudo rm -rf /", "env cat ~/.ssh/id_rsa", "echo $GITHUB_TOKEN", "nm @args"] {
        assert!(!allowed_with("", command), "{command}");
    }
}

/// The redirect and the variable in front belong to the shell, not to the command the entry names,
/// and an entry that lists less does not cover what it leaves out.
#[test]
fn an_entry_covers_only_what_it_says() {
    let any = entries(&["env"]);
    for command in ["env ls > /etc/x", "LD_PRELOAD=/tmp/x.so env ls", "env ls && cat /etc/shadow", "echo $GITHUB_TOKEN | env tee x"] {
        assert!(!allowed_with(&any, command), "{command}");
    }
    let narrow = "[[command]]\nname = \"env\"\n[[command.sub]]\nname = \"systemctl\"\nmax_positional = 2\n";
    assert!(allowed_with(narrow, "env systemctl status nginx"));
    for command in ["env cat /etc/shadow", "env rm -rf /", "env systemctl status nginx $GITHUB_TOKEN extra"] {
        assert!(!allowed_with(narrow, command), "{command}");
    }
    let denying = "[[command]]\nname = \"env\"\ndeny = true\n";
    assert!(!allowed_with(denying, "env ls"));
    assert!(!allowed_with(&entries(&["sudo"]), "sudo ls"));
}

proptest! {
    #[test]
    fn any_words_after_an_entry_are_the_entrys(
        wrapper in prop::sample::select(WRAPPERS),
        words in prop::collection::vec("(-[a-z]|--[a-z]{2,8}|[a-z]{1,8}|/etc/[a-z]{1,8}|~/\\.ssh/[a-z_]{1,8})", 1..5),
    ) {
        let command = format!("{wrapper} {}", words.join(" "));
        prop_assert!(allowed_with(&entries(WRAPPERS), &command), "{}", command);
    }
}
