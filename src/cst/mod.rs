mod ansi_c;
pub(crate) mod arith;
mod brace;
#[cfg(test)]
mod brace_bash_tests;
pub(crate) mod budget;
mod builtin;
mod cd;
pub(crate) mod check;
pub(crate) mod classify_budget;
#[cfg(test)]
mod classify_budget_tests;
mod cwd_flow;
pub(crate) mod deny_reach;
#[cfg(test)]
mod deny_reach_tests;
#[cfg(test)]
mod block_reach_tests;
mod display;
mod dollar;
mod double_paren;
mod echoed;
pub(crate) mod escape;
pub(crate) mod eval;
mod explain;
#[cfg(test)]
mod function_reach_tests;
pub(crate) mod functions;
#[cfg(test)]
mod funsub_tests;
#[cfg(test)]
mod glob_tests;
mod heredoc_place;
#[cfg(test)]
mod heredoc_place_tests;
pub(crate) mod heredocs;
mod known_word;
#[cfg(test)]
mod known_word_tests;
mod leaf;
#[cfg(test)]
mod leaf_tests;
pub(crate) mod link_effects;
mod loops;
#[cfg(test)]
mod loops_tests;
pub(crate) mod netargs;
mod new_process;
#[cfg(test)]
mod normalize_tests;
pub(crate) mod opaque;
#[cfg(test)]
mod opaque_tests;
mod pager_set;
mod parse;
mod positional;
mod printed;
#[cfg(test)]
mod proptests;
pub(crate) mod rebinding;
mod redirects;
mod reserved;
mod scope_budget;
mod search_quote;
pub(crate) mod secret_vars;
mod shadow;
#[cfg(test)]
mod split_tests;
pub(crate) mod stdin_fed;
mod sub_close;
#[cfg(test)]
#[path = "../../tests/support/shells.rs"]
mod test_shells;
mod zsh;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script(pub Vec<Stmt>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stmt {
    pub pipeline: Pipeline,
    pub op: Option<ListOp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListOp {
    And,
    Or,
    Semi,
    Amp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pipeline {
    pub bang: bool,
    pub commands: Vec<Cmd>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cmd {
    Simple(SimpleCmd),
    Subshell {
        body: Script,
        redirs: Vec<Redir>,
    },
    BraceGroup {
        body: Script,
        redirs: Vec<Redir>,
    },
    For {
        var: String,
        items: Vec<Word>,
        body: Script,
        redirs: Vec<Redir>,
    },
    While {
        cond: Script,
        body: Script,
        redirs: Vec<Redir>,
    },
    Until {
        cond: Script,
        body: Script,
        redirs: Vec<Redir>,
    },
    If {
        branches: Vec<Branch>,
        else_body: Option<Script>,
        redirs: Vec<Redir>,
    },
    DoubleBracket {
        words: Vec<Word>,
        redirs: Vec<Redir>,
    },
    /// `case WORD in PATTERN) BODY ;; … esac` (POSIX 2.9.4.3). Which arm runs depends on a value
    /// resolved at runtime, so — like [`Cmd::If`] — every arm body is classified and the command
    /// is only as safe as its worst arm.
    Case {
        subject: Word,
        arms: Vec<CaseArm>,
        redirs: Vec<Redir>,
    },
    /// `name() { body }` (or `function name { body }`). Defining a function has NO effect — it is
    /// classified Inert. The body's safety matters only when the function is CALLED (resolved in
    /// `check`), so it is stored, not flattened.
    FunctionDef {
        name: String,
        body: Script,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    pub cond: Script,
    pub body: Script,
}

/// One `PATTERN|PATTERN) BODY ;;` arm of a [`Cmd::Case`]. The patterns are glob words matched
/// against the subject; they are never executed, so only `body` carries risk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaseArm {
    pub patterns: Vec<Word>,
    pub body: Script,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimpleCmd {
    pub env: Vec<(String, Word)>,
    pub words: Vec<Word>,
    pub redirs: Vec<Redir>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word(pub Vec<WordPart>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WordPart {
    Lit(String),
    Escape(char),
    SQuote(String),
    /// `$'…'`, holding the text between the quotes as typed; [`Word::eval`] decodes it.
    AnsiC(String),
    DQuote(Word),
    CmdSub(Script),
    ProcSub(Script),
    Backtick(String),
    /// `$(( … ))`. Holds a `Word`, not raw text, because the body is not opaque: a `$( )` inside it
    /// RUNS. The arithmetic itself is inert — it can only produce a number, and bash, zsh and dash
    /// all evaluate `$((id))` to 0 rather than executing `id` — so the inner command is what
    /// decides, and storing parts is what lets the ordinary substitution walkers reach it.
    Arith(Word),
}

/// How an output redirect opens its target. All three land the same bytes somewhere, so they
/// classify identically — the distinction is kept so `--explain` can echo the command the user
/// actually typed rather than a normalized one. Mutually exclusive by construction: `>>|` is not
/// a redirect, and a bool pair would let a generator build one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteMode {
    /// `>` — truncate.
    Truncate,
    /// `>>` — append.
    Append,
    /// `&>` (and the equivalent `>&FILE`) — stdout AND stderr to the file, truncating. Both
    /// streams land on ONE target, so the locus gate has exactly one path to judge, the same as
    /// `>`; the variant exists so `--explain` echoes the operator that was typed.
    TruncateBoth,
    /// `&>>` — stdout AND stderr to the file, appending.
    AppendBoth,
    /// `>|` — truncate, overriding `noclobber` (POSIX 2.7.2).
    Clobber,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Redir {
    Write {
        fd: u32,
        target: Word,
        mode: WriteMode,
    },
    Read {
        fd: u32,
        target: Word,
    },
    /// `<>` — the target is opened for reading AND writing (POSIX 2.7.5), so it is gated on both
    /// faces. Neither alone is sufficient: the write gate would miss the disclosure of reading a
    /// secret, and the read gate would miss the overwrite.
    ReadWrite {
        fd: u32,
        target: Word,
    },
    HereStr(Word),
    HereDoc {
        delimiter: String,
        strip_tabs: bool,
        /// The body's parsed EXPANSIONS. A heredoc body is data only when the delimiter is quoted
        /// (`<<'EOF'`, `<<"EOF"`, `<<\EOF`, `<<E"O"F`); with a bare `<<EOF` the shell expands the
        /// body exactly as it would a double-quoted string, so `$(…)` and backticks in it RUN.
        /// Empty when the delimiter is quoted, so a quoted body stays pure data.
        body: Word,
    },
    DupFd {
        src: u32,
        dst: String,
    },
}

pub(crate) use builtin::{command_builtin_verdict, command_stateless_target_start};
pub use check::{command_verdict, is_safe_command, is_safe_pipeline};
pub use explain::{Explanation, SegmentReport, explain, explain_with_coverage};
pub(crate) use explain::{denied_inner_words, first_denied_stage, first_refused_command};
pub(crate) use leaf::approved_by_an_entry;
pub(crate) use new_process::{argv_verdict, enter_unset, line_is_a_lone_open};
pub(crate) use pager_set::pager_may_be_set;
pub use parse::parse;

impl Word {
    pub fn eval(&self) -> String {
        eval::eval_word(self)
    }

    /// The set of literal words this word produces under UNQUOTED brace expansion (`{a,b}` → two
    /// words). Every produced word must be classified, so a braced alternative can't hide a system
    /// path from the gate (`cat {/etc/shadow,x}`). Non-braced words expand to `[self.eval()]`.
    pub fn expand(&self) -> Vec<String> {
        eval::expand_word(self)
    }

    pub fn literal(s: &str) -> Self {
        Word(vec![WordPart::Lit(s.to_string())])
    }

    pub fn normalize(&self) -> Self {
        let mut parts = Vec::new();
        for part in &self.0 {
            let part = match part {
                WordPart::DQuote(inner) => WordPart::DQuote(inner.normalize()),
                WordPart::CmdSub(s) => WordPart::CmdSub(s.normalize()),
                WordPart::ProcSub(s) => WordPart::ProcSub(s.normalize()),
                other => other.clone(),
            };
            if let WordPart::Lit(s) = &part
                && let Some(WordPart::Lit(prev)) = parts.last_mut()
            {
                prev.push_str(s);
                continue;
            }
            parts.push(part);
        }
        Word(parts)
    }
}

impl Script {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn any_simple(&self, pred: &mut impl FnMut(&SimpleCmd) -> bool) -> bool {
        self.0.iter().any(|stmt| stmt.pipeline.commands.iter().any(|cmd| cmd.any_simple(pred)))
    }

    pub fn normalize(&self) -> Self {
        Script(self.0.iter().map(|stmt| Stmt { pipeline: stmt.pipeline.normalize(), op: stmt.op }).collect())
    }

    pub fn normalize_as_body(&self) -> Self {
        let mut s = self.normalize();
        if let Some(last) = s.0.last_mut()
            && last.op.is_none()
        {
            last.op = Some(ListOp::Semi);
        }
        s
    }
}

impl Pipeline {
    fn normalize(&self) -> Self {
        Pipeline { bang: self.bang, commands: self.commands.iter().map(|c| c.normalize()).collect() }
    }
}

impl Cmd {
    fn any_simple(&self, pred: &mut impl FnMut(&SimpleCmd) -> bool) -> bool {
        match self {
            Cmd::Simple(s) => pred(s),
            Cmd::Subshell { body, .. } | Cmd::BraceGroup { body, .. } | Cmd::FunctionDef { body, .. } | Cmd::For { body, .. } => {
                body.any_simple(pred)
            }
            Cmd::While { cond, body, .. } | Cmd::Until { cond, body, .. } => cond.any_simple(pred) || body.any_simple(pred),
            Cmd::If { branches, else_body, .. } => {
                branches.iter().any(|b| b.cond.any_simple(pred) || b.body.any_simple(pred))
                    || else_body.as_ref().is_some_and(|e| e.any_simple(pred))
            }
            Cmd::Case { arms, .. } => arms.iter().any(|arm| arm.body.any_simple(pred)),
            Cmd::DoubleBracket { .. } => false,
        }
    }

    fn normalize(&self) -> Self {
        match self {
            Cmd::Simple(s) => Cmd::Simple(s.normalize()),
            Cmd::Subshell { body, redirs } => Cmd::Subshell { body: body.normalize(), redirs: normalize_redirs(redirs) },
            Cmd::BraceGroup { body, redirs } => Cmd::BraceGroup { body: body.normalize_as_body(), redirs: normalize_redirs(redirs) },
            Cmd::For { var, items, body, redirs } => Cmd::For {
                var: var.clone(),
                items: items.iter().map(|w| w.normalize()).collect(),
                body: body.normalize_as_body(),
                redirs: normalize_redirs(redirs),
            },
            Cmd::While { cond, body, redirs } => {
                Cmd::While { cond: cond.normalize_as_body(), body: body.normalize_as_body(), redirs: normalize_redirs(redirs) }
            }
            Cmd::Until { cond, body, redirs } => {
                Cmd::Until { cond: cond.normalize_as_body(), body: body.normalize_as_body(), redirs: normalize_redirs(redirs) }
            }
            Cmd::If { branches, else_body, redirs } => Cmd::If {
                branches: branches
                    .iter()
                    .map(|b| Branch { cond: b.cond.normalize_as_body(), body: b.body.normalize_as_body() })
                    .collect(),
                else_body: else_body.as_ref().map(|e| e.normalize_as_body()),
                redirs: normalize_redirs(redirs),
            },
            Cmd::DoubleBracket { words, redirs } => {
                Cmd::DoubleBracket { words: words.iter().map(|w| w.normalize()).collect(), redirs: normalize_redirs(redirs) }
            }
            Cmd::Case { subject, arms, redirs } => Cmd::Case {
                subject: subject.normalize(),
                arms: arms
                    .iter()
                    .map(|a| CaseArm { patterns: a.patterns.iter().map(|w| w.normalize()).collect(), body: a.body.normalize_as_body() })
                    .collect(),
                redirs: normalize_redirs(redirs),
            },
            Cmd::FunctionDef { name, body } => Cmd::FunctionDef { name: name.clone(), body: body.normalize_as_body() },
        }
    }
}

impl SimpleCmd {
    fn normalize(&self) -> Self {
        SimpleCmd {
            env: self.env.iter().map(|(k, v)| (k.clone(), v.normalize())).collect(),
            words: self.words.iter().map(|w| w.normalize()).collect(),
            redirs: normalize_redirs(&self.redirs),
        }
    }
}

fn normalize_redirs(redirs: &[Redir]) -> Vec<Redir> {
    redirs
        .iter()
        .map(|r| match r {
            Redir::Write { fd, target, mode } => Redir::Write { fd: *fd, target: target.normalize(), mode: *mode },
            Redir::Read { fd, target } => Redir::Read { fd: *fd, target: target.normalize() },
            Redir::ReadWrite { fd, target } => Redir::ReadWrite { fd: *fd, target: target.normalize() },
            Redir::HereStr(w) => Redir::HereStr(w.normalize()),
            Redir::HereDoc { .. } | Redir::DupFd { .. } => r.clone(),
        })
        .collect()
}
