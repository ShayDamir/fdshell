# FD Shell — agent guidance

Read [`STYLE.md`] and [`LESSONS.md`] before changing code; add new lessons there.

## Project

The project name is **`fdshell`**. All `yask_*` tools and agent dispatches use
this name. The yask MCP server (`yask_*` tools) is how every agent talks to
yask's task board; the fdshell project in yask holds all tracked work.

## Workspace
`resolver = "2"`; three `#![no_std]` crates: `safe/fdshell/` (bin, `forbid(unsafe_code)`, shell logic), `safe/builtins/` (lib, `forbid(unsafe_code)`, builtins), `unsafe/sys/` (lib, unsafe, syscalls — the only crate with raw fds). Safe crates never call libc. Syscall wrappers return `Result<_, SyscallError>` via `cvt()`. Platform: Linux x86_64 only.

## Lints
Deny: `clippy::unwrap_used`, `expect_used`, `indexing_slicing`, `undocumented_unsafe_blocks`, `map_err_ignore`, `result_unit_err`, `unused_io_amount`. Allow: `dead_code`, `clippy::todo`.

## Commands
`cargo build`; `cargo fmt`; `cargo clippy -- -D warnings`; `python3 tools/complexity.py` (line-budget report; `--check` exits 1 if any non-test Rust file is >90 tokei LoC — enforced by the nix flake check); `python3 tools/lessons_check.py` (LESSONS.md health report: `LESSONS: "<heading prefix>"` citations, `*.rs` references, and `path.rs::ident` references in `*.rs` comments; `--check` exits 1 on a dangling citation, an unresolved path or a dangling code-comment ident — enforced by the nix flake check); `nix build` (→ `result/bin/fdshell`); `nix flake check --build-all` (fmt + clippy + complexity + lessons + nextest). Version from `safe/fdshell/Cargo.toml`; `git add` nix files first. `package.nix` params: `doFmt`, `doClippy`, `doTests`, `doCoverage`, `doComplexity`, `doLessons`.

`python3 tools/mutants_gate.py --check --changed master` validates the
`// mutants:` maps of changed files against `cargo metadata`. The
changed-file mutation gate runs twice per task, through two modes
(both default to `--profile dev` with `CARGO_PROFILE_DEV_DEBUG=0`):
the Executor runs `--executor --changed master`, which first runs the
full nextest suite (because `gamma.toml` sets `no-baseline = true`)
and only then invokes `cargo-gamma` per group, promotes the run's
killers into the checked-in `gamma-hints.yaml` (`--update-hints`), and
writes one `group-XX/executor-manifest.json` per group (file sha256
fingerprints, tool versions, hints hash, plus every mutant's
id/status/class/`killedBy`); the Reviewer re-verifies that manifest
with `--reviewer --changed master` (same `--output`, default
`mutants.out.gate`) — fingerprint and version check, an independent
`cargo-gamma list mutants --json-report` population diff, an
unmutated control of the unique named killers, then a cold
`--incremental no` replay of every mutant with
`--mutant <id> … -- --exact <killers>` (a replay disagreement
retries once, then falls back to a full run). A purely replayable
reviewer run skips the full nextest suite; any group that cannot
replay falls back to a full run (suite baseline included). `--batch`
runs one gamma invocation per package with the union oracle instead
of one per (package, gamma_args) group (measured −30% executor wall
on a 6-file sweep). Plain `--run` remains a valid gate run but writes
no manifest, so a later `--reviewer` run falls back for every group. Run the gate inside `nix develop`
(`devShells.default` puts `cargo-gamma`, `cargo-nextest` and
`python3` on PATH — do not `nix build .#cargo-gamma` and prepend
`result/bin` instead). `--shards N` runs each group as N concurrent
gamma shards, each with a distinct `--cache-dir` and `XDG_CACHE_HOME`
(gamma clones the workspace into its cache, and its per-workspace
lock lives under the user cache directory even with `--cache-dir`
set, so both must differ per shard) and merges them into
one `gamma-report.json` per group
(`mutants.out.gate/group-XX/gamma-report.json`); `--jobs` is per shard, so
total concurrency is `shards * jobs`. Reviewer replay needs
`--shards 1`; sharded reviewer groups fall back to a full run. The
gate checks the aggregate assertion-killed score of this invocation's
group reports against `--min-score` (default `MIN_SCORE` in
`tools/mutants_gate.py`, the ratchet recorded in `gamma.toml`) —
gamma itself exits 0 on survivors.
The accepted-equivalents
equivalents are recorded as in-source `// #[gamma::skip(...)]` directives
(#888 retired `tools/mutants_allowlist.toml`); the gate does not read an
allowlist file.
The gate is not part of `nix flake check`; it runs in the task pipeline.
The gate is gamma only (cutover #891, 2026-12-27; parity evidence in
`parity-comparison.md` on #891: cargo-mutants caught 367/381 with 0
missed, gamma killed 1425/1465 with all 23 survivors on mutator classes
cargo-mutants never generates). A raw `cargo mutants` run is a
**fallback only**, kept runnable for one release cycle after cutover
and removed at the next version bump past `0.1.0` (#897). Its
caveats, not gate entry points: it holds its output files on fd 5-9
and leaks the jobserver pipe into every test process, its baseline
runs the full suite regardless of `-E` (needs `-- --no-fail-fast`),
and in copy mode it copies the whole workspace — including
`mutants.out*` trees — into each worker's scratch dir, so clear large
`mutants.out.*` dirs first or use `--in-place` (single-threaded).
LESSONS: "`cargo mutants` gates here".

Environment quirks:

- New untracked files are **silently excluded from nix builds** (`src =
  lib.cleanSource ./.` reads the git tree of the current branch). `git add`
  new files as soon as they are created so `nix build` / `nix flake check` /
  `nix build .#coverage` include them, and include them in the task branch's
  commits.
- `.opencode/` and `opencode.json` are opencode tool state, tracked in git,
  not part of the build.

Known host divergences — environment facts every agent re-encounters, each
already owned on the board. **Do not file these as new tasks**; attach your
measurements to the owner instead (see "When a new task arises during
implementation"), and drop the row when the owner reaches `Done`:

- The host now honours `rust-toolchain.toml` (resolved by #726): rustup is
  installed via `nix profile install nixpkgs#rustup` — its proxies land in
  `~/.nix-profile/bin`, already on PATH ahead of the user profile's cargo —
  the 1.99.0 toolchain auto-installed on first use, `rustup default
  1.99.0` set. Local `cargo clippy`/`cargo nextest`/`cargo fmt` run the pinned
  1.99.0 and match `nix flake check`'s preCheck. On a new host: `nix profile
  install nixpkgs#rustup && rustup toolchain install 1.99.0`, with the proxies
  ahead of the profile cargo in PATH; the documented alternative is a
  `devShells.default` from `pkgs.rust-bin.fromRustupToolchainFile`.
- A pty row whose event is the `ignoreeof` hint can lose the pty's end of input
  entirely under CPU oversubscription — 1 leg in 3 at 40 spinners (loadavg
  35-39): the shell sits at a fresh prompt and the hint never prints, so no
  budget absorbs it. Owner: **#761**. (#725 removed the wall-clock assumption
  from the bg/fg/jobs rows and widened the kills of the `MAX_NESTING` and brace
  rows; the rows it named otherwise pass under load.)

## Execution pipeline (`safe/fdshell/src/`)
`script.rs` = `run_script` (split on `;`/`\n`), `cond.rs` = `run_cond_list` (split `&&`/`||`), `run.rs` = `run_one` (parse + dispatch). `if`/`fi`: split on space mid-segment to catch keywords; unmatched `if` → `EINVAL`. Separators apply only outside quotes.

## Testing
`cargo nextest run --status-level fail --show-progress none`; integration tests in `unsafe/sys/tests/` and `safe/builtins/tests/`; unit tests in separate `<module>/tests.rs` files (inline `mod tests {}` forbidden — STYLE.md §2.8). **Never `cargo test`** — its shared harness breaks `fork()`-based tests (hangs, fd corruption, interference). Every test binary runs under a 128MB virtual-address cap (`.config/nextest.toml` wrapper script: `prlimit --as=134217728`); infinite allocation aborts that test cleanly instead of tripping the host OOM killer. Nix builds need `util-linux` (stdenv lacks `prlimit`) — see `package.nix`.

Every changed file that `cargo-gamma list mutants` reports must carry exactly one
`// mutants:` line naming its gamma test selection: `--test-lib` for a
lib-only oracle, or one or more `--include-test <name>` entries (exact cargo
target names, not globs) for a mixed or test-only oracle — never combined
with `--test-lib`. A payload in the old cargo-mutants `-C`/`-E` form is
reported as unmigrated and fails the gate. Add the map when the task first
touches the file; the full set accrues task by task, so do not bulk-annotate
unrelated files. A task must leave every changed mutated file gate-clean:
the Executor passes with `--executor`, the Reviewer re-verifies with
`--reviewer` (see Commands). The Executor commits `gamma-hints.yaml`
when `--executor`'s `--update-hints` promotion changes it.
Unkillable equivalents are recorded as in-source `// #[gamma::skip(...)]`
directives (#888).
Full-repo sweeps stay Chore-only.

## Coverage
`nix build .#coverage` (after `git add`) → `result/index.html` + `result/coverage-report.txt`.

## FD types
Spec: [`STYLE.md`] §5. No raw fds outside `unsafe/sys`.

## Builtins
SHELLFD tags are per-builtin constants (`c"openat2"`, `c"dirfd"`). Always `O_CLOEXEC` (strip via `dup` if needed). No hardcoded constants: `libc::` in sys, re-exported in safe crates. `mkdirat` race accepted.

## Errors
Spec: [`STYLE.md`] §4. Clean, concise, actionable. Cross-crate: `.change_context()`; add a variant if none fits; preserve the error chain.

## Multi-agent workflow

Development dogfoods yask through the MCP interface. An **Orchestrator** runs
a loop: pick the next task with `yask_get_next_task(project)`, hand it to the
matching subagent by **project + task number** (`Task #<n> in project
fdshell`, nothing more), repeat until nothing is actionable. Role-specific
instructions live in
`.opencode/agent/{orchestrator,planner,epic-planner,investigator,executor,
reviewer,judge}.md`; this file documents only what every agent must agree on.

### Dispatch (state → agent)

| Task state                          | Handled by          | Ends with                         |
| ----------------------------------- | ------------------- | --------------------------------- |
| `Todo` / `Planning` (Epic)          | Epic Planner        | stays `Todo` (prereqs set on subtasks) |
| `Todo` / `Planning` (Investigation) | Investigator        | `Review` (epics created, `investigation.md` attached) |
| `Todo` / `Planning`                 | Planner             | `In progress` (plan attached)     |
| `In progress` (Investigation)       | Investigator (re-work) | `Review` (session summary attached) |
| `In progress`                       | Executor            | `Review` (session summary attached) |
| `Review` (no review yet)            | Reviewer            | stays `Review` (review attached)  |
| `Review` (review attached)          | Judge               | `Done` (branch rebased + ff-merged; a `Chore` re-spawns in `Backlog`) or `In progress` (verdict) |
| `Todo`/`Planning` blocked on unmet prereqs | (skip until prereqs advance) | — |
| `Blocked` / `Backlog`               | nobody — waiting on user / unscheduled | — |
| `Done` / `Archived`                 | nobody — finished    | —                                   |

The dispatch mechanics are the Orchestrator's job (see its role file).

### Epic workflow

Epics are containers, not work items; planning is about organizing subtasks,
not producing an implementation plan. The flow:

1. An Epic in `Todo` is dispatched to the **Epic Planner**.
2. It reviews the tree (`yask_get_project`), creates missing tasks, sets
   prerequisites between subtasks, and defines execution order.
3. It sets **all direct child tasks as prerequisites of the Epic itself**
   (`yask_set_prerequisites`). That is the gate: `get_next_task` skips the
   Epic until all subtasks are done.
4. Subtasks flow through the normal pipeline.
5. When all subtasks are `Done`, `get_next_task` returns the Epic again and
   the Orchestrator dispatches the Judge to move it to `Done`.

An Epic **never enters `In progress`** — it stays in `Todo` until all its
subtasks complete, then jumps to `Done`. If subtasks already exist and are
properly ordered, the planner may skip creating new tasks and just attach an
`epic-plan.md` summary; the key output is the prerequisite links.

### Investigation workflow

Investigation tasks produce **no code** — they produce **Epics**:

1. An Investigation task in `Todo` (or re-dispatched from `In progress`
   after a verdict) goes to the **Investigator**.
2. It researches the topic (repo docs/code plus internet sources), then
   creates **one or several Epics** in `Backlog` with self-contained
   descriptions. The epics get **no subtasks and no prerequisites** — that is
   the Epic Planner's job.
3. It attaches `investigation.md` to every created epic, attaches a
   `session-summary.md` to the task, and moves the task to `Review`.
4. The task flows through the normal review pipeline; the Judge moves it to
   `Done` **without a commit**.
5. The epics stay in `Backlog` until the **user** moves them to `Todo`, where
   the Epic Planner splits them using the epic's `investigation.md` as scope.

### Chore workflow

`Chore` is a regular task type — same plan, branch, verification and review
rules as a Story/Task/Bug, dispatched through the standard
Planner → Executor → Reviewer → Judge pipeline. Its single difference is
**self-respawn**: when the Judge moves a Chore to `Done` it immediately
recreates a fresh Chore with the **same title and description** and leaves it in
`Backlog` (never `Todo`); the user promotes that replacement to `Todo` whenever
the next run is wanted, so the chore is a recurring loop that never ends on its
own.

Chores are where the **expensive, non-gating quality work** lives, because it
is impractical to run on every task:

- the **full mutation sweep** (`cargo-gamma` via `tools/mutants_gate.py
  --run --all` + the `mutants` skill; once every mutated file has a gamma
  map) — the
  per-task gate covers only changed files; full sweeps run only inside a Chore;
  per-file verification inside a Chore uses `--executor` so the Reviewer
  can replay it, while sharded `--all` sweeps cannot be replay-verified
  and fall back to a full run.
- the **80–90 LoC complexity refactor** (the `complexity` skill /
  `tools/complexity.py`) — files in that band are no longer flagged as
  follow-up work on other tasks (STYLE.md §2.3); they are a Chore's work list.

The **>90 LoC** hard limit and the `nix flake check` gates are unchanged — a
Chore is not the only place complexity is enforced. The changed-file mutation
gate runs on every task, separate from the flake check.

### Handoff contract

- The Orchestrator hands a subagent a task by **project + task number** —
  `Task #<n> in project fdshell` and nothing more.
- Each subagent resolves the task itself with `yask_get_task(project, number)`
  and reads only the attachments relevant to its role (`yask_last_attachment`,
  pulling older ones only when needed).
- Subagents never touch anything outside their own task, with three exceptions:
  creating a new task for *unowned* out-of-scope work (search the board
  first; below), the **Judge** archiving tasks that the task under review's
  attachments flag as superseded (each with a `verdict.md` explaining why; see
  `judge.md`), and the **Judge** spawning the replacement Chore when it moves
  a Chore to `Done` (see Chore workflow).

### Attachment conventions

Filenames are the contract; content is markdown unless noted:

| filename           | writer       | content                                      |
| ------------------ | ------------ | -------------------------------------------- |
| `plan.md`          | Planner      | implementation plan                          |
| `epic-plan.md`     | Epic Planner | task breakdown, prerequisites, execution order |
| `investigation.md` | Investigator | result of investigation, attached to created epics |
| `session-summary.md` | Executor   | what changed, verification results, deviations |
| `review.md`        | Reviewer     | plan→code verification, findings, verdict    |
| `verdict.md`       | Judge        | what must be fixed (re-work round), or why a task was archived as superseded |
| `unblock.md`       | any agent    | why a task is `Blocked` and what unblocks it |
| `carried-over-rows.md` | any agent | measured rows/detail for a gap an existing task already owns (search-before-create rule) |

Attach markdown by writing a temp file under `/tmp` and calling
`yask_add_attachment` with `file_path`, `content_type: text/markdown`, and
the canonical `filename`.

### Confirmation rule

Any move/archive/restore/delete that would change the state of multiple tasks
returns `requires_confirmation` plus the affected list and applies nothing.
The cascade is the domain's intended behavior (prerequisite pull-along), so
inspect the affected list (it must contain only the task plus its dragged
prerequisites), then re-issue with `confirm: true`.

### Blocking

Any agent may move its task to `Blocked` when it cannot proceed without
external input (ambiguous requirements, missing information, a human
decision). Attach `unblock.md` **before** moving: why blocked, a concrete
list of what is needed (questions for the user, decisions, inputs), and the
resume state. **Leave the working tree clean before you stop:** commit the
unfinished work as a temporary `wip:` commit on `taskN` (preferred — it stays
attached to the branch), or `git stash push -m "taskN <what>"` it and name
the stash ref in `unblock.md`. A blocked session that leaves a dirty tree
strands its work and stalls the next dispatch, which cannot tell whose
changes they are. Never dispatch or advance a `Blocked` task; when nothing
else is actionable the Orchestrator reports blocked tasks so the user can
answer. Once the user moves the task out of `Blocked`, it re-enters the
pipeline at its resume state.

### Branches and commits

Every code task is done on its own branch **`taskN`** (N = the task
number), created from `master` — never from the current HEAD. Only the
**Executor** creates task branches. Rules for every subagent that touches
the repository:

- **Never assume the current branch.** Derive it from the task number at
  startup: `taskN` missing → create it from `master` (Executor only);
  `taskN` exists → `git switch taskN` immediately.
- **A dirty working tree is only a problem when it is *not* yours.** Check
  first: are you on the task's own branch (`taskN` for task #N)?
  - **Yes → resume it.** Uncommitted work on your own task branch is a
    previous session of *this task* that was interrupted (crash, timeout,
    cancelled dispatch), not someone else's work. Read `git status` /
    `git diff` to see how far it got, finish it, verify it, commit it
    normally. **Never block on it, never discard it, never ask.**
  - **No → block.** Work belonging to a *different* task on a foreign
    branch is a genuine ambiguity (whose work is it? does it overlap?) —
    attach `unblock.md` and move the task to `Blocked`.
- **A crashed Executor must not stall the pipeline.** If a dispatch fails or
  returns nothing, the next dispatch for the same task resumes it; the
  resume-state rule above is the whole recovery procedure. Blocking is for
  *missing information*, never for *interrupted work*.
- The **Executor** commits the work on `taskN`: one or several commits
  following Conventional Commits as defined in `STYLE.md` §8, only this
  task's files.
- The **Judge never creates commits.** When moving a task to `Done` it
  rebases `taskN` onto `master` (a conflict is a verdict: abort the rebase,
  send the task back), then ff-merges it into `master`
  (`git merge --ff-only`) and deletes the branch. `master` advances only
  through this ff-merge.
- **Exception:** Investigation tasks reach `Done` **without a commit** —
  they produce no code, only epics and documents inside yask; no task
  branch is expected for them.

### When a new task arises during implementation

If an agent (Planner, Executor, Reviewer) spots work outside the current
task's scope, **search the board before creating anything** — duplicates come
from different agents filing the same gap independently:

1. Check for an existing owner: the "Known host divergences" list above,
   `yask_list_actionable_tasks`, and a `yask_list_tasks(project,
   state="Todo")` title scan. A task owns the gap even when it was filed from
   a different task; the subject, not the origin, is the match.
2. **Owned → attach, do not create.** Put what you measured on the owner with
   `yask_add_attachment` (`filename: carried-over-rows.md`) and name the owner
   in your own `session-summary.md` / `review.md`.
3. **Unowned → create** with `yask_create_task`, move it to `Todo`, and — if
   the current task depends on it — record that with `yask_set_prerequisites`.

Do **not** implement it inside the current task. Work in dependency order:
finish prerequisite tasks first (through `Done`), then return to the task
that depended on them.