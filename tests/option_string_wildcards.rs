#[path = "support/isolate_home.rs"]
mod isolate_home;

use safe_chains::command_verdict;

#[test]
fn rubyopt_clustered_short_flags_cannot_smuggle_code_loaders() {
    let _ = isolate_home::home();
    for cmd in [
        "RUBYOPT=-W0r/tmp/evil.rb ruby --version",
        "RUBYOPT=-W1r/tmp/evil.rb ruby --version",
        "RUBYOPT=-W2r/tmp/evil.rb ruby --version",
        "RUBYOPT=-Wr/tmp/evil.rb ruby --version",
        "RUBYOPT=-W0I/tmp ruby --version",
        "RUBYOPT=-WI/tmp ruby --version",
        "RUBYOPT=-W0e1 ruby --version",
        "RUBYOPT=-W0d ruby --version",
        "RUBYOPT=-T0r/tmp/evil.rb ruby --version",
        "RUBYOPT=-Tr/tmp/evil.rb ruby --version",
        "RUBYOPT=-T0I/tmp ruby --version",
        "RUBYOPT=-wr/tmp/evil.rb ruby --version",
        "RUBYOPT=-w0r/tmp/evil.rb ruby --version",
        "RUBYOPT=-vr/tmp/evil.rb ruby --version",
        "RUBYOPT=-Ur/tmp/evil.rb ruby --version",
        "RUBYOPT=-vW0r/tmp/evil.rb ruby --version",
        "RUBYOPT=-Wdeprecatedr/tmp/evil.rb ruby --version",
        "RUBYOPT=-W:deprecatedr/tmp/evil.rb ruby --version",
    ] {
        assert!(!command_verdict(cmd).is_allowed(), "RUBYOPT smuggled flag: {cmd}");
    }
}

#[test]
fn rubyopt_benign_clusters_and_options_stay_approved() {
    let _ = isolate_home::home();
    for ok in [
        "RUBYOPT=-W0 ruby --version",
        "RUBYOPT=-W1 ruby --version",
        "RUBYOPT=-W2 ruby --version",
        "RUBYOPT=-W0v ruby --version",
        "RUBYOPT=-vw ruby --version",
        "RUBYOPT=-W0W1 ruby --version",
        "RUBYOPT=-wU ruby --version",
        "RUBYOPT=-T0v ruby --version",
        "RUBYOPT=-wEutf-8 ruby --version",
        "RUBYOPT='-wE utf-8' ruby --version",
        "RUBYOPT=-W:deprecated ruby --version",
        "RUBYOPT=-W:no-deprecated ruby --version",
        "RUBYOPT=-W:experimental ruby --version",
        "RUBYOPT='-E utf-8 -W0' ruby --version",
        "RUBYOPT=-Eutf-8:utf-8 ruby --version",
        "RUBYOPT='--enable=gems' ruby --version",
        "RUBYOPT='--disable=did_you_mean' ruby --version",
        "RUBYOPT='-w -v -U --jit' ruby --version",
    ] {
        assert!(command_verdict(ok).is_allowed(), "valid RUBYOPT denied: {ok}");
    }
    for bad in [
        "RUBYOPT='--enable=gems,-r/tmp/evil.rb' ruby --version",
        "RUBYOPT='--enable=-r' ruby --version",
        "RUBYOPT=-E/tmp/evil ruby --version",
        "RUBYOPT='-E -r/tmp/evil' ruby --version",
        "RUBYOPT=-W:bogus ruby --version",
    ] {
        assert!(!command_verdict(bad).is_allowed(), "invalid RUBYOPT allowed: {bad}");
    }
}

#[test]
fn perl5opt_and_pytest_wildcards_cannot_smuggle_switches_after_option_value() {
    let _ = isolate_home::home();
    for cmd in [
        "PERL5OPT=-D0-MInject perl --version", "PERL5OPT=-D-I/tmp perl --version", "PERL5OPT=-D0-d:Evil perl --version",
        "PERL5OPT=-C1-MInject perl --version", "PYTEST_ADDOPTS=-r-p ls", "PYTEST_ADDOPTS=-r/tmp/evil ls",
        "PYTEST_ADDOPTS='--tb=/tmp/evil' ls",
    ] {
        assert!(!command_verdict(cmd).is_allowed(), "wildcard smuggled flag: {cmd}");
    }
    for ok in ["PERL5OPT='-w -W -t -T' ls", "PERL5OPT='-D0 -C1' ls", "PYTEST_ADDOPTS='-ra -q --tb=short' pytest"] {
        assert!(command_verdict(ok).is_allowed(), "valid wildcard option denied: {ok}");
    }
}

#[test]
fn a_debug_wildcard_in_compiler_flags_names_only_debug_options() {
    let _ = isolate_home::home();
    for variable in ["CFLAGS", "CXXFLAGS", "BINDGEN_EXTRA_CLANG_ARGS"] {
        for bad in ["-gcc-toolchain /tmp/evil", "-gcc-toolchain=/tmp/evil", "-gen-cdb-fragment-path /tmp/evil", "-gen-reproducer"] {
            let cmd = format!("{variable}='{bad}' cargo build");
            assert!(!command_verdict(&cmd).is_allowed(), "approved: {cmd}");
        }
        for ok in [
            "-g", "-g0", "-g1", "-g2", "-g3", "-ggdb", "-ggdb3", "-gdwarf", "-gdwarf-4", "-gline-tables-only", "-gsplit-dwarf",
            "-gsplit-dwarf=split", "-gz", "-gz=zlib",
        ] {
            let cmd = format!("{variable}='{ok}' cargo build");
            assert!(command_verdict(&cmd).is_allowed(), "denied: {cmd}");
        }
    }
}
