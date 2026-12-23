use crate::{cst, pathctx};

/// A word a command runs with, as the shell will see it at that point in the line: `text` is the
/// spelling with any variable an earlier statement bound put in, and `resolved` the place it names
/// from the directory the shell is in by then.
pub(crate) struct Operand {
    pub(crate) text: String,
    pub(crate) resolved: String,
    pub(crate) moved_by_cd: bool,
}

/// The words a command actually RUNS with, for explaining a denial.
///
/// This must agree with the parse the verdict came from, so it walks the CST. Splitting the raw
/// string instead (`shell_words::split`) tokenizes text the shell never treats as an argument —
/// above all a heredoc BODY, which is data. `git commit -m "$(cat <<'EOF' … EOF)"` whose message
/// merely MENTIONS `/etc/hosts` was reported as "reaches /etc/hosts", naming a false reason for the
/// denial and advising the reader to grant that path — a config widening the command never needed.
///
/// Falls back to the raw split only when the command does not parse, where a best-effort nudge on
/// approximate tokens still beats none.
///
/// Each statement's words are read in the scope the statements before it leave, as the verdict
/// reads them. Read alone, `M=/elsewhere; git -C $M status` reaches `$M`, which names nothing, so
/// the refusal named no place and offered no grant, though the verdict had judged `/elsewhere`.
pub(crate) fn operand_words(command: &str) -> Option<Vec<Operand>> {
    let _guard = cst::check::ClassifyGuard::enter(command.len())?;
    let entry_cwd = pathctx::cwd();
    let Some(script) = cst::parse(command) else {
        return Some(
            shell_words::split(command)
                .ok()?
                .into_iter()
                .map(|w| local_operand(entry_cwd.as_deref(), w))
                .collect(),
        );
    };
    let mut out = Vec::new();
    collect_script_words(&script, entry_cwd.as_deref(), &mut out);
    Some(out)
}

/// A variable or a `cd` the walk could not pin stands for a stand-in, not a place, so it is left as
/// written: `M=$X; touch $M/x` names no more than `touch $X/x` does.
fn expanded_text(word: &str) -> String {
    let opaque = cst::check::is_opaque_value;
    let expanded = pathctx::expand_vars(word, false).into_owned();
    if opaque(&expanded) && !opaque(word) { word.to_string() } else { expanded }
}

fn operand(entry_cwd: Option<&str>, pos: crate::engine::resolve::locus::WordPosition<'_>, word: String) -> Operand {
    let opaque = cst::check::is_opaque_value;
    let text = expanded_text(&word);
    let resolved = pathctx::place_at(pos, &text, None).into_judged();
    let resolved = if opaque(&resolved) && !opaque(&text) { text.clone() } else { resolved };
    let moved_by_cd = pathctx::cwd().as_deref() != entry_cwd;
    Operand { text, resolved, moved_by_cd }
}

fn local_operand(entry_cwd: Option<&str>, word: String) -> Operand {
    operand(entry_cwd, crate::engine::resolve::locus::WordPosition::Local, word)
}

fn collect_simple_words(words: &[cst::Word], entry_cwd: Option<&str>, out: &mut Vec<Operand>) {
    use crate::engine::resolve::locus::url::{WordPosition, classify_word, is_env_assignment};
    let mut expanded_words = Vec::new();
    for w in words {
        expanded_words.extend(w.expand());
        for part in &w.0 {
            collect_part_subs(part, entry_cwd, out);
        }
    }
    let texts: Vec<String> = expanded_words.iter().map(|w| expanded_text(w)).collect();
    let verb_start = texts.iter().position(|t| !is_env_assignment(t)).unwrap_or(texts.len());
    let cmd_texts: Vec<&str> = texts[verb_start..].iter().map(String::as_str).collect();
    let verb = cmd_texts.first().map(|v| v.rsplit('/').next().unwrap_or(v)).unwrap_or_default();
    for (pos, raw_word) in expanded_words.into_iter().enumerate() {
        let cmd_idx = pos.checked_sub(verb_start);
        let word_pos = match cmd_idx {
            Some(index) => WordPosition::CommandWord { verb, args: &cmd_texts, index },
            None => WordPosition::Local,
        };
        let skip = cmd_idx.is_some_and(|idx| idx > 0 && classify_word(word_pos, cmd_texts[idx]).skip_for_operands(cmd_texts[idx]));
        if !skip {
            out.push(operand(entry_cwd, word_pos, raw_word));
        }
    }
}

/// A word contributes its own expansions AND the words of any command substitution inside it: the
/// inner command runs, so `notacommand $(cat /etc/shadow)` really does read the file, even though
/// `expand()` renders the substitution as an opaque stand-in and hides the path.
fn collect_word(word: &cst::Word, entry_cwd: Option<&str>, out: &mut Vec<Operand>) {
    out.extend(word.expand().into_iter().map(|w| local_operand(entry_cwd, w)));
    for part in &word.0 {
        collect_part_subs(part, entry_cwd, out);
    }
}

/// The words of any command SUBSTITUTION inside a word part, and nothing else — the part's own
/// literal text is the caller's business, because whether it counts as an operand depends on where
/// the word came from (a heredoc body's literal text never does).
fn collect_part_subs(part: &cst::WordPart, entry_cwd: Option<&str>, out: &mut Vec<Operand>) {
    use cst::WordPart;
    match part {
        WordPart::CmdSub(script) | WordPart::ProcSub(script) => collect_script_words(script, entry_cwd, out),
        WordPart::DQuote(inner) => collect_word(inner, entry_cwd, out),
        // Arithmetic contributes no operand of its own — its value is a number — but a `$( )`
        // inside it runs, and that command's words are operands the verdict layer classifies.
        WordPart::Arith(inner) => collect_word(inner, entry_cwd, out),
        WordPart::Lit(_) | WordPart::Escape(_) | WordPart::SQuote(_) | WordPart::AnsiC(_) | WordPart::Backtick(_) => {}
    }
}

fn collect_script_words(script: &cst::Script, entry_cwd: Option<&str>, out: &mut Vec<Operand>) {
    cst::check::walk_with_scope(
        script,
        |stmt| {
            for cmd in &stmt.pipeline.commands {
                collect_cmd_words(cmd, entry_cwd, out);
            }
        },
        |(), ()| (),
    );
}

/// A redirect TARGET is a path the command opens, so it is a reach and must be reported —
/// `notacommand > /etc/passwd` names `/etc/passwd`. A heredoc DELIMITER is not a path at all, and
/// its body never appears in the CST, which is the whole point.
fn collect_redir_words(redirs: &[cst::Redir], entry_cwd: Option<&str>, out: &mut Vec<Operand>) {
    use cst::Redir;
    for redir in redirs {
        match redir {
            Redir::Write { target, .. } | Redir::Read { target, .. } | Redir::ReadWrite { target, .. } | Redir::HereStr(target) => {
                collect_word(target, entry_cwd, out)
            }
            // Only the body's SUBSTITUTIONS, never its literal text. Behind a bare delimiter a
            // `$(cat /etc/shadow)` in the body really runs, so it is a reach worth naming; the
            // prose around it is data and naming it would state a false reason for the denial.
            Redir::HereDoc { body, .. } => {
                for part in &body.0 {
                    collect_part_subs(part, entry_cwd, out);
                }
            }
            Redir::DupFd { .. } => {}
        }
    }
}

fn collect_cmd_words(cmd: &cst::Cmd, entry_cwd: Option<&str>, out: &mut Vec<Operand>) {
    use cst::Cmd;
    let words = |ws: &[cst::Word], out: &mut Vec<Operand>| {
        for w in ws {
            collect_word(w, entry_cwd, out);
        }
    };
    match cmd {
        Cmd::Simple(s) => {
            collect_simple_words(&s.words, entry_cwd, out);
            collect_redir_words(&s.redirs, entry_cwd, out);
        }
        Cmd::Subshell { body, redirs } | Cmd::BraceGroup { body, redirs } => {
            collect_script_words(body, entry_cwd, out);
            collect_redir_words(redirs, entry_cwd, out);
        }
        Cmd::For { items, body, redirs, .. } => {
            words(items, out);
            collect_script_words(body, entry_cwd, out);
            collect_redir_words(redirs, entry_cwd, out);
        }
        Cmd::While { cond, body, redirs } | Cmd::Until { cond, body, redirs } => {
            collect_script_words(cond, entry_cwd, out);
            collect_script_words(body, entry_cwd, out);
            collect_redir_words(redirs, entry_cwd, out);
        }
        Cmd::If { branches, else_body, redirs } => {
            collect_redir_words(redirs, entry_cwd, out);
            for branch in branches {
                collect_script_words(&branch.cond, entry_cwd, out);
                collect_script_words(&branch.body, entry_cwd, out);
            }
            if let Some(body) = else_body {
                collect_script_words(body, entry_cwd, out);
            }
        }
        Cmd::DoubleBracket { words: ws, redirs } => {
            words(ws, out);
            collect_redir_words(redirs, entry_cwd, out);
        }
        Cmd::Case { subject, arms, redirs } => {
            collect_word(subject, entry_cwd, out);
            for arm in arms {
                collect_script_words(&arm.body, entry_cwd, out);
            }
            collect_redir_words(redirs, entry_cwd, out);
        }
        Cmd::FunctionDef { body, .. } => collect_script_words(body, entry_cwd, out),
    }
}
