//! One reading of a hook's stdin, and the one answer for input that is not an envelope.
//!
//! Every harness goes through [`read_hook_stdin`]. Empty input stays silent. Bytes that are not
//! text, and text that is not that harness's envelope, become that harness's ask, or its deny
//! where it has no ask or `--deny-unapproved` is set. A tool that is not a shell stays silent.

use std::io::{self, Read, Write};
use std::process;

use safe_chains::targets::{self, HookFormat};

pub enum HookStdin {
    /// No bytes, or only ASCII whitespace. The hook was not given an envelope.
    Empty,
    /// The bytes are not UTF-8, or the read itself failed.
    Unreadable,
    /// UTF-8 text the harness can try to parse.
    Text(String),
}

/// `Empty` when every byte is ASCII whitespace (including no bytes). `Text` when the rest is
/// UTF-8. `Unreadable` otherwise. A lone `\uD800` escape is ASCII text, not an unreadable byte.
pub fn classify_hook_bytes(bytes: &[u8]) -> HookStdin {
    if bytes.iter().all(|b| b.is_ascii_whitespace()) {
        HookStdin::Empty
    } else {
        match std::str::from_utf8(bytes) {
            Ok(text) => HookStdin::Text(text.to_string()),
            Err(_) => HookStdin::Unreadable,
        }
    }
}

pub fn read_hook_stdin() -> HookStdin {
    let mut bytes = Vec::new();
    if io::stdin().read_to_end(&mut bytes).is_err() {
        return HookStdin::Unreadable;
    }
    classify_hook_bytes(&bytes)
}

pub fn print_accepted_cwd(target: &dyn targets::Target, default_format: &dyn HookFormat, root: Option<&str>) -> ! {
    let buf = match read_hook_stdin() {
        HookStdin::Unreadable => process::exit(0),
        HookStdin::Empty => String::new(),
        HookStdin::Text(buf) => buf,
    };
    let format = target.hook_format_for(&buf).unwrap_or(default_format);
    let accepted = format
        .parse_dirs_input(&buf)
        .ok()
        .and_then(|input| targets::hook_dirs(format, &input, root).accepted_cwd().map(|cwd| cwd.as_str().to_string()));
    let out = serde_json::json!({ "cwd": accepted }).to_string();
    let _ = io::stdout().write_all(format!("{out}\n").as_bytes());
    process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lone_surrogate_escape_is_text() {
        let bytes = br#"{"command":"echo \uD800"}"#;
        assert!(matches!(classify_hook_bytes(bytes), HookStdin::Text(_)));
        assert!(matches!(classify_hook_bytes(&[0xff, 0xfe]), HookStdin::Unreadable));
        assert!(matches!(classify_hook_bytes(b""), HookStdin::Empty));
        assert!(matches!(classify_hook_bytes(b" \n\t"), HookStdin::Empty));
    }

    proptest::proptest! {
        #[test]
        fn classify_is_empty_iff_ascii_whitespace_and_text_iff_utf8(
            bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..64usize)
        ) {
            let got = classify_hook_bytes(&bytes);
            if bytes.iter().all(|b| b.is_ascii_whitespace()) {
                proptest::prop_assert!(matches!(got, HookStdin::Empty));
            } else if let Ok(text) = std::str::from_utf8(&bytes) {
                proptest::prop_assert!(matches!(got, HookStdin::Text(ref found) if found == text));
            } else {
                proptest::prop_assert!(matches!(got, HookStdin::Unreadable));
            }
        }
    }
}
