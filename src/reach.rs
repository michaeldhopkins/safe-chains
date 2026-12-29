use crate::{pathctx, sanitize_display};

/// Why a not-auto-approved command's path reach was flagged — so the nudge can explain the actual
/// reason instead of a one-size-fits-all "outside the working directory". A peer's hidden file and a
/// path genuinely above cwd both deny, but the remedy differs, and conflating them is what reads as
/// "directory parsing is broken".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReachReason {
    /// A known credential store (`.ssh`, `.aws`, keychain…).
    Credential,
    /// A place in another user's home folder that is not a credential store. It is kept as private
    /// as one, but calling a source checkout "a credential store" is false, and the usual cause is
    /// a command copied from someone else's machine.
    OtherUsersHome,
    /// A file safe-chains reads its OWN permissions from (`~/.config/safe-chains.toml`,
    /// `~/.claude/settings.json`). Distinct from `OutsideWorkspace` because the generic remedy
    /// there — grant the path — is not merely unhelpful but FALSE: the write face is frozen, so
    /// following the advice changes nothing. For safe-chains' own config it is also circular,
    /// telling the user to edit the file they are being stopped from editing.
    FrozenTrustFile,
    /// The DIRECTORY a trust file lives in. Distinct from `FrozenTrustFile` because only HALF of
    /// it is refused: writing a file into `~/.config` is ordinary and stays allowed, and only
    /// removing or replacing the directory is not. Copy that said "this is refused" flatly would
    /// misdescribe a directory the user explicitly granted.
    FrozenTrustRoot,
    /// One of the files that decide who may log in (`/etc/passwd`, `/etc/sudoers`, `/etc/pam.d`,
    /// the loader and boot). Same false-remedy problem as `FrozenTrustFile`.
    FrozenSystemIntegrity,
    /// A raw block or character device (`/dev/mem`, `/dev/rdisk0`, `/dev/sda`). Distinct from
    /// `FrozenSystemIntegrity` because the `device` rung outranks `system-integrity`, so without
    /// its own arm every device was explained as a file that "decides who may log in" — which is
    /// both false and unhelpful about the thing that actually makes a device dangerous.
    RawDevice,
    /// Genuinely above/outside the working directory.
    OutsideWorkspace,
    /// A path inside a working directory safe-chains does not recognize as a project.
    UnknownProject,
    /// A path built by an interpolation that nothing confines (`./out/$i`, `> $(cmd)`). It is not
    /// outside anything — it names WHATEVER the value turns out to be, which is why it cannot be
    /// admitted — so the remedy is to constrain the spelling, not to grant a directory.
    Unconfined,
    /// A temp path that is NOT this session's scratchpad. Reading and writing it is fine; RUNNING
    /// code from it is not, because anonymous `/tmp` is where downloaded/foreign code lands. This
    /// is the one reach whose remedy is usually "that IS my working directory" — so the nudge says
    /// how to bless it rather than implying the agent did something wrong.
    ForeignTemp,
    RepositorySnapshot,
    /// A git or jj command run in a folder safe-chains does not know as a project. The repository
    /// there carries configuration nobody reviewed, and both tools run the programs it names.
    RepositoryFolder,
}

impl ReachReason {
    /// The reason as the reader should hear it: a snapshot refusal whose `--ignore-working-copy`
    /// form would not be approved either (a stricter level) is reported as the trust root it is.
    pub fn settled(self, command: &str, approved: &dyn Fn(&str) -> bool) -> ReachReason {
        match self {
            ReachReason::RepositorySnapshot if !without_snapshot(command).is_some_and(|c| approved(&c)) => ReachReason::FrozenTrustRoot,
            reason => reason,
        }
    }

    /// Whether naming this path in `~/.config/safe-chains.toml` actually changes the verdict.
    ///
    /// The refusal copy offers a grant, or explains that granting will not help, and the two must
    /// not diverge: advice that does nothing costs more than silence, because the reader follows
    /// it, sees no change, and stops believing the rest. `a_refusal_offers_a_grant_only_when_one_
    /// would_work` runs the verdict twice — once with the grant applied — and holds this to it.
    ///
    /// `Credential` is `true` as of 2026-09-01 and was `false` before it. A grant naming a store
    /// used to move the locus and leave `reads_secret` set, so the message's "name that path"
    /// advice was FALSE while reading exactly right. That is the failure this pairing exists to
    /// catch, and it went unnoticed because nothing compared the sentence to the behaviour.
    pub fn grant_helps(self) -> bool {
        match self {
            // A grant that NAMES the store clears the shield for reading it.
            ReachReason::Credential | ReachReason::OtherUsersHome | ReachReason::RawDevice => true,
            // "That IS my working directory" is the usual answer here.
            ReachReason::ForeignTemp | ReachReason::OutsideWorkspace | ReachReason::UnknownProject | ReachReason::RepositoryFolder => true,
            // Frozen faces stay frozen however specifically they are named: an agent that can edit
            // the trust file decides what is approved next, and one that can write `/etc/sudoers`
            // owns the machine's authorization substrate.
            ReachReason::FrozenTrustFile
            | ReachReason::FrozenTrustRoot
            | ReachReason::FrozenSystemIntegrity
            | ReachReason::RepositorySnapshot => false,
            // There is no path to grant. The remedy is to constrain the spelling.
            ReachReason::Unconfined => false,
        }
    }

    /// The self-contained nudge body ("it reaches `X`, …") including the reason-appropriate remedy.
    /// Callers add their own framing (block / please-confirm) and the docs link.
    pub fn message(self, path: &str) -> String {
        let path = &sanitize_display(path);
        match self {
            ReachReason::Credential => format!(
                "it reaches `{path}`, a credential store. The agent has no ordinary reason to touch \
                 one. If that was not intended, stop it. If you do want to allow it, name that path \
                 in ~/.config/safe-chains.toml. A grant on a parent directory does not reach a \
                 credential store"
            ),
            ReachReason::OtherUsersHome => format!(
                "it reaches `{path}`, inside another user's home folder. safe-chains treats \
                 everything there as that user's private files. If the path came from someone \
                 else's machine, change it to the same place on this one. If you do want to allow \
                 it, name that path in ~/.config/safe-chains.toml"
            ),
            ReachReason::RawDevice => format!(
                "it reaches `{path}`, a raw device. Reading one is not reading a file — a disk \
                 device hands over every file on it and memory hands over every secret in it — and \
                 writing one goes underneath the filesystem entirely. If you do want the read, \
                 name that path in ~/.config/safe-chains.toml; the write stays refused"
            ),
            ReachReason::FrozenTrustFile => format!(
                "it reaches `{path}`. safe-chains reads its permissions from that file, so a write \
                 there is never auto-approved. No grant changes this. Run it yourself if you meant to"
            ),
            ReachReason::FrozenTrustRoot => format!(
                "it reaches `{path}`. safe-chains reads its permissions from a file in that \
                 directory, so removing or replacing it, or writing to a jj repository there, is \
                 never auto-approved. No grant changes this. Run it yourself if you meant to"
            ),
            ReachReason::FrozenSystemIntegrity => format!(
                "it reaches `{path}`. That file decides who may log in, so a write there is never \
                 auto-approved. No grant changes this. Run it yourself if you meant to"
            ),
            ReachReason::ForeignTemp => format!(
                "it runs code from `{path}`, a temporary directory that is not this session's \
                 scratchpad. Reading and writing temp files is fine. Running code from there is \
                 not, because a downloaded script lands in the same place. If this is a working \
                 directory you trust, grant it in ~/.config/safe-chains.toml. A scratchpad the \
                 harness reports for this session is recognized on its own and needs no grant"
            ),
            ReachReason::Unconfined => format!(
                "the path `{path}` is built by an interpolation, so what it names depends on a \
                 value the command does not show. It could be anywhere, which is why it cannot be \
                 auto-approved. If the interpolated part cannot contain a `/`, put literal text \
                 beside it in the same path component. `out/dx_$i.txt` is approved where `out/$i` \
                 is not: the first is a filename whatever `$i` holds, and the second could be `..`"
            ),
            ReachReason::RepositorySnapshot => format!(
                "it uses `{path}` as the jj repository, and jj writes a snapshot there before it \
                 reads. Add --ignore-working-copy after `jj` to read without the snapshot. Edits \
                 since the last snapshot will not show. No grant changes this"
            ),
            ReachReason::RepositoryFolder => {
                let reads_clause = if crate::pathctx::consumer::consumer_is_sandboxed() {
                    ", or list the folder that holds such copies under repository_roots there to allow only reads"
                } else {
                    ""
                };
                format!(
                    "it opens the repository in `{path}`, a folder safe-chains does not know as a project. \
                     A repository carries its own configuration and git and jj run the programs it names. \
                     To allow it, grant that folder in ~/.config/safe-chains.toml{reads_clause}"
                )
            }
            ReachReason::OutsideWorkspace => match pathctx::display_cwd().map(|c| sanitize_display(&c)) {
                Some(cwd) => format!(
                    "it reaches `{path}`, outside the working directory `{cwd}`. If the agent is \
                     running from the wrong directory, relaunch it where you meant to be. To allow \
                     it from here, grant that path in ~/.config/safe-chains.toml"
                ),
                None => format!(
                    "it reaches `{path}`, outside the working directory. To allow it, grant that \
                     path in ~/.config/safe-chains.toml"
                ),
            },
            ReachReason::UnknownProject => match pathctx::display_cwd().map(|c| sanitize_display(&c)) {
                Some(cwd) => format!(
                    "it reaches `{path}` in `{cwd}`, a folder safe-chains does not know as a \
                     project. If the agent is running from the wrong directory, relaunch it where \
                     you meant to be. To allow it from here, grant that path in \
                     ~/.config/safe-chains.toml"
                ),
                None => format!(
                    "it reaches `{path}`, a folder safe-chains does not know as a project. To \
                     allow it, grant that path in ~/.config/safe-chains.toml"
                ),
            },
        }
    }

    /// The same reason, as a boundary note may show it. A reason whose ordinary text suggests a
    /// config change drops that suggestion. The others stay word for word.
    pub fn for_boundary(self, path: &str) -> String {
        let path = sanitize_display(path);
        match self {
            ReachReason::Credential => format!(
                "it reaches `{path}`, a credential store. The agent has no ordinary reason to touch \
                 one. If that was not intended, stop it"
            ),
            ReachReason::OtherUsersHome => format!(
                "it reaches `{path}`, inside another user's home folder. safe-chains treats \
                 everything there as that user's private files"
            ),
            ReachReason::RawDevice => format!(
                "it reaches `{path}`, a raw device. Reading one is not reading a file. A disk \
                 device hands over every file on it and memory hands over every secret in it. \
                 Writing one goes underneath the filesystem entirely"
            ),
            ReachReason::OutsideWorkspace => match pathctx::display_cwd().map(|c| sanitize_display(&c)) {
                Some(cwd) => format!("it reaches `{path}`, outside the working directory `{cwd}`"),
                None => format!("it reaches `{path}`, outside the working directory"),
            },
            ReachReason::UnknownProject => match pathctx::display_cwd().map(|c| sanitize_display(&c)) {
                Some(cwd) => format!("it reaches `{path}` in `{cwd}`, a folder safe-chains does not know as a project"),
                None => format!("it reaches `{path}`, a folder safe-chains does not know as a project"),
            },
            ReachReason::ForeignTemp => format!(
                "it runs code from `{path}`, a temporary directory that is not this session's \
                 scratchpad. Reading and writing temp files is fine. Running code from there is \
                 not, because a downloaded script lands in the same place"
            ),
            ReachReason::RepositoryFolder => format!(
                "it opens the repository in `{path}`, a folder safe-chains does not know as a project. \
                 A repository carries its own configuration and git and jj run the programs it names"
            ),
            other => other.message(&path),
        }
    }
}

/// What a path's leading `~word` stands for.
enum Tilde {
    /// Another user's home: the same place under ours (`~/rest` for `/Users/someone/rest` or
    /// `~someone/rest`), so a refusal can tell a store of theirs (`.ssh`) from an ordinary folder.
    Theirs(String),
    /// `~ourname/rest`, which is `~/rest`.
    Ours(String),
    /// The directory stack's `~+`, `~-` and `~2`, whose value the line does not show.
    Stack,
}

fn tilde_of(path: &str) -> Option<Tilde> {
    let own = |rest: &str| if rest.is_empty() { "~".to_string() } else { format!("~/{rest}") };
    if let Some(named) = path.strip_prefix('~').filter(|r| !r.is_empty() && !r.starts_with('/')) {
        let (user, rest) = named.split_once('/').unwrap_or((named, ""));
        let home = crate::process_home::var().unwrap_or_default();
        let ours = home.rsplit_once('/').map(|(_, name)| name).unwrap_or_default();
        Some(if user == ours {
            Tilde::Ours(own(rest))
        } else if user.starts_with(['+', '-']) || user.bytes().all(|b| b.is_ascii_digit()) {
            Tilde::Stack
        } else {
            Tilde::Theirs(own(rest))
        })
    } else if crate::engine::resolve::regions::absolute_other_home(path) {
        Some(Tilde::Theirs(own(path.splitn(4, '/').nth(3).unwrap_or(""))))
    } else {
        None
    }
}

pub(crate) fn classify(resolved: &str) -> ReachReason {
    // Asked on the LITERAL structure, so an interpolated component cannot strip the credential
    // warning off a path that plainly names one. `cat ~/.ssh/$(id)` was reported as merely
    // "built by an interpolation" — offering to flank it, which can never help, while dropping
    // the one sentence that matters — and the CONFINED spelling fell through to
    // "outside the working directory", whose remedy is to GRANT the path.
    //
    // Granting a credential store IS possible now (a grant covers what it names), so the
    // objection is no longer "that remedy cannot work". It is that the generic wording says
    // "grant that path" while meaning the ordinary parent-directory grant, which is exactly
    // the form a credential store does not accept. The Credential arm spells out the
    // difference instead.
    let theirs = match tilde_of(resolved) {
        Some(Tilde::Ours(own)) => return classify(&own),
        Some(Tilde::Stack) => return ReachReason::Unconfined,
        Some(Tilde::Theirs(own)) => Some(own),
        None => None,
    };
    if theirs.as_deref().is_some_and(|own| !crate::engine::resolve::names_credential_store(own)) {
        ReachReason::OtherUsersHome
    } else if crate::engine::resolve::names_credential_store(resolved) {
        ReachReason::Credential
    } else if let Some(kind) = crate::engine::resolve::frozen_write_kind(resolved) {
        // Ahead of Unconfined and OutsideWorkspace for the same reason Credential is: both of
        // those end in "grant that path", which for a frozen write face is FALSE rather than
        // merely vague, and for safe-chains' own config it is circular as well.
        match kind {
            crate::engine::resolve::FrozenWrite::TrustFile => ReachReason::FrozenTrustFile,
            crate::engine::resolve::FrozenWrite::TrustRootDir => ReachReason::FrozenTrustRoot,
            crate::engine::resolve::FrozenWrite::SystemIntegrity => ReachReason::FrozenSystemIntegrity,
            crate::engine::resolve::FrozenWrite::RawDevice => ReachReason::RawDevice,
        }
    } else if crate::engine::resolve::anchoring_of(resolved) == crate::engine::facet::Anchoring::Opaque {
        // Ahead of OutsideWorkspace because it is the more specific diagnosis of the SAME
        // refusal, and the generic wording actively misleads here: it names a working-directory
        // problem the user does not have and a remedy (grant the path) that cannot work,
        // since the path is not a fixed path at all.
        ReachReason::Unconfined
    } else if is_inside_working_directory(resolved) {
        ReachReason::UnknownProject
    } else {
        ReachReason::OutsideWorkspace
    }
}

fn is_inside_working_directory(resolved: &str) -> bool {
    let Some(cwd) = pathctx::display_cwd().filter(|c| c.starts_with('/')) else {
        return false;
    };
    let abs = if resolved == "~" || resolved.starts_with("~/") {
        let Some(home) = pathctx::home_dir() else {
            return false;
        };
        match resolved.strip_prefix("~/") {
            Some(rest) => format!("{}/{rest}", home.trim_end_matches('/')),
            None => home,
        }
    } else if resolved.starts_with('/') {
        resolved.to_string()
    } else {
        return false;
    };
    let cwd_phys = pathctx::physical_directory(&cwd);
    let base = if cwd_phys == pathctx::UNRESOLVED_CWD { &cwd } else { &cwd_phys };
    crate::engine::resolve::regions::comparable_under(&abs, base)
}

pub(crate) fn without_snapshot(command: &str) -> Option<String> {
    let rest = command.trim_start().strip_prefix("jj")?;
    rest.starts_with([' ', '\t']).then(|| format!("jj --ignore-working-copy{rest}"))
}

pub(crate) fn repository_snapshot(command: &str) -> Option<(String, ReachReason)> {
    let rewritten = without_snapshot(command)?;
    let words = shell_words::split(command).ok()?;
    let repository = crate::pathgate::handlers::jj::repository_value(&words)?;
    if classify(crate::pathctx::place(&repository, None).judged()) != ReachReason::FrozenTrustRoot {
        return None;
    }
    (!crate::is_safe_command(command) && crate::is_safe_command(&rewritten)).then_some((repository, ReachReason::RepositorySnapshot))
}

pub(crate) fn repository_folder(command: &str) -> Option<(String, ReachReason)> {
    let words = shell_words::split(command).ok()?;
    if !matches!(words.first().map(String::as_str), Some("git" | "jj")) || crate::is_safe_command(command) {
        return None;
    }
    let named = crate::pathgate::handlers::jj::repository_value(&words).filter(|_| words[0] == "jj");
    let moved = if words[0] == "git" {
        git_chdir_values(&words).into_iter().fold(pathctx::cwd(), crate::pathgate::chdir::moved_into)
    } else {
        pathctx::cwd()
    };
    let _here = pathctx::enter_cwd(moved);
    let folder = pathctx::place(named.as_deref().unwrap_or("."), None).judged().to_string();
    if !folder.starts_with('/') {
        return None;
    }
    let helped =
        crate::engine::resolve::regions::hypothetical::with_hypothetical_grant(&folder, true, true, || crate::is_safe_command(command));
    helped.then_some((folder, ReachReason::RepositoryFolder))
}

fn git_chdir_values(words: &[String]) -> Vec<&str> {
    let mut dirs = Vec::new();
    let mut at = 1;
    while let Some(word) = words.get(at) {
        match word.as_str() {
            "-C" => {
                dirs.extend(words.get(at + 1).map(String::as_str));
                at += 2;
            }
            "-c" | "--git-dir" | "--work-tree" | "--namespace" => at += 2,
            flag if flag.starts_with('-') => at += 1,
            _ => break,
        }
    }
    dirs
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{ReachReason, git_chdir_values};
    use proptest::prelude::*;

    #[test]
    fn git_chdir_values_reads_only_the_options_before_the_subcommand() {
        let words = |line: &str| line.split(' ').map(String::from).collect::<Vec<_>>();
        assert_eq!(git_chdir_values(&words("git -C one -c k=v -C two status")), ["one", "two"]);
        assert_eq!(git_chdir_values(&words("git -C one status -C two")), ["one"]);
        assert!(git_chdir_values(&words("git status -C two")).is_empty());
        assert_eq!(git_chdir_values(&words("git --no-pager -C one status")), ["one"]);
    }

    #[test]
    fn a_reason_shown_with_a_boundary_does_not_suggest_a_config_change() {
        for reason in [
            ReachReason::Credential,
            ReachReason::OtherUsersHome,
            ReachReason::RawDevice,
            ReachReason::OutsideWorkspace,
            ReachReason::UnknownProject,
            ReachReason::ForeignTemp,
            ReachReason::RepositoryFolder,
            ReachReason::FrozenTrustFile,
            ReachReason::FrozenTrustRoot,
            ReachReason::FrozenSystemIntegrity,
            ReachReason::Unconfined,
            ReachReason::RepositorySnapshot,
        ] {
            let shown = reason.for_boundary("/etc/sudoers");
            assert!(!shown.contains("safe-chains.toml"), "{reason:?} suggests a config file: {shown}");
            assert!(!shown.contains("To allow"), "{reason:?} offers a grant: {shown}");
            assert!(!shown.contains("If you do want"), "{reason:?} offers a grant: {shown}");
            assert!(!shown.contains(';'), "{reason:?} has a semicolon: {shown}");
            assert!(!shown.contains('—'), "{reason:?} has an em dash: {shown}");
        }
        let frozen = ReachReason::FrozenTrustFile.for_boundary("~/.config/safe-chains.toml");
        assert_eq!(frozen, ReachReason::FrozenTrustFile.message("~/.config/safe-chains.toml"));
        let device = ReachReason::RawDevice.message("/dev/mem");
        assert!(device.contains("safe-chains.toml"), "the ordinary device reason still names the grant");
        assert!(!ReachReason::RawDevice.for_boundary("/dev/mem").contains("safe-chains.toml"));
    }

    #[test]
    fn an_unknown_project_inside_a_boundary_names_the_folder_and_offers_no_grant() {
        let _guard = crate::pathctx::enter(crate::pathctx::PathCtx::new(Some("/work/app".into()), crate::pathctx::Root::Unknown, None));
        let bounded = ReachReason::UnknownProject.for_boundary("notes.txt");
        assert!(bounded.contains("it reaches `notes.txt` in `/work/app`"), "{bounded}");
        assert!(!bounded.contains("safe-chains.toml"), "{bounded}");
        assert!(!bounded.contains("To allow"), "{bounded}");
        assert!(!bounded.contains("If you do want"), "{bounded}");
        assert!(!bounded.contains("relaunch"), "{bounded}");
        let ordinary = ReachReason::UnknownProject.message("notes.txt");
        assert!(ordinary.contains("in `/work/app`"), "{ordinary}");
        assert!(ordinary.contains("grant that path"), "{ordinary}");
    }

    pub(crate) const ALL: &[ReachReason] = &[
        ReachReason::RepositoryFolder,
        ReachReason::Credential,
        ReachReason::OtherUsersHome,
        ReachReason::FrozenTrustFile,
        ReachReason::FrozenTrustRoot,
        ReachReason::FrozenSystemIntegrity,
        ReachReason::RawDevice,
        ReachReason::OutsideWorkspace,
        ReachReason::UnknownProject,
        ReachReason::Unconfined,
        ReachReason::ForeignTemp,
        ReachReason::RepositorySnapshot,
    ];

    proptest! {
        #[test]
        fn every_reason_names_the_path_on_one_line(path in "[~/a-z.\n\r\t\u{202e} ]{1,24}") {
            for reason in ALL {
                let text = reason.message(&path);
                prop_assert_eq!(text.lines().count(), 1, "{:?}: {}", reason, text);
                prop_assert!(text.contains(&crate::sanitize_display(&path)), "{:?}: {}", reason, text);
            }
        }

        /// A place in another user's home is a credential store exactly when the same place in ours
        /// would be one, and otherwise it is that user's home, under either spelling of it.
        #[test]
        fn another_users_home_is_a_credential_store_only_where_ours_would_be(
            user in "zz[a-z]{1,6}",
            rest in proptest::sample::select(vec![
                "", "Source/headmaster", "notes.txt", ".bashrc", ".ssh", ".ssh/id_rsa", ".aws/credentials",
                ".gnupg/secring.gpg", "Library/Keychains/login.keychain-db", "projects/x/.env",
            ]),
            root in proptest::sample::select(vec!["/Users", "/home"]),
        ) {
            let tail = if rest.is_empty() { String::new() } else { format!("/{rest}") };
            let own = if rest.is_empty() { "~".to_string() } else { format!("~/{rest}") };
            let expected = if crate::engine::resolve::names_credential_store(&own) {
                ReachReason::Credential
            } else {
                ReachReason::OtherUsersHome
            };
            for path in [format!("{root}/{user}{tail}"), format!("~{user}{tail}")] {
                prop_assert_eq!(super::classify(&path), expected, "{}", path);
            }
        }

        /// Our own name after `~` is explained as `~` itself, and the directory stack's `~+`, `~-`
        /// and `~N` as a value the line does not show: neither is another user, nor a credential
        /// store merely for being spelt with a tilde.
        #[test]
        fn a_tilde_that_names_us_or_the_directory_stack_is_no_other_users_home(
            prefix in proptest::sample::select(vec!["ours", "+", "-", "+1", "-2", "3"]),
            rest in proptest::sample::select(vec!["", "notes.txt", "Source/x", ".ssh/id_rsa"]),
        ) {
            let home = crate::process_home::var().unwrap_or_default();
            let ours = home.rsplit_once('/').map(|(_, name)| name).unwrap_or_default();
            prop_assume!(!ours.is_empty());
            let tail = if rest.is_empty() { String::new() } else { format!("/{rest}") };
            let (path, expected) = if prefix == "ours" {
                (format!("~{ours}{tail}"), super::classify(&format!("~{tail}")))
            } else {
                (format!("~{prefix}{tail}"), ReachReason::Unconfined)
            };
            prop_assert_eq!(super::classify(&path), expected, "{}", path);
        }

        #[test]
        fn a_trust_root_reason_stays_short_and_plain(path in "[~/a-z.]{1,24}") {
            let trust = [
                ReachReason::FrozenTrustFile,
                ReachReason::FrozenTrustRoot,
                ReachReason::FrozenSystemIntegrity,
                ReachReason::RepositorySnapshot,
            ];
            for reason in trust {
                let text = reason.message(&path);
                let body = text.replacen(&path, "", 1);
                prop_assert!(body.chars().count() <= 240, "{:?} is {} characters: {}", reason, body.chars().count(), text);
                prop_assert!(!text.contains('\u{2014}') && !text.contains(':') && !text.contains(';'), "{:?}: {}", reason, text);
            }
        }
    }

    fn in_a_project<T>(body: impl FnOnce(&str) -> T) -> T {
        use crate::pathctx::{PathCtx, enter};
        let home = crate::process_home::var().expect("HOME");
        assert!(home.starts_with('/'), "HOME must be absolute for these tests: {home}");
        let ws = format!("{home}/projects/scproj");
        let _g = enter(PathCtx::new(Some(ws.clone()), crate::pathctx::Root::Known(ws), None));
        body(&home)
    }

    const OBSERVING: &[&str] = &["log", "diff", "show", "status", "st", "bookmark list", "op log", "op show", "file list", "tag list"];
    const MUTATING: &[&str] = &["new", "describe -m x", "abandon", "bookmark set main", "git fetch", "workspace update-stale"];

    proptest! {
        #[test]
        fn a_trust_root_repository_is_explained_by_its_snapshot_only_for_an_observing_sub(
            observing in any::<bool>(),
            pick in any::<prop::sample::Index>(),
            spelling in 0usize..3,
            root in prop::sample::select(vec![".claude", ".config"]),
            tail in prop::sample::select(vec!["", " --no-pager", " --quiet"]),
        ) {
            in_a_project(|home| {
                let repo = format!("{home}/{root}");
                let flag = match spelling {
                    0 => format!("-R {repo}"),
                    1 => format!("--repository {repo}"),
                    _ => format!("--repository={repo}"),
                };
                let sub = if observing { pick.get(OBSERVING) } else { pick.get(MUTATING) };
                let command = format!("jj {flag} {sub}{tail}");
                let ungranted = crate::workspace_overreach(&command);
                assert!(!matches!(ungranted, Some((_, ReachReason::RepositorySnapshot))), "{command}: {ungranted:?}");
                let reach = crate::engine::resolve::regions::with_grants(&[(repo.as_str(), true, true)], || crate::workspace_overreach(&command));
                if observing {
                    assert_eq!(reach, Some((repo.clone(), ReachReason::RepositorySnapshot)), "{command}");
                } else {
                    assert!(!matches!(reach, Some((_, ReachReason::RepositorySnapshot))), "{command}: {reach:?}");
                }
            });
        }
    }

    #[test]
    fn the_snapshot_reason_is_true_to_the_verdict() {
        use crate::engine::resolve::regions::with_grants;
        in_a_project(|home| {
            let repo = format!("{home}/.claude");
            let command = format!("jj -R {repo} log");
            let read = format!("jj --ignore-working-copy -R {repo} log");
            assert!(!crate::is_safe_command(&command));
            assert!(!crate::is_safe_command(&read), "a repository outside the project is not opened ungranted");
            assert!(with_grants(&[(repo.as_str(), true, true)], || crate::is_safe_command(&read)));
            assert!(!with_grants(&[(repo.as_str(), false, true)], || crate::is_safe_command(&command)));
            assert!(!ReachReason::RepositorySnapshot.grant_helps());
            for other in [format!("{home}/.config/safe-chains.toml"), "/etc/sudoers".to_string(), format!("{home}/x")] {
                let reach = crate::workspace_overreach(&format!("jj -R {other} log"));
                assert!(!matches!(reach, Some((_, ReachReason::RepositorySnapshot))), "{other}: {reach:?}");
            }
            assert_eq!(super::repository_snapshot(&format!("jjx -R {repo} log")), None);
            let snapshot = ReachReason::RepositorySnapshot;
            assert_eq!(snapshot.settled(&command, &|c| crate::is_safe_command(c)), ReachReason::FrozenTrustRoot);
            assert_eq!(
                with_grants(&[(repo.as_str(), true, true)], || snapshot.settled(&command, &|c| crate::is_safe_command(c))),
                snapshot
            );
            assert_eq!(snapshot.settled(&command, &|_| false), ReachReason::FrozenTrustRoot);
            assert_eq!(ReachReason::OutsideWorkspace.settled(&command, &|_| false), ReachReason::OutsideWorkspace);
        });
    }
}
