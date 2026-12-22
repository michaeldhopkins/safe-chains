use super::super::{WordPart, dollar};
use super::{consumed, escape, scan};
use winnow::ModalResult;
use winnow::combinator::not;
use winnow::prelude::*;
use winnow::token::take_while;

pub(super) fn dollar_lit(pred: fn(char) -> bool) -> impl FnMut(&mut &str) -> ModalResult<WordPart> {
    move |input: &mut &str| {
        not(escape::opens_function_substitution).parse_next(input)?;
        let from = *input;
        // Quoted text takes a single quote as an ordinary character.
        let token = dollar::token(input, pred('\''))?;
        if token == "$"
            && let Some(length) = braces_holding_blanks(from, pred)
        {
            scan(length)?;
            let (taken, rest) = from.split_at(length);
            *input = rest;
            return Ok(WordPart::Lit(taken.to_string()));
        }
        let rest: &str = consumed(input, |i| take_while(0.., pred).parse_next(i))?;
        Ok(WordPart::Lit(format!("{token}{rest}")))
    }
}

fn braces_holding_blanks(input: &str, pred: fn(char) -> bool) -> Option<usize> {
    let body = input.strip_prefix("${")?;
    let mut depth = 1;
    let mut blank = false;
    for (at, c) in body.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return blank.then_some(at + 3);
                }
            }
            ' ' | '\t' => blank = true,
            c if pred(c) => {}
            _ => return None,
        }
    }
    None
}
