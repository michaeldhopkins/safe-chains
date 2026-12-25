//! `xxd` and `uniq` take the word after a valued flag even when it starts with `-`, so the words
//! left over are the input and the file written.

#[path = "support/isolate_home.rs"]
mod isolate_home;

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
