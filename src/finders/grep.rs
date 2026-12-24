//! `necro grep` (spec: Finders): every regex match in the tracked files.
//!
//! `git grep -F` picks the files holding fixed text every match must contain;
//! necro matches them on all cores with `fancy_regex` (lookaround works).

use std::sync::atomic::{AtomicUsize, Ordering};

use crate::args::{self, Spec};
use crate::command::Hit;
use fancy_regex::Regex;
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use regex_syntax::hir::literal::{ExtractKind, Extractor};

use super::gdscript;
use super::{Pattern, known, regex_error, text_lines};

pub(super) const USAGE: &str = "necro grep [--skip-comments <marker>]… [--glob <glob>]… \
     [--files-from <file>] [--replace <text> [--write] [--only-at <file>]] <regex> \
     [-- <pathspec>…]";

/// What `--replace`, `--write` and `--only-at` ask for (spec: Fixes).
struct Fix {
    replace: Option<String>,
    write: bool,
    /// `path:line:col` of the matches `--write` may replace; `None` for all.
    only: Option<std::collections::HashSet<String>>,
}

/// Most strings handed to `git grep -F`; past it, every file is searched.
const MAX_LITERALS: usize = 64;

/// Files per thread: a small search stays on few threads, since rules
/// already run side by side.
const FILES_PER_THREAD: usize = 64;

const SPEC: Spec = Spec {
    values: &[
        "--skip-comments",
        "--glob",
        "--files-from",
        "--replace",
        "--only-at",
    ],
    flags: &["--write"],
    pathspecs: true,
};

/// The patterns `args` search in: each plain glob and pathspec, not the
/// ones that exclude.
pub(super) fn searched(args: &[String]) -> Vec<Pattern> {
    let Ok(parsed) = args::parse(args, &SPEC) else {
        return vec![];
    };
    let globs = parsed.values("--glob").into_iter();
    let globs = globs.filter(|g| !g.starts_with('!'));
    let excludes = |s: &String| {
        s.starts_with(":!") || s.starts_with(":^") || (s.starts_with(":(") && s.contains("exclude"))
    };
    let specs = parsed.pathspecs.iter().filter(|s| !excludes(s));
    globs
        .map(|g| Pattern::Glob(g.to_string()))
        .chain(specs.cloned().map(Pattern::Pathspec))
        .collect()
}

/// The `grep` finder: every regex match in the tracked files.
pub fn run(args: &[String]) -> Result<Vec<Hit>, String> {
    let parsed = args::parse(args, &SPEC).map_err(|e| e.with_usage(USAGE))?;
    let markers: Vec<String> = parsed
        .values("--skip-comments")
        .into_iter()
        .map(String::from)
        .collect();
    if markers.iter().any(String::is_empty) {
        return Err("--skip-comments needs a non-empty marker".into());
    }
    let Some(pattern) = parsed.positional.first() else {
        return Err(format!("give a regex: {USAGE}"));
    };
    if let Some(extra) = parsed.positional.get(1) {
        return Err(format!(
            "unexpected argument {extra}; pathspecs go after --: {USAGE}"
        ));
    }
    let re = Regex::new(pattern)
        .map_err(|e| format!("`{pattern}` isn't a valid regex ({})", regex_error(&e)))?;
    let mut replaces = parsed.values("--replace");
    let only_at = parsed.values("--only-at");
    let write = parsed.flag("--write");
    if replaces.len() > 1 || only_at.len() > 1 {
        return Err(format!("give --replace and --only-at once each: {USAGE}"));
    }
    if (write || !only_at.is_empty()) && replaces.is_empty() {
        return Err(format!("--write and --only-at need --replace: {USAGE}"));
    }
    let fix = Fix {
        replace: replaces.pop().map(String::from),
        write,
        only: only_at.first().map(|l| read_list(l)).transpose()?,
    };
    let globs: Vec<String> = parsed
        .values("--glob")
        .into_iter()
        .map(String::from)
        .collect();
    let globs = Globs::new(&globs)?;
    let lists = parsed.values("--files-from");
    let only = match lists.as_slice() {
        [] => None,
        [list] => Some(read_list(list)?),
        _ => return Err(format!("give --files-from once: {USAGE}")),
    };
    let mut specs = parsed.pathspecs.clone();
    specs.extend(globs.pushdown(parsed.pathspecs.is_empty()));
    let files: Vec<String> = known(&specs, required_text(pattern).as_deref())?
        .into_iter()
        .filter(|path| globs.keeps(path))
        .filter(|path| only.as_ref().is_none_or(|o| o.contains(path)))
        .collect();
    search(&files, &re, &markers, &fix)
}

/// `--files-from`: paths relative to the working folder, one per line.
pub(super) fn read_list(list: &str) -> Result<std::collections::HashSet<String>, String> {
    let text = std::fs::read_to_string(list).map_err(|e| format!("can't read {list}: {e}"))?;
    Ok(text
        .lines()
        .map(|l| l.strip_prefix("./").unwrap_or(l).to_string())
        .filter(|l| !l.is_empty())
        .collect())
}

/// The `--glob` filters, as prek reads globs: matched against the whole
/// path, `*` crossing `/`; a leading `!` excludes.
pub(super) struct Globs {
    include: Vec<String>,
    include_set: Option<GlobSet>,
    exclude_set: GlobSet,
}

impl Globs {
    pub(super) fn new(globs: &[String]) -> Result<Globs, String> {
        let mut include = Vec::new();
        let (mut inc, mut exc) = (GlobSetBuilder::new(), GlobSetBuilder::new());
        for raw in globs {
            let (negated, body) = match raw.strip_prefix('!') {
                Some(body) => (true, body),
                None => (false, raw.as_str()),
            };
            let body = body.strip_prefix("./").unwrap_or(body);
            let glob = GlobBuilder::new(body)
                .build()
                .map_err(|e| format!("`{raw}` isn't a valid glob ({})", e.kind()))?;
            if negated {
                exc.add(glob);
            } else {
                inc.add(glob);
                include.push(body.to_string());
            }
        }
        let built = |b: GlobSetBuilder| b.build().map_err(|e| e.to_string());
        Ok(Globs {
            include_set: if include.is_empty() {
                None
            } else {
                Some(built(inc)?)
            },
            exclude_set: built(exc)?,
            include,
        })
    }

    pub(super) fn keeps(&self, path: &str) -> bool {
        self.include_set.as_ref().is_none_or(|s| s.is_match(path))
            && !self.exclude_set.is_match(path)
    }

    /// The includes as git pathspecs, so `git grep` skips what they rule
    /// out; `keeps` still decides. Only when there are no pathspecs (git ORs
    /// them) and every include is `*.<suffix>`, which `:(glob)**/*.<suffix>`
    /// matches exactly; git's globs stop `*` at `/`, so others would miss
    /// files.
    fn pushdown(&self, no_pathspecs: bool) -> Vec<String> {
        let suffix_only = |g: &String| {
            g.strip_prefix('*')
                .is_some_and(|rest| !rest.contains(['*', '?', '[', ']', '{', '}', '\\', '/']))
        };
        if no_pathspecs && !self.include.is_empty() && self.include.iter().all(suffix_only) {
            self.include
                .iter()
                .map(|g| format!(":(glob)**/{g}"))
                .collect()
        } else {
            Vec::new()
        }
    }
}

/// Strings one of which every match contains (the regex's prefix or suffix
/// literals, whichever set's shortest string is longer), for `git grep -F` to
/// pick the files; `None` when no set is usable. A newline (git splits on it)
/// or U+FFFD (lossy UTF-8 reading invents it) spoils a set.
fn required_text(pattern: &str) -> Option<Vec<String>> {
    let hir = regex_syntax::parse(pattern).ok()?;
    [ExtractKind::Prefix, ExtractKind::Suffix]
        .into_iter()
        .filter_map(|kind| {
            let seq = Extractor::new().kind(kind).extract(&hir);
            let literals = seq.literals()?;
            if literals.is_empty() || literals.len() > MAX_LITERALS {
                return None;
            }
            let mut texts: Vec<String> = literals
                .iter()
                .map(|l| String::from_utf8(l.as_bytes().to_vec()).ok())
                .collect::<Option<_>>()?;
            if texts
                .iter()
                .any(|t| t.is_empty() || t.contains(['\n', '\u{FFFD}']))
            {
                return None;
            }
            texts.sort();
            texts.dedup();
            Some(texts)
        })
        .max_by_key(|texts| texts.iter().map(String::len).min())
}

/// Every hit in the files, on all cores, in the files' order.
fn search(files: &[String], re: &Regex, markers: &[String], fix: &Fix) -> Result<Vec<Hit>, String> {
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(files.len().div_ceil(FILES_PER_THREAD))
        .max(1);
    let next = AtomicUsize::new(0);
    let found: Vec<(usize, Vec<Hit>)> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(path) = files.get(i) else { break };
                        let hits = file_hits(path, re, markers, fix)?;
                        if !hits.is_empty() {
                            out.push((i, hits));
                        }
                    }
                    Ok(out)
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|w| w.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect::<Result<Vec<Vec<_>>, String>>()
            .map(|parts| parts.into_iter().flatten().collect())
    })?;
    let mut found = found;
    found.sort_by_key(|(i, _)| *i);
    Ok(found.into_iter().flat_map(|(_, hits)| hits).collect())
}

/// One file's hits as `command::Hit`; with `--write`, the file rewritten and the hits
/// it replaced. An error when the regex gives up on a line (fancy_regex's
/// backtracking limit).
fn file_hits(path: &str, re: &Regex, markers: &[String], fix: &Fix) -> Result<Vec<Hit>, String> {
    if fix
        .only
        .as_ref()
        .is_some_and(|o| !o.iter().any(|at| at.starts_with(&format!("{path}:"))))
    {
        return Ok(Vec::new());
    }
    let text = if fix.write {
        // Rewriting needs the exact text: a binary or non-UTF-8 file is left alone.
        match std::fs::read(path)
            .ok()
            .filter(|b| !b.contains(&0))
            .map(String::from_utf8)
        {
            Some(Ok(t)) => t,
            _ => return Ok(Vec::new()),
        }
    } else {
        match text_lines(path) {
            Some(lines) => lines.join("\n"),
            None => return Ok(Vec::new()),
        }
    };
    let source = (!markers.is_empty()).then(|| gdscript::scan(&text, markers));
    let mut hits = Vec::new();
    let mut out = String::with_capacity(text.len());
    for (n, raw) in text.split_inclusive('\n').enumerate() {
        let body = raw.trim_end_matches('\n').trim_end_matches('\r');
        let ending = &raw[body.len()..];
        let end = source
            .as_ref()
            .map_or(body.len(), |source| source.code_end(n));
        let code = &body[..end];
        let mut last = 0;
        if fix.replace.is_none() {
            for m in re.find_iter(code) {
                let m = m.map_err(|e| format!("{path}:{}: the regex gave up ({e})", n + 1))?;
                if m.as_str().is_empty() {
                    continue;
                }
                let col = code[..m.start()].chars().count() + 1;
                let end = col + m.as_str().chars().count() - 1;
                hits.push(Hit {
                    path: path.to_string(),
                    line: n + 1,
                    col,
                    endcol: Some(end),
                    label: m.as_str().to_string(),
                });
            }
            continue;
        }
        for caps in re.captures_iter(code) {
            let caps = caps.map_err(|e| format!("{path}:{}: the regex gave up ({e})", n + 1))?;
            let Some(m) = caps.get(0).filter(|m| !m.as_str().is_empty()) else {
                continue;
            };
            let col = code[..m.start()].chars().count() + 1;
            let end = col + m.as_str().chars().count() - 1;
            let at = format!("{path}:{}:{col}", n + 1);
            let mut with = String::new();
            caps.expand(fix.replace.as_deref().unwrap_or_default(), &mut with);
            if fix.write {
                if fix.only.as_ref().is_some_and(|o| !o.contains(&at)) {
                    continue;
                }
                out.push_str(&body[last..m.start()]);
                out.push_str(&with);
                last = m.end();
            }
            hits.push(Hit {
                path: path.to_string(),
                line: n + 1,
                col,
                endcol: Some(end),
                label: format!("replace with \"{with}\""),
            });
        }
        out.push_str(&body[last..]);
        out.push_str(ending);
    }
    if fix.write && !hits.is_empty() {
        std::fs::write(path, out).map_err(|e| format!("can't write {path}: {e}"))?;
    }
    Ok(hits)
}
