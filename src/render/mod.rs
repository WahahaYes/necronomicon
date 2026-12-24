//! Everything necro prints (spec: Messages, CLI). Diagnostics and the summary
//! go to stdout; config, check and usage errors to stderr.

use std::io::Write;

pub mod explain;
pub mod full;

use crate::config::ConfigError;
use crate::run::{Diagnostic, Problem, Report};

/// Config errors to stderr, one per line.
pub fn config_errors(errors: &[ConfigError]) {
    let mut err = std::io::stderr().lock();
    for e in errors {
        let path = if e.path.is_empty() {
            String::new()
        } else {
            format!("{}: ", e.path)
        };
        let _ = writeln!(
            err,
            "necro: config error: {}:{}:{}: {path}{}",
            e.file, e.pos.line, e.pos.col, e.message
        );
    }
}

/// Setup and check errors, after the hits.
pub fn problems(report: &Report) {
    let mut err = std::io::stderr().lock();
    for p in &report.problems {
        match p {
            Problem::Setup(message) => {
                let _ = writeln!(err, "necro: setup error: {message}");
            }
            Problem::Check {
                rule,
                message,
                stderr,
            } => {
                let _ = writeln!(err, "necro: check error: {rule}: {message}");
                for line in stderr {
                    let _ = writeln!(err, "  | {line}");
                }
            }
        }
    }
}

/// One setup error to stderr.
pub fn setup_error(message: &str) {
    let _ = writeln!(std::io::stderr(), "necro: setup error: {message}");
}

/// What a run warns about after the hits, never failing for it: patterns no
/// file matches, and snapshot entries nothing consumed.
pub fn warnings(report: &Report) {
    for d in &report.dead_patterns {
        let _ = writeln!(
            std::io::stderr(),
            "necro: warning: {}: no file matches {}; if its files moved, the rule checks nothing there",
            d.rule,
            d.pattern
        );
    }
    if report.stale_baseline > 0 {
        let n = report.stale_baseline;
        let _ = writeln!(
            std::io::stderr(),
            "necro: warning: {n} baseline {} no longer {}; refresh with necro --write-baseline",
            if n == 1 { "entry" } else { "entries" },
            if n == 1 { "matches" } else { "match" }
        );
    }
}

/// The rules whose commands are still running, one line each, to stderr.
pub fn still_running(rules: &[&str], secs: u64) {
    let mut err = std::io::stderr().lock();
    for rule in rules {
        let _ = writeln!(err, "necro: still running after {secs} s: {rule}");
    }
}

/// One usage error to stderr.
pub fn usage(message: &str) {
    let _ = writeln!(std::io::stderr(), "necro: {message}");
}

/// Finder hits to stdout, one per line.
pub fn lines(lines: &[String]) {
    let mut out = std::io::stdout().lock();
    for l in lines {
        let _ = writeln!(out, "{l}");
    }
}

/// One line to stdout.
pub fn line(text: &str) {
    let _ = writeln!(std::io::stdout(), "{text}");
}

/// One report in the `full` format to stdout.
pub fn full(report: &Report) {
    let _ = write!(std::io::stdout(), "{}", full::render(report));
}

/// Pre-rendered text to stdout.
pub fn text(text: &str) {
    let _ = write!(std::io::stdout(), "{text}");
}

/// Whether a hit's label only repeats its message or the text it points at.
/// A whole-file hit's never does: it's what tells two in one file apart.
fn adds_nothing(d: &Diagnostic) -> bool {
    if d.line == 0 {
        return d.label.is_empty();
    }
    let source = d.source.as_deref().unwrap_or_default();
    let at_hit: String = source.chars().skip(d.col.saturating_sub(1)).collect();
    d.message.contains(&d.label) || at_hit.starts_with(&d.label)
}

/// One report in the `terse` format to stdout.
pub fn terse(report: &Report) {
    let mut out = std::io::stdout().lock();
    for d in &report.diagnostics {
        let at = full::location(d);
        let label = if adds_nothing(d) {
            String::new()
        } else {
            format!(" ({})", d.label)
        };
        let _ = writeln!(out, "{at}: {} {}{label}", d.rule, d.message);
    }
}

/// The `--help` text: usage, finders and exit codes.
pub const HELP: &str = "\
necro: checks a repo against its house rules (necro.yaml).

usage: necro [-C <dir>] [--format full|terse] [--rule <name>] [--fix] [<file>…]
       necro [-C <dir>] --explain <rule>
       necro [-C <dir>] --list
       necro [-C <dir>] [--rule <name>] --write-baseline
       necro [-C <dir>] --clean-cache
       necro init
       necro grep [--skip-comments <marker>]… [--glob <glob>]… [--files-from <file>]
                  <regex> [-- <pathspec>…]
       necro clippy [--files-from <file>] [--tests] [--match <regex>]
                    [--skip <regex>] <lint>…
       necro cargo-manifest
       necro --version

necro init writes a starter necro.yaml with one rule for the repo's language.

Each rule's command chooses its own files; exclude: drops its hits in the
files it names. Given files, necro skips the rules whose files: and exclude:
take none of them, and its finders search only them; --write-baseline always
covers every file. --list shows every rule and where it comes from.

Exit 0 clean, 1 on an error hit or a broken allow, 2 on a config, setup, check
or usage error.";

/// `--list` (spec: CLI): every rule with where it comes from, and for a pack
/// rule whether necro.yaml turns it off or overrides it.
pub fn list(config: &crate::config::Config) -> String {
    let mut rows: Vec<(&str, &str, String)> = config
        .rules
        .iter()
        .map(|r| {
            let note = if r.overridden.is_empty() {
                String::new()
            } else {
                format!("override: {}", r.overridden.join(", "))
            };
            (r.name.as_str(), r.source.as_str(), note)
        })
        .chain(
            config
                .disabled
                .iter()
                .map(|r| (r.name.as_str(), r.source.as_str(), "disabled".to_string())),
        )
        .collect();
    rows.sort();
    let width = rows
        .iter()
        .map(|(n, _, _)| n.chars().count())
        .max()
        .unwrap_or(0);
    let mut out = String::new();
    for (name, source, note) in rows {
        let line = format!("{name:<width$}  {source}  {note}");
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

/// `n` with its noun, plural past one.
fn count(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("{n} {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

/// What `necro --fix` changed, then how many hits are left (spec: Fixes).
pub fn fixed(fixed: &[(String, usize)], changed: usize, left: usize) {
    let total: usize = fixed.iter().map(|(_, n)| n).sum();
    if changed > 0 || total > 0 {
        let rules: Vec<String> = fixed.iter().map(|(r, n)| format!("{r} ×{n}")).collect();
        let first = fixed.first().map_or("<rule>", |(r, _)| r.as_str());
        let why = if fixed.len() == 1 { first } else { "<rule>" };
        line(&format!(
            "necro: fixed {} in {} ({}); review and re-stage them. Why: necro --explain {why}",
            count(total, "hit"),
            count(changed, "file"),
            rules.join(", ")
        ));
        if left > 0 {
            line(&format!(
                "necro: {} can't be fixed automatically:",
                count(left, "hit")
            ));
        }
    }
}

/// After a full-format check: how many of the hits `--fix` could clear.
pub fn fixable(n: usize, of: usize) {
    if n > 0 {
        line(&format!(
            "necro: {n} of {} can be fixed automatically: necro --fix",
            count(of, "hit")
        ));
    }
}
