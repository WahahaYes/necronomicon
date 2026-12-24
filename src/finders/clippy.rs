//! `necro clippy` (spec: Finders): clippy lints as hits, one cached run per
//! workspace for every rule that uses it.

use crate::args::{self, Spec};
use crate::command::Hit;
use std::collections::{BTreeMap, HashSet};
use std::process::Command;

use regex::Regex;
use serde_json::Value;

use super::cargo::{Workspace, cache, relative, touched, workspaces};
use super::grep::read_list;

pub(super) const USAGE: &str = "necro clippy [--files-from <file>] [--tests] [--match <regex>] [--skip <regex>] (<lint>… | --others [--except=<lint>,…])";

/// Every lint a run sets to warn, the ones necro:rust uses. One fixed list
/// keeps clippy's arguments the same for every rule, so cargo replays its
/// cached result instead of checking again.
const LINTS: &[&str] = &[
    "allow_attributes",
    "allow_attributes_without_reason",
    "cast_possible_truncation",
    "dbg_macro",
    "expect_used",
    "let_underscore_must_use",
    "todo",
    "undocumented_unsafe_blocks",
    "unimplemented",
    "unused_result_ok",
    "unwrap_used",
];

struct Options {
    /// `--files-from`: only the workspaces these files belong to.
    only: Option<HashSet<String>>,
    tests: bool,
    keep: Option<Regex>,
    drop: Option<Regex>,
    lints: Vec<String>,
    /// `--others`: every other warning, minus `except` (names without `clippy::`).
    others: bool,
    except: Vec<String>,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let parsed = args::parse(
        args,
        &Spec {
            values: &["--files-from", "--match", "--skip", "--except"],
            flags: &["--tests", "--others"],
            pathspecs: false,
        },
    )
    .map_err(|e| e.with_usage(USAGE))?;

    let tests = parsed.flag("--tests");
    let others = parsed.flag("--others");

    let keep = parsed
        .value("--match")
        .map(|pattern| Regex::new(pattern).map_err(|_| format!("`{pattern}` isn't a valid regex")))
        .transpose()?;

    let drop = parsed
        .value("--skip")
        .map(|pattern| Regex::new(pattern).map_err(|_| format!("`{pattern}` isn't a valid regex")))
        .transpose()?;

    let except: Vec<String> = parsed
        .values("--except")
        .into_iter()
        .flat_map(|list| {
            list.split(',')
                .map(|l| l.trim().trim_start_matches("clippy::").to_string())
                .filter(|l| !l.is_empty())
        })
        .collect();

    let lints: Vec<String> = parsed
        .positional
        .iter()
        .map(|lint| {
            if LINTS.contains(&lint.as_str()) {
                Ok(lint.clone())
            } else {
                Err(format!(
                    "{lint} isn't one of necro clippy's lints: {}",
                    LINTS.join(", ")
                ))
            }
        })
        .collect::<Result<Vec<_>, _>>()?;

    if others && !lints.is_empty() {
        return Err(format!("--others takes no lints: {USAGE}"));
    }
    if !others && !except.is_empty() {
        return Err(format!("--except goes with --others: {USAGE}"));
    }
    if !others && lints.is_empty() {
        return Err(format!("give at least one lint: {USAGE}"));
    }

    let only = parsed.value("--files-from").map(read_list).transpose()?;

    Ok(Options {
        only,
        tests,
        keep,
        drop,
        lints,
        others,
        except,
    })
}

/// The `clippy` finder: the given lints' hits in every workspace.
pub fn run(args: &[String]) -> Result<Vec<Hit>, String> {
    let o = parse(args)?;
    let wanted: Vec<String> = o.lints.iter().map(|l| format!("clippy::{l}")).collect();
    // (path, line) -> (column, location, message): one hit per line.
    let mut hits: BTreeMap<(String, usize), (usize, String, String)> = BTreeMap::new();
    let mut found = workspaces()?;
    if let Some(only) = &o.only {
        found = touched(found, only);
    }
    for ws in found {
        check(&ws, &o, &wanted, &mut hits)?;
    }
    Ok(hits
        .into_iter()
        .map(|((path, line), (start, col, message))| {
            let endcol = if col.contains('-') {
                col.split_once('-').and_then(|(_, e)| e.parse().ok())
            } else {
                None
            };
            Hit {
                path,
                line,
                col: start,
                endcol,
                label: message,
            }
        })
        .collect())
}

fn check(
    ws: &Workspace,
    o: &Options,
    wanted: &[String],
    hits: &mut BTreeMap<(String, usize), (usize, String, String)>,
) -> Result<(), String> {
    let mut cmd = Command::new("cargo");
    cmd.args(["clippy", "--quiet", "--message-format=json", "--workspace"]);
    if o.tests {
        cmd.arg("--all-targets");
    }
    // Its own target folder: arguments that differ from the repo's own clippy
    // run would otherwise make each recheck what the other just checked.
    cmd.arg("--target-dir").arg(cache(ws));
    cmd.arg("--");
    cmd.args(LINTS.iter().map(|l| format!("-Wclippy::{l}")));
    // A lint a crate raises to deny is still a hit, not a build error.
    cmd.arg("--cap-lints=warn");
    // Only a cold build waits its turn: a warm one replays in a moment.
    let warm = cache(ws).join(if o.tests { ".warm-tests" } else { ".warm" });
    let turn = if warm.exists() {
        None
    } else {
        one_build_at_a_time()
    };
    let out = cmd
        .current_dir(&ws.root)
        .output()
        .map_err(|e| format!("can't run cargo: {e}"))?;
    drop(turn);
    let mut errors = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let Ok(msg) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if msg["reason"] != "compiler-message" {
            continue;
        }
        let diag = &msg["message"];
        if diag["level"] == "error" {
            let text = diag["rendered"].as_str().or(diag["message"].as_str());
            errors.push(text.unwrap_or_default().to_string());
        }
        let code = diag["code"]["code"].as_str().unwrap_or_default();
        let name = code.trim_start_matches("clippy::");
        let keep = if o.others {
            diag["level"] == "warning"
                && !code.is_empty()
                && !LINTS.contains(&name)
                && !o.except.iter().any(|e| e == name)
        } else {
            wanted.iter().any(|w| w == code)
        };
        if !keep {
            continue;
        }
        let Some(span) = user_span(diag) else {
            continue;
        };
        let file = span["file_name"].as_str().unwrap_or_default();
        let Some(path) = relative(&ws.root.join(file)) else {
            continue;
        };
        let text = highlighted(span);
        if o.keep.as_ref().is_some_and(|re| !re.is_match(&text))
            || o.drop.as_ref().is_some_and(|re| re.is_match(&text))
        {
            continue;
        }
        let (line, start, end) = (
            number(&span["line_start"]),
            number(&span["column_start"]),
            number(&span["column_end"]),
        );
        let mut col = start.to_string();
        if line == number(&span["line_end"]) && end > start + 1 {
            col = format!("{start}-{}", end - 1);
        }
        // Two of a rule's lints on one line (allow_attributes and its
        // _without_reason twin) are one violation, at the leftmost column.
        let mut message = diag["message"].as_str().unwrap_or_default().to_string();
        if o.others {
            message = format!("{message} ({code})");
        }
        let slot = hits
            .entry((path, line))
            .or_insert((start, col.clone(), message.clone()));
        if start < slot.0 {
            *slot = (start, col, message);
        }
    }
    if !out.status.success() || !errors.is_empty() {
        let mut text = errors.concat();
        if text.is_empty() {
            text = String::from_utf8_lossy(&out.stderr).trim().to_string();
        }
        return Err(text.trim_end().to_string());
    }
    // necro-allow rust/swallowed-error: without the marker the next run only waits its turn again
    let _ = std::fs::write(warm, "");
    Ok(())
}

/// Wait for this machine's other cold `necro clippy` builds; the lock holds
/// until the file is dropped. Concurrent rules would otherwise check two cold
/// workspaces at once, each with its full share of memory. Without a lock
/// file (a read-only temp folder) builds simply overlap.
fn one_build_at_a_time() -> Option<std::fs::File> {
    let path = std::env::temp_dir().join("necro-clippy.lock");
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .ok()?;
    file.lock().ok()?;
    Some(file)
}

/// The diagnostic's primary span in the repo's code, following macro
/// expansions out of files outside it.
fn user_span(diag: &Value) -> Option<&Value> {
    for first in diag["spans"].as_array()? {
        let mut span = first;
        while span["is_primary"] == true {
            let file = span["file_name"].as_str().unwrap_or_default();
            if !std::path::Path::new(file).is_absolute() {
                return Some(span);
            }
            span = &span["expansion"]["span"];
        }
    }
    None
}

/// The span's source text: the highlighted part of each line it covers.
fn highlighted(span: &Value) -> String {
    let lines = span["text"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let parts: Vec<String> = lines
        .iter()
        .map(|t| {
            let text = t["text"].as_str().unwrap_or_default();
            let (from, to) = (number(&t["highlight_start"]), number(&t["highlight_end"]));
            text.chars()
                .skip(from.saturating_sub(1))
                .take(to.saturating_sub(from))
                .collect()
        })
        .collect();
    parts.join("\n").trim().to_string()
}

/// A 1-based position from cargo's JSON; 0 when it's missing.
fn number(v: &Value) -> usize {
    v.as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0)
}
