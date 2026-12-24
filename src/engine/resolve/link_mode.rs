//! Whether a command acts on a link named as its operand, or on what the link leads to.
//!
//! `cp -R link x` copies the link, `rsync -a link x` stores it, and `chmod -h` and `chflags -h`
//! change the link's own mode or flags: none of them opens the link's target. Their source operands
//! are placed without following the last component, as a rebind's are. A flag that makes them follow
//! links (`cp -L`, `rsync -L`) is looked for anywhere in a flag word, and a long one by any prefix,
//! so a misread flag can only make the command follow. A flag that makes them act on the link is
//! read word by word, stopping at a flag that takes a value, and is taken at its word only before
//! the first operand (`flag_region`): BSD programs stop there and GNU programs read on, so a line
//! the two read differently is judged both ways.
//!
//! A recursive command may still go into a folder named through a link: GNU `chmod -R` does unless a
//! `-P` stops it, and macOS `cp -r` (not GNU's) copies what links lead to. Another implementation of the
//! same name acts on the link, so such a command is judged both ways and the stricter answer stands.

pub(crate) mod flag_region;

struct Rule {
    /// Where the flags end for a program that stops at the first operand, for a command whose
    /// flags and operands are not told apart by the leading dash alone.
    grammar: Option<flag_region::Grammar<'static>>,
    walk: Walk,
    by_default: bool,
    both_readings: bool,
    itself_short: &'static [u8],
    itself_long: &'static [&'static str],
    walk_short: &'static [u8],
    walk_long: &'static [&'static str],
    follow_short: &'static [u8],
    follow_long: &'static [&'static str],
    valued_short: &'static [u8],
    valued_long: &'static [&'static str],
    valued2_short: &'static [u8],
}

/// How a recursive command enters a folder named through a link, where an implementation does: the
/// flags that make it recurse, the letters that send the walk into the link or keep it out, the
/// last one winning, and which holds with neither.
struct Walk {
    recurse_short: &'static [u8],
    recurse_long: &'static [&'static str],
    into_short: &'static [u8],
    out_short: &'static [u8],
    into_by_default: bool,
    /// The letters above also send the walk through the links it meets below the operand.
    follows_tree: bool,
}

const NO_WALK: Walk =
    Walk { recurse_short: b"", recurse_long: &[], into_short: b"", out_short: b"", into_by_default: false, follows_tree: false };

const NONE: Rule = Rule {
    grammar: None,
    walk: NO_WALK,
    by_default: false,
    both_readings: false,
    itself_short: b"",
    itself_long: &[],
    walk_short: b"",
    walk_long: &[],
    follow_short: b"",
    follow_long: &[],
    valued_short: b"",
    valued_long: &[],
    valued2_short: b"",
};

fn canonical_tool(cmd: &str) -> &str {
    let base = cmd.rsplit('/').next().unwrap_or(cmd);
    match crate::registry::canonical_name(base) {
        "gchown" => "chown",
        "gchgrp" => "chgrp",
        other => other,
    }
}

fn rule(name: &str) -> Option<Rule> {
    Some(match canonical_tool(name) {
        "touch" => Rule {
            itself_short: b"h",
            itself_long: &["--no-dereference"],
            valued_short: b"drtA",
            valued_long: &["--date", "--reference", "--time"],
            ..NONE
        },
        // macOS `cp -r` is `cp -RL`; GNU's copies links as links.
        "cp" => Rule {
            walk: Walk {
                recurse_short: b"Rr",
                recurse_long: &["--recursive"],
                into_short: if cfg!(target_os = "macos") { b"r" } else { b"" },
                out_short: b"P",
                follows_tree: true,
                ..NO_WALK
            },
            itself_short: b"Pd",
            itself_long: &["--no-dereference"],
            walk_short: b"Rra",
            walk_long: &["--recursive", "--archive"],
            follow_short: b"LH",
            follow_long: &["--dereference"],
            valued_short: b"St",
            valued_long: &["--suffix", "--target-directory", "--preserve"],
            // BSD `-S` takes no value, so the word after it may be the first operand.
            grammar: Some(flag_region::Grammar { valued_short: b"t", valued_long: &["--suffix", "--target-directory"], letters: None }),
            ..NONE
        },
        // GNU's `-H` default holds beside `-h`, which changes only what is done to a link itself.
        "chmod" => Rule {
            walk: Walk {
                recurse_short: b"R",
                recurse_long: &["--recursive"],
                into_short: b"HL",
                out_short: b"P",
                into_by_default: true,
                ..NO_WALK
            },
            itself_short: b"h",
            itself_long: &["--no-dereference"],
            walk_short: b"R",
            walk_long: &["--recursive"],
            follow_short: b"LH",
            follow_long: &["--dereference"],
            valued_long: &["--reference"],
            // A dash word with a mode letter (`-w`) is the mode, which BSD reads as the first operand.
            grammar: Some(flag_region::Grammar { valued_short: b"", valued_long: &["--reference"], letters: Some(b"CEHILNPRVcfhinv") }),
            ..NONE
        },
        "chown" => Rule {
            itself_short: b"h",
            itself_long: &["--no-dereference"],
            walk_short: b"R",
            walk_long: &["--recursive"],
            follow_short: b"LH",
            follow_long: &["--dereference"],
            valued_long: &["--from", "--reference"],
            ..NONE
        },
        "chgrp" => Rule {
            itself_short: b"h",
            itself_long: &["--no-dereference"],
            walk_short: b"R",
            walk_long: &["--recursive"],
            follow_short: b"LH",
            follow_long: &["--dereference"],
            valued_long: &["--reference"],
            ..NONE
        },
        "chflags" => Rule { itself_short: b"h", follow_short: b"LH", ..NONE },
        "xattr" => Rule { itself_short: b"s", valued_short: b"pd", valued2_short: b"w", ..NONE },
        "diff" => Rule {
            both_readings: true,
            itself_long: &["--no-dereference"],
            valued_short: b"DFUXI",
            valued_long: &[
                "--context", "--exclude", "--exclude-from", "--from-file", "--label", "--palette", "--starting-file", "--tabsize",
                "--to-file", "--unified", "--width",
            ],
            ..NONE
        },
        "rsync" => {
            Rule { by_default: true, follow_short: b"Lk", follow_long: &["--copy-links", "--copy-unsafe-links", "--copy-dirlinks"], ..NONE }
        }
        _ => return None,
    })
}

/// Whether a command given a link as a source operand acts on the link itself, on what it leads to,
/// or on either, by implementation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Reading {
    Follow,
    OnLink,
    Either,
}

/// The arguments as a program that reads flags anywhere sees them, and those of them a program that
/// stops at the first operand reads.
fn leading_words<'a, 'w>(rule: &Rule, args: &'a [&'w str]) -> &'a [&'w str] {
    rule.grammar.map_or(args, |grammar| &args[..flag_region::leading(args, grammar)])
}

/// How the command `words` (its name first) reads a link named as a source operand.
pub(crate) fn reading(words: &[&str]) -> Reading {
    let Some((name, args)) = words.split_first() else { return Reading::Follow };
    let Some(rule) = rule(name) else { return Reading::Follow };
    let stopped = leading_words(&rule, args);
    // Without a grammar, the scan itself stops at the first word that is not a flag.
    let bsd = scan(&rule, stopped, rule.grammar.is_some());
    let gnu = scan(&rule, args, true);
    if rule.both_readings && (bsd.0 || gnu.0) {
        return Reading::Either;
    }
    match (bsd.0, gnu.0) {
        (false, false) => Reading::Follow,
        // A follow flag that a later one seems to undo, or a walk into the named link.
        (true, true) if follows(&rule, args) || enters_a_named_link(&rule, args) || enters_a_named_link(&rule, stopped) => {
            Reading::Either
        }
        (true, true) => Reading::OnLink,
        _ => Reading::Either,
    }
}

/// Whether the command `words` (its name first) acts on a link named as a source operand.
#[cfg(test)]
pub(crate) fn acts_on_link(words: &[&str]) -> bool {
    reading(words) == Reading::OnLink
}

/// Whether the command `words` follows links while it walks a tree (`cp -RL`, `cp -r`, `rsync -L`).
pub(crate) fn follows_links(words: &[&str]) -> bool {
    let Some((name, args)) = words.split_first() else { return false };
    rule(name).is_some_and(|rule| {
        let tree = |args: &[&str]| rule.walk.follows_tree && enters_a_named_link(&rule, args);
        follows(&rule, args) || scan(&rule, args, true).1 || tree(args) || tree(leading_words(&rule, args))
    })
}

/// Whether some implementation's recursive walk goes into a folder named through a link. A letter in
/// a flag's value can send the walk in, never keep it out.
fn enters_a_named_link(rule: &Rule, words: &[&str]) -> bool {
    let walk = &rule.walk;
    let (mut recurses, mut into) = (false, walk.into_by_default);
    let mut next_is_value = false;
    for word in words.iter().take_while(|w| **w != "--") {
        let mut in_value = std::mem::take(&mut next_is_value);
        if let Some(long) = word.strip_prefix("--") {
            let (name, glued) = long.split_once('=').map_or((long, false), |(name, _)| (name, true));
            recurses |= name.len() >= 3 && walk.recurse_long.iter().any(|f| f[2..].starts_with(name));
            next_is_value = !glued && rule.valued_long.iter().any(|f| f[2..] == *name);
            continue;
        }
        let Some(cluster) = word.strip_prefix('-') else { continue };
        for (at, b) in cluster.bytes().enumerate() {
            recurses |= walk.recurse_short.contains(&b);
            into |= walk.into_short.contains(&b);
            into &= in_value || !walk.out_short.contains(&b);
            if rule.valued_short.contains(&b) {
                next_is_value = at + 1 == cluster.len();
                in_value = true;
            }
        }
    }
    recurses && into
}

/// Whether `rsync` writes through links to folders already in its destination (`-K`).
pub(crate) fn keeps_dest_links(words: &[&str]) -> bool {
    let keep = Rule { follow_short: b"K", follow_long: &["--keep-dirlinks"], ..NONE };
    words.first().is_some_and(|w| canonical_tool(w) == "rsync") && follows(&keep, &words[1..])
}

/// What a command's link flags say about its operands: whether it acts on a link named as a
/// source, follows links while it walks, and writes through links to folders in its destination.
#[derive(Clone, Copy)]
pub(crate) struct Links {
    pub reading: Reading,
    pub follow: bool,
    pub dest: DestLinks,
}

/// Whether a command given a link acts on the link itself or on what it leads to.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum LinkUse {
    #[default]
    Itself,
    Target,
}

/// What a copy does with a link to a folder already in its destination: replaces it, or writes
/// through it into the folder (`rsync -K`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DestLinks {
    Replaced,
    WrittenThrough,
}

impl Links {
    pub(crate) fn of(tokens: &[crate::parse::Token]) -> Links {
        let words: Vec<&str> = tokens.iter().map(crate::parse::Token::as_str).collect();
        Links {
            reading: reading(&words),
            follow: follows_links(&words),
            dest: if keeps_dest_links(&words) { DestLinks::WrittenThrough } else { DestLinks::Replaced },
        }
    }
}

/// Judges under each reading that applies. `listed` names the operands and what lies below them: a
/// command read both ways lists the tree once, as followed, since through the link it reaches all
/// that the link itself does, and judges the operands alone on the link.
pub(crate) fn judged_walk<T>(
    tokens: &[crate::parse::Token],
    operands: &[&str],
    listed: impl Fn() -> Vec<String>,
    judge: impl Fn(&String) -> T,
) -> Vec<T> {
    let walked = || listed().iter().map(&judge).collect::<Vec<T>>();
    let named = || operands.iter().map(|p| judge(&(*p).to_string())).collect::<Vec<T>>();
    match reading(&tokens.iter().map(crate::parse::Token::as_str).collect::<Vec<_>>()) {
        Reading::Follow => walked(),
        Reading::OnLink => crate::pathctx::on_the_link(walked),
        Reading::Either => {
            let mut judged = walked();
            judged.extend(crate::pathctx::on_the_link(named));
            judged
        }
    }
}

/// Evaluates `judge` under each applicable `reading`, combining results when BSD and GNU differ.
pub(crate) fn judged_reading<T>(reading: Reading, mut judge: impl FnMut() -> T, combine: impl FnOnce(T, T) -> T) -> T {
    match reading {
        Reading::Follow => judge(),
        Reading::OnLink => crate::pathctx::on_the_link(judge),
        Reading::Either => {
            let followed = judge();
            let linked = crate::pathctx::on_the_link(judge);
            combine(followed, linked)
        }
    }
}

/// Evaluates `judge` under each applicable link reading, combining results when BSD and GNU differ.
pub(crate) fn judged_each<T>(tokens: &[crate::parse::Token], judge: impl FnMut() -> T, combine: impl FnOnce(T, T) -> T) -> T {
    let words: Vec<&str> = tokens.iter().map(crate::parse::Token::as_str).collect();
    judged_reading(reading(&words), judge, combine)
}

/// Returns whether `denies` holds under the applicable link reading (or either when ambiguous).
pub(crate) fn denies(tokens: &[crate::parse::Token], denies: impl FnMut() -> bool) -> bool {
    judged_each(tokens, denies, |a, b| a || b)
}

fn follows(rule: &Rule, words: &[&str]) -> bool {
    words.iter().take_while(|w| **w != "--").any(|w| match w.strip_prefix("--") {
        Some(long) => {
            let name = long.split('=').next().unwrap_or(long);
            rule.follow_long.iter().any(|f| f[2..].starts_with(name) && name.len() >= 3)
        }
        None => w.len() > 1 && w.starts_with('-') && w.bytes().any(|b| rule.follow_short.contains(&b)),
    })
}

fn long_matches(list: &[&str], name: &str, min_prefix: usize) -> bool {
    list.iter().any(|f| f[2..] == *name || (name.len() >= min_prefix && f[2..].starts_with(name)))
}

fn scan(rule: &Rule, words: &[&str], permute: bool) -> (bool, bool) {
    let mut saw_walk = false;
    let mut saw_follow = false;
    let mut last_explicit: Option<bool> = None;
    let mut rest = words.iter();
    while let Some(word) = rest.next() {
        if *word == "--" {
            break;
        }
        if let Some(long) = word.strip_prefix("--") {
            let (name, glued) = long.split_once('=').map_or((long, false), |(n, _)| (n, true));
            let is_follow = long_matches(rule.follow_long, name, 3);
            let is_itself = long_matches(rule.itself_long, name, 4);
            let is_walk = long_matches(rule.walk_long, name, 4);
            if is_follow {
                saw_follow = true;
                last_explicit = Some(false);
            }
            if is_itself {
                last_explicit = Some(true);
            }
            if is_walk {
                saw_walk = true;
            }
            if !glued && !is_follow && !is_itself && !is_walk && long_matches(rule.valued_long, name, 3) {
                rest.next();
            }
            continue;
        }
        let Some(cluster) = word.strip_prefix('-').filter(|c| !c.is_empty()) else {
            if !permute {
                break;
            }
            continue;
        };
        for (at, b) in cluster.bytes().enumerate() {
            if rule.follow_short.contains(&b) {
                saw_follow = true;
                last_explicit = Some(false);
            }
            if rule.itself_short.contains(&b) {
                last_explicit = Some(true);
            }
            if rule.walk_short.contains(&b) {
                saw_walk = true;
            }
            if rule.valued2_short.contains(&b) {
                if at + 1 == cluster.len() {
                    rest.next();
                }
                rest.next();
                break;
            }
            if rule.valued_short.contains(&b) {
                if at + 1 == cluster.len() {
                    rest.next();
                }
                break;
            }
        }
    }
    let acts = if rule.by_default { !saw_follow } else { last_explicit.unwrap_or(saw_walk) };
    (acts, saw_follow)
}

#[cfg(test)]
mod tests {
    use super::{Reading, acts_on_link, follows_links, reading};

    fn read(line: &str) -> Reading {
        reading(&line.split_whitespace().collect::<Vec<_>>())
    }

    fn on(line: &str) -> bool {
        acts_on_link(&line.split_whitespace().collect::<Vec<_>>())
    }

    /// A recursive command one implementation takes into the folder a link names, and another does
    /// not; then the forms no implementation takes into it.
    #[test]
    fn a_recursive_walk_some_implementation_takes_into_a_named_link_is_read_both_ways() {
        for line in [
            "chmod -R 755 l", "chmod -Rh 755 l", "chmod -h -R 755 l", "chmod --recursive 755 l", "chmod --recurs -h 755 l",
            "chmod 755 l -R -h", "chmod -R --reference -P l",
        ] {
            assert_eq!(read(line), Reading::Either, "{line}");
        }
        for line in ["chmod -R -P 755 l", "chmod -RP 755 l", "chmod -h 755 l", "cp -R l x", "cp -r -P l x", "cp -a l x"] {
            assert_eq!(read(line), Reading::OnLink, "{line}");
        }
        // Only macOS takes `cp -r` through a link; GNU copies the link.
        let mac = cfg!(target_os = "macos");
        for line in ["cp -r l x", "cp -pr l x", "cp -P -r l x", "/bin/cp -r l x"] {
            assert_eq!(read(line), if mac { Reading::Either } else { Reading::OnLink }, "{line}");
        }
        assert_eq!(follows_links(&["cp", "-r", "l", "x"]), mac);
        assert!(!follows_links(&["cp", "-r", "-P", "l", "x"]));
        assert!(!follows_links(&["cp", "-R", "l", "x"]));
        assert!(!follows_links(&["chmod", "-R", "755", "l"]));
    }

    #[test]
    fn a_recursive_copy_acts_on_the_link() {
        // A recursive `chmod` is not among these: GNU's goes into the folder the link names.
        for line in ["cp -R l x", "cp -a l x", "/bin/cp -pR l x", "cp --recursive l x", "chmod -h 644 l", "chflags -h uchg l"] {
            assert!(on(line), "{line}");
        }
        assert!(on("rsync -a l x"));
    }

    #[test]
    fn a_follow_flag_anywhere_wins() {
        for line in ["cp -RL l x", "cp -R -H l x", "cp -a --deref l x", "rsync -aL l x", "rsync -a --copy-unsafe l x", "rsync -rk l x"] {
            assert!(!on(line), "{line}");
        }
    }

    /// macOS `chmod -H` and `-L` act only beside `-R`; GNU's `--dereference` acts alone.
    #[test]
    fn chmod_follows_a_link_named_by_a_walk_flag() {
        for line in ["chmod -R -L 755 l", "chmod -RH 755 l", "chmod -h --dereference 755 l"] {
            assert!(!on(line), "{line}");
        }
        // `-P` keeps every implementation's walk out of the link.
        assert!(on("chmod -R -P 755 l"));
    }

    /// `chflags -H` and `-L` act only beside `-R`, which `-h` refuses.
    #[test]
    fn chflags_follows_a_link_named_by_a_walk_flag() {
        for line in ["chflags -R -L nodump l", "chflags -RH nodump l"] {
            assert!(follows_links(&line.split_whitespace().collect::<Vec<_>>()), "{line}");
        }
        assert!(!follows_links(&["chflags", "-h", "nodump", "l"]));
        assert!(on("chflags -h nodump l"));
    }

    #[test]
    fn a_value_is_not_read_as_a_flag() {
        for line in [
            "cp -tR l", "cp -t -R l", "cp --suffix -R l x", "cp -S -a l x", "cp l x", "cp -- -R x", "touch -r -h l", "touch -A -h l",
            "touch --reference -h l", "touch -rh l", "touch -- -h l", "xattr -w k -s l",
        ] {
            assert!(!on(line), "{line}");
        }
        assert!(on("cp --suffix=.b -R l x"));
        assert!(!on("mv l x"));
    }

    #[test]
    fn all_no_deref_verbs_route_through_one_rule() {
        for line in [
            "touch -h l", "touch -ch l", "touch -hc l", "touch --no-dereference l", "gtouch -h l", "chmod -h 644 l", "gchmod -h 644 l",
            "chown -h u l", "gchown -h u l", "chown --no-dereference u l", "chgrp -h g l", "gchgrp -h g l", "chgrp --no-dereference g l",
            "chflags -h uchg l", "cp -P l x", "cp -d l x", "cp --no-dereference l x", "xattr -s -w k v l", "xattr -sw k v l",
        ] {
            assert_eq!(read(line), Reading::OnLink, "{line}");
        }
        assert_eq!(read("gcp -P l x"), Reading::Follow);
        for line in [
            "touch l -h", "gtouch l -h", "chmod 644 -h l", "chmod 644 l -h", "chown u -h l", "chown u l -h", "chgrp g -h l",
            "chgrp g l -h", "cp l x -P", "cp -LP l x", "diff --no-dereference a b", "xattr -w k v l -s",
        ] {
            assert_eq!(read(line), Reading::Either, "{line}");
        }
        for line in
            ["touch -- -h l", "chmod 644 -- -h l", "chown u -- -h l", "chgrp g -- -h l", "cp -PL l x", "chmod -h --dereference 644 l"]
        {
            assert_eq!(read(line), Reading::Follow, "{line}");
        }
    }

    /// The value of a flag is not the first operand, a mode is, and a long flag takes no value
    /// unless it is declared to.
    #[test]
    fn each_command_grammar_says_where_its_flags_end() {
        assert_eq!(reading(&["cp", "-t", "dir", "-R", "l"]), Reading::OnLink);
        assert_eq!(reading(&["chmod", "-R", "-w", "-P", "l"]), Reading::Either);
        assert_eq!(reading(&["chmod", "-R", "--verbose", "-P", "777", "l"]), Reading::OnLink);
    }

    /// `-S` at the end of a word may take the next one, so a `-P` there is not believed to keep a
    /// walk out; a value written against its letter takes no further word.
    #[cfg(target_os = "macos")]
    #[test]
    fn only_a_letter_ending_its_word_takes_the_next_as_its_value() {
        assert_eq!(reading(&["cp", "-r", "-S", "-P", "l", "x"]), Reading::Either);
        assert_eq!(reading(&["cp", "-r", "-tdir", "-P", "l"]), Reading::OnLink);
    }

    mod properties {
        use super::super::{Reading, follows_links, reading};
        use proptest::prelude::*;

        const FLAGS: [&str; 14] = ["-R", "-a", "-r", "-p", "-t", "-S", "--suffix", "--recursive", "-h", "-v", "x", "l", "--", "-n"];

        fn follow_flags(name: &str) -> &'static [&'static str] {
            match name {
                "rsync" => &["-L", "-k", "-aL", "--copy-links", "--copy-unsafe"],
                "chmod" => &["-L", "-H", "-RH", "--dereference", "--deref"],
                _ => &["-L", "-H", "-aL", "--dereference", "--deref"],
            }
        }

        proptest! {
            /// Written behind the operands, a flag keeps every reading of the line without it and
            /// of the line that leads with it that follows the link.
            #[test]
            fn a_flag_moved_behind_the_operands_never_drops_a_reading(
                name in prop::sample::select(vec!["cp", "chmod", "chflags", "/bin/cp"]),
                before in prop::collection::vec(prop::sample::select(vec!["-R", "-r", "-a", "-p", "-v", "-H", "-L"]), 0..4),
                flag in prop::sample::select(vec!["-P", "-h", "-R", "-a", "--no-dereference"]),
            ) {
                let line = |front: Option<&'static str>, back: Option<&'static str>| {
                    let mut words = vec![name];
                    words.extend(front);
                    words.extend(before.iter().copied());
                    words.extend(["l", "x"]);
                    words.extend(back);
                    words
                };
                let (behind, without, first) = (line(None, Some(flag)), line(None, None), line(Some(flag), None));
                for other in [&without, &first] {
                    if reading(other) != Reading::OnLink {
                        prop_assert!(reading(&behind) != Reading::OnLink, "{:?} {:?}", behind, other);
                    }
                }
                prop_assert!(follows_links(&behind) || !follows_links(&without), "{:?}", behind);
            }

            #[test]
            fn a_follow_flag_before_the_operands_end_always_follows(
                name in prop::sample::select(vec!["cp", "rsync", "chmod", "/bin/cp"]),
                before in prop::collection::vec(prop::sample::select(FLAGS.to_vec()), 0..5),
                pick in 0..5usize,
            ) {
                let mut words = vec![name];
                words.extend(before.iter().take_while(|w| **w != "--"));
                words.push(follow_flags(name.rsplit('/').next().unwrap_or(name))[pick]);
                words.push("l");
                prop_assert!(follows_links(&words), "{:?}", words);
                prop_assert!(reading(&words) != Reading::OnLink, "{:?}", words);
            }
        }
    }
}
