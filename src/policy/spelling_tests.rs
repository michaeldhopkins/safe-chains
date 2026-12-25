//! The flag walk counts operands, so a value read as an operand, or an operand read as a value,
//! moves a command across its bound. However one set of flags is spelled, the count is the same.

use super::*;
use proptest::prelude::*;

#[derive(Clone, Debug)]
enum Part {
    Switch(char),
    LongSwitch,
    NumericDash(u32),
    OptionalNumber(Option<u32>),
    NumberThenLetters(u32),
    Valued(String),
    Operand(String),
}

fn part() -> impl Strategy<Value = Part> {
    prop_oneof![
        prop::sample::select(vec!['a', 'b']).prop_map(Part::Switch),
        Just(Part::LongSwitch),
        (0..1000u32).prop_map(Part::NumericDash),
        prop::option::of(0..1000u32).prop_map(Part::OptionalNumber),
        (0..1000u32).prop_map(Part::NumberThenLetters),
        "[a-z0-9./]{1,6}|-[0-9]{1,3}".prop_map(Part::Valued),
        "[a-z][a-z./]{0,5}|-".prop_map(Part::Operand),
    ]
}

/// Words of the line, with the short letters not yet closed into one `-xyz` word.
#[derive(Default)]
struct Line {
    words: Vec<String>,
    letters: String,
}

impl Line {
    fn close(&mut self) {
        if !self.letters.is_empty() {
            self.words.push(format!("-{}", std::mem::take(&mut self.letters)));
        }
    }

    fn word(&mut self, word: impl Into<String>) {
        self.close();
        self.words.push(word.into());
    }
}

/// Spell `parts`, each in the way its `choice` picks: a low bit for apart or attached, the next
/// for whether a later letter may join the same word.
fn spell(parts: &[Part], choices: &[u8]) -> Vec<Token> {
    let mut line = Line { words: vec!["cmd".into()], ..Line::default() };
    for (part, &choice) in parts.iter().zip(choices) {
        let attached = choice & 1 == 1;
        let stays_open = choice & 2 == 2;
        match part {
            Part::Switch(letter) => line.letters.push(*letter),
            Part::LongSwitch => line.word("--all"),
            Part::NumericDash(n) => line.word(format!("-{n}")),
            Part::OptionalNumber(None) => line.letters.push('r'),
            Part::OptionalNumber(Some(n)) if attached => line.letters.push_str(&format!("r{n}")),
            Part::OptionalNumber(Some(n)) => {
                line.letters.push('r');
                line.word(n.to_string());
            }
            Part::NumberThenLetters(n) => {
                line.letters.push('r');
                line.word(format!("{n}v"));
            }
            Part::Valued(value) => match choice >> 2 {
                0 if attached => line.word(format!("--max={value}")),
                0 => {
                    line.word("--max");
                    line.word(value.clone());
                }
                _ if attached => {
                    line.letters.push_str(&format!("m{value}"));
                    line.close();
                }
                _ => {
                    line.letters.push('m');
                    line.word(value.clone());
                }
            },
            Part::Operand(word) => line.word(word.clone()),
        }
        if !stays_open {
            line.close();
        }
    }
    line.close();
    line.words.iter().map(|word| Token::from_test(word)).collect()
}

fn count(tokens: &[Token]) -> Option<usize> {
    let words = |flags: &[&str]| flags.iter().map(|flag| (*flag).to_string()).collect::<Vec<_>>();
    let rules = Box::leak(Box::new(ValueRules { glued_number: words(&["-r"]), ..ValueRules::default() }));
    let tolerance = FlagTolerance { numeric_dash: true, values: Some(rules), ..FlagTolerance::strict() };
    count_positionals(tokens, &words(&["--all", "-a", "-b"]), &words(&["--max", "-m"]), tolerance)
}

proptest! {
    #[test]
    fn however_the_same_flags_are_spelled_the_operands_counted_are_the_same(
        line in prop::collection::vec((part(), 0..8u8, 0..8u8), 0..8),
    ) {
        let parts: Vec<Part> = line.iter().map(|(part, ..)| part.clone()).collect();
        let unreadable = parts.iter().any(|part| matches!(part, Part::NumberThenLetters(_)));
        let operands = parts.iter().filter(|part| matches!(part, Part::Operand(_))).count();
        let expected = (!unreadable).then_some(operands);
        for choices in [line.iter().map(|l| l.1).collect::<Vec<_>>(), line.iter().map(|l| l.2).collect()] {
            let tokens = spell(&parts, &choices);
            let spelled: Vec<&str> = tokens.iter().map(Token::as_str).collect();
            prop_assert_eq!(count(&tokens), expected, "{:?}", spelled);
        }
    }

    #[test]
    fn first_letter_rules_refuse_equals_and_suffixed_long_names(
        dash in prop::sample::select(vec!["-", "--"]),
        name in prop::sample::select(vec!["cols", "group", "groupsize", "offset", "seek", "skip", "len", "name"]),
        equals in any::<bool>(),
        tail in "[a-z0-9]{1,5}",
    ) {
        let words = |flags: &[&str]| flags.iter().map(|flag| (*flag).to_string()).collect::<Vec<_>>();
        let rules = Box::leak(Box::new(ValueRules {
            short_value: crate::value_rules::ShortValue::FirstLetter,
            dashed_value: true,
            ..ValueRules::default()
        }));
        let tolerance = FlagTolerance { values: Some(rules), ..FlagTolerance::strict() };
        let standalone = words(&["-r"]);
        let valued = words(&[
            "--cols", "--groupsize", "--len", "--name", "--offset", "--seek",
            "-c", "-g", "-l", "-n", "-o", "-s",
            "-cols", "-groupsize", "-len", "-name", "-offset", "-seek", "-skip",
        ]);
        let flag = format!("{dash}{name}{}{tail}", if equals { "=" } else { "" });
        let tokens: Vec<Token> = ["xxd", "-r", &flag, "-c", "./p", "out"].iter().map(|w| Token::from_test(w)).collect();
        prop_assert_eq!(count_positionals(&tokens, &standalone, &valued, tolerance), None, "{}", flag);
    }

    #[test]
    fn gaining_optional_valued_never_loosens_a_single_dash_word_with_equals(
        short_standalone in proptest::char::range('a', 'f'),
        short_valued in proptest::char::range('g', 'l'),
        key in "[a-z_]{1,8}",
        rhs in "[a-z0-9./:_-]{1,10}",
        tolerate_short in any::<bool>(),
    ) {
        let standalone = vec![format!("-{short_standalone}")];
        let valued = vec![format!("-{short_valued}")];
        let unknown = if tolerate_short { UnknownTolerance::Short } else { UnknownTolerance::Strict };
        let without = FlagTolerance { unknown, ..FlagTolerance::strict() };
        let optional = Box::leak(Box::new(ValueRules {
            optional_valued: vec!["--opt".into()],
            ..ValueRules::default()
        }));
        let with_opt = FlagTolerance { unknown, values: Some(optional), ..FlagTolerance::strict() };
        let mut s_with = standalone.clone();
        s_with.push("--opt".into());
        let mut v_with = valued.clone();
        v_with.push("--opt".into());
        let word = format!("-{short_standalone}{short_valued}{key}={rhs}");
        let tokens: Vec<Token> = ["cmd", &word, "arg"].iter().map(|w| Token::from_test(w)).collect();
        let before = count_positionals(&tokens, &standalone, &valued, without);
        let after = count_positionals(&tokens, &s_with, &v_with, with_opt);
        prop_assert!(before.is_some() || after.is_none(), "word `{word}` became looser: before={before:?}, after={after:?}");
    }
}

#[test]
fn thousands_of_ambiguous_flags_answer_quickly_without_overflowing_the_stack() {
    let handle = std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(|| {
            let standalone: Vec<String> = vec!["-a".into()];
            let valued: Vec<String> = vec!["-a".into()];
            let mut words = vec!["cmd".to_string()];
            words.extend(std::iter::repeat_n("-a".to_string(), 4000));
            words.push("operand".to_string());
            let tokens: Vec<Token> = words.into_iter().map(Token::from_raw).collect();
            let started = std::time::Instant::now();
            let bounds = positional_bounds(&tokens, &standalone, &valued, FlagTolerance::strict());
            assert_eq!(bounds, Some((0, 1)));
            assert!(started.elapsed() < std::time::Duration::from_secs(2), "took {:?}", started.elapsed());
        })
        .expect("spawn small-stack thread");
    handle.join().expect("policy walk must not overflow the stack");
}
