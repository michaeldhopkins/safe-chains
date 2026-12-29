//! `--suggest` reads only a regular project file inside its folder and quotes none of it, and a
//! printed command names its folder as one shell word.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;

const SECRET: &str = "CANARY_PRIVATE_LINE_5521";

/// A temporary folder and its real path.
fn scratch() -> (tempfile::TempDir, std::path::PathBuf) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = fs::canonicalize(tmp.path()).expect("canonical tempdir");
    (tmp, root)
}

fn run(home: &Path, cwd: &Path, args: &[&str]) -> (String, String, i32) {
    let out = Command::new(env!("CARGO_BIN_EXE_safe-chains"))
        .args(args)
        .current_dir(cwd)
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .expect("run");
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code().unwrap_or(-1))
}

fn suggest_refuses(home: &Path, project: &Path, why: &str) {
    let (stdout, stderr, code) = run(home, project, &["--suggest", "acmedeploy deploy --env prod"]);
    assert_ne!(code, 0, "{why}: {stdout}");
    assert!(!stdout.contains(SECRET) && !stderr.contains(SECRET), "{why} printed the file: {stdout}{stderr}");
    assert!(!stdout.contains("sha256"), "{why} offered a pin: {stdout}");
}

#[test]
fn suggest_refuses_a_link_out_of_the_folder_and_a_file_that_is_not_regular() {
    let (_tmp, root) = scratch();
    let home = root.join("home");
    let project = home.join("app");
    fs::create_dir_all(project.join(".git")).expect("project");
    let outside = home.join("outside");
    fs::write(&outside, format!("token = {SECRET}\n")).expect("outside");
    let file = project.join(".safe-chains.toml");

    symlink(&outside, &file).expect("link out");
    suggest_refuses(&home, &project, "a link out of the folder");
    fs::remove_file(&file).expect("unlink");

    symlink(home.join("absent"), &file).expect("dangling link");
    suggest_refuses(&home, &project, "a dangling link out of the folder");
    fs::remove_file(&file).expect("unlink");

    fs::create_dir(&file).expect("folder");
    suggest_refuses(&home, &project, "a folder");
    fs::remove_dir(&file).expect("rmdir");

    fs::write(&file, format!("token = {SECRET}\n[[[\n")).expect("broken");
    suggest_refuses(&home, &project, "a file that is not TOML");

    let good = "[[command]]\nname = \"other\"\nbare = true\n";
    fs::write(&file, good).expect("good");
    let hash = safe_chains::suggest::config_hash(good.as_bytes());
    fs::create_dir_all(home.join(".config")).expect("config folder");
    let pin = safe_chains::suggest::pin_block(project.to_str().expect("utf-8"), &hash);
    fs::write(home.join(".config/safe-chains.toml"), pin).expect("pin");
    let (stdout, stderr, code) = run(&home, &project, &["--suggest", "acmedeploy deploy --env prod"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("sha256"), "{stdout}");
}

#[test]
fn the_printed_trust_command_names_the_folder_as_one_word() {
    for folder in ["a b", "it's", "a;b", "a$(id)b"] {
        let (_tmp, root) = scratch();
        let home = root.join("home");
        let project = home.join(folder);
        fs::create_dir_all(&project).expect("project");
        fs::write(project.join(".safe-chains.toml"), "[[command]]\nname = \"other\"\nbare = true\n").expect("file");
        let (stdout, stderr, _) = run(&home, &project, &["config", "list"]);
        let after = stdout.split("Run `").nth(1).unwrap_or_else(|| panic!("no command: {stdout}{stderr}"));
        let printed = after.split("` to get").next().expect("command");
        let words = shell_words::split(printed).unwrap_or_else(|e| panic!("{printed}: {e}"));
        assert_eq!(words.len(), 3, "{printed}");
        assert!(words[2].ends_with(folder), "{printed}");
        // Unquoted, the shell would act on these.
        assert!(!printed.ends_with(folder), "{printed}");
    }
}
