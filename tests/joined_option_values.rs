use safe_chains::is_safe_command;

#[path = "support/isolate_home.rs"]
mod isolate_home;

fn assert_asks(commands: &[&str]) {
    let approved: Vec<&&str> = commands.iter().filter(|c| is_safe_command(c)).collect();
    assert!(approved.is_empty(), "approved: {approved:#?}");
}

fn assert_approved(commands: &[&str]) {
    let asked: Vec<&&str> = commands.iter().filter(|c| !is_safe_command(c)).collect();
    assert!(asked.is_empty(), "asked: {asked:#?}");
}

#[test]
fn tree_reads_on_through_a_word_after_a_valued_letter() {
    assert_asks(&[
        "tree -Po zz x .", "tree -Lo 1 x .", "tree -Io zz x .", "tree -Ho . x .", "tree -To zz x .", "tree -aPo zz x .", "tree -L2o x .",
        "tree -L 2 -Po zz x .",
    ]);
    assert_approved(&[
        "tree -L 2", "tree -aL 2", "tree -L2", "tree -aL2", "tree -a -L 2 -I node_modules", "tree -aI node_modules", "tree -P '*.rs' .",
    ]);
}

#[test]
fn xxd_reads_one_option_from_a_word() {
    assert_asks(&["xxd -ps a b", "xxd -pc a b", "xxd -uc a b", "xxd -ac a b", "xxd a b", "xxd -r -p in.hex out.bin", "xxd -ps a ~/.zshrc"]);
    assert_approved(&[
        "xxd f", "xxd -ps f", "xxd -p f", "xxd -c 16 f", "xxd -c16 f", "xxd -cols 8 f", "xxd -len 8 -seek 4 f", "xxd -l8 -s+4 f",
        "xxd -groupsize 2 -offset 4 -name x f", "xxd -r -p in.hex",
    ]);
}

#[test]
fn lsof_reads_on_after_an_optional_number() {
    assert_asks(&["lsof -aDb/tmp/zz", "lsof -r1Db/tmp/zz", "lsof -rDb/tmp/zz", "lsof -o1Db/tmp/zz", "lsof -S1Db/tmp/zz"]);
    assert_approved(&[
        "lsof -r", "lsof -r2", "lsof -r 2", "lsof -a -p 1", "lsof -i:8080", "lsof -iTCP -sTCP:LISTEN", "lsof -Fpn", "lsof -nP -i",
        "lsof -o -p 1",
    ]);
}

#[test]
fn less_reads_options_again_after_a_number_or_a_dollar() {
    let mut asks = Vec::new();
    for pager in ["less", "zless", "bzless", "xzless", "zstdless", "zmore", "bzmore", "xzmore"] {
        for word in [
            "-b1ozz", "-x4ozz", "-j5Ozz", "-y1ozz", "-z1ozz", "-h1ozz", "-Nb1ozz", "-b 1ozz", "-b1kzz", "-bozz", "-x '4 ozz'", "-j.5ozz",
            "--window=1ozz", "--tabs 4ozz", "--shift=1ozz", "'-Pfoo$ozz'", "-P 'foo$ozz'", "'-ppat$ozz'", "'--prompt=a$ozz'",
            "--pattern 'a$ozz'",
        ] {
            asks.push(format!("{pager} {word} f"));
        }
    }
    assert_asks(&asks.iter().map(String::as_str).collect::<Vec<_>>());
    assert_asks(&["more -n1ozz f", "more --lines=1ozz f"]);
    assert_approved(&[
        "less -x4 f", "less -x4,8 f", "less -N -x 4 f", "less -j.5 f", "less -z-4 f", "less -z -4 f", "less --tabs=4 f",
        "less -p 'fn main' f", "less -P '%f' f", "less -tmain", "more -n 5 f", "zless -b 64 f.gz",
    ]);
}

#[test]
fn a_glued_only_value_leaves_the_next_word_in_its_place() {
    assert_asks(&[
        "git diff -U /etc/shadow x", "git diff --unified /etc/shadow x", "git diff --abbrev /etc/shadow x",
        "git diff --color /etc/shadow x", "uniq --group a b", "uniq --all-repeated a b",
    ]);
    assert_approved(&[
        "git diff -U5 HEAD", "git diff -U 5", "git diff --unified=5 HEAD", "git status -uno", "git status -u", "git tag -n5",
        "git pull -r", "git log -n 5", "uniq --group=separate a", "uniq --all-repeated a", "ag -C3 needle src", "ag -C 3 needle src",
        "ack -A2 needle",
    ]);
}

#[test]
fn a_double_dash_is_never_read_as_the_value_of_a_flag() {
    assert_asks(&[
        "tree -P -- -o zz .", "tree -L -- -o zz .", "tree -aI -- -o zz .", "sort -T -- -o /etc/zz x", "sort -k -- -o /etc/zz x",
        "sort -rt -- -o /etc/zz x",
    ]);
    assert_approved(&["sort -T . -- x", "grep -r -- -e src", "tree -L 2 -- ."]);
}

#[test]
fn no_flat_command_accepts_a_double_dash_as_a_value() {
    let mut checked = 0;
    let mut approved = Vec::new();
    for path in toml_files(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/commands"))) {
        let parsed: toml::Value = toml::from_str(&std::fs::read_to_string(&path).expect("readable")).expect("valid toml");
        for command in parsed.get("command").and_then(|c| c.as_array()).into_iter().flatten() {
            if ["sub", "wrapper", "handler", "first_arg"].iter().any(|key| command.get(key).is_some()) {
                continue;
            }
            let name = command["name"].as_str().expect("named");
            let listed = |key: &str| -> Vec<&str> {
                command
                    .get(key)
                    .and_then(|v| v.as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str())
                    .collect()
            };
            let standalone = listed("standalone");
            for flag in listed("valued").into_iter().filter(|f| f.starts_with('-') && !standalone.contains(f)) {
                checked += 1;
                let line = format!("{name} {flag} -- -x");
                if is_safe_command(&line) {
                    approved.push(line);
                }
            }
        }
    }
    assert!(checked > 1000, "only {checked} valued flags checked");
    assert!(approved.is_empty(), "approved: {approved:#?}");
}

fn toml_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).expect("readable") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            found.extend(toml_files(&path));
        } else if path.extension().is_some_and(|e| e == "toml") && !path.ends_with("SAMPLE.toml") {
            found.push(path);
        }
    }
    found
}
