//! The real shells the tests run lines in. zsh is left out on Linux when it is not installed;
//! anywhere else, and for every other shell, a missing one fails the test that starts it.

use std::path::Path;

pub type Shell = (&'static str, &'static [&'static str]);

const EVERY_SHELL: &[Shell] = &[("/bin/bash", &["--noprofile", "--norc"]), ("/bin/zsh", &["-f"])];

pub fn shells() -> Vec<Shell> {
    present(cfg!(target_os = "linux"), |path| Path::new(path).exists())
}

fn present(linux: bool, exists: impl Fn(&str) -> bool) -> Vec<Shell> {
    EVERY_SHELL
        .iter()
        .copied()
        .filter(|(path, _)| !(linux && *path == "/bin/zsh" && !exists(path)))
        .collect()
}

#[test]
fn only_zsh_is_ever_left_out_and_only_on_linux() {
    let names = |linux, installed: bool| present(linux, |_| installed).iter().map(|(path, _)| *path).collect::<Vec<_>>();
    assert_eq!(names(true, false), ["/bin/bash"]);
    for (linux, installed) in [(true, true), (false, true), (false, false)] {
        assert_eq!(names(linux, installed), ["/bin/bash", "/bin/zsh"]);
    }
}
