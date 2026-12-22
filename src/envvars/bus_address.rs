use crate::verdict::{SafetyLevel, Verdict};

/// A D-Bus address list. Several addresses are separated by `;`. Allowed only when every address
/// is a plain local socket: the `unix` transport with exactly one of `path` or `abstract`, and an
/// optional `guid`.
pub(super) fn bus_address_verdict(value: &str) -> Verdict {
    if value.split(';').all(unix_socket) { Verdict::Allowed(SafetyLevel::Inert) } else { Verdict::Denied }
}

fn unix_socket(address: &str) -> bool {
    let Some(body) = address.strip_prefix("unix:") else {
        return false;
    };
    if body.is_empty() {
        return false;
    }
    let mut saw_socket = false;
    let mut saw_guid = false;
    for item in body.split(',') {
        let Some((key, raw)) = item.split_once('=') else {
            return false;
        };
        if !unix_key(key) {
            return false;
        }
        let Some(decoded) = unescape(raw) else {
            return false;
        };
        if decoded.is_empty() {
            return false;
        }
        match key {
            "path" | "abstract" if !saw_socket => saw_socket = true,
            "guid" if !saw_guid => saw_guid = true,
            _ => return false,
        }
    }
    saw_socket
}

fn unix_key(key: &str) -> bool {
    !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn unescape(raw: &str) -> Option<Vec<u8>> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = *bytes.get(i + 1)?;
            let lo = *bytes.get(i + 2)?;
            let decoded = hex_byte(hi, lo)?;
            if decoded == 0 {
                return None;
            }
            out.push(decoded);
            i += 3;
        } else if optional_byte(bytes[i]) {
            out.push(bytes[i]);
            i += 1;
        } else {
            return None;
        }
    }
    Some(out)
}

fn hex_byte(hi: u8, lo: u8) -> Option<u8> {
    Some((hex_digit(hi)? << 4) | hex_digit(lo)?)
}

fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Bytes a D-Bus address value may leave unescaped. Anything else, including `;`, must be `%` and
/// two hex digits, so a raw `;` is always a separator between addresses.
fn optional_byte(b: u8) -> bool {
    matches!(b, b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' | b'-' | b'_' | b'/' | b'.' | b'\\' | b'*')
}

#[cfg(test)]
#[path = "bus_address_tests.rs"]
mod tests;
