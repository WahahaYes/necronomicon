//! `necro gdscan` (spec: Finders): GDScript layout checks that track state
//! across lines, read without parsing GDScript. One check per run.

use std::collections::HashSet;

use super::gdscript::{self, Kind, Source, Span};
use crate::command::Hit;

use super::grep::read_list;
use super::{known, tracked};
use crate::args::{self, Spec};

pub(super) const USAGE: &str = "necro gdscan [--files-from <file>] [--header <n>] [--item <n>] \
                     [--write [--only-at <file>]] (spacing|inline-lambda|doc-length|export-doc|uid|physics-context|resource-behavior|res-write|class-by-name|data-comment) [-- <pathspec>…]";

/// The checks `gdscan` knows.
const CHECKS: &[&str] = &[
    "spacing",
    "inline-lambda",
    "doc-length",
    "export-doc",
    "uid",
    "physics-context",
    "resource-behavior",
    "res-write",
    "class-by-name",
    "data-comment",
];

/// What `doc-length` allows when `--header` or `--item` isn't given.
const HEADER: usize = 10;
const ITEM: usize = 6;

/// Lines that may come before a file's header doc.
const PREAMBLE: &[&str] = &["@tool", "@icon", "class_name ", "extends "];

/// The `gdscan` finder.
pub fn run(args: &[String]) -> Result<Vec<Hit>, String> {
    let parsed = args::parse(
        args,
        &Spec {
            values: &["--files-from", "--only-at", "--header", "--item"],
            flags: &["--write"],
            pathspecs: true,
        },
    )
    .map_err(|e| e.with_usage(USAGE))?;
    let header = match parsed.value("--header") {
        Some(value) => lines_arg("--header", value)?,
        None => HEADER,
    };
    let item = match parsed.value("--item") {
        Some(value) => lines_arg("--item", value)?,
        None => ITEM,
    };
    let list = parsed.value("--files-from");
    let only_at = parsed.value("--only-at");
    let write = parsed.flag("--write");
    let check = args::check(&parsed.positional, CHECKS, USAGE)?;
    if (write || only_at.is_some()) && check != "spacing" {
        return Err(format!("--write goes with spacing: {USAGE}"));
    }
    let only = list.map(read_list).transpose()?;
    if check == "uid" {
        return uid(&parsed.pathspecs, only.as_ref());
    }
    if check == "class-by-name" {
        return class_by_name(&parsed.pathspecs, only.as_ref());
    }
    if check == "data-comment" {
        return data_comment(&parsed.pathspecs, only.as_ref());
    }
    let run: fn(&str, &Source, usize, usize, &mut Vec<Hit>) = match check {
        "spacing" => spacing,
        "inline-lambda" => inline_lambda,
        "doc-length" => doc_length,
        "export-doc" => export_doc,
        "physics-context" => physics_context,
        "resource-behavior" => resource_behavior,
        "res-write" => res_write,
        _ => unreachable!("args::check accepted {check}"),
    };
    let markers = ["#".to_string()];
    let mut hits = Vec::new();
    for path in gd_files(&parsed.pathspecs, only.as_ref())? {
        if let Some(src) = gdscript::scan_file(&path, &markers) {
            run(&path, &src, header, item, &mut hits);
        }
    }
    if !write {
        return Ok(hits);
    }
    let at: Option<HashSet<String>> = only_at.map(read_list).transpose()?.map(|l| {
        l.iter()
            .map(|h| h.splitn(3, ':').take(2).collect::<Vec<_>>().join(":"))
            .collect()
    });
    write_spacing(&hits, at.as_ref())
}

/// `spacing --write`: for each hit's block, join a top-level comment that
/// blank lines keep from its function (gdformat would widen that gap and
/// detach a `##` doc), then make two blank lines above the block. Bottom up,
/// so earlier line numbers hold, in the file's own line endings.
fn write_spacing(hits: &[Hit], at: Option<&HashSet<String>>) -> Result<Vec<Hit>, String> {
    let mut by_file: std::collections::BTreeMap<&str, Vec<usize>> = Default::default();
    for hit in hits {
        let path = &hit.path;
        let line = hit.line;
        if at.is_some_and(|a| !a.contains(&format!("{path}:{line}"))) {
            continue;
        }
        by_file.entry(path).or_default().push(line);
    }
    let mut fixed = Vec::new();
    for (path, mut blocks) in by_file {
        let text = std::fs::read_to_string(path).map_err(|e| format!("can't read {path}: {e}"))?;
        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let mut lines: Vec<&str> = text.split_inclusive('\n').collect();
        let blank = |l: &str| l.trim().is_empty();
        blocks.sort_unstable_by(|a, b| b.cmp(a));
        for &line in &blocks {
            let mut start = (line - 1).min(lines.len());
            let mut gap = start;
            while gap > 0 && blank(lines[gap - 1]) {
                gap -= 1;
            }
            if gap > 0 && gap < start && lines[gap - 1].starts_with('#') {
                lines.drain(gap..start);
                start = gap;
                while start > 0 && lines[start - 1].starts_with('#') {
                    start -= 1;
                }
            }
            let above = lines[..start].iter().rev().take_while(|l| blank(l)).count();
            for _ in above..2 {
                lines.insert(start, eol);
            }
        }
        std::fs::write(path, lines.concat()).map_err(|e| format!("can't write {path}: {e}"))?;
        blocks.reverse();
        fixed.extend(blocks.iter().map(|line| Hit {
            path: path.to_string(),
            line: *line,
            col: 1,
            endcol: None,
            label: "fixed".to_string(),
        }));
    }
    Ok(fixed)
}

/// A line limit: a whole number, at least 1.
fn lines_arg(flag: &str, value: &str) -> Result<usize, String> {
    match value.parse::<usize>() {
        Ok(n) if n > 0 => Ok(n),
        _ => Err(format!("{flag} takes a whole number of lines, got {value}")),
    }
}

/// Tracked `.gd` files matching the pathspecs (all of them when there are
/// none), kept to `--files-from`'s list when given.
pub(super) fn gd_files(
    pathspecs: &[String],
    only: Option<&HashSet<String>>,
) -> Result<Vec<String>, String> {
    let specs = if pathspecs.is_empty() {
        vec!["*.gd".to_string()]
    } else {
        pathspecs.to_vec()
    };
    Ok(known(&specs, None)?
        .into_iter()
        .filter(|p| p.ends_with(".gd"))
        .filter(|p| only.is_none_or(|o| o.contains(p)))
        .collect())
}

/// Leading lines that may come before the header doc: blanks, `#!`, plain `#`
/// comments, `@tool`, `extends`, ….
fn preamble_len(lines: &[String]) -> usize {
    lines
        .iter()
        .enumerate()
        .take_while(|(n, l)| {
            let t = l.trim();
            t.is_empty()
                || (*n == 0 && t.starts_with("#!"))
                || (t.starts_with('#') && !t.starts_with("##"))
                || PREAMBLE.iter().any(|p| t.starts_with(p))
        })
        .count()
}

/// `spacing`: a top-level func block (with its attached comments) needs 2 blank lines before it.
fn spacing(path: &str, src: &Source, _: usize, _: usize, hits: &mut Vec<Hit>) {
    let lines = &src.lines;
    let mut previous: Option<usize> = None;
    for (i, &depth) in src.depth.iter().enumerate() {
        let raw = &lines[i];
        if depth > 0
            || src.in_string[i]
            || !(raw.starts_with("func ") || raw.starts_with("static func "))
        {
            continue;
        }
        let mut start = i;
        while start > 0 && lines[start - 1].starts_with('#') {
            start -= 1;
        }
        let blank = lines[..start]
            .iter()
            .rev()
            .take_while(|l| l.trim().is_empty())
            .count();
        if let Some(p) = previous
            && blank < 2
        {
            let s = if blank == 1 { "" } else { "s" };
            hits.push(Hit {
                path: path.to_string(),
                line: start + 1,
                col: 1,
                endcol: None,
                label: format!("{blank} blank line{s}; the previous block starts at line {p}"),
            });
        }
        previous = Some(start + 1);
    }
}

/// `inline-lambda`: a lambda inside brackets opened on an earlier line (gdformat corrupts these).
fn inline_lambda(path: &str, src: &Source, _: usize, _: usize, hits: &mut Vec<Hit>) {
    for (n, col, end) in lambda_spans(src) {
        hits.push(Hit {
            path: path.to_string(),
            line: n,
            col,
            endcol: Some(end),
            label: String::new(),
        });
    }
}

/// Each lambda literal inside an open bracket, whether it opened on this line
/// or an earlier one: (line, col, endcol), 1-based. Strings and comments skip.
fn lambda_spans(src: &Source) -> Vec<(usize, usize, usize)> {
    let mut out = Vec::new();
    for (n, line) in src.lines.iter().enumerate() {
        if src.in_string[n] {
            continue;
        }
        let mut depth = src.depth[n];
        let mut prev_word = false;
        for span in &src.spans[n] {
            match span.kind {
                Kind::Comment => break,
                Kind::String => prev_word = false,
                Kind::Code => {
                    let code = &line[span.start..span.end];
                    let base = line[..span.start].chars().count();
                    for (i, (at, c)) in code.char_indices().enumerate() {
                        let col = base + i;
                        if "([{".contains(c) {
                            depth += 1;
                        } else if ")]}".contains(c) {
                            depth = depth.saturating_sub(1);
                        } else if depth > 0
                            && !prev_word
                            && let Some(len) = lambda_len(&code[at..])
                        {
                            out.push((n + 1, col + 1, col + len));
                        }
                        prev_word = c.is_alphanumeric() || c == '_';
                    }
                }
            }
        }
    }
    out
}

/// The length in chars of a lambda's `func` and `(`, with any space between.
fn lambda_len(rest: &str) -> Option<usize> {
    let tail = rest.strip_prefix("func")?;
    let args = tail.trim_start();
    if !args.starts_with('(') {
        return None;
    }
    Some("func".len() + tail[..tail.len() - args.len()].chars().count() + 1)
}

/// Whether a file holds a lambda that gdformat would corrupt.
pub(super) fn has_inline_lambda(path: &str) -> bool {
    let markers = ["#".to_string()];
    gdscript::scan_file(path, &markers).is_some_and(|src| !lambda_spans(&src).is_empty())
}

/// `doc-length`: a run of own-line `##` comments over `item` lines, or
/// `header` for the first one right after the preamble.
fn doc_length(path: &str, src: &Source, header: usize, item: usize, hits: &mut Vec<Hit>) {
    let preamble = preamble_len(&src.lines);
    // (first line, column, count)
    let mut blocks: Vec<(usize, usize, usize)> = Vec::new();
    let mut last: Option<usize> = None;
    for c in src
        .comments
        .iter()
        .filter(|c| c.own_line && c.doc && c.line >= preamble)
    {
        match blocks.last_mut() {
            Some(b) if last == Some(c.line.wrapping_sub(1)) => b.2 = c.line - b.0 + 1,
            _ => blocks.push((c.line, c.col, 1)),
        }
        last = Some(c.line);
    }
    for (i, (line, col, count)) in blocks.into_iter().enumerate() {
        let limit = if i == 0 && line == preamble {
            header
        } else {
            item
        };
        if count > limit {
            hits.push(Hit {
                path: path.to_string(),
                line: line + 1,
                col: col + 1,
                endcol: None,
                label: format!("{count} lines, over {limit}"),
            });
        }
    }
}

/// `export-doc`: an `@export` with no own-line `##` comment directly above it.
fn export_doc(path: &str, src: &Source, _: usize, _: usize, hits: &mut Vec<Hit>) {
    let documented: HashSet<usize> = src
        .comments
        .iter()
        .filter(|c| c.own_line && c.doc)
        .map(|c| c.line)
        .collect();
    for (n, line) in src.code.iter().enumerate() {
        let t = line.trim_start();
        if !t.starts_with("@export")
            || t[7..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
        {
            continue;
        }
        if n == 0 || !documented.contains(&(n - 1)) {
            let col = line[..line.len() - t.len()].chars().count() + 1;
            hits.push(Hit {
                path: path.to_string(),
                line: n + 1,
                col,
                endcol: Some(col + 6),
                label: String::new(),
            });
        }
    }
}

/// `physics-context`: a physics-step call inside `func _process`, which runs
/// once per rendered frame instead of once per physics tick. The same call in
/// `_physics_process` is fine, as are strings and comments naming one.
fn physics_context(path: &str, src: &Source, _: usize, _: usize, hits: &mut Vec<Hit>) {
    let mut current: Option<&str> = None;
    for (n, line) in src.code.iter().enumerate() {
        if src.in_string[n] {
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let top_level = line.len() == line.trim_start().len() && src.depth[n] == 0;
        if top_level {
            current = func_name(trimmed);
            if current != Some("_process") {
                continue;
            }
        } else if current != Some("_process") {
            continue;
        }
        for (col, end, label) in call_hits(&src.lines[n], &src.spans[n], PHYSICS_CALLS) {
            hits.push(Hit {
                path: path.to_string(),
                line: n + 1,
                col,
                endcol: Some(end),
                label: label.to_string(),
            });
        }
    }
}

/// The function a top-level line defines, if it defines one.
fn func_name(trimmed: &str) -> Option<&str> {
    let rest = trimmed
        .strip_prefix("func ")
        .or_else(|| trimmed.strip_prefix("static func "))?;
    let end = rest
        .find(|c: char| !c.is_alphanumeric() && c != '_')
        .unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    Some(&rest[..end])
}

/// Physics-step calls that belong in `_physics_process`: what to match and
/// what the hit calls it.
const PHYSICS_CALLS: &[(&str, &str)] = &[
    ("move_and_slide(", "move_and_slide()"),
    ("move_and_collide(", "move_and_collide()"),
    ("apply_central_force(", "apply_central_force()"),
    ("apply_central_impulse(", "apply_central_impulse()"),
    ("is_on_floor(", "is_on_floor()"),
    ("is_on_wall(", "is_on_wall()"),
    ("is_on_ceiling(", "is_on_ceiling()"),
    ("direct_space_state", "direct_space_state"),
    ("intersect_ray(", "intersect_ray()"),
    ("intersect_shape(", "intersect_shape()"),
    ("is_colliding(", "is_colliding()"),
    ("get_collider(", "get_collider()"),
    ("get_collision_point(", "get_collision_point()"),
    ("get_collision_normal(", "get_collision_normal()"),
];

/// Each call from a table on a line: (col, endcol, label), 1-based. Only code
/// spans count, so strings and comments don't; a match inside a longer
/// identifier (`my_move_and_slide(`) doesn't.
fn call_hits(
    line: &str,
    spans: &[Span],
    calls: &[(&'static str, &'static str)],
) -> Vec<(usize, usize, &'static str)> {
    let mut out = Vec::new();
    // Whether the char before the current span ends an identifier, which may
    // continue across the span boundary (code split around a string).
    let mut prev_word = false;
    for span in spans {
        match span.kind {
            Kind::Comment => break,
            Kind::String => prev_word = false,
            Kind::Code => {
                let code = &line[span.start..span.end];
                let base = line[..span.start].chars().count();
                for &(text, label) in calls {
                    let mut from = 0;
                    while let Some(rel) = code[from..].find(text) {
                        let at = from + rel;
                        let before_ok = if at > 0 {
                            !code[..at]
                                .chars()
                                .next_back()
                                .is_some_and(|c| c.is_alphanumeric() || c == '_')
                        } else {
                            !prev_word
                        };
                        let after = &code[at + text.len()..];
                        let after_ok = text.ends_with('(')
                            || after
                                .chars()
                                .next()
                                .is_none_or(|c| !c.is_alphanumeric() && c != '_');
                        if before_ok && after_ok {
                            let col = base + code[..at].chars().count() + 1;
                            out.push((col, col + text.chars().count() - 1, label));
                        }
                        from = at + text.len();
                    }
                }
                prev_word = code
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_');
            }
        }
    }
    out.sort_by_key(|&(col, _, _)| col);
    out
}

/// `resource-behavior`: node behavior in a file extending `Resource`: an
/// engine callback it defines, or a scene-tree call it makes. A Resource
/// holds data and pure logic, outside the scene tree; the same lines in a
/// `Node` script are fine, as are strings and comments naming them.
fn resource_behavior(path: &str, src: &Source, _: usize, _: usize, hits: &mut Vec<Hit>) {
    if !extends_resource(src) {
        return;
    }
    for (n, line) in src.code.iter().enumerate() {
        if src.in_string[n] {
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(name) = callback_def(trimmed) {
            let indent = line.len() - line.trim_start().len();
            let prefix = if trimmed.starts_with("static func ") {
                "static func ".len()
            } else {
                "func ".len()
            };
            let col = line[..indent + prefix].chars().count() + 1;
            hits.push(Hit {
                path: path.to_string(),
                line: n + 1,
                col,
                endcol: Some(col + name.chars().count() - 1),
                label: name.to_string(),
            });
        }
        for (col, end, label) in call_hits(&src.lines[n], &src.spans[n], RESOURCE_CALLS) {
            hits.push(Hit {
                path: path.to_string(),
                line: n + 1,
                col,
                endcol: Some(end),
                label: label.to_string(),
            });
        }
    }
}

/// Whether a file extends `Resource`: a top-level `extends Resource` line.
fn extends_resource(src: &Source) -> bool {
    src.code.iter().enumerate().any(|(n, line)| {
        if src.in_string[n] {
            return false;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() || line.len() != line.trim_start().len() || src.depth[n] != 0 {
            return false;
        }
        let Some(rest) = trimmed.strip_prefix("extends ") else {
            return false;
        };
        let end = rest
            .find(|c: char| !c.is_alphanumeric() && c != '_')
            .unwrap_or(rest.len());
        &rest[..end] == "Resource"
    })
}

/// The engine callback a func line defines, if it defines a flagged one.
fn callback_def(trimmed: &str) -> Option<&str> {
    let rest = trimmed
        .strip_prefix("func ")
        .or_else(|| trimmed.strip_prefix("static func "))?;
    let end = rest
        .find(|c: char| !c.is_alphanumeric() && c != '_')
        .unwrap_or(rest.len());
    let name = &rest[..end];
    ["_process", "_physics_process", "_input", "_unhandled_input"]
        .contains(&name)
        .then_some(name)
}

/// Node calls that don't belong in a `Resource`: what to match and what the
/// hit calls it.
const RESOURCE_CALLS: &[(&str, &str)] = &[
    ("move_and_slide(", "move_and_slide()"),
    ("add_child(", "add_child()"),
    ("queue_free(", "queue_free()"),
    ("get_node(", "get_node()"),
    ("get_tree(", "get_tree()"),
];

/// `uid`: in a repo that tracks `.gd.uid` files (Godot 4.4 and later),
/// every tracked `.gd` has its tracked `.uid`, and every `.uid` its `.gd`.
fn uid(pathspecs: &[String], only: Option<&HashSet<String>>) -> Result<Vec<Hit>, String> {
    let specs = if pathspecs.is_empty() {
        vec!["*.gd".to_string(), "*.gd.uid".to_string()]
    } else {
        pathspecs.to_vec()
    };
    let files = tracked(&specs, None)?;
    let gd: HashSet<&str> = files
        .iter()
        .filter(|p| p.ends_with(".gd"))
        .map(String::as_str)
        .collect();
    let uids: HashSet<&str> = files
        .iter()
        .filter_map(|p| p.strip_suffix(".uid").filter(|g| g.ends_with(".gd")))
        .collect();
    if uids.is_empty() {
        return Ok(vec![]);
    }
    let wanted = |p: &str| only.is_none_or(|o| o.contains(p));
    let mut hits: Vec<Hit> = gd
        .iter()
        .filter(|g| !uids.contains(*g) && wanted(g))
        .map(|g| Hit {
            path: g.to_string(),
            line: 0,
            col: 0,
            endcol: None,
            label: format!("no tracked {g}.uid"),
        })
        .chain(
            uids.iter()
                .filter(|g| !gd.contains(*g) && wanted(&format!("{g}.uid")))
                .map(|g| Hit {
                    path: format!("{g}.uid"),
                    line: 0,
                    col: 0,
                    endcol: None,
                    label: format!("no tracked {g}"),
                }),
        )
        .collect();
    hits.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(hits)
}

/// `res-write`: each `ResourceSaver` in the code of a file that isn't a `@tool` script.
fn res_write(path: &str, src: &Source, _: usize, _: usize, hits: &mut Vec<Hit>) {
    if is_tool(src) {
        return;
    }
    for (n, _) in src.code.iter().enumerate() {
        if src.in_string[n] {
            continue;
        }
        for (col, end, label) in call_hits(
            &src.lines[n],
            &src.spans[n],
            &[("ResourceSaver", "ResourceSaver")],
        ) {
            hits.push(Hit {
                path: path.to_string(),
                line: n + 1,
                col,
                endcol: Some(end),
                label: label.to_string(),
            });
        }
    }
}

/// Whether a top-level line annotates the script `@tool`.
fn is_tool(src: &Source) -> bool {
    src.code.iter().enumerate().any(|(n, line)| {
        let trimmed = line.trim();
        !src.in_string[n]
            && src.depth[n] == 0
            && line.len() == line.trim_start().len()
            && (trimmed == "@tool" || trimmed.starts_with("@tool "))
    })
}

/// `class-by-name`: each `res://` path to a script with a `class_name`, used
/// as code (`preload(`/`load(`, `extends`, a `const`'s value).
fn class_by_name(pathspecs: &[String], only: Option<&HashSet<String>>) -> Result<Vec<Hit>, String> {
    let projects: Vec<String> = known(&["*project.godot".to_string()], None)?
        .into_iter()
        .filter(|p| p == "project.godot" || p.ends_with("/project.godot"))
        .map(|p| p.trim_end_matches("project.godot").to_string())
        .collect();
    let res_path = |path: &str| -> String {
        let base = projects
            .iter()
            .filter(|d| path.starts_with(d.as_str()))
            .max_by_key(|d| d.len())
            .map_or("", String::as_str);
        format!("res://{}", &path[base.len()..])
    };
    let markers = ["#".to_string()];
    let mut named: std::collections::HashMap<(String, String), String> = Default::default();
    for path in gd_files(&[], None)? {
        if let Some(src) = gdscript::scan_file(&path, &markers)
            && let Some(name) = class_name(&src)
        {
            let base = res_path(&path);
            let dir = path[..path.len() - (base.len() - "res://".len())].to_string();
            named.insert((dir, base), name);
        }
    }
    let prefix = fancy_regex::Regex::new(
        r"(?:(?<![.\w])(?:preload|load)\s*\(\s*|^\s*extends\s+|^\s*const\s+\w+\s*(?::\s*\w+\s*)?:?=\s*)$",
    )
    .map_err(|e| super::regex_error(&e))?;
    let mut hits = Vec::new();
    for path in gd_files(pathspecs, only)? {
        let Some(src) = gdscript::scan_file(&path, &markers) else {
            continue;
        };
        let base = res_path(&path);
        let dir = &path[..path.len() - (base.len() - "res://".len())];
        for (n, spans) in src.spans.iter().enumerate() {
            if src.in_string[n] {
                continue;
            }
            let line = &src.lines[n];
            for span in spans.iter().filter(|s| s.kind == Kind::String) {
                let text = &line[span.start..span.end];
                let inner = text.trim_matches(|c| c == '"' || c == '\'');
                if !inner.starts_with("res://") {
                    continue;
                }
                let Some(name) = named.get(&(dir.to_string(), inner.to_string())) else {
                    continue;
                };
                if !prefix.is_match(&line[..span.start]).unwrap_or(false) {
                    continue;
                }
                let at = span.start + text.find("res://").unwrap_or(0);
                let col = line[..at].chars().count() + 1;
                hits.push(Hit {
                    path: path.clone(),
                    line: n + 1,
                    col,
                    endcol: Some(col + inner.chars().count() - 1),
                    label: name.clone(),
                });
            }
        }
    }
    Ok(hits)
}

/// The `class_name` a script declares at top level, if any.
fn class_name(src: &Source) -> Option<String> {
    src.code.iter().enumerate().find_map(|(n, line)| {
        if src.in_string[n] || src.depth[n] != 0 || line.len() != line.trim_start().len() {
            return None;
        }
        let rest = line.trim().strip_prefix("class_name")?;
        if !rest.starts_with(char::is_whitespace) {
            return None;
        }
        let name: String = rest
            .trim_start()
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        (!name.is_empty()).then_some(name)
    })
}

/// Godot's data files, the pathspecs `data-comment` takes by default.
const DATA_FILES: &[&str] = &[
    "*.tscn",
    "*.tres",
    "*.godot",
    "*.cfg",
    "*.gdextension",
    "*.import",
];

/// The header Godot writes at the top of `project.godot`.
const PROJECT_HEADER: &[&str] = &[
    "; Engine configuration file.",
    "; It's best edited using the editor UI and not directly,",
    "; since the parameters that go here are not all obvious.",
    ";",
    "; Format:",
    ";   [section] ; section goes between []",
    ";   param=value ; assign values to parameters",
];

/// `data-comment`: each full-line `;` comment in a Godot data file, outside
/// multi-line string values and Godot's own `project.godot` header.
fn data_comment(pathspecs: &[String], only: Option<&HashSet<String>>) -> Result<Vec<Hit>, String> {
    let specs: Vec<String> = if pathspecs.is_empty() {
        DATA_FILES.iter().map(|s| s.to_string()).collect()
    } else {
        pathspecs.to_vec()
    };
    let mut hits = Vec::new();
    for path in known(&specs, None)? {
        if only.is_some_and(|o| !o.contains(&path)) {
            continue;
        }
        let Some(lines) = super::text_lines(&path) else {
            continue;
        };
        let name = path.rsplit('/').next().unwrap_or(&path);
        let start = if name == "project.godot"
            && lines.len() >= PROJECT_HEADER.len()
            && lines.iter().zip(PROJECT_HEADER).all(|(l, h)| l == h)
        {
            PROJECT_HEADER.len()
        } else {
            0
        };
        let mut in_string = false;
        for (n, line) in lines.iter().enumerate().skip(start) {
            if !in_string && line.trim_start().starts_with(';') {
                hits.push(Hit {
                    path: path.clone(),
                    line: n + 1,
                    col: 1,
                    endcol: None,
                    label: String::new(),
                });
            }
            if unescaped_quotes(line) % 2 == 1 {
                in_string = !in_string;
            }
        }
    }
    Ok(hits)
}

/// The `"` in `line` not escaped by a backslash.
fn unescaped_quotes(line: &str) -> usize {
    let mut count = 0;
    let mut escaped = false;
    for c in line.chars() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            count += 1;
        }
    }
    count
}
