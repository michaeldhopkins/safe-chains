use std::sync::LazyLock;

static BOOT_VOLUME_LINKS: LazyLock<Vec<String>> = LazyLock::new(discover_boot_volume_links);

#[cfg(target_os = "macos")]
fn discover_boot_volume_links() -> Vec<String> {
    let Ok(entries) = std::fs::read_dir("/Volumes") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|ft| ft.is_symlink()) && links_to_slash(&entry.path()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
}

#[cfg(not(target_os = "macos"))]
fn discover_boot_volume_links() -> Vec<String> {
    vec!["Macintosh HD".to_string()]
}

#[cfg(target_os = "macos")]
fn links_to_slash(path: &std::path::Path) -> bool {
    use std::path::{Component, Path, PathBuf};
    let mut cur = path.to_path_buf();
    for _ in 0..40 {
        let Ok(target) = std::fs::read_link(&cur) else {
            return false;
        };
        let next = if target.is_absolute() { target } else { cur.parent().unwrap_or(Path::new("/")).join(target) };
        let mut parts = Vec::new();
        for comp in next.components() {
            match comp {
                Component::RootDir | Component::CurDir => {}
                Component::ParentDir => {
                    parts.pop();
                }
                Component::Normal(s) => parts.push(s.to_os_string()),
                Component::Prefix(_) => return false,
            }
        }
        if parts.is_empty() {
            return true;
        }
        cur = parts.into_iter().fold(PathBuf::from("/"), |mut acc, p| {
            acc.push(p);
            acc
        });
    }
    false
}

pub(in crate::pathctx) fn is_boot_volume_link(name: &str) -> bool {
    use crate::engine::resolve::regions::unicode_spelling::may_be_one_name;
    BOOT_VOLUME_LINKS.iter().any(|link| may_be_one_name(name, link))
}
