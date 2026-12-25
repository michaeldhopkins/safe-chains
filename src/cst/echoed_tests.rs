use proptest::prelude::*;

fn in_project<T>(run: impl FnOnce(&str) -> T) -> T {
    let dir = tempfile::tempdir().expect("scratch project");
    let root = dir.path().canonicalize().expect("canonical root").to_str().expect("utf-8 root").to_string();
    std::fs::create_dir_all(format!("{root}/.git/hooks")).expect("metadata");
    std::fs::create_dir_all(format!("{root}/sub/.git")).expect("nested metadata");
    std::fs::create_dir_all(format!("{root}/src")).expect("source");
    let _ctx = crate::pathctx::enter(crate::pathctx::PathCtx::new(Some(root.clone()), crate::pathctx::Root::Known(root.clone()), None));
    run(&root)
}

#[test]
fn a_printed_path_is_judged_where_it_may_be_written() {
    in_project(|root| {
        std::os::unix::fs::symlink("/etc", format!("{root}/-etc")).expect("link");
        for line in [
            "echo /etc/hosts | xargs rm",
            "echo .git | xargs chmod 755",
            "echo .git/hooks/x | xargs touch",
            "echo . | xargs chmod -R 755",
            "echo src . | xargs chmod -R 755",
            "echo sub | xargs rm -r",
            "echo src sub | xargs chmod -R 755",
            "echo 'src /etc/hosts' | xargs touch",
            "echo \"'/etc/hosts'\" | xargs touch",
            "printf '%s%s' /et c/hosts | xargs touch",
            "printf '%s\\n' src /etc/hosts | xargs touch",
            "echo src/.gitx/hooks | xargs -d x touch",
            "ls -d src /etc/hosts | xargs touch",
            "echo -x/../.git | xargs rm -rf --",
            "printf -- -x/../.git | xargs rm -rf --",
            "ls -d -- -etc/hosts | xargs rm -f --",
            "ls -d | xargs chmod -R 755",
            "find / -name $(echo a -delete)",
            "find . -name $(echo \"a -delete\")",
            "find / -name $(printf '%s\\n' a -delete)",
            "git commit -m $(echo a --amend)",
            "for x in \"$(echo \"a -delete\")\"; do find / -name $x; done",
        ] {
            assert!(!crate::is_safe_command(line), "{line} was approved");
        }
        for line in [
            "echo src | xargs chmod 755", "echo -n src | xargs chmod 755 --", "echo src/a src/b | xargs touch",
            "echo /etc/hosts | xargs cat",
        ] {
            assert!(crate::is_safe_command(line), "{line} was refused");
        }
    });
}

#[test]
fn long_echo_classification_scales_linearly_in_steps() {
    in_project(|_| {
        let repeated = format!("echo \"{}\"", "word (x) ".repeat(1_000));
        let _ = crate::pathctx::take_place_steps();
        let _ = crate::engine::resolve::regions::take_region_scans();
        assert!(crate::is_safe_command(&repeated));
        let lone_places = crate::pathctx::take_place_steps();
        let lone_scans = crate::engine::resolve::regions::take_region_scans();
        assert!(lone_places <= 16, "lone 9 KB echo spent {lone_places} place steps");
        assert!(lone_scans <= 200, "lone 9 KB echo spent {lone_scans} region scans");

        let piped_repeated = format!("{repeated} | cat");
        let _ = crate::pathctx::take_place_steps();
        let _ = crate::engine::resolve::regions::take_region_scans();
        assert!(crate::is_safe_command(&piped_repeated));
        let piped_places = crate::pathctx::take_place_steps();
        let piped_scans = crate::engine::resolve::regions::take_region_scans();
        assert!(piped_places <= 200, "piped repeated echo spent {piped_places} place steps");
        assert!(piped_scans <= 200, "piped repeated echo spent {piped_scans} region scans");

        let unique_cmd = |n: usize| {
            let body: String = (0..n).map(|i| format!("w{i} ")).collect();
            format!("echo \"{body}\" | cat")
        };
        let measure = |n: usize| {
            let cmd = unique_cmd(n);
            let _ = crate::pathctx::take_place_steps();
            let _ = crate::engine::resolve::regions::take_region_scans();
            assert!(crate::is_safe_command(&cmd));
            (crate::pathctx::take_place_steps(), crate::engine::resolve::regions::take_region_scans())
        };
        let (p100, s100) = measure(100);
        let (p200, s200) = measure(200);
        assert!(s100 <= 200 && s200 <= 200, "region scans grew with word count: {s100} -> {s200}");
        assert!(p200 <= 2 * p100 + 64, "place steps grew faster than linear: 100 -> {p100}, 200 -> {p200}");
    });
}

const PIECES: [&str; 9] = ["src", "src/a", ".", "sub", ".git", ".git/hooks/x", "/etc/hosts", "~/.zshrc", "/tmp/x"];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn printed_items_are_written_only_where_each_may_be(picks in prop::collection::vec(0..PIECES.len(), 1..4), write in prop::sample::select(vec!["touch", "chmod -R 755", "rm -r"])) {
        in_project(|_| {
            let words: Vec<&str> = picks.iter().map(|i| PIECES[*i]).collect();
            let line = format!("echo {} | xargs {write}", words.join(" "));
            if crate::is_safe_command(&line) {
                for piece in &words {
                    let alone = format!("{write} {piece}");
                    assert!(crate::is_safe_command(&alone), "{line} was approved, {alone} is not");
                }
            }
        });
    }
}
