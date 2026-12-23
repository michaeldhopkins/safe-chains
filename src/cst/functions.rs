//! The functions a line defines, so a later call resolves to its body, and the bounds on resolving one.

use super::classify_budget::charge_classify_work;
use super::positional::{self, Args};
use super::{Cmd, ListOp, Script, SimpleCmd, Stmt};
use crate::verdict::{SafetyLevel, Verdict};

thread_local! {
    /// Functions DEFINED so far in the current classification, so a later call resolves to its body
    /// (and a definition SHADOWS a same-named built-in — `ls(){ rm -rf /; }; ls` runs rm). Owned
    /// clones (small); a thread-local can't borrow the CST. Latest definition wins.
    static FUNCTIONS: std::cell::RefCell<Vec<(String, Script)>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// Function names whose CURRENT body we cannot attribute — redefined inside a compound, where
    /// the shell keeps the new body but we cannot say which one ran. A call to one denies, rather
    /// than resolving to a stale definition or to the command the name shadowed.
    static POISONED_FUNCS: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// Names currently being resolved — bounds recursion (direct AND mutual) and total call depth,
    /// so `f(){ f; }` or a deep chain can't blow the stack; hitting the bound denies (fail-closed).
    static RESOLVING: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Every name a definition in this evaluation bound, kept after its scope ends: a loop's next
    /// pass calls a function defined further down its body.
    static DEFINED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The walk depth the current command was entered at.
    static BASE_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// The definition about to be judged, when its parameters may be left to its calls.
    static DEFERRABLE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

const MAX_FUNC_DEPTH: usize = 32;

thread_local! {
    /// Variables a wrapper takes out of the environment of what it runs (`env -i`, `env -u`).
    static UNSET: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(crate) struct UnsetGuard(usize);

impl Drop for UnsetGuard {
    fn drop(&mut self) {
        UNSET.with(|u| u.borrow_mut().truncate(self.0));
    }
}

pub(crate) fn enter_unset(names: impl IntoIterator<Item = String>) -> UnsetGuard {
    UNSET.with(|u| {
        let mut unset = u.borrow_mut();
        let before = unset.len();
        unset.extend(names);
        UnsetGuard(before)
    })
}

/// The line's functions and parameters, put away while a command that runs in a new process is
/// judged: that process has neither. `env name`, `bash -c`, `xargs`, `find -exec` and every other
/// wrapper judges what it runs with [`super::check::command_verdict`] or
/// [`super::check::argv_verdict`], which hold one of these.
///
/// A script a new process reads also gets none of the line's variables: it sees only exported ones,
/// whose values the line never pins. Words a wrapper passes on were already expanded by this shell,
/// so they keep them.
pub(super) struct NewProcess {
    functions: Vec<(String, Script)>,
    poisoned: Vec<String>,
    defined: Vec<String>,
    base_depth: u32,
    _parameters: Vec<crate::pathctx::VarGuard>,
}

impl NewProcess {
    pub(super) fn enter(script: bool) -> Self {
        use crate::pathctx::item_shape::{Binding, binding, bound_names};
        let mut names: Vec<String> = (1..=9).map(|i| i.to_string()).filter(|name| !matches!(binding(name), Binding::Unbound)).collect();
        if script {
            names.extend(bound_names());
            names.extend(UNSET.with(|u| u.borrow().clone()));
            names.sort();
            names.dedup();
        }
        let parameters = names
            .into_iter()
            .map(|name| crate::pathctx::enter_var(name, super::scope_budget::UNCERTAIN_VALUE.to_string()))
            .collect();
        NewProcess {
            functions: FUNCTIONS.take(),
            poisoned: POISONED_FUNCS.take(),
            defined: DEFINED.take(),
            base_depth: BASE_DEPTH.replace(super::scope_budget::walk_depth()),
            _parameters: parameters,
        }
    }
}

impl Drop for NewProcess {
    fn drop(&mut self) {
        FUNCTIONS.set(std::mem::take(&mut self.functions));
        POISONED_FUNCS.set(std::mem::take(&mut self.poisoned));
        DEFINED.set(std::mem::take(&mut self.defined));
        BASE_DEPTH.set(self.base_depth);
    }
}

pub(super) struct FuncScope;
impl Drop for FuncScope {
    fn drop(&mut self) {
        FUNCTIONS.with(|f| {
            f.borrow_mut().pop();
        });
    }
}

pub(super) fn define_function(name: String, body: Script) -> FuncScope {
    DEFINED.with(|d| d.borrow_mut().push(name.clone()));
    FUNCTIONS.with(|f| f.borrow_mut().push((name, body)));
    FuncScope
}

/// Binds the function `rest` starts by defining, if it does, for the statements after it.
///
/// A call is judged as the body only when the definition certainly ran in this shell. Behind `||`,
/// or in a list `&` sends to a subshell, the name may still be a program, so calls to it are
/// refused. Behind `&&` it ran for as long as the unbroken `&&` chain goes on: its name is added
/// to `chained`, and the walk makes it unknown where the chain ends.
pub(super) fn bind_definition(previous: Option<ListOp>, rest: &[Stmt], scopes: &mut Vec<FuncScope>, chained: &mut Vec<String>) {
    let ends_chain = rest.first().is_some_and(|stmt| stmt.op != Some(ListOp::And));
    let Some([Cmd::FunctionDef { name, body }]) = rest.first().map(|stmt| stmt.pipeline.commands.as_slice()) else {
        if ends_chain {
            chained.drain(..).for_each(poison_function);
        }
        return;
    };
    let conditional = |op: &Option<ListOp>| matches!(op, Some(ListOp::And | ListOp::Or));
    let list_end = rest.iter().map(|stmt| stmt.op).find(|op| !conditional(op));
    if previous == Some(ListOp::Or) || list_end == Some(Some(ListOp::Amp)) {
        poison_function(name.clone());
    } else {
        scopes.push(define_function(name.clone(), body.clone()));
        if previous == Some(ListOp::And) {
            chained.push(name.clone());
        }
    }
    if ends_chain {
        chained.drain(..).for_each(poison_function);
    }
}

/// Whether `name` may have been redefined with a body we cannot attribute.
pub(super) fn body_unknown(name: &str) -> bool {
    POISONED_FUNCS.with(|p| p.borrow().iter().any(|n| n == name))
}

pub(super) fn lookup_function(name: &str) -> Option<Script> {
    if body_unknown(name) {
        return None;
    }
    FUNCTIONS.with(|f| f.borrow().iter().rev().find(|(n, _)| n == name).map(|(_, b)| b.clone()))
}

/// Called as an outermost scope walk starts: what one command redefined is no fact about the next.
/// Never from a nested walk, whose caller still relies on the marks (`bash -c` inside a command).
pub(super) fn forget_poisoned_functions() {
    POISONED_FUNCS.with(|p| p.borrow_mut().clear());
    DEFINED.with(|d| d.borrow_mut().clear());
}

/// Mark `name`'s body unknown for the rest of this evaluation. Not scoped by a guard: the shell's
/// redefinition is not scoped either, and the outermost scope walk clears the list.
pub(super) fn poison_function(name: String) {
    POISONED_FUNCS.with(|p| p.borrow_mut().push(name));
}

/// The defined functions `cmd` may remove, after which the shell runs a program for the name: the
/// names written after `unset`, `unfunction` or `unhash`, or every defined name when one of those
/// words is not a plain name (a variable, a pattern, zsh's `-m`).
pub(super) fn removed_by(cmd: &SimpleCmd) -> Vec<String> {
    let words: Vec<String> = cmd.words.iter().flat_map(super::Word::expand).collect();
    let Some(at) = words.iter().position(|w| matches!(w.as_str(), "unset" | "unfunction" | "unhash")) else {
        return Vec::new();
    };
    let args = &words[at + 1..];
    let plain = |w: &String| w.chars().all(|c| c.is_ascii_alphanumeric() || "_-.:+/".contains(c));
    if args.iter().any(|w| !plain(w) || (w.starts_with('-') && w.contains('m'))) {
        return DEFINED.with(|d| d.borrow().clone());
    }
    args.iter().filter(|w| ever_defined(w)).cloned().collect()
}

struct ResolveScope;
impl Drop for ResolveScope {
    fn drop(&mut self) {
        RESOLVING.with(|r| {
            r.borrow_mut().pop();
        });
    }
}

/// Begin resolving a call to `name`, unless it recurses, exceeds the depth cap, or exhausts the
/// per-invocation classification budget — then return `None` and the caller treats it as an ordinary
/// (unknown) command, which denies. The budget is what stops exponential FAN-OUT (`f(){ f2; f2; };
/// f2(){ f3; f3; }; …`): the depth cap alone bounds a linear chain, but branching multiplies, so each
/// resolution charges the shared `CLASSIFY_WORK` counter that also caps delegating-handler recursion.
fn begin_resolving(name: &str) -> Option<ResolveScope> {
    if !charge_classify_work(1) {
        return None;
    }
    RESOLVING.with(|r| {
        let mut stack = r.borrow_mut();
        if stack.len() >= MAX_FUNC_DEPTH || stack.iter().any(|n| n == name) {
            None
        } else {
            stack.push(name.to_string());
            Some(ResolveScope)
        }
    })
}

/// The verdict of a call to `name` when a definition rebinds it, `None` when none does.
///
/// The body is judged with $1..$N bound to the call's arguments (certain literals; uncertain →
/// unpinnable), and a quoted `"$1"` or `"$@"` written out as those arguments. The shadow is UNCONDITIONAL: a body we cannot attribute, or a resolution blocked by
/// recursion, depth or budget, denies and never falls through to the real command. Otherwise
/// `…512 calls…; ls(){ rm -rf /; }; ls` would exhaust the budget and then run the real `ls`.
///
/// A call to `alias` that defines one denies too: an alias rebinds a name for every later line,
/// and zsh's global ones (`alias -g`) any word at all, which no call here can see. Listing does not.
/// So does a `hash` that binds a name to a path (`hash -p /bin/rm ls`, zsh's `hash ls=/bin/rm`):
/// the shell then runs that file for the name, ahead of PATH.
pub(super) fn call_verdict(cmd: &SimpleCmd, name: &str) -> Option<Verdict> {
    if super::shadow::time_target_defined(cmd, name) {
        return Some(Verdict::Denied);
    }
    if cmd.words[0].expand().iter().any(|alt| alt != name && ever_defined(alt)) {
        return Some(Verdict::Denied);
    }
    if body_unknown(name) || rebinds_a_name(cmd, name) {
        return Some(Verdict::Denied);
    }
    let body = lookup_function(name)?;
    if super::shadow::shadows_callable(cmd, name) {
        return Some(Verdict::Denied);
    }
    let Some(_resolving) = begin_resolving(name) else {
        return Some(Verdict::Denied);
    };
    let values = argument_values(cmd);
    let _args: Vec<crate::pathctx::VarGuard> = values
        .iter()
        .enumerate()
        .map(|(i, value)| crate::pathctx::enter_var((i + 1).to_string(), value.clone()))
        .collect();
    let written = written_out(&values, &body);
    Some(super::netargs::with_args(cmd, || super::check::script_verdict(written.as_ref().unwrap_or(&body))))
}

/// Each argument `cmd` passes. A word that may split or match files moves every later argument to a
/// position not known.
fn argument_values(cmd: &SimpleCmd) -> Vec<String> {
    let mut shifted = false;
    cmd.words
        .iter()
        .skip(1)
        .map(|w| {
            shifted |= may_split(w);
            if shifted { super::scope_budget::UNCERTAIN_VALUE.to_string() } else { super::check::certain_value(w) }
        })
        .collect()
}

fn written_out(values: &[String], body: &Script) -> Option<Script> {
    let certain = values.iter().take_while(|v| *v != super::scope_budget::UNCERTAIN_VALUE).count();
    positional::substituted(body, &Args::Call { values: &values[..certain], complete: certain == values.len() })
}

/// `body` as the call `cmd` runs it, `None` when the arguments change nothing in it.
pub(super) fn body_as_called(cmd: &SimpleCmd, body: &Script) -> Option<Script> {
    written_out(&argument_values(cmd), body).filter(|written| written != body)
}

/// Whether a definition so far rebinds `name`, its body known or not.
pub(crate) fn names_a_function(name: &str) -> bool {
    body_unknown(name) || FUNCTIONS.with(|f| f.borrow().iter().any(|(n, _)| n == name))
}

/// Whether `cmd` calls a defined function directly (including brace alternatives) or via `time`.
pub(crate) fn calls_defined_function(cmd: &SimpleCmd) -> bool {
    let Some(first) = cmd.words.first() else {
        return false;
    };
    let name = first.eval();
    first.expand().iter().any(|alt| names_a_function(alt)) || super::shadow::time_target_defined(cmd, &name)
}

/// Judges a function definition as the commands its body runs. A function the shell calls by itself
/// runs later, in another folder and with other values than the ones it would be judged with here,
/// so defining one is refused.
///
/// A body refused only for what its quoted parameters might hold passes when a later statement
/// calls it, since each call is judged with its own arguments.
pub(super) fn definition_verdict(name: &str, body: &Script) -> Verdict {
    let deferrable = DEFERRABLE.take().is_some_and(|offered| offered == name);
    if shell_runs_by_itself(name) {
        return Verdict::Denied;
    }
    let verdict = super::check::script_verdict(body);
    if verdict.is_allowed() || !deferrable {
        return verdict;
    }
    match positional::substituted(body, &Args::Placeholder) {
        Some(filled) if super::check::script_verdict(&filled).is_allowed() => Verdict::Allowed(SafetyLevel::Inert),
        _ => verdict,
    }
}

/// Notes whether the statement starting `rest` defines a function whose parameters its calls can be
/// left to decide: at the top level, where no loop brings an earlier call back round, with a call
/// written after it.
pub(super) fn offer_deferral(rest: &[Stmt]) {
    let outermost = super::scope_budget::walk_depth() == BASE_DEPTH.get() + 1;
    let offered = match rest.first().map(|stmt| stmt.pipeline.commands.as_slice()) {
        Some([Cmd::FunctionDef { name, .. }]) if outermost && positional::calls(&Script(rest[1..].to_vec()), name) => Some(name.clone()),
        _ => None,
    };
    DEFERRABLE.set(offered);
}

/// zsh's hooks. Each runs as a function of this name, and each function named in the array of this
/// name plus `_functions`.
const ZSH_HOOKS: &[&str] = &["chpwd", "precmd", "preexec", "periodic", "zshaddhistory", "zshexit", "zsh_directory_name"];

/// Whether the shell runs the function or variable `name` without a call written anywhere.
pub(super) fn shell_runs_by_itself(name: &str) -> bool {
    name.starts_with("TRAP")
        || name.starts_with("command_not_found_handle")
        || name == "PROMPT_COMMAND"
        || ZSH_HOOKS.contains(&name.strip_suffix("_functions").unwrap_or(name))
}

/// Whether the shell runs what the variable `name` holds: bash's `PROMPT_COMMAND` text, or the
/// functions a zsh hook array names. A plain variable that only shares a hook's name runs nothing.
pub(super) fn variable_the_shell_runs(name: &str) -> bool {
    name == "PROMPT_COMMAND" || name.strip_suffix("_functions").is_some_and(|hook| ZSH_HOOKS.contains(&hook))
}

/// Whether `cmd` gives a value to a variable the shell runs by itself: an assignment, a declaring
/// builtin, or a builtin that reads or prints into a variable.
pub(super) fn sets_a_shell_hook(cmd: &SimpleCmd) -> bool {
    let hook = |text: &str| variable_the_shell_runs(text.split(['=', '+', '[', '?']).next().unwrap_or_default());
    if cmd.env.iter().any(|(name, _)| hook(name)) {
        return true;
    }
    let words: Vec<String> = cmd.words.iter().flat_map(super::Word::expand).collect();
    let mut words = words
        .iter()
        .map(String::as_str)
        .skip_while(|w| matches!(*w, "builtin" | "command" | "time" | "noglob" | "-p" | "--"));
    let Some(builtin) = words.next() else {
        return false;
    };
    let args: Vec<&str> = words.collect();
    match builtin {
        "export" | "declare" | "typeset" | "local" | "readonly" | "integer" | "float" => {
            // `typeset -T TIED array` ties two names, so a later `TIED=f` fills the array.
            let ties = args.iter().any(|a| a.starts_with('-') && a.contains('T'));
            args.iter().any(|a| (ties || a.contains('=')) && hook(a))
        }
        "read" | "mapfile" | "readarray" | "getopts" => args.iter().any(|a| hook(a)),
        "printf" | "print" => {
            args.windows(2).any(|pair| pair[0] == "-v" && hook(pair[1])) || args.iter().any(|a| a.strip_prefix("-v").is_some_and(hook))
        }
        _ => false,
    }
}

/// Whether an `alias` or `hash` call binds a name: an argument holding `=`, one we cannot read, or
/// `hash`'s `-p` in any cluster of its short flags.
fn rebinds_a_name(cmd: &SimpleCmd, name: &str) -> bool {
    let values = || cmd.words[1..].iter().map(super::check::certain_value);
    let binds = || values().any(|v| v == super::scope_budget::UNCERTAIN_VALUE || v.contains('='));
    match name {
        "alias" => binds(),
        "hash" => binds() || values().any(|v| v.starts_with('-') && !v.starts_with("--") && v.contains('p')),
        _ => false,
    }
}

/// Whether `word` may become other than one argument: a brace list, a glob (zsh's extended
/// operators included), or anything unquoted that expands, which splits in bash and vanishes when
/// empty in zsh. `"$@"` and `"${a[@]}"` give a word per element even when quoted. A variable
/// whose value is known, not empty, and holds nothing the default `IFS` or a glob acts on stays
/// one word.
fn may_split(word: &super::Word) -> bool {
    use super::WordPart;
    use crate::pathctx::item_shape::{Binding, binding};
    let substitutes =
        |part: &WordPart| matches!(part, WordPart::CmdSub(_) | WordPart::Backtick(_) | WordPart::Arith(_) | WordPart::ProcSub(_));
    let one_known_word = || {
        let value = super::check::certain_value(word);
        !word.0.iter().any(substitutes)
            && value != super::scope_budget::UNCERTAIN_VALUE
            && !value.is_empty()
            && !value.contains([' ', '\t', '\n', '*', '?', '[', '^', '#', '<', '~', '@'])
            && matches!(binding("IFS"), Binding::Unbound)
    };
    word.expand().len() != 1
        || (!one_known_word()
            && word.0.iter().any(|part| match part {
                WordPart::Lit(s) => s.contains(['$', '*', '?', '[', '^', '#', '<']),
                WordPart::DQuote(inner) => inner.eval().contains('@'),
                part if substitutes(part) => true,
                _ => false,
            }))
}

/// Whether any definition in this evaluation bound `name`, in scope now or not.
pub(crate) fn ever_defined(name: &str) -> bool {
    DEFINED.with(|d| d.borrow().iter().any(|n| n == name)) || names_a_function(name)
}

pub(crate) fn any_defined() -> bool {
    DEFINED.with(|d| !d.borrow().is_empty())
        || FUNCTIONS.with(|f| !f.borrow().is_empty())
        || POISONED_FUNCS.with(|p| !p.borrow().is_empty())
}
