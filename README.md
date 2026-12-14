<p align="center"><img src="https://raw.githubusercontent.com/WahahaYes/necronomicon/main/docs/banner.webp" width="80%" alt="necronomicon: lint errors that explain themselves to coding agents. The name is carved into a stretched hide laced to rusted chains, beside a hook with a violet tentacle coiled about it."></p>

# necronomicon

[![PyPI](https://img.shields.io/pypi/v/necronomicon.svg)](https://pypi.org/project/necronomicon/) [![crates.io](https://img.shields.io/crates/v/necronomicon.svg)](https://crates.io/crates/necronomicon) [![Coverage](https://codecov.io/gh/WahahaYes/necronomicon/graph/badge.svg)](https://codecov.io/gh/WahahaYes/necronomicon) [![License: Apache-2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](https://github.com/WahahaYes/necronomicon/blob/main/LICENSE)

A simple way to organize a repo's pre-commit hooks for progressive disclosure, steering coding agents toward the repo's conventions and intended architecture. Each rule pairs a command that finds violations with what to say about them: what's wrong, why the rule exists, and what to do instead. An agent sees a rule only when its commit breaks it, at the line it broke, with the long form one `necro --explain` away.

One rule over three moments of an agent's session. Each scroll holds what entered the agent's context:

<p align="center"><img src="https://raw.githubusercontent.com/WahahaYes/necronomicon/main/docs/context-moments.webp" width="100%" alt="Three scrolls of an agent's context. The rule holds: git commit passes and adds nothing. A commit breaks it: git commit fails and a short message, with file and line, what, why and fix, adds 11 lines. The agent asks for more: necro --explain adds the long form, background and examples, 22 lines more."></p>

The agent never read the rule. It met the rule at the line that broke it, and read the long form because it chose to.

## Why not AGENTS.md

An instruction file is read every session, whether or not today's work touches it, and followed when the agent remembers to. A rule costs nothing until it's broken, and then it blocks the commit. Use both: AGENTS.md for orientation and a one-line pointer to the rules that shape the code, rules for every "never do X" a command can check. [docs/agents-and-rules.md](https://github.com/WahahaYes/necronomicon/blob/main/docs/agents-and-rules.md) covers keeping the two in step.

<p align="center"><img src="https://raw.githubusercontent.com/WahahaYes/necronomicon/main/docs/context-versus.webp" width="100%" alt="Two scrolls of an agent's context at the end of the same session, the same height. With AGENTS.md, every rule fills a long sheet folded into two columns, ahead of the task and a passing commit. With necro, only the rule a commit broke: the task, a failed commit and its short message, necro --explain and its long form, then a passing commit."></p>

## Agent mind control

When an agent trips a rule, necro tells it just enough, and the rest is one command away. From [examples/layers](https://github.com/WahahaYes/necronomicon/tree/main/examples/layers):

```yaml
core-isolated:
  command: necro grep '^\s*(from|import)\s+app\b' -- 'src/core/*.py'
  message: core imports the app layer
  why: Core runs in tests without a database; importing app/ drags one in.
  fix: Take a port from core/ports.py as an argument; app/ passes the real one in.
  details: …   # the long form, and bad and good examples, for necro --explain
```

<details>
<summary><b>An agent that never read the rule commits <code>from app.db import session</code> in core.</b> The commit fails, and 11 lines land in its context.</summary>

```text
error[core-isolated]: core imports the app layer
 --> src/core/pricing.py:2:1
  |
2 | from app.db import session
  | ^^^^^^^^
  |
  = why: Core runs in tests without a database; importing app/ drags one in.
  = fix: Take a port from core/ports.py as an argument; app/ passes the real one in.
  = more: necro --explain core-isolated

necro: 1 error (core-isolated ×1)
```

<details>
<summary><b>It wants the bigger picture</b>, so it runs the command it was handed and pulls 22 more.</summary>

```text
$ necro --explain core-isolated
core-isolated: core imports the app layer

Why: Core runs in tests without a database; importing app/ drags one in.

Fix: Take a port from core/ports.py as an argument; app/ passes the real one in.

Core is the inner layer: app/ may import core, never the reverse.
Exceptions: none. Shared types move into core.

Bad:
    from app.db import session

    def price(order):
        return session.rates(order.region) * order.total

Good:
    from core.ports import Rates

    def price(order, rates: Rates):
        return rates.for_region(order.region) * order.total

Command: necro grep '^\s*(from|import)\s+app\b' -- 'src/core/*.py'
```

</details>
</details>

**Re-steered,** it takes `rates: Rates` as an argument, and the commit passes.

## What necro is, and isn't

- **An organizer, not a parser.** A rule's `command` is anything that prints one `path[:line[:col]]` per violation: `necro grep` for a pattern, a short script for more, or a tool you already run. necro owns the wording, allows and output, so rules work in any language.
- **A replacement for the lint script you'd write anyway.** Repos that work with agents tend to grow a `lint_style.py` that greps for house rules and prints one-line errors. necro keeps those rules as config and adds the why, the fix and `--explain`.
- **Exceptions with reasons.** `necro-allow <rule>: <reason>` in a comment on the line or the one above. An allow without a reason, or one that suppresses nothing, fails the run.
- **Packs for common languages.** `include: [necro:rust]` adds Rust rules that default clippy leaves off, like no `unwrap` or `expect` outside tests, and `necro:rust-style` adds doc and naming conventions; `necro:gdscript` and `necro:gdscript-style` do the same for Godot, with gdtoolkit from the `necronomicon[gdscript]` extra and the project's own Godot for type errors and warnings; `necro:python` runs ruff and ty with the repo's own configuration, plus the checks ruff's defaults leave off (`raise … from`, `is None`, star imports, blanket `noqa`, f-strings in logging, annotations), with both from `necronomicon[python]`, and `necro:python-style` adds docstrings, pathlib and a complexity limit; `necro:agent-files` keeps AGENTS.md, CLAUDE.md and skills where every coding agent finds them; `necro:behaviors` checks a behavior catalog against its tests, so every promise names the test that proves it and every test file is one a behavior lists. Packs are versioned with necro; `disable:` turns one off, `override:` changes the paths it judges or its parameters, and `necro --list` shows what's on.
- **Fixes, when a rule knows one.** `necro grep --replace` fixes a pattern in place, and `autofix:` names any other fixing command (a formatter, a script). `necro --fix` applies them, then says what it changed and which hits it couldn't fix.
- **A ratchet for rollout.** Grandfather existing hits in a committed snapshot so new ones fail alone; refresh it deliberately as debt gets fixed. See [Baseline](https://github.com/WahahaYes/necronomicon/blob/main/spec/v0.md#baseline).

## Install

```sh
uv tool install necronomicon   # PyPI wheel around the necro binary, no Rust needed
pip install necronomicon       # the same wheel, into the current environment
cargo install necronomicon     # from crates.io, built from source
```

As a hook for [prek](https://github.com/j178/prek) or pre-commit, which installs the wheel into the hook's own environment:

```yaml
- repo: local
  hooks:
    - id: necro
      name: necro
      entry: necro --fix
      language: python
      additional_dependencies: ['necronomicon']
      # The published hook declares pre-commit 3.0.0 as its floor.
      always_run: true
      require_serial: true
```

For `necro:gdscript`, install `necronomicon[gdscript]` instead, which pins gdtoolkit beside necro; its `compile` and `warnings` rules also need the Godot version `project.godot` names, as `godot` on `PATH` or `$GODOT`. For `necro:python`, `necronomicon[python]`, which pins ruff and ty.

The runner passes the changed files, so a commit runs only the rules that concern them, and `--fix` applies the fixes rules carry, failing the commit until you re-stage, as a formatter does; in CI, `prek run --from-ref origin/main --to-ref HEAD` (or `pre-commit run`, the same) does it for a branch — that from-ref/to-ref form is the standard adopter pattern, and this repo dogfoods it through `make check` (every hook on every file) plus a full `make necro`. `necro` with no files checks everything.

The hook floats to the latest `necronomicon` on each fresh hook environment, which is how rule fixes reach you without a bump on your side — but any 0.x may break the format, so a breaking release would break your hook too. To pin instead, name the minor you last upgraded to: `additional_dependencies: ['necronomicon==0.<minor>.*']`.

As skill-only plugins (discovery and easy install; the binary above still runs the checks, no hooks or binaries ride along):

- Claude Code: `/plugin marketplace add WahahaYes/necronomicon`, then `/plugin install necronomicon@necronomicon`.
- Codex: `codex plugin marketplace add WahahaYes/necronomicon`, then install the `necronomicon` plugin (listing: `.agents/plugins/marketplace.json`).
- OpenCode: no plugin file needed, `.agents/skills` is already a read path: `npx skills add WahahaYes/necronomicon --skill necro-adopt -a opencode`.

## Quickstart

```sh
necro init       # writes a starter necro.yaml for your repo's language
necro            # checks your code — see it catch something
```

Edit `necro.yaml` to change the starter rule or write your own ([docs/writing-rules.md](https://github.com/WahahaYes/necronomicon/blob/main/docs/writing-rules.md)), then set up the pre-commit hook above to block commits.

## Skills for agents

`npx skills add WahahaYes/necronomicon --skill necro-adopt` gives a coding agent a skill for setting necro up in a repo. Its last step, `necro skills install`, adds two skills versioned with your necro: `necro`, for working with its hits, and `necro-rules`, for writing rules and keeping `AGENTS.md` in step. They go in `.agents/skills`, linked from `.claude/skills`; after an upgrade, `necro --fix` rewrites them. Pass `-a <harness>` (e.g. `-a opencode`) to write to one harness's skill dir explicitly; without it the tool detects the harness.

## More

- [docs/writing-rules.md](https://github.com/WahahaYes/necronomicon/blob/main/docs/writing-rules.md): writing rules and allows, and the pre-commit hook.
- [examples/](https://github.com/WahahaYes/necronomicon/tree/main/examples): small repos, each checked by CI.
- [spec/v0.md](https://github.com/WahahaYes/necronomicon/blob/main/spec/v0.md): the contract; [tests/conformance/](https://github.com/WahahaYes/necronomicon/tree/main/tests/conformance) makes it executable.

Pre-release (version 0): any 0.x may break the format. Licensed under [Apache-2.0](https://github.com/WahahaYes/necronomicon/blob/main/LICENSE).
