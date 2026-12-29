use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use super::TrustedEntry;
use super::project_policy::ProjectEntries;

pub(crate) const REPO_FILENAME: &str = ".safe-chains.toml";
pub(crate) const MAX_PROJECT_FILE_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectNoticeKind {
    Unpinned,
    Edited,
    LinkOutside,
    Unreadable,
    TooLarge,
    Rejected { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectNotice {
    pub file: PathBuf,
    pub dir: PathBuf,
    pub kind: ProjectNoticeKind,
}

impl ProjectNotice {
    /// Human-facing single-line warning naming the file and remediation without quoting file bytes.
    pub fn format_warning(&self) -> String {
        let file = crate::sanitize_display(&self.file.to_string_lossy());
        let dir = shell_folder(&crate::sanitize_display(&self.dir.to_string_lossy()));
        match &self.kind {
            ProjectNoticeKind::Unpinned => format!(
                "Warning: ignoring unpinned project config `{file}`. Run `safe-chains trust {dir}` and add the lines it prints to ~/.config/safe-chains.toml."
            ),
            ProjectNoticeKind::Edited => format!(
                "Warning: ignoring edited project config `{file}` (pin mismatch). Run `safe-chains trust {dir}` and replace its old `[[trusted]]` lines in ~/.config/safe-chains.toml with the new ones."
            ),
            ProjectNoticeKind::LinkOutside => {
                format!("Warning: ignoring project config `{file}` because symlink points outside pinned folder.")
            }
            ProjectNoticeKind::TooLarge => format!("Warning: ignoring project config `{file}` because it exceeds the 1 MiB size limit."),
            ProjectNoticeKind::Unreadable => {
                format!("Warning: ignoring unreadable project config `{file}`.")
            }
            ProjectNoticeKind::Rejected { reason } => {
                format!("Warning: ignoring rejected project config `{file}` ({reason}).")
            }
        }
    }
}

/// A folder as one word of a command a person can paste. A leading `~/` stays outside the quotes
/// so the shell still expands it.
pub(crate) fn shell_folder(dir: &str) -> String {
    match dir.strip_prefix("~/") {
        Some(rest) => format!("~/{}", shell_words::quote(rest)),
        None => shell_words::quote(dir).into_owned(),
    }
}

/// The text of the project file in `folder`, empty when there is none. A link out of the folder
/// and a file that is not regular are refused, and no refusal quotes what was read.
pub(crate) fn read_to_extend(folder: &Path) -> Result<String, String> {
    let canon_dir = fs::canonicalize(folder).map_err(|_| "cannot access the project folder".to_string())?;
    let candidate = canon_dir.join(REPO_FILENAME);
    if fs::symlink_metadata(&candidate).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) {
        return Ok(String::new());
    }
    let shown = crate::sanitize_display(&candidate.to_string_lossy());
    read_verified_file(&canon_dir, &candidate)
        .map(|(_, source, _)| source)
        .map_err(|kind| describe_reject_for_trust(&shown, &kind))
}

pub(crate) enum InspectedStatus {
    Pinned { summaries: Vec<String> },
    Skipped(ProjectNoticeKind),
}

pub(crate) struct InspectedProjectFile {
    pub file: PathBuf,
    pub dir: PathBuf,
    pub status: InspectedStatus,
}

#[derive(Default)]
pub(crate) struct ProjectScan {
    pub active: Option<(PathBuf, ProjectEntries)>,
    pub warnings: Vec<ProjectNotice>,
    pub inspected: Vec<InspectedProjectFile>,
}

/// Walks upward from `start` until a valid pinned `.safe-chains.toml` loads, warning on skipped ones.
pub(crate) fn scan_from_with_climb(start: &Path, trusted: &[TrustedEntry], climb: bool) -> ProjectScan {
    let mut result = ProjectScan::default();
    let mut dir = Some(start);
    while let Some(current) = dir {
        if let Some(entry) = inspect_dir(current, trusted) {
            match entry.status {
                ScanStatus::Pinned { entries } => {
                    result.active = Some((entry.file.clone(), entries));
                    result.inspected.push(InspectedProjectFile {
                        file: entry.file,
                        dir: entry.dir,
                        status: InspectedStatus::Pinned { summaries: Vec::new() },
                    });
                    break;
                }
                ScanStatus::Skipped(ref kind) => {
                    result
                        .warnings
                        .push(ProjectNotice { file: entry.file.clone(), dir: entry.dir.clone(), kind: kind.clone() });
                    result.inspected.push(InspectedProjectFile {
                        file: entry.file,
                        dir: entry.dir,
                        status: InspectedStatus::Skipped(kind.clone()),
                    });
                }
            }
        }
        dir = if climb { current.parent() } else { None };
    }
    result
}

#[cfg(test)]
pub(crate) fn scan_from(start: &Path, trusted: &[TrustedEntry]) -> ProjectScan {
    scan_from_with_climb(start, trusted, true)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustPlan {
    pub canon_dir: String,
    pub sha256: String,
    pub replaces_builtin: Vec<String>,
}

pub(crate) fn read_for_trust(folder: &Path) -> Result<TrustPlan, String> {
    let canon_dir = fs::canonicalize(folder).map_err(|_| {
        let shown = crate::sanitize_display(&folder.to_string_lossy());
        format!("cannot access folder `{shown}`")
    })?;
    if !canon_dir.is_dir() {
        let shown = crate::sanitize_display(&folder.to_string_lossy());
        return Err(format!("`{shown}` is not a directory"));
    }
    let candidate = canon_dir.join(REPO_FILENAME);
    let shown = crate::sanitize_display(&candidate.to_string_lossy());
    match fs::symlink_metadata(&candidate) {
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
            return Err(format!("no project config found at `{shown}`"));
        }
        Err(_) => return Err(format!("cannot inspect `{shown}`")),
        Ok(_) => {}
    }
    let (_, source, sha256) = match read_verified_file(&canon_dir, &candidate) {
        Ok(data) => data,
        Err(kind) => return Err(describe_reject_for_trust(&shown, &kind)),
    };
    let specs = super::project_policy::load_project_specs(&source)?;
    let mut replaces_builtin = Vec::new();
    for spec in &specs {
        if let Some(word) = super::hard_limits::spec_blocked(super::hard_limits::EntrySource::Project, spec) {
            let name = crate::sanitize_display(word);
            return Err(format!("refusing `{shown}`: `{name}` cannot be overridden and would be ignored"));
        }
        for word in std::iter::once(spec.name.as_str()).chain(spec.aliases.iter().map(String::as_str)) {
            if super::is_builtin_command(word) {
                let shown_name = crate::sanitize_display(word);
                if !replaces_builtin.contains(&shown_name) {
                    replaces_builtin.push(shown_name);
                }
            }
        }
    }
    Ok(TrustPlan { canon_dir: canon_dir.to_string_lossy().into_owned(), sha256, replaces_builtin })
}

fn describe_reject_for_trust(shown: &str, kind: &ProjectNoticeKind) -> String {
    match kind {
        ProjectNoticeKind::LinkOutside => format!("refusing `{shown}`: symlink points outside the pinned folder"),
        ProjectNoticeKind::TooLarge => format!("refusing `{shown}`: file exceeds the 1 MiB size limit"),
        ProjectNoticeKind::Unreadable => format!("refusing `{shown}`: unreadable or non-regular file"),
        ProjectNoticeKind::Rejected { reason } => format!("refusing `{shown}`: {reason}"),
        ProjectNoticeKind::Unpinned | ProjectNoticeKind::Edited => format!("refusing `{shown}`"),
    }
}

enum ScanStatus {
    Pinned { entries: ProjectEntries },
    Skipped(ProjectNoticeKind),
}

struct ScanEntry {
    file: PathBuf,
    dir: PathBuf,
    status: ScanStatus,
}

fn inspect_dir(dir: &Path, trusted: &[TrustedEntry]) -> Option<ScanEntry> {
    let candidate = dir.join(REPO_FILENAME);
    let meta = match fs::symlink_metadata(&candidate) {
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => return None,
        Err(_) => return Some(skipped(candidate, dir.to_path_buf(), ProjectNoticeKind::Unreadable)),
        Ok(m) => m,
    };
    let Ok(canon_dir) = fs::canonicalize(dir) else {
        return Some(skipped(candidate, dir.to_path_buf(), ProjectNoticeKind::Unreadable));
    };
    if !canon_dir.is_dir() {
        return Some(skipped(candidate, canon_dir, ProjectNoticeKind::Unreadable));
    }
    let (_bytes, source, sha256) = match read_from_meta(&meta, &canon_dir, &candidate) {
        Ok(ok) => ok,
        Err(kind) => return Some(skipped(candidate, canon_dir, kind)),
    };
    // Compared before it is parsed: nothing reads the contents of a file nobody pinned.
    let status = match classify_pin(&canon_dir, &sha256, trusted) {
        PinMatch::Pinned => match super::project_policy::load_project_entries(&source) {
            Ok(entries) => ScanStatus::Pinned { entries },
            Err(reason) => {
                let reason = super::project_policy::explain_refusal(&source, reason);
                ScanStatus::Skipped(ProjectNoticeKind::Rejected { reason })
            }
        },
        PinMatch::Edited => ScanStatus::Skipped(ProjectNoticeKind::Edited),
        PinMatch::Unpinned => ScanStatus::Skipped(ProjectNoticeKind::Unpinned),
    };
    Some(ScanEntry { file: candidate, dir: canon_dir, status })
}

fn skipped(file: PathBuf, dir: PathBuf, kind: ProjectNoticeKind) -> ScanEntry {
    ScanEntry { file, dir, status: ScanStatus::Skipped(kind) }
}

#[cfg(test)]
pub(super) fn is_pinned_regular(repo_file: &Path, bytes: &[u8], trusted: &[TrustedEntry]) -> bool {
    let Some(parent) = repo_file.parent() else {
        return false;
    };
    let Ok(canon_dir) = fs::canonicalize(parent) else {
        return false;
    };
    let Ok(meta) = fs::symlink_metadata(repo_file) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        let Ok(canon_target) = fs::canonicalize(repo_file) else {
            return false;
        };
        if !canon_target.starts_with(&canon_dir) || canon_target == canon_dir {
            return false;
        }
    } else if !meta.file_type().is_file() {
        return false;
    }
    matches!(classify_pin(&canon_dir, &super::sha256_hex(bytes), trusted), PinMatch::Pinned)
}

enum PinMatch {
    Pinned,
    Edited,
    Unpinned,
}

fn classify_pin(canon_dir: &Path, sha256: &str, trusted: &[TrustedEntry]) -> PinMatch {
    let mut dir_seen = false;
    for entry in trusted {
        if pinned_dir(&entry.path).as_deref() == Some(canon_dir) {
            dir_seen = true;
            if entry.sha256.trim().eq_ignore_ascii_case(sha256) {
                return PinMatch::Pinned;
            }
        }
    }
    if dir_seen { PinMatch::Edited } else { PinMatch::Unpinned }
}

/// The folder a pin names, without following links: a pin is for the real folder.
pub(super) fn pinned_dir(raw: &str) -> Option<PathBuf> {
    let home = || fs::canonicalize(crate::process_home::var().ok()?).ok();
    if let Some(rest) = raw.strip_prefix("~/") {
        Some(home()?.join(rest))
    } else if raw == "~" {
        home()
    } else {
        raw.starts_with('/').then(|| PathBuf::from(raw))
    }
}

fn read_verified_file(canon_dir: &Path, candidate: &Path) -> Result<(Vec<u8>, String, String), ProjectNoticeKind> {
    let meta = fs::symlink_metadata(candidate).map_err(|_| ProjectNoticeKind::Unreadable)?;
    read_from_meta(&meta, canon_dir, candidate)
}

fn read_from_meta(meta: &fs::Metadata, canon_dir: &Path, candidate: &Path) -> Result<(Vec<u8>, String, String), ProjectNoticeKind> {
    let read_path = if meta.file_type().is_symlink() {
        let canon_target = match fs::canonicalize(candidate) {
            Ok(p) => p,
            Err(_) => {
                let escapes = link_lexically_escapes(canon_dir, candidate);
                return Err(if escapes { ProjectNoticeKind::LinkOutside } else { ProjectNoticeKind::Unreadable });
            }
        };
        if !canon_target.starts_with(canon_dir) || canon_target == canon_dir {
            return Err(ProjectNoticeKind::LinkOutside);
        }
        let target_meta = fs::symlink_metadata(&canon_target).map_err(|_| ProjectNoticeKind::Unreadable)?;
        if !target_meta.file_type().is_file() {
            return Err(ProjectNoticeKind::Unreadable);
        }
        if target_meta.len() > MAX_PROJECT_FILE_BYTES as u64 {
            return Err(ProjectNoticeKind::TooLarge);
        }
        canon_target
    } else if meta.file_type().is_file() {
        if meta.len() > MAX_PROJECT_FILE_BYTES as u64 {
            return Err(ProjectNoticeKind::TooLarge);
        }
        candidate.to_path_buf()
    } else {
        return Err(ProjectNoticeKind::Unreadable);
    };

    let file = File::open(&read_path).map_err(|_| ProjectNoticeKind::Unreadable)?;
    let opened_meta = file.metadata().map_err(|_| ProjectNoticeKind::Unreadable)?;
    if !opened_meta.file_type().is_file() {
        return Err(ProjectNoticeKind::Unreadable);
    }
    if opened_meta.len() > MAX_PROJECT_FILE_BYTES as u64 {
        return Err(ProjectNoticeKind::TooLarge);
    }
    let mut bytes = Vec::with_capacity(opened_meta.len() as usize);
    let mut bounded = file.take(MAX_PROJECT_FILE_BYTES as u64 + 1);
    bounded.read_to_end(&mut bytes).map_err(|_| ProjectNoticeKind::Unreadable)?;
    if bytes.len() > MAX_PROJECT_FILE_BYTES {
        return Err(ProjectNoticeKind::TooLarge);
    }
    let sha256 = super::sha256_hex(&bytes);
    let source = String::from_utf8(bytes.clone()).map_err(|_| ProjectNoticeKind::Unreadable)?;
    Ok((bytes, source, sha256))
}

fn link_lexically_escapes(canon_dir: &Path, candidate: &Path) -> bool {
    let Ok(target) = fs::read_link(candidate) else {
        return false;
    };
    let joined = if target.is_absolute() { target } else { canon_dir.join(target) };
    let mut normalized = PathBuf::new();
    for comp in joined.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            c => normalized.push(c),
        }
    }
    !normalized.starts_with(canon_dir)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn symlink_outside_and_too_large_and_edited_are_skipped_and_warned() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = fs::canonicalize(tmp.path()).expect("canon");
        let sub = root.join("sub");
        let outside = root.join("outside.toml");
        fs::create_dir_all(&sub).expect("sub");
        let parent_body = "[[command]]\nname = \"parenttool\"\n";
        fs::write(root.join(REPO_FILENAME), parent_body).expect("parent");
        fs::write(&outside, "[[command]]\nname = \"evil\"\n").expect("outside");
        symlink(&outside, sub.join(REPO_FILENAME)).expect("link out");

        let pins = vec![
            TrustedEntry { path: root.to_string_lossy().into_owned(), sha256: super::super::sha256_hex(parent_body.as_bytes()) },
            TrustedEntry { path: sub.to_string_lossy().into_owned(), sha256: super::super::sha256_hex(b"[[command]]\nname = \"evil\"\n") },
        ];

        let scan = scan_from(&sub, &pins);
        let (active_path, entries) = scan.active.expect("parent loads");
        assert_eq!(active_path, root.join(REPO_FILENAME));
        assert_eq!(entries.specs[0].name, "parenttool");
        assert_eq!(scan.warnings.len(), 1);
        assert_eq!(scan.warnings[0].kind, ProjectNoticeKind::LinkOutside);
        assert!(read_for_trust(&sub).is_err());
    }

    #[test]
    fn symlink_inside_same_folder_is_accepted_when_pinned() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = fs::canonicalize(tmp.path()).expect("canon");
        let body = "[[command]]\nname = \"innertool\"\n";
        fs::write(root.join("inner.toml"), body).expect("inner");
        symlink("inner.toml", root.join(REPO_FILENAME)).expect("link inside");
        let plan = read_for_trust(&root).expect("trust inside");
        let pins = vec![TrustedEntry { path: plan.canon_dir, sha256: plan.sha256 }];
        let scan = scan_from(&root, &pins);
        assert!(scan.active.is_some());
        assert!(scan.warnings.is_empty());
    }
}

#[cfg(test)]
mod pin_properties {
    use std::os::unix::fs::symlink;

    use proptest::prelude::*;

    use super::*;

    fn rules(name: &str) -> String {
        format!("[[command]]\nname = \"{name}\"\n")
    }

    fn pin(dir: &Path, body: &str) -> TrustedEntry {
        TrustedEntry { path: dir.to_string_lossy().into_owned(), sha256: super::super::sha256_hex(body.as_bytes()) }
    }

    fn folder(at: &Path, body: &str) {
        fs::create_dir_all(at).expect("folder");
        fs::write(at.join(REPO_FILENAME), body).expect("project file");
    }

    fn loaded(start: &Path, pins: &[TrustedEntry]) -> Vec<String> {
        scan_from(start, pins)
            .active
            .map_or_else(Vec::new, |(_, entries)| entries.specs.into_iter().map(|s| s.name).collect())
    }

    fn tree() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = fs::canonicalize(tmp.path()).expect("canon");
        (tmp, root)
    }

    #[derive(Clone, Copy, Debug)]
    enum Shape {
        Pinned,
        Other,
        LinkInPinned,
        LinkOutPinned,
        LinkOutOther,
        Folder,
        Missing,
    }

    fn shapes() -> impl Strategy<Value = Shape> {
        prop::sample::select(vec![
            Shape::Pinned,
            Shape::Other,
            Shape::LinkInPinned,
            Shape::LinkOutPinned,
            Shape::LinkOutOther,
            Shape::Folder,
            Shape::Missing,
        ])
    }

    fn put(shape: Shape, root: &Path, proj: &Path) {
        let file = proj.join(REPO_FILENAME);
        let _ = fs::remove_dir(&file);
        let _ = fs::remove_file(&file);
        let target = |at: PathBuf, body: String| {
            fs::write(&at, body).expect("target");
            symlink(&at, proj.join(REPO_FILENAME)).expect("link");
        };
        match shape {
            Shape::Pinned => fs::write(file, rules("pinnedtool")).expect("write"),
            Shape::Other => fs::write(file, rules("planted")).expect("write"),
            Shape::LinkInPinned => target(proj.join("inner.toml"), rules("pinnedtool")),
            Shape::LinkOutPinned => target(root.join("outer.toml"), rules("pinnedtool")),
            Shape::LinkOutOther => target(root.join("evil.toml"), rules("planted")),
            Shape::Folder => fs::create_dir(file).expect("dir"),
            Shape::Missing => {}
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(128))]

        #[test]
        fn any_changed_byte_stops_the_file_loading(at in 0usize..64, byte in any::<u8>(), how in 0usize..3) {
            let (_tmp, root) = tree();
            let body = rules("pinnedtool");
            folder(&root, &body);
            let pins = [pin(&root, &body)];
            prop_assert_eq!(loaded(&root, &pins), vec!["pinnedtool".to_string()]);
            let mut bytes = body.clone().into_bytes();
            let at = at % bytes.len();
            match how {
                0 => bytes[at] = byte,
                1 => bytes.insert(at, byte),
                _ => { bytes.remove(at); }
            }
            prop_assume!(bytes != body.as_bytes());
            fs::write(root.join(REPO_FILENAME), &bytes).expect("edit");
            prop_assert!(loaded(&root, &pins).is_empty());
        }

        #[test]
        fn a_link_out_of_the_folder_never_loads(depth in 1usize..4, relative in any::<bool>()) {
            let (_tmp, root) = tree();
            let proj = (0..depth).fold(root.clone(), |dir, i| dir.join(format!("d{i}")));
            fs::create_dir_all(&proj).expect("proj");
            let body = rules("pinnedtool");
            fs::write(root.join("outer.toml"), &body).expect("outer");
            let target = if relative { PathBuf::from("../".repeat(depth) + "outer.toml") } else { root.join("outer.toml") };
            symlink(target, proj.join(REPO_FILENAME)).expect("link");
            prop_assert!(loaded(&proj, &[pin(&proj, &body)]).is_empty());
        }

        #[test]
        fn a_file_swapped_after_the_check_is_judged_by_the_bytes_read(before in shapes(), after in shapes()) {
            let (_tmp, root) = tree();
            let proj = root.join("proj");
            fs::create_dir_all(&proj).expect("proj");
            put(before, &root, &proj);
            let file = proj.join(REPO_FILENAME);
            if let Ok(checked) = fs::symlink_metadata(&file) {
                put(after, &root, &proj);
                if let Ok((bytes, source, sha256)) = read_from_meta(&checked, &proj, &file) {
                    prop_assert_eq!(source.as_bytes(), bytes.as_slice());
                    prop_assert_eq!(&sha256, &super::super::sha256_hex(source.as_bytes()));
                    let held = matches!(classify_pin(&proj, &sha256, &[pin(&proj, &rules("pinnedtool"))]), PinMatch::Pinned);
                    prop_assert_eq!(held, source == rules("pinnedtool"));
                }
            }
        }

        #[test]
        fn a_nested_project_contributes_nothing_without_its_own_pin(
            child in "[a-z]{1,8}", depth in 1usize..4, parent_pinned in any::<bool>(),
        ) {
            let (_tmp, root) = tree();
            let parent_body = rules("parenttool");
            folder(&root, &parent_body);
            let nested = (0..depth).fold(root.clone(), |dir, i| dir.join(format!("d{i}")));
            folder(&nested, &rules(&format!("child{child}")));
            let pins: Vec<TrustedEntry> = parent_pinned.then(|| pin(&root, &parent_body)).into_iter().collect();
            let expected: Vec<String> = parent_pinned.then(|| "parenttool".to_string()).into_iter().collect();
            prop_assert_eq!(loaded(&nested, &pins), expected);
        }

        #[test]
        fn a_renamed_folder_asks_even_with_a_link_left_at_the_old_name(
            name in "[a-z]{1,8}", above in any::<bool>(), leave_link in any::<bool>(),
        ) {
            let (_tmp, root) = tree();
            let proj = root.join("work/acme");
            let body = rules("pinnedtool");
            folder(&proj, &body);
            let pins = [pin(&proj, &body)];
            prop_assert_eq!(loaded(&proj, &pins), vec!["pinnedtool".to_string()]);
            let (from, rest) = if above { (root.join("work"), Some("acme")) } else { (proj.clone(), None) };
            let to = from.with_file_name(format!("moved-{name}"));
            fs::rename(&from, &to).expect("rename");
            if leave_link {
                symlink(&to, &from).expect("link left behind");
            }
            let now = rest.map_or_else(|| to.clone(), |r| to.join(r));
            prop_assert!(loaded(&now, &pins).is_empty());
        }
    }
}
