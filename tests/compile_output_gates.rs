#[path = "support/isolate_home.rs"]
mod isolate_home;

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
