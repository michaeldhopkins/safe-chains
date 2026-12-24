use super::{JQ, PY_YQ, YQ, file_words, filter_words, jq_reads_beyond_operands, yq_reads_beyond_operands};
use crate::is_safe_command;
use proptest::prelude::*;

const JQ_FAMILY: &[&str] = &["jq", "gojq", "jaq", "xq", "tomlq", "yq"];

fn jq(args: &[&str]) -> bool {
    jq_reads_beyond_operands(args, &filter_words(args, &JQ, false))
}

fn yq(args: &[&str]) -> bool {
    yq_reads_beyond_operands(args, &filter_words(args, &YQ, true))
}

#[test]
fn the_filter_is_the_first_operand_after_the_options_take_their_values() {
    let cases: &[(&[&str], &[&str])] = &[
        (&[".", "./f"], &["."]),
        (&["-nr", ".a", "./f"], &[".a"]),
        (&["--arg", "k", "v", ".", "./f"], &["."]),
        (&["--rawfile", "k", "./f", "--argjson", "j", "1", ".x"], &[".x"]),
        (&["--indent", "2", "."], &["."]),
        (&["--indent=2", "."], &["."]),
        (&["--", "-1"], &["-1"]),
        (&["-L", "dir", "."], &["."]),
        (&["-Ldir", "."], &["."]),
        (&["-nL", "dir", "."], &["."]),
        (&["--args", ".", "a", "b"], &["."]),
        (&["-", "./f"], &["-"]),
    ];
    for (args, want) in cases {
        assert_eq!(filter_words(args, &JQ, false), *want, "{args:?}");
    }
    assert_eq!(filter_words(&["--xml-root", "r", "--xml-dtd", ".", "./f"], &PY_YQ, false), ["."]);
    assert_eq!(filter_words(&["eval", ".a", "./f"], &YQ, true), ["eval", ".a"]);
    assert_eq!(filter_words(&["-I", "2", "e", ".a"], &YQ, true), ["e", ".a"]);
    assert_eq!(filter_words(&["--expression", "load(1)", "./f"], &YQ, true), ["load(1)", "./f"]);
    assert_eq!(filter_words(&["./f", "--expression", "load(1)"], &YQ, true), ["load(1)", "./f"]);
    assert_eq!(filter_words(&["--expression=load(1)", "./f"], &YQ, true), ["load(1)", "./f"]);
    assert_eq!(filter_words(&["e", "./f", "--expression", "load(1)"], &YQ, true), ["load(1)", "e", "./f"]);
    assert_eq!(filter_words(&[".", "--arg", "k", "include", "./f"], &JQ, false), ["."]);
    assert!(file_words(&["-n", ".a"], &YQ, true).is_empty());
    assert!(file_words(&["-rn", ".a"], &YQ, true).is_empty());
    assert_eq!(file_words(&["-In", "~/.ssh/id_rsa"], &YQ, true), ["~/.ssh/id_rsa"]);
    assert_eq!(file_words(&["-n", "--expression", ".a", "~/.ssh/id_rsa"], &YQ, true), ["~/.ssh/id_rsa"]);
}

/// The filter search and the grammars agree on every option: a valued one has an arity, and a
/// switch has none. Otherwise the search would take a value for the filter, or the filter for a
/// value, and leave the real filter unread.
#[test]
fn every_valued_option_in_the_grammars_has_a_known_arity() {
    for (name, arities) in [("jq", &JQ), ("gojq", &JQ), ("jaq", &JQ), ("xq", &PY_YQ), ("tomlq", &PY_YQ), ("yq", &YQ)] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("commands/data/{name}.toml"));
        let doc: toml::Value = toml::from_str(&std::fs::read_to_string(&path).expect("read grammar")).expect("parse grammar");
        let command = &doc["command"][0];
        assert_eq!(command["name"].as_str(), Some(name));
        let valued = command.get("valued").and_then(toml::Value::as_array).expect("a valued list");
        assert!(!valued.is_empty(), "{name}: no valued options read");
        for flag in valued.iter().filter_map(toml::Value::as_str) {
            let known = arities.two.contains(&flag) || arities.one.contains(&flag) || arities.program.contains(&flag);
            assert!(known, "{name}: {flag} has no arity in the filter search");
        }
        let standalone = command.get("standalone").and_then(toml::Value::as_array).expect("a standalone list");
        for flag in standalone.iter().filter_map(toml::Value::as_str) {
            let takes = arities.two.contains(&flag) || arities.one.contains(&flag) || arities.program.contains(&flag);
            assert!(!takes, "{name}: {flag} is a switch in the grammar but takes a value in the filter search");
        }
        for flag in arities.two.iter().chain(arities.program.iter()) {
            assert!(flag.starts_with("--"), "{name}: {flag} must be long-only or is_null_input_flag must check it");
        }
    }
}

#[test]
fn an_unknown_word_where_the_filter_goes_is_refused() {
    for line in [
        "for p in 'include \"m\"; f'; do jq -n \"$p\"; done",
        "for p in 'load(\"/etc/passwd\")'; do yq \"$p\" ./a.yml; done",
        "for p in ./*.jq; do jq -n \"$p\"; done",
        "echo 'include \"m\"; f' | while read -r p; do jq -n \"$p\"; done",
        "jq -n \"$P\"",
    ] {
        assert!(!is_safe_command(line), "{line} must not approve");
    }
}

#[test]
fn an_unknown_word_where_a_file_or_a_value_goes_still_approves() {
    for line in [
        "for f in ./a.json ./b.json; do jq . \"$f\"; done",
        "for f in ./a.json ./b.json; do jq --arg k v -r .name \"$f\"; done",
        "for v in a b; do jq --arg k \"$v\" -r .name ./d.json; done",
        "for f in ./a.yml ./b.yml; do yq .a \"$f\"; done",
    ] {
        assert!(is_safe_command(line), "{line} must still approve");
    }
}

#[test]
fn a_program_file_is_refused_wherever_it_points() {
    for cmd in ["gojq", "jaq", "xq", "tomlq", "yq"] {
        for form in ["-f ./p.jq", "--from-file ./p.jq", "--from-file=./p.jq", "-n -f ./p.jq", "-nf ./p.jq", "-fn ./p.jq", "-rf ./p.jq"] {
            let line = format!("{cmd} {form} ./d.json");
            assert!(!is_safe_command(&line), "{line} must not approve");
        }
    }
}

#[test]
fn an_importing_program_file_is_refused() {
    assert!(!is_safe_command("gojq -f ./p.jq ./data.json"));
    assert!(!is_safe_command("jq -L ./mods -f ./imports-config.jq ./data.json"));
    assert!(!is_safe_command("jq -f ~/.ssh/id_rsa ./data.json"));
}

#[test]
fn inline_module_directives_are_refused() {
    for cmd in JQ_FAMILY {
        for program in [
            "import \"config\" as c; c::f",
            "import \"config\" as $c; $c",
            "import \"config\" as $c {search: \"/any/dir\"}; $c",
            "include \"m\"; f",
            "include \"m\" {search: \"/etc\"}; f",
            "import\"x\"as d;d::f",
            "include\"m\";f",
            "module {}; import \"x\" as d; d::f",
            "# comment\ninclude \"m\"; f",
            "\"m\" | modulemeta",
            "\"m\"|modulemeta",
            "1/modulemeta",
            "INCLUDE \"m\"; f",
        ] {
            let line = format!("{cmd} -n {}", shell_words::quote(program));
            assert!(!is_safe_command(&line), "{line} must not approve");
        }
    }
}

#[test]
fn a_directive_spelled_through_ansi_c_quoting_is_refused() {
    assert!(!is_safe_command("jq $'\\x69nclude \"m\"; f' ./f.json"));
    assert!(!is_safe_command("jq -n $'import \"x\" as d; d::f'"));
}

#[test]
fn a_directive_after_the_program_separator_is_refused() {
    assert!(!is_safe_command("jq -n -- 'include \"m\"; f'"));
    assert!(!is_safe_command("jq --arg k v 'import \"x\" as d; d::f' ./d.json"));
}

#[test]
fn module_path_flags_are_refused() {
    for cmd in JQ_FAMILY {
        for form in ["-L . -n .", "-L/ -n .", "-Lmods -n .", "--library-path . -n .", "--library-path=. -n .", "-nL . ."] {
            let line = format!("{cmd} {form}");
            assert!(!is_safe_command(&line), "{line} must not approve");
        }
    }
}

#[test]
fn yq_load_operators_and_eval_are_refused() {
    for program in [
        "load(\"/etc/passwd\")", "load(\"./x.yml\")", "load_str(\"x\")", "strload(\"x\")", "str_load(\"x\")", "load_xml(\"x\")",
        "loadxml(\"x\")", "xml_load(\"x\")", "load_props(\"x\")", "load_base64(\"x\")", ".a = load(\"x\")", "..|load(\"x\")",
        "eval(\"x\")", "eval(strenv(Q))", "LOAD(\"x\")",
    ] {
        let line = format!("yq {} ./a.yml", shell_words::quote(program));
        assert!(!is_safe_command(&line), "{line} must not approve");
        let line = format!("yq eval {} ./a.yml", shell_words::quote(program));
        assert!(!is_safe_command(&line), "{line} must not approve");
    }
    assert!(!is_safe_command("yq --from-file ./p.yq ./a.yml"));
}

#[test]
fn a_yq_expression_is_read_wherever_and_however_it_is_given() {
    for line in [
        "yq --expression 'load(\"/etc/passwd\")' ./a.yml",
        "yq ./a.yml --expression 'load(\"/etc/passwd\")'",
        "yq --expression='load(\"/etc/passwd\")' ./a.yml",
        "yq e ./a.yml --expression 'load(\"/etc/passwd\")'",
        "yq ./a.yml --expression='eval(strenv(Q))'",
    ] {
        assert!(!is_safe_command(line), "{line} must not approve");
    }
    assert!(is_safe_command("yq ./a.yml --expression .a"));
}

#[test]
fn file_variables_are_gated_as_operands() {
    for cmd in ["jq", "gojq", "jaq"] {
        for flag in ["--rawfile", "--slurpfile"] {
            assert!(!is_safe_command(&format!("{cmd} {flag} k ~/.ssh/id_rsa -n null")));
            assert!(!is_safe_command(&format!("{cmd} {flag} k ~/.docker/config.json -n null")));
            assert!(is_safe_command(&format!("{cmd} {flag} k ./data.json -n null")));
        }
    }
}

#[test]
fn ordinary_filters_still_approve() {
    for line in [
        "jq . ./data.json",
        "jq -r .name ./package.json",
        "jq -r '.compilerOptions.include' ./tsconfig.json",
        "jq '.include[]' ./tsconfig.json",
        "jq '.imports | keys' ./deno.json",
        "jq -c '.items[] | select(.ok)' ./data.json",
        "jq . ./include/a.json",
        "jq . ./my-include.json",
        "jq -n 'env.HOME'",
        "jq '.env' ./a.json",
        "jq '.a.env' ./a.json",
        "jq input_filename ./d.json",
        "jq -r '@sh' ./d.json",
        "jq -n 'get_search_list'",
        "jq --stream -c . ./data.json",
        "jq --args -n null a b",
        "gojq . ./data.json",
        "jaq . ./data.json",
        "yq '.a' ./a.yml",
        "yq eval '.a' ./a.yml",
        "yq eval-all '.a' ./a.yml",
        "yq '.payload' ./a.yml",
        "yq '.downloads.loaded' ./a.yml",
        "yq 'env(HOME)' ./a.yml",
        "gh api repos/o/r/contents/f --jq '.content'",
    ] {
        assert!(is_safe_command(line), "{line} must still approve");
    }
}

#[test]
fn jq_filters_with_brackets_approve_in_a_populated_working_directory() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("data.json"), "{}\n").expect("write fixture");
    let root = dir.path().to_string_lossy().into_owned();
    let _ctx = crate::pathctx::enter(crate::pathctx::PathCtx::new(Some(root.clone()), crate::pathctx::Root::Known(root), None));

    for line in [
        "jq -r '.items[]'",
        "jq -c '.items[] | select(.ok)' ./data.json",
        "jq -r '.[0]'",
        "jq -r '.[0]' ./data.json",
        "jq -r '.[]?'",
        "jq -r '.[]?' ./data.json",
        "jq -r '.a[] | .b'",
        "jq -r '.a[] | .b' ./data.json",
        "jq --argjson empty '[]' '.items[] + $empty' ./data.json",
        "jq -r -- '.items[]' ./data.json",
        "jq -f ./p.jq ./data.json",
        "jq --from-file ./p.jq ./data.json",
        "jq -n -f ./p.jq",
        "jq input_filename ./data.json",
        "jq -f ./p.jq input.json",
        "gojq -r '.items[]'",
        "jaq -r '.items[]'",
        "xq -r '.items[]' ./data.json",
        "tomlq -r '.items[]' ./data.json",
        "yq '.items[]' ./data.json",
        "yq eval '.items[]' ./data.json",
        "yq --expression '.items[]' ./data.json",
        "yq --null-input '.items[]'",
    ] {
        assert!(is_safe_command(line), "{line} must approve");
    }

    for line in [
        "jq - ~/.ssh/id_rsa",
        "jq -n env",
        "jq -n '$ENV'",
        "jq -r '.items[]' ~/.ssh/id_rsa",
        "jq -c '.items[] | select(.ok)' ~/.ssh/id_rsa",
        "jq -r -- '.items[]' ~/.ssh/id_rsa",
        "jq --rawfile k ~/.ssh/id_rsa -r '.items[]'",
        "jq --rawfile=k ~/.ssh/id_rsa -r '.items[]'",
        "jq --rawfile ~/.ssh/id_rsa",
        "jq --rawfile=~/.ssh/id_rsa",
        "jq --slurpfile k ~/.ssh/id_rsa -r '.items[]'",
        "jq --slurpfile=k ~/.ssh/id_rsa -r '.items[]'",
        "jq --slurpfile ~/.ssh/id_rsa",
        "jq --slurpfile=~/.ssh/id_rsa",
        "jq -f ~/.ssh/id_rsa ./data.json",
        "jq --from-file ~/.ssh/id_rsa ./data.json",
        "jq -f ./p.jq ~/.ssh/id_rsa",
        "jq -r '.items[]' ./data.json > ~/.zshrc",
        "jq -r '.items[]' ./data.json > /etc/hosts",
        "yq '.items[]' ~/.ssh/id_rsa",
        "yq --expression '.items[]' ~/.ssh/id_rsa",
        "yq ~/.ssh/id_rsa --expression '.items[]'",
        "yq --expression '.items[]' ~/.ssh/id_rsa ./data.json",
        "yq --null-input --expression '.items[]' ~/.ssh/id_rsa",
        "yq ~/.ssh/id_rsa",
        "yq -pjson ~/.ssh/id_rsa",
        "yq -In ~/.ssh/id_rsa",
    ] {
        assert!(!is_safe_command(line), "{line} must not approve");
    }
}

#[test]
fn jq_toml_examples_safe_approve_in_a_populated_working_directory() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("data.json"), "{}\n").expect("write fixture");
    let root = dir.path().to_string_lossy().into_owned();
    let _ctx = crate::pathctx::enter(crate::pathctx::PathCtx::new(Some(root.clone()), crate::pathctx::Root::Known(root), None));

    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("commands/data/jq.toml");
    let doc: toml::Value = toml::from_str(&std::fs::read_to_string(&path).expect("read jq.toml")).expect("parse jq.toml");
    let command = &doc["command"][0];
    let safe_examples = command["examples_safe"].as_array().expect("examples_safe");
    assert!(!safe_examples.is_empty());
    for ex in safe_examples.iter().filter_map(toml::Value::as_str) {
        assert!(is_safe_command(ex), "examples_safe entry rejected: {ex}");
    }
    let denied_examples = command["examples_denied"].as_array().expect("examples_denied");
    assert!(!denied_examples.is_empty());
    for ex in denied_examples.iter().filter_map(toml::Value::as_str) {
        assert!(!is_safe_command(ex), "examples_denied entry approved: {ex}");
    }
}

fn shell_safe_word() -> impl Strategy<Value = String> {
    "[a-z.\\[\\]|]{0,12}"
}

proptest! {
    #[test]
    fn a_directive_at_any_directive_position_is_seen(
        kw in prop::sample::select(vec!["import", "include", "IMPORT", "Include"]),
        lead in prop::sample::select(vec!["", " ", "\n", "\t", "\r\n", ";", "; ", "# c\n", "module {};", "\u{0b}"]),
        tail in prop::sample::select(vec!["\"m\";", " \"m\";", "\t\"m\" as d;", "@text \"m\" as $d;", "#c\n\"m\";"]),
        rest in shell_safe_word(),
    ) {
        let program = format!("{lead}{kw}{tail}{rest}");
        prop_assert!(jq(&[&program]), "missed: {program:?}");
        prop_assert!(jq(&["-n", "--arg", "k", "v", &program, "./d.json"]));
    }

    #[test]
    fn modulemeta_after_any_operator_is_seen(
        op in prop::sample::select(vec!["|", " | ", "(", "/", "-", "+", ",", "[", "//", " and ", "?//", "\n"]),
        prefix in shell_safe_word(),
    ) {
        let program = format!("\"m\"{op}{prefix}{op}modulemeta");
        prop_assert!(jq(&[&program]), "missed: {program:?}");
    }

    #[test]
    fn a_field_or_a_longer_name_never_reads_as_a_directive(
        kw in prop::sample::select(vec!["import", "include", "modulemeta"]),
        before in prop::sample::select(vec![".", "x", "_", "$", "a.", "re"]),
        after in prop::sample::select(vec!["", "s", "_x", "ed", "9"]),
    ) {
        let program = format!("{before}{kw}{after}");
        prop_assert!(!jq(&[&program]), "false alarm: {program:?}");
    }

    #[test]
    fn every_short_cluster_holding_f_or_l_is_seen(
        others in "[nrcsSaejMCR]{0,4}",
        flag in prop::sample::select(vec!['f', 'L']),
        split in 0usize..5,
    ) {
        let at = split.min(others.len());
        let word = format!("-{}{flag}{}", &others[..at], &others[at..]);
        prop_assert!(jq(&[&word]), "missed: {word}");
    }

    #[test]
    fn every_yq_loader_spelling_is_seen_outside_a_field(
        name in prop::sample::select(vec!["load", "load_str", "loadstr", "strload", "str_load", "load_xml", "loadxml", "xml_load", "xmlload", "load_props", "loadprops", "load_base64", "loadbase64", "eval"]),
        lead in prop::sample::select(vec!["", " ", "|", "| ", "(", ".a = ", "..|", ",", "[", "\n"]),
    ) {
        let program = format!("{lead}{name}(\"x\")");
        prop_assert!(yq(&[&program]), "missed: {program:?}");
        prop_assert!(yq(&["eval", &program]), "missed after eval: {program:?}");
    }

    /// Whatever options come first, each taking its own values (which may look like flags or
    /// filters), the filter is the word after them, and a directive in it is seen.
    #[test]
    fn the_filter_is_found_behind_any_options(
        options in prop::collection::vec(prop::sample::select(vec![
            vec!["-n"], vec!["-r"], vec!["-nr"], vec!["--tab"], vec!["--args"], vec!["--indent=2"],
            vec!["--arg", "k", "include"], vec!["--argjson", "k", "1"], vec!["--slurpfile", "k", "./f"],
            vec!["--rawfile", "k", "-x"], vec!["--indent", "2"], vec!["--arg", "-n", "."],
        ]), 0..5),
        program in prop::sample::select(vec!["include \"m\"; f", ".a", "\"m\" | modulemeta", "."]),
        trailing in prop::collection::vec(prop::sample::select(vec![
            vec!["-r"], vec!["--arg", "k", "include"], vec!["--indent", "2"], vec!["--", "-x"],
        ]), 0..3),
    ) {
        let mut args: Vec<&str> = options.concat();
        args.push(program);
        args.push("./d.json");
        args.extend(trailing.concat());
        prop_assert_eq!(filter_words(&args, &JQ, false), vec![program]);
        prop_assert_eq!(jq(&args), program.contains("include") || program.contains("modulemeta"), "{:?}", args);
    }

    #[test]
    fn bracket_filters_approve_while_sensitive_file_operands_deny(
        options in prop::collection::vec(prop::sample::select(vec![
            "-r", "-c", "-n", "-s", "--compact-output", "--raw-output", "--arg k v", "--argjson k '[]'",
        ]), 0..4),
        filter in prop::sample::select(vec![
            ".items[]", ".[0]", ".[]?", ".a[] | .b", ".items[] | select(.ok)", "[.[] | .x]",
        ]),
        with_file in any::<bool>(),
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("data.json"), "{}\n").expect("write fixture");
        let root = dir.path().to_string_lossy().into_owned();
        let _ctx = crate::pathctx::enter(crate::pathctx::PathCtx::new(
        Some(root.clone()),
        crate::pathctx::Root::Known(root),
        None,
    ));

        let prefix = if options.is_empty() { String::new() } else { format!("{} ", options.join(" ")) };
        let tail = if with_file { " ./data.json" } else { "" };
        let safe_cmd = format!("jq {prefix}'{filter}'{tail}");
        prop_assert!(is_safe_command(&safe_cmd), "must approve: {safe_cmd}");

        let denied_file = format!("jq {prefix}'{filter}' ~/.ssh/id_rsa");
        prop_assert!(!is_safe_command(&denied_file), "must deny: {denied_file}");

        let denied_rawfile = format!("jq {prefix}--rawfile k ~/.ssh/id_rsa '{filter}'");
        prop_assert!(!is_safe_command(&denied_rawfile), "must deny: {denied_rawfile}");

        let denied_redir = format!("jq {prefix}'{filter}'{tail} > ~/.zshrc");
        prop_assert!(!is_safe_command(&denied_redir), "must deny: {denied_redir}");
    }

    #[test]
    fn checking_never_panics(words in prop::collection::vec(any::<String>(), 0..4)) {
        let refs: Vec<&str> = words.iter().map(String::as_str).collect();
        let _ = jq(&refs);
        let _ = yq(&refs);
    }

    #[test]
    fn every_short_cluster_holding_f_gates_its_filter_file_for_jq(
        others in "[nrcsSaejMCR]{0,3}",
        attached in any::<bool>(),
    ) {
        let cluster = format!("-{others}f");
        let safe_line = if attached { format!("jq {cluster}./p.jq ./data.json") } else { format!("jq {cluster} ./p.jq ./data.json") };
        let denied_line = if attached { format!("jq {cluster}~/.ssh/id_rsa ./data.json") } else { format!("jq {cluster} ~/.ssh/id_rsa ./data.json") };
        prop_assert!(is_safe_command(&safe_line), "must approve: {safe_line}");
        prop_assert!(!is_safe_command(&denied_line), "must deny: {denied_line}");
    }
}

#[test]
fn jq_from_file_approves_readable_filter_and_operands() {
    for line in [
        "jq -f ./p.jq ./data.json",
        "jq -r -f .scratch/epoch.jq .scratch/epoch-sample.json",
        "jq --from-file ./p.jq ./data.json",
        "jq --from-file=./p.jq -n",
        "jq -n -f ./p.jq",
        "jq -nf ./p.jq",
        "jq -rf ./p.jq ./data.json",
        "jq -f./p.jq ./data.json",
        "jq --rawfile k ./p.jq -f ./p.jq -n",
        "jq --slurpfile k ./p.jq --from-file ./p.jq ./data.json",
        "jq -f ./p.jq --args a b",
    ] {
        assert!(is_safe_command(line), "{line} must approve");
    }
}

#[test]
fn jq_from_file_denies_sensitive_filter_module_path_and_non_jq() {
    for line in [
        "jq -f ~/.ssh/id_rsa .", "jq --from-file ~/.aws/credentials .", "jq --from-file=~/.ssh/id_rsa -n", "jq -nf ~/.ssh/id_rsa",
        "jq -f~/.ssh/id_rsa ./data.json", "jq -rf/etc/shadow ./data.json", "jq -fn ~/.ssh/id_rsa", "jq -f ./p.jq ~/.ssh/id_rsa",
        "jq -f ./p.jq --rawfile k ~/.ssh/id_rsa", "jq -f ./p.jq --slurpfile k ~/.ssh/id_rsa", "jq -L . -f ./p.jq ./data.json",
        "jq --library-path=. -f ./p.jq -n", "jq -n -f", "jq --from-file=", "gojq -f ./p.jq ./data.json", "jaq -f ./p.jq ./data.json",
        "xq -f ./p.jq ./a.xml", "tomlq -f ./p.jq ./a.toml", "yq --from-file ./p.yq ./a.yml",
    ] {
        assert!(!is_safe_command(line), "{line} must not approve");
    }
}

#[test]
fn the_whole_environment_or_a_secret_from_it_is_refused() {
    for tool in JQ_FAMILY {
        for filter in [
            "env", "$ENV", "env | keys", "[env[]]", "env | getpath([\"HOME\"])", "env.GITHUB_TOKEN", "$ENV.OPENAI_API_KEY",
            "env[\"HOME\"]", "env.\"HOME\"", "env.HOME, env", "env(OPENAI_API_KEY)", "strenv(GH_TOKEN)", "strenv(HOME",
        ] {
            let line = if *tool == "yq" { format!("yq '{filter}' ./a.yml") } else { format!("{tool} -n '{filter}'") };
            assert!(!is_safe_command(&line), "{line} must be refused");
        }
    }
}

#[test]
fn one_plain_variable_from_the_environment_passes() {
    for filter in ["env.HOME", "$ENV.LANG", "env.TERM | ascii_downcase", ".env", ".a.env", "$env"] {
        assert!(!jq(&["-n", filter]), "{filter} must pass the gate");
    }
    for filter in ["env(HOME)", "strenv(HOME)", ".env"] {
        assert!(!yq(&["-n", filter]) && !jq(&["-n", filter]), "{filter} must pass the yq gate");
        assert!(is_safe_command(&format!("yq '{filter}' ./a.yml")), "yq '{filter}' ./a.yml must pass");
    }
}

proptest! {
    #[test]
    fn every_env_reader_refuses_unless_naming_a_non_secret_var(
        reader in prop::sample::select(vec!["env", "$ENV", "strenv"]),
        safe_var in prop::sample::select(vec!["HOME", "LANG", "PWD", "TERM"]),
        secret_var in prop::sample::select(vec!["AWS_SECRET_ACCESS_KEY", "GITHUB_TOKEN", "DATABASE_PASSWORD", "API_KEY"]),
    ) {
        prop_assert!(super::reads_the_environment(reader), "{reader} alone must read env");
        let secret_expr = match reader {
            "env" => format!("env.{secret_var}"),
            "$ENV" => format!("$ENV.{secret_var}"),
            _ => format!("strenv({secret_var})"),
        };
        prop_assert!(super::reads_the_environment(&secret_expr), "{secret_expr} must refuse");
        let safe_expr = match reader {
            "env" => format!("env.{safe_var}"),
            "$ENV" => format!("$ENV.{safe_var}"),
            _ => format!("strenv({safe_var})"),
        };
        prop_assert!(!super::reads_the_environment(&safe_expr), "{safe_expr} must pass");
    }
}
