//! Round 8 regression tests: `-` and `=` never end a short-cluster path scan without an explicit
//! `values.glued_dash` grant, `iperf` is its own iperf2 definition, `raw2tiff` gates its output
//! operand and treats `-s` as standalone, and the Round 7 34 sweep lines all ask again.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::is_safe_command;

const BLOCKING_AND_NEIGHBORS: &[(&str, bool)] = &[
    // iperf (iperf2)
    ("iperf -s -X-o /Users/x/.zshrc", false),
    ("iperf -s -X-o/Users/x/.zshrc", false),
    ("iperf -s -X=o/Users/x/.zshrc", false),
    ("iperf -c 127.0.0.1 -X-o /Users/x/.zshrc", false),
    ("iperf -s -C-o /Users/x/.zshrc", false),
    ("iperf -s -A-o /Users/x/.zshrc", false),
    ("iperf -s -A=o /Users/x/.zshrc", false),
    ("iperf -s -K-o /Users/x/.zshrc", false),
    ("bash -c 'iperf -s -X-o /Users/x/.zshrc'", false),
    ("iperf -s -o /Users/x/.zshrc", false),
    ("iperf -s --output /Users/x/.zshrc", false),
    ("iperf -c 127.0.0.1 -F /Users/x/.ssh/id_rsa", false),
    ("iperf -c 127.0.0.1 --fileinput /Users/x/.ssh/id_rsa", false),
    // raw2tiff (-s is standalone; output positional gated)
    ("raw2tiff -w 1 -l 1 -s-o /Users/x/.zshrc ./in.raw ./b", false),
    ("raw2tiff -w 1 -l 1 -s-o/Users/x/.zshrc ./in.raw ./b", false),
    ("bash -c 'raw2tiff -w 1 -l 1 -s-o /Users/x/.zshrc ./in.raw ./b'", false),
    ("raw2tiff -w 1 -l 1 -o /Users/x/.zshrc ./in.raw ./b", false),
    ("raw2tiff -w 1 -l 1 ./in.raw /Users/x/.zshrc", false),
    ("raw2tiff -w 1 -l 1 ./in.raw /Users/x/.zshrc -w 1", false),
    // Neighbors of those lines
    ("tiff2pdf -b-o /Users/x/.zshrc ./a.tiff", false),
    ("lockstat -t-o /Users/x/.zshrc sleep 1", false),
    ("tiff2ps -x-O /Users/x/.zshrc ./a.tif", false),
    ("tiff2ps -y=O /Users/x/.zshrc ./a.tif", false),
    ("tiff2ps -x-o /Users/x/.zshrc ./a.tif", false),
    ("tiff2ps -y=o /Users/x/.zshrc ./a.tif", false),
    // Negative controls on rsync glued_dash grant
    ("rsync -a -M-e/tmp/evil src/ dst/", false),
    ("rsync -a -M--log-file=/etc/rsync.log src/ dst/", false),
    ("rsync -a -z-e/tmp/evil src/ dst/", false),
    ("rsync -a -M=e/tmp/evil src/ dst/", false),
    // Positive controls that must stay approved
    ("rsync -a -M--fake-super src/ dst/", true),
    ("rsync -aM--fake-super src/ dst/", true),
    ("mvn test -Dmaven.test.skip=true", true),
    ("iperf -s -X", false),
    ("iperf -c 127.0.0.1 -X", true),
    ("iperf -c 127.0.0.1 -t 5", true),
    ("iperf -c 127.0.0.1 -o ./report.txt", true),
    ("iperf -s -o ./report.txt", false),
    ("raw2tiff -w 1 -l 1 ./in.raw ./out.tif", true),
    ("raw2tiff -w 1 -l 1 -s ./in.raw ./out.tif", true),
    ("tiff2pdf -b -o ./out.pdf ./a.tiff", true),
    ("lockstat -t -o ./out.txt", true),
    ("tiff2ps -x -y -O ./out.ps ./a.tif", true),
];

const ROUND7_34_LINES: &[&str] = &[
    "cwebp '-fz-o' /Users/x/.zshrc ./a", "cwebp '-fz-o/Users/x/.zshrc' ./a", "depcruise '-X-f' /Users/x/.zshrc ./a",
    "depcruise '-X-f/Users/x/.zshrc' ./a", "fax2tiff '-X-o' /Users/x/.zshrc ./a", "fax2tiff '-X-o/Users/x/.zshrc' ./a",
    "iperf3 '-X-o' /Users/x/.zshrc ./a", "iperf3 '-X-o/Users/x/.zshrc' ./a", "opj_compress '-X-o' /Users/x/.zshrc ./a",
    "opj_compress '-X-o/Users/x/.zshrc' ./a", "sips '-X-e/Users/x/.ssh/id_rsa' ./a", "sips '-fz-e/Users/x/.ssh/id_rsa' ./a",
    "sips '-X-E/Users/x/.ssh/id_rsa' ./a", "sips '-fz-E/Users/x/.ssh/id_rsa' ./a", "sips '-X-m/Users/x/.ssh/id_rsa' ./a",
    "sips '-fz-m/Users/x/.ssh/id_rsa' ./a", "sips '-X-M/Users/x/.ssh/id_rsa' ./a", "sips '-fz-M/Users/x/.ssh/id_rsa' ./a",
    "sips '-X-o/Users/x/.zshrc' ./a", "sips '-fz-o/Users/x/.zshrc' ./a", "sips '-X-x/Users/x/.zshrc' ./a",
    "sips '-fz-x/Users/x/.zshrc' ./a", "ssh-keygen '-fz-f' /Users/x/.zshrc ./a", "ssh-keygen '-fz-f/Users/x/.zshrc' ./a",
    "wget '-X-a' /Users/x/.zshrc ./a", "wget '-X-a/Users/x/.zshrc' ./a", "wget '-X-i' /Users/x/.ssh/id_rsa ./a",
    "wget '-X-i/Users/x/.ssh/id_rsa' ./a", "wget '-X-o' /Users/x/.zshrc ./a", "wget '-X-o/Users/x/.zshrc' ./a",
    "wget '-X-O' /Users/x/.zshrc ./a", "wget '-X-O/Users/x/.zshrc' ./a", "wget '-X-P' /Users/x/.zshrc ./a",
    "wget '-X-P/Users/x/.zshrc' ./a",
];

#[test]
fn round8_blocking_neighbors_and_controls_match_wanted_answers() {
    let mut wrong = Vec::new();
    for &(line, want) in BLOCKING_AND_NEIGHBORS {
        let got = is_safe_command(line);
        if got != want {
            wrong.push(format!("  want={want} got={got}: {line}"));
        }
    }
    assert!(wrong.is_empty(), "Round 8 table mismatches ({}):\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn round7_34_sweep_lines_all_ask_again() {
    let mut approved = Vec::new();
    for &line in ROUND7_34_LINES {
        if is_safe_command(line) {
            approved.push(format!("  approved: {line}"));
        }
    }
    assert!(approved.is_empty(), "Round 7 34-line sweep still approved ({}):\n{}", approved.len(), approved.join("\n"));
}
