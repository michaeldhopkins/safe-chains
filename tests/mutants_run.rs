//! `scripts/mutants-run.sh` decides the mutants job's verdict from `mutants.out/missed.txt` and
//! keeps a run of hung mutants inside a time budget. A stand-in `cargo` plays cargo-mutants.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const MISS: &str = "src/x.rs:1:1: replace f with ()\n";

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/mutants-run.sh")
}

struct Case {
    rc: i32,
    missed: Option<&'static str>,
    leftover_missed: Option<&'static str>,
    sleep: u32,
    ignore_term: bool,
    budget: String,
    passes: bool,
    args: Vec<&'static str>,
    out: &'static str,
    output_env: Option<&'static str>,
}

impl Case {
    fn new(rc: i32, missed: &'static str) -> Self {
        Case {
            rc,
            missed: Some(missed),
            leftover_missed: None,
            sleep: 0,
            ignore_term: false,
            budget: "60".into(),
            passes: false,
            args: Vec::new(),
            out: ".",
            output_env: None,
        }
    }

    fn hanging(mut self, budget: &str) -> Self {
        self.sleep = 30;
        self.budget = budget.into();
        self
    }
}

struct Run {
    code: i32,
    status: Option<String>,
    stdout: String,
    stderr: String,
    results_exist: bool,
}

fn run(case: &Case) -> Run {
    let dir = tempfile::tempdir().expect("tempdir");
    if let Some(leftover) = case.leftover_missed {
        let out_dir = dir.path().join("mutants.out");
        std::fs::create_dir_all(&out_dir).expect("leftover mutants.out");
        std::fs::write(out_dir.join("missed.txt"), leftover).expect("leftover missed.txt");
    }
    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).expect("bin dir");
    let cargo = bin.join("cargo");
    // Like cargo-mutants: `--output` outranks CARGO_MUTANTS_OUTPUT and the default (STUB_OUT stands
    // for a config `output`, `--dir` or `--manifest-path`), and a second `--output` is a usage error.
    std::fs::write(
        &cargo,
        "#!/bin/bash\n\
         out=\"${CARGO_MUTANTS_OUTPUT:-$STUB_OUT}\" given=0 previous=\n\
         for arg in \"$@\"; do\n\
           [ \"$arg\" = -- ] && break\n\
           [ \"$previous\" = --output ] && { out=\"$arg\"; given=$((given + 1)); }\n\
           previous=\"$arg\"\n\
         done\n\
         [ \"$given\" -gt 1 ] && exit 2\n\
         [ -n \"$STUB_WRITE\" ] && { mkdir -p \"$out/mutants.out\"; printf '%s' \"$STUB_MISSED\" > \"$out/mutants.out/missed.txt\"; }\n\
         [ -n \"$STUB_IGNORE_TERM\" ] && trap '' TERM\n\
         [ \"$STUB_SLEEP\" -gt 0 ] && { for ((i = 0; i < STUB_SLEEP; i++)); do sleep 1; done; }\n\
         exit \"$STUB_RC\"\n",
    )
    .expect("write stub");
    std::fs::set_permissions(&cargo, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let mut cmd = Command::new("/bin/bash");
    cmd.arg(script())
        .args(&case.args)
        .current_dir(dir.path())
        .env_remove("MUTANTS_STATUS")
        .env_remove("MUTANTS_BUDGET_PASSES")
        .env_remove("CARGO_MUTANTS_OUTPUT")
        .env("PATH", path)
        .env("SAFE_CHAINS_TEST_OUTSIDE_DIR", dir.path())
        .env("STUB_RC", case.rc.to_string())
        .env("STUB_MISSED", case.missed.unwrap_or(""))
        .env("STUB_SLEEP", case.sleep.to_string())
        .env("STUB_OUT", case.out)
        .env("MUTANTS_BUDGET", &case.budget)
        .env("MUTANTS_GRACE", "2");
    if case.missed.is_some() {
        cmd.env("STUB_WRITE", "1");
    }
    if case.ignore_term {
        cmd.env("STUB_IGNORE_TERM", "1");
    }
    if case.passes {
        cmd.env("MUTANTS_BUDGET_PASSES", "1");
    }
    if let Some(output) = case.output_env {
        cmd.env("CARGO_MUTANTS_OUTPUT", output);
    }
    let out = cmd.output().expect("run script");
    Run {
        code: out.status.code().unwrap_or(-1),
        status: std::fs::read_to_string(dir.path().join("mutants-run-status.txt"))
            .ok()
            .map(|s| s.trim().to_string()),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        results_exist: dir.path().join("mutants.out").exists(),
    }
}

#[test]
fn a_clean_run_passes() {
    let r = run(&Case::new(0, ""));
    assert_eq!((r.code, r.status.as_deref()), (0, Some("complete")));
}

#[test]
fn a_run_with_no_results_directory_passes_when_cargo_mutants_does() {
    let mut case = Case::new(0, "");
    case.missed = None;
    assert_eq!(run(&case).code, 0);
}

#[test]
fn timeouts_without_a_miss_pass() {
    let r = run(&Case::new(3, ""));
    assert_eq!((r.code, r.status.as_deref()), (0, Some("complete")));
}

#[test]
fn timeouts_do_not_hide_a_missed_mutant() {
    assert_eq!(run(&Case::new(3, MISS)).code, 2);
}

#[test]
fn a_missed_mutant_fails_whatever_the_exit_status() {
    assert_eq!(run(&Case::new(2, MISS)).code, 2);
    assert_eq!(run(&Case::new(0, MISS)).code, 2);
}

#[test]
fn exit_two_with_nothing_missed_is_a_fault() {
    assert_eq!(run(&Case::new(2, "")).code, 1);
}

#[test]
fn harness_faults_keep_their_code() {
    for rc in [1, 4, 5, 6, 70] {
        assert_eq!(run(&Case::new(rc, "")).code, rc);
    }
}

fn diagnostic_lines(r: &Run) -> Vec<&str> {
    r.stdout.lines().chain(r.stderr.lines()).filter(|line| !line.trim().is_empty()).collect()
}

#[test]
fn a_bad_diff_over_a_leftover_missed_file_exits_six_and_clears_old_results() {
    let mut case = Case::new(6, "");
    case.missed = None;
    case.leftover_missed = Some(MISS);
    let r = run(&case);
    assert_eq!(r.code, 6, "stdout: {:?} stderr: {:?}", r.stdout, r.stderr);
    assert!(!r.results_exist, "leftover mutants.out was not removed before running");
    assert!(!r.stdout.contains("mutants MISSED"), "read leftover missed.txt: {}", r.stdout);
    let lines = diagnostic_lines(&r);
    assert_eq!(lines.len(), 1, "expected one plain diagnostic line, got: {lines:?}");
    assert!(lines[0].to_ascii_lowercase().contains("diff"), "line should name bad diff: {}", lines[0]);
}

#[test]
fn cargo_mutants_faults_report_one_plain_line_before_missed_txt_is_read() {
    for (rc, word) in [(4, "baseline"), (5, "diff"), (6, "diff")] {
        let mut with_leftover = Case::new(rc, "");
        with_leftover.missed = None;
        with_leftover.leftover_missed = Some(MISS);
        let r = run(&with_leftover);
        assert_eq!(r.code, rc, "leftover missed hid fault {rc}: stdout={:?}", r.stdout);
        let lines = diagnostic_lines(&r);
        assert_eq!(lines.len(), 1, "fault {rc}: expected one plain line, got {lines:?}");
        assert!(lines[0].to_ascii_lowercase().contains(word), "fault {rc}: {:?}", lines[0]);

        let with_new_miss = run(&Case::new(rc, MISS));
        assert_eq!(with_new_miss.code, rc, "fault {rc} must exit before reading missed.txt");
        let lines = diagnostic_lines(&with_new_miss);
        assert_eq!(lines.len(), 1, "fault {rc}: expected one plain line, got {lines:?}");
    }

    let mut clean_after_leftover = Case::new(0, "");
    clean_after_leftover.missed = None;
    clean_after_leftover.leftover_missed = Some(MISS);
    let r = run(&clean_after_leftover);
    assert_eq!(r.code, 0, "leftover missed failed a clean run: stdout={:?}", r.stdout);
    assert!(!r.results_exist);
}

#[test]
fn a_symlink_at_the_output_path_is_refused_without_touching_its_target() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("real-target");
    std::fs::create_dir(&target).expect("target dir");
    std::fs::write(target.join("missed.txt"), MISS).expect("write target missed.txt");
    std::os::unix::fs::symlink(&target, dir.path().join("mutants.out")).expect("symlink");

    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).expect("bin dir");
    let cargo = bin.join("cargo");
    std::fs::write(&cargo, "#!/bin/bash\nexit 0\n").expect("write stub");
    std::fs::set_permissions(&cargo, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());

    let out = Command::new("/bin/bash")
        .arg(script())
        .current_dir(dir.path())
        .env_remove("MUTANTS_STATUS")
        .env_remove("MUTANTS_BUDGET_PASSES")
        .env_remove("CARGO_MUTANTS_OUTPUT")
        .env("PATH", path)
        .env("SAFE_CHAINS_TEST_OUTSIDE_DIR", dir.path())
        .env("MUTANTS_BUDGET", "60")
        .output()
        .expect("run script");

    assert_ne!(out.status.code().unwrap_or(-1), 0);
    assert_ne!(out.status.code().unwrap_or(-1), 2);
    assert!(target.join("missed.txt").exists(), "symlink target must remain untouched");
}

#[test]
fn a_budget_that_is_not_a_number_is_refused() {
    let mut case = Case::new(0, "");
    case.budget = "17m".into();
    assert_eq!(run(&case).code, 70);
}

#[test]
fn running_out_of_budget_is_not_a_pass_unless_the_caller_says_so() {
    let started = std::time::Instant::now();
    let r = run(&Case::new(0, "").hanging("1"));
    assert!(started.elapsed().as_secs() < 25, "the budget did not stop the run");
    assert_eq!((r.code, r.status.as_deref()), (124, Some("budget")));
}

#[test]
fn running_out_of_budget_passes_a_slice_with_nothing_missed() {
    let mut case = Case::new(0, "").hanging("1");
    case.passes = true;
    let r = run(&case);
    assert_eq!((r.code, r.status.as_deref()), (0, Some("budget")));
}

#[test]
fn running_out_of_budget_still_reports_what_was_missed() {
    let mut case = Case::new(0, MISS).hanging("1");
    case.passes = true;
    let r = run(&case);
    assert_eq!((r.code, r.status.as_deref()), (2, Some("budget")));
}

#[test]
fn a_process_that_ignores_term_is_killed() {
    let started = std::time::Instant::now();
    let mut case = Case::new(0, "").hanging("1");
    case.ignore_term = true;
    case.passes = true;
    let r = run(&case);
    assert!(started.elapsed().as_secs() < 25, "TERM was never escalated to KILL");
    assert_eq!((r.code, r.status.as_deref()), (0, Some("budget")));
}

#[test]
fn a_missed_mutant_fails_wherever_cargo_mutants_would_write_by_default() {
    let mut case = Case::new(3, MISS);
    case.out = "elsewhere";
    assert_eq!(run(&case).code, 2, "a config output, --dir or --manifest-path");
    case.output_env = Some("elsewhere");
    assert_eq!(run(&case).code, 2, "CARGO_MUTANTS_OUTPUT");
}

#[test]
fn a_caller_output_directory_is_a_usage_error_not_a_pass() {
    let mut case = Case::new(3, MISS);
    case.args = vec!["--output", "out"];
    assert_eq!(run(&case).code, 1);
}

#[test]
fn the_workflow_arguments_and_anything_after_a_double_dash_are_passed_through() {
    for args in [
        vec!["--no-shuffle", "-vV", "-j2", "--in-diff", "mutants.diff"],
        vec!["--no-shuffle", "-vV", "-j2", "--shard", "1/8"],
        vec!["-j2", "-Fparse_word", "-Dmutants.diff", "--", "--output", "x"],
    ] {
        let mut case = Case::new(0, "");
        case.args = args.clone();
        assert_eq!(run(&case).code, 0, "{args:?}");
    }
}

#[test]
fn creates_and_detaches_outside_ram_disk_when_unset_on_macos() {
    for (cargo_rc, diskutil_fail, expected_rc) in [(0, false, 0), (4, false, 4), (0, true, 70)] {
        let dir = tempfile::tempdir().expect("tempdir");
        let bin = dir.path().join("bin");
        std::fs::create_dir(&bin).expect("bin dir");
        let trace = dir.path().join("trace.log");
        let env_log = dir.path().join("cargo-env.log");

        let write_stub = |name: &str, body: &str| {
            let path = bin.join(name);
            std::fs::write(&path, body).expect("write stub");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        };
        write_stub("uname", "#!/bin/bash\necho Darwin\n");
        write_stub(
            "hdiutil",
            "#!/bin/bash\n\
             echo \"hdiutil $*\" >> \"$STUB_TRACE\"\n\
             [ \"$1\" = attach ] && echo '/dev/disk99  '\n\
             exit 0\n",
        );
        write_stub(
            "diskutil",
            "#!/bin/bash\n\
             echo \"diskutil $*\" >> \"$STUB_TRACE\"\n\
             [ -n \"$STUB_DISKUTIL_FAIL\" ] && exit 1\n\
             exit 0\n",
        );
        write_stub(
            "cargo",
            "#!/bin/bash\n\
             printf 'DIR=%s\\nREQ=%s\\n' \"${SAFE_CHAINS_TEST_OUTSIDE_DIR:-}\" \"${SAFE_CHAINS_REQUIRE_OUTSIDE:-}\" > \"$STUB_ENV_LOG\"\n\
             exit \"$STUB_RC\"\n",
        );

        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
        let mut cmd = Command::new("/bin/bash");
        cmd.arg(script())
            .current_dir(dir.path())
            .env_remove("SAFE_CHAINS_TEST_OUTSIDE_DIR")
            .env_remove("SAFE_CHAINS_REQUIRE_OUTSIDE")
            .env_remove("MUTANTS_STATUS")
            .env_remove("MUTANTS_BUDGET_PASSES")
            .env_remove("CARGO_MUTANTS_OUTPUT")
            .env("PATH", path)
            .env("STUB_TRACE", &trace)
            .env("STUB_ENV_LOG", &env_log)
            .env("STUB_RC", cargo_rc.to_string())
            .env("MUTANTS_BUDGET", "60");
        if diskutil_fail {
            cmd.env("STUB_DISKUTIL_FAIL", "1");
        }
        let out = cmd.output().expect("run script");
        assert_eq!(out.status.code().unwrap_or(-1), expected_rc, "cargo_rc={cargo_rc} diskutil_fail={diskutil_fail}");

        let trace_text = std::fs::read_to_string(&trace).expect("read trace");
        assert!(trace_text.contains("hdiutil attach -nomount ram://262144"), "{trace_text}");
        assert!(trace_text.contains("diskutil erasevolume APFS sc-outside-"), "{trace_text}");
        assert!(trace_text.contains("hdiutil detach -force /dev/disk99"), "{trace_text}");

        if !diskutil_fail {
            let env_text = std::fs::read_to_string(&env_log).expect("read env log");
            assert!(env_text.contains("DIR=/Volumes/sc-outside-"), "{env_text}");
            assert!(env_text.contains("REQ=1"), "{env_text}");
        }
    }
}

#[test]
fn detaches_ram_disk_when_terminated_right_after_hdiutil_attach_prints_device() {
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).expect("bin dir");
    let trace = dir.path().join("trace.log");

    let write_stub = |name: &str, body: &str| {
        let path = bin.join(name);
        std::fs::write(&path, body).expect("write stub");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    };
    write_stub("uname", "#!/bin/bash\necho Darwin\n");
    write_stub(
        "hdiutil",
        "#!/bin/bash\n\
         echo \"hdiutil $*\" >> \"$STUB_TRACE\"\n\
         if [ \"$1\" = attach ]; then\n\
           echo '/dev/disk99  '\n\
           kill -TERM \"$STUB_PARENT\"\n\
           exit 0\n\
         fi\n\
         exit 0\n",
    );
    write_stub("diskutil", "#!/bin/bash\necho \"diskutil $*\" >> \"$STUB_TRACE\"\nexit 0\n");
    write_stub("cargo", "#!/bin/bash\nexit 0\n");

    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let out = Command::new("/bin/bash")
        .arg("-c")
        .arg("export STUB_PARENT=$$; exec /bin/bash \"$1\"")
        .arg("sh")
        .arg(script())
        .current_dir(dir.path())
        .env_remove("SAFE_CHAINS_TEST_OUTSIDE_DIR")
        .env_remove("SAFE_CHAINS_REQUIRE_OUTSIDE")
        .env_remove("MUTANTS_STATUS")
        .env_remove("MUTANTS_BUDGET_PASSES")
        .env_remove("CARGO_MUTANTS_OUTPUT")
        .env("PATH", path)
        .env("STUB_TRACE", &trace)
        .env("MUTANTS_BUDGET", "60")
        .output()
        .expect("run script");

    assert_eq!(out.status.code().unwrap_or(-1), 143, "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let trace_text = std::fs::read_to_string(&trace).expect("read trace");
    assert!(trace_text.contains("hdiutil detach -force /dev/disk99"), "leaked RAM disk: {trace_text}");
}
