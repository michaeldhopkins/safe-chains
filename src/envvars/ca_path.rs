use crate::verdict::{SafetyLevel, Verdict};

const SYSTEM_CA_FILES: &[&str] = &[
    "/etc/ssl/cert.pem", "/private/etc/ssl/cert.pem", "/etc/ssl/ca-bundle.pem", "/private/etc/ssl/ca-bundle.pem", "/etc/pki/tls/cert.pem",
];

const SYSTEM_CA_DIRS: &[&str] = &[
    "/etc/ssl/certs", "/private/etc/ssl/certs", "/etc/pki/tls/certs", "/etc/pki/ca-trust/extracted", "/etc/ca-certificates/extracted",
    "/var/lib/ca-certificates", "/usr/share/ca-certificates", "/usr/local/share/ca-certificates", "/System/Library/OpenSSL",
];

/// Judges a certificate bundle file or CA directory list.
///
/// Only the operating system's own CA stores are approved; paths inside the project, temporary
/// folders, `$HOME`, or unknown directories can be written by an agent and ask.
pub(super) fn ca_path_verdict(value: &str, split_list: bool) -> Verdict {
    if split_list {
        let mut saw_any = false;
        for element in value.split(':').filter(|s| !s.is_empty()) {
            saw_any = true;
            if !single_ca_path_allowed(element) {
                return Verdict::Denied;
            }
        }
        if saw_any { Verdict::Allowed(SafetyLevel::Inert) } else { Verdict::Denied }
    } else if single_ca_path_allowed(value) {
        Verdict::Allowed(SafetyLevel::Inert)
    } else {
        Verdict::Denied
    }
}

/// Conda's `CONDA_SSL_VERIFY` takes either a boolean toggle or a CA path.
pub(super) fn ca_or_verify_bool_verdict(value: &str) -> Verdict {
    if matches!(value.to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "on") || single_ca_path_allowed(value) {
        Verdict::Allowed(SafetyLevel::Inert)
    } else {
        Verdict::Denied
    }
}

pub(super) fn single_ca_path_allowed(path: &str) -> bool {
    if path.is_empty()
        || !path.starts_with('/')
        || path.contains(['\0', '*', '?', '[', '$', ':', '~'])
        || path.contains("__SAFE_CHAINS_")
        || path.split('/').any(|seg| seg == "..")
        || crate::engine::resolve::is_unpinnable(path)
    {
        return false;
    }
    let placed = crate::pathctx::place(path, None);
    let spelled = trim_trailing_slashes(placed.spelled());
    let judged = trim_trailing_slashes(placed.judged());
    is_system_ca_path(spelled) && is_system_ca_path(judged)
}

fn trim_trailing_slashes(path: &str) -> &str {
    match path.trim_end_matches('/') {
        "" if path.starts_with('/') => "/",
        trimmed => trimmed,
    }
}

fn is_system_ca_path(path: &str) -> bool {
    if SYSTEM_CA_FILES.contains(&path) {
        return true;
    }
    SYSTEM_CA_DIRS
        .iter()
        .any(|dir| path == *dir || path.strip_prefix(dir).is_some_and(|rest| rest.starts_with('/')))
}

#[cfg(test)]
#[path = "ca_path_tests.rs"]
mod tests;
