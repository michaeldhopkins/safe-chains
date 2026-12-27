use super::{CwdSource, HookInput, envelope_dirs};

impl HookInput {
    pub(in crate::targets) fn with_omitted_folder_roots(mut self, roots: Vec<String>) -> Self {
        self.omitted_folder_roots = Some(roots);
        self
    }

    pub fn omitted_folder_roots(&self) -> Option<&[String]> {
        self.omitted_folder_roots.as_deref()
    }

    pub fn with_folder(&self, dir: &str) -> Self {
        let reported = if std::path::Path::new(dir).is_dir() { dir.to_string() } else { String::new() };
        let dirs = envelope_dirs(self.root.clone(), Some(reported), CwdSource::Model, None);
        Self { cwd: dirs.cwd, cwd_declared: dirs.cwd_declared, omitted_folder_roots: None, ..self.clone() }
    }
}

pub(super) fn is_a_plain_folder(dir: &str) -> bool {
    let plain = |d: &str| {
        d.starts_with('/')
            && d != "/"
            && !d.contains('$')
            && !d.contains("__SAFE_CHAINS_")
            && d.split('/').all(|part| part != "." && part != "..")
            && !crate::engine::resolve::regions::names_a_secret_text(d)
    };
    plain(dir) && std::fs::canonicalize(dir).is_ok_and(|real| real.is_dir() && real.to_str().is_some_and(plain))
}
