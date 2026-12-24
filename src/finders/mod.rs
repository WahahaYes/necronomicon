//! Finders (spec: Finders): ordinary commands necro bundles for common
//! searches. Each takes `[options] <args> [-- <pathspec>…]` and prints hits in
//! the rule output format; this module holds what they share.

use crate::command;
use crate::render;

mod agent_files;
mod behaviors;
mod cargo;
mod clippy;
mod gdscan;
mod gdscript;
mod gdtoolkit;
mod godot;
mod grep;
mod header;
mod manifest;
mod ruff;
mod rust_docs;
mod rustfmt;
mod ty;

/// A finder: its arguments after the name, to its hits or a usage error.
type Finder = fn(&[String]) -> Result<Vec<command::Hit>, String>;

/// How a finder fixes its hits.
#[derive(Debug, Clone, Copy)]
pub enum Fix {
    /// Not fixable.
    No,
    /// Always fixable (no subcommand or option needed).
    Always,
    /// Fixable when one of the listed checks is among the words before `--`.
    WithCheck(&'static [&'static str]),
    /// Fixable when the given option (or option=value) appears before any `--`.
    WithOption(&'static str),
}

/// What a finder declares about itself.
pub struct FinderCapability {
    /// The finder's name (e.g., "grep").
    pub name: &'static str,
    /// Its usage line, for `--help`.
    pub usage: &'static str,
    /// The finder function.
    pub run: Finder,
    /// Whether a narrowed run can pass `--files-from` to this finder.
    pub narrowable: bool,
    /// How this finder fixes its hits.
    pub fix: Fix,
}

/// The finder registry: all finders with their declared capabilities.
pub const FINDER_REGISTRY: &[FinderCapability] = &[
    FinderCapability {
        name: "agent-files",
        usage: agent_files::USAGE,
        run: agent_files::run,
        narrowable: false,
        fix: Fix::WithCheck(&["claude-md", "skill-link"]),
    },
    FinderCapability {
        name: "behaviors",
        usage: behaviors::USAGE,
        run: behaviors::run,
        narrowable: true,
        fix: Fix::No,
    },
    FinderCapability {
        name: "cargo-manifest",
        usage: manifest::USAGE,
        run: manifest::run,
        narrowable: false,
        fix: Fix::No,
    },
    FinderCapability {
        name: "clippy",
        usage: clippy::USAGE,
        run: clippy::run,
        narrowable: true,
        fix: Fix::No,
    },
    FinderCapability {
        name: "gdscan",
        usage: gdscan::USAGE,
        run: gdscan::run,
        narrowable: true,
        fix: Fix::WithCheck(&["spacing"]),
    },
    FinderCapability {
        name: "gdtoolkit",
        usage: gdtoolkit::USAGE,
        run: gdtoolkit::run,
        narrowable: true,
        fix: Fix::WithCheck(&["format"]),
    },
    FinderCapability {
        name: "godot",
        usage: godot::USAGE,
        run: godot::run,
        narrowable: true,
        fix: Fix::No,
    },
    FinderCapability {
        name: "grep",
        usage: grep::USAGE,
        run: grep::run,
        narrowable: true,
        fix: Fix::WithOption("--replace"),
    },
    FinderCapability {
        name: "header",
        usage: header::USAGE,
        run: header::run,
        narrowable: true,
        fix: Fix::Always,
    },
    FinderCapability {
        name: "ruff",
        usage: ruff::USAGE,
        run: ruff::run,
        narrowable: true,
        fix: Fix::WithCheck(&["format"]),
    },
    FinderCapability {
        name: "rust-docs",
        usage: rust_docs::USAGE,
        run: rust_docs::run,
        narrowable: true,
        fix: Fix::No,
    },
    FinderCapability {
        name: "rustfmt",
        usage: rustfmt::USAGE,
        run: rustfmt::run,
        narrowable: false,
        fix: Fix::Always,
    },
    FinderCapability {
        name: "ty",
        usage: ty::USAGE,
        run: ty::run,
        narrowable: true,
        fix: Fix::No,
    },
];

/// Find a finder by name.
pub fn find_finder(name: &str) -> Option<&FinderCapability> {
    FINDER_REGISTRY.iter().find(|f| f.name == name)
}

/// Check if a finder is narrowable (accepts --files-from).
pub fn is_narrowable(name: &str) -> bool {
    find_finder(name).map(|f| f.narrowable).unwrap_or(false)
}

/// Check if a finder's command is fixable, given the finder name and the words after it.
pub fn is_fixable(finder: &str, words: &[String]) -> bool {
    let Some(cap) = find_finder(finder) else {
        return false;
    };
    match cap.fix {
        Fix::No => false,
        Fix::Always => true,
        Fix::WithCheck(checks) => words
            .iter()
            .take_while(|w| *w != "--")
            .any(|w| checks.contains(&w.as_str())),
        Fix::WithOption(opt) => words
            .iter()
            .take_while(|w| *w != "--")
            .any(|w| w == opt || w.starts_with(&format!("{opt}="))),
    }
}

/// A pattern that picks the files a command searches.
pub enum Pattern {
    Glob(String),
    Pathspec(String),
}

/// The patterns a rule's command searches in, when it is `necro grep`.
pub fn searched(words: &[String]) -> Vec<Pattern> {
    match words {
        [necro, name, args @ ..] if necro == "necro" && name == "grep" => grep::searched(args),
        _ => vec![],
    }
}

/// Whether a `--glob` matches any of `files`; a bad one is its rule's error.
pub fn glob_matches(glob: &str, files: &[String]) -> bool {
    let globs = grep::Globs::new(&[glob.to_string()]);
    globs.map_or(true, |g| files.iter().any(|f| g.keeps(f)))
}

/// Remove the Cargo finders' build folders: each as (folder, size).
pub fn clean_cache() -> Result<Vec<(String, String)>, String> {
    cargo::clean_cache()
}

/// Sort hit lines by path, line and column as numbers (spec: Finders), not
/// as text, where line 12 would come before line 3. Stable, so lines that
/// don't parse as hits keep their order.
fn sort_hits(hits: &mut [String]) {
    hits.sort_by_cached_key(|h| crate::command::parse(h).map(|hit| (hit.path, hit.line, hit.col)));
}

/// Run `args[0]` as a finder, if it names one: the exit code.
pub fn dispatch(args: &[String]) -> Option<u8> {
    let (name, rest) = args.split_first()?;
    let cap = find_finder(name)?;
    let mut options = rest.iter().take_while(|a| *a != "--");
    if options.any(|a| a == "--help" || a == "-h") {
        render::line(cap.usage);
        return Some(0);
    }
    Some(match (cap.run)(rest) {
        Ok(hits) => {
            // Convert command::Hit to strings for output
            let mut hit_strings: Vec<String> = hits.iter().map(|h| h.to_string()).collect();
            sort_hits(&mut hit_strings);
            render::lines(&hit_strings);
            0
        }
        Err(message) => {
            render::usage(&format!("{name}: {message}"));
            2
        }
    })
}

/// Tracked text files matching the pathspecs, sorted; with `containing`,
/// only those holding one of the strings. `git grep` lists them: unlike
/// `git ls-files`, it honours an exclude starting with a wildcard
/// (`:!*x*.gd`). The baseline snapshot is skipped, as its fingerprints would
/// match the rules they came from.
pub fn tracked(pathspecs: &[String], containing: Option<&[String]>) -> Result<Vec<String>, String> {
    listed(pathspecs, containing, false)
}

/// As [`tracked`], plus untracked files git doesn't ignore: the files a full
/// run checks, so a new file counts before it's staged.
pub fn known(pathspecs: &[String], containing: Option<&[String]>) -> Result<Vec<String>, String> {
    listed(pathspecs, containing, true)
}

fn listed(
    pathspecs: &[String],
    containing: Option<&[String]>,
    untracked: bool,
) -> Result<Vec<String>, String> {
    let mut git = crate::files::git_grep(std::path::Path::new("."));
    git.args(["-l", "-z", "-I"]);
    if untracked {
        git.arg("--untracked");
    }
    match containing {
        Some(texts) => {
            git.arg("-F");
            for text in texts {
                git.args(["-e", text]);
            }
        }
        None => {
            git.args(["-e", ""]);
        }
    }
    let out = git
        .arg("--")
        .args(pathspecs)
        .output()
        .map_err(|e| format!("can't run git: {e}"))?;
    if !matches!(out.status.code(), Some(0 | 1)) {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(err.lines().next().unwrap_or("git grep failed").to_string());
    }
    let skip = snapshot_names();
    let mut files: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(String::from)
        .filter(|p| !skip.iter().any(|s| p == s))
        .collect();
    files.sort();
    files.dedup();
    Ok(files)
}

/// The snapshot files `tracked` must skip: the default plus the `baseline:` pointer.
fn snapshot_names() -> Vec<String> {
    let mut names = vec![crate::config::DEFAULT_BASELINE.to_string()];
    let root = std::env::current_dir()
        .ok()
        .and_then(|cwd| crate::files::find_root(&cwd));
    let Some(root) = root else { return names };
    let Ok(text) = std::fs::read_to_string(root.join("necro.yaml")) else {
        return names;
    };
    let Ok(node) = crate::yaml::parse(&text) else {
        return names;
    };
    if let crate::yaml::Value::Map(items) = &node.value {
        for (key, value) in items {
            if key.name == "baseline"
                && let Some(pointer) = value.as_str()
            {
                let pointer = pointer.strip_prefix("./").unwrap_or(pointer);
                if !pointer.is_empty() && !names.contains(&pointer.to_string()) {
                    names.push(pointer.to_string());
                }
            }
        }
    }
    names
}

/// A file's lines, or `None` for a binary file (one with a NUL byte) or one that can't be read.
pub fn text_lines(path: &str) -> Option<Vec<String>> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    Some(
        String::from_utf8_lossy(&bytes)
            .lines()
            .map(|l| l.trim_end_matches('\r').to_string())
            .collect(),
    )
}

/// A regex error in a few words: "unclosed group" from fancy_regex's
/// "Parsing error at position 1: Opening parenthesis without closing
/// parenthesis".
pub fn regex_error(e: &fancy_regex::Error) -> String {
    let full = e.to_string();
    let last = full.lines().last().unwrap_or("").trim();
    let last = last.strip_prefix("error: ").unwrap_or(last);
    let short = match last.split_once(": ") {
        Some((head, rest)) if head.starts_with("Parsing error") => rest,
        _ => last,
    };
    let mut chars = short.chars();
    chars
        .next()
        .map(|c| c.to_lowercase().chain(chars).collect())
        .unwrap_or_default()
}
