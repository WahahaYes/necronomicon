# Changelog

## Unreleased

## 0.6.4 - 2026-12-24

- **`necro --fix` no longer reads every untracked file into memory.** It held the whole content of each modified or untracked file to count what a fix changed, so a large build folder git doesn't ignore could take all of a machine's memory. It now reads only the files with hits, and when no hit has a fix it stops after the first check.
- **`git grep` runs on 4 threads**, not one per core, wherever necro searches with it: each thread loads a whole file, so large untracked files took memory for every core. git's `grep.threads` setting overrides it.

## 0.6.3 - 2026-12-23

- **Shared `params:` at the top of `necro.yaml`.** A value several rules use, such as the folders that aren't shipped code, gets one home: any rule in `necro.yaml` or an include names it as `{name}`, and `override:` passes it to a pack rule (`tests: '{tests}'` on both `necro:behaviors` rules that ask). `--explain` marks it `(shared)`. `files:` and `exclude:` take parameters now, a rule's own included.
- **A crashed rule is an error, not a pass.** A rule command that exits 1 with no hits and something on stderr, as an uncaught Python exception does, is now a check error (exit 2) showing that stderr. Before, it read as a clean result.
- **`full`** names a file's only hit past 4 repeats by its location (`also at src/c.ts:1:1`) instead of `1 more in src/c.ts`, which read as one beyond a hit already shown.
- **`terse` prints labels on line hits** (`src/t.py:1:14: python/types a type error ty reports (Object of type … (invalid-assignment))`), as it did for whole-file hits, so rules that pass on another tool's message say what's wrong. A label that only repeats the message or the matched text is left out.
- **The baseline no longer stores line numbers**, which `--write-baseline` rewrote whenever code moved. Clearing hits now shows as deleted entries and nothing else, so a burndown's diff is its record. An older baseline still loads; the next `--write-baseline` drops its `line` keys. An older necro can't read the new file, so raise the pin everywhere before refreshing it.
- **A warning when a rule's patterns match nothing.** A full run names each `files:` pattern, and each glob or pathspec of a `necro grep`, that no file matches: a folder that moved used to leave its rule passing while it checked nothing. It covers the repo's own rules, goes to stderr and doesn't change the exit code.
- **A commit's clippy run checks only the workspaces it touches.** A narrowed run (`necro <file>…`, as the hook runs it) builds the workspaces the given files belong to instead of every one in the repo, so a change to one crate no longer cold-builds the others, and a CI job given one workspace's files needs only its system libraries. A full run is unchanged.
- **`agent-files/rule-reference` checks a repo's own rule names** in the pointers the docs recommend, ``necro checks it (`core-isolated`)`` and ``(necro: `core-isolated`)``. Before, only pack rules and names after `necro --explain` or `--rule` were checked.
- **Clearer words**: `gdscript/compile` says a GDExtension's library must be built first and that a preloaded resource leading back to its own script can pass or fail by load order, `gdscript/warnings` where `@warning_ignore` goes, `rust/no-unwrap` that it can't see into the crate's own macros, and the guide covers working through a baseline and splitting checks across CI jobs.
- **Every finder answers `--help`** (`necro grep --help`) with its usage line and exits 0.

## 0.6.2 - 2026-12-20

- **`behaviors/unlisted-test`** reports on the catalog, labelled with the test's path (`docs/BEHAVIORS.md: tests/test_x.py`), so a repo that leaves its test or fixture folder out of the run with a top-level `exclude` still sees unlisted tests.
- **Whole-file hits with a label** are told apart by it: `terse` prints ` (label)` after the message, `full` shows each one instead of counting them past 4 repeats, and the baseline fingerprints them by label. A baseline entry for a labelled whole-file hit written by an older necro no longer matches: refresh with `necro --write-baseline`.

## 0.6.1 - 2026-12-20

- **`necro:behaviors`**, an opt-in pack that checks a behavior catalog against the tests that prove it, in any language: `proof-missing` (an entry of `docs/BEHAVIORS.md` with no `**Proved by:**` path, or one naming a file that isn't there), `unlisted-test` (a test file no entry lists) and `test-outside-tests` (a test defined outside the test files; a repo names the sources that keep their own tests in the rule's `exclude`). The catalog, the globs for test files and the pattern for a test's definition are parameters. `necro behaviors` is the finder behind it.
- **`necro init`** writes a starter `necro.yaml` with one rule for the repo's main language (Python, Rust, GDScript, Go or JS/TS, detected from tracked file extensions), a commented pack suggestion where one exists, and a pointer to the docs. It refuses when `necro.yaml` already exists. Running `necro` with no config now suggests it.

## 0.6.0 - 2026-11-19

- **`necro ruff`** turns ruff's diagnostics into hits over `.py` and `.pyi` files, reading the repo's own ruff configuration: `check <code>…` for the codes necro's packs use, `check --others` for everything else ruff reports, and `format` (fixable) for files `ruff format` would change. **`necro ty`** does the same for ty's type checking, with the repo's ty configuration and environment. Both come with the wheel's new extra, `necronomicon[python]`.
- **`necro:python`**, a pack for Python run through `necro ruff` with the repo's ruff configuration: `ruff` (every diagnostic ruff's defaults or the repo's selection give; `skip` drops codes), `ruff-format` (fixable), and what ruff's defaults leave off: `raise-from`, `is-compare` (`== None`, `type(x) ==`), `star-import`, `blanket-ignore` (a `noqa` or `type: ignore` naming no code), `logging-fstring` `annotations` (function arguments and public returns, tests excluded), and `types` (ty's type errors, such as a `re.match` result used without a None check). It replaces ruff's own pre-commit hooks.
- **`necro:python-style`**, the opt-in companion: `doc-missing` (a docstring on every module and public class, method and function outside tests), `pathlib` (`os.path` and `open` calls pathlib covers) and `complexity` (ruff's McCabe limit).
- **`necro:gdscript` runs Godot's analyzer.** `gdscript/compile` reports scripts Godot can't load (type errors, unknown identifiers, a failing dependency) and `gdscript/warnings` the GDScript warnings `project.godot` turns on, which gdtoolkit never saw. Both load the scripts in one headless Godot through the new `necro godot` finder, using the repo's own Godot (`$GODOT`, else `godot` on `PATH`); a commit-hook run loads only the changed scripts, and a project without its class cache is imported first. The Godot must be 4.5 or later and match the major.minor `project.godot` names, since the analyzer's findings change between releases. **A repo using `necro:gdscript` now needs that Godot wherever necro runs**, or `disable: [gdscript/compile, gdscript/warnings]`; existing warnings go in the baseline.
- **Allows in new files count before they're staged.** Since 0.5.3 a full run has checked untracked files git doesn't ignore, but read allows only from tracked ones, so a new file's own allow suppressed nothing until `git add`. Allows are now read from the same files.

## 0.5.4 - 2026-11-15

- **`rust-style/module-doc` reads past a license header.** Plain `//` comments before the `//!` doc, where `necro header` writes its lines, no longer count as the file's first line, so the header no longer fails `module-doc` or the `pub mod` exemption of `doc-missing`.

## 0.5.3 - 2026-11-15

- **`necro header`** keeps a fixed header, such as an SPDX license id and the project's link, at the top of source files, behind each extension's comment marker; `--fix` writes it. The lines come from `--template <file>` or the command's words, and `--similar <percent>` replaces an earlier version of the header.
- **Three Godot rules.** `gdscript/class-by-name` flags a script with a `class_name` used by its `res://` path (use the name); `godot-arch/data-comment` flags `;` comments in scenes, resources and config files; `godot-arch/no-res-writes` flags `ResourceSaver` in game code outside `addons/` and `@tool` scripts. Each runs through a new `necro gdscan` check.
- **Allows count only inside comments.** An allow must follow a comment marker of the file's type, so docs, notes and data that quote the syntax no longer raise `necro/allow-reason` or `necro/unused-allow`. An allow outside a comment in a known file type no longer suppresses its hit; an unknown extension takes one anywhere on the line, as before.
- **New files are checked before they're staged.** File finders read untracked files git doesn't ignore, so a clean `necro` run covers the change you're about to commit. Commit-hook runs are unchanged.
- **`gdscript/legacy-3x-api` and `gdscript/literal-load` are quieter.** String `connect` is called deprecated style rather than removed, and `literal-load` skips formatted and concatenated paths.
- **Smaller fixes.** `gdscan doc-length` treats plain `#` comments (a license header) as preamble; an unknown pack names the running necro's version; `agent-files/skill-misplaced`'s fix covers skills added with `npx skills add --copy`.

## 0.5.2 - 2026-11-10

- **`necro:godot-arch`**, an opt-in pack for Godot architecture: `parent-call` (no child reaching up through `get_parent()` or `owner`; signal up instead, `has_method`-guarded access keeps an allow), `resource-behavior` (no engine callbacks or scene-tree calls in a file extending `Resource`, through a new `necro gdscan resource-behavior` check) and `no-bare-assert-in-tests` (no bare `assert()` under test dirs — `test-glob`, `{test,tests}/**/*.gd` by default — since the headless runner hangs on one; use counted `assert_eq` plus `quit(1)`). It needs only git.
- **`necro:gdscript` learns `tilemap-legacy`.** `extends TileMap` and `TileMap.new()` are deprecated since Godot 4.3 for `TileMapLayer` (with its 3-arg `set_cell`); the house floor is 4.2, so a repo still on 4.2 turns it off with `disable: [gdscript/tilemap-legacy]` until it moves past 4.3. It needs only git.
- **`necro:gdscript` learns four correctness guards.** `legacy-3x-api` (Godot 3 calls Godot 4 removed: string `connect`, `yield`, `instance()`, `emit_signal`), `physics-context` (physics-step calls inside `func _process`, through a new `necro gdscan physics-context` check), `literal-load` (a `load()` of a constant `res://` path belongs in a `preload` const) and `signal-name-prefix` (a signal named like a handler instead of the past-tense event). They need only git.
- **Options parse the same way in the CLI and every finder.** A value option takes `--name=value` as well as `--name value` (`agent-files` and `rustfmt` rejected `--only-at=…`, `clippy` rejected `--match=…`), options may come anywhere before `--` (`grep` took `--write` only before its regex), and an option a command doesn't know is always `unknown option`.
- **`agent-files/skill-frontmatter`** reads a `SKILL.md`'s frontmatter as YAML and reports frontmatter that doesn't parse or isn't one mapping, rather than half-reading it line by line.
- **`gdscan`** no longer loses its place after a bracket inside a triple-quoted string, so `spacing` and `inline-lambda` keep finding later hits.
- **`gdscript-style/deep-node-path`** flags a `$` path deeper than `max-depth` (2) nodes and a `get_node()` path reaching through `..` (use `%Name` or an `@export` instead), and **`gdscript-style/signal-forward`** flags a signal connected straight to another `.emit()` (connect the parent directly; an event-bus fan-out takes an allow).
- **`necro grep --skip-comments`** keeps a comment marker inside a `"""` string, even one spanning lines, so a `#` in GDScript text isn't read as a comment.
- **`necro rust-docs`** uses a single stateful scanner that tracks block comments, strings, raw strings and character literals across lines, so brackets inside them no longer skew the `cfg(test)` module depth.
- **Skill-only plugins for discoverability.** The `necro`, `necro-rules` and `necro-adopt` skills ship as a Claude Code plugin (marketplace `WahahaYes/necronomicon`) and a Codex plugin (`.agents/plugins`), copied from `.agents/skills`; OpenCode reads those skills already. No binary or hooks ride along: install necro itself as before.
- **`agent-files/skill-link`** names OpenCode among the harnesses that read `.agents/skills`, matching the documented read paths.

## 0.5.1 - 2026-11-06

- **`rust/clippy`** in `necro:rust`: every other warning rustc and clippy give, tests included, labelled with its lint, from the clippy build the other rules already share. Its `skip` parameter drops lints by name; lints the crate's `[lints]` tables turn on show up too. Repos can drop a `cargo clippy -- -D warnings` hook and its second build. `necro clippy --others [--except=…]` is its finder mode, and necro's clippy run now caps lint levels at warn, so a denied lint is a hit rather than a check error.
- **`rust/rustfmt`**, a fixable rule in `necro:rust`: a file `cargo fmt --check` would change is a hit, and `necro --fix` runs rustfmt on it (allowed and baselined files stay as they are). Its finder is `necro rustfmt`. Repos can drop their own `cargo fmt` hook; one that doesn't use rustfmt adds `disable: [rust/rustfmt]`.
- **`gdscript-style/spacing` is fixable.** `necro --fix` joins a top-level comment that blank lines keep from its function (gdformat would detach a `##` doc there), then makes two blank lines above the block; `necro gdscan spacing --write` does it directly. Repos can drop their own spacing fixer.
- **`gdscript/inline-lambda` flags any lambda inside brackets**, including one in a one-line call (`x.filter(func(p): ...)`), since gdformat may wrap that call across lines and corrupt it; `necro gdtoolkit format --write` skips those files too. Name such a lambda first: `var keep: Callable = func(p): ...`.

## 0.5.0 - 2026-11-06

- Finders print hits sorted by line and column as numbers; `necro gdtoolkit` sorted them as text, so line 325 came before line 74.
- `necro gdtoolkit lint` reports `max-returns` at its function's `func` line instead of the last `return`, so baseline entries fingerprint the function.
- A repeated hit's label follows a colon (`also at src/a.gd:2:1: (.shuffle()`) instead of parentheses, which read as unbalanced around a match ending in a bracket.
- Allows aren't read from the files rules come from (`necro.yaml`, its includes and `{file: …}` texts), so a rule's words can quote the allow syntax without tripping `necro/allow-reason` or `necro/unused-allow`.
- **`necro:gdscript`**, a pack for Godot: `gdformat` (fixable with `--fix`, parameter `line-length`), `gdlint`, `parse`, `inline-lambda` (a lambda inside a multi-line bracket, which gdformat corrupts and `--fix` skips) and `uid` (each script and its `.gd.uid` tracked together, once a repo tracks any). It runs gdtoolkit from `PATH`: install `necronomicon[gdscript]`, which pins gdtoolkit 4.5.0 beside necro.
- **`necro:gdscript-style`**, opt-in GDScript style: `walrus`, `border` (`min-dashes`), `spacing`, `export-doc` and `doc-length` (`header` 10, `item` 6). It needs no gdtoolkit.
- **`necro gdscan`** and **`necro gdtoolkit`**, the finders behind them; like `necro grep`, they search only the given files in a narrowed run.
- **`necro:agent-files`**, a pack for the files coding agents read: `claude-md` (a `CLAUDE.md` of only `@AGENTS.md` beside each `AGENTS.md`, fixable), `claude-md-alone`, `skill-link` (each skill in `.agents/skills` linked from `.claude/skills`, fixable), `skill-misplaced`, `skill-frontmatter`, `other-instructions`, `rule-reference` (a rule named in agent instructions that the repo doesn't have) and `stale-skill`. Its finder is `necro agent-files`.
- **Skills for coding agents.** `necro skills install` writes the `necro` skill (working with hits, allows and the baseline, reporting necro bugs) and `necro-rules` (writing rules, keeping `AGENTS.md` in step) into `.agents/skills`, stamped with this version and linked from `.claude/skills`; `agent-files/stale-skill` fixes with it, so `necro --fix` refreshes them after an upgrade. `necro-adopt`, for setting necro up, installs with `npx skills add WahahaYes/necronomicon --skill necro-adopt`.
- Issue forms for bugs and pack suggestions, which the skills point to.
- **A top-level `exclude:`** leaves files out of the whole run: no rule's hits there, no allows read there, and a narrowed run drops them. For vendored code, fixtures, and files that quote allows as data.
- A rule's hit may name a symlink, as a whole-file hit.
- `necro --fix` counts every file a fix changed or created, not only the files with hits.

- **Fixes.** `necro --fix` fixes the hits a run reports, then checks again and says what it changed and which hits it couldn't fix; it exits 1 when it changed a file, so a hook fails until the fixed files are re-staged. Allowed and baselined hits are left alone. The published hook and the README's now run `necro --fix`.
- **`necro grep --replace <text>`** makes a rule fixable: its labels say what each match becomes (`$1` for groups), and `--write` (which `--fix` adds) replaces them in place. Any other command names its fix in the new `autofix:` key, with `{files}` for the files to fix.
- A full run says how many of its hits `--fix` could clear, and `--write-baseline` how many of the entries it wrote are fixable.

- **`exclude:` now applies to every run.** A rule's hits in excluded files are dropped, in full runs too, and an allow there suppresses nothing; before, `exclude:` only decided whether a narrowed run ran the rule.
- **`override:` changes a pack rule's paths.** `override: {rust/no-unwrap: {exclude: '^build\.rs$'}}` replaces the rule's `files:` or `exclude:` with the repo's; `--explain` marks them `(override)`.
- **Parameters.** A rule's `params:` names values its command and words use as `{name}`, and `override:` sets them for a pack rule. `rust/weasel-type-names` takes `role-words`, the role words it looks for.
- **`necro:rust-style`**, an opt-in pack beside `necro:rust`: `doc-missing` (a `///` on every public item), `module-doc` (a `//!` opening every file), `doc-length` (doc blocks within `header`, 10, and `item`, 6, lines), `comment-border` (`min-dashes`, 6) and `weasel-type-names`. It needs no cargo.
- **`rust/weasel-type-names` is now `rust-style/weasel-type-names`.** Include `necro:rust-style` to keep it, and rename it in allows, `disable:` and the baseline.
- **`necro rust-docs`** finds doc-comment problems in tracked `.rs` files (`missing`, `module`, `length`) and, like `necro grep`, searches only the given files in a narrowed run.
- **`necro cargo-manifest --edition <year>`** sets the edition members must be on; `rust/cargo-manifest` takes it as the `edition` parameter (default 2024).
- **`necro --list`** prints every rule, where it comes from, and whether `necro.yaml` disables or overrides it.

## 0.4.0 - 2026-11-05

- Narrowed runs: `necro [<file>…]` checks what concerns the given files, the way a pre-commit hook does. A rule with the new `files:` or `exclude:` keys runs only when a given file passes them, and then runs in full; `necro grep` searches only the given files. Stale baseline entries and allow checks are judged only in those files. The published hook now passes file names; `necro` with no files, and `--write-baseline`, still cover everything.
- `files:` and `exclude:` take prek's form: a regex string, or `{glob: <glob or list>}`. The `necro:rust` rules carry them, so a change without Rust files skips them.
- `necro grep` accepts lookaround and backreferences (it uses `fancy_regex`), so a match can exclude what comes before it without starting early: `(?<![.\w])randf\(`. Such patterns read every file rather than only those `git grep` picks, and a line that exhausts the backtracking limit is an error naming it.
- `necro grep --glob <glob>` picks files by glob, repeatable, with `!` to exclude, read as prek reads globs: against the whole path, with `*` crossing folders. Globs combine with pathspecs.
- `necro grep --files-from <file>` keeps only the listed files; narrowed runs pass it.
- `--explain` shows a rule's `files:` and `exclude:`.
- `necro grep` is several times faster on large repos with the same hits: `git grep -F` picks the files holding text every match must contain, and necro matches them on every core. On rust-lang/rust (64k files) a whole-tree search went from about 2 s to 0.4 s.

## 0.3.0 - 2026-11-01

- README lists `uv tool`, `pip` and `cargo` installs, and its pre-commit snippet no longer pins a version range.
- Packs: `include: [necro:rust]` adds rules built into necro, named `<pack>/<rule>` in output, allows, the baseline, `--rule` and `--explain`, which also names the pack; `disable: [<pack>/<rule>]` turns one off. A pack is versioned with necro, so an upgrade can bring new rules or new hits. The first is `necro:rust`: no-unwrap, no-expect, lint-override-reason, no-stubs, unsafe-safety-comment, swallowed-error, weasel-type-names, lossy-cast and cargo-manifest, mostly clippy lints with necro's wording. necronomicon's own Rust rules now come from it.
- Two Cargo finders, for every Cargo workspace under the root: `necro clippy <lint>…` prints clippy lints as hits, checking each crate's default features, and `necro cargo-manifest` reports crates below edition 2024 or publishable without a `rust-version`.
- `necro clippy` builds in its own `target/necro`, so it never invalidates the repo's own clippy cache, and builds one cold workspace at a time per machine, so a first run takes one build's memory. `necro --clean-cache` removes those folders.
- A failed read of a rule command's output is a check error naming the program; it used to pass as empty output, so the rule looked clean.
- The crate declares `rust-version = "1.98"`, the pinned toolchain.
- Allows are found in commits made from a git worktree: necro's own `git` calls ignore `GIT_DIR` and `GIT_WORK_TREE`, as rule commands already did, so a hook no longer misses every allow when the root is below the repo's top.
- Commands no longer time out after 120 s (a cold `cargo` build could hit it): necro waits for every command and, past 60 s, names the rules still running on stderr. Commands now share necro's process group, so Ctrl-C stops them too; the `libc` dependency is gone.

## 0.2.0 - 2026-10-31

- Baseline ratchet for rolling out rules over existing violations: committed `necro.baseline.yaml` snapshots match post-allow hits by rule, path and fingerprint, so old hits stay silent while new ones fail; stale entries warn on stderr without failing.
- `necro [--rule <name>] --write-baseline` regenerates the snapshot (full regen replaces, `--rule` merges that rule's entries only); built-in `necro/*` diagnostics are never snapshotted or matched, and a corrupt snapshot is exit 2 on check runs.
- `docstring-missing` and `docstring-too-long` house rules over `src/necro/docstrings.py` (fifty-word budget), with the tree swept and documented so a hit is a regression; the script documents itself.
- README gains the baseline ratchet bullet pointing at the spec's Baseline section.

## 0.1.0 - 2026-10-30

- Rules are commands that print `path[:line[:col[-endcol]]][:label]`, with `message`, `why`, `fix` and optional `details` and `examples`; `include:` splits them across files.
- `necro grep`, the first bundled finder: Rust regex, code-point columns, `--skip-comments`.
- Allows (`necro-allow <rule>: <reason>`).
- `full` and `terse` output, `--explain`, `--rule`; the `necro` binary packaged as a wheel.
- Wheels on PyPI for Linux (x86_64, aarch64), macOS (arm64, x86_64) and Windows (x64), and the crate on crates.io.
