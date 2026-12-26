#[path = "support/isolate_home.rs"]
mod isolate_home;

use proptest::prelude::*;
use safe_chains::pathctx::{PathCtx, enter};
use safe_chains::{SafetyLevel, Verdict};

fn in_project(cmd: &str) -> Verdict {
    let root = format!("{}/projects/app", safe_chains::process_home_path().expect("HOME").display());
    let _ctx = enter(PathCtx::new(Some(root.clone()), safe_chains::pathctx::Root::Known(root), None));
    safe_chains::command_verdict(cmd)
}

#[test]
fn opt_and_compile_output_flags_deny_outside_writes_and_allow_project_writes() {
    let denied = [
        "opt a.bc -o ~/.zshrc",
        "opt /tmp/evil.bc -o ~/.zshrc",
        "opt -S a.bc -o /etc/x",
        "opt -o~/.zshrc a.bc",
        "opt -o /etc/x a.bc",
        "emcc a.c -o ~/.zshrc",
        "em++ a.cpp -o ~/.zshrc",
        "emcc -MF ~/.zshrc a.c",
        "flang a.f90 -o ~/.zshrc",
        "flang-new a.f90 -o ~/.zshrc",
        "flang -J /etc a.f90",
        "flang -MF ~/.zshrc a.f90",
        "gfortran a.f90 -o ~/.zshrc",
        "gfortran -J /etc a.f90",
        "gfortran -MF ~/.zshrc a.f90",
        "gnatmake a.adb -o ~/.zshrc",
        "gnatmake -D /etc a.adb",
        "gnatpp -of ~/.zshrc a.adb",
        "gnatpp -oF ~/.zshrc a.adb",
        "llc a.bc -o ~/.zshrc",
        "lld a.o -o ~/.zshrc",
        "ld.lld a.o -o ~/.zshrc",
        "ld64.lld a.o -o ~/.zshrc",
        "wasm-ld a.o -o ~/.zshrc",
        "ld.lld -Map ~/.zshrc a.o",
        "ld.lld -dependency-file ~/.zshrc a.o",
        "ld.lld -reproduce ~/.zshrc a.o",
        "ld.lld --reproduce ~/.zshrc a.o",
        "ld.lld -plugin /tmp/evil.so a.o",
        "ld.lld --plugin /tmp/evil.so a.o",
        "llvm-as a.ll -o ~/.zshrc",
        "llvm-cov show -o ~/.zshrc a",
        "llvm-cov show -output-dir ~/.zshrc a",
        "llvm-cov show --output-dir ~/.zshrc a",
        "llvm-dis a.bc -o ~/.zshrc",
        "llvm-dwp a.dwo -o ~/.zshrc",
        "llvm-libtool-darwin a.o -o ~/.zshrc",
        "llvm-link a.bc -o ~/.zshrc",
        "llvm-mc a.s -o ~/.zshrc",
        "llvm-pdbutil yaml2pdb -pdb=~/.zshrc a.yaml",
        "llvm-pdbutil yaml2pdb --pdb=~/.zshrc a.yaml",
        "llvm-pdbutil yaml2pdb -o ~/.zshrc a.yaml",
        "llvm-profdata merge a.profraw -o ~/.zshrc",
        "llvm-profdata merge a.profraw -output ~/.zshrc",
        "llvm-profdata merge a.profraw --output ~/.zshrc",
        "llvm-strip -o ~/.zshrc a.o",
        "llvm-xray convert -o ~/.zshrc a",
        "llvm-xray convert -output ~/.zshrc a",
        "llvm-xray convert --output ~/.zshrc a",
        "nasm a.asm -o ~/.zshrc",
        "nasm -l ~/.zshrc a.asm",
        "nasm -Z ~/.zshrc a.asm",
        "nasm -MF ~/.zshrc a.asm",
        "yasm a.asm -o ~/.zshrc",
        "yasm -l ~/.zshrc a.asm",
        "yasm -E ~/.zshrc a.asm",
    ];
    for cmd in denied {
        assert_eq!(in_project(cmd), Verdict::Denied, "must deny outside write: {cmd}");
    }

    let allowed = [
        ("opt -S a.bc -o ./out.ll", SafetyLevel::SafeWrite),
        ("emcc a.c -o ./out.js", SafetyLevel::SafeWrite),
        ("flang a.f90 -o ./out.o", SafetyLevel::SafeWrite),
        ("gfortran a.f90 -o ./out.o", SafetyLevel::SafeWrite),
        ("gnatmake a.adb -o ./out", SafetyLevel::SafeWrite),
        ("llc a.bc -o ./out.s", SafetyLevel::SafeWrite),
        ("ld.lld a.o -o ./out", SafetyLevel::SafeWrite),
        ("llvm-as a.ll -o ./out.bc", SafetyLevel::SafeWrite),
        ("llvm-cov show -o ./cov a", SafetyLevel::SafeWrite),
        ("llvm-dis a.bc -o ./out.ll", SafetyLevel::SafeWrite),
        ("llvm-dwp a.dwo -o ./out.dwp", SafetyLevel::SafeWrite),
        ("llvm-libtool-darwin a.o -o ./liba.a", SafetyLevel::SafeWrite),
        ("llvm-link a.bc -o ./out.bc", SafetyLevel::SafeWrite),
        ("llvm-mc a.s -o ./out.o", SafetyLevel::SafeWrite),
        ("llvm-profdata merge a.profraw -o ./out.profdata", SafetyLevel::SafeWrite),
        ("llvm-strip -o ./out.o a.o", SafetyLevel::SafeWrite),
        ("llvm-xray convert -o ./out a", SafetyLevel::SafeWrite),
        ("nasm a.asm -o ./out.o", SafetyLevel::SafeWrite),
        ("yasm a.asm -o ./out.o", SafetyLevel::SafeWrite),
    ];
    for (cmd, expected) in allowed {
        assert_eq!(in_project(cmd), Verdict::Allowed(expected), "project write should work: {cmd}");
    }
}

#[test]
fn every_compile_command_that_accepts_dash_o_gates_outside_writes() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("commands/compile");
    for entry in std::fs::read_dir(&dir).expect("read commands/compile") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let doc: toml::Value = toml::from_str(&std::fs::read_to_string(&path).expect("read toml")).expect("parse toml");
        let cmds = doc.get("command").and_then(toml::Value::as_array).expect("[[command]]");
        for cmd in cmds {
            let name = cmd.get("name").and_then(toml::Value::as_str).expect("name");
            let level = cmd.get("level").and_then(toml::Value::as_str).unwrap_or("");
            if level != "SafeWrite" && !matches!(name, "llvm-xray" | "llvm-pdbutil") {
                continue;
            }
            if matches!(name, "emar" | "llvm-ar" | "llvm-objcopy") {
                continue;
            }
            for probe in [format!("{name} a.in -o ~/.zshrc"), format!("{name} -o /etc/x a.in"), format!("{name} -o~/.zshrc a.in")] {
                assert_eq!(in_project(&probe), Verdict::Denied, "ungated -o in {}: `{probe}`", path.display());
            }
        }
    }
}

#[test]
fn no_compile_toml_tolerates_unknown_options() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("commands/compile");
    let mut bad = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("read commands/compile") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let doc: toml::Value = toml::from_str(&std::fs::read_to_string(&path).expect("read toml")).expect("parse toml");
        let cmds = doc.get("command").and_then(toml::Value::as_array).expect("[[command]]");
        for cmd in cmds {
            let name = cmd.get("name").and_then(toml::Value::as_str).expect("name");
            if cmd.get("tolerate_unknown_short").and_then(toml::Value::as_bool) == Some(true)
                || cmd.get("tolerate_unknown_long").and_then(toml::Value::as_bool) == Some(true)
            {
                bad.push(format!("{} ({})", name, path.display()));
            }
        }
    }
    assert!(bad.is_empty(), "compile entries still tolerate unknown options:\n{}", bad.join("\n"));
}

#[test]
fn compiler_passthrough_plugin_and_attached_outside_paths_always_ask() {
    let denied = [
        "gfortran -wrapper /tmp/evil a.f90", "gfortran -B/tmp/evil a.f90", "gfortran -B /tmp/evil a.f90", "flang -B/tmp/evil/ a.f90",
        "emcc -B/tmp/evil/ a.c", "flang -Xflang -load -Xflang /tmp/e.so a.f90", "emcc -Xclang -load -Xclang /tmp/e.so a.c",
        "llc -load /tmp/e.so a.ll", "llvm-mc -load /tmp/e.so a.s", "ld.lld -load-pass-plugin /tmp/e.so a.o",
        "ld.lld -mllvm -load -mllvm /tmp/e.so a.o", "yasm -N /tmp/e.so a.asm", "llvm-cov show b -Xdemangler /tmp/evil",
        "gnatmake a.adb -cargs -wrapper /tmp/evil", "lld-link a.obj /out:/etc/x", "lld-link a.obj /OUT:/etc/x",
        "lld-link a.obj /pdb:/etc/x", "lld-link a.obj /implib:/etc/x", "lld-link a.obj /lldmap:/etc/x", "lld-link a.obj /reproduce:/etc/x",
        "lld-link a.obj /unknown:/etc/x", "ld64.lld a.o -map ~/.zshrc", "gfortran -Wl,-Map,/etc/x a.o",
        "opt -pass-remarks-output /etc/x a.bc", "gfortran a.f90 -o./a -dumpdir /etc/", "gfortran -MD -MF/etc/x a.f90",
        "nasm -MF/etc/x a.asm", "ld.lld -Map/etc/x a.o", "gnatmake -of/etc/x a.adb", "gfortran -output /etc/x a.f90",
        "llc -output=/etc/x a.ll", "opt -output=/etc/x a.bc", "ld.lld -l/etc/x a.o", "gfortran -D/etc/x a.f90",
    ];
    for cmd in denied {
        assert_eq!(in_project(cmd), Verdict::Denied, "must deny: {cmd}");
    }
}

#[test]
fn everyday_compiler_builds_stay_approved() {
    let everyday = [
        "as foo.s -o foo.o",
        "as -g main.s -o ./build/main.o",
        "as -I ./inc -o ./out.o main.s",
        "gas -g main.s -o ./out.o",
        "emar rcs ./libfoo.a a.o b.o",
        "emar t ./libfoo.a",
        "emcc -O2 a.c -o ./out.js",
        "em++ -O3 -std=c++17 -I./inc a.cpp -o ./out.js",
        "emcc -c -g -Wall a.c -o ./a.o",
        "emcc -MD -MF ./a.d -c a.c -o ./a.o",
        "flang -O2 -c a.f90 -o ./a.o",
        "flang-new -g -Wall -I./inc -J./mod a.f90 -o ./app",
        "gfortran -O2 -Wall -Wextra -c a.f90 -o ./a.o",
        "gfortran -g -fPIC -fopenmp -I./inc -J./mod a.f90 -o ./app",
        "gfortran -O3 -ffree-form -L./lib -lm a.f90 -o ./app",
        "gfortran -MD -MF ./a.d -c a.f90 -o ./a.o",
        "gfortran -std=f2008 -pedantic -c a.f90 -o ./a.o",
        "gfortran -o./a.out a.f90",
        "gnatmake -O2 -g main.adb -o ./main",
        "gnatmake -D ./obj -I./src main.adb -o ./main",
        "gnatls -v main.ali",
        "gnatpp -of ./fmt.adb main.adb",
        "llc -O2 -filetype=obj a.bc -o ./a.o",
        "llc -mtriple=x86_64-unknown-linux-gnu -mcpu=generic a.ll -o ./a.s",
        "ld.lld -o ./app a.o b.o -L./lib -lm",
        "ld.lld -shared -o ./liba.so a.o",
        "ld64.lld -arch arm64 -o ./app a.o",
        "wasm-ld -o ./out.wasm a.o",
        "lld-link /nologo /out:./app.exe a.obj",
        "llvm-ar rcs ./libfoo.a a.o b.o",
        "llvm-ar t ./libfoo.a",
        "llvm-as a.ll -o ./a.bc",
        "llvm-cov report ./app -instr-profile=./default.profdata",
        "llvm-cov show ./app -instr-profile=./default.profdata -format=html -output-dir=./cov",
        "llvm-cxxfilt _Z3foov",
        "llvm-dis a.bc -o ./a.ll",
        "llvm-dwp -e ./app -o ./app.dwp",
        "llvm-libtool-darwin -static -o ./libfoo.a a.o b.o",
        "llvm-link -S a.bc b.bc -o ./merged.ll",
        "llvm-mc -assemble -filetype=obj a.s -o ./a.o",
        "llvm-nm -C a.o",
        "llvm-objcopy -S a.o ./a.stripped.o",
        "llvm-objdump -d -S -C a.o",
        "llvm-pdbutil dump -summary a.pdb",
        "llvm-profdata merge -sparse a.profraw -o ./default.profdata",
        "llvm-readobj -h -S a.o",
        "llvm-readelf -h -S a.o",
        "llvm-size -A a.o",
        "llvm-strip -S -o ./a.stripped.o a.o",
        "llvm-symbolizer -e ./app 0x1000",
        "llvm-undname '?foo@@YAXXZ'",
        "llvm-xray account xray-log.app",
        "nasm -f elf64 -g -F dwarf -I./inc -o ./a.o a.asm",
        "opt -S -O2 a.bc -o ./out.ll",
        "opt -passes=mem2reg -S a.ll -o ./out.ll",
        "yasm -f elf64 -g dwarf2 -I./inc -o ./a.o a.asm",
        "rust-lld -flavor gnu --version",
        "tcc --version",
    ];
    assert!(everyday.len() >= 40);
    for cmd in everyday {
        assert!(in_project(cmd).is_allowed(), "everyday build must stay allowed: {cmd}");
    }
}

fn compile_entries() -> Vec<(String, Vec<String>, Vec<String>)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("commands/compile");
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("read commands/compile") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let doc: toml::Value = toml::from_str(&std::fs::read_to_string(&path).expect("read toml")).expect("parse toml");
        let cmds = doc.get("command").and_then(toml::Value::as_array).expect("[[command]]");
        for cmd in cmds {
            let name = cmd.get("name").and_then(toml::Value::as_str).expect("name").to_string();
            let mut harmless = Vec::new();
            let short_path_valued: Vec<String> = cmd
                .get("path_gate")
                .and_then(|pg| pg.get("flags"))
                .and_then(toml::Value::as_table)
                .map(|table| {
                    table
                        .iter()
                        .filter(|(flag, role)| flag.len() == 2 && flag.starts_with('-') && role.as_str() != Some("ignore"))
                        .map(|(flag, _)| flag.clone())
                        .collect()
                })
                .unwrap_or_default();
            let gated_flags: std::collections::HashSet<String> = cmd
                .get("path_gate")
                .and_then(|pg| pg.get("flags"))
                .and_then(toml::Value::as_table)
                .map(|table| {
                    table
                        .iter()
                        .filter(|(_, role)| matches!(role.as_str(), Some("write" | "exec")))
                        .map(|(flag, _)| flag.clone())
                        .collect()
                })
                .unwrap_or_default();
            for key in ["standalone", "valued", "optional_valued"] {
                if let Some(arr) = cmd.get(key).and_then(toml::Value::as_array) {
                    for flag in arr.iter().filter_map(toml::Value::as_str) {
                        if !gated_flags.contains(flag) {
                            harmless.push(flag.to_string());
                        }
                    }
                }
            }
            entries.push((name, harmless.clone(), short_path_valued.clone()));
            if let Some(aliases) = cmd.get("aliases").and_then(toml::Value::as_array) {
                for alias in aliases.iter().filter_map(toml::Value::as_str) {
                    entries.push((alias.to_string(), harmless.clone(), short_path_valued.clone()));
                }
            }
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn unlisted_compiler_option_with_outside_path_never_approves_in_any_spelling(
        entry_idx in 0usize..1000,
        opt in prop_oneof![
            prop::sample::select(vec![
                "-Xclang".to_string(), "-Xflang".to_string(), "-Wl,".to_string(), "-mllvm".to_string(),
                "-cargs".to_string(), "-wrapper".to_string(), "-load".to_string(), "-load-pass-plugin".to_string(),
                "-B".to_string(), "-MF".to_string(), "-of".to_string(), "-Map".to_string(), "-map".to_string(),
                "-dumpdir".to_string(), "-pass-remarks-output".to_string(), "-Xdemangler".to_string(),
                "-N".to_string(), "-output".to_string(), "/OUT:".to_string(), "/pdb:".to_string(),
                "/implib:".to_string(), "/lldmap:".to_string(), "/reproduce:".to_string(),
            ]),
            "-[a-zA-Z][a-zA-Z0-9_-]{1,10}",
            "--[a-zA-Z][a-zA-Z0-9_-]{1,10}",
            "/[a-zA-Z]{2,8}:",
        ],
        path in prop::sample::select(vec!["/etc/x", "/tmp/evil", "~/.zshrc", "../../outside/x"]),
    ) {
        let entries = compile_entries();
        let (cmd, harmless, short_path_valued) = &entries[entry_idx % entries.len()];
        let is_harmless = harmless.iter().any(|h| h == &opt)
            || (opt.starts_with('-')
                && !opt.starts_with("--")
                && opt.len() > 2
                && opt[1..].chars().all(|c| harmless.iter().any(|h| h == &format!("-{c}"))));
        if is_harmless {
            return Ok(());
        }
        let path_for_write = if path == "/tmp/evil"
            && matches!(opt.as_str(), "-MF" | "-of" | "-Map" | "-output" | "/OUT:" | "/pdb:" | "/implib:" | "/lldmap:" | "/reproduce:")
        {
            "/etc/x"
        } else {
            path
        };
        let glued_relative_path = opt.len() > 2
            && opt.starts_with('-')
            && !opt.starts_with("--")
            && path_for_write.starts_with('/')
            && !matches!(cmd.as_str(), "lld" | "ld.lld" | "ld64.lld" | "lld-link" | "wasm-ld" | "llc" | "opt")
            && !cmd.starts_with("llvm-")
            && short_path_valued.iter().any(|f| opt.starts_with(f.as_str()));
        if !glued_relative_path {
            let attached = format!("{cmd} {opt}{path_for_write} a.in");
            prop_assert_eq!(in_project(&attached), Verdict::Denied, "attached approved: {}", attached);
        }
        if !opt.ends_with(':') && !opt.ends_with(',') {
            let eq = format!("{cmd} {opt}={path_for_write} a.in");
            prop_assert_eq!(in_project(&eq), Verdict::Denied, "equals approved: {}", eq);
            let next = format!("{cmd} {opt} {path_for_write} a.in");
            let opt_standalone = in_project(&format!("{cmd} {opt} a.in")).is_allowed();
            if opt_standalone {
                let without_opt = in_project(&format!("{cmd} {path_for_write} a.in"));
                if without_opt == Verdict::Denied {
                    prop_assert_eq!(in_project(&next), Verdict::Denied, "standalone option widened operand: {}", next);
                }
            } else {
                prop_assert_eq!(in_project(&next), Verdict::Denied, "next-word approved: {}", next);
            }
        }
    }
}
