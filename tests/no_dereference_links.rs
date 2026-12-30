#[path = "support/isolate_home.rs"]
mod isolate_home;
#[path = "support/outside_dir.rs"]
mod outside_dir;

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use proptest::prelude::*;

/// A file in another user's home: no read of it is approved, wherever this tree sits. It need not
/// exist, so the tests can link to it.
const CLOSED_FILE: &str =
    if cfg!(target_os = "macos") { "/Users/safe-chains-no-such-user/file" } else { "/home/safe-chains-no-such-user/file" };

struct Harness {
    _base: tempfile::TempDir,
    _outside: tempfile::TempDir,
    home: PathBuf,
    proj: PathBuf,
    sub: PathBuf,
    outside: PathBuf,
}

impl Harness {
    fn new() -> Self {
        let base = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("tempdir");
        let root = base.path().canonicalize().expect("canonical");
        let home = root.join("home");
        let ssh = home.join(".ssh");
        let proj = root.join("proj");
        let sub = proj.join("sub");
        // Not a sibling of the project: under `cargo mutants` the whole tree is a copy under the
        // temporary folder, where a sibling is scratch space rather than outside.
        let Some(outside_base) = outside_dir::writable_outside() else {
            outside_dir::uncovered();
        };
        let outside = outside_base.path().canonicalize().expect("canonical outside");
        let out_dir = outside.join("dir");
        let in_dir = proj.join("dir");
        for dir in [&ssh, &sub, &out_dir, &in_dir] {
            std::fs::create_dir_all(dir).expect("mkdir");
        }
        std::fs::write(ssh.join("id_ed25519"), "KEY").expect("write ssh");
        std::fs::write(proj.join("in_file"), "in\n").expect("write in_file");
        std::fs::write(outside.join("out_file"), "out\n").expect("write out_file");

        symlink(proj.join("in_file"), proj.join("in_in")).expect("in_in");
        symlink(outside.join("out_file"), proj.join("in_out")).expect("in_out");
        symlink(&out_dir, proj.join("in_outd")).expect("in_outd");
        symlink(ssh.join("id_ed25519"), proj.join("in_ssh")).expect("in_ssh");

        symlink(proj.join("in_file"), outside.join("out_in")).expect("out_in");
        symlink(&in_dir, outside.join("out_ind")).expect("out_ind");
        symlink(outside.join("out_file"), outside.join("out_out")).expect("out_out");
        symlink(proj.join("in_file"), ssh.join("ssh_in")).expect("ssh_in");
        symlink(outside.join("out_file"), ssh.join("ssh_out")).expect("ssh_out");
        symlink(CLOSED_FILE, proj.join("in_closed")).expect("in_closed");
        symlink(proj.join("not_yet"), outside.join("out_dangling")).expect("out_dangling");

        Self { _base: base, _outside: outside_base, home, proj, sub, outside }
    }

    fn approves_from(&self, cwd: &Path, command: &str) -> bool {
        Command::new(env!("CARGO_BIN_EXE_safe-chains"))
            .args(["--cwd", cwd.to_str().expect("utf8 cwd"), "--root", self.proj.to_str().expect("utf8 root"), command])
            .current_dir(cwd)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("run safe-chains")
            .code()
            == Some(0)
    }

    fn link_path(&self, kind: &str) -> String {
        match kind {
            "in_in" => self.proj.join("in_in"),
            "in_out" => self.proj.join("in_out"),
            "in_outd" => self.proj.join("in_outd"),
            "in_ssh" => self.proj.join("in_ssh"),
            "out_in" => self.outside.join("out_in"),
            "out_ind" => self.outside.join("out_ind"),
            "out_out" => self.outside.join("out_out"),
            "ssh_in" => self.home.join(".ssh/ssh_in"),
            "ssh_out" => self.home.join(".ssh/ssh_out"),
            "in_closed" => self.proj.join("in_closed"),
            "out_dangling" => self.outside.join("out_dangling"),
            other => panic!("unknown link kind {other}"),
        }
        .to_string_lossy()
        .into_owned()
    }
}

#[test]
fn table_of_no_dereference_verbs_across_link_placements() {
    let h = Harness::new();
    let in_in = h.link_path("in_in");
    let in_out = h.link_path("in_out");
    let out_in = h.link_path("out_in");
    let out_out = h.link_path("out_out");

    let touch_verbs: &[(&str, &str)] = &[
        ("touch -h", ""),
        ("touch --no-dereference", ""),
        ("touch -ch", ""),
        ("touch -hc", ""),
        ("gtouch -h", ""),
        ("gtouch --no-dereference", ""),
    ];
    for (prefix, suffix) in touch_verbs {
        for cwd in [&h.proj, &h.sub, &h.outside, &h.home] {
            for (kind, path, want) in
                [("in_in", &in_in, true), ("in_out", &in_out, true), ("out_in", &out_in, false), ("out_out", &out_out, false)]
            {
                let cmd = if suffix.is_empty() { format!("{prefix} {path}") } else { format!("{prefix} {path} {suffix}") };
                assert_eq!(h.approves_from(cwd, &cmd), want, "cwd={} kind={kind} cmd=`{cmd}`", cwd.display());
            }
        }
    }

    let write_link_verbs: &[(&str, &str)] = &[
        ("chmod -h 644", ""),
        ("chmod --no-dereference 644", ""),
        ("gchmod -h 644", ""),
        ("gchmod --no-dereference 644", ""),
        ("chflags -h uchg", ""),
        ("xattr -s -w user.k v", ""),
        ("xattr -sw user.k v", ""),
        ("xattr -s -d user.k", ""),
    ];

    for (prefix, suffix) in write_link_verbs {
        for cwd in [&h.proj, &h.sub] {
            for (kind, path, want) in
                [("in_in", &in_in, true), ("in_out", &in_out, true), ("out_in", &out_in, false), ("out_out", &out_out, false)]
            {
                let cmd = if suffix.is_empty() { format!("{prefix} {path}") } else { format!("{prefix} {path} {suffix}") };
                assert_eq!(h.approves_from(cwd, &cmd), want, "cwd={} kind={kind} cmd=`{cmd}`", cwd.display());
            }
        }
        for cwd in [&h.outside, &h.home] {
            for (kind, path) in [("out_in", &out_in), ("out_out", &out_out)] {
                let cmd = if suffix.is_empty() { format!("{prefix} {path}") } else { format!("{prefix} {path} {suffix}") };
                assert!(!h.approves_from(cwd, &cmd), "cwd={} kind={kind} must refuse `{cmd}`", cwd.display());
            }
        }
    }

    for denied_verb in [
        "chown -h user", "gchown -h user", "chown --no-dereference user", "chgrp -h wheel", "gchgrp -h wheel",
        "chgrp --no-dereference wheel",
    ] {
        for path in [&in_in, &in_out, &out_in, &out_out] {
            let cmd = format!("{denied_verb} {path}");
            assert!(!h.approves_from(&h.proj, &cmd), "unhandled verb must refuse: `{cmd}`");
        }
    }
}

#[test]
fn reading_verbs_take_a_link_without_following_it() {
    let h = Harness::new();
    let in_in = h.link_path("in_in");
    let in_out = h.link_path("in_out");
    let in_ssh = h.link_path("in_ssh");
    let out_out = h.link_path("out_out");
    let ssh_in = h.link_path("ssh_in");
    let ssh_out = h.link_path("ssh_out");
    let in_closed = h.link_path("in_closed");
    let closed = CLOSED_FILE.to_string();
    let copy = h.proj.join("copy_dest").to_string_lossy().into_owned();
    let in_file = h.proj.join("in_file").to_string_lossy().into_owned();

    // Without the flag each of these reaches the link's target, so the approvals below are the
    // flag's doing wherever this tree sits.
    for cmd in [format!("touch {in_out}"), format!("chmod 644 {in_out}"), format!("cp {in_closed} {copy}")] {
        assert!(!h.approves_from(&h.proj, &cmd), "following the link must refuse: `{cmd}`");
    }

    // Reads are open well beyond the project, temporary folders included, so a link in a plain
    // folder outside is copied like any file there. A link is refused to a reader for sitting in a
    // closed place, whatever it points to. `rsync -a` is a recursive read, which never leaves the
    // project, so it alone refuses the plain folder.
    assert!(h.approves_from(&h.proj, &format!("cat {}", h.outside.join("out_file").display())), "control: an open read");
    for prefix in ["cp -P", "cp -d", "cp --no-dereference", "rsync -a"] {
        for (kind, path, want) in [
            ("in_in", &in_in, true),
            ("in_out", &in_out, true),
            ("in_closed", &in_closed, true),
            ("out_out", &out_out, prefix != "rsync -a"),
            ("ssh_in", &ssh_in, false),
            ("ssh_out", &ssh_out, false),
            ("closed", &closed, false),
        ] {
            let cmd = format!("{prefix} {path} {copy}");
            assert_eq!(h.approves_from(&h.proj, &cmd), want, "{prefix} kind={kind}: `{cmd}`");
        }
    }
    assert!(!h.approves_from(&h.proj, &format!("gcp -P {in_in} {copy}")), "gcp is left out as an oh-my-zsh git alias");

    for (kind, path, want) in [
        ("in_in", &in_in, true),
        ("out_out", &out_out, true),
        ("in_ssh", &in_ssh, false),
        ("in_closed", &in_closed, false),
        ("ssh_in", &ssh_in, false),
        ("ssh_out", &ssh_out, false),
    ] {
        let cmd = format!("diff --no-dereference {path} {in_file}");
        assert_eq!(h.approves_from(&h.proj, &cmd), want, "diff kind={kind}: `{cmd}`");
    }
}

#[test]
fn ln_and_mv_replace_a_link_where_it_is() {
    let h = Harness::new();
    let in_in = h.link_path("in_in");
    let in_outd = h.link_path("in_outd");
    let out_in = h.link_path("out_in");
    let out_ind = h.link_path("out_ind");
    let out_out = h.link_path("out_out");
    let out_dangling = h.link_path("out_dangling");
    let in_file = h.proj.join("in_file").to_string_lossy().into_owned();

    for (cmd, want) in [
        (format!("ln -sfn {in_file} {in_in}"), true),
        (format!("ln -sfn {in_file} {in_outd}"), true),
        (format!("ln -sf {in_file} {out_in}"), false),
        (format!("ln -sfn {in_file} {out_ind}"), false),
        (format!("ln -sf {in_file} {out_out}"), false),
        (format!("mv -h {in_file} {in_in}"), true),
        (format!("mv -h {in_file} {out_in}"), false),
        (format!("mv -h {in_file} {out_ind}"), false),
        (format!("mv -h {in_file} {out_out}"), false),
    ] {
        assert_eq!(h.approves_from(&h.proj, &cmd), want, "`{cmd}`");
    }

    // Without the flag `mv` enters a folder named through a link. Over any other link, or with the
    // flag, the rename replaces the link itself, so the folder holding it must take the write too.
    for (cmd, want) in [
        (format!("mv {in_file} {in_in}"), true),
        (format!("mv {in_file} {out_ind}"), true),
        (format!("mv {in_file} {out_in}"), false),
        (format!("mv -f {in_file} {out_in}"), false),
        (format!("mv {in_file} {out_dangling}"), false),
        (format!("mv -T {in_file} {out_ind}"), false),
        (format!("mv --no-target-directory {in_file} {out_ind}"), false),
        (format!("gmv -T {in_file} {out_ind}"), false),
        (format!("mv {in_file} -h {out_ind}"), false),
    ] {
        assert_eq!(h.approves_from(&h.proj, &cmd), want, "`{cmd}`");
    }
}

#[test]
fn touch_and_siblings_handle_after_operand_double_dash_and_ref_strictly() {
    let h = Harness::new();
    let in_in = h.link_path("in_in");
    let in_out = h.link_path("in_out");
    let in_outd = h.link_path("in_outd");
    let in_ssh = h.link_path("in_ssh");
    let out_in = h.link_path("out_in");
    let ssh_in = h.link_path("ssh_in");
    let in_closed = h.link_path("in_closed");
    let in_file = h.proj.join("in_file").to_string_lossy().into_owned();
    let copy = h.proj.join("copy_dest").to_string_lossy().into_owned();
    let ssh_secret = h.home.join(".ssh/id_ed25519").to_string_lossy().into_owned();

    for cmd in [
        format!("touch {out_in} -h"),
        format!("touch -c {out_in} -h"),
        format!("gtouch {out_in} -h"),
        format!("touch {out_in} --no-dereference"),
        format!("chmod 644 -h {out_in}"),
        format!("chmod 644 {out_in} -h"),
        format!("gchmod 644 {out_in} -h"),
        format!("cp {ssh_in} {copy} -P"),
        format!("xattr -w user.k v {out_in} -s"),
        format!("touch {in_out} -h"),
        format!("touch -c {in_out} -h"),
        format!("gtouch {in_out} -h"),
        format!("touch {in_out} --no-dereference"),
        format!("chmod 644 -h {in_out}"),
        format!("chmod 644 {in_out} -h"),
        format!("gchmod 644 {in_out} -h"),
        format!("cp {in_closed} {copy} -P"),
        format!("xattr -w user.k v {in_out} -s"),
        format!("ln -sf {in_file} {in_outd} -n"),
        format!("gln -sf {in_file} {in_outd} -n"),
    ] {
        assert!(!h.approves_from(&h.proj, &cmd), "post-operand conflict must refuse: `{cmd}`");
    }
    assert!(h.approves_from(&h.proj, &format!("touch {in_in} -h")));
    assert!(h.approves_from(&h.proj, &format!("chmod 644 -h {in_in}")));
    assert!(h.approves_from(&h.proj, &format!("cp -P {in_closed} {copy}")), "the flag before the operand copies the link");

    for cmd in [
        format!("touch -- -h {in_out}"),
        format!("chmod 644 -- -h {in_out}"),
        format!("cp -- -P {in_closed} {copy}"),
        format!("xattr -w user.k v -- -s {in_out}"),
        format!("touch -h -- {out_in}"),
        format!("touch -r -h {in_out}"),
        format!("touch --reference=-h {in_out}"),
        format!("touch -h -r {ssh_secret} {in_in}"),
        format!("touch -h -r {in_ssh} {in_in}"),
    ] {
        assert!(!h.approves_from(&h.proj, &cmd), "double-dash or -r must stay strict: `{cmd}`");
    }
    assert!(h.approves_from(&h.proj, &format!("touch -h -- {in_out}")));
    assert!(h.approves_from(&h.proj, &format!("touch -h -r {in_file} {in_out}")));
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, cases: 24, ..ProptestConfig::default() })]

    #[test]
    fn property_touch_h_is_never_approved_where_chmod_h_is_refused(
        kind in prop::sample::select(vec!["in_in", "in_out", "in_ssh", "out_in", "out_out", "ssh_in"]),
        cwd_kind in prop::sample::select(vec!["proj", "sub"]),
        touch_bin in prop::sample::select(vec!["touch", "gtouch"]),
        chmod_bin in prop::sample::select(vec!["chmod", "gchmod"]),
        flag in prop::sample::select(vec!["-h", "--no-dereference"]),
        pos in prop::sample::select(vec!["before", "after", "double_dash_after", "after_double_dash"]),
    ) {
        let h = Harness::new();
        let cwd = if cwd_kind == "proj" { &h.proj } else { &h.sub };
        let target = h.link_path(kind);
        let (touch_cmd, chmod_cmd) = match pos {
            "before" => (format!("{touch_bin} {flag} {target}"), format!("{chmod_bin} {flag} 644 {target}")),
            "after" => (format!("{touch_bin} {target} {flag}"), format!("{chmod_bin} 644 {target} {flag}")),
            "double_dash_after" => (format!("{touch_bin} {flag} -- {target}"), format!("{chmod_bin} {flag} -- 644 {target}")),
            _ => (format!("{touch_bin} -- {flag} {target}"), format!("{chmod_bin} 644 -- {flag} {target}")),
        };
        let touch_ok = h.approves_from(cwd, &touch_cmd);
        let chmod_ok = h.approves_from(cwd, &chmod_cmd);
        prop_assert!(
            !touch_ok || chmod_ok,
            "touch approved where chmod refused (cwd={cwd_kind}, kind={kind}): `{touch_cmd}` vs `{chmod_cmd}`"
        );
    }
}
