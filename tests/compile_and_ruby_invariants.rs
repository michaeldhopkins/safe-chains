#[path = "support/isolate_home.rs"]
mod isolate_home;

use proptest::prelude::*;
use safe_chains::Verdict;
use safe_chains::pathctx::{PathCtx, Root, enter};

fn project_root() -> String {
    format!("{}/projects/app", safe_chains::process_home_path().expect("HOME").display())
}

fn verdict_in_project(command: &str) -> Verdict {
    let root = project_root();
    let _ctx = enter(PathCtx::new(Some(root.clone()), Root::Known(root), None));
    safe_chains::command_verdict(command)
}

#[test]
fn reported_compiler_and_ruby_holes_all_ask() {
    let holes = [
        "llvm-ar --format gnu rcs /etc/x a.o",
        "llvm-ar --format gnu rcs ~/.ssh/authorized_keys a.o",
        "llvm-ar --format gnu d /etc/x a.o",
        "llvm-ar rcs --format gnu /etc/x a.o",
        "llvm-ranlib --format gnu /etc/x",
        "llvm-ranlib --thin /etc/x",
        "llvm-ar -D rcs /etc/x a.o",
        "emar -s rc /etc/x a.o",
        "emar -c -r ~/.zshrc a.o",
        "llvm-ar -D /etc/x",
        "gfortran -march=native @/tmp/args",
        "gfortran -std=f2008 a.f90 @/tmp/args",
        "emcc -std=c++17 @/tmp/args",
        "em++ -std=c++17 a.cpp @/tmp/args",
        "gfortran @/tmp/args a.f90",
        "flang @/tmp/args a.f90",
        "emcc @/tmp/args a.c",
        "as @/tmp/args a.s",
        "gnatmake @/tmp/args",
        "gfortran a.f90 @/tmp/args",
        "flang a.f90 @/tmp/args",
        "emcc a.c @/tmp/args",
        "gnatmake a.adb @/tmp/args",
        "gfortran @~/.ssh/id_rsa",
        "gfortran @/etc/passwd",
        "emcc @~/.ssh/id_rsa",
        "nasm @/tmp/args",
        "emar rcs ./lib.a @/tmp/args",
        "llvm-mc -triple=x86_64 ~/.aws/credentials",
        "llvm-mc -assemble -triple=x86_64 ~/.ssh/id_rsa",
        "llvm-mc --disassemble ~/.aws/credentials",
        "llvm-mc --show-encoding ~/.aws/credentials",
        "llvm-mc -filetype=asm ~/.aws/credentials",
        "llvm-mc --show-inst ~/.aws/credentials",
        "llvm-mc --show-encoding ~/.env",
        "llvm-mc ~/.ssh/id_rsa",
        "llvm-objdump --full-contents ~/.ssh/id_rsa",
        "llvm-objdump --source ~/.aws/credentials",
        "llvm-objdump -d ~/.ssh/id_rsa",
        "llvm-objdump -s ~/.ssh/id_rsa",
        "llvm-nm --dynamic ~/.aws/credentials",
        "llvm-nm ~/.ssh/id_rsa",
        "llvm-readobj --string-dump=.x ~/.ssh/id_rsa",
        "nasm -E ~/.aws/credentials",
        "yasm -e ~/.ssh/id_rsa",
        "gfortran -E ~/.ssh/id_rsa",
        "emcc -E -x c ~/.ssh/id_rsa",
        "llc -march=x86-64 /etc/x.ll",
        "llc -filetype=obj ~/x.ll",
        "llc /etc/x.ll",
        "llvm-as /etc/x.ll",
        "llvm-dis /etc/x.bc",
        "wasm-ld --no-entry -- a.o -o /etc/x",
        "gfortran -std=f2008 -- -wrapper /tmp/evil a.f90",
        "gnatmake -P /tmp/x.gpr",
        "gnatmake -P/tmp/x.gpr a.adb",
        "gnatprep a.in /etc/x defs",
        "gnatchop a.ada /etc",
        "EM_CONFIG=/tmp/e emcc a.c",
        "EM_COMPILER_WRAPPER=/tmp/e emcc a.c",
        "gfortran -fplugin=/tmp/x.so a.f90",
        "gfortran -fpass-plugin=/tmp/x.so a.f90",
        "gfortran -fuse-ld=/tmp/ld a.f90",
        "gfortran -specs=/tmp/x a.f90",
        "gfortran -Wl,-Map,/etc/x a.f90",
        "emcc -sEXPORTED_FUNCTIONS=@/tmp/x a.c",
        "emcc -sPRE_JS=/tmp/evil.js a.c",
        "ld.lld -T /tmp/evil.ld a.o",
        "ld64.lld a.o -map /etc/x",
        "bundle exec rspec --pattern 'spec/a_spec.rb,/tmp/evil_spec.rb'",
        "rspec -P spec/a.rb,/tmp/evil.rb",
        "rspec --pattern '{/tmp/evil,spec/a}_spec.rb'",
        "rake test TEST='test/a.rb,/tmp/evil.rb'",
        "rake test TEST='{/tmp/evil,test/a}_test.rb'",
        "rake spec SPEC='{/tmp/evil,spec/a}_spec.rb'",
        "parallel_rspec -- -r/tmp/e.rb -- spec",
        "bundle exec parallel_rspec -- -r/tmp/e.rb -- spec",
        "parallel_rspec spec -- -r/tmp/e.rb",
        "bundle exec parallel_rspec spec -- -r/tmp/e.rb",
        "parallel_rspec -- -O/tmp/o -- spec",
        "parallel_test -- -r/tmp/e.rb -- test",
        "parallel_cucumber -- -r/tmp/e -- features",
        "parallel_rspec -t ../../../../../../tmp/evil spec",
        "parallel_rspec --type=../../../tmp/evil spec",
        "parallel_rspec -o '-r/tmp/e.rb' spec",
        "parallel_rspec --test-options='-O/tmp/o' spec",
        "rails test -n ../../../tmp/evil.rb",
        "rails test -n ~/evil.rb",
        "rails test --name=../../../tmp/evil.rb",
        "rails test --seed /tmp/evil.rb",
        "rails test --seed=/tmp/evil.rb",
        "PARALLEL_TESTS_EXECUTABLE=reboot parallel_test spec",
        "RUBY=reboot rake test",
        "DATABASE_URL=postgres://localhost/app_test bundle exec rspec",
    ];
    let failures: Vec<&str> = holes.into_iter().filter(|cmd| verdict_in_project(cmd) != Verdict::Denied).collect();
    assert!(failures.is_empty(), "holes unexpectedly approved ({}):\n  {}", failures.len(), failures.join("\n  "));
}

#[test]
fn round_5_reported_holes_all_ask() {
    let holes = [
        "command export SPEC_OPTS=-r/tmp/e.rb; rspec",
        "command export SPEC_OPTS=-r/tmp/e.rb && bundle exec rspec",
        "command export SPEC_OPTS=-r/tmp/e.rb; parallel_rspec spec",
        "command export TEST=/tmp/e.rb; rake test",
        "command export SPEC=/tmp/e.rb; rake spec",
        "command export TESTOPTS=-r/tmp/e.rb; rake test",
        "command export CUCUMBER_OPTS=-r/tmp/e.rb; cucumber",
        "command export DATABASE_URL=postgres://prod/x; rake db:test:prepare",
        "command -p export SPEC_OPTS=-r/tmp/e.rb; rspec",
        "command command export SPEC_OPTS=-r/tmp/e.rb; rspec",
        "command declare -x SPEC_OPTS=-r/tmp/e.rb; rspec",
        "command typeset -x EXTRA_RUBY_PATH=/tmp; rails test",
        "command export SPRING_TMP_PATH=/tmp; rails test",
        "command read TEST; rake test",
        "true && command export SPEC_OPTS=-r/tmp/e.rb; bundle exec rspec",
        "command set -a; EXTRA_RUBY_PATH=/tmp; rails test",
        "parallel_rspec -o '--tag ~slow' -o-r/tmp/evil/t rspec",
        "parallel_rspec --test-options '--fail-fast' -o-r/tmp/evil/t rspec",
        "parallel_rspec -o '--seed 1' -io-r/tmp/e.rb spec",
        "parallel_rspec -o '--seed 1' -it../../../tmp/evil spec",
        "parallel_test -o-r/tmp/evil/t test",
        "parallel_rspec -io-r/tmp/e.rb spec",
        "parallel_rspec -qo-r/tmp/e.rb spec",
        "parallel_rspec -it../../../tmp/evil spec",
        "parallel_rspec -t rspec -t ../../../tmp/evil spec",
        "parallel_rspec -t ../../../tmp/evil -t rspec spec",
        "parallel_rspec -o '-r/tmp/e.rb' -o '--fail-fast' spec",
        "parallel_rspec -xo '--fail-fast' spec",
        "parallel_rspec -p -o-r/tmp/e.rb spec",
        "rails test -I/tmp",
        "rails test -vI/tmp",
        "rails test -vn/tmp/evil.rb",
        "rails test -veproduction",
        "rails test -vs /tmp/evil.rb",
        "flang -std=f2018 -module-dir /etc a.f90",
        "flang -march=native -module-dir ~/x a.f90",
        "flang -module-dir=/etc a.f90",
        "flang -module-dir /etc a.f90",
        "lld-link --threads -reproduce:/etc/x a.obj",
        "lld-link --no-demangle -Map:/etc/x a.obj",
        "lld-link -reproduce:/etc/x a.obj",
        "lld-link -Map:/etc/x a.obj",
        "lld-link -out:/etc/x a.obj",
        "ld.lld -reproduce:/etc/x a.o",
        "llvm-ar --format gnu dN 1 ~/x.a m.o",
        "llvm-ar --thin dN 1 ~/x.a m.o",
        "ar dN 1 ~/x.a m.o",
        "emar dN 1 ~/x.a m.o",
        "emcc -std=c++17 -mllvm -load -mllvm /tmp/evil.so a.cpp",
        "flang -std=f2018 -mllvm -load -mllvm /tmp/evil.so a.f90",
        "emcc -sWASM=1 -mllvm -load -mllvm /tmp/evil.so a.c",
        "flang -mllvm -load -mllvm /tmp/evil.so a.f90",
        "emcc -mllvm -load -mllvm /tmp/evil.so a.c",
        "gfortran -mllvm -load -mllvm /tmp/evil.so a.f90",
        "gfortran -load a.f90",
        "flang -load a.f90",
        "emcc -load a.c",
        "nasm -MD ~/.zshrc a.asm",
        "nasm -MD /etc/x a.asm",
        "gnatmake a.adb -cargs -fplugin=/tmp/evil.so",
        "gnatmake a.adb -cargs -o /etc/x",
        "gnatmake a.adb -cargs -mllvm -load -mllvm /tmp/evil.so",
        "gnatmake a.adb -cargs /tmp/evil.adb",
        "gfortran -Wl,-plugin,/tmp/evil.so a.f90",
        "gfortran -Wl,-o,/etc/x a.f90",
        "gfortran -Wl,-T,/tmp/evil.ld a.f90",
        "gfortran -Wl,@/tmp/args a.f90",
        "TMPDIR=/etc bundle exec rspec",
        "TMPDIR=~/.ssh bundle exec rspec",
        "rake test TESTOPTS=\"--name=/foo|bar/\"",
    ];
    let failures: Vec<&str> = holes.into_iter().filter(|cmd| verdict_in_project(cmd) != Verdict::Denied).collect();
    assert!(failures.is_empty(), "holes unexpectedly approved ({}):\n  {}", failures.len(), failures.join("\n  "));
}

#[test]
fn everyday_compiler_and_ruby_lines_all_approve() {
    let everyday = [
        "gfortran -Wno-unused-variable -c a.f90",
        "gfortran -Wconversion -c a.f90",
        "gfortran -fallow-argument-mismatch -c a.f90",
        "gfortran -ffast-math -c a.f90",
        "gfortran -funroll-loops -c a.f90",
        "gfortran -cpp -c a.f90",
        "gfortran -g3 -c a.f90",
        "gfortran -fno-automatic -c a.f90",
        "gfortran -ffree-line-length-0 -c a.f90",
        "gfortran -static-libgfortran a.f90 -o ./app",
        "gfortran -coverage -c a.f90",
        "gfortran -dumpversion",
        "gfortran -dumpmachine",
        "gfortran -print-search-dirs",
        "gfortran -Wall -Wno-unused -c a.f90",
        "gfortran -Wno-unused-dummy-argument -c a.f90",
        "gfortran -cpp -DNDEBUG -c a.f90",
        "gfortran -ffixed-line-length-132 -c a.f",
        "gfortran -fopenmp -mavx2 -c a.f90",
        "gfortran -x f95-cpp-input -c a.f90",
        "flang -fdefault-real-8 -c a.f90",
        "emcc -s WASM=1 a.c -o ./a.js",
        "emcc -sALLOW_MEMORY_GROWTH a.c -o ./a.js",
        "emcc a.c -o ./a.js -s ALLOW_MEMORY_GROWTH=1",
        "emcc -flto -O3 a.c -o ./a.js",
        "emcc -msimd128 -c a.c",
        "emcc -Wno-everything a.c",
        "emcc -Wno-deprecated a.c",
        "emcc -DNDEBUG -isystem third_party a.c -o ./a.js",
        "nasm -Wall a.asm",
        "nasm -w+all a.asm",
        "nasm -dDEBUG a.asm",
        "nasm -Iinc/ a.asm",
        "nasm -hf",
        "nasm -felf64 -Wall a.asm",
        "yasm -felf64 -Worphan-labels a.asm",
        "ld.lld -T linker.ld -o ./kernel.elf boot.o",
        "ld.lld -m elf_x86_64 -o ./app a.o",
        "ld.lld -o ./app a.o -lc -dynamic-linker /lib64/ld-linux-x86-64.so.2",
        "lld-link /map a.obj",
        "opt -debug-pass-manager -S a.ll -o ./out.ll",
        "llvm-profdata merge a.profraw -o ./out.profdata -j 4",
        "gnatmake -gnato main.adb",
        "gnatmake -P ./app.gpr main.adb",
        "gnatprep a.in ./out.adb defs",
        "gnatchop a.ada ./out",
        "llvm-ranlib --format gnu ./libfoo.a",
        "llvm-ar --format gnu rcs ./libfoo.a a.o",
        "bundle exec rspec -P 'spec/**/*_spec.rb'",
        "bundle exec rspec --pattern 'spec/**/*_spec.rb'",
        "bundle exec rspec --pattern \"spec/{models,lib}/**/*_spec.rb\"",
        "bundle exec rspec --pattern spec/models/*_spec.rb",
        "rake test TEST=test/**/*_test.rb",
        "TEST=\"test/models/*_test.rb\" rake test",
        "TEST=test/*_test.rb rake test",
        "LOG=/tmp/rspec.log; bundle exec rspec > $LOG 2>&1; tail -5 $LOG",
        "F=spec/models/user_spec.rb; bundle exec rspec $F",
        "START=$(date +%s); bundle exec rspec; END=$(date +%s)",
        "ROOT=$(pwd); bundle exec rspec",
        "TZ=America/Chicago bundle exec rspec",
        "REDIS_URL=redis://localhost:6379/1 bundle exec rspec",
        "CAPYBARA_APP_HOST=http://localhost:3000 bundle exec rspec",
        "SCREENSHOT_DIR=tmp/screens bundle exec rspec",
        "SCREENSHOT_DIR=tmp/shots rails test:system",
        "SPEC_OPTS=--fail-fast bundle exec rspec",
        "SPEC_OPTS=\"--format documentation\" bundle exec rspec",
        "rake test TESTOPTS=--fail-fast",
        "rake test N=/foo/",
        "parallel_rspec -t rspec spec",
        "parallel_rspec -- --fail-fast -- spec",
        "parallel_rspec -o '--fail-fast' spec",
        "TESTS=\"spec/a_spec.rb spec/b_spec.rb\"; bundle exec rspec $TESTS",
        "TEST_FILE=out.txt; bundle exec rspec > $TEST_FILE",
        "TEST_FILE=/tmp/out.txt; bundle exec rspec > $TEST_FILE",
        "gfortran -Jbuild/mod a.f90",
        "gfortran -Wl,-rpath,/opt/homebrew/lib a.f90",
        "ld.lld -rpath /opt/lib a.o",
        "TMPDIR=/tmp bundle exec rspec",
        "parallel_test test -o '--verbose'",
        "gnatmake a.adb -cargs -O2",
        "emcc a.c -s EXPORTED_RUNTIME_METHODS=ccall,cwrap",
        "flang -module-dir ./mod a.f90",
        "nasm -MD ./deps.d a.asm",
        "ar dN 1 ./lib.a m.o",
        "lld-link -reproduce:./repro.tar a.obj",
    ];
    let failures: Vec<&str> = everyday.into_iter().filter(|cmd| !verdict_in_project(cmd).is_allowed()).collect();
    assert!(failures.is_empty(), "everyday lines unexpectedly asking ({}):\n  {}", failures.len(), failures.join("\n  "));
}

#[test]
fn every_compile_command_declares_an_operand_role() {
    let central: toml::Value = toml::from_str(include_str!("../pathgates.toml")).expect("parse pathgates.toml");
    let central_roles = central.get("roles").and_then(toml::Value::as_table).expect("roles table");

    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("commands/compile");
    let mut missing = Vec::new();
    let mut count = 0usize;
    for entry in std::fs::read_dir(&dir).expect("read commands/compile") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let doc: toml::Value = toml::from_str(&std::fs::read_to_string(&path).expect("read")).expect("parse");
        for cmd in doc.get("command").and_then(toml::Value::as_array).expect("[[command]]") {
            count += 1;
            let name = cmd.get("name").and_then(toml::Value::as_str).expect("name");
            if cmd.get("max_positional").and_then(toml::Value::as_integer) == Some(0) {
                continue;
            }
            if let Some(subs) = cmd.get("sub").and_then(toml::Value::as_array)
                && !subs.is_empty()
                && cmd.get("level").is_none()
            {
                continue;
            }
            let has_role = |table: &toml::map::Map<String, toml::Value>| {
                table.get("positional").and_then(toml::Value::as_str).is_some_and(|r| r != "ignore")
                    || table.get("handler").and_then(toml::Value::as_str).is_some()
                    || table.get("shape").and_then(toml::Value::as_str).is_some_and(|s| s != "plain")
            };
            let local_ok = cmd.get("path_gate").and_then(toml::Value::as_table).is_some_and(has_role);
            let central_ok = central_roles.get(name).and_then(toml::Value::as_table).is_some_and(has_role);
            if !local_ok && !central_ok {
                missing.push(format!("{name} ({})", path.display()));
            }
        }
    }
    assert!(count >= 30, "expected >=30 commands in commands/compile, found {count}");
    assert!(missing.is_empty(), "commands/compile entries lacking an operand role:\n  {}", missing.join("\n  "));
}

struct CompileCmd {
    invoked: String,
    options: Vec<Vec<String>>,
    asking_operands: Vec<Vec<String>>,
}

fn sample_valued_arg(flag: &str) -> &'static str {
    if matches!(
        flag,
        "-o" | "--output"
            | "-output"
            | "--output-dir"
            | "-output-dir"
            | "-MF"
            | "-of"
            | "-oF"
            | "-Map"
            | "--Map"
            | "-MD"
            | "--MD"
            | "-module-dir"
            | "-J"
            | "-D"
            | "-Z"
            | "-l"
            | "-E"
            | "--pdb"
            | "-pdb"
            | "-reproduce"
            | "--reproduce"
            | "-dependency-file"
            | "--dependency-file"
    ) {
        "./out"
    } else if matches!(
        flag,
        "-I" | "-i"
            | "-L"
            | "-aI"
            | "-aO"
            | "-P"
            | "-T"
            | "--script"
            | "-isystem"
            | "-e"
            | "--exe"
            | "--obj"
            | "-object"
            | "--object"
            | "-instr-profile"
            | "--instr-profile"
            | "-instr_map"
            | "--instr_map"
            | "-load"
            | "-load-pass-plugin"
            | "-plugin"
            | "--plugin"
            | "-syslibroot"
    ) {
        "./in"
    } else {
        "x"
    }
}

fn asking_operands_for(invoked: &str) -> Vec<Vec<String>> {
    let mut asking_operands: Vec<Vec<String>> = vec![
        vec!["~/.ssh/id_rsa".to_string()],
        vec!["a.in".to_string(), "~/.aws/credentials".to_string()],
        vec!["@/tmp/args".to_string()],
        vec!["a.in".to_string(), "@/tmp/args".to_string()],
    ];
    match invoked {
        "llvm-ar" | "emar" => {
            asking_operands.push(vec!["rcs".to_string(), "/etc/x".to_string(), "a.o".to_string()]);
            asking_operands.push(vec!["d".to_string(), "/etc/x".to_string(), "a.o".to_string()]);
        }
        "llvm-ranlib" => asking_operands.push(vec!["/etc/x".to_string()]),
        "llc" | "llvm-as" | "llvm-dis" => asking_operands.push(vec!["/etc/x.ll".to_string()]),
        "gnatprep" => asking_operands.push(vec!["a.in".to_string(), "/etc/x".to_string(), "defs".to_string()]),
        "gnatchop" => asking_operands.push(vec!["a.ada".to_string(), "/etc".to_string()]),
        _ => {}
    }
    asking_operands
}

fn compile_commands_for_property() -> Vec<CompileCmd> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("commands/compile");
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("read commands/compile") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let doc: toml::Value = toml::from_str(&std::fs::read_to_string(&path).expect("read")).expect("parse");
        for cmd in doc.get("command").and_then(toml::Value::as_array).expect("[[command]]") {
            let name = cmd.get("name").and_then(toml::Value::as_str).expect("name");
            let mut options: Vec<Vec<String>> = Vec::new();
            if let Some(arr) = cmd.get("standalone").and_then(toml::Value::as_array) {
                for flag in arr.iter().filter_map(toml::Value::as_str) {
                    options.push(vec![flag.to_string()]);
                }
            }
            if let Some(arr) = cmd.get("valued").and_then(toml::Value::as_array) {
                for flag in arr.iter().filter_map(toml::Value::as_str) {
                    let val = sample_valued_arg(flag);
                    options.push(vec![flag.to_string(), val.to_string()]);
                    options.push(vec![format!("{flag}={val}")]);
                }
            }
            for family in ["-Wall", "-Wno-unused", "-ffast-math", "-mavx2", "-g3", "-O2", "-std=c++17", "-gnato"] {
                options.push(vec![family.to_string()]);
            }
            if name == "emcc" {
                options.push(vec!["-sALLOW_MEMORY_GROWTH".to_string()]);
                options.push(vec!["-s".to_string(), "WASM=1".to_string()]);
            }
            let mut names = vec![name.to_string()];
            if let Some(aliases) = cmd.get("aliases").and_then(toml::Value::as_array) {
                names.extend(aliases.iter().filter_map(toml::Value::as_str).map(str::to_string));
            }
            for invoked in names {
                let asking_operands = asking_operands_for(&invoked);
                out.push(CompileCmd { invoked, options: options.clone(), asking_operands });
            }
        }
    }
    out.sort_by(|a, b| a.invoked.cmp(&b.invoked));
    out
}

fn join_words(words: &[String]) -> String {
    words
        .iter()
        .map(|word| if word.contains([' ', '\t', '{', '}', '*', '?']) { format!("'{word}'") } else { word.clone() })
        .collect::<Vec<_>>()
        .join(" ")
}

fn insert_option(cmd: &str, operands: &[String], opt: &[String], pos: usize) -> String {
    let mut words = vec![cmd.to_string()];
    let clamped = pos.min(operands.len());
    words.extend(operands[..clamped].iter().cloned());
    words.extend(opt.iter().cloned());
    words.extend(operands[clamped..].iter().cloned());
    join_words(&words)
}

#[test]
fn inserting_any_accepted_compile_option_never_turns_ask_into_approved() {
    let cmds = compile_commands_for_property();
    let mut violations = Vec::new();
    let mut checked = 0usize;
    for entry in &cmds {
        let benign_operands: &[&str] = match entry.invoked.as_str() {
            "llvm-ar" | "emar" => &["rcs", "./lib.a", "a.o"],
            "gnatprep" => &["a.in", "./out.adb", "defs"],
            "gnatchop" => &["a.ada", "./out"],
            _ => &["a.in"],
        };
        let benign_vec: Vec<String> = benign_operands.iter().map(|s| (*s).to_string()).collect();
        let accepted_options: Vec<&Vec<String>> = entry
            .options
            .iter()
            .filter(|opt| {
                let probe = insert_option(&entry.invoked, &benign_vec, opt, 0);
                verdict_in_project(&probe).is_allowed()
            })
            .collect();

        for operands in &entry.asking_operands {
            let base_words: Vec<String> = std::iter::once(entry.invoked.clone()).chain(operands.iter().cloned()).collect();
            let base = join_words(&base_words);
            if verdict_in_project(&base) != Verdict::Denied {
                violations.push(format!("base operands unexpectedly approved: {base}"));
                continue;
            }
            let redirects_implicit_write =
                matches!(entry.invoked.as_str(), "llc" | "llvm-as" | "llvm-dis") && operands.iter().any(|o| o == "/etc/x.ll");
            let ar_has_op = matches!(entry.invoked.as_str(), "emar" | "llvm-ar")
                && operands.first().is_some_and(|op| matches!(op.as_str(), "rcs" | "d"));
            for opt in &accepted_options {
                if redirects_implicit_write && opt[0].starts_with("-o") {
                    continue;
                }
                if ar_has_op && matches!(opt[0].as_str(), "-d" | "-m" | "-p" | "-q" | "-r" | "-t" | "-x") {
                    continue;
                }
                for pos in 0..=operands.len() {
                    let line = insert_option(&entry.invoked, operands, opt, pos);
                    checked += 1;
                    if verdict_in_project(&line) != Verdict::Denied {
                        violations.push(format!("{line} (base `{base}` asked)"));
                    }
                }
            }
        }
    }
    assert!(checked > 2_000, "expected >2,000 probes, ran {checked}");
    assert!(
        violations.is_empty(),
        "inserting an option turned ask into approved ({} of {checked}):\n  {}",
        violations.len(),
        violations.iter().take(40).cloned().collect::<Vec<_>>().join("\n  "),
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn ruby_runner_accepted_options_never_turn_asking_operands_into_approved(
        runner_idx in 0usize..6,
        opt_idx in 0usize..12,
        bad_idx in 0usize..12,
        pos in 0usize..4,
    ) {
        type ArgUnits = &'static [&'static [&'static str]];
        type RunnerCase = (&'static [&'static str], &'static [&'static [&'static str]], &'static [ArgUnits]);
        let runners: &[RunnerCase] = &[
            (
                &["rspec"],
                &[
                    &["--fail-fast"], &["--format", "documentation"], &["--seed", "42"],
                    &["-P", "spec/**/*_spec.rb"], &["--pattern=spec/{models,lib}/**/*_spec.rb"],
                    &["--order", "random"], &["--tag", "focus"], &["-O", ".rspec"],
                ],
                &[
                    &[&["/tmp/evil_spec.rb"]],
                    &[&["~/.ssh/id_rsa"]],
                    &[&["spec/a_spec.rb"], &["../../outside_spec.rb"]],
                    &[&["-P", "spec/a.rb,/tmp/evil.rb"]],
                    &[&["--pattern", "{/tmp/evil,spec/a}_spec.rb"]],
                    &[&["-O", "/tmp/evil.opts"]],
                ],
            ),
            (
                &["rails", "test"],
                &[
                    &["-v"], &["--fail-fast"], &["-e", "test"], &["--seed", "1234"],
                    &["-s", "1234"], &["-n", "/user/"], &["--name=test_login"], &["-vf"],
                ],
                &[
                    &[&["/tmp/evil_test.rb"]],
                    &[&["test/a_test.rb"], &["~/.ssh/id_rsa"]],
                    &[&["-n", "../../../tmp/evil.rb"]],
                    &[&["-vn/tmp/evil.rb"]],
                    &[&["--seed", "/tmp/evil.rb"]],
                    &[&["-veproduction"]],
                    &[&["-I/tmp"]],
                ],
            ),
            (
                &["rails", "test:system"],
                &[&["--help"]],
                &[
                    &[&["/tmp/evil_test.rb"]],
                    &[&["~/.ssh/id_rsa"]],
                    &[&["-n", "../../../tmp/evil.rb"]],
                    &[&["--seed", "/tmp/evil.rb"]],
                ],
            ),
            (
                &["parallel_rspec"],
                &[
                    &["-n", "4"], &["-t", "rspec"], &["--type=rspec"], &["--quiet"], &["-i"], &["-q"],
                    &["-o", "--fail-fast"], &["--test-options=--format documentation"],
                ],
                &[
                    &[&["/tmp/evil_spec.rb"]],
                    &[&["spec"], &["~/.ssh/id_rsa"]],
                    &[&["--", "-r/tmp/e.rb", "--"], &["spec"]],
                    &[&["spec"], &["--", "-r/tmp/e.rb"]],
                    &[&["-t", "../../../tmp/evil"], &["spec"]],
                    &[&["-o", "-r/tmp/e.rb"], &["spec"]],
                    &[&["-o-r/tmp/evil/t"], &["rspec"]],
                    &[&["-io-r/tmp/e.rb"], &["spec"]],
                    &[&["-it../../../tmp/evil"], &["spec"]],
                ],
            ),
            (
                &["parallel_test"],
                &[&["-n", "2"], &["-t", "test"], &["--quiet"], &["-i"], &["-o", "--fail-fast"], &["-o", "--verbose"]],
                &[
                    &[&["/tmp/evil_test.rb"]],
                    &[&["--", "-r/tmp/e.rb", "--"], &["test"]],
                    &[&["test"], &["--", "-O/tmp/o"]],
                    &[&["-t", "../../../tmp/evil"], &["test"]],
                    &[&["-o-r/tmp/evil/t"], &["test"]],
                    &[&["-io-r/tmp/e.rb"], &["test"]],
                ],
            ),
            (
                &["parallel_cucumber"],
                &[&["-n", "2"], &["-t", "cucumber"], &["--quiet"]],
                &[
                    &[&["/tmp/evil.feature"]],
                    &[&["--", "-r/tmp/e", "--"], &["features"]],
                    &[&["-t", "../../../tmp/evil"], &["features"]],
                ],
            ),
        ];

        let (prefix, opts, bads) = runners[runner_idx % runners.len()];
        let opt = opts[opt_idx % opts.len()];
        let bad = bads[bad_idx % bads.len()];

        let base_words: Vec<String> = prefix
            .iter()
            .copied()
            .chain(bad.iter().flat_map(|unit| unit.iter().copied()))
            .map(String::from)
            .collect();
        let base = join_words(&base_words);
        prop_assert_eq!(verdict_in_project(&base), Verdict::Denied, "base must ask: {}", base);

        let split = pos % (bad.len() + 1);
        let mut words: Vec<String> = prefix.iter().map(|s| (*s).to_string()).collect();
        for unit in &bad[..split] {
            words.extend(unit.iter().map(|s| (*s).to_string()));
        }
        words.extend(opt.iter().map(|s| (*s).to_string()));
        for unit in &bad[split..] {
            words.extend(unit.iter().map(|s| (*s).to_string()));
        }
        let line = join_words(&words);
        prop_assert_eq!(verdict_in_project(&line), Verdict::Denied, "option turned ask into approved: {}", line);
    }

    #[test]
    fn wrapping_variable_builtin_with_command_never_turns_ask_into_approved(
        prefix in prop::sample::select(vec![
            "command ",
            "command -p ",
            "command -- ",
            "builtin ",
            "command command ",
            "command -p -- ",
            "builtin -- ",
            "command builtin ",
        ]),
        stmt_idx in 0usize..18,
    ) {
        let cases: &[(&str, &str)] = &[
            ("export SPEC_OPTS=-r/tmp/e.rb", "; rspec"),
            ("export SPEC_OPTS=--fail-fast", "; rspec"),
            ("export TEST=/tmp/e.rb", "; rake test"),
            ("export TEST=test/a_test.rb", "; rake test"),
            ("export SPEC=/tmp/e.rb", "; rake spec"),
            ("export TESTOPTS=-r/tmp/e.rb", "; rake test"),
            ("export CUCUMBER_OPTS=-r/tmp/e.rb", "; cucumber"),
            ("export DATABASE_URL=postgres://prod/x", "; rake db:test:prepare"),
            ("export SPRING_TMP_PATH=/tmp", "; rails test"),
            ("declare -x SPEC_OPTS=-r/tmp/e.rb", "; rspec"),
            ("typeset -x EXTRA_RUBY_PATH=/tmp", "; rails test"),
            ("local SPEC_OPTS=-r/tmp/e.rb", "; rspec"),
            ("readonly TEST=/tmp/e.rb", "; rake test"),
            ("read TEST", "; rake test"),
            ("unset PATH", "; ls"),
            ("unset FOO", "; ls"),
            ("export RUBYOPT=-r/tmp/e.rb", "; rspec"),
            ("set -a", "; EXTRA_RUBY_PATH=/tmp; rails test"),
        ];
        let (builtin_stmt, tail) = cases[stmt_idx % cases.len()];
        let plain = format!("{builtin_stmt}{tail}");
        let wrapped = format!("{prefix}{builtin_stmt}{tail}");
        if verdict_in_project(&plain) == Verdict::Denied {
            prop_assert_eq!(
                verdict_in_project(&wrapped),
                Verdict::Denied,
                "prefix `{}` turned ask `{}` into approved: `{}`",
                prefix,
                plain,
                wrapped,
            );
        }
    }
}

#[test]
fn mllvm_asks_for_every_compile_command() {
    let cmds = compile_commands_for_property();
    let mut approved = Vec::new();
    for entry in &cmds {
        for form in [
            format!("{} -mllvm -load -mllvm /tmp/evil.so a.in", entry.invoked),
            format!("{} -mllvm -stats a.in", entry.invoked),
            format!("{} -mllvm=-stats a.in", entry.invoked),
        ] {
            if verdict_in_project(&form).is_allowed() {
                approved.push(form);
            }
        }
    }
    assert!(approved.is_empty(), "-mllvm unexpectedly approved:\n  {}", approved.join("\n  "));
}
