//! `necro agent-files` (spec: Finders): the files coding agents read, kept
//! in the shape every harness finds: AGENTS.md with a CLAUDE.md beside it,
//! skills in `.agents/skills` linked from `.claude/skills`. It checks the
//! whole working folder, since the files are judged in pairs.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use crate::command::Hit;
use regex::Regex;

use crate::yaml::{self, Value};

use super::grep::read_list;
use crate::args::{self, Spec};

pub(super) const USAGE: &str = "necro agent-files [--write [--only-at <file>]] \
     (claude-md|claude-md-alone|skill-link|skill-misplaced|skill-frontmatter|\
     other-instructions|rule-reference|stale-skill)";

/// The checks `agent-files` knows.
const CHECKS: &[&str] = &[
    "claude-md",
    "claude-md-alone",
    "skill-link",
    "skill-misplaced",
    "skill-frontmatter",
    "other-instructions",
    "rule-reference",
    "stale-skill",
];

/// What a CLAUDE.md holds when AGENTS.md has the content.
const IMPORT: &str = "@AGENTS.md";

/// Instruction files other harnesses read, whose content belongs in AGENTS.md.
const OTHER: &[&str] = &[
    ".cursorrules",
    ".windsurfrules",
    ".clinerules",
    ".github/copilot-instructions.md",
    "GEMINI.md",
];

/// One tracked path: whether git records it as a symlink.
struct Entry {
    link: bool,
}

/// The `agent-files` finder.
pub fn run(args: &[String]) -> Result<Vec<Hit>, String> {
    let parsed = args::parse(
        args,
        &Spec {
            values: &["--only-at", "--files-from"],
            flags: &["--write"],
            pathspecs: false,
        },
    )
    .map_err(|e| e.with_usage(USAGE))?;
    let write = parsed.flag("--write");
    let only_at = parsed.value("--only-at");
    let check = args::check(&parsed.positional, CHECKS, USAGE)?;
    if (write || only_at.is_some()) && !["claude-md", "skill-link"].contains(&check) {
        return Err(format!(
            "--write goes with claude-md and skill-link: {USAGE}"
        ));
    }
    let index = index()?;
    let hits = match check {
        "claude-md" => claude_md(&index),
        "claude-md-alone" => claude_md_alone(&index),
        "skill-link" => skill_link(&index),
        "skill-misplaced" => skill_misplaced(&index),
        "skill-frontmatter" => skill_frontmatter(&index),
        "other-instructions" => other_instructions(&index),
        "rule-reference" => rule_reference(&index)?,
        "stale-skill" => stale_skill(&index),
        _ => unreachable!("args::check accepted {check}"),
    };
    if !write {
        return Ok(hits);
    }
    let only: Option<HashSet<String>> = only_at.map(read_list).transpose()?.map(|l| {
        l.into_iter()
            .map(|a| a.split(':').next().unwrap_or_default().to_string())
            .collect()
    });
    let mut fixed = Vec::new();
    for hit in hits {
        let path = &hit.path;
        if only.as_ref().is_some_and(|o| !o.contains(path)) {
            continue;
        }
        if fix(check, path)? {
            fixed.push(Hit {
                path: path.to_string(),
                line: 0,
                col: 0,
                endcol: None,
                label: "fixed".to_string(),
            });
        }
    }
    Ok(fixed)
}

/// Every path under the working folder that git tracks, or would track (an
/// untracked file not ignored, such as one `--fix` just created), that still
/// exists: git's index says which tracked ones are symlinks, the disk the rest.
fn index() -> Result<BTreeMap<String, Entry>, String> {
    let list = |args: &[&str]| -> Result<String, String> {
        let out = crate::files::git()
            .args(args)
            .output()
            .map_err(|e| format!("can't run git: {e}"))?;
        if !out.status.success() {
            return Err("git ls-files failed".into());
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let on_disk = |p: &str| std::fs::symlink_metadata(p).ok();
    let mut out = BTreeMap::new();
    for rec in list(&["ls-files", "-s", "-z"])?.split('\0') {
        if let Some((meta, path)) = rec.split_once('\t')
            && on_disk(path).is_some()
        {
            out.insert(
                path.to_string(),
                Entry {
                    link: meta.starts_with("120000"),
                },
            );
        }
    }
    for path in list(&["ls-files", "-z", "-o", "--exclude-standard"])?.split('\0') {
        if let Some(meta) = on_disk(path).filter(|_| !path.is_empty()) {
            out.insert(
                path.to_string(),
                Entry {
                    link: meta.file_type().is_symlink(),
                },
            );
        }
    }
    Ok(out)
}

/// A tracked symlink's target: the link on disk, or, where the checkout
/// wrote links as plain files (Windows without symlinks), the file's text.
fn target(path: &str) -> String {
    std::fs::read_link(path)
        .map(|t| t.to_string_lossy().into_owned())
        .or_else(|_| std::fs::read_to_string(path))
        .unwrap_or_default()
        .trim()
        .trim_end_matches('/')
        .to_string()
}

/// The folder part of a path, with its trailing slash ("" at the top).
fn dir_of(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..=i])
}

/// The file name part of a path.
fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// `claude-md`: each AGENTS.md has a CLAUDE.md beside it holding only `@AGENTS.md` (or linking to it).
fn claude_md(index: &BTreeMap<String, Entry>) -> Vec<Hit> {
    let mut hits = Vec::new();
    for path in index.keys().filter(|p| base(p) == "AGENTS.md") {
        let claude = format!("{}CLAUDE.md", dir_of(path));
        match index.get(&claude) {
            None => hits.push(Hit {
                path: path.to_string(),
                line: 0,
                col: 0,
                endcol: None,
                label: "no CLAUDE.md beside it".to_string(),
            }),
            Some(e) if e.link => {
                if target(&claude) != "AGENTS.md" {
                    let target = target(&claude);
                    hits.push(Hit {
                        path: claude.clone(),
                        line: 0,
                        col: 0,
                        endcol: None,
                        label: format!("links to {}, not AGENTS.md", target),
                    });
                }
            }
            Some(_) => {
                let text = std::fs::read_to_string(&claude).unwrap_or_default();
                if text.trim() != IMPORT {
                    hits.push(Hit {
                        path: claude,
                        line: 0,
                        col: 0,
                        endcol: None,
                        label: format!("holds more than {IMPORT}"),
                    });
                }
            }
        }
    }
    hits
}

/// `claude-md-alone`: a CLAUDE.md with no AGENTS.md beside it.
fn claude_md_alone(index: &BTreeMap<String, Entry>) -> Vec<Hit> {
    index
        .keys()
        .filter(|p| {
            base(p) == "CLAUDE.md" && !index.contains_key(&format!("{}AGENTS.md", dir_of(p)))
        })
        .map(|p| Hit {
            path: p.to_string(),
            line: 0,
            col: 0,
            endcol: None,
            label: "no AGENTS.md beside it".to_string(),
        })
        .collect()
}

/// Skills in `.agents/skills`: (prefix before `.agents/`, name) for each tracked `SKILL.md`.
fn agent_skills(index: &BTreeMap<String, Entry>) -> Vec<(String, String)> {
    let Ok(re) = Regex::new(r"^(.*?)\.agents/skills/([^/]+)/SKILL\.md$") else {
        return vec![];
    };
    index
        .keys()
        .filter_map(|p| re.captures(p).map(|c| (c[1].to_string(), c[2].to_string())))
        .collect()
}

/// `skill-link`: each skill in `.agents/skills` has a `.claude/skills/<name>` link to it.
fn skill_link(index: &BTreeMap<String, Entry>) -> Vec<Hit> {
    let mut hits = Vec::new();
    for (prefix, name) in agent_skills(index) {
        let skill = format!("{prefix}.agents/skills/{name}/SKILL.md");
        let link = format!("{prefix}.claude/skills/{name}");
        let want = format!("../../.agents/skills/{name}");
        match index.get(&link) {
            Some(e) if e.link && target(&link) == want => {}
            Some(e) if e.link => hits.push(Hit {
                path: skill,
                line: 0,
                col: 0,
                endcol: None,
                label: format!("{link} links to {}, not {want}", target(&link)),
            }),
            // A real folder there is skill-misplaced's to report.
            _ if index.keys().any(|p| p.starts_with(&format!("{link}/"))) => {}
            _ => hits.push(Hit {
                path: skill,
                line: 0,
                col: 0,
                endcol: None,
                label: format!("no {link} link"),
            }),
        }
    }
    hits
}

/// `skill-misplaced`: a real skill folder in `.claude/skills`, or a link there to no skill.
fn skill_misplaced(index: &BTreeMap<String, Entry>) -> Vec<Hit> {
    let Ok(re) = Regex::new(r"^(.*?)\.claude/skills/([^/]+)(/.*)?$") else {
        return vec![];
    };
    let mut seen = HashSet::new();
    let mut hits = Vec::new();
    for (path, entry) in index {
        let Some(c) = re.captures(path) else { continue };
        let (prefix, name) = (&c[1], &c[2]);
        if !seen.insert(format!("{prefix}{name}")) {
            continue;
        }
        if c.get(3).is_some() {
            let folder = format!("{prefix}.claude/skills/{name}");
            let file = [format!("{folder}/SKILL.md"), path.clone()]
                .into_iter()
                .find(|f| index.contains_key(f))
                .unwrap_or_default();
            hits.push(Hit {
                path: file,
                line: 0,
                col: 0,
                endcol: None,
                label: "a skill folder in .claude/skills; it belongs in .agents/skills".to_string(),
            });
        } else if entry.link {
            let skill = format!("{prefix}.agents/skills/{name}/SKILL.md");
            if !index.contains_key(&skill) {
                hits.push(Hit {
                    path: path.to_string(),
                    line: 0,
                    col: 0,
                    endcol: None,
                    label: format!(
                        "links to {}, which isn't a skill in .agents/skills",
                        target(path)
                    ),
                });
            }
        }
    }
    hits
}

/// A SKILL.md's frontmatter, from between its two `---` lines.
enum Frontmatter {
    /// The file doesn't open with a `---` line.
    Missing,
    /// The text between the `---` lines isn't one YAML mapping.
    Invalid(yaml::Pos, String),
    /// The parsed mapping, positions counted from the file's line 1.
    Parsed(yaml::Node),
}

/// Read a SKILL.md's frontmatter, parsing it as YAML and shifting its
/// positions from the body (which starts on line 2) to the file.
fn frontmatter(path: &str) -> Frontmatter {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Frontmatter::Missing;
    };
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return Frontmatter::Missing;
    }
    let body: Vec<&str> = lines.take_while(|l| l.trim() != "---").collect();
    match yaml::parse(&body.join("\n")) {
        Ok(mut node) => {
            shift(&mut node, 1);
            if matches!(node.value, Value::Map(_) | Value::Null) {
                Frontmatter::Parsed(node)
            } else {
                let message = format!("expected a mapping, got {}", node.kind());
                Frontmatter::Invalid(node.pos, message)
            }
        }
        Err((pos, message)) => Frontmatter::Invalid(
            yaml::Pos {
                line: pos.line + 1,
                col: pos.col,
            },
            message,
        ),
    }
}

/// Move every position in the tree down by `lines`.
fn shift(node: &mut yaml::Node, lines: usize) {
    node.pos.line += lines;
    match &mut node.value {
        Value::Map(items) => {
            for (key, value) in items {
                key.pos.line += lines;
                shift(value, lines);
            }
        }
        Value::Seq(items) => {
            for item in items {
                shift(item, lines);
            }
        }
        Value::Str(_) | Value::Plain(_) | Value::Null => {}
    }
}

/// A mapping key's value and its line, from a parsed mapping.
fn field<'a>(node: &'a yaml::Node, name: &str) -> Option<(&'a yaml::Node, usize)> {
    let Value::Map(items) = &node.value else {
        return None;
    };
    items
        .iter()
        .find(|(key, _)| key.name == name)
        .map(|(key, value)| (value, key.pos.line))
}

/// A scalar's text, whether YAML read it as a string or a plain scalar.
fn scalar(node: &yaml::Node) -> Option<&str> {
    match &node.value {
        Value::Str(s) | Value::Plain(s) => Some(s),
        _ => None,
    }
}

/// `skill-frontmatter`: each SKILL.md opens with frontmatter naming its folder and saying what it's for.
fn skill_frontmatter(index: &BTreeMap<String, Entry>) -> Vec<Hit> {
    let mut hits = Vec::new();
    for path in index.keys().filter(|p| base(p) == "SKILL.md") {
        let folder = base(dir_of(path).trim_end_matches('/'));
        let node = match frontmatter(path) {
            Frontmatter::Missing => {
                hits.push(Hit {
                    path: path.to_string(),
                    line: 1,
                    col: 1,
                    endcol: None,
                    label: "no --- frontmatter".to_string(),
                });
                continue;
            }
            Frontmatter::Invalid(pos, message) => {
                hits.push(Hit {
                    path: path.to_string(),
                    line: pos.line,
                    col: pos.col,
                    endcol: None,
                    label: message,
                });
                continue;
            }
            Frontmatter::Parsed(node) => node,
        };
        match field(&node, "name") {
            None => hits.push(Hit {
                path: path.to_string(),
                line: 1,
                col: 1,
                endcol: None,
                label: "no name".to_string(),
            }),
            Some((value, line)) => {
                let name = scalar(value).unwrap_or_default();
                if name != folder {
                    hits.push(Hit {
                        path: path.to_string(),
                        line,
                        col: 1,
                        endcol: None,
                        label: format!("name {name} isn't the folder's, {folder}"),
                    });
                } else if !crate::config::valid_name(name) || name.len() > 64 {
                    hits.push(Hit {
                        path: path.to_string(),
                        line,
                        col: 1,
                        endcol: None,
                        label: format!(
                            "name {name} isn't lowercase words joined by hyphens, up to 64 characters"
                        ),
                    });
                }
            }
        }
        match field(&node, "description").and_then(|(value, line)| scalar(value).map(|d| (d, line)))
        {
            None | Some(("", _)) => hits.push(Hit {
                path: path.to_string(),
                line: 1,
                col: 1,
                endcol: None,
                label: "no description".to_string(),
            }),
            Some((description, line)) if description.len() > 1024 => hits.push(Hit {
                path: path.to_string(),
                line,
                col: 1,
                endcol: None,
                label: format!("description over 1024 characters ({})", description.len()),
            }),
            Some(_) => {}
        }
    }
    hits
}

/// `other-instructions`: another harness's instruction file with content that doesn't point to AGENTS.md.
fn other_instructions(index: &BTreeMap<String, Entry>) -> Vec<Hit> {
    index
        .keys()
        .filter(|p| {
            OTHER
                .iter()
                .any(|o| *p == o || p.ends_with(&format!("/{o}")))
        })
        .filter(|p| {
            let text = std::fs::read_to_string(p).unwrap_or_default();
            !text.trim().is_empty() && !text.contains("AGENTS.md")
        })
        .map(|p| Hit {
            path: p.to_string(),
            line: 0,
            col: 0,
            endcol: None,
            label: "instructions outside AGENTS.md".to_string(),
        })
        .collect()
}

/// `rule-reference`: a rule named in AGENTS.md, CLAUDE.md or a SKILL.md that the config here doesn't have.
fn rule_reference(index: &BTreeMap<String, Entry>) -> Result<Vec<Hit>, String> {
    let cwd = std::env::current_dir().map_err(|e| format!("can't read the current folder: {e}"))?;
    let root = crate::files::find_root(&cwd).ok_or("no necro.yaml here or above")?;
    let config = crate::config::load(&root, &crate::files::list(&root))
        .map_err(|_| "necro.yaml doesn't load; run necro for the errors".to_string())?;
    let known: HashSet<String> = config
        .rules
        .iter()
        .map(|r| r.name.clone())
        .chain(crate::config::builtins().iter().map(|r| r.name.clone()))
        .collect();
    let packs = crate::packs::names();
    let Ok(re) = Regex::new(
        r"necro\s+(?:--explain|--rule)\s+([a-z0-9][a-z0-9/-]*)|`([a-z0-9][a-z0-9-]*/[a-z0-9][a-z0-9-]*)`",
    ) else {
        return Ok(vec![]);
    };
    let mut hits = Vec::new();
    for path in index
        .keys()
        .filter(|p| ["AGENTS.md", "CLAUDE.md", "SKILL.md"].contains(&base(p)))
    {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        for (n, line) in text.lines().enumerate() {
            for c in re.captures_iter(line) {
                let (m, explicit) = match (c.get(1), c.get(2)) {
                    (Some(m), _) => (m, true),
                    (None, Some(m)) => (m, false),
                    _ => continue,
                };
                let name = m.as_str();
                // A backticked `a/b` names a rule only when `a` is a pack.
                let pack_rule = name
                    .split_once('/')
                    .is_some_and(|(p, _)| packs.contains(&p));
                if known.contains(name) || (!explicit && !pack_rule) {
                    continue;
                }
                hits.push(named(path, n + 1, line, m.start(), name));
            }
            for (start, name) in pointers(line) {
                if !known.contains(name) {
                    hits.push(named(path, n + 1, line, start, name));
                }
            }
        }
    }
    Ok(hits)
}

/// A hit on `name`, at byte `start` of a line.
fn named(path: &str, n: usize, line: &str, start: usize, name: &str) -> Hit {
    let col = line[..start].chars().count() + 1;
    Hit {
        path: path.to_string(),
        line: n,
        col,
        endcol: Some(col + name.chars().count() - 1),
        label: name.to_string(),
    }
}

/// The unprefixed rule names a line points at, each with its byte offset:
/// the backticked names in `(necro: …)`, or in a bracket of nothing else
/// later in a sentence that says necro (`necro checks it (…)`).
fn pointers(line: &str) -> Vec<(usize, &str)> {
    const NAME: &str = "`[a-z0-9]+(?:-[a-z0-9]+)*`";
    let (Ok(bracket), Ok(only), Ok(says), Ok(name)) = (
        Regex::new(r"\(([^()]*)\)"),
        Regex::new(&format!(r"^{NAME}(?:(?:, and |, | and | or ){NAME})*$")),
        Regex::new(r"\bnecro(?:[ ,]|$)[^.;]*$"),
        Regex::new(NAME),
    ) else {
        return vec![];
    };
    let mut found = Vec::new();
    for inner in bracket.captures_iter(line).filter_map(|c| c.get(1)) {
        let text = inner.as_str();
        let before = &line[..inner.start() - 1];
        if text.starts_with("necro:") || (only.is_match(text) && says.is_match(before)) {
            found.extend(name.find_iter(text).map(|m| {
                let quoted = m.as_str();
                (inner.start() + m.start() + 1, &quoted[1..quoted.len() - 1])
            }));
        }
    }
    found
}

/// The version an installed necro skill was written by, from `metadata: necro-version:`.
fn stamped_version(node: &yaml::Node) -> Option<(usize, String)> {
    let (metadata, _) = field(node, "metadata")?;
    let (version, line) = field(metadata, "necro-version")?;
    Some((line, scalar(version)?.to_string()))
}

/// `stale-skill`: a skill `necro skills install` wrote for another necro version.
fn stale_skill(index: &BTreeMap<String, Entry>) -> Vec<Hit> {
    let current = env!("CARGO_PKG_VERSION");
    index
        .keys()
        .filter(|p| base(p) == "SKILL.md" && !index.get(*p).is_some_and(|e| e.link))
        .filter_map(|p| {
            let Frontmatter::Parsed(node) = frontmatter(p) else {
                return None;
            };
            let (n, v) = stamped_version(&node)?;
            (v != current).then(|| Hit {
                path: p.to_string(),
                line: n,
                col: 1,
                endcol: None,
                label: format!("from necro {v}; this is necro {current}"),
            })
        })
        .collect()
}

/// Fix one hit's file; whether anything changed.
fn fix(check: &str, path: &str) -> Result<bool, String> {
    match check {
        "claude-md" if base(path) == "AGENTS.md" => {
            let claude = format!("{}CLAUDE.md", dir_of(path));
            if Path::new(&claude).exists() {
                return Ok(false);
            }
            std::fs::write(&claude, format!("{IMPORT}\n"))
                .map_err(|e| format!("can't write {claude}: {e}"))?;
            Ok(true)
        }
        "skill-link" => {
            let Some((prefix, rest)) = path.split_once(".agents/skills/") else {
                return Ok(false);
            };
            let name = rest.split('/').next().unwrap_or_default();
            let folder = format!("{prefix}.claude/skills");
            let link = format!("{folder}/{name}");
            let meta = std::fs::symlink_metadata(&link);
            if meta.as_ref().is_ok_and(|m| !m.file_type().is_symlink()) {
                return Ok(false);
            }
            if meta.is_ok() {
                std::fs::remove_file(&link).map_err(|e| format!("can't replace {link}: {e}"))?;
            }
            std::fs::create_dir_all(&folder).map_err(|e| format!("can't create {folder}: {e}"))?;
            crate::files::symlink(&format!("../../.agents/skills/{name}"), Path::new(&link))?;
            Ok(true)
        }
        _ => Ok(false),
    }
}
