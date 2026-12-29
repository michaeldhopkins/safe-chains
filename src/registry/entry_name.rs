use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};

use super::program_word::{self, ProgramWord};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EntrySource {
    #[default]
    Person,
    Project,
}

#[derive(Clone, Copy, Debug)]
pub struct ProjectScope<'a> {
    pub root: &'a Path,
    pub cwd: &'a Path,
}

impl<'a> ProjectScope<'a> {
    pub fn at(root: &'a Path) -> Self {
        Self { root, cwd: root }
    }

    pub fn in_dir(root: &'a Path, cwd: &'a Path) -> Self {
        Self { root, cwd }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntryName {
    stored: String,
    is_file: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryNameError {
    SafeChains(String),
    RunsAnAgent(String),
    ElevatesPrivileges(String),
    RunsCode(String),
    BuiltIn(String),
    OddName(String),
    PathOutsideProject(String),
    LinkOutsideProject(String),
    SubAfterFlags { name: String, sub: String },
}

impl EntryNameError {
    pub fn sentence(&self) -> String {
        let show = crate::sanitize_display;
        match self {
            Self::SafeChains(name) => format!("`{}` runs safe-chains itself, so an entry cannot approve it.", show(name)),
            Self::RunsAnAgent(name) => format!(
                "`{}` runs an AI coding agent, which can change its own approval settings, so an entry cannot approve it.",
                show(name)
            ),
            Self::ElevatesPrivileges(name) => {
                format!("`{}` runs commands with elevated privileges, so an entry cannot approve it.", show(name))
            }
            Self::RunsCode(name) => {
                format!("`{}` runs shell, script, or other commands handed to it, so an entry cannot approve it.", show(name))
            }
            Self::BuiltIn(name) => format!("`{}` is a built-in command, so an entry cannot replace its built-in rules.", show(name)),
            Self::OddName(name) => format!("`{}` is not a valid command name for an entry.", show(name)),
            Self::PathOutsideProject(name) => {
                format!("`{}` names a program by a path outside this project, so an entry cannot approve it.", show(name))
            }
            Self::LinkOutsideProject(name) => {
                format!("`{}` is a link to somewhere outside this project, so an entry cannot approve it.", show(name))
            }
            Self::SubAfterFlags { name, sub } => format!(
                "A flag comes before `{}` in `{}`, so an entry would approve `{}` with any words in its place.",
                show(sub),
                show(name),
                show(name)
            ),
        }
    }

    pub fn list_label(&self) -> &'static str {
        match self {
            Self::BuiltIn(_) => "built-in command",
            Self::SafeChains(_) | Self::RunsAnAgent(_) | Self::ElevatesPrivileges(_) | Self::RunsCode(_) => "protected command",
            Self::OddName(_) => "invalid command name",
            Self::PathOutsideProject(_) => "path outside project",
            Self::LinkOutsideProject(_) => "link outside project",
            Self::SubAfterFlags { .. } => "subcommand after flags",
        }
    }
}

impl fmt::Display for EntryNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.sentence())
    }
}

impl EntryName {
    pub fn new(written: &str, source: EntrySource, project: Option<ProjectScope<'_>>, args: &[&str]) -> Result<Self, EntryNameError> {
        if written.is_empty() {
            return Err(EntryNameError::OddName(String::new()));
        }
        let is_file = written.contains('/');
        let word = ProgramWord::of(written);
        check_hard_refused(written, &word)?;

        if source == EntrySource::Person {
            if is_file
                && !written.contains('\0')
                && !written.contains('$')
                && !written.starts_with('~')
                && let Ok(canon) = fs::canonicalize(written)
                && let Some(canon_str) = canon.to_str()
            {
                check_hard_refused(written, &ProgramWord::of(canon_str))?;
            }
            return Ok(Self { stored: written.to_string(), is_file });
        }

        check_project_program(written, &word)?;
        let stored = if is_file {
            let canon = place_in_project(written, project)?;
            let target_word = ProgramWord::of(&canon);
            check_hard_refused(written, &target_word)?;
            check_project_program(written, &target_word)?;
            canon
        } else {
            let plain = written.starts_with(|c: char| c.is_ascii_alphanumeric())
                && written.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'));
            if !plain {
                return Err(EntryNameError::OddName(written.to_string()));
            }
            written.to_string()
        };

        if args.first().is_some_and(|w| w.starts_with('-'))
            && let Some(sub) = args.iter().find(|w| crate::suggest::is_sub_word(w))
        {
            return Err(EntryNameError::SubAfterFlags { name: written.to_string(), sub: (*sub).to_string() });
        }
        Ok(Self { stored, is_file })
    }

    pub fn as_str(&self) -> &str {
        &self.stored
    }

    pub fn is_file(&self) -> bool {
        self.is_file
    }
}

impl fmt::Display for EntryName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.stored)
    }
}

fn check_hard_refused(written: &str, program: &ProgramWord) -> Result<(), EntryNameError> {
    match program.as_str() {
        "safe-chains" => Err(EntryNameError::SafeChains(written.to_string())),
        name if crate::userconfig::agent_commands().contains(&name) => Err(EntryNameError::RunsAnAgent(written.to_string())),
        name if crate::userconfig::elevation_commands().contains(&name) => Err(EntryNameError::ElevatesPrivileges(written.to_string())),
        _ => Ok(()),
    }
}

fn check_project_program(written: &str, program: &ProgramWord) -> Result<(), EntryNameError> {
    let name = program.as_str();
    if program_word::is_runner_exact(name) {
        Err(EntryNameError::RunsCode(written.to_string()))
    } else if program_word::is_builtin_exact(name) {
        Err(EntryNameError::BuiltIn(written.to_string()))
    } else {
        Ok(())
    }
}

fn place_in_project(written: &str, project: Option<ProjectScope<'_>>) -> Result<String, EntryNameError> {
    let outside = |link: bool| {
        if link { EntryNameError::LinkOutsideProject(written.to_string()) } else { EntryNameError::PathOutsideProject(written.to_string()) }
    };
    if written.contains('\0') || written.contains('$') || written.starts_with('~') {
        return Err(outside(false));
    }
    let scope = project.ok_or_else(|| outside(false))?;
    let real_root = fs::canonicalize(scope.root).ok().filter(|p| p.is_dir()).ok_or_else(|| outside(false))?;
    let raw = if written.starts_with('/') { PathBuf::from(written) } else { scope.cwd.join(written) };
    let (mut cur, mut followed_inside) = (PathBuf::new(), false);
    for component in raw.components() {
        match component {
            Component::Prefix(_) => return Err(outside(followed_inside)),
            Component::RootDir => cur = PathBuf::from("/"),
            Component::CurDir => {}
            Component::ParentDir => {
                cur.pop();
            }
            Component::Normal(segment) => {
                cur.push(segment);
                if !fs::symlink_metadata(&cur).is_ok_and(|meta| meta.file_type().is_symlink()) {
                    continue;
                }
                if above_the_project(&cur, &real_root) {
                    if let Ok(target) = fs::canonicalize(&cur) {
                        cur = target;
                    }
                    continue;
                }
                followed_inside |= cur.starts_with(&real_root);
                cur = fs::canonicalize(&cur).map_err(|_| outside(followed_inside))?;
            }
        }
    }
    let canon = fs::canonicalize(&raw).map_err(|_| outside(followed_inside))?;
    let is_regular = fs::symlink_metadata(&canon).is_ok_and(|meta| meta.file_type().is_file());
    if !is_regular || !canon.starts_with(&real_root) || canon == real_root {
        return Err(outside(followed_inside));
    }
    canon.to_str().map(str::to_string).ok_or_else(|| EntryNameError::OddName(written.to_string()))
}

fn above_the_project(link: &Path, real_root: &Path) -> bool {
    let Some(parent) = link.parent().and_then(|p| fs::canonicalize(p).ok()) else {
        return false;
    };
    let Ok(target) = fs::canonicalize(link) else {
        return false;
    };
    target.is_dir() && parent.as_path() != real_root && real_root.starts_with(&parent) && real_root.starts_with(&target)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use proptest::prelude::*;

    use super::*;

    #[test]
    fn every_config_surface_holds_entry_name_at_compile_time() {
        fn assert_generated_entry(entry: &crate::suggest::GeneratedEntry) -> &EntryName {
            &entry.name
        }
        fn assert_fix(fix: &crate::explain_fix::Fix) -> Option<&[EntryName]> {
            match fix {
                crate::explain_fix::Fix::AddEntry { names, .. } => Some(names),
                _ => None,
            }
        }
        fn assert_custom_entry(entry: &crate::registry::user_schema::CustomEntry) -> (&EntryName, &[EntryName]) {
            (&entry.name, &entry.aliases)
        }
        fn assert_table_key(table: &crate::registry::entries::Table, key: &EntryName) -> bool {
            table.contains_key(key)
        }
        let _ = (assert_generated_entry, assert_fix, assert_custom_entry, assert_table_key);
    }

    #[test]
    fn every_error_variant_renders_a_single_clean_sentence() {
        let errors = [
            EntryNameError::SafeChains("safe-chains".into()),
            EntryNameError::RunsAnAgent("claude".into()),
            EntryNameError::ElevatesPrivileges("sudo".into()),
            EntryNameError::RunsCode("bash".into()),
            EntryNameError::BuiltIn("git".into()),
            EntryNameError::OddName("*".into()),
            EntryNameError::PathOutsideProject("/tmp/x".into()),
            EntryNameError::LinkOutsideProject("bin/leave".into()),
            EntryNameError::SubAfterFlags { name: "zztool".into(), sub: "run".into() },
        ];
        for err in errors {
            let text = err.sentence();
            assert!(text.ends_with('.'), "{text}");
            assert!(!text.contains('\n') && !text.contains('—') && !text.contains(';'), "{text}");
            for word in crate::refusal::AVOID {
                assert!(!text.to_lowercase().contains(word), "`{word}` in {text}");
            }
        }
    }

    proptest! {
        #[test]
        fn restricted_and_builtin_spellings_are_always_refused_for_projects(
            agent in prop::sample::select(crate::userconfig::agent_commands()),
            elevation in prop::sample::select(crate::userconfig::elevation_commands()),
            runner in prop::sample::select(crate::userconfig::shell_and_interpreter_commands()),
            folder in prop::sample::select(&["", "/tmp/x/", "./target/debug/"][..]),
            exe in prop::sample::select(&["", ".exe", ".EXE"][..]),
        ) {
            let [rules, other, elev, code, builtin, custom] =
                ["safe-chains", agent, elevation, runner, "cat", "zzcustom"].map(|name| format!("{folder}{name}{exe}"));
            prop_assert!(EntryName::new(&rules, EntrySource::Person, None, &[]).is_err());
            prop_assert!(EntryName::new(&other, EntrySource::Person, None, &[]).is_err());
            prop_assert!(EntryName::new(&elev, EntrySource::Person, None, &[]).is_err());
            prop_assert!(EntryName::new(&builtin, EntrySource::Person, None, &[]).is_ok());
            prop_assert!(EntryName::new(&custom, EntrySource::Person, None, &[]).is_ok());

            prop_assert!(EntryName::new(&rules, EntrySource::Project, None, &[]).is_err());
            prop_assert!(EntryName::new(&other, EntrySource::Project, None, &[]).is_err());
            prop_assert!(EntryName::new(&elev, EntrySource::Project, None, &[]).is_err());
            prop_assert!(EntryName::new(&code, EntrySource::Project, None, &[]).is_err());
            prop_assert!(EntryName::new(&builtin, EntrySource::Project, None, &[]).is_err());
            if folder.is_empty() {
                prop_assert!(EntryName::new(&custom, EntrySource::Project, None, &[]).is_ok());
            } else {
                prop_assert!(EntryName::new(&custom, EntrySource::Project, None, &[]).is_err());
            }
        }

        #[test]
        fn project_paths_admit_only_regular_files_strictly_inside_real_root(
            stem in "zz[a-z]{3,8}",
            use_rel in any::<bool>(),
        ) {
            let tmp = tempfile::tempdir().expect("tempdir");
            let base = fs::canonicalize(tmp.path()).expect("canon");
            let proj = base.join("proj");
            let outside = base.join("outside");
            fs::create_dir_all(proj.join("bin")).expect("bin");
            fs::create_dir_all(&outside).expect("outside");
            let inside_file = proj.join("bin").join(&stem);
            let outside_file = outside.join(&stem);
            fs::write(&inside_file, "#!/bin/sh\n").expect("inside");
            fs::write(&outside_file, "#!/bin/sh\n").expect("outside");
            let link_out = proj.join("bin/linkout");
            symlink(&outside_file, &link_out).expect("link out");
            let link_in = proj.join("bin/linkin");
            symlink(&inside_file, &link_in).expect("link in");

            let scope = Some(ProjectScope::at(&proj));
            let spelled = if use_rel { format!("bin/{stem}") } else { inside_file.to_string_lossy().into_owned() };
            let got = EntryName::new(&spelled, EntrySource::Project, scope, &[]).expect("inside file");
            prop_assert!(got.is_file());
            prop_assert_eq!(got.as_str(), inside_file.to_str().expect("utf8"));

            let via_in_link = EntryName::new("bin/linkin", EntrySource::Project, scope, &[]).expect("in-project link");
            prop_assert_eq!(via_in_link, got);

            prop_assert!(matches!(
                EntryName::new("bin/linkout", EntrySource::Project, scope, &[]),
                Err(EntryNameError::LinkOutsideProject(_))
            ));
            prop_assert!(matches!(
                EntryName::new(&outside_file.to_string_lossy(), EntrySource::Project, scope, &[]),
                Err(EntryNameError::PathOutsideProject(_))
            ));
            let tilde = format!("~/bin/{stem}");
            prop_assert!(matches!(
                EntryName::new(&tilde, EntrySource::Project, scope, &[]),
                Err(EntryNameError::PathOutsideProject(_))
            ));
            prop_assert!(EntryName::new("bin", EntrySource::Project, scope, &[]).is_ok());
            prop_assert!(matches!(
                EntryName::new("./bin", EntrySource::Project, scope, &[]),
                Err(EntryNameError::PathOutsideProject(_))
            ));
        }
    }
}
