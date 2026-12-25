use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::engine::facet::LocalLocus;
use crate::engine::resolve::regions::opencode_places::{Asked, OpenCodePlaces, gather_homes, normalize_lexical, resolve_physical};
use crate::engine::resolve::{locus, regions};
use crate::pathctx;
use crate::targets::{GatedPolicy, HookDirs, HookEnvelopeDirs, HookFormat, HookInput, HookResponse, ParseError, hook_dirs};

pub(crate) const MSG_INVALID_EDIT: &str = "safe-chains: file edit had invalid or missing paths; confirm before running.";
pub(crate) const MSG_PROTECTED_OPENCODE_EDIT: &str =
    "safe-chains: this edit changes OpenCode's settings or plugins, which could turn safe-chains off; confirm before running.";
pub(crate) const MSG_PROTECTED_SAFE_CHAINS_EDIT: &str =
    "safe-chains: this edit changes safe-chains' rules or program; confirm before running.";
pub(crate) const MSG_PROTECTED_REGION_EDIT: &str = "safe-chains: this edit targets a protected path; confirm before running.";

const OPENCODE_SEGMENT_NAMES: &[&str] = &["opencode.json", "opencode.jsonc", ".opencode"];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum ProtectionKind {
    Safe,
    ProtectedRegion,
    SafeChains,
    OpenCode,
}

impl ProtectionKind {
    fn message(self) -> &'static str {
        match self {
            ProtectionKind::Safe => "",
            ProtectionKind::OpenCode => MSG_PROTECTED_OPENCODE_EDIT,
            ProtectionKind::SafeChains => MSG_PROTECTED_SAFE_CHAINS_EDIT,
            ProtectionKind::ProtectedRegion => MSG_PROTECTED_REGION_EDIT,
        }
    }
}

#[derive(Deserialize)]
struct CheckEditEnvelope {
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    paths: Option<Vec<String>>,
    #[serde(default)]
    root: Option<String>,
}

struct PathAnchor {
    lexical: PathBuf,
    physical: PathBuf,
}

struct ProtectedAnchors {
    opencode: OpenCodePlaces,
    safe_chains_configs: Vec<PathAnchor>,
    safe_chains_bins: Vec<PathAnchor>,
}

fn push_unique_anchor(list: &mut Vec<PathAnchor>, raw: PathBuf) {
    let lexical = normalize_lexical(&raw);
    let physical = resolve_physical(&lexical);
    if list.iter().any(|a| a.lexical == lexical && a.physical == physical) {
        return;
    }
    list.push(PathAnchor { lexical, physical });
}

impl ProtectedAnchors {
    fn gather(cwd: &Path, root: &Path) -> Self {
        let mut safe_chains_configs = Vec::new();
        let mut safe_chains_bins = Vec::new();

        for home in gather_homes() {
            push_unique_anchor(&mut safe_chains_configs, home.join(".config").join("safe-chains.toml"));
        }
        for folder in cwd.ancestors().chain(root.ancestors()) {
            push_unique_anchor(&mut safe_chains_configs, folder.join(".safe-chains.toml"));
        }

        if let Ok(exe) = std::env::current_exe() {
            push_unique_anchor(&mut safe_chains_bins, exe);
        }
        if let Some(path_var) = std::env::var_os("PATH") {
            // A folder with no `safe-chains` in it yet still counts: one planted there would be run.
            for dir in std::env::split_paths(&path_var) {
                push_unique_anchor(&mut safe_chains_bins, cwd.join(dir).join("safe-chains"));
            }
        }
        Self { opencode: OpenCodePlaces::gather(&[cwd.to_path_buf(), root.to_path_buf()]), safe_chains_configs, safe_chains_bins }
    }
}

/// Whether `candidate` could be `anchor`, comparing every folder by the rule the region shields use.
fn matches_anchor(candidate: &Path, anchor: &PathAnchor, fold: bool) -> bool {
    [&anchor.lexical, &anchor.physical].into_iter().any(|place| {
        candidate.components().count() == place.components().count()
            && candidate.components().zip(place.components()).all(|(part, expected)| {
                match (part.as_os_str().to_str(), expected.as_os_str().to_str()) {
                    (Some(p), Some(e)) => regions::metadata::could_be_the_component(p, e, fold),
                    _ => part == expected,
                }
            })
    })
}

fn placed_has_component(placed: &pathctx::Placed, names: &[&str], fold: bool) -> bool {
    for form in [placed.spelled(), placed.judged()] {
        for seg in form.split('/') {
            if !seg.is_empty() && names.iter().any(|n| regions::metadata::component_may_name(seg, n, fold)) {
                return true;
            }
        }
    }
    false
}

fn candidate_paths(raw: &str, cwd: &Path, placed_write: &pathctx::Placed, placed_rebind: &pathctx::Placed) -> Vec<PathBuf> {
    let mut raw_forms = vec![raw.to_string()];
    for placed in [placed_write, placed_rebind] {
        raw_forms.push(placed.spelled().to_string());
        raw_forms.push(placed.judged().to_string());
    }
    let homes = gather_homes();
    let mut out = Vec::new();
    for form in raw_forms {
        if form.is_empty() {
            continue;
        }
        let abs = if let Some(rest) = form.strip_prefix("~/") {
            match homes.first() {
                Some(home) => home.join(rest),
                None => continue,
            }
        } else if form.starts_with('/') {
            PathBuf::from(&form)
        } else {
            cwd.join(&form)
        };
        let lex = normalize_lexical(&abs);
        let phys = resolve_physical(&lex);
        if !out.contains(&lex) {
            out.push(lex);
        }
        if !out.contains(&phys) {
            out.push(phys);
        }
    }
    out
}

/// A file tool takes its path as written, so a `$` in it (`routes/$id.tsx`) is part of the name and
/// not a variable the shell has yet to fill in.
fn literal(path: &str) -> String {
    path.replace('$', "_")
}

fn classify_one_path(raw: &str, cwd: &Path, anchors: &ProtectedAnchors) -> ProtectionKind {
    if raw.is_empty() || raw.contains('\0') {
        return ProtectionKind::OpenCode;
    }
    let fold = regions::current_os() == "macos";
    let placed_write = pathctx::place(&literal(raw), Some(pathctx::anchor::Use::Write));
    let placed_rebind = pathctx::place(&literal(raw), Some(pathctx::anchor::Use::Rebind));
    let candidates = candidate_paths(raw, cwd, &placed_write, &placed_rebind);

    let as_written = Asked { shell: false, moves: false };
    let hits_opencode = placed_has_component(&placed_write, OPENCODE_SEGMENT_NAMES, fold)
        || placed_has_component(&placed_rebind, OPENCODE_SEGMENT_NAMES, fold)
        || anchors.opencode.unplaceable
        || candidates.iter().any(|c| anchors.opencode.covers(c, fold, as_written));
    if hits_opencode {
        return ProtectionKind::OpenCode;
    }

    let hits_safe_chains = placed_has_component(&placed_write, &[".safe-chains.toml"], fold)
        || placed_has_component(&placed_rebind, &[".safe-chains.toml"], fold)
        || candidates.iter().any(|c| {
            anchors
                .safe_chains_configs
                .iter()
                .chain(&anchors.safe_chains_bins)
                .any(|f| matches_anchor(c, f, fold))
        });
    if hits_safe_chains {
        return ProtectionKind::SafeChains;
    }

    // The shell gate's own rule for a write: past the workspace, temp and a sibling project, ask.
    // A link with a `$` in its name is not followed once the name is rewritten, so follow it first.
    let linked = raw.contains('$').then(|| resolve_physical(&cwd.join(raw)));
    let linked = linked.as_deref().and_then(Path::to_str);
    if [Some(raw), linked]
        .into_iter()
        .flatten()
        .any(|p| locus::write_locus(&literal(p)) > LocalLocus::Adjacent)
    {
        return ProtectionKind::ProtectedRegion;
    }
    ProtectionKind::Safe
}

pub(crate) fn check_edit_paths(
    format: &dyn HookFormat,
    stdin: &str,
    explicit_root: Option<&str>,
    deny_unapproved: bool,
) -> Result<Option<HookResponse>, ParseError> {
    let env: CheckEditEnvelope = serde_json::from_str(stdin).map_err(|_| ParseError::unparseable(MSG_INVALID_EDIT))?;
    let Some(cwd_str) = env.cwd.as_deref().filter(|c| !c.is_empty() && Path::new(c).is_absolute()) else {
        return Ok(None);
    };
    let Some(paths) = env.paths.as_deref().filter(|p| !p.is_empty()) else {
        return Ok(None);
    };
    if paths.iter().any(|p| p.is_empty() || p.contains('\0')) {
        return Ok(None);
    }
    let Some(root_str) = explicit_root.or(env.root.as_deref()).filter(|r| !r.is_empty() && Path::new(r).is_absolute()) else {
        return Ok(None);
    };
    let cwd_declared = !crate::targets::codex::is_the_root(root_str, cwd_str);
    let dirs_input = HookInput::new(
        String::new(),
        HookEnvelopeDirs { cwd: Some(cwd_str.to_string()), cwd_declared, root: env.root.clone() },
        None,
        None,
    );
    let dirs = hook_dirs(format, &dirs_input, explicit_root);
    if matches!(dirs, HookDirs::Unknown) {
        return Ok(None);
    }
    let _guard = pathctx::enter(dirs.path_ctx(None));
    let anchors = ProtectedAnchors::gather(Path::new(cwd_str), Path::new(root_str));
    let mut worst = ProtectionKind::Safe;
    for p in paths {
        let kind = classify_one_path(p, Path::new(cwd_str), &anchors);
        if kind > worst {
            worst = kind;
        }
    }
    if worst == ProtectionKind::Safe {
        return Ok(Some(HookResponse { stdout: serde_json::json!({ "effect": "allow" }).to_string(), exit_code: 0 }));
    }
    let msg = worst.message();
    if deny_unapproved && format.gated_policy() == GatedPolicy::Deny {
        Ok(Some(format.render_deny(msg)))
    } else {
        Ok(Some(format.render_ask(msg)))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::targets::Target;
    use crate::targets::opencode::OpenCodeTarget;

    #[test]
    fn protects_configured_dirs_files_binaries_and_allows_unrelated() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let base = tmp.path().canonicalize().expect("canon");
        let proj = base.join("projects/app");
        let unrel_dir = proj.join("cfg_dir");
        let custom_oc = base.join("custom_oc");
        let cfg_file = unrel_dir.join("my-custom.json");
        let real_cfg = base.join("real_sc.toml");
        let bin_real = base.join("bin/safe-chains-real");
        for d in [&unrel_dir, &custom_oc, bin_real.parent().expect("parent")] {
            std::fs::create_dir_all(d).expect("mkdir");
        }
        std::fs::write(&cfg_file, "{}").expect("write cfg");
        std::fs::write(&real_cfg, "").expect("write sc cfg");
        std::fs::write(&bin_real, "").expect("write bin");

        let mut anchors = ProtectedAnchors {
            opencode: OpenCodePlaces::of(&[&custom_oc], &[&cfg_file]),
            safe_chains_configs: Vec::new(),
            safe_chains_bins: Vec::new(),
        };
        push_unique_anchor(&mut anchors.safe_chains_configs, real_cfg.clone());
        push_unique_anchor(&mut anchors.safe_chains_bins, bin_real.clone());

        let proj_str = proj.to_string_lossy().into_owned();
        let _h = pathctx::enter(pathctx::PathCtx::new(Some(proj_str.clone()), pathctx::Root::Known(proj_str), None));

        assert_eq!(classify_one_path("notes.txt", &proj, &anchors), ProtectionKind::Safe);
        assert_eq!(classify_one_path("cfg_dir/unrelated.txt", &proj, &anchors), ProtectionKind::Safe);
        assert_eq!(classify_one_path("opencode.j\u{017f}on", &proj, &anchors), ProtectionKind::OpenCode);
        assert_eq!(classify_one_path(".\u{ff4f}pencode/plugins/p.js", &proj, &anchors), ProtectionKind::OpenCode);
        assert_eq!(classify_one_path("cfg_dir/my-cu\u{017f}tom.json", &proj, &anchors), ProtectionKind::OpenCode);
        assert_eq!(classify_one_path(&custom_oc.join("plugins/x.js").to_string_lossy(), &proj, &anchors), ProtectionKind::OpenCode);
        assert_eq!(classify_one_path(".\u{017f}afe-chains.toml", &proj, &anchors), ProtectionKind::SafeChains);
        assert_eq!(classify_one_path(&real_cfg.to_string_lossy(), &proj, &anchors), ProtectionKind::SafeChains);
        assert_eq!(classify_one_path(&bin_real.to_string_lossy(), &proj, &anchors), ProtectionKind::SafeChains);
        assert_eq!(classify_one_path(".git/hooks/pre-commit", &proj, &anchors), ProtectionKind::ProtectedRegion);

        let fmt = OpenCodeTarget.hook_format().expect("fmt");
        let bad = check_edit_paths(fmt, r#"{"cwd":"rel","paths":["a"]}"#, None, false).expect("check");
        assert!(bad.is_none());
    }

    proptest! {
        #[test]
        fn non_ascii_variant_of_protected_name_always_asks(
            use_long_s in any::<bool>(),
            target in prop_oneof![
                Just("opencode.json"),
                Just("opencode.jsonc"),
                Just(".opencode"),
                Just(".safe-chains.toml"),
            ],
        ) {
            let mut mutated = String::new();
            let mut replaced = false;
            for ch in target.chars() {
                if !replaced && ch == 's' && use_long_s {
                    mutated.push('\u{017f}');
                    replaced = true;
                } else if !replaced && ch == 'o' && !use_long_s {
                    mutated.push('\u{ff4f}');
                    replaced = true;
                } else {
                    mutated.push(ch);
                }
            }
            if replaced {
                let fold = regions::current_os() == "macos";
                prop_assert!(regions::metadata::component_may_name(&mutated, target, fold));
            }
        }
    }
}
