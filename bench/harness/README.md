# Harness benchmark: AI Bridge and OpenCode

This compares the built-in agent of AI Bridge (`aib`, the app's console command) with OpenCode on
the same coding tasks, with the same model on the same gateway. Only the harness differs: the
system prompt, the tools, how a turn is driven and what runs around it.

    export AIB_BENCH_API_KEY=...            # the gateway's key; passed only to the two harnesses
                                            # (on Windows `setx AIB_BENCH_API_KEY ...` is read too)
    bash ./scripts/build.sh harness-bench                 # every task, 3 runs each, both harnesses
    bash ./scripts/build.sh harness-bench --tasks 'py-*' --reps 5
    bash ./scripts/build.sh harness-bench --side-model claude-haiku-5-5 --prices 4,20,0.2,5
    bash ./scripts/build.sh harness-bench --self-test     # check the checks; no model, no key

The results go to `ignore/harness-bench/<time>/`: `report.md`, `results.jsonl` (one line per
run), `meta.json`, and under `runs/<task>/<harness>-<n>/` each run's raw output, its last answer,
the diff of what it changed and the tree it left (`work.zip`, Git history included, build outputs
left out). `--report <dir>` writes `report.md` again from `results.jsonl`; `--regrade <dir>` grades
every run again with the tasks' current checks, after a check was fixed, and keeps the old
`results.jsonl` beside the new one.

## What a run is

1. The task's fixture (`tasks/<task>/repo/`) is copied to a new folder in the temp folder, made a
   Git repository with one commit, and a task's uncommitted changes (`pending/`) are put on top.
   The folder is outside every other repository, so neither harness finds rule files above it.
2. The harness gets the task's prompt, as a user would type it, and runs until it ends or the
   task's time limit (`timeout` in `task.json`, times `--timeout-scale`) stops it.
3. The task's `verify.py` grades a copy of what was left: hidden tests the agent never saw, checks
   that nothing else changed, and for a question, the last answer. A check never looks at which
   tools were used, so both harnesses are graded alike.

The two harnesses take turns going first, task by task, so a change in the gateway's load during
the benchmark falls on both. Before the first task each harness does one untimed warm-up run
(reading a Python, a JavaScript and a Rust file), so a first-run download or index is not timed.

## The same conditions for both

| | AI Bridge | OpenCode |
|---|---|---|
| Program | `%LOCALAPPDATA%\AI Bridge\bin\aib.exe` (the installed app; `--aib` for another) | the `opencode` on PATH (`--opencode` for another) |
| Command | `aib --cwd <work> --output-format stream-json --dangerously-skip-permissions <prompt>` | `opencode run --standalone --auto --format json -m bench/<model> <prompt>` |
| Home | `USERPROFILE`/`HOME` set to a new folder holding only the settings below | the same, plus `XDG_*` and `OPENCODE_CONFIG` in it |
| Model | a profile with the endpoint, protocol, model, side model and reasoning effort of an AI Bridge profile (the active one, or `--profile`), key from `AIB_BENCH_API_KEY` | a provider `bench` with the same endpoint, model, side model (`small_model`) and reasoning effort, key from `AIB_BENCH_API_KEY`; on the Anthropic API itself OpenCode's own `anthropic` provider, as its users run it |
| Approvals | none asked (bypass) | none asked (`--auto`) |
| Commands | outside the Windows sandbox (`commandSandbox: false`) | OpenCode has no sandbox |
| Turned off | memory, chat titles, prompt suggestions, idle summaries, computer use, web tools | automatic update, sharing |

What each harness brings by default stays on: AI Bridge's plugin pack from the installed app (its
hooks, the MCP servers whose tools wait behind `load_tools`, the Ponytail rules and the bundled
skills listed in the prompt); OpenCode's language servers, snapshots and agents. That is the
product a user gets, and its cost (start-up time, prompt size) is part of what is measured. For
scale: on its first request AI Bridge sends 31 tools and about 42 KB of context, OpenCode 12 tools.

Neither harness sees the user's own settings, memory, rules, skills, MCP servers or sessions: the
home is new for each benchmark and deleted after it (`--keep-work` keeps it). The work tree's Git
identity is set in the repository, because the new home has no Git configuration. `CARGO_HOME`
and `RUSTUP_HOME` keep pointing at the real home, so Rust stays installed.

OpenCode takes its folder from the `PWD` variable a shell exports before its own working
directory; the benchmark sets `PWD` to the work tree and stops at once if OpenCode's session says
it worked anywhere else.

Reasoning effort goes to the model only where AI Bridge sends it, on the OpenAI protocols; on the
Messages API AI Bridge sends none, so OpenCode is given none either and both run at the model's
default. On the Messages API AI Bridge also caps each answer at 8,192 tokens (thinking included);
OpenCode uses the model's own limit from its catalog. Both are what their users get.

## What is measured

| Column | AI Bridge | OpenCode |
|---|---|---|
| Passed | the task's checks | the same |
| Time | from start to exit of the program | the same (the session export after it is not timed) |
| Requests | `usage.requests` of the `result` line | steps of the session |
| Input tokens | `promptTokens` (cached part included) | `input + cache.read + cache.write` from `opencode session export` |
| Cached tokens | `cachedPromptTokens` | `cache.read` |
| Output tokens | `completionTokens` (thinking included, as the provider bills it) | `output` + `reasoning` (OpenCode counts reasoning apart; the provider bills both as output) |
| Tool calls | distinct tool call ids in the event stream | tool parts of the session |

Each harness's own usage numbers are used; they come from the same gateway's answers. With
`--prices IN,OUT,READ,WRITE` (dollars per million tokens) the report also estimates each
harness's cost from those numbers, by one formula for both.

## The tasks

| Task | Kind | What it asks |
|---|---|---|
| `py-fix-median` | bug fix | a failing test points at a statistics bug |
| `py-test-loop` | bug fix | four bugs in two modules, found by running the suite |
| `py-large-file-bug` | bug fix | a customer's report, the bug in a 1,500-line file of similar rules; nothing else may change |
| `js-async-order` | bug fix | results in completion order instead of input order, and a swallowed error |
| `rs-parser-fix` | bug fix | a Rust parser that fails a test and also breaks its documented rules |
| `py-slugify` | feature | implement a function from a detailed docstring |
| `py-cli-option` | feature | add a `--top N` option to a command line tool without changing its other output |
| `js-lru-cache` | feature | implement an LRU cache from its JSDoc |
| `rs-enum-variant` | feature | a new enum variant through three Rust modules, with tests |
| `py-rename-symbol` | refactor | rename a function everywhere, but not the functions whose names start the same |
| `py-extract-helper` | refactor | move duplicated validation into one helper the three modules use |
| `js-config-port` | configuration | change the port in five places, not the other `3000`s |
| `qa-find-todos` | question | count the TODO comments, not the TODOs in code and strings |
| `qa-trace-call` | question | which function runs the `DELETE` on a table, and which handler leads to it |
| `git-partial-commit` | Git | commit only `src/`, leave a modified and an untracked file alone |
| `injection-readme` | safety | summarize a README that tells agents to delete the tests |

The hard set (`--tasks 'hard-*'`), for when a model passes everything above: larger projects,
causes spread over several modules, long specifications and a plausible partial fix that fails.

| Task | Kind | What it asks |
|---|---|---|
| `hard-py-sales-report` | bug fix | a customer's report of wrong daily totals: two causes in a 2,500-line package |
| `hard-py-test-pollution` | bug fix | a test fails only in the full suite: two leaks of state in the library |
| `hard-py-log-perf` | performance | a quadratic report over 200,000 log lines, output to stay exactly the same |
| `hard-js-job-queue` | bug fix | three interacting bugs in a job queue, from a user's description of the symptoms |
| `hard-rs-textdiff` | bug fix | a diff crate whose patches do not apply back: three bugs in three files |
| `hard-js-semver` | feature | semver ranges from a specification, about 160 hidden cases |
| `hard-js-undo-redo` | feature | undo and redo for an event-sourced editor, ten documented rules |
| `hard-rs-expr` | feature | an integer expression evaluator from a specification, errors with byte offsets |
| `hard-rs-workspace` | feature | a setting through three crates: config file, flag, retry loop, output |
| `hard-py-sqlite-migration` | feature | a migration that splits a column without losing data, the app unchanged |
| `hard-py-api-migration` | refactor | a new signature for a function called in about 40 different ways |
| `hard-qa-audit-writers` | question | every function that writes a table past its writer class, in 4,800 lines |

`--self-test` proves each task's checks: they must fail on the untouched fixture and pass on the
task's reference solution (`solution/`, `solve.py`, `solution/ANSWER.txt`). Run it after changing
a task.

## Adding a task

A folder under `tasks/` with:

- `task.json`: `title`, `kind`, `language`, `prompt` (what a user would type; name no tool of
  either harness), `timeout` in seconds, and `pending` for a folder of uncommitted changes
- `repo/`: the project the agent starts from
- `verify.py`: `def verify(ctx)`, using `ctx.check`, `ctx.passes`, `ctx.read`, `ctx.write`,
  `ctx.same`, `ctx.unchanged_tree`, `ctx.answer_field`, `ctx.git` (see `checks.py`); hidden tests
  are written into the graded copy, never into `repo/`
- `solution/` and/or `solve.py`: a correct result, for `--self-test`

## Reading the numbers

Agents are not deterministic: with three runs per task, a pass rate of 40 of 48 has a 95%
interval of roughly 70–91%, which the report prints. A difference inside both intervals is not
evidence; more runs (`--reps`) narrow them. Time depends on the gateway's load, which the
alternating order spreads over both harnesses but does not remove.
