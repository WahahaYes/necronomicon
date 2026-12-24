//! File patterns that match nothing (spec: Narrowed runs): a rule whose
//! folder moved keeps passing while it checks nothing.

use std::path::Path;

use crate::config::{Config, Rule};
use crate::finders::{self, Pattern};

/// One pattern of a rule that no file matches.
pub struct Dead {
    pub rule: String,
    pub pattern: String,
}

/// The dead patterns of the repo's own rules, or of the `only` one: each
/// `files` pattern, and each a `necro grep` command searches. A pack's
/// patterns aren't judged, since they cover files a repo may not have.
pub fn dead(config: &Config, root: &Path, only: Option<&str>) -> Vec<Dead> {
    let files = crate::files::list(root);
    config
        .rules
        .iter()
        .filter(|r| r.pack.is_none() && only.is_none_or(|o| r.name == o))
        .flat_map(|rule| {
            unmatched(rule, root, &files)
                .into_iter()
                .map(|pattern| Dead {
                    rule: rule.name.clone(),
                    pattern,
                })
        })
        .collect()
}

fn unmatched(rule: &Rule, root: &Path, files: &[String]) -> Vec<String> {
    let filter = rule.files.iter().flat_map(|f| f.unmatched(files));
    let searched = finders::searched(&rule.words())
        .into_iter()
        .filter(|pattern| match pattern {
            Pattern::Glob(glob) => !finders::glob_matches(glob, files),
            Pattern::Pathspec(spec) => !crate::files::any(root, spec),
        })
        .map(|pattern| match pattern {
            Pattern::Glob(text) | Pattern::Pathspec(text) => text,
        });
    filter.chain(searched).collect()
}
