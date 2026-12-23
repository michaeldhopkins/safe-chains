//! Whether a `<<` can open a heredoc where it stands. Inside an arithmetic command or expansion,
//! an array subscript or a `${…}` it is a shift or plain text, and the lines after it are commands;
//! the grammar does not model those places, so reading a heredoc there would take commands for data.
//!
//! This reads the text before the `<<` and admits it only when everything still open around it is
//! command text. Anything else, including what bash 3.2, bash 5 and zsh read differently, refuses
//! the whole parse.

use std::cell::RefCell;
use winnow::ModalResult;
use winnow::error::{ContextError, ErrMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Open {
    /// The text of an expanding heredoc body, where quotes are ordinary characters.
    Body,
    DoubleQuote,
    Command,
    Case,
    /// `((`, until its inner `)` shows it was two subshells.
    Arithmetic,
    Subscript,
    Brace,
    ArrayLiteral,
    /// The shells disagree about the text from here, so nothing after it is known.
    Lost,
}

impl Open {
    fn holds_a_heredoc_back(self) -> bool {
        matches!(self, Open::Arithmetic | Open::Subscript | Open::Brace | Open::ArrayLiteral | Open::Lost)
    }

    fn reads_commands(self) -> bool {
        matches!(self, Open::Command | Open::Case)
    }
}

/// How far the text has been read, and what is open there.
struct Reading {
    start: usize,
    base: Vec<Open>,
    at: usize,
    open: Vec<Open>,
}

impl Reading {
    fn from(start: usize, base: Vec<Open>) -> Self {
        Reading { start, at: start, open: base.clone(), base }
    }
}

#[derive(Default)]
struct State {
    readings: Vec<Reading>,
    /// Heredoc bodies already consumed, by offset, in order: they are data and are stepped over.
    bodies: Vec<(usize, usize)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub(super) fn reset() {
    STATE.with(|s| *s.borrow_mut() = State::default());
}

/// Record that the heredoc body between `before` and `after` has been consumed.
pub(super) fn consumed_body(before: &str, after: &str) {
    let Some(start) = super::escape::offset_in_input(before) else {
        return;
    };
    let end = start + (before.len() - after.len());
    STATE.with(|s| {
        let bodies = &mut s.borrow_mut().bodies;
        if let Err(place) = bodies.binary_search_by_key(&start, |b| b.0) {
            bodies.insert(place, (start, end));
        }
    });
}

/// Run `parse` over an expanding heredoc body, whose own text is read from the body's start.
pub(super) fn in_body<T>(body: &str, parse: impl FnOnce() -> T) -> T {
    let start = super::escape::offset_in_input(body);
    let reading = start.map_or_else(|| Reading::from(0, vec![Open::Lost]), |start| Reading::from(start, vec![Open::Body]));
    STATE.with(|s| s.borrow_mut().readings.push(reading));
    let out = parse();
    STATE.with(|s| s.borrow_mut().readings.pop());
    out
}

/// Consume the `<<` of a heredoc, refusing the parse under way when it may not be one.
pub(super) fn opener(input: &mut &str) -> ModalResult<()> {
    let Some(rest) = input.strip_prefix("<<") else {
        return Err(ErrMode::Backtrack(ContextError::new()));
    };
    if !surely_a_heredoc(input) {
        super::escape::refuse();
    }
    *input = rest;
    Ok(())
}

fn surely_a_heredoc(at: &str) -> bool {
    super::escape::with_input(at, |text, target| {
        STATE.with(|s| {
            let State { readings, bodies } = &mut *s.borrow_mut();
            if readings.is_empty() {
                readings.push(Reading::from(0, Vec::new()));
            }
            let Some(reading) = readings.last_mut() else {
                return false;
            };
            if target < reading.at {
                reading.at = reading.start;
                reading.open.clone_from(&reading.base);
                let _ = super::budget::charge(0, target.saturating_sub(reading.start));
            }
            read_to(text.as_bytes(), target, reading, bodies);
            reading.at == target
                && !reading.open.iter().any(|o| o.holds_a_heredoc_back())
                && !matches!(reading.open.last(), Some(Open::DoubleQuote | Open::Body))
        })
    })
    .unwrap_or(false)
}

fn read_to(text: &[u8], target: usize, reading: &mut Reading, bodies: &[(usize, usize)]) {
    while reading.at < target {
        reading.at = match bodies.binary_search_by_key(&reading.at, |b| b.0) {
            Ok(body) if bodies[body].1 > reading.at => bodies[body].1,
            _ => step(text, reading.at, reading.start, &mut reading.open),
        };
    }
}

/// Read one token at `i`, returning where the next begins.
fn step(text: &[u8], i: usize, start: usize, open: &mut Vec<Open>) -> usize {
    let top = open.last().copied();
    let next = text.get(i + 1).copied();
    match (top, text[i]) {
        (_, b'\\') => i + 2,
        (_, b'`') => past_closing(text, i + 1, b'`', true),
        (Some(Open::DoubleQuote), b'"') => {
            open.pop();
            i + 1
        }
        (Some(Open::DoubleQuote | Open::Body), b'$') => dollar(text, i, false, open),
        (Some(Open::DoubleQuote | Open::Body), _) => i + 1,
        (_, b'$') => dollar(text, i, true, open),
        (_, b'\'') => {
            // Inside `"${…}"` a single quote is text to some shells and a quote to others.
            if top.is_some_and(Open::holds_a_heredoc_back) && open.contains(&Open::DoubleQuote) {
                open.push(Open::Lost);
                return i + 1;
            }
            past_closing(text, i + 1, b'\'', false)
        }
        (_, b'"') => {
            open.push(Open::DoubleQuote);
            i + 1
        }
        (_, b'(') => {
            if next == Some(b'(') {
                open.extend([Open::Command, Open::Arithmetic]);
                return i + 2;
            }
            let assigns = i > start && text[i - 1] == b'=';
            open.push(if assigns { Open::ArrayLiteral } else { Open::Command });
            i + 1
        }
        (Some(Open::Command | Open::ArrayLiteral), b')') | (Some(Open::Subscript), b']') | (Some(Open::Brace), b'}') => {
            open.pop();
            i + 1
        }
        (Some(Open::Arithmetic), b')') => {
            open.pop();
            if next == Some(b')') {
                open.pop();
                return i + 2;
            }
            i + 1
        }
        (_, b'[') => {
            let glued = i > start && !b" \t\n;&|()<>[".contains(&text[i - 1]);
            if glued || top == Some(Open::Subscript) {
                open.push(Open::Subscript);
            }
            i + 1
        }
        // zsh pairs the braces inside `${…}`; bash stops at the first `}`.
        (Some(Open::Brace), b'{') => {
            open.push(Open::Brace);
            i + 1
        }
        (_, b'#') if top.is_none_or(Open::reads_commands) && starts_a_word(text, i, start) => comment(text, i, open),
        (_, b'c' | b'e') if top.is_none_or(Open::reads_commands) => keyword(text, i, start, open),
        _ => i + 1,
    }
}

/// What follows a `$`. `$'…'` quotes only outside double quotes and bodies.
fn dollar(text: &[u8], i: usize, quotes: bool, open: &mut Vec<Open>) -> usize {
    match text.get(i + 1) {
        Some(b'\'') if quotes => past_closing(text, i + 2, b'\'', true),
        Some(b'(') if text.get(i + 2) == Some(&b'(') => {
            open.extend([Open::Command, Open::Arithmetic]);
            i + 3
        }
        Some(b'(') => {
            open.push(Open::Command);
            i + 2
        }
        Some(b'{') => {
            open.push(Open::Brace);
            i + 2
        }
        Some(b'[') => {
            open.push(Open::Subscript);
            i + 2
        }
        Some(&c) if super::dollar::names_a_special_parameter(c) => i + 2,
        _ => i + 1,
    }
}

/// Past the next `quote`, or past the end of the text when there is none.
fn past_closing(text: &[u8], mut i: usize, quote: u8, escapes: bool) -> usize {
    while i < text.len() {
        if text[i] == quote {
            return i + 1;
        }
        i += if escapes && text[i] == b'\\' { 2 } else { 1 };
    }
    text.len() + 1
}

fn starts_a_word(text: &[u8], i: usize, start: usize) -> bool {
    i == start || b" \t\n;&|()<>".contains(&text[i - 1])
}

/// A comment ends at its line. bash 3.2 does not see comments while it looks for the end of a
/// construct, so one holding anything that could close or open one, inside one, loses the place.
fn comment(text: &[u8], i: usize, open: &mut Vec<Open>) -> usize {
    let end = text[i..].iter().position(|&c| c == b'\n').map_or(text.len(), |n| i + n);
    if open.iter().any(|o| o.holds_a_heredoc_back()) && text[i..end].iter().any(|c| b"()[]{}'\"`".contains(c)) {
        open.push(Open::Lost);
    }
    end
}

/// `case` and `esac` in command position: between them a `)` ends a pattern and closes nothing.
fn keyword(text: &[u8], i: usize, start: usize, open: &mut Vec<Open>) -> usize {
    let is =
        |word: &[u8]| text[i..].starts_with(word) && !text.get(i + word.len()).is_some_and(|&c| c.is_ascii_alphanumeric() || c == b'_');
    if !starts_a_word(text, i, start) {
        return i + 1;
    }
    let before = text[start..i].trim_ascii_end();
    let line_ended = text[start + before.len()..i].contains(&b'\n');
    let after = |ends: &[u8]| before.last().is_none_or(|c| ends.contains(c)) || line_ended;
    if is(b"case") && (after(b";&|(){") || [&b"then"[..], b"do", b"else", b"!", b"time"].iter().any(|w| before.ends_with(w))) {
        open.push(Open::Case);
        return i + 4;
    }
    if is(b"esac") && open.last() == Some(&Open::Case) && (after(b";&") || before.ends_with(b"in")) {
        open.pop();
        return i + 4;
    }
    i + 1
}
