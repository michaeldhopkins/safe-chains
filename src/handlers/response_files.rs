//! `@FILE` on a tool that expands response files.
//!
//! GNU binutils, LLVM, Apple's cctools, the Swift driver and several JVM tools replace an argument
//! `@FILE` with the words in FILE, then report the ones they cannot use, so FILE comes out in their
//! error messages. The path gates read `@/etc/passwd` as a file of that name in the project, so the
//! argument itself is refused.

use crate::parse::Token;

const EXPANDERS: &[&str] = &[
    "addr2line", "ar", "c++filt", "clang-format", "clang-tidy", "dsymutil", "dwarfdump", "javap", "jdeps", "kotlinc", "libtool", "lipo",
    "llc", "nm", "objcopy", "objdump", "opt", "otool", "ranlib", "readelf", "scalac", "size", "strings", "strip", "swiftc", "vtool",
    "xcrun",
];

const LLVM_PREFIX: &str = "llvm-";

const LINKERS: &[&str] = &["ld", "lld"];

const DYLD_PATH_FLAGS: &[&str] = &["-rpath", "-install_name"];

const DYLD_ANCHORS: &[&str] = &["@executable_path", "@loader_path", "@rpath"];

const LIBRARY_FOLDERS: &[&str] = &["Frameworks", "PlugIns", "lib"];

/// Whether `tokens`, a command named `name`, hands its tool a response file.
pub(crate) fn hands_over_a_response_file(name: &str, tokens: &[Token]) -> bool {
    let links = LINKERS.contains(&name);
    if !links && !EXPANDERS.contains(&name) && !name.starts_with(LLVM_PREFIX) {
        return false;
    }
    tokens.windows(2).any(|pair| {
        let (before, word) = (pair[0].as_str(), pair[1].as_str());
        word.starts_with('@') && !(links && DYLD_PATH_FLAGS.contains(&before) && is_dyld_anchored(word))
    })
}

/// A path dyld resolves at load time, which a linker records and does not open. A linker that
/// expands response files first could still read it, so one that climbs may name only the folders
/// libraries are kept in.
fn is_dyld_anchored(word: &str) -> bool {
    DYLD_ANCHORS.iter().any(|anchor| {
        word.strip_prefix(anchor).is_some_and(|rest| {
            (rest.is_empty() || rest.starts_with('/'))
                && (!rest.contains("..") || rest.split('/').all(|part| part.is_empty() || part == ".." || LIBRARY_FOLDERS.contains(&part)))
        })
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{EXPANDERS, LINKERS, hands_over_a_response_file};
    use crate::parse::Token;

    fn tokens(words: &[&str]) -> Vec<Token> {
        words.iter().map(|w| Token::from_test(w)).collect()
    }

    proptest! {
        #[test]
        fn a_response_file_is_seen_wherever_it_stands(
            name in proptest::sample::select([EXPANDERS, LINKERS].concat()),
            before in proptest::collection::vec("-[a-zA-Z]{1,6}", 0..3),
            file in "[a-zA-Z0-9_./~-]{1,20}",
        ) {
            prop_assume!(!before.iter().any(|flag| flag == "-rpath"));
            let file = format!("@{file}");
            let mut words = vec![name];
            words.extend(before.iter().map(String::as_str));
            words.push(&file);
            prop_assert!(hands_over_a_response_file(name, &tokens(&words)), "{words:?}");
        }
    }
}
