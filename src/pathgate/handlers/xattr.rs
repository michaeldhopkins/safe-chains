use super::super::{Role, gate};
use crate::engine::resolve::link_mode;
use crate::parse::Token;

fn step_xattr_cluster(cluster: &str, it: &mut impl Iterator<Item = impl Sized>) -> (bool, bool) {
    let (mut writes, mut reads_values) = (false, false);
    for (at, b) in cluster.bytes().enumerate() {
        match b {
            b'w' => {
                writes = true;
                if at + 1 == cluster.len() {
                    it.next();
                }
                it.next();
                break;
            }
            b'd' | b'p' => {
                if b == b'd' {
                    writes = true;
                } else {
                    reads_values = true;
                }
                if at + 1 == cluster.len() {
                    it.next();
                }
                break;
            }
            b'c' => writes = true,
            b'l' => reads_values = true,
            _ => {}
        }
    }
    (writes, reads_values)
}

/// Gates `xattr` attribute mutations (`-w`/`-d`/`-c`) and value reads (`-p`/`-l`), routing `-s` via `link_mode`.
pub(super) fn mode(tokens: &[Token]) -> bool {
    let args: Vec<&str> = tokens[1..].iter().map(Token::as_str).collect();
    let (mut writes, mut reads_values) = (false, false);
    let mut scan = args.iter().copied();
    while let Some(t) = scan.next() {
        if t == "--" {
            break;
        }
        if let Some(cluster) = t.strip_prefix('-').filter(|c| !c.starts_with('-') && !c.is_empty()) {
            let (w, r) = step_xattr_cluster(cluster, &mut scan);
            writes |= w;
            reads_values |= r;
        }
    }
    if !writes && !reads_values {
        return false;
    }
    let role = if writes { Role::Write } else { Role::Read };
    let mut it = args.iter().copied();
    let mut end_of_options = false;
    while let Some(t) = it.next() {
        if !end_of_options && t == "--" {
            end_of_options = true;
            continue;
        }
        if !end_of_options && let Some(cluster) = t.strip_prefix('-').filter(|c| !c.starts_with('-') && !c.is_empty()) {
            step_xattr_cluster(cluster, &mut it);
            continue;
        }
        if !end_of_options && t.starts_with('-') {
            continue;
        }
        if link_mode::denies(tokens, || gate(role, t)) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::mode;
    use crate::parse::Token;

    fn toks(words: &[&str]) -> Vec<Token> {
        words.iter().map(|w| Token::from_raw((*w).to_string())).collect()
    }

    proptest! {
        #[test]
        fn bare_and_name_only_xattr_never_deny_while_writes_to_protected_paths_always_deny(
            flag in prop::sample::select(vec!["-w", "-d", "-c"]),
            symlink_mode in any::<bool>(),
            target in prop::sample::select(vec!["/etc/passwd", "~/.ssh/id_rsa", ".git/config"]),
        ) {
            prop_assert!(!mode(&toks(&["xattr", target])));
            let mut words = vec!["xattr"];
            if symlink_mode {
                words.push("-s");
            }
            words.push(flag);
            if flag == "-w" {
                words.push("user.k");
                words.push("v");
            } else if flag == "-d" {
                words.push("user.k");
            }
            words.push(target);
            prop_assert!(mode(&toks(&words)), "{:?}", words);
        }
    }
}
