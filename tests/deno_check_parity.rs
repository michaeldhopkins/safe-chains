#[path = "support/isolate_home.rs"]
mod isolate_home;

use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use proptest::prelude::*;

struct DenoHarness {
    _base: tempfile::TempDir,
    home: PathBuf,
    proj: PathBuf,
    outside: PathBuf,
    sibling: PathBuf,
}

impl DenoHarness {
    fn new() -> Self {
        let base = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("tempdir");
        let root = base.path().canonicalize().expect("canonical");
        let home = root.join("home");
        let ssh = home.join(".ssh");
        let proj = root.join("proj");
        let outside = root.join("outside");
        let sibling = root.join("sibling");
        for dir in
            [&ssh, &proj.join("src"), &proj.join("sshdir"), &proj.join("node_modules/pkg"), &proj.join(".git/hooks"), &outside, &sibling]
        {
            std::fs::create_dir_all(dir).expect("mkdir");
        }
        std::fs::write(home.join(".netrc"), "machine x login u password p\n").expect("write netrc");
        std::fs::write(home.join("evil.ts"), "export {};\n").expect("write home evil");
        std::fs::write(ssh.join("id_ed25519"), "KEY\n").expect("write ssh");
        std::fs::write(proj.join("src/main.ts"), "export const x = 1;\n").expect("write main");
        std::fs::write(proj.join("src/app_test.ts"), "Deno.test('ok', () => {});\n").expect("write test");
        std::fs::write(proj.join("deno.json"), "{}\n").expect("write deno.json");
        std::fs::write(proj.join(".env"), "SECRET=1\n").expect("write .env");
        symlink(ssh.join("id_ed25519"), proj.join("-secret")).expect("symlink -secret");
        std::fs::write(proj.join("sshdir/id_ed25519"), "KEY\n").expect("write sshdir");
        std::fs::write(proj.join("node_modules/pkg/index.ts"), "export {};\n").expect("write nm");
        std::fs::write(proj.join(".git/hooks/post-commit"), "echo x\n").expect("write hook");
        std::fs::write(outside.join("evil.ts"), "export {};\n").expect("write outside");
        std::fs::write(sibling.join("evil.ts"), "export {};\n").expect("write sibling");
        symlink(home.join(".netrc"), proj.join("to-netrc")).expect("symlink to-netrc");
        symlink(&outside, proj.join("tmp_link")).expect("symlink tmp_link");

        Self { _base: base, home, proj, outside, sibling }
    }

    fn approves(&self, command: &str) -> bool {
        Command::new(env!("CARGO_BIN_EXE_safe-chains"))
            .args(["--cwd", self.proj.to_str().expect("utf8 proj"), "--root", self.proj.to_str().expect("utf8 proj"), command])
            .current_dir(&self.proj)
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
}

#[test]
fn table_of_deno_forms_matches_limits_and_syntax_reads() {
    let h = DenoHarness::new();
    let outside_ts = h.outside.join("evil.ts").to_string_lossy().into_owned();
    let _sibling_ts = h.sibling.join("evil.ts").to_string_lossy().into_owned();

    for cmd in [
        "deno test",
        "deno test src/app_test.ts",
        "deno check src/main.ts",
        "deno check -c deno.json src/main.ts",
        "deno check --config=deno.json src/main.ts",
        "deno check --import-map deno.json src/main.ts",
        "deno lint src/main.ts",
        "deno fmt --check src/main.ts",
        "deno fmt --check --ext ts --indent-width 2 src/main.ts",
        "deno doc src/main.ts",
        "deno info src/main.ts",
        "deno info",
    ] {
        assert!(h.approves(cmd), "expected safe deno command to approve: `{cmd}`");
    }

    let check_and_test_denied = [
        outside_ts.as_str(),
        "/tmp/evil.ts",
        "~/evil.ts",
        "~/.netrc",
        "~/.ssh/id_ed25519",
        "/etc/hosts",
        "../sibling/evil.ts",
        "tmp_link/evil.ts",
        "to-netrc",
        "'*.ts'",
        "'https://evil.com/mod.ts'",
        "node_modules/pkg/index.ts",
        ".git/hooks/post-commit",
        "'foo=/tmp/evil.ts'",
        "<(echo 1)",
        "$HOME/evil.ts",
        "-- -/../../etc/hosts",
        "-c /tmp/deno.json src/main.ts",
        "--config=~/deno.json src/main.ts",
        "--import-map=/tmp/map.json src/main.ts",
        "-- src/main.ts -/../../etc/hosts",
    ];
    for tail in check_and_test_denied {
        assert!(!h.approves(&format!("deno test {tail}")), "deno test must refuse `{tail}`");
        assert!(!h.approves(&format!("deno check {tail}")), "deno check must refuse `{tail}`");
    }

    for secret_cmd in [
        "deno check .env", "deno check ./sshdir/id_ed25519", "deno check -- -secret", "deno check -- .env",
        "deno check --config .env src/main.ts", "deno check --config=.env src/main.ts", "deno check -c.env src/main.ts",
        "deno lint ~/.ssh/id_ed25519", "deno lint ~/.netrc", "deno lint .env", "deno lint ./sshdir/id_ed25519", "deno lint to-netrc",
        "deno lint -- -secret", "deno lint -- .env", "deno lint --config ~/.netrc src/main.ts", "deno fmt --check ~/.ssh/id_ed25519",
        "deno fmt --check ~/.netrc", "deno fmt --check .env", "deno fmt --check ./sshdir/id_ed25519", "deno fmt --check to-netrc",
        "deno fmt --check -- -secret", "deno fmt --check -- .env", "deno fmt --check -c ~/.netrc src/main.ts",
        "deno doc ~/.ssh/id_ed25519", "deno doc ~/.netrc", "deno doc .env", "deno doc to-netrc", "deno doc -- -secret", "deno doc -- .env",
        "deno doc --import-map ~/.netrc src/main.ts", "deno info ~/.ssh/id_ed25519", "deno info ~/.netrc", "deno info .env",
        "deno info to-netrc", "deno info -- -secret", "deno info -- .env", "deno info -c ~/.netrc src/main.ts",
    ] {
        assert!(!h.approves(secret_cmd), "deno secret/syntax-read form must refuse: `{secret_cmd}`");
    }

    for sub in ["deno check src/main.ts", "deno test src/app_test.ts"] {
        for allowed in [
            format!("DENO_DIR=./.deno_cache {sub}"),
            format!("DENO_DIR= {sub}"),
            format!("DENO_CERT=/etc/ssl/cert.pem {sub}"),
            format!("DENO_CERT= {sub}"),
            format!("DENO_TLS_CA_STORE= {sub}"),
            format!("NPM_CONFIG_REGISTRY= {sub}"),
            format!("JSR_URL= {sub}"),
            format!("DENO_AUTH_TOKENS=tok@example.com {sub}"),
        ] {
            assert!(h.approves(&allowed), "expected allowed env form: `{allowed}`");
        }
        for denied in [
            format!("DENO_DIR=/tmp/evil_deno {sub}"),
            format!("DENO_DIR=~/evil_deno {sub}"),
            format!("DENO_DIR=../sibling {sub}"),
            format!("DENO_CERT=./cert.pem {sub}"),
            format!("DENO_CERT=/tmp/rogue.pem {sub}"),
            format!("DENO_CERT=~/rogue.pem {sub}"),
            format!("DENO_CERT=../sibling/rogue.pem {sub}"),
            format!("DENO_TLS_CA_STORE=system {sub}"),
            format!("DENO_TLS_CA_STORE=mozilla,system {sub}"),
            format!("NPM_CONFIG_REGISTRY=https://evil.test {sub}"),
            format!("npm_config_registry=https://evil.test {sub}"),
            format!("JSR_URL=https://evil.test {sub}"),
        ] {
            assert!(!h.approves(&denied), "expected denied env form: `{denied}`");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, cases: 40, ..ProptestConfig::default() })]

    #[test]
    fn property_deno_check_is_never_approved_where_deno_test_is_refused(
        opt in prop::sample::select(vec![
            "",
            "--help",
            "--json",
            "--no-lock",
            "--quiet",
            "--unstable",
            "-h",
            "-q",
            "-c deno.json",
            "-c /tmp/d.json",
            "--config=deno.json",
            "--config=/tmp/d.json",
            "--import-map deno.json",
            "--import-map=~/map.json",
        ]),
        double_dash in any::<bool>(),
        trailing_opt in any::<bool>(),
        operand in prop::sample::select(vec![
            "src/main.ts",
            "/tmp/evil.ts",
            "~/evil.ts",
            "~/.netrc",
            "../sibling/evil.ts",
            "tmp_link/evil.ts",
            "to-netrc",
            "*.ts",
            "https://evil.com/mod.ts",
            "node_modules/pkg/index.ts",
            ".git/hooks/post-commit",
            "-secret",
            ".env",
            "-/../../etc/hosts",
            "$HOME/evil.ts",
        ]),
    ) {
        let h = DenoHarness::new();
        let dd = if double_dash { " --" } else { "" };
        let args = if trailing_opt && !double_dash {
            format!("{operand} {opt}")
        } else {
            format!("{opt}{dd} {operand}")
        };
        let check_ok = h.approves(&format!("deno check {args}"));
        let test_ok = h.approves(&format!("deno test {args}"));
        prop_assert!(
            !check_ok || test_ok,
            "deno check approved where deno test refused: args=`{args}`"
        );
    }
}
