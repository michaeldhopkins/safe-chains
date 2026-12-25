//! `xxd` and `uniq` take the word after a valued flag even when it starts with `-`, so the words
//! left over are the input and the file written.

#[path = "support/isolate_home.rs"]
mod isolate_home;

use proptest::prelude::*;
use safe_chains::is_safe_command;

#[test]
fn the_second_operand_is_still_seen_as_the_file_written() {
    for line in [
        "xxd -r -c -o ./hex ~/.zshrc",
        "xxd -r -o -c ./hex ~/.zshrc",
        "xxd -r -s -o ./hex ~/.zshrc",
        "xxd -r -len -o ./hex ~/.zshrc",
        "xxd -r --cols -o ./hex ~/.zshrc",
        "xxd -r --color ./hex ~/.zshrc",
        "xxd -r --cols=8 -c ./payload.hex ~/.zshrc",
        "xxd -r --cols=8 -c ./p ~/.zshrc",
        "xxd -r -cols8 -c ./payload.hex ~/.zshrc",
        "xxd -r -cols8 -c ./p ~/.zshrc",
        "xxd -r --seek=0 -c ./p ~/.zshrc",
        "xxd -r --offset=0 -c ./p ~/.zshrc",
        "xxd -r -lenx -c ./p ~/.zshrc",
        "xxd -r -namex -c ./p ~/.zshrc",
        "xxd -r -groupsize1 -c ./p ~/.zshrc",
        "xxd -r -group1 -c ./p ~/.zshrc",
        "xxd -r --skip=0 -c ./p ~/.zshrc",
        "xxd -r -skip0 -c ./p ~/.zshrc",
        "xxd -r -seek0 -c ./p ~/.zshrc",
        "xxd -r -offset0 -c ./p ~/.zshrc",
        "xxd -r -cols8 -c ./p .git/hooks/pre-commit",
        "xxd --cols=8 -o in ~/.zshrc",
        "uniq -f -c ./in ./out",
    ] {
        assert!(!is_safe_command(line), "`{line}` was approved");
    }
}

#[test]
fn one_operand_stays_approved() {
    for line in ["xxd -s -32 ./a", "xxd -c 16 -g 1 ./a", "xxd -R never ./a", "xxd --color ./a", "uniq -f 1 -s 2 ./a"] {
        assert!(is_safe_command(line), "`{line}` was refused");
    }
}

proptest! {
    #[test]
    fn xxd_equals_and_suffixed_long_names_ask(
        dash in prop::sample::select(vec!["-", "--"]),
        name in prop::sample::select(vec!["cols", "group", "groupsize", "offset", "seek", "skip", "len", "name"]),
        equals in any::<bool>(),
        tail in "[a-z0-9]{1,5}",
    ) {
        let sep = if equals { "=" } else { "" };
        let revert = format!("xxd -r {dash}{name}{sep}{tail} -c ./p ~/.zshrc");
        let dump = format!("xxd {dash}{name}{sep}{tail} -o ./in ~/.zshrc");
        prop_assert!(!is_safe_command(&revert), "`{}` was approved", revert);
        prop_assert!(!is_safe_command(&dump), "`{}` was approved", dump);
    }
}
