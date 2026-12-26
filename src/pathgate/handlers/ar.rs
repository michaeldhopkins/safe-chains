use super::super::{Role, gate};
use crate::parse::Token;

const AR_PRIMARY_OPS: &[u8] = b"rqdmtxp";
const AR_KEY_LETTERS: &[u8] = b"abcdDfilmNoOpqrsStTuUvVx";

pub(crate) fn ar_archive(tokens: &[Token]) -> bool {
    let canonical = crate::registry::canonical_name(tokens.first().map_or("", |t| t.command_name()));
    let bad_opt = |f: &str, v: &str| (f == "--output" && gate(Role::Write, v)) || (f == "--plugin" && gate(Role::Exec, v));
    let (mut positionals, mut keys, mut saw_s, mut saw_pos, mut saw_count) = (Vec::new(), None, false, false, false);
    let mut it = tokens[1..].iter().map(Token::as_str);
    while let Some(t) = it.next() {
        if t == "--" {
            continue;
        }
        if matches!(t, "--plugin" | "--target" | "--format" | "--output" | "-X")
            || (crate::registry::policy::declares_valued(canonical, t) && !crate::registry::policy::declares_standalone(canonical, t))
        {
            if it.next().is_some_and(|v| bad_opt(t, v)) {
                return true;
            }
            continue;
        }
        if t.starts_with("--") {
            if t.split_once('=').is_some_and(|(f, v)| bad_opt(f, v)) {
                return true;
            }
            continue;
        }
        if let Some(rest) = t.strip_prefix('-').filter(|r| !r.is_empty()) {
            saw_pos |= rest.bytes().any(|b| matches!(b, b'a' | b'b' | b'i'));
            saw_count |= rest.contains('N');
            saw_s |= rest.contains('s');
            if rest.bytes().any(|b| AR_PRIMARY_OPS.contains(&b)) && keys.replace(rest).is_some() {
                return true;
            }
            continue;
        }
        if keys.is_none() {
            let has_primary =
                !t.is_empty() && t.bytes().all(|b| AR_KEY_LETTERS.contains(&b)) && t.bytes().any(|b| AR_PRIMARY_OPS.contains(&b));
            if has_primary || (!t.is_empty() && t.bytes().all(|b| AR_KEY_LETTERS.contains(&b)) && t.contains('s')) {
                if !has_primary && saw_s {
                    return true;
                }
                keys = Some(t);
                continue;
            }
            if saw_s {
                keys = Some("s");
            }
        }
        positionals.push(t);
    }
    if positionals.is_empty() {
        return false;
    }
    let Some(kb) = keys.or(saw_s.then_some("s")).map(str::as_bytes) else { return true };
    let Some(op) = kb
        .iter()
        .copied()
        .find(|b| AR_PRIMARY_OPS.contains(b))
        .or_else(|| kb.contains(&b's').then_some(b's'))
    else {
        return true;
    };
    let has_pos = saw_pos || kb.iter().any(|b| matches!(b, b'a' | b'b' | b'i'));
    let has_count = saw_count || kb.contains(&b'N');
    if has_count
        && !positionals
            .get(usize::from(has_pos))
            .is_some_and(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()))
    {
        return true;
    }
    let archive_idx = usize::from(has_pos) + usize::from(has_count);
    let Some(&archive) = positionals.get(archive_idx) else { return true };
    let role = if matches!(op, b'r' | b'q' | b'd' | b'm' | b's') { Role::Write } else { Role::Read };
    (has_pos && gate(role, positionals[0])) || gate(role, archive) || positionals[archive_idx + 1..].iter().any(|m| gate(Role::Read, m))
}

#[cfg(test)]
mod tests {
    use super::ar_archive;
    use crate::parse::Token;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn modifier_and_valued_flags_never_hide_an_outside_archive_write(
            tool in prop::sample::select(vec!["ar", "emar", "llvm-ar"]),
            op in prop::sample::select(vec!["r", "rcs", "q", "d", "m", "s", "dN", "rN"]),
            flag in prop::sample::select(vec![vec!["-D"], vec!["-c"], vec!["-s"], vec!["--thin"], vec!["--format", "gnu"]]),
            before in any::<bool>(),
        ) {
            let mut words: Vec<&str> = vec![tool];
            if before { words.extend(flag.iter().copied()); words.push(op); } else { words.push(op); words.extend(flag.iter().copied()); }
            if op.contains('N') { words.push("1"); }
            words.extend(["/etc/x", "a.o"]);
            let tokens: Vec<Token> = words.into_iter().map(Token::from_test).collect();
            prop_assert!(ar_archive(&tokens));
        }
    }
}
