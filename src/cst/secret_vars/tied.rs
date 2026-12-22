use crate::cst::Word;

/// zsh's `typeset -T SCALAR array` makes two names for one value, so each reads as the other.
pub(super) fn collect_tied(args: &[Word], out: &mut Vec<(String, Vec<Word>)>) {
    let texts: Vec<String> = args.iter().map(Word::eval).collect();
    let is_flag = |t: &String| t.starts_with(['-', '+']) && !t.contains('=');
    if !texts.iter().any(|t| is_flag(t) && !t.starts_with("--") && t.contains('T')) {
        return;
    }
    let names: Vec<String> = texts
        .iter()
        .filter(|t| !is_flag(t))
        .map(|t| t.split('=').next().unwrap_or_default().to_string())
        .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .collect();
    for name in &names {
        let others = names.iter().filter(|other| *other != name).map(|other| Word::literal(&format!("${{{other}}}")));
        out.push((name.clone(), others.collect()));
    }
}
