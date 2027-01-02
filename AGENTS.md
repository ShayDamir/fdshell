# FD Shell — agent guidance

Read [`STYLE.md`](STYLE.md) and [`docs/lessons/README.md`](docs/lessons/README.md) before changing code; add new lessons to the matching topic file under `docs/lessons/` and update its entry count in `docs/lessons/README.md`.

## Project
Name: **`fdshell`**, used by all `yask_*` tools and agent dispatches. All tracked work is in yask's fdshell project, accessed through the yask MCP server.

## Code
`resolver = "2"`; three `#![no_std]` crates; Linux x86_64 only.
- `safe/fdshell/`: bin, `forbid(unsafe_code)`, shell logic.
- `safe/builtins/`: lib, `forbid(unsafe_code)`, builtins.
- `unsafe/sys/`: lib, unsafe, syscalls; the only crate with raw fds (STYLE.md §5).

Safe crates never call libc. Syscall wrappers return `Result<_, SyscallError>` via `cvt()`.

**Pipeline** (`safe/fdshell/src/`): `script.rs::run_script` (split on `;`/`\n`), `cond.rs::run_cond_list` (split `&&`/`||`), `run.rs::run_one` (parse + dispatch). `if`/`fi`: split on space mid-segment to catch keywords; unmatched `if` → `EINVAL`. Separators apply only outside quotes.

**Builtins:** SHELLFD tags are per-builtin constants (`c"openat2"`, `c"dirfd"`). Always `O_CLOEXEC` (strip via `dup` if needed). No hardcoded constants: `libc::` in sys, re-exported in safe crates. `mkdirat` race accepted.

**Errors** (STYLE.md §4): clean, concise, actionable. Cross-crate: `.change_context()`; add a variant if none fits; preserve the error chain.

**Lints:** deny `clippy::unwrap_used`, `expect_used`, `indexing_slicing`, `undocumented_unsafe_blocks`, `map_err_ignore`, `result_unit_err`, `unused_io_amount`; allow `dead_code`, `clippy::todo`.

## Commands
- `cargo build`, `cargo fmt`, `cargo clippy -- -D warnings`
- `cargo nextest run --status-level fail --show-progress none`. **Never `cargo test`**: its shared harness breaks `fork()`-based tests (hangs, fd corruption, interference).
- `python3 tools/complexity.py`: line-budget report; `--check` fails on any non-test Rust file >90 tokei LoC.
- `python3 tools/lessons_check.py`: checks `LESSONS: "<heading prefix>"` citations across `docs/lessons/*.md`, `*.rs` references, and `path.rs::ident` references in `*.rs` comments; `--check` fails on a dangling citation, an unresolved path, or a dangling code-comment ident.
- `nix build` → `result/bin/fdshell`. `nix flake check --build-all`: fmt, clippy, complexity, lessons, nextest.
- Version comes from `safe/fdshell/Cargo.toml`. `package.nix` params: `rustc`, `cargo`, `doFmt`, `doClippy`, `doTests`, `doCoverage`, `doComplexity`, `doLessons`.

## Testing
- Integration tests in `unsafe/sys/tests/` and `safe/builtins/tests/`; unit tests in `<module>/tests.rs` (inline `mod tests {}` forbidden, STYLE.md §2.8).
- Test binaries run under a 128MB virtual-address cap (`.config/nextest.toml`, `prlimit --as=134217728`), so runaway allocation aborts that test cleanly instead of tripping the host OOM killer. Nix builds need `util-linux` for `prlimit` (stdenv lacks it) — see `package.nix`.
- **Coverage is the per-task gate:** new or changed code needs **100% line and 90% region**. `git add`, run `nix build .#coverage`, check changed files in `result/index.html` / `result/coverage-report.txt`, and fill gaps before committing. The Executor checks; the Reviewer verifies independently and raises a finding if below.
- **Pre-existing flaky tests:** a test that fails intermittently and is unrelated to the current change — not introduced by it, not in code it changed — is not this task's to fix and does not by itself block it. Rerun to confirm it is flaky (passes on rerun / fails on unmodified `master`), then attach a finding to the current flaky-tests Chore — the live (not `Done`/`Archived`) `Chore` titled `Stabilize flaky tests chore` (find it by title with `yask_list_tasks(project, type="Chore")`, as the Judge respawns Chores and the number changes) — as a new `carried-over-rows.md` (`yask_add_attachment`, `file_path`, `content_type: text/markdown`): test (`file::test`), command and pass/fail counts under the load conditions seen, and why it is pre-existing. Name the Chore in your `session-summary.md` / `review.md` (the Judge, in its final report). Do not file a new task for it or fix it in this task; a flaky test in changed code, or one this task introduced, is this task's to fix.
- **Mutation testing is Chore-only.** Ordinary tasks don't run the gate, touch `// mutants:` maps, add `gamma::skip`, or commit `gamma-hints.yaml`. See `.opencode/skills/mutants/SKILL.md`. `tests/bins/` files compiled by `build.rs` with bare `rustc` (declared `[[bin]]` or not) are excluded and carry no `// mutants:` comment (`tools/mutants_gate.py::select_files`).

## Environment
- Untracked files are **silently excluded from nix builds**: `git add` new files (nix files included) as soon as created, and commit them on the task branch.
- `.opencode/` and `opencode.json` are tracked opencode state, not part of the build.
- The nix build (`packages.*`, `checks.default`, and the `overlays.default` overlay) uses nixpkgs Rust (`pkgs.rustc` / `pkgs.cargo`; 1.99.1 in `release-26.11`). The 1.99.0 pin in `rust-toolchain.toml` still governs non-nix `rustup` builds and the `devShells.default` / `cargo-gamma` path, which use `pkgs.rust-bin.fromRustupToolchainFile`. New host: `nix profile install nixpkgs#rustup && rustup toolchain install 1.99.0`, with rustup proxies (`~/.nix-profile/bin`) ahead of the profile cargo in PATH. Alternative: `devShells.default`.

### Known host divergences
Already owned on the board: **don't file new tasks**; attach measurements to the owner, and drop the entry when it is `Done`.
- **#761**: a pty row whose event is the `ignoreeof` hint can lose end of input under CPU oversubscription (1 leg in 3 at 40 spinners, loadavg 35-39): fresh prompt, no hint, so no budget absorbs it. (#725 removed the wall-clock assumption from the bg/fg/jobs rows and widened the kills of the `MAX_NESTING` and brace rows; the rows it named otherwise pass under load.)

## Multi-agent workflow
Development dogfoods yask via MCP. The **Orchestrator** loops: `yask_get_next_task(project, parallel=N)`, dispatches up to N ready tasks (all prerequisites `Done`/`Archived`) in parallel to the matching subagent as `Task #<n> in project fdshell` (nothing more), and re-scans as they finish, until none is ready or in flight. Role details: `.opencode/agent/{orchestrator,planner,epic-planner,investigator,executor,reviewer,judge}.md`.

| State | Agent | Ends with |
|---|---|---|
| `Todo`/`Planning`, Epic | Epic Planner | stays `Todo`, prerequisites set |
| `Todo`/`Planning`, Investigation | Investigator | `Review`, epics created |
| `Todo`/`Planning`, other | Planner | `In progress`, plan attached |
| `In progress`, Investigation | Investigator (re-work) | `Review`, summary |
| `In progress`, other | Executor | `Review`, summary |
| `Review`, no review yet | Reviewer | stays `Review`, review attached |
| `Review`, review attached | Judge | `Done` or `In progress` (verdict) |

Tasks with unmet prerequisites are skipped. `Blocked`/`Backlog` wait on the user; `Done`/`Archived` are finished.

**Epics** are containers and never enter `In progress`. The Epic Planner reviews the tree (`yask_get_project`), creates missing tasks, orders subtasks via prerequisites, and sets **all direct children as prerequisites of the Epic** (`yask_set_prerequisites`); it may attach `epic-plan.md`. If subtasks already exist and are properly ordered, the planner may skip creating new tasks and just attach an `epic-plan.md` summary; the key output is the prerequisite links. Once all are `Done`/`Archived`, the Judge moves the Epic to `Done`.

**Investigations** produce Epics, not code. The Investigator researches (repo and internet), creates Epics in `Backlog` with self-contained descriptions and no subtasks or prerequisites, attaches `investigation.md` to each and `session-summary.md` to its task, and moves it to `Review`. The Judge moves it to `Done` with no worktree, branch or commit. The user promotes the epics to `Todo`; the Epic Planner uses `investigation.md` as scope.

**Chores** follow the normal pipeline, but on `Done` the Judge recreates them (same title and description) in `Backlog`, never `Todo`. They hold the expensive non-gating work:
- Mutation sweep (`Kill surviving mutants; keep proven equivalents marked`, plus one-off sweeps): `python3 tools/mutants_gate.py --run --all` with `cargo-gamma`, once every mutated file has a gamma map. Per-file verification uses `--executor` so the Reviewer can replay it; sharded `--all` sweeps fall back to a full run. Full details of `--shards`, `--executor`/`--reviewer`, `gamma.toml` live in `.opencode/skills/mutants/SKILL.md`.
- 80–90 LoC refactors (`complexity` skill, STYLE.md §2.3); don't file these as follow-ups. The >90 limit still applies to every task.

**Scope:** subagents touch only their own task, except: creating tasks for unowned work; attaching `carried-over-rows.md` to the owning task (for a pre-existing flaky test, the flaky-tests Chore — see Testing); the Judge archiving tasks the reviewed task's attachments flag as superseded (each with `verdict.md`); and Chore respawn.

**Attachments:** each subagent loads its task with `yask_get_task(project, number)` and reads only relevant attachments (`yask_last_attachment`, older only if needed). Write markdown to `/tmp/opencode/`, then `yask_add_attachment` (`file_path`, `content_type: text/markdown`, canonical `filename`):
- `plan.md` (Planner), `epic-plan.md` (Epic Planner: breakdown, prerequisites, order), `investigation.md` (Investigator)
- `session-summary.md` (Executor: changes, verification, deviations), `review.md` (Reviewer: plan→code check, findings, verdict)
- `verdict.md` (Judge: required fixes or why archived), `unblock.md` (any), `carried-over-rows.md` (any; attached to the owner, not the reporting task)

**Confirmation:** a move/archive/restore/delete affecting multiple tasks returns `requires_confirmation` and applies nothing. Check that the list holds only the task and its dragged prerequisites, then re-issue with `confirm: true`.

**Blocking:** block only for missing external input (ambiguity, information, a human decision), never for interrupted work or lock contention. Attach `unblock.md` (why, what's needed, resume state) **before** moving to `Blocked`. A blocked Executor first commits dirty work in its own worktree as `wip:` (folded into normal commits later). Other roles never create commits: the Planner and Reviewer are read-only over source, the Judge returns dirty work to `In progress`, and an Epic or Investigation has no task worktree. A failed dispatch must not stall the pipeline: the next dispatch for the same task resumes it in its worktree, and blocking is for missing information, never interrupted work. Never dispatch or advance a `Blocked` task; the Orchestrator reports them when nothing else is actionable. When the user unblocks, resume.

### Worktrees and commits
Code task #N lives in `/tmp/fdshell-taskN` on branch `taskN`. `~/rust/fdshell` stays on `master`; never switch, edit or commit there.
- Derive path and branch from the task number; never assume the current ones. Planner or Executor creates a missing worktree: `git -C ~/rust/fdshell worktree add -b taskN /tmp/fdshell-taskN master`, or, if the branch exists, `git -C ~/rust/fdshell worktree add /tmp/fdshell-taskN taskN`.
- Uncommitted work in your task's worktree is an interrupted session: inspect (`git status`/`diff`), finish, verify, commit. **Never block on it, discard it or ask.** Failed dispatches recover the same way.
- Dirty work belonging elsewhere (main or another task's worktree, or yours on the wrong branch): block, don't commit. Never use the shared stash.
- **Executor** commits only this task's files, using Conventional Commits (STYLE.md §8).
- **Judge never creates commits.** To finish a task: rebase `taskN` onto `master` in its worktree (conflict → abort, send back), then `git -C ~/rust/fdshell merge --ff-only taskN`. If rejected or locked, rebase again and retry. If the rebase moved `taskN` or its base changed, re-run verification before merging (failure → `In progress`). After merging: `git -C ~/rust/fdshell worktree remove /tmp/fdshell-taskN`, then `git -C ~/rust/fdshell branch -d taskN`.
- Git lock contention from parallel tasks: wait and retry.

### When a new task arises during implementation
Don't implement out-of-scope work in the current task. Pre-existing flaky tests skip this list: they belong to the flaky-tests Chore (see Testing).
1. Search for an owner: known host divergences above, `yask_list_actionable_tasks`, and a `yask_list_tasks(project, state="Todo")` title scan. Match by subject, not origin.
2. Owned: attach your measurements (`yask_add_attachment`, `carried-over-rows.md`) and name the owner in your `session-summary.md` / `review.md`.
3. Unowned: `yask_create_task`, move to `Todo`; if the current task depends on it, `yask_set_prerequisites`.

Finish prerequisites (through `Done`) before returning to the dependent task.
