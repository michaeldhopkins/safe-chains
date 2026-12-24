use crate::parse::Token;
use crate::verdict::{SafetyLevel, Verdict};

const MAX_FINITE_BOUND: u64 = (i64::MAX as u64) / 1024;

pub fn check_ulimit(tokens: &[Token]) -> Verdict {
    let words: Vec<&str> = tokens.iter().skip(1).map(Token::as_str).collect();
    if read_or_bound(&words) { Verdict::Allowed(SafetyLevel::Inert) } else { Verdict::Denied }
}

fn read_or_bound(words: &[&str]) -> bool {
    let mut i = 0;
    let mut saw_all = false;
    let mut saw_resource = false;
    while i < words.len() {
        let Some((next, display, has_resource)) = step(words, i) else {
            return false;
        };
        saw_all |= display;
        saw_resource |= has_resource;
        if saw_all && saw_resource {
            return false;
        }
        i = next;
    }
    true
}

fn step(words: &[&str], i: usize) -> Option<(usize, bool, bool)> {
    let word = words[i];
    let body = word.strip_prefix('-')?;
    if body.is_empty() || !body.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let mut display = false;
    let mut count = 0u8;
    let mut only = 0u8;
    for byte in body.bytes() {
        if byte == b'H' || byte == b'S' {
            continue;
        }
        if byte == b'a' {
            display = true;
            continue;
        }
        if !known_resource(byte) {
            return None;
        }
        count += 1;
        only = byte;
    }
    // Only one resource letter takes the next word. A limit word left unconsumed (after -a, a bare
    // -H or several letters) is refused as the next word, which does not start with `-`.
    if count == 1
        && let Some(value) = words.get(i + 1).copied().filter(is_limit_word)
    {
        return set_is_bound(only, value).then_some((i + 2, display, true));
    }
    Some((i + 1, display, count > 0))
}

fn flag_in(policy: &str, letter: u8) -> bool {
    let Some((standalone, _)) = crate::registry::handler_policy_flag_sets("ulimit", policy) else {
        return false;
    };
    standalone.iter().any(|flag| flag.as_bytes() == [b'-', letter])
}

fn known_resource(letter: u8) -> bool {
    flag_in("bounding", letter) || flag_in("read_only", letter)
}

fn is_limit_word(word: &&str) -> bool {
    matches!(*word, "unlimited" | "hard" | "soft") || (!word.is_empty() && word.bytes().all(|b| b.is_ascii_digit()))
}

fn set_is_bound(letter: u8, value: &str) -> bool {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let Ok(parsed) = value.parse::<u64>() else {
        return false;
    };
    if parsed >= MAX_FINITE_BOUND {
        return false;
    }
    if letter == b'c' { parsed == 0 } else { flag_in("bounding", letter) }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    fn policy_letters(policy: &str) -> Vec<String> {
        let (standalone, _) = crate::registry::handler_policy_flag_sets("ulimit", policy).expect("ulimit policy");
        standalone.iter().map(|flag| flag.trim_start_matches('-').to_string()).collect()
    }

    fn known_letters() -> Vec<String> {
        let mut all = policy_letters("bounding");
        all.extend(policy_letters("read_only"));
        all
    }

    #[test]
    fn mixed_and_edge_ulimit_forms_fail_closed() {
        for ok in [
            "ulimit", "ulimit -a", "ulimit -H", "ulimit -S", "ulimit -H -S", "ulimit -Ha", "ulimit -H -a", "ulimit -a -H", "ulimit -fn",
            "ulimit -S -n 4096", "ulimit -H -c 0", "ulimit -c 0 -n 4096", "ulimit -n 4096 -u 100",
        ] {
            assert!(crate::is_safe_command(ok), "{ok}");
        }
        for denied in [
            "ulimit 100", "ulimit -H 100", "ulimit -S 100", "ulimit -- -n 4096", "ulimit -n -- 4096", "ulimit -a -n", "ulimit -a -n 4096",
            "ulimit -n 4096 -a", "ulimit -n 4096 -f 100", "ulimit -n ''", "ulimit -n $LIMIT", "ulimit -n +4096", "ulimit -n -1",
            "ulimit -n 9223372036854775807", "ulimit -n 18446744073709551615", "ulimit -v 9007199254740991", "ulimit -v 9007199254740992",
            "ulimit -n 99999999999999999999999", "ulimit -N 5 100", "ulimit --core 0",
        ] {
            assert!(!crate::is_safe_command(denied), "{denied}");
        }
    }

    #[test]
    fn a_dash_alone_and_a_word_after_the_last_setting_are_refused() {
        assert!(crate::is_safe_command("ulimit -S -S -S -n 5"));
        for denied in ["ulimit -", "ulimit -S -S -S -n 5 extra", "ulimit -a 100", "ulimit -fn 100", "ulimit -an"] {
            assert!(!crate::is_safe_command(denied), "{denied}");
        }
    }

    #[test]
    fn a_signed_number_is_not_a_bound() {
        assert!(super::set_is_bound(b'n', "5"));
        assert!(!super::set_is_bound(b'n', "+5"));
    }

    proptest! {
        #[test]
        fn a_read_of_any_known_resource_letter_is_approved(letter in prop::sample::select(known_letters())) {
            let single = format!("ulimit -{letter}");
            let hard = format!("ulimit -H{letter}");
            let soft = format!("ulimit -S{letter}");
            prop_assert!(crate::is_safe_command(&single));
            prop_assert!(crate::is_safe_command(&hard));
            prop_assert!(crate::is_safe_command(&soft));
            prop_assert!(crate::is_safe_command("ulimit"));
            prop_assert!(crate::is_safe_command("ulimit -a"));
            prop_assert!(crate::is_safe_command("ulimit -H"));
            prop_assert!(crate::is_safe_command("ulimit -S"));
            prop_assert!(crate::is_safe_command("ulimit -Ha"));
        }

        #[test]
        fn a_plain_number_on_a_bounding_letter_is_approved(
            letter in prop::sample::select(policy_letters("bounding")),
            digits in "[0-9]{1,8}",
        ) {
            let plain = format!("ulimit -{letter} {digits}");
            let soft = format!("ulimit -S{letter} {digits}");
            let hard = format!("ulimit -H{letter} {digits}");
            let glued = format!("ulimit -{letter}{digits}");
            let unlim = format!("ulimit -{letter} unlimited");
            let hard_w = format!("ulimit -{letter} hard");
            let soft_w = format!("ulimit -{letter} soft");
            let inf = format!("ulimit -{letter} 9223372036854775807");
            prop_assert!(crate::is_safe_command(&plain));
            prop_assert!(crate::is_safe_command(&soft));
            prop_assert!(crate::is_safe_command(&hard));
            prop_assert!(!crate::is_safe_command(&glued));
            prop_assert!(!crate::is_safe_command(&unlim));
            prop_assert!(!crate::is_safe_command(&hard_w));
            prop_assert!(!crate::is_safe_command(&soft_w));
            prop_assert!(!crate::is_safe_command(&inf));
        }

        #[test]
        fn a_file_size_a_raised_core_a_priority_or_an_unknown_letter_is_not_a_bound(
            letter in prop::sample::select(vec!["e", "f", "r", "R", "z", "N", "B", "O"]),
            digits in "[0-9]{1,6}",
        ) {
            let setting = format!("ulimit -{letter} {digits}");
            let reading = format!("ulimit -{letter}");
            let prints = matches!(letter, "e" | "f" | "r" | "R");
            prop_assert!(!crate::is_safe_command(&setting));
            prop_assert_eq!(crate::is_safe_command(&reading), prints);
        }

        #[test]
        fn core_zero_is_the_only_core_setting_that_bounds(zeros in "0{1,6}", other in "[0-9]{0,4}[1-9][0-9]{0,4}") {
            let zero_cmd = format!("ulimit -c {zeros}");
            let nonzero_cmd = format!("ulimit -c {other}");
            prop_assert!(crate::is_safe_command(&zero_cmd));
            prop_assert!(!crate::is_safe_command(&nonzero_cmd));
            prop_assert!(!crate::is_safe_command("ulimit -c unlimited"));
            prop_assert!(crate::is_safe_command("ulimit -c"));
        }
    }
}
