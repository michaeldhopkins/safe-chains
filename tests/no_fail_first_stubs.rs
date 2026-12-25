//! A check is shown to fail by switching it off for one run. `black_box` is how such a switch gets
//! past clippy and dead-code warnings, so no shipped source may hold one.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::fs;
use std::path::Path;

fn stubs(dir: &Path, found: &mut Vec<String>) -> usize {
    let mut read = 0;
    for entry in fs::read_dir(dir).expect("list a source folder") {
        let path = entry.expect("read a source entry").path();
        if path.is_dir() {
            read += stubs(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            read += 1;
            let text = fs::read_to_string(&path).expect("read a source file");
            for (number, _) in text.lines().enumerate().filter(|(_, l)| l.contains("black_box")) {
                found.push(format!("{}:{}", path.display(), number + 1));
            }
        }
    }
    read
}

#[test]
fn no_source_file_holds_a_stubbed_check() {
    let mut found = Vec::new();
    let read = stubs(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
    assert!(read > 100, "read only {read} source files");
    assert!(found.is_empty(), "a check left switched off for a test run: {found:#?}");
}
