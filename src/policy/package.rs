//! A Debian package operand or an apt pattern: a cache name, never a path the shell opens.
//! Out of `policy.rs`.

/// A Debian package operand: `is_debian_package_spec` or an apt pattern that names cache
/// records (`~i`, `?installed`) and carries no `/`, so it is not a path the shell or apt opens.
pub fn is_debian_package_operand(token: &str) -> bool {
    is_debian_package_spec(token) || is_apt_pattern(token)
}

/// Debian policy 5.6.1, plus the apt selectors `name:arch`, `name=version`, and `name/release`.
/// One selector only: a version and a release together, or a second `/`, is not this shape.
fn is_debian_package_spec(token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let eq = token.rfind('=');
    let slash = token.rfind('/');
    let (body, version, selector) = match (eq, slash) {
        (Some(_), Some(_)) => return false,
        (Some(i), None) => (&token[..i], true, Some(&token[i + 1..])),
        (None, Some(i)) => {
            if token[..i].contains('/') {
                return false;
            }
            (&token[..i], false, Some(&token[i + 1..]))
        }
        (None, None) => (token, false, None),
    };
    if body.is_empty() {
        return false;
    }
    let (name, arch) = match body.split_once(':') {
        Some((name, arch)) if !arch.is_empty() && !arch.contains(':') => (name, Some(arch)),
        Some(_) => return false,
        None => (body, None),
    };
    if !is_package_name(name) || arch.is_some_and(|arch| !is_debian_arch(arch)) {
        return false;
    }
    match selector {
        None => true,
        Some(s) if version => is_debian_version(s),
        Some(s) => is_debian_release(s),
    }
}

/// Lowercase letters, digits, `+`, `-`, and `.`, at least two characters, starting alphanumeric.
fn is_package_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    match bytes.next() {
        Some(b) if b.is_ascii_lowercase() || b.is_ascii_digit() => {}
        _ => return false,
    }
    name.len() >= 2
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.'))
}

/// An architecture name: lowercase letters, digits, and `-`, at least two characters.
fn is_debian_arch(arch: &str) -> bool {
    let mut bytes = arch.bytes();
    match bytes.next() {
        Some(b) if b.is_ascii_lowercase() || b.is_ascii_digit() => {}
        _ => return false,
    }
    arch.len() >= 2 && arch.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A suite or archive name (`stable`, `bookworm-security`): one component, no path separator.
fn is_debian_release(release: &str) -> bool {
    let mut bytes = release.bytes();
    match bytes.next() {
        Some(b) if b.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    release.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-'))
}

/// A Debian version (epoch, upstream, revision) or apt's `installed`, `candidate`, or `newest`.
fn is_debian_version(version: &str) -> bool {
    if matches!(version, "installed" | "candidate" | "newest") {
        return true;
    }
    let rest = match version.split_once(':') {
        Some((epoch, rest)) => {
            if epoch.is_empty() || !epoch.bytes().all(|b| b.is_ascii_digit()) {
                return false;
            }
            rest
        }
        None => version,
    };
    let mut bytes = rest.bytes();
    match bytes.next() {
        Some(b) if b.is_ascii_digit() => {}
        _ => return false,
    }
    rest.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'~' | b'-'))
}

/// An apt pattern (`apt-patterns(7)`): `?name`, `~i`, grouping, `!`, and `|`. A pattern apt
/// matches against the cache. Any `/` is rejected, because that word is a path once the shell
/// expands it, and apt's own file operands are paths rather than patterns.
fn is_apt_pattern(token: &str) -> bool {
    if token.is_empty() || token.contains('/') {
        return false;
    }
    let bytes = token.as_bytes();
    let mut i = 0;
    parse_pattern_or(bytes, &mut i, 0) && i == bytes.len()
}

const PATTERN_DEPTH: u32 = 8;

fn parse_pattern_or(bytes: &[u8], i: &mut usize, depth: u32) -> bool {
    if !parse_pattern_and(bytes, i, depth) {
        return false;
    }
    while *i < bytes.len() && bytes[*i] == b'|' {
        *i += 1;
        if !parse_pattern_and(bytes, i, depth) {
            return false;
        }
    }
    true
}

fn parse_pattern_and(bytes: &[u8], i: &mut usize, depth: u32) -> bool {
    if !parse_pattern_term(bytes, i, depth) {
        return false;
    }
    while *i < bytes.len() && matches!(bytes[*i], b'!' | b'(' | b'~' | b'?') {
        if !parse_pattern_term(bytes, i, depth) {
            return false;
        }
    }
    true
}

fn parse_pattern_term(bytes: &[u8], i: &mut usize, depth: u32) -> bool {
    if depth > PATTERN_DEPTH || *i >= bytes.len() {
        return false;
    }
    match bytes[*i] {
        b'!' => {
            *i += 1;
            parse_pattern_term(bytes, i, depth + 1)
        }
        b'(' => {
            *i += 1;
            if !parse_pattern_or(bytes, i, depth + 1) {
                return false;
            }
            if *i < bytes.len() && bytes[*i] == b')' {
                *i += 1;
                true
            } else {
                false
            }
        }
        b'~' => parse_pattern_short(bytes, i),
        b'?' => parse_pattern_question(bytes, i, depth),
        _ => false,
    }
}

fn parse_pattern_short(bytes: &[u8], i: &mut usize) -> bool {
    if *i >= bytes.len() || bytes[*i] != b'~' {
        return false;
    }
    *i += 1;
    if *i >= bytes.len() {
        return false;
    }
    let letter = bytes[*i];
    *i += 1;
    if matches!(letter, b'F' | b'T' | b'i' | b'M' | b'b' | b'c' | b'E' | b'g' | b'o' | b'U' | b'v') {
        return true;
    }
    if matches!(letter, b'n' | b'r' | b'A' | b'O' | b's' | b'e' | b'V' | b'p' | b'D' | b'R') {
        return parse_pattern_payload(bytes, i, true);
    }
    false
}

fn parse_pattern_question(bytes: &[u8], i: &mut usize, depth: u32) -> bool {
    if *i >= bytes.len() || bytes[*i] != b'?' {
        return false;
    }
    *i += 1;
    let start = *i;
    while *i < bytes.len() && (bytes[*i].is_ascii_alphanumeric() || bytes[*i] == b'-') {
        *i += 1;
    }
    if *i == start {
        return false;
    }
    let Ok(ident) = std::str::from_utf8(&bytes[start..*i]) else {
        return false;
    };
    match ident {
        "automatic" | "broken" | "config-files" | "essential" | "false" | "garbage" | "installed" | "obsolete" | "phasing" | "security"
        | "true" | "upgradable" | "virtual" => true,
        "architecture" | "archive" | "codename" | "exact-name" | "name" | "origin" | "priority" | "section" | "source-package"
        | "source-version" | "version" => parse_pattern_paren_payload(bytes, i),
        "all-versions"
        | "and"
        | "any-version"
        | "breaks"
        | "conflicts"
        | "depends"
        | "enhances"
        | "narrow"
        | "not"
        | "obsoletes"
        | "or"
        | "pre-depends"
        | "predepends"
        | "recommends"
        | "replaces"
        | "reverse-breaks"
        | "reverse-conflicts"
        | "reverse-depends"
        | "reverse-enhances"
        | "reverse-obsoletes"
        | "reverse-pre-depends"
        | "reverse-predepends"
        | "reverse-recommends"
        | "reverse-replaces"
        | "reverse-suggests"
        | "suggests" => parse_pattern_paren_list(bytes, i, depth),
        _ => false,
    }
}

/// The argument of a short pattern, through the next top-level `|`, `,`, or `)`.
fn parse_pattern_payload(bytes: &[u8], i: &mut usize, stop_at_comma: bool) -> bool {
    let start = *i;
    let mut depth = 0i32;
    while *i < bytes.len() {
        match bytes[*i] {
            b'/' => return false,
            b'(' => {
                depth += 1;
                *i += 1;
            }
            b')' if depth == 0 => break,
            b')' => {
                depth -= 1;
                *i += 1;
            }
            b'|' if depth == 0 => break,
            b',' if depth == 0 && stop_at_comma => break,
            _ => *i += 1,
        }
    }
    *i > start && depth == 0
}

fn parse_pattern_paren_payload(bytes: &[u8], i: &mut usize) -> bool {
    if *i >= bytes.len() || bytes[*i] != b'(' {
        return false;
    }
    *i += 1;
    if !parse_pattern_payload(bytes, i, false) {
        return false;
    }
    if *i < bytes.len() && bytes[*i] == b')' {
        *i += 1;
        true
    } else {
        false
    }
}

fn skip_pattern_space(bytes: &[u8], i: &mut usize) {
    while *i < bytes.len() && bytes[*i] == b' ' {
        *i += 1;
    }
}

fn parse_pattern_paren_list(bytes: &[u8], i: &mut usize, depth: u32) -> bool {
    if *i >= bytes.len() || bytes[*i] != b'(' {
        return false;
    }
    *i += 1;
    skip_pattern_space(bytes, i);
    if !parse_pattern_or(bytes, i, depth + 1) {
        return false;
    }
    loop {
        skip_pattern_space(bytes, i);
        if *i < bytes.len() && bytes[*i] == b',' {
            *i += 1;
            skip_pattern_space(bytes, i);
            if !parse_pattern_or(bytes, i, depth + 1) {
                return false;
            }
            continue;
        }
        break;
    }
    skip_pattern_space(bytes, i);
    if *i < bytes.len() && bytes[*i] == b')' {
        *i += 1;
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    proptest::proptest! {
        /// A generated package name, with one selector, matches. A path prefix or a second slash does not.
        #[test]
        fn a_package_name_matches_and_a_path_spelling_does_not(
            name in "[a-z0-9][a-z0-9+.-]{1,16}",
            arch in "[a-z0-9][a-z0-9-]{1,8}",
            version in "[0-9][A-Za-z0-9.+~-]{0,12}",
            release in "[A-Za-z0-9][A-Za-z0-9.+-]{0,12}",
        ) {
            let with_arch = format!("{name}:{arch}");
            let with_version = format!("{name}={version}");
            let with_release = format!("{name}/{release}");
            let dot_slash = format!("./{name}");
            let absolute = format!("/{name}");
            let home = format!("~/{name}");
            let climb = format!("{name}/../{release}");
            proptest::prop_assert!(is_debian_package_operand(&name));
            proptest::prop_assert!(is_debian_package_operand(&with_arch));
            proptest::prop_assert!(is_debian_package_operand(&with_version));
            proptest::prop_assert!(is_debian_package_operand(&with_release));
            proptest::prop_assert!(!is_debian_package_operand(&dot_slash));
            proptest::prop_assert!(!is_debian_package_operand(&absolute));
            proptest::prop_assert!(!is_debian_package_operand(&home));
            proptest::prop_assert!(!is_debian_package_operand(&climb));
        }
    }
}
