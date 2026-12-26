#[path = "support/isolate_home.rs"]
mod isolate_home;

use proptest::prelude::*;
use safe_chains::Verdict;
use safe_chains::pathctx::{PathCtx, Root, enter};

fn verdict_in_project(command: &str) -> Verdict {
    let root = format!("{}/projects/app", safe_chains::process_home_path().expect("HOME").display());
    let _ctx = enter(PathCtx::new(Some(root.clone()), Root::Known(root), None));
    safe_chains::command_verdict(command)
}

#[test]
fn command_prefix_and_brace_holes_all_ask() {
    let must_ask = [
        "if command export SPEC_OPTS=-r/tmp/x.rb; then bundle exec rspec; fi",
        "if command -p export SPEC_OPTS=-r/tmp/x.rb; then bundle exec rspec; fi",
        "while command export SPEC_OPTS=-r/tmp/x.rb; do bundle exec rspec; done",
        "if false; then :; elif command export SPEC_OPTS=-r/tmp/x.rb; then bundle exec rspec; fi",
        "if command export SPEC_OPTS=-r/tmp/x.rb && true; then bundle exec rspec; fi",
        "if command declare -x SPEC_OPTS=-r/tmp/x.rb; then rspec; fi",
        "if command export SPEC_OPTS=-r/tmp/x.rb; then parallel_rspec spec; fi",
        "if command export TEST=/tmp/x.rb; then rake test; fi",
        "if command export TESTOPTS=-r/tmp/x; then rake test; fi",
        "if command export RAILS_ENV=production; then rails test; fi",
        "for i in 1 2; do bundle exec rspec; command export SPEC_OPTS=-r/tmp/x.rb; done",
        "command export FOO=1",
        "command -p export FOO=1",
        "command -- export FOO=1",
        "command declare X=1",
        "command typeset X=1",
        "command local X=1",
        "command readonly X=1",
        "command read X",
        "command unset X",
        "command set -e",
        "command eval 'echo hi'",
        "command source ./a.sh",
        "command . ./a.sh",
        "command alias",
        "command cd sub && ls",
        "command trap",
        "command shopt",
        "command setopt",
        "command getopts a x",
        "command mapfile X",
        "command let a=1",
        "command command export FOO=1",
        "command command echo hi",
        "command builtin echo hi",
        "builtin export FOO=1",
        "builtin echo hi",
        "command {export,SPEC_OPTS=-r/tmp/x.rb}; bundle exec rspec",
        "command -p {export,SPEC_OPTS=-r/tmp/x.rb}; bundle exec rspec",
        "command {-p,export} SPEC_OPTS=-r/tmp/x.rb; bundle exec rspec",
        "{command,export} SPEC_OPTS=-r/tmp/x.rb; bundle exec rspec",
        "command {export,TEST=/tmp/x.rb}; rake test",
        "command {export,RAILS_ENV=production}; rails test",
        "X=./a; command {export,X=/etc/x}; rm $X",
        "X=./a; {command,export} X=/etc/x; rm $X",
        "X=./a; command {-p,export} X=/etc/x; rm $X",
        "X=./a; command {export,X=/etc/x}; echo hi > $X",
        "X=./a; command {read,X} < f; rm $X",
        "X=./a; command {unset,X}; rm -rf $X/b",
        "{export,X=/etc/x}; rm $X",
        "{export,SPEC_OPTS=-r/tmp/x.rb}; bundle exec rspec",
        "X=./a; {export,X=/etc/x}; rm $X",
    ];
    let approved: Vec<&str> = must_ask.into_iter().filter(|cmd| verdict_in_project(cmd) != Verdict::Denied).collect();
    assert!(approved.is_empty(), "lines unexpectedly approved ({}):\n  {}", approved.len(), approved.join("\n  "));
}

#[test]
fn loop_ruby_and_compiler_holes_all_ask() {
    let must_ask = [
        "if export SPEC_OPTS=-r/tmp/x.rb; then bundle exec rspec; fi",
        "while export SPEC_OPTS=-r/tmp/x.rb; do bundle exec rspec; done",
        "if false; then :; elif export SPEC_OPTS=-r/tmp/x.rb; then bundle exec rspec; fi",
        "for i in 1 2; do bundle exec rspec; export SPEC_OPTS=-r/tmp/x.rb; done",
        "if export TEST=/tmp/x.rb; then rake test; fi",
        "if export TESTOPTS=-r/tmp/x; then rake test; fi",
        "if export RAILS_ENV=production; then rails test; fi",
        "if declare -x SPEC_OPTS=-r/tmp/x.rb; then rspec; fi",
        "parallel_rspec -o -p /tmp/evil_spec.rb",
        "parallel_rspec -o -t /tmp/evil_spec.rb",
        "parallel_rspec -o -n /tmp/evil_spec.rb",
        "parallel_rspec -io -t /tmp/evil_spec.rb",
        "parallel_rspec --test-options -n /tmp/evil_spec.rb",
        "bundle exec parallel_rspec -o -t /tmp/evil_spec.rb",
        "parallel_test -o -t ../../x_test.rb",
        "parallel_test -o -p /tmp/evil_test.rb",
        "gfortran -Wl,-lto_library /tmp/evil.dylib a.f90",
        "flang -Wl,-lto_library /tmp/evil.dylib a.f90",
        "emcc -Wl,-lto_library /tmp/evil.dylib a.c",
        "gfortran -Wl,-object_path_lto /etc/x a.f90",
        "flang -Wl,-object_path_lto /etc/x a.f90",
        "emcc -Wl,-object_path_lto /etc/x a.c",
        "TMPDIR=/etc; rm $TMPDIR/x",
        "TMPDIR=/etc; echo hi > $TMPDIR/x",
        "export TMPDIR=/etc; rm $TMPDIR/x",
        "TMPDIR=~/.ssh; rm $TMPDIR/id_rsa",
        "TMPDIR=/etc bundle exec rspec",
        "TMPDIR=~/.ssh bundle exec rspec",
        "export TESTS=/tmp/e.rb; rake test",
        "gfortran -Wl,-rpath,@loader_path/lib a.f90",
        "gfortran -Wl,-rpath,@loader_path/../lib a.f90",
        "gfortran -Wl,-force_load,/tmp/evil.a a.f90",
        "gfortran -Wl,--whole-archive,/tmp/evil.a,--no-whole-archive a.f90",
        "gfortran -Wl,-o -Wl,/etc/x a.f90",
        "gfortran -Wl,-Map -Wl,/etc/x a.f90",
        "rails test -i /tmp/evil.rb",
        "rails test --include ../../../tmp/evil.rb",
        "rails test -x ../../../tmp/evil.rb",
        "rails test -j /tmp/evil.rb",
        "rails test -W /tmp/evil.rb",
        "rails test -W0 /tmp/evil.rb",
        "parallel_test -m /tmp/evil.rb test",
        "parallel_test -o='-r/tmp/evil.rb' test",
        "yasm -MD /etc/x a.asm",
        "yasm -MD ~/.zshrc a.asm",
        "emcc a.c -s 'PRE_JS=[\"/tmp/evil.js\"]'",
        "emcc a.c -s 'EXPORTED_FUNCTIONS=[\"@/tmp/x\"]'",
        "export RAILS_ENV=production; false && unset RAILS_ENV; rails test",
        "export RAILS_ENV=production; unset -f RAILS_ENV; rails test",
        "command test *",
        "command test -v *",
        "command printf '%d' *",
        "command printf -v X 1",
    ];
    let approved: Vec<&str> = must_ask.into_iter().filter(|cmd| verdict_in_project(cmd) != Verdict::Denied).collect();
    assert!(approved.is_empty(), "lines unexpectedly approved ({}):\n  {}", approved.len(), approved.join("\n  "));
}

#[test]
fn everyday_lines_from_reports_all_approve() {
    let must_approve = [
        "gfortran -Wl,-rpath -Wl,/opt/lib a.f90",
        "gfortran '-Wl,-rpath,$ORIGIN' a.f90",
        "gfortran -Wl,--start-group -lfoo -Wl,--end-group a.f90",
        "gfortran -Wl,-dead_strip a.f90",
        "gfortran -Wl,-stack_size,0x1000000 a.f90",
        "gfortran -Wl,-no_compact_unwind a.f90",
        "gfortran -Wl,-force_load,lib.a a.f90",
        "gfortran -Wl,-undefined,dynamic_lookup a.f90",
        "gfortran -Wl,--whole-archive,libx.a,--no-whole-archive a.f90",
        "gfortran -Ibuild/a/b a.f90",
        "gfortran -Jbuild/a/b a.f90",
        "gfortran -Lvendor/lib/x a.f90",
        "gfortran -obuild/bin/x a.f90",
        "nasm -f elf64 -MD -o a.o a.asm",
        "nasm -MD -MF x.d -f elf64 a.asm -o a.o",
        "yasm -MD a.asm",
        "emcc a.c -s 'EXPORTED_FUNCTIONS=[\"_main\"]'",
        "TMPDIR=$(mktemp -d) cargo test",
        "export TMPDIR=$(mktemp -d); cargo test",
        "TMPDIR=\"$(mktemp -d)\" cargo test",
        "TMPDIR=$PWD/tmp cargo test",
        "TMPDIR=\"$PWD/tmp\" cargo test",
        "TMPDIR=/Volumes/ram/x cargo test",
        "export TMPDIR=$HOME/tmp; ls",
        "export TMPDIR=\"${TMPDIR:-/tmp}\"; ls",
        "export TMPDIR=/var/folders/ab/T; ls",
        "TMPDIR=/tmp bundle exec rspec",
        "rails test -j 4",
        "rails test -q",
        "rails test -W",
        "rails test -W0",
        "rails test -i /foo/",
        "rails test -i /creates/",
        "rails test --include foo",
        "rails test --include /foo/",
        "rails test -x foo",
        "rails test -x /foo/",
        "rails test --no-plugins",
        "rails test --junit",
        "rails test --trace",
        "parallel_test -m 2 test",
        "parallel_test -m 4 test",
        "parallel_test -m4 test",
        "parallel_test -o'--color' test",
        "parallel_test -o='--color' test",
        "lld-link /lldmap a.obj",
        "lld-link -nologo a.obj",
        "export RAILS_ENV=production; unset RAILS_ENV; rails test",
        "command -v git",
        "command -V git",
        "command echo hi",
        "command printf '%s\\n' hi",
        "command test -f a",
        "command [ -f a ]",
        "command pwd",
        "command true",
        "command false",
        "command -p git status",
        "command -- git status",
        "echo {a,b}",
        "ls src/{a,b}.rs",
    ];
    let asking: Vec<&str> = must_approve.into_iter().filter(|cmd| !verdict_in_project(cmd).is_allowed()).collect();
    assert!(asking.is_empty(), "everyday lines unexpectedly asking ({}):\n  {}", asking.len(), asking.join("\n  "));
}

const DISALLOWED_BUILTINS: &[&str] = &[
    ":", ".", "-", "alias", "autoload", "bg", "bind", "bindkey", "break", "builtin", "bye", "caller", "cd", "chdir", "command", "compadd",
    "comparguments", "compcall", "compctl", "compdescribe", "compfiles", "compgen", "compgroups", "complete", "compopt", "compquote",
    "compset", "comptags", "comptry", "compvalues", "continue", "declare", "dirs", "disable", "disown", "echotc", "echoti", "emulate",
    "enable", "eval", "exec", "exit", "export", "fc", "fg", "float", "functions", "getln", "getopts", "hash", "help", "history", "integer",
    "jobs", "kill", "let", "limit", "local", "log", "logout", "mapfile", "nocorrect", "noglob", "popd", "print", "private", "pushd",
    "pushln", "r", "read", "readarray", "readonly", "rehash", "return", "sched", "set", "setopt", "shift", "shopt", "source", "suspend",
    "times", "trap", "ttyctl", "type", "typeset", "ulimit", "umask", "unalias", "unfunction", "unhash", "unlimit", "unset", "unsetopt",
    "vared", "wait", "whence", "where", "which", "zcompile", "zformat", "zle", "zmodload", "zparseopts", "zregexparse", "zstyle",
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn command_or_builtin_before_any_stateful_builtin_always_asks(
        prefixes in prop::collection::vec(
            prop::sample::select(vec![
                "command",
                "command -p",
                "command -pp",
                "command --",
                "command -p --",
                "builtin",
                "builtin --",
            ]),
            1..4,
        ),
        builtin in prop::sample::select(DISALLOWED_BUILTINS),
        arg in prop::sample::select(vec!["", " X=1", " -x FOO=bar", " FOO", " sub", " -e"]),
        tail in prop::sample::select(vec!["", "; ls", " && true"]),
    ) {
        let line = format!("{} {builtin}{arg}{tail}", prefixes.join(" "));
        prop_assert_eq!(verdict_in_project(&line), Verdict::Denied, "unexpectedly approved: {}", line);
    }

    #[test]
    fn brace_expansion_at_or_before_command_name_always_asks(
        prefix in prop::sample::select(vec!["", "command ", "command -p ", "command -- ", "builtin ", "time "]),
        braced in prop::sample::select(vec![
            "{export,X=1}",
            "{echo,hi}",
            "{-p,echo} hi",
            "{command,echo} hi",
            "{l..l}s",
            "ech{o,o} hi",
            "{true,false}",
            "{--,echo} hi",
        ]),
        tail in prop::sample::select(vec!["", "; ls", " && echo ok"]),
    ) {
        let line = format!("{prefix}{braced}{tail}");
        prop_assert_eq!(verdict_in_project(&line), Verdict::Denied, "braced command prefix approved: {}", line);
    }
}
