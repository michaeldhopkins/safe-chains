#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::{SafetyLevel, Verdict, command_verdict};

#[test]
fn rust_lld_read_only_version_and_help_forms_are_inert() {
    let bare = ["rust-lld --version", "rust-lld -v", "rust-lld -V", "rust-lld --help", "rust-lld -h"];
    for cmd in bare {
        assert_eq!(command_verdict(cmd), Verdict::Allowed(SafetyLevel::Inert), "{cmd}");
    }

    let flavored: &[(&str, &[&str])] = &[
        ("gnu", &["--version", "-v", "-V", "--help"]),
        ("ld", &["--version", "-v", "-V", "--help"]),
        ("darwin", &["--version", "--help", "-help"]),
        ("ld64", &["--version", "--help", "-help"]),
        ("wasm", &["--version", "-v", "-V", "--help"]),
        ("link", &["--version", "-help", "-?"]),
    ];
    for (flavor, flags) in flavored {
        for flag in *flags {
            let cmd = format!("rust-lld -flavor {flavor} {flag}");
            assert_eq!(command_verdict(&cmd), Verdict::Allowed(SafetyLevel::Inert), "{cmd}");
        }
    }

    let worker_chain = "rust-lld --version 2>&1 || rustc -vV | grep host";
    assert_eq!(command_verdict(worker_chain), Verdict::Allowed(SafetyLevel::Inert), "{worker_chain}");
}

#[test]
fn rust_lld_refuses_linking_plugins_response_files_and_extra_args() {
    let denied = [
        "rust-lld", "rust-lld a.o", "rust-lld -o out a.o", "rust-lld --version a.o", "rust-lld -v -o out a.o", "rust-lld @/etc/passwd",
        "rust-lld --version @/etc/passwd", "rust-lld -flavor", "rust-lld -flavor gnu", "rust-lld -flavor gnu a.o",
        "rust-lld -flavor gnu -o out a.o", "rust-lld -flavor gnu --version a.o", "rust-lld -flavor gnu -h soname",
        "rust-lld -flavor gnu --plugin /tmp/evil.so", "rust-lld -flavor gnu -plugin /tmp/evil.so", "rust-lld -flavor gnu -T script.ld a.o",
        "rust-lld -flavor gnu @/etc/passwd", "rust-lld -flavor gnu --version @/etc/passwd", "rust-lld -flavor ld -h soname",
        "rust-lld -flavor darwin -v", "rust-lld -flavor darwin -h", "rust-lld -flavor darwin -o out a.o", "rust-lld -flavor wasm -h",
        "rust-lld -flavor wasm -o out.wasm a.o", "rust-lld -flavor link /version", "rust-lld -flavor link /out:a.exe a.obj",
        "rust-lld -flavor link --help", "rust-lld -flavor=gnu --version", "rust-lld --flavor gnu --version",
        "rust-lld -flavor old-gnu --version",
    ];
    for cmd in denied {
        assert_eq!(command_verdict(cmd), Verdict::Denied, "must deny: {cmd}");
    }
}

#[test]
fn lld_reproduce_is_a_write_target_for_every_command() {
    for target in ["/etc/x", "~/.zshrc", "~/.ssh/authorized_keys", "../repro.tar"] {
        for cmd in [
            format!("LLD_REPRODUCE={target} rust-lld -flavor gnu --version"),
            format!("LLD_REPRODUCE={target} rust-lld --version"),
            format!("export LLD_REPRODUCE={target}; rust-lld --version"),
            format!("env LLD_REPRODUCE={target} rust-lld -flavor gnu --version"),
            format!("LLD_REPRODUCE={target} cargo build"),
            format!("LLD_REPRODUCE={target} ls"),
        ] {
            assert_eq!(command_verdict(&cmd), Verdict::Denied, "must deny outside write: {cmd}");
        }
    }
    assert_eq!(command_verdict("LLD_REPRODUCE=./repro.tar rust-lld -flavor gnu --version"), Verdict::Allowed(SafetyLevel::SafeWrite));
    assert_eq!(command_verdict("LLD_REPRODUCE= rust-lld --version"), Verdict::Allowed(SafetyLevel::Inert));
}
