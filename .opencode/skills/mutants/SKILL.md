---
name: mutants
description: Kill mutants with the comment-driven cargo-gamma gate. Runs the mutation-testing loop — rank files by surviving mutants, add tests or refactor equivalent-mutant sources, record accepted equivalents as in-source `// #[gamma::skip(...)]` directives, QA-review and commit per file. Use when asked to run mutation testing, catch mutants, or improve mutant coverage.
---

# Mutation testing loop

Before accepting any mutant as equivalent, consult
[`CATCHING_MUTANTS.md`](../../../CATCHING_MUTANTS.md) — the growing list of
recipes for catching missed mutants. Extend it whenever a new probe shape
works or a recorded equivalence is disproved.

There are two scopes:

- **Changed-file gate (every task).** The Executor runs the full search
  with `python3 tools/mutants_gate.py --executor --changed master` (it
  uses each changed file's `// mutants:` map, promotes hints via
  `--update-hints`, and writes one `executor-manifest.json` per group);
  the Reviewer independently re-verifies it with
  `python3 tools/mutants_gate.py --reviewer --changed master` (same
  `--output`, default `mutants.out.gate`), replaying every manifest
  mutant with only its named killers instead of a full search. Both
  must be clean. Plain `--run` is a valid gate run but produces no
  manifest, so a later `--reviewer` run falls back to a full run for
  every group. Run every gate command inside `nix develop` (or prefix
  it with `nix develop --command`), which puts `cargo-gamma`,
  `cargo-nextest` and `python3` on PATH — do not `nix build
  .#cargo-gamma` and prepend `result/bin` instead. `--executor` and
  `--reviewer` both default to `--profile dev` with
  `CARGO_PROFILE_DEV_DEBUG=0` (measured on `envvars.rs`: 85.5 s +
  41.1 s vs 213.0 s for two full `--run`s — see
  `~/wiki/mutants/raw/executor-reviewer-speedup.md`).
- **Full sweep (Chore only).** A full gamma sweep via
  `python3 tools/mutants_gate.py --run --all` is too slow to gate
  every task, so it lives only inside a Chore (AGENTS.md "Chore workflow"). The
  Chore flows through the normal pipeline; when the Judge moves it to `Done`
  it re-spawns a fresh copy in `Backlog`, so the sweep recurs without anyone
  re-creating it. Reviewer replay requires `--shards 1`, so sharded
  sweeps cannot be replay-verified — they fall back to a full run.

## Maps and suppressions

A changed mutated source file must carry exactly one `// mutants:` line (the
full set accrues task by task; do not bulk-annotate). The payload is exactly
the cargo-gamma test-selection arguments for that file:

```
// mutants: --test-lib
// mutants: --include-test fdshell --include-test repl
// mutants: --include-test timerfd
```

`--test-lib` narrows the oracle to library unit-test harnesses only;
`--include-test <name>` names a cargo target (a lib/bin unit-test harness, or
a file under `tests/`) and repeats for a mixed oracle. The two forms are
mutually exclusive: name the lib target via `--include-test` for a mixed
oracle. Names are exact cargo target names — globs are rejected. Gamma has
no `-E` filterset; its per-case reachability inference replaces the filter,
so a payload in the old cargo-mutants `-C`/`-E` form is reported as
*unmigrated* and fails the gate until migrated.

An equivalent or unreachable mutant is recorded as a paired marker +
suppression directive directly above the suppressed statement, at the
narrowest placement that covers the site: by default the comment form
`// #[gamma::skip(<mutator>, reason = "…", tag = "equivalent")]` (a real
`#[gamma::skip(...)]` only if `cargo-gamma list mutants` shows the comment
form does not suppress the site). The marker is documentation only — gamma
ignores it; only the `gamma::skip` directive suppresses the mutant, and
gamma then reports it as `Ignored` (excluded from the gate's score
denominator):

```rust
// gamma-equivalent: <mutator> on `<original expr>` -> `<replacement>`; invariant: <what makes it equivalent>
// #[gamma::skip(<mutator>, reason = "<proof>", tag = "equivalent")]
```

Use `// gamma-unreachable:` instead of `// gamma-equivalent:` when the
skip's tag is `unreachable`. The marker's `invariant:` is the *condition*
the equivalence rests on and the skip's `reason:` is the *proof* (what
was applied and which oracle passed) — never copy one into the other:
a marker whose invariant repeats the reason byte-for-byte adds nothing
beyond the original→replacement pair. A comment `gamma::skip` suppresses
every mutant of that mutator in the *next function* (verify with
`cargo gamma list mutants --file`), not just the one site the marker
names; isolate a site first (e.g. `let _ = call()`, which removes the
`stmt.delete_call` mutant) when another site in the same function must
stay live. The marker has no re-derive-when field: a
"when the invariant stops holding" clause restates the invariant and
proves nothing, so a concrete trigger goes in the invariant itself or
is not written. One marker per `gamma::skip`, directly above
it, same indent — never a family-wide or file-wide marker, and never a
marker without its skip (it suppresses nothing). The marker's mutator and
original/replacement must match the skip and the `gamma-report.json` row
(`mutatorName`, `location`, `replacement`, `description`). The directive
names the exact mutator — never a family — with a `reason` carrying the
proof. A marker is a claim, not a verdict: prove it by applying the
mutant as source and running the suite (CATCHING_MUTANTS rule 1) or by a
boundary pin that passes on both forms. A stale marker after a refactor
is a finding — re-derive it or delete it; do not carry it forward.
`LESSONS.md` keeps the reusable lesson and pins. Remove a directive as
soon as the site changes — a stale proof is a new finding, not a licence
— and audit the set with `cargo gamma unsuppress` (preview) before
committing. (#888 retired `tools/mutants_allowlist.toml`; the gate never
read it. `--run` fails if the aggregate score of this invocation's
reports falls below `--min-score` — see `gamma.toml` for the measured
ratchet.)

## Commands

```
# changed-file gate (ordinary task) — run inside `nix develop`
python3 tools/mutants_gate.py --check --changed master  # validate maps only
python3 tools/mutants_gate.py --executor --changed master  # Executor: full search
python3 tools/mutants_gate.py --reviewer --changed master  # Reviewer: replay manifest
python3 tools/mutants_gate.py --run --dry-run --changed master  # print argv only
# --executor/--run always run the full nextest suite first (gamma.toml
# sets no-baseline = true) and only then invoke cargo-gamma per group.
# --executor also runs gamma with --update-hints (promoting killers into
# gamma-hints.yaml — commit that file if it changed) and writes
# mutants.out.gate/group-XX/executor-manifest.json.
# --reviewer skips the suite baseline when every group replays: it
# checks the manifest fingerprints, regenerates the population with
# `cargo-gamma list mutants --json-report`, runs the unique named
# killers unmutated, then replays every mutant cold
# (--incremental no, `--mutant <id> … -- --exact <killers>`). Any
# mismatch falls back to a full run for that group (suite baseline
# included). Use the same --output for --executor and --reviewer, or
# point --reviewer at the executor's with --executor-output.

# full sweep (Chore)
python3 tools/mutants_gate.py --run --all  # once every mutated file has a map
python3 tools/mutants_gate.py --run --all --shards 4  # parallelise each group
# --shards N runs N concurrent gamma shards per group, each with its
# own --cache-dir and XDG_CACHE_HOME (gamma's per-workspace lock lives
# under the user cache directory even with --cache-dir set), then
# merges them with `cargo-gamma merge` into
# mutants.out.gate/group-XX/gamma-report.json; --jobs is per shard, so
# total concurrency is shards * jobs. Successful sharded runs prune
# `cache-*`/`xdg-*` after merge; use `--no-prune-caches` when a run's
# `last-gamma-run.json` is needed for hint promotion.
```

The gate writes its artifacts under `mutants.out.gate/group-*/` (gamma
reports); with `--shards N > 1` the per-shard reports live under
`group-XX/shard-*` and the merged report is
`mutants.out.gate/group-XX/gamma-report.json`. An `--executor` run also
writes `group-XX/executor-manifest.json` (package, gamma args, sha256 of
each mutated file, and every mutant's `id`/`status`/`killedBy`) — the
Reviewer's replay input. A file's verdicts are read from that JSON
(`files[].mutants[].status`: `Killed` / `Survived` / `CompileError` /
`Ignored`).

## Changed-file gate

The Executor runs `python3 tools/mutants_gate.py --executor --changed
master`; the Reviewer re-verifies with `--reviewer` (same `--output`).
A missing or unmigrated `// mutants:` map is a failure; add it (in the
gamma form above) when the task first touches the file, and do not
bulk-annotate unrelated files. The executor gate runs the full nextest
suite first and only invokes `cargo-gamma` if it passes — never proceed
on a red baseline. The reviewer's replay is a claim check, not a
re-search: it proves every claimed kill with its named killer and that
no named killer touches a claimed survivor; undiscovered killers remain
the executor's full run's job. For each miss:

1. Read the row and the source.
2. Kill it with a test (tests live in separate `<module>/tests.rs` files per
   AGENTS.md), or refactor the source if the mutant is equivalent. Apply the
   recipes in `CATCHING_MUTANTS.md` first.
   3. Only after a proof of equivalence, add the in-source marker +
     `// #[gamma::skip(...)]` pair for the exact mutator.
4. Re-run the gate for the changed files.

## Full sweep loop (Chore; gamma gate only)

Repeat until every `Survived` mutant in the merged `gamma-report.json`
files has an in-source marker + `// #[gamma::skip(...)]` pair with its proof:

1. **Pick the worst file.** Rank files by `Survived` count over the merged
   reports:
   ```
   python3 -c "import glob, json, collections; c = collections.Counter(); [c.update({fn: sum(1 for m in f['mutants'] if m['status'] == 'Survived')} for fn, f in json.load(open(p))['files'].items()) for p in glob.glob('mutants.out.gate/group-*/gamma-report.json')]; print('\n'.join(f'{n} {k}' for k, n in c.most_common()))"
   ```
   Work on the file with the most surviving mutants.

2. **Read the mutants** for that file — the `Survived` entries for it in
   `mutants.out.gate/group-*/gamma-report.json` (`mutatorName`,
   `location`, `replacement`, `description`) — and the source. For each
   mutant, either:
   - **Add a test** that kills it, or
   - **Refactor the source** if the mutant is *equivalent* to the original
       code (unkillable). Remove the source of the equivalence rather than
        accepting it; if the equivalence remains, add the marker + exact
        `// #[gamma::skip(...)]` pair and record the generalized rule in
        `LESSONS.md` (see existing entries on equivalent mutants there).
   Apply the recipes in `CATCHING_MUTANTS.md` first; add a new rule there when
   a probe shape proves useful.

3. **Verify** the file is clean:
   `python3 tools/mutants_gate.py --executor --min-score 0 --output mutants.out.sweep <file>`
   (inside `nix develop`; `--min-score 0` so a single-file tally does not
   trip the tree-wide ratchet; `--executor` writes the manifest the
   Reviewer will replay) and confirm the file has no `Survived`
   mutants in `mutants.out.sweep/group-*/gamma-report.json`.

4. **Finish the file.** When the file is fully caught:
    - `git add` new and changed files (source + tests + `LESSONS.md` +
      `CATCHING_MUTANTS.md`) on the task branch `taskN` (so nix builds see them)
    - Run the **reviewer** subagent's QA checklist (`.opencode/agent/reviewer.md`
      §5) over the changed files and fix what it flags
    - Commit the work on `taskN` (AGENTS.md: per-task branches) — the Judge
      merges the branch when the task reaches `Done`.

5. **Re-run** the sweep for the next iteration:
   `python3 tools/mutants_gate.py --run --all --shards 4`
   (or `--run <files>` for the files touched so far), then back to step 1.

## Stopping

Stop the loop when every remaining `Survived` entry has an in-source
marker + `// #[gamma::skip(...)]` pair with its proof. Put any new catching
recipe in `CATCHING_MUTANTS.md`, and a reusable lesson in `LESSONS.md` when the
equivalence teaches one. `git add` and commit those docs and the changed
sources on the task branch `taskN` (the Judge merges the branch via the
workflow when the task reaches `Done`), and report the final residual list.

## Fallback (cargo-mutants, one release cycle only — sunset #897)

The gate is gamma only (cutover #891, 2026-12-27). A cargo-mutants run
is kept runnable for one release cycle after cutover, then removed at
the next version bump past `0.1.0` (#897) — no calendar date is recorded,
since the repo has no release cadence or tags. `.cargo/mutants.toml` is
retired; pass the settings on the command line (`--no-config`):

```sh
cargo mutants --no-config -j4 --test-tool nextest -f <file>   # focus on one file
cargo mutants --no-config -j4 --test-tool nextest -f <file1> -f <file2> ...
```

The default `--baseline run` is green (probed on `mask.rs` at cutover:
17 s build + 12 s test, 6/6 caught); do not use `--baseline skip`
unless that probe regresses. Caveats that keep this a fallback, not a
gate: it holds its output files on fd 5-9 and leaks the jobserver pipe
into every test process, its baseline runs the full suite regardless of
`-E`, parallel `-j4` runs produce load-dependent false kills/misses, and
in copy mode it copies the whole workspace — including `mutants.out*`
trees — into each worker's scratch dir, so clear large `mutants.out.*`
dirs first or use `--in-place` (single-threaded). Re-derive every
surprising kill/miss by hand or at `-j1` (CATCHING_MUTANTS.md rule 14).
