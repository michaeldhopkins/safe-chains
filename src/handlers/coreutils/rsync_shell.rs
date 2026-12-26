use crate::parse::Token;
use crate::verdict::{SafetyLevel, Verdict};

const VALUED_SHORT: &[char] = &['B', 'e', 'f', 'M', 'T'];

pub(crate) fn names_a_program_to_run(tokens: &[Token]) -> bool {
    let mut words = tokens.iter().skip(1).map(Token::as_str);
    while let Some(word) = words.next() {
        if word == "--" {
            break;
        }
        if word == "--server" {
            return true;
        }
        let (is_shell, value) = if let Some(long) = word.strip_prefix("--") {
            let (name, glued) = long.split_once('=').map_or((long, None), |(name, value)| (name, Some(value)));
            if name != "rsh" && name != "rsync-path" && name != "filter" {
                continue;
            }
            let value = if glued.is_some() { glued } else { words.next() };
            if name == "filter" {
                if !value.is_some_and(is_non_file_filter_rule) {
                    return true;
                }
                continue;
            }
            (name == "rsh", value)
        } else if let Some(cluster) = word.strip_prefix('-') {
            let Some(at) = cluster.find(VALUED_SHORT) else {
                continue;
            };
            let glued = &cluster[at + 1..];
            if cluster[at..].starts_with('f') {
                let value = if glued.is_empty() { words.next() } else { Some(glued) };
                if !value.is_some_and(is_non_file_filter_rule) {
                    return true;
                }
                continue;
            }
            if !cluster[at..].starts_with('e') {
                if glued.is_empty() {
                    words.next();
                }
                continue;
            }
            (true, if glued.is_empty() { words.next() } else { Some(glued) })
        } else {
            continue;
        };
        let plain = match value {
            Some(value) if is_shell => remote_shell_verdict(value).is_allowed(),
            _ => false,
        };
        if !plain {
            return true;
        }
    }
    false
}

pub(crate) fn remote_shell_is_plain(value: &str) -> bool {
    let mut parts = value.split(' ');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some("ssh"), None, _, _) => true,
        (Some("ssh"), Some("-p"), Some(port), None) => !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()),
        (Some("ssh"), Some(arg), None, _) => arg
            .strip_prefix("-p")
            .is_some_and(|port| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit())),
        _ => false,
    }
}

pub(crate) fn remote_shell_verdict(value: &str) -> Verdict {
    if remote_shell_is_plain(value) { Verdict::Allowed(SafetyLevel::Inert) } else { Verdict::Denied }
}

fn is_non_file_filter_rule(rule: &str) -> bool {
    let rule = rule.trim_start();
    if rule.is_empty() {
        return false;
    }
    let first = rule.as_bytes()[0];
    if matches!(first, b'+' | b'-' | b'H' | b'S' | b'P' | b'R' | b'C' | b'!') {
        return rule.len() == 1 || matches!(rule.as_bytes()[1], b' ' | b',' | b'_');
    }
    let name = rule.split([' ', ',', '_']).next().unwrap_or_default();
    matches!(name.to_ascii_lowercase().as_str(), "include" | "exclude" | "hide" | "show" | "protect" | "risk" | "clear")
}

#[cfg(test)]
mod tests {
    use super::remote_shell_is_plain;
    use crate::command_verdict_in;
    use crate::is_safe_command;
    use crate::pathctx::PathCtx;
    use proptest::prelude::*;

    fn in_project(cmd: &str) -> bool {
        let root = format!("{}/work/proj", crate::process_home::var().unwrap_or_else(|_| "/Users/dev".into()));
        command_verdict_in(cmd, PathCtx::new(Some(root.clone()), crate::pathctx::Root::Known(root), None)).is_allowed()
    }

    fn check(cmd: &str) -> bool {
        is_safe_command(cmd)
    }

    safe! {
        rsync_shell_ssh: "rsync -e ssh x:foo dst/",
        rsync_shell_ssh_with_a_port: "rsync -e 'ssh -p 22' x:foo dst/",
        rsync_shell_long_ssh: "rsync --rsh=ssh x:foo dst/",
        rsync_shell_cluster_ssh: "rsync -avessh x:foo dst/",
        rsync_shell_env_ssh: "RSYNC_RSH=ssh rsync x:foo dst/",
        rsync_filter_exclude: "rsync -n --filter='- *.o' src/ dst/",
        rsync_filter_spaced_exclude: "rsync -n --filter '+ *.rs' src/ dst/",
    }

    denied! {
        rsync_shell_sh: "rsync -e sh x:foo dst/",
        rsync_shell_bash: "rsync -e bash x:foo dst/",
        rsync_shell_make: "rsync -e make x:foo dst/",
        rsync_shell_long_sh: "rsync --rsh=sh x:foo dst/",
        rsync_shell_long_spaced_sh: "rsync --rsh sh x:foo dst/",
        rsync_shell_cluster_sh: "rsync -avesh x:foo dst/",
        rsync_shell_cluster_spaced_sh: "rsync -ave sh x:foo dst/",
        rsync_shell_env_sh: "RSYNC_RSH=sh rsync x:foo dst/",
        rsync_shell_env_make: "env RSYNC_RSH=make rsync x:foo dst/",
        rsync_shell_proxy_command: "rsync -e 'ssh -o ProxyCommand=id' x:foo dst/",
        rsync_shell_remote_sh: "rsync -a -M-esh src/ dst/",
        rsync_shell_ssh_in_usr_bin: "rsync -e /usr/bin/ssh x:foo dst/",
        rsync_shell_project_script: "rsync -e ./x x:foo dst/",
        rsync_shell_long_project_script: "rsync --rsh=./x x:foo dst/",
        rsync_path_plain: "rsync --rsync-path=/usr/local/bin/rsync host:src/ dst/",
        rsync_path_bare: "rsync --rsync-path rsync host:src/ dst/",
        rsync_path_shell: "rsync --rsync-path='sh -c id' host:src/ dst/",
        rsync_path_spaced_shell: "rsync --rsync-path 'sudo rsync' host:src/ dst/",
        rsync_path_other_program: "rsync --rsync-path=/bin/sh host:src/ dst/",
        rsync_path_metacharacter: "rsync --rsync-path='rsync;id' host:src/ dst/",
        rsync_path_remote_option: "rsync -a -M--rsync-path=sh src/ dst/",
        rsync_local_server: "rsync --server src/ dst/",
        rsync_filter_merge: "rsync -n --filter='merge ~/.npmrc' src/ dst/",
        rsync_filter_merge_spaced: "rsync -n --filter 'merge,- ~/.aws/credentials' src/ dst/",
        rsync_filter_short_merge: "rsync -n --filter='. /etc/hosts' src/ dst/",
        rsync_filter_dir_merge: "rsync -n --filter='dir-merge,n- x' src/ dst/",
        rsync_filter_short_dir_merge: "rsync -n --filter=':n- x' src/ dst/",
        rsync_filter_underscore: "rsync -n --filter=merge_x src/ dst/",
        rsync_filter_short_flag_merge: "rsync -n -f '. x' src/ dst/",
        rsync_filter_cluster_merge: "rsync -nf. src/ dst/",
        rsync_filter_remote_merge: "rsync -n -M--filter=merge_x src/ dst/",
        rsync_filter_missing_value: "rsync -n src/ dst/ --filter",
        rsync_filter_path_like: "rsync -n --filter opencode.json src/ dst/",
        rsync_local_server_sender: "rsync --server --sender -vlogDtpre.iLsfxC . src/",
        rsync_local_server_after_options: "rsync -a --server src/ dst/",
        rsync_shell_ssh_with_a_config_file: "rsync -e 'ssh -p 22 -F ./cfg' x:foo dst/",
        rsync_shell_ssh_in_tmp: "rsync -e /tmp/ssh x:foo dst/",
        rsync_shell_project_program_outside: "rsync -e ../../x/ssh x:foo dst/",
        rsync_shell_project_program_with_options: "rsync -e '/tmp/x/tool -p 22' x:foo dst/",
    }

    #[test]
    fn only_ssh_or_ssh_with_port_is_a_plain_remote_shell() {
        assert!(remote_shell_is_plain("ssh"));
        assert!(remote_shell_is_plain("ssh -p 22"));
        assert!(remote_shell_is_plain("ssh -p 2222"));
        assert!(remote_shell_is_plain("ssh -p22"));
        assert!(remote_shell_is_plain("ssh -p2222"));
        for value in [
            "rsh", "sh", "bash", "make", "just", "", "/usr/bin/ssh", "./bin/tool", "ssh -o ProxyCommand=id", "ssh -oProxyCommand=id",
            "ssh -o LocalCommand=id", "ssh -F ./cfg", "ssh -S /tmp/s", "ssh 'x'", "ssh \"-p\" 2", "ssh;id", "ssh -p", "ssh -p abc",
            "ssh -p 22 -F ./cfg", "/tmp/ssh", "sshd", "ssh -o", "ssh x id", "ssh -l -F", "ssh -l-F", "ssh -l -o", "ssh -l --",
        ] {
            assert!(!remote_shell_is_plain(value), "{value}");
        }
    }

    #[test]
    fn every_rsync_path_and_project_remote_shell_is_refused() {
        for cmd in [
            "rsync -e ./bin/tool x:foo dst/",
            "rsync -e sub/dir/tool x:foo dst/",
            "rsync -e sub/../bin/tool x:foo dst/",
            "RSYNC_RSH=./bin/tool rsync x:foo dst/",
            "rsync -e 'scripts/../../evil' x:foo dst/",
            "rsync -e '.git/hooks/x' x:foo dst/",
            "rsync -e 'node_modules/.bin/x' x:foo dst/",
            "rsync --rsync-path=bin/rsync ./src/ ./dst/",
            "rsync --rsync-path=/usr/bin/rsync ./src/ ./dst/",
        ] {
            assert!(!in_project(cmd), "{cmd} was approved");
        }
    }

    proptest! {
        #[test]
        fn a_connect_program_is_refused_in_every_spelling(
            value in prop::sample::select(vec!["id", "cat", "echo", "sh", "make", "ssh", "rsh", "./evil"]),
            spelling in 0usize..3,
        ) {
            let line = match spelling {
                0 => format!("RSYNC_CONNECT_PROG={value} rsync rsync://x/foo dst/"),
                1 => format!("env RSYNC_CONNECT_PROG={value} rsync rsync://x/foo dst/"),
                _ => format!("export RSYNC_CONNECT_PROG={value}; rsync rsync://x/foo dst/"),
            };
            prop_assert!(!is_safe_command(&line), "{}", line);
        }

        #[test]
        fn a_remote_shell_variable_agrees_with_its_flag_in_every_spelling(
            value in prop::sample::select(vec!["id", "cat", "echo", "sh", "make", "ssh", "rsh", "./evil", "./bin/tool"]),
            spelling in 0usize..3,
        ) {
            let via_flag = format!("rsync -e {value} ./src/ ./dst/");
            let line = match spelling {
                0 => format!("RSYNC_RSH={value} rsync ./src/ ./dst/"),
                1 => format!("env RSYNC_RSH={value} rsync ./src/ ./dst/"),
                _ => format!("export RSYNC_RSH={value}; rsync ./src/ ./dst/"),
            };
            prop_assert_eq!(is_safe_command(&line), is_safe_command(&via_flag), "{} vs {}", line, via_flag);
        }

        #[test]
        fn a_remote_shell_other_than_ssh_is_never_approved(
            shell in prop::sample::select(vec!["sh", "bash", "zsh", "make", "just", "python3", "x", "rsh", "./x", "./bin/tool"]),
            spelling in 0usize..7,
        ) {
            let line = match spelling {
                0 => format!("rsync -e {shell} x:foo dst/"),
                1 => format!("rsync -e{shell} x:foo dst/"),
                2 => format!("rsync -ave {shell} x:foo dst/"),
                3 => format!("rsync -ave{shell} x:foo dst/"),
                4 => format!("rsync --rsh={shell} x:foo dst/"),
                5 => format!("rsync --rsh {shell} x:foo dst/"),
                _ => format!("RSYNC_RSH={shell} rsync x:foo dst/"),
            };
            prop_assert!(!is_safe_command(&line), "{}", line);
        }
    }
}
