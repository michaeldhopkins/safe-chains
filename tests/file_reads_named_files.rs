//! `file -f` prints every name it reads from a list and `file -m` quotes the lines of a magic file
//! it cannot parse, so both values are reads.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::is_safe_command;

#[test]
fn the_list_and_magic_files_are_judged_as_reads() {
    for flag in ["-f ", "-f", "--files-from ", "--files-from=", "-m ", "-m", "--magic-file ", "--magic-file=", "-bf ", "-m ./local:"] {
        let line = format!("file {flag}/etc/shadow x");
        assert!(!is_safe_command(&line), "`{line}` was approved");
    }
    assert!(!is_safe_command("file -m /etc/shadow:./local x"));
}

#[test]
fn files_in_the_project_stay_approved() {
    for line in
        ["file -f ./names", "file -f -", "file -m ./local x", "file --magic-file=./a:./b x", "file -F : -P elf_phnum=2 -e compress x"]
    {
        assert!(is_safe_command(line), "`{line}` was refused");
    }
}
