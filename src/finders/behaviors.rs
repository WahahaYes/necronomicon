//! `necro behaviors` (spec: Finders): a behavior catalog checked against the
//! tests that prove it. The catalog names its proofs by path and tests name
//! nothing, so the finder reads Markdown and file names, never a language.

use std::collections::BTreeSet;

use fancy_regex::Regex;

use super::grep::{Globs, read_list};
use super::{known, regex_error, text_lines};
use crate::args::{self, Spec};
use crate::command::Hit;

pub(super) const USAGE: &str = "necro behaviors [--catalog <file>] [--under <dir>] [--pattern <regex>] \
     (proof-missing|unlisted-test|test-outside-tests) [-- <glob>…]";

/// The checks `behaviors` knows.
const CHECKS: &[&str] = &["proof-missing", "unlisted-test", "test-outside-tests"];

/// The catalog read when `--catalog` isn't given.
const CATALOG: &str = "docs/BEHAVIORS.md";

/// What opens the line listing an entry's proofs.
const PROVED: &str = "**Proved by:**";

/// One catalog entry: the line of its heading and the proofs listed under it.
struct Entry {
    line: usize,
    proofs: Vec<Proof>,
}

/// One path in a proof line, and where its text sits.
struct Proof {
    path: String,
    line: usize,
    col: usize,
    endcol: usize,
}

/// The `behaviors` finder.
pub fn run(args: &[String]) -> Result<Vec<Hit>, String> {
    let parsed = args::parse(
        args,
        &Spec {
            values: &["--catalog", "--under", "--pattern", "--files-from"],
            flags: &[],
            pathspecs: true,
        },
    )
    .map_err(|e| e.with_usage(USAGE))?;
    let check = args::check(&parsed.positional, CHECKS, USAGE)?;
    let catalog = parsed.value("--catalog").unwrap_or(CATALOG);
    let catalog = catalog.strip_prefix("./").unwrap_or(catalog);
    let under = parsed.value("--under").unwrap_or_default();
    match check {
        "proof-missing" => {
            let Some(entries) = entries(catalog) else {
                return Ok(Vec::new());
            };
            Ok(proof_missing(catalog, &entries, under, &files()?))
        }
        "unlisted-test" => {
            let tests = test_globs(&parsed.pathspecs)?;
            let Some(entries) = entries(catalog) else {
                return Ok(Vec::new());
            };
            Ok(unlisted_test(catalog, &entries, under, &tests, &files()?))
        }
        "test-outside-tests" => {
            let tests = test_globs(&parsed.pathspecs)?;
            let pattern = parsed
                .value("--pattern")
                .ok_or_else(|| format!("test-outside-tests needs --pattern: {USAGE}"))?;
            let re = Regex::new(pattern)
                .map_err(|e| format!("`{pattern}` isn't a valid regex ({})", regex_error(&e)))?;
            let only = parsed.value("--files-from").map(read_list).transpose()?;
            let outside: Vec<String> = known(&[], None)?
                .into_iter()
                .filter(|path| !tests.keeps(path))
                .filter(|path| only.as_ref().is_none_or(|o| o.contains(path)))
                .collect();
            test_outside_tests(&outside, &re)
        }
        _ => unreachable!("args::check accepted {check}"),
    }
}

/// The globs after `--` that say which files are test files.
fn test_globs(globs: &[String]) -> Result<Globs, String> {
    if globs.iter().all(|g| g.starts_with('!')) {
        return Err(format!("name the test files after --: {USAGE}"));
    }
    Globs::new(globs)
}

/// The catalog's entries in order, or `None` when there is no catalog.
/// Fenced blocks are skipped, as they quote entries without being them.
fn entries(catalog: &str) -> Option<Vec<Entry>> {
    let mut out: Vec<Entry> = Vec::new();
    let mut fenced = false;
    for (i, text) in text_lines(catalog)?.iter().enumerate() {
        if text.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if fenced {
        } else if is_entry(text) {
            out.push(Entry {
                line: i + 1,
                proofs: Vec::new(),
            });
        } else if text.starts_with(PROVED)
            && let Some(entry) = out.last_mut()
        {
            entry.proofs.extend(spans(text, i + 1));
        }
    }
    Some(out)
}

/// Whether a line is an entry's heading: `#`s, then one backticked slug of
/// lowercase words joined by hyphens.
fn is_entry(text: &str) -> bool {
    let title = text.trim_start_matches('#');
    let level = text.len() - title.len();
    let slug = title
        .trim()
        .strip_prefix('`')
        .and_then(|rest| rest.strip_suffix('`'));
    (1..=6).contains(&level)
        && title.starts_with(' ')
        && slug.is_some_and(|slug| {
            slug.split('-').all(|word| {
                !word.is_empty()
                    && word
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            })
        })
}

/// Each backticked span of a line as a proof, columns in code points.
fn spans(text: &str, line: usize) -> Vec<Proof> {
    let ticks: Vec<(usize, usize)> = text
        .char_indices()
        .enumerate()
        .filter(|(_, (_, c))| *c == '`')
        .map(|(col, (byte, _))| (col, byte))
        .collect();
    ticks
        .as_chunks::<2>()
        .0
        .iter()
        .filter(|[open, close]| close.1 > open.1 + 1)
        .map(|[open, close]| Proof {
            path: text[open.1 + 1..close.1].to_string(),
            line,
            col: open.0 + 2,
            endcol: close.0,
        })
        .collect()
}

/// A proof's path from the working folder: under `under`, when one is given.
fn resolve(under: &str, path: &str) -> String {
    let path = path.strip_prefix("./").unwrap_or(path);
    match under.trim_end_matches('/') {
        "" => path.to_string(),
        dir => format!("{dir}/{path}"),
    }
}

/// Every file under the working folder that git tracks, or would track, and
/// that is still on disk. `git ls-files` lists them, so a binary fixture
/// counts as a proof.
fn files() -> Result<BTreeSet<String>, String> {
    let out = crate::files::git()
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .output()
        .map_err(|e| format!("can't run git: {e}"))?;
    if !out.status.success() {
        return Err("git ls-files failed".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .split('\0')
        .filter(|p| !p.is_empty() && std::fs::symlink_metadata(p).is_ok_and(|m| !m.is_dir()))
        .map(String::from)
        .collect())
}

/// Entries with no proof, and proofs that aren't files.
fn proof_missing(
    catalog: &str,
    entries: &[Entry],
    under: &str,
    files: &BTreeSet<String>,
) -> Vec<Hit> {
    let mut hits = Vec::new();
    for entry in entries {
        if entry.proofs.is_empty() {
            hits.push(Hit {
                path: catalog.to_string(),
                line: entry.line,
                col: 0,
                endcol: None,
                label: "no proof".to_string(),
            });
        }
        for proof in &entry.proofs {
            let path = resolve(under, &proof.path);
            if !files.contains(&path) {
                hits.push(Hit {
                    path: catalog.to_string(),
                    line: proof.line,
                    col: proof.col,
                    endcol: Some(proof.endcol),
                    label: format!("no file {path}"),
                });
            }
        }
    }
    hits
}

/// Test files that no entry lists as a proof, each a whole-file hit on the
/// catalog labelled with its path.
fn unlisted_test(
    catalog: &str,
    entries: &[Entry],
    under: &str,
    tests: &Globs,
    files: &BTreeSet<String>,
) -> Vec<Hit> {
    let listed: BTreeSet<String> = entries
        .iter()
        .flat_map(|e| &e.proofs)
        .map(|p| resolve(under, &p.path))
        .collect();
    files
        .iter()
        .filter(|path| tests.keeps(path) && !listed.contains(*path))
        .map(|path| Hit {
            path: catalog.to_string(),
            line: 0,
            col: 0,
            endcol: None,
            label: path.clone(),
        })
        .collect()
}

/// Each line in the files where a test is defined: the first match of the
/// pattern on it. An error when the regex gives up on a line.
fn test_outside_tests(files: &[String], re: &Regex) -> Result<Vec<Hit>, String> {
    let mut hits = Vec::new();
    for path in files {
        let Some(lines) = text_lines(path) else {
            continue;
        };
        for (i, text) in lines.iter().enumerate() {
            let found = re
                .find(text)
                .map_err(|e| format!("{path}:{}: {}", i + 1, regex_error(&e)))?;
            if let Some(m) = found.filter(|m| !m.as_str().is_empty()) {
                let col = text[..m.start()].chars().count() + 1;
                hits.push(Hit {
                    path: path.clone(),
                    line: i + 1,
                    col,
                    endcol: Some(col + m.as_str().chars().count() - 1),
                    label: m.as_str().trim().to_string(),
                });
            }
        }
    }
    Ok(hits)
}
