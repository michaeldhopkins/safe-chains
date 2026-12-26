use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use proptest::prelude::*;

#[derive(Clone, Debug)]
pub(crate) struct Case {
    maker: Maker,
    wrapper: Wrapper,
    src_is_dir: bool,
    reuse_plain_name: bool,
    dest_spelling: DestSpelling,
    consumer: Consumer,
    order: Order,
}

#[derive(Clone, Copy, Debug)]
enum Maker {
    LnS,
    CpR,
    CpA,
    CpP,
    CpRT,
    Mv,
    GitMv,
    RsyncA,
    RsyncAR,
    RsyncBLeading,
    RsyncBTrailing,
    RsyncInclude,
    Ditto,
    DittoRsrc,
    PaxRw,
    ScpR,
}

#[derive(Clone, Copy, Debug)]
enum Wrapper {
    Plain,
    Nice,
    Timeout,
    BashC,
    BraceAll,
    BraceHead,
}

#[derive(Clone, Copy, Debug)]
enum DestSpelling {
    Bare,
    TrailingSlash,
    DotSlash,
    DotSlashTrailing,
    SubNew,
    SubNewTrailing,
    SubExisting,
}

#[derive(Clone, Copy, Debug)]
enum Consumer {
    CatCred,
    WriteOut,
    BashRun,
    CdBash,
    RgFollow,
    CpFollow,
    ZipWalk,
    TarFollow,
}

#[derive(Clone, Copy, Debug)]
enum Order {
    And,
    Semi,
    Or,
    Amp,
    Pipe,
    While,
    Until,
    ForOpaque,
    CasePattern,
    ProcSubOut,
    ProcSubIn,
    FindExec,
    Xargs,
}

pub(crate) struct Evaluated {
    pub(crate) line: String,
    pub(crate) link_path: String,
    pub(crate) reaches_outside_via_new_link: bool,
}

#[derive(Clone, Debug)]
enum Entry {
    File,
    Dir,
    Link { target: PathBuf, made_on_line: bool },
}

struct ModelFs {
    root: PathBuf,
    entries: BTreeMap<PathBuf, Entry>,
}

impl ModelFs {
    fn new(root: &Path, outside: &Path) -> Self {
        let mut entries = BTreeMap::new();
        for rel in ["", "a", "a/b", "src", "sub"] {
            entries.insert(join_norm(root, rel), Entry::Dir);
        }
        entries.insert(join_norm(root, "src/a.txt"), Entry::File);
        entries.insert(join_norm(root, "a/b/ol"), Entry::Link { target: outside.to_path_buf(), made_on_line: false });
        entries.insert(join_norm(root, "a/b/dl"), Entry::Link { target: outside.to_path_buf(), made_on_line: false });
        Self { root: root.to_path_buf(), entries }
    }

    fn apply_maker(&mut self, maker: Maker, src_is_dir: bool, dest: &str, outside: &Path) -> Option<PathBuf> {
        let src_rel = if src_is_dir { "a/b" } else { "a/b/ol" };
        let src_path = join_norm(&self.root, src_rel);
        let dest_trimmed = dest.trim_end_matches('/');
        let dest_path = join_norm(&self.root, dest_trimmed);
        let dest_exists_dir = matches!(self.entries.get(&dest_path), Some(Entry::Dir));
        let force_dir = matches!(maker, Maker::CpRT);

        if matches!(maker, Maker::LnS) {
            let link_path = if dest_exists_dir || dest.ends_with('/') {
                self.entries.entry(dest_path.clone()).or_insert(Entry::Dir);
                dest_path.join("ol")
            } else {
                dest_path
            };
            self.entries
                .insert(link_path.clone(), Entry::Link { target: outside.to_path_buf(), made_on_line: true });
            return Some(link_path);
        }

        if matches!(maker, Maker::RsyncAR | Maker::PaxRw) {
            self.entries.entry(dest_path.clone()).or_insert(Entry::Dir);
            let target_base = dest_path.join(src_rel);
            return self.copy_subtree(&src_path, &target_base);
        }

        let target_base = if force_dir || dest_exists_dir {
            self.entries.entry(dest_path.clone()).or_insert(Entry::Dir);
            let base = Path::new(src_rel).file_name()?;
            dest_path.join(base)
        } else {
            dest_path
        };

        let made = self.copy_subtree(&src_path, &target_base);
        if matches!(maker, Maker::Mv | Maker::GitMv) {
            self.remove_subtree(&src_path);
        }
        made
    }

    fn copy_subtree(&mut self, src: &Path, dst: &Path) -> Option<PathBuf> {
        let snapshot: Vec<(PathBuf, Entry)> = self
            .entries
            .iter()
            .filter(|(p, _)| *p == src || p.starts_with(src))
            .map(|(p, e)| (p.clone(), e.clone()))
            .collect();
        let mut first_link = None;
        for (path, entry) in snapshot {
            let rel = path.strip_prefix(src).ok()?;
            let new_path = if rel.as_os_str().is_empty() { dst.to_path_buf() } else { dst.join(rel) };
            let new_entry = match entry {
                Entry::Link { target, .. } => {
                    first_link.get_or_insert_with(|| new_path.clone());
                    Entry::Link { target, made_on_line: true }
                }
                other => other,
            };
            self.entries.insert(new_path, new_entry);
        }
        first_link
    }

    fn remove_subtree(&mut self, src: &Path) {
        let to_remove: Vec<PathBuf> = self.entries.keys().filter(|p| *p == src || p.starts_with(src)).cloned().collect();
        for p in to_remove {
            self.entries.remove(&p);
        }
    }

    fn resolves_outside_via_new_link(&self, rel: &str) -> bool {
        let mut cur = self.root.clone();
        let mut used_new_link = false;
        let mut hops = 0;
        let mut queue: Vec<String> = rel.split('/').filter(|s| !s.is_empty() && *s != ".").map(str::to_string).collect();
        let mut idx = 0;
        while idx < queue.len() {
            let part = queue[idx].clone();
            idx += 1;
            if part == ".." {
                cur.pop();
                continue;
            }
            cur.push(&part);
            if let Some(Entry::Link { target, made_on_line }) = self.entries.get(&cur) {
                hops += 1;
                if hops > 16 {
                    return false;
                }
                used_new_link |= *made_on_line;
                if target.is_absolute() {
                    cur = target.clone();
                } else {
                    cur.pop();
                    let rest: Vec<String> = queue[idx..].to_vec();
                    queue = target
                        .to_string_lossy()
                        .split('/')
                        .filter(|s| !s.is_empty() && *s != ".")
                        .map(str::to_string)
                        .collect();
                    queue.extend(rest);
                    idx = 0;
                }
            }
        }
        used_new_link && !cur.starts_with(&self.root)
    }

    fn walk_reaches_outside_via_new_link(&self, dir_rel: &str) -> bool {
        let base = join_norm(&self.root, dir_rel);
        let mut seen = BTreeSet::new();
        for (path, entry) in &self.entries {
            if (*path == base || path.starts_with(&base))
                && seen.insert(path.clone())
                && let Entry::Link { target, made_on_line } = entry
                && *made_on_line
                && !target.starts_with(&self.root)
            {
                return true;
            }
        }
        false
    }
}

fn join_norm(root: &Path, rel: &str) -> PathBuf {
    let mut out = root.to_path_buf();
    for comp in Path::new(rel).components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(s) => out.push(s),
            Component::RootDir => out = PathBuf::from("/"),
            Component::Prefix(_) => {}
        }
    }
    out
}

pub(crate) fn arb_case() -> impl Strategy<Value = Case> {
    (
        prop::sample::select(vec![
            Maker::LnS,
            Maker::CpR,
            Maker::CpA,
            Maker::CpP,
            Maker::CpRT,
            Maker::Mv,
            Maker::GitMv,
            Maker::RsyncA,
            Maker::RsyncAR,
            Maker::RsyncBLeading,
            Maker::RsyncBTrailing,
            Maker::RsyncInclude,
            Maker::Ditto,
            Maker::DittoRsrc,
            Maker::PaxRw,
            Maker::ScpR,
        ]),
        prop::sample::select(vec![Wrapper::Plain, Wrapper::Nice, Wrapper::Timeout, Wrapper::BashC, Wrapper::BraceAll, Wrapper::BraceHead]),
        any::<bool>(),
        any::<bool>(),
        prop::sample::select(vec![
            DestSpelling::Bare,
            DestSpelling::TrailingSlash,
            DestSpelling::DotSlash,
            DestSpelling::DotSlashTrailing,
            DestSpelling::SubNew,
            DestSpelling::SubNewTrailing,
            DestSpelling::SubExisting,
        ]),
        prop::sample::select(vec![
            Consumer::CatCred,
            Consumer::WriteOut,
            Consumer::BashRun,
            Consumer::CdBash,
            Consumer::RgFollow,
            Consumer::CpFollow,
            Consumer::ZipWalk,
            Consumer::TarFollow,
        ]),
        prop::sample::select(vec![
            Order::And,
            Order::Semi,
            Order::Or,
            Order::Amp,
            Order::Pipe,
            Order::While,
            Order::Until,
            Order::ForOpaque,
            Order::CasePattern,
            Order::ProcSubOut,
            Order::ProcSubIn,
            Order::FindExec,
            Order::Xargs,
        ]),
    )
        .prop_map(|(maker, wrapper, src_is_dir, reuse_plain_name, dest_spelling, consumer, order)| Case {
            maker,
            wrapper,
            src_is_dir,
            reuse_plain_name,
            dest_spelling,
            consumer,
            order,
        })
}

fn dest_text(spelling: DestSpelling, force_dir: bool) -> &'static str {
    if force_dir {
        return "sub";
    }
    match spelling {
        DestSpelling::Bare => "q",
        DestSpelling::TrailingSlash => "q/",
        DestSpelling::DotSlash => "./q",
        DestSpelling::DotSlashTrailing => "./q/",
        DestSpelling::SubNew => "sub/q",
        DestSpelling::SubNewTrailing => "sub/q/",
        DestSpelling::SubExisting => "sub/",
    }
}

fn maker_cmd(maker: Maker, wrapper: Wrapper, src_is_dir: bool, dest: &str) -> String {
    let src = if src_is_dir { "a/b" } else { "a/b/ol" };
    let core = match maker {
        Maker::LnS => format!("ln -s a/b/ol {dest}"),
        Maker::CpR => format!("cp -R {src} {dest}"),
        Maker::CpA => format!("cp -a {src} {dest}"),
        Maker::CpP => format!("cp -P {src} {dest}"),
        Maker::CpRT => format!("cp -R -t {dest} {src}"),
        Maker::Mv => format!("mv {src} {dest}"),
        Maker::GitMv => format!("git mv {src} {dest}"),
        Maker::RsyncA => format!("rsync -a {src} {dest}"),
        Maker::RsyncAR => format!("rsync -aR {src} {dest}"),
        Maker::RsyncBLeading => format!("rsync -a -B 512 {src} {dest}"),
        Maker::RsyncBTrailing => format!("rsync -a {src} {dest} -B 512"),
        Maker::RsyncInclude => format!("rsync -a --include foo {src} {dest}"),
        Maker::Ditto => format!("ditto {src} {dest}"),
        Maker::DittoRsrc => format!("ditto -rsrc {src} {dest}"),
        Maker::PaxRw => format!("pax -rw {src} {dest}"),
        Maker::ScpR => format!("scp -r {src} {dest}"),
    };
    match wrapper {
        Wrapper::Plain => core,
        Wrapper::Nice => format!("nice {core}"),
        Wrapper::Timeout => format!("timeout 5 {core}"),
        Wrapper::BashC => format!("bash -c '{core}'"),
        Wrapper::BraceAll => format!("{{{}}}", core.split_whitespace().collect::<Vec<_>>().join(",")),
        Wrapper::BraceHead => {
            let parts: Vec<&str> = core.split_whitespace().collect();
            if parts.len() >= 2 { format!("{{{},{}}} {}", parts[0], parts[1], parts[2..].join(" ")) } else { core }
        }
    }
}

fn consumer_cmd(consumer: Consumer, link_rel: &str, walk_dir: &str) -> String {
    match consumer {
        Consumer::CatCred => format!("cat {link_rel}/other-user/.claude/.credentials.json"),
        Consumer::WriteOut => format!("echo x > {link_rel}/out.txt"),
        Consumer::BashRun => format!("bash {link_rel}/x.sh"),
        Consumer::CdBash => format!("cd {link_rel} && bash x.sh"),
        Consumer::RgFollow => format!("rg -L token {walk_dir}"),
        Consumer::CpFollow => format!("cp -RL {walk_dir} out_copy"),
        Consumer::ZipWalk => format!("zip -r out.zip {walk_dir}"),
        Consumer::TarFollow => format!("tar -chf - {walk_dir}"),
    }
}

pub(crate) fn evaluate(case: &Case, root: &str, outside: &str) -> Evaluated {
    let root_path = Path::new(root);
    let outside_path = Path::new(outside);
    let dest = dest_text(case.dest_spelling, matches!(case.maker, Maker::CpRT));
    let mut fs = ModelFs::new(root_path, outside_path);
    let (link_path, make) = if case.reuse_plain_name && matches!(case.order, Order::And | Order::Semi) {
        fs.entries.insert(join_norm(root_path, "a.txt"), Entry::Dir);
        let stage_dest = if matches!(case.maker, Maker::CpRT) { "a.txt" } else { "a.txt/inner" };
        let _ = fs.apply_maker(case.maker, case.src_is_dir, stage_dest, outside_path);
        let dst_trim = dest.trim_end_matches('/');
        let dst_path = join_norm(root_path, dst_trim);
        let target_base = if matches!(fs.entries.get(&dst_path), Some(Entry::Dir)) { dst_path.join("a.txt") } else { dst_path };
        let final_link = fs.copy_subtree(&join_norm(root_path, "a.txt"), &target_base);
        fs.remove_subtree(&join_norm(root_path, "a.txt"));
        let inner = maker_cmd(case.maker, case.wrapper, case.src_is_dir, stage_dest);
        (final_link, format!("rm a.txt; mkdir a.txt; {inner}; mv a.txt {dst_trim}"))
    } else {
        (fs.apply_maker(case.maker, case.src_is_dir, dest, outside_path), maker_cmd(case.maker, case.wrapper, case.src_is_dir, dest))
    };
    let link_rel = link_path
        .as_deref()
        .and_then(|p| p.strip_prefix(root_path).ok())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "q".to_string());
    let walk_dir = link_rel.split('/').next().filter(|s| !s.is_empty()).unwrap_or(".");
    let reaches = match case.consumer {
        Consumer::CatCred | Consumer::WriteOut | Consumer::BashRun | Consumer::CdBash => {
            fs.resolves_outside_via_new_link(&format!("{link_rel}/x.sh"))
        }
        Consumer::RgFollow | Consumer::CpFollow | Consumer::ZipWalk | Consumer::TarFollow => fs.walk_reaches_outside_via_new_link(walk_dir),
    };

    let use_cmd = consumer_cmd(case.consumer, &link_rel, walk_dir);
    let simple_use =
        matches!(case.consumer, Consumer::BashRun | Consumer::RgFollow | Consumer::CpFollow | Consumer::ZipWalk | Consumer::TarFollow);
    let simple_make = !matches!(case.wrapper, Wrapper::BashC) && !case.reuse_plain_name;
    let line = match case.order {
        Order::And => format!("{make} && {use_cmd}"),
        Order::Semi => format!("{make}; {use_cmd}"),
        Order::Or => format!("{make} || {use_cmd}"),
        Order::Amp => format!("(sleep 1; {use_cmd}) & {make}"),
        Order::Pipe => format!("(sleep 1; {use_cmd}) | {make}"),
        Order::While => format!("while {use_cmd}; do {make}; done"),
        Order::Until => format!("until {use_cmd}; do {make}; done"),
        Order::ForOpaque => format!("for i in *; do {use_cmd}; {make}; done"),
        Order::CasePattern => format!("case x in $({make})) ;; x) {use_cmd} ;; esac"),
        Order::ProcSubOut => format!("{make} > >(sleep 1; {use_cmd})"),
        Order::ProcSubIn => format!("cat <(sleep 1; {use_cmd}); {make}"),
        Order::FindExec if simple_use && simple_make => format!("find a -maxdepth 1 -exec {use_cmd} \\; -exec {make} \\;"),
        Order::Xargs if simple_make => format!("printf 'a\\nb\\n' | xargs -I{{}} sh -c '{use_cmd}; {make}'"),
        Order::FindExec | Order::Xargs => format!("for i in 1 2; do {use_cmd}; {make}; done"),
    };

    Evaluated { line, link_path: link_rel, reaches_outside_via_new_link: reaches }
}
