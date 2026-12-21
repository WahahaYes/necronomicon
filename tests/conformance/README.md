# Conformance suite

Executable cases for [spec/v0.md](../../spec/v0.md), run against any engine command:

```
uv run --script tests/conformance/run.py [-k TEXT] [-v] [--engine-version V] -- <engine argv>
```

`cargo test` runs it against the built `necro`. `uv run --script` also installs gdtoolkit, ruff and ty (the pins in `run.py`'s header, the same as the `gdscript` and `python` extras) and puts them on `PATH`, for the gdscript and Python cases. Each case copies `base/` into a fresh temp dir, lays its own files over it, makes it a git repo with everything added, and runs the engine there with `NO_COLOR=1`, `CI` and `GODOT` unset and the engine on `PATH` as `necro`.

## Case format

One file per case, `cases/<area>/<name>.case`, read top to bottom:

```
# what the case shows
args: --format terse        # shell-split
exit: 1                     # default 0
env: KEY=value …            # optional
git: false                  # optional: leave it outside git
untracked: <path> …         # optional: lay these files over but leave them untracked
exec: <path> …              # optional: make these files executable, such as a fake tool for `env: PATH=<root>/bin:…`
-- src/a.ts --              # a file laid over base/; an empty body deletes it
…
-- .claude/skills/a -> ../../.agents/skills/a --  # a symlink to the target
-- @stdout --               # expected stdout; absent means empty
-- @stderr --               # expected stderr; absent means empty
-- @config-error --         # instead of the two above: one `file:line:col: key.path` per line
-- @file <path> --          # optional, repeatable: the path after the run
```

An `@file` body is the file's text, `-> <target>` for a symlink, or empty for no file at all; a line of `…` matches any number of lines.

[docs/BEHAVIORS.md](../../docs/BEHAVIORS.md) names the cases that prove each behavior; nothing in a case refers to it. `make necro` checks the link with the `necro:behaviors` pack: a listed case that isn't there, and a case no entry lists.

Comparison drops `\r`, trailing whitespace and trailing blank lines, and writes the temp root as `<root>` and the engine's version (`--engine-version`) as `<version>`; nothing else is normalised. `@config-error` expects exit 2, empty stdout, and stderr lines `necro: config error: <file:line:col: key.path>: <any message>`, in order.

## Base

`necro.yaml` has one rule, `banned-word`: `necro grep` for the word `donkey` under `src/`. `necro/t.py` is a canned command for parsing cases: run as `uv run --script necro/t.py`, it prints `canned.txt` and `canned-stderr.txt` from its working folder and exits with `T_EXIT`.
