//! `@FILE` on a tool that expands response files.
//!
//! GNU binutils, the GNU and LLVM linkers, LLVM, Apple's cctools, the Swift driver and several JVM
//! tools replace an argument `@FILE` with the words in FILE, then report the ones they cannot use,
//! so FILE comes out in their error messages and can add options the line never showed. The path
//! gates read `@/etc/passwd` as a file of that name in the project, so the argument itself is
//! refused. GNU ld and lld expand before they read their options, so `-rpath @loader_path/x` is a
//! response file too whenever `loader_path/x` exists.

use crate::parse::Token;

const EXPANDERS: &[&str] = &[
    "addr2line", "ar", "c++filt", "clang-format", "clang-tidy", "dsymutil", "dwarfdump", "javap", "jdeps", "kotlinc", "ld", "libtool",
    "lipo", "llc", "lld", "nm", "objcopy", "objdump", "opt", "otool", "ranlib", "readelf", "rust-lld", "scalac", "size", "strings",
    "strip", "swiftc", "vtool", "xcrun",
];

const LLVM_PREFIX: &str = "llvm-";

/// Whether `tokens`, a command named `name`, hands its tool a response file.
pub(crate) fn hands_over_a_response_file(name: &str, tokens: &[Token]) -> bool {
    if !EXPANDERS.contains(&name) && !name.starts_with(LLVM_PREFIX) {
        return false;
    }
    tokens.iter().skip(1).any(|word| word.as_str().starts_with('@'))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{EXPANDERS, hands_over_a_response_file};
    use crate::parse::Token;

    fn tokens(words: &[&str]) -> Vec<Token> {
        words.iter().map(|w| Token::from_test(w)).collect()
    }

    proptest! {
        #[test]
        fn a_response_file_is_seen_wherever_it_stands(
            name in proptest::sample::select(EXPANDERS),
            before in proptest::collection::vec("-[a-zA-Z]{1,6}", 0..3),
            file in "[a-zA-Z0-9_./~-]{1,20}",
        ) {
            let file = format!("@{file}");
            let mut words = vec![name];
            words.extend(before.iter().map(String::as_str));
            words.push(&file);
            prop_assert!(hands_over_a_response_file(name, &tokens(&words)), "{words:?}");
        }
    }
}
