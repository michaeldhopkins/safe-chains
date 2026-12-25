//! A path inside the current project is an entry in that project's file, plus its pin.
//!
//! The entry is the one `--suggest` would draft, named by the file's canonical path, and the pin
//! is the one `--suggest` would print. Both are written only after a person at a terminal says so.

use std::fs;
use std::io::{IsTerminal, Write};
use std::path::{Component, Path, PathBuf};

use super::trust::{needs_trust, not_pinned};
use super::{EditError, SHOWN_PATH, edit, guard, surgery};
use crate::registry::custom::{project_file_from, project_root_from};
use crate::suggest::{self, GeneratedEntry, Outcome};

/// Add the project entry and its pin when `command` names a file inside the current project.
/// `Ok(None)` means this is not that case, and the ordinary user-config edit applies.
pub(super) fn add_project_entry(command: &str, level: &str) -> Result<Option<String>, EditError> {
    let Ok(start) = std::env::current_dir() else {
        return Ok(None);
    };
    add_at(&start, command, level, None)
}

fn add_at(start: &Path, command: &str, level: &str, answered: Option<&str>) -> Result<Option<String>, EditError> {
    let Some(file) = project_file(start, command)? else {
        return Ok(None);
    };
    let Some(draft) = drafted(command, level, &file)? else {
        return Ok(None);
    };
    let prepared = prepare(start, &draft.entries, &draft.also)?;
    let read = match answered {
        Some(line) => line.to_string(),
        None => {
            if !at_a_terminal() {
                return Err(EditError::NeedsPerson(command.to_string()));
            }
            print!("{}", prepared.prompt);
            let _ = std::io::stdout().flush();
            read_answer()
        }
    };
    if !answer_is_yes(&read) {
        return Err(EditError::Declined);
    }
    write_both(&prepared)?;
    Ok(Some(prepared.done))
}

struct Prepared {
    project_file: PathBuf,
    project_text: String,
    previous: String,
    user_path: PathBuf,
    user_text: String,
    prompt: String,
    done: String,
}

fn project_file(start: &Path, command: &str) -> Result<Option<PathBuf>, EditError> {
    let Some(root) = project_root_from(start) else {
        return Ok(None);
    };
    let words = program_words(command);
    if words.is_empty() {
        return Ok(None);
    }
    let mut found: Option<PathBuf> = None;
    let mut outside = false;
    for word in words {
        match place(&word, start, &root) {
            Place::Link => return Err(EditError::LinkLeaves(word)),
            Place::Outside => outside = true,
            Place::Inside(path) => {
                if found.as_ref().is_some_and(|got| got != &path) {
                    outside = true;
                }
                found = Some(path);
            }
        }
    }
    if outside { Ok(None) } else { Ok(found) }
}

fn program_words(command: &str) -> Vec<String> {
    let Ok(words) = shell_words::split(command) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut at_program = true;
    for word in words {
        if matches!(word.as_str(), "|" | "&&" | "||" | ";" | "&") {
            at_program = true;
            continue;
        }
        if !at_program {
            continue;
        }
        if is_assignment(&word) {
            continue;
        }
        if word.contains('/') {
            out.push(word);
        }
        at_program = false;
    }
    out
}

fn is_assignment(word: &str) -> bool {
    let Some((name, _)) = word.split_once('=') else {
        return false;
    };
    !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

enum Place {
    Inside(PathBuf),
    Outside,
    Link,
}

fn place(word: &str, cwd: &Path, root: &Path) -> Place {
    if word.contains('\0') || word.contains('$') || word.starts_with('~') || !word.contains('/') {
        return Place::Outside;
    }
    // Both sides go through `resolve`, so a directory link the project is under is the same link
    // for the root and for the named program.
    let Some(root) = resolve(root) else { return Place::Outside };
    let raw = if word.starts_with('/') { PathBuf::from(word) } else { cwd.join(word) };
    let (mut cur, mut followed) = (PathBuf::new(), false);
    for component in raw.components() {
        match component {
            Component::Prefix(_) => return if followed { Place::Link } else { Place::Outside },
            Component::RootDir => cur = PathBuf::from("/"),
            Component::CurDir => {}
            Component::ParentDir => {
                cur.pop();
            }
            Component::Normal(segment) => {
                cur.push(segment);
                if !is_link(&cur) {
                    continue;
                }
                followed |= !above_the_project(&cur, &root);
                let Some(target) = resolve(&cur) else { return Place::Link };
                cur = target;
            }
        }
    }
    let Some(canon) = resolve(&raw) else {
        return if followed { Place::Link } else { Place::Outside };
    };
    if canon.is_file() && canon.starts_with(&root) {
        Place::Inside(canon)
    } else if followed {
        Place::Link
    } else {
        Place::Outside
    }
}

fn resolve(path: &Path) -> Option<PathBuf> {
    fs::canonicalize(path).ok()
}

fn above_the_project(link: &Path, root: &Path) -> bool {
    let Some(parent) = link.parent().and_then(resolve) else { return false };
    let Some(target) = resolve(link) else { return false };
    target.is_dir() && parent.as_path() != root && root.starts_with(&parent) && root.starts_with(&target)
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

struct Draft {
    entries: Vec<GeneratedEntry>,
    also: Vec<String>,
}

fn drafted(command: &str, level: &str, file: &Path) -> Result<Option<Draft>, EditError> {
    let Some(name) = file.to_str() else {
        return Ok(None);
    };
    let Some(basename) = file.file_name().and_then(|s| s.to_str()) else {
        return Ok(None);
    };
    let (mut entries, also) = match suggest::analyze(command) {
        Outcome::AlreadyAllowed => return Err(EditError::AlreadyApproved),
        Outcome::Unparseable => return Err(EditError::Unparseable),
        Outcome::RecognizedButDenied { names } => return Err(EditError::BuiltIn(names)),
        Outcome::Generated { entries, also_recognized } => (entries, also_recognized),
    };
    // A path spelling is drafted under the path itself, so the file is compared by its last part.
    if entries.len() != 1 || Path::new(&entries[0].name).file_name().and_then(|s| s.to_str()) != Some(basename) {
        return Ok(None);
    }
    guard::check_entry_name(basename)?;
    guard::check_entry_name(&basename.to_ascii_lowercase())?;
    if suggest::is_known(&basename.to_ascii_lowercase()) {
        return Err(EditError::BuiltIn(vec![basename.to_string()]));
    }
    if entries[0].subs.is_empty()
        && let Some(sub) = hidden_sub(command, basename)
    {
        return Err(EditError::SubAfterFlags(basename.to_string(), sub));
    }
    entries[0].name = name.to_string();
    entries[0].level = level.to_string();
    Ok(Some(Draft { entries, also }))
}

fn hidden_sub(command: &str, basename: &str) -> Option<String> {
    let words = shell_words::split(command).ok()?;
    for (at, word) in words.iter().enumerate() {
        let names_it = word == basename || word.ends_with(&format!("/{basename}"));
        if !names_it || at > 0 && !matches!(words[at - 1].as_str(), "|" | "&&" | "||" | ";") {
            continue;
        }
        let rest = &words[at + 1..];
        let hidden = rest.first().is_some_and(|w| w.starts_with('-'))
            && rest
                .iter()
                .take_while(|w| !matches!(w.as_str(), "|" | "&&" | "||" | ";"))
                .any(|w| suggest::is_sub_word(w));
        if hidden {
            return rest.iter().find(|w| suggest::is_sub_word(w)).cloned();
        }
    }
    None
}

fn prepare(start: &Path, entries: &[GeneratedEntry], also: &[String]) -> Result<Prepared, EditError> {
    let project_file = project_file_from(start);
    let shown = crate::sanitize_display(&project_file.display().to_string());
    let existing = read_project(&project_file, &shown)?;
    let names = command_names(&existing).map_err(|why| EditError::ProjectDoesNotLoad { shown: shown.clone(), why })?;
    let entry_name = entries[0].name.clone();
    if names.iter().any(|name| name == &entry_name) {
        return Err(EditError::ProjectHasEntry { shown, name: entry_name });
    }
    let merged = suggest::merged_content(&existing, entries);
    if let Err(why) = crate::registry::load_toml(&merged, "custom-project") {
        return Err(EditError::ProjectDoesNotLoad { shown, why: first_line(&why) });
    }
    let dir = canonical_dir(&project_file, &shown)?;
    let (user_path, user_text, pin) = pinned_user(&project_file, existing.as_bytes(), &merged, &dir, &shown)?;
    let block = suggest::render_toml(entries);
    let described = edit::describe(&entries[0]);
    let note = if also.is_empty() { String::new() } else { edit::also_recognized_note(also) };
    Ok(Prepared {
        project_file,
        project_text: merged,
        previous: existing,
        user_path,
        user_text,
        prompt: prompt(&shown, &block, &described, &pin),
        done: done(&shown, &block, &described, &note),
    })
}

fn read_project(path: &Path, shown: &str) -> Result<String, EditError> {
    match fs::read_to_string(path) {
        Ok(source) => Ok(source),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(EditError::ProjectUnreadable { shown: shown.to_string(), why: e.to_string() }),
    }
}

fn command_names(source: &str) -> Result<Vec<String>, String> {
    if source.trim().is_empty() {
        return Ok(Vec::new());
    }
    let value: toml::Value = toml::from_str(source).map_err(|e| first_line(&e.to_string()))?;
    let Some(commands) = value.get("command") else {
        return Ok(Vec::new());
    };
    let Some(list) = commands.as_array() else {
        return Err("`command` must be a list of [[command]] tables".into());
    };
    Ok(list
        .iter()
        .filter_map(|entry| entry.get("name").and_then(toml::Value::as_str).map(str::to_string))
        .collect())
}

fn first_line(text: &str) -> String {
    text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("unknown error").to_string()
}

fn prompt(shown: &str, block: &str, described: &str, pin: &str) -> String {
    format!("Add this to {shown}:\n\n{block}\n{described}\nAnd this pin to {SHOWN_PATH}:\n\n{pin}\nAdd both? [y/N] ")
}

fn done(shown: &str, block: &str, described: &str, note: &str) -> String {
    format!(
        "Added to {shown}:\n\n{block}\n{described}\nAnd pinned it in {SHOWN_PATH}.\n\
         safe-chains approves it from the next command on, in this project.{note}\n\
         To undo it, remove the entry from {shown} and the pin from {SHOWN_PATH}."
    )
}

fn at_a_terminal() -> bool {
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

fn read_answer() -> String {
    let mut line = String::new();
    match std::io::stdin().read_line(&mut line) {
        Ok(0) | Err(_) => String::new(),
        Ok(_) => line,
    }
}

fn answer_is_yes(line: &str) -> bool {
    matches!(line.trim(), "y" | "Y" | "yes" | "YES" | "Yes")
}

fn write_both(prepared: &Prepared) -> Result<(), EditError> {
    let existed = prepared.project_file.is_file();
    super::write_atomically(&prepared.project_file, &prepared.project_text).map_err(|error| match error {
        EditError::WriteFailed(why) => EditError::ProjectWriteFailed { shown: prepared.project_file.display().to_string(), why },
        other => other,
    })?;
    if let Err(error) = super::write_atomically(&prepared.user_path, &prepared.user_text) {
        restore(&prepared.project_file, existed, &prepared.previous);
        return Err(error);
    }
    Ok(())
}

fn restore(path: &Path, existed: bool, previous: &str) {
    if existed {
        let _ = fs::write(path, previous);
    } else {
        let _ = fs::remove_file(path);
    }
}

fn canonical_dir(project_file: &Path, shown: &str) -> Result<String, EditError> {
    let Some(parent) = project_file.parent() else {
        return Err(EditError::ProjectUnreadable { shown: shown.to_string(), why: "the project file has no directory".into() });
    };
    let dir = fs::canonicalize(parent).map_err(|e| EditError::ProjectUnreadable { shown: shown.to_string(), why: e.to_string() })?;
    dir.to_str()
        .map(str::to_string)
        .ok_or_else(|| EditError::ProjectUnreadable { shown: shown.to_string(), why: "the project directory is not valid text".into() })
}

pub(super) fn message(error: &EditError) -> Option<String> {
    let unchanged = "Nothing was changed.";
    let show = crate::sanitize_display;
    match error {
        EditError::Declined => Some(unchanged.to_string()),
        EditError::NeedsPerson(command) => Some(format!(
            "Adding `{}` writes an entry in this project's .safe-chains.toml and a pin in {SHOWN_PATH}, and that \
             needs a person at the terminal. Run:\n  {}\n{unchanged}",
            show(command),
            super::step(super::Step::Add(command))
        )),
        EditError::LinkLeaves(word) => Some(format!(
            "`{}` is a link to somewhere outside this project, so an entry for it would approve a program this \
             project does not contain. {unchanged}",
            show(word)
        )),
        EditError::NotPinned { shown } => Some(format!("{} {unchanged}", not_pinned(&show(shown)))),
        EditError::ProjectDoesNotLoad { shown, why } => Some(format!(
            "`{}` is not valid TOML ({}), so adding to it would leave a file safe-chains could not load. {unchanged}",
            show(shown),
            show(why)
        )),
        EditError::ProjectHasEntry { shown, name } => {
            Some(format!("`{}` already has an entry for `{}`. {unchanged}", show(shown), show(name)))
        }
        EditError::ProjectUnreadable { shown, why } => {
            Some(format!("safe-chains could not read `{}`: {}. {unchanged}", show(shown), show(why)))
        }
        EditError::ProjectWriteFailed { shown, why } => {
            Some(format!("safe-chains could not write `{}`: {}. {unchanged}", show(shown), show(why)))
        }
        _ => None,
    }
}

fn pinned_user(project_file: &Path, existing: &[u8], merged: &str, dir: &str, shown: &str) -> Result<(PathBuf, String, String), EditError> {
    let user_path = super::user_config_path()?;
    let user_source = super::read_existing(&user_path)?;
    edit::check_loads(&user_source)?;
    if needs_trust(project_file, existing, &user_source) {
        return Err(EditError::NotPinned { shown: shown.to_string() });
    }
    let pin = suggest::pin_block(dir, &suggest::config_hash(merged.as_bytes()));
    let user_text = surgery::append(&user_source, &pin);
    edit::check_loads(&user_text)?;
    Ok((user_path, user_text, pin))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;

    use proptest::prelude::*;

    use crate::pathctx::PathCtx;
    use crate::registry::custom::build_dir;
    use crate::registry::with_test_commands;
    use crate::verdict::Verdict;

    struct Fixture {
        root: PathBuf,
        file: PathBuf,
        entry: String,
    }

    fn fixture() -> &'static Fixture {
        static FIXTURE: OnceLock<Fixture> = OnceLock::new();
        FIXTURE.get_or_init(|| {
            let root = build_dir().join("sc-project-path-entry");
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("bin")).expect("bin");
            std::fs::write(root.join("bin/dev"), "#!/bin/sh\n").expect("script");
            let root = std::fs::canonicalize(&root).expect("root");
            let file = std::fs::canonicalize(root.join("bin/dev")).expect("file");
            let name = file.to_str().expect("utf-8");
            let entry = format!("[[command]]\nname = {}\nlevel = \"SafeWrite\"\nmax_positional = 0\n", crate::suggest::toml_str(name));
            Fixture { root, file, entry }
        })
    }

    fn verdict(command: &str, entry: Option<&str>) -> Verdict {
        let fix = fixture();
        let cwd = fix.root.to_str().expect("utf-8").to_string();
        let ctx = PathCtx::new(Some(cwd.clone()), crate::pathctx::Root::Known(cwd), None);
        let run = || crate::command_verdict_in(command, ctx.clone());
        match entry {
            Some(source) => with_test_commands(source, run),
            None => run(),
        }
    }

    fn names_the_file(word: &str, root: &Path, file: &Path) -> bool {
        if word.contains('\0') || word.contains('$') || word.starts_with('~') || !word.contains('/') {
            return false;
        }
        let raw = if word.starts_with('/') { PathBuf::from(word) } else { root.join(word) };
        std::fs::canonicalize(raw).is_ok_and(|got| got.as_path() == file)
    }

    fn runs_the_file(command: &str) -> bool {
        let fix = fixture();
        let Ok(words) = shell_words::split(command) else {
            return false;
        };
        let mut at_program = true;
        for word in words {
            if matches!(word.as_str(), "|" | "&&" | "||" | ";" | "&") {
                at_program = true;
                continue;
            }
            if !at_program {
                continue;
            }
            if let Some((name, _)) = word.split_once('=')
                && !name.is_empty()
                && !name.contains('/')
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                continue;
            }
            if names_the_file(&word, &fix.root, &fix.file) {
                return true;
            }
            at_program = false;
        }
        false
    }

    #[test]
    fn the_entry_approves_that_file_and_no_other_name() {
        let fix = fixture();
        let spellings = ["bin/dev", "./bin/dev", "bin/../bin/dev", fix.file.to_str().unwrap()];
        for spelling in spellings {
            assert!(!verdict(spelling, None).is_allowed(), "{spelling} was already approved");
            assert!(verdict(spelling, Some(&fix.entry)).is_allowed(), "{spelling} did not match the entry");
        }
        assert!(!verdict("dev", Some(&fix.entry)).is_allowed(), "the bare name matched the file");
        assert!(!verdict("bin/other", Some(&fix.entry)).is_allowed());
        assert_eq!(verdict("zzother", None), verdict("zzother", Some(&fix.entry)));
        assert_eq!(verdict("ls", None), verdict("ls", Some(&fix.entry)));
    }

    fn arb_word() -> impl Strategy<Value = String> {
        let file = fixture().file.to_str().expect("utf-8").to_string();
        prop_oneof![
            "[a-z]{1,8}",
            "bin/[a-z]{1,6}",
            "\\./bin/[a-z]{1,6}",
            Just("bin/dev".to_string()),
            Just("./bin/dev".to_string()),
            Just("bin/../bin/dev".to_string()),
            Just(file),
            Just("ls".to_string()),
            Just("dev".to_string()),
            Just("--flag".to_string()),
        ]
    }

    proptest! {
        #[test]
        fn adding_the_entry_changes_no_command_that_does_not_run_that_file(words in proptest::collection::vec(arb_word(), 1..4)) {
            let command = words.join(" ");
            let without = verdict(&command, None);
            let with = verdict(&command, Some(&fixture().entry));
            if !runs_the_file(&command) {
                prop_assert_eq!(with, without, "{}", command);
            }
        }
    }

    fn stand_in() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("project");
        std::fs::create_dir_all(dir.path().join("bin")).expect("bin");
        std::fs::create_dir(dir.path().join(".git")).expect("git");
        std::fs::write(dir.path().join("bin/dev"), "#!/bin/sh\n").expect("script");
        dir
    }

    fn replied(home: &Path, start: &Path, command: &str, line: &str) -> Result<Option<String>, crate::userconfig::EditError> {
        crate::registry::custom::with_root(home, || super::add_at(start, command, "SafeWrite", Some(line)))
    }

    fn text_at(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    #[test]
    fn four_spellings_write_the_same_entry_and_only_that_file_is_approved() {
        let home = tempfile::tempdir().expect("home");
        let proj = stand_in();
        let other = stand_in();
        std::fs::write(proj.path().join("bin/other"), "#!/bin/sh\n").expect("other file");
        let absolute = proj.path().join("bin/dev");
        let absolute = absolute.to_str().expect("utf-8").to_string();
        let spellings = ["bin/dev", "./bin/dev", absolute.as_str(), "bin/../bin/dev"];

        let mut written = Vec::new();
        for spelling in spellings {
            let _ = std::fs::remove_file(proj.path().join(".safe-chains.toml"));
            let _ = std::fs::remove_file(home.path().join(".config/safe-chains.toml"));
            let text = replied(home.path(), proj.path(), spelling, "y").expect("add").expect("entry");
            assert!(text.contains("Added to"), "{spelling}: {text}");
            assert!(text.contains("And pinned it in ~/.config/safe-chains.toml."), "{text}");
            assert!(text.contains("in this project."), "{text}");
            written.push((text_at(&proj.path().join(".safe-chains.toml")), text_at(&home.path().join(".config/safe-chains.toml"))));
        }
        let (project_file, user_file) = &written[0];
        for (other_project, other_user) in &written[1..] {
            assert_eq!(other_project, project_file, "the spellings wrote different entries");
            assert_eq!(other_user, user_file, "the spellings wrote different pins");
        }
        let canonical = std::fs::canonicalize(proj.path().join("bin/dev")).expect("canon");
        let canonical = canonical.to_str().expect("utf-8");
        assert!(project_file.contains(&format!("name = {}", crate::suggest::toml_str(canonical))), "{project_file}");
        let project_path = proj.path().join(".safe-chains.toml");
        let bytes = std::fs::read(&project_path).expect("bytes");
        assert_eq!(crate::registry::custom::pin_match(&project_path, &bytes, user_file), crate::registry::custom::PinMatch::Current);

        let root = std::fs::canonicalize(proj.path()).expect("root");
        let root = root.to_str().expect("utf-8").to_string();
        let ctx = PathCtx::new(Some(root.clone()), crate::pathctx::Root::Known(root), None);
        let other_root = std::fs::canonicalize(other.path()).expect("other root");
        let other_root = other_root.to_str().expect("utf-8").to_string();
        let other_ctx = PathCtx::new(Some(other_root.clone()), crate::pathctx::Root::Known(other_root), None);
        let elsewhere = std::fs::canonicalize(other.path().join("bin/dev")).expect("elsewhere");
        let elsewhere = elsewhere.to_str().expect("utf-8").to_string();
        crate::registry::with_test_commands(project_file, || {
            for spelling in spellings {
                assert!(crate::command_verdict_in(spelling, ctx.clone()).is_allowed(), "{spelling} was not approved");
            }
            assert!(!crate::command_verdict_in("dev", ctx.clone()).is_allowed(), "the bare name was approved");
            assert!(!crate::command_verdict_in("bin/other", ctx.clone()).is_allowed(), "another file was approved");
            assert!(!crate::command_verdict_in("bin/dev", other_ctx.clone()).is_allowed(), "the other project was approved");
            assert!(!crate::command_verdict_in(&elsewhere, other_ctx).is_allowed(), "the other project's file was approved");
        });
    }

    #[test]
    fn an_existing_project_file_keeps_its_other_lines() {
        let home = tempfile::tempdir().expect("home");
        let proj = stand_in();
        let original = "# keep me\n[[command]]\nname = \"zzother\"\nlevel = \"Inert\"\nmax_positional = 0\n";
        std::fs::write(proj.path().join(".safe-chains.toml"), original).expect("project");
        std::fs::create_dir_all(home.path().join(".config")).expect("config");
        let dir = std::fs::canonicalize(proj.path()).expect("root");
        let pin = crate::suggest::pin_block(dir.to_str().expect("utf-8"), &crate::suggest::config_hash(original.as_bytes()));
        std::fs::write(home.path().join(".config/safe-chains.toml"), format!("# mine\n{pin}")).expect("user");
        let text = replied(home.path(), proj.path(), "bin/dev", "y").expect("add").expect("entry");
        assert!(text.contains("Added to"), "{text}");
        assert!(text.contains("And pinned it"), "{text}");
        let project_file = text_at(&proj.path().join(".safe-chains.toml"));
        assert!(project_file.starts_with(original), "{project_file}");
        assert!(project_file.contains("name = \"zzother\""), "{project_file}");
        let user_file = text_at(&home.path().join(".config/safe-chains.toml"));
        assert!(user_file.starts_with("# mine\n"), "{user_file}");
        assert!(user_file.contains("[[trusted]]"), "{user_file}");
    }

    #[test]
    fn a_declined_answer_leaves_both_files_byte_for_byte_unchanged() {
        let home = tempfile::tempdir().expect("home");
        let proj = stand_in();
        let project_bytes = b"# keep me\n[[command]]\nname = \"zzother\"\nlevel = \"Inert\"\nmax_positional = 0\n";
        let dir = std::fs::canonicalize(proj.path()).expect("root");
        let hash = crate::suggest::config_hash(project_bytes);
        let user_text = format!("# mine\n{}", crate::suggest::pin_block(dir.to_str().expect("utf-8"), &hash));
        let user_bytes = user_text.as_bytes();
        std::fs::write(proj.path().join(".safe-chains.toml"), project_bytes).expect("project");
        std::fs::create_dir_all(home.path().join(".config")).expect("config");
        std::fs::write(home.path().join(".config/safe-chains.toml"), user_bytes).expect("user");
        for line in ["n", "N", ""] {
            let err = replied(home.path(), proj.path(), "bin/dev", line).expect_err("declined");
            assert!(matches!(err, crate::userconfig::EditError::Declined), "{line}: {err}");
            assert_eq!(std::fs::read(proj.path().join(".safe-chains.toml")).expect("read project"), project_bytes);
            assert_eq!(std::fs::read(home.path().join(".config/safe-chains.toml")).expect("read user"), user_bytes);
        }
    }
}
