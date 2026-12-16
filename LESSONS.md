# Lessons Learned

## Conventions for writing entries (read first)

- An entry = the rule + *why the mechanism works* + its pins (test names,
  files, accepted-equivalent records). The *why* is not narrative — it is
  the half that earns the entry its keep.
- Newest entries last. A rule that is the same mechanism at another
  granularity **extends the existing entry**; it does not add a section.
- Per-task process history (measurement counts, review-round labels,
  mutant-run tallies, who-fixed-what) belongs in git history. Keep the
  reusable reproduction trick; drop the chronology.
- Keep a section under ~4 000 bytes, heading line included; merge first,
  then trim. Line count is not the budget: the long entries are dense, and
  a line ceiling hides bytes rather than removing them.
- Reflow is a first-class trim: wrap at 76–78 columns, and re-wrap a whole
  section in one atomic edit — a 1 000-column paragraph is invisible to every
  line-count tool.
- Cross-references cite the target heading as an exact prefix, in the form
  `LESSONS:` + a quoted heading prefix, and a citation stays on **one
  line** — never wrap it, the checker parses it. Update every quotation in
  the same commit that renames a heading.
- Accepted-equivalent records in `LESSONS.md` keep the reusable proof and pin;
  the active machine-readable registry is `tools/mutants_allowlist.toml`.
  Condense entries, never drop site + mutation + reason + pin.
- `python3 tools/lessons_check.py` reports the sections over the byte budget
  and the citation/reference health; `--check` gates dangling citations,
  unresolved `*.rs` paths and dangling `<file>.rs::ident` references inside
  `*.rs` comments (task #483), and `nix flake check` enforces all three.
- Trimming is the standing chore. Deleted text is recovered with
  `git log --follow -p LESSONS.md`; there is no archive file on purpose (an
  archive is read by nobody and re-creates the bloat).

## Recursive glob_match caused stack overflow on long inputs
`match_glob` used two recursive calls — star backtracking loop +
literal-character match path. 10K literal chars = 10K frames. Converted to
iterative star-backtracking (DFA-style with `star_pi`/`star_si` pointers).
When a function recurses linearly on input length, prefer iterative with
explicit backtrack state.

## `input.get(pos)` is ambiguous when `pos` comes from a trait object
`pos` from a trait method returning `usize` makes `input.get(pos)` ambiguous
(index vs slice). Fix: extract `pos` to local, use `input.get(pos..)` or
`input.get(..pos)`.

## `Iterator::rposition` returns index from start, not from end
`rposition` consumes from the right but returns index from the **start**.
Verify with a small test.

## `cargo fmt` reformatting can change test formatting
Run `cargo fmt` before `nix flake check`.

## Always show the caret, even at position 0
Remove the `!(is_first_line && caret_col == 0)` guard. Fish shows `^^` at
position 0; users benefit from the marker.

## Use `Iterator::position` with `skip` instead of `find` + tuple destructuring
`.skip(N).position(|pred)? + N` is cleaner than
`.skip(N).find(|(_, t)| pred).ok_or(...)?.0`.

## Don't store redundant length constants in const arrays
Don't pair byte strings with `.len()` values — `kw.len()` is always available.
Avoids maintenance burden.

## `Result::unwrap_err()` requires `Debug` on the `Ok` type
Use `match result { Ok(_) => panic!(), Err(e) => e }` when the Ok type lacks
`Debug`.

## `error-stack` 0.7 uses `current_context()`, not `as_context()`
Use `.current_context()` to extract the context from `Report<T>`.

## `Display` on `ShortCStr` is correct for user-facing error messages; forbidden for data paths
Non-UTF-8 bytes use `from_utf8_lossy` — correct for errors. For data paths,
use `as_bytes()`/`as_c_str()` (lossless). `report_*` functions that know the
position must attach the input line alongside `ParsePosition`.

## An unclosed block is a statement-layer report, so it must name the construct
`ensure!(closed, CmdError::Parse)` printed the bare `parse error` with a Rust
source frame and nothing a user can act on
(`╰╴at safe/fdshell/src/script.rs:51:17` for `{ echo a`,
`if true; then echo a`, `f() {` alike — task #277, STYLE §4.7). The layer that
detects the missing closer owns the message: `script/unclosed.rs` builds
`ParseError::MissingBlockCloser { opener, closer }`
(`'if' is missing its closing 'fi'`, `'f()' is missing its closing '}'`) and
attaches the `ParsePosition` caret under the opener, the mechanism
`report_unbalanced_quote` uses. The opener word is the run's first word up to
whitespace or `;`, with the `time [-p]` prefix run skipped through the shared
`keywords::time_prefix_len` (`time while true` is named `while`,
LESSONS "A statement-prefix keyword must be transparent in *every* first-word scorer").
The closer is a static `CStr` (`c"fi"`, `c"done"`, `c"esac"`, `c"}"`)
converted with `ShortCStr::from`, so only the opener — user bytes — needs the
`from_vec` NUL-impossible → `ParseError::Never` arm (STYLE §4.17, the shape of
`parse/heredoc::unterminated`); splitting `report` from `parse_error` is what
lets the unit test assert the variant, not just its context.
**The exit code does not move:** a parse error is the shell-wide rc 1 (the
rc-1-vs-2 family), and naming the construct does not make it bash's rc 2.
Pins: `script/tests.rs`,
`tests/cond_blocks.rs::unclosed_block_names_the_closer_it_wants`.

## `.change_context()` with same-message variants causes duplicate Display output
Outer variant should describe *what* failed, inner describes *why*. Avoid
"Y → because Y" chains.

Accepted instance of the "Y → because Y" chain, adjudicated as decided (task
#526): the `timeout` family. Splitting the flat `CmdError` was the only §2.6
move for its file, §4.3 forbids nesting, and `error_stack` 0.7 has no
`From<Report<A>> for Report<B>`, so `?` cannot bridge two error types — the
split enum has to be bridged by the one `.change_context()` at the intercept
dispatch boundary, and a bridge frame heads the print. So `timeout abc true`
answers the statement layer's `parse error` frame with the actionable
`TimeoutError` message as its source, and under a `builtin`/`command` prefix
that message prints twice. Pins pin the printed shape (headline + actionable
message; the count), so collapsing the chain fails them:
`tests/timeout.rs::timeout_bad_seconds_errors`,
`tests/timeout.rs::timeout_missing_command_errors`,
`tests/timeout.rs::timeout_missing_seconds_errors`,
`tests/timeout.rs::builtin_prefix_on_timeout_prints_the_message_twice`.

## A NUL byte is reachable only at the entry points that ingest outside bytes

`ShortCStr::from_vec` fails for exactly one byte, so a `NulByte` is an
invariant violation — `Never` (STYLE §4.10, §4.17) — wherever the bytes are
the shell's own: argv and environment arrive as C strings, where a NUL is what
*ends* them, and every internal conversion works on text that already cleared
one. A byte the user can edit is a domain error (§4.7), so each entry point
that ingests outside bytes owns a variant: the script file passed as an
argument (`AppError::ScriptNul`, task #502), a sourced file
(`CmdError::SourceNul`), a stdin line (`AppError::Read`), a socket payload
(`CmdError::RecvmsgPayloadNul`, `CmdError::SendmsgBadPayload`). The outer
frame names what the user handed in and stays actionable; the inner names the
cause — the two must not read as one sentence (see
LESSONS: "`.change_context()` with same-message variants"). The same mechanism
at word granularity: a UTF-8 parse of a **user word** at an argument-parsing
entry point is a domain error too — `signalfd --flags 0x<non-UTF-8>` answers
`SignalfdBadFlag`, because the word is the user's and the printed message can
name it.

Two more classes join this adjudication. **Command-substitution output** is an
ingestion point too, and it owns a variant of its own:
`v=$(printf 'a\0b'); echo "$v"` reports `ResolveError::SubstNul` — the
*producer's* bytes, so the frame names the substitution and not a variable name
(task #527), pinned by `tests/cmd_subst.rs::a_nul_in_captured_output_names_the_substitution`.
And the **fork path is not an escape hatch** for the RefCell class:
`ForkCell::fork_pidfd` calls
`reset_after_fork()` in the child, so a `ForkCellError` needs a borrow *held*
across a nested borrow of the same cell — see LESSONS: "Never hold a ForkCell
borrow across a recursive call that re-borrows".

A variant with **zero producers repo-wide** is the trivially-unreproducible
case: no script can print it, the proof is a repo-wide grep, and AGENTS.md's
`dead_code` allowance is what keeps the variant. And a dispatch catch-all is
proven at the dispatch level: `validate_intercept` produces exactly two
variants, both mapped explicitly at the `timeout` call site, so its `_ =>` arm
there is completeness padding, not a reachable error.

A `Never` whose producer is a real, user-visible failure must not stand.
`hash NAME` prints the resolved path, and that print is the first thing on the
**user's** stdout that can fail, so `hash NAME >/dev/full` is the reproducible
probe — `/dev/full` answers `ENOSPC` deterministically, no load, no timing, no
pipe. A full or closed destination is a fact about the user's environment they
can act on (§4.7), so the site owns `CmdError::HashWriteFailed` and the errno
rides in the chain as the source frame (§4.5, one `.change_context()`); the
NUL-bookkeeping `Never` one line above it stays. A `Never` is truly
unreachable only when no script can reach its producer.

The class covers the **listing** form too: the destination, not the command
form, decides, so `hash > /dev/full` answers the same variant on a non-empty
table. A `Never` whose report the caller drops is not unprintable: bash's rc 1
where fdshell is silent at rc 0 is the reproduction; the remedy propagates it
(§4.4).

The class then reaches every builtin that lists on the user's stdout, and the
whole set rides one coordinate, `CmdError::ListingWriteFailed`, whose field names
the command: `envfilter --list`, bare `local`, `ulimit` (both the `-a` list and
the single-value form), `umask`'s report site, and `set` / `set -F` / `set -o`.
Each of those was silent at rc 0 on `/dev/full` before the propagation.

Pins: the printed-words row
`tests/cli_args.rs::script_file_with_a_nul_byte_names_the_nul_and_not_an_impossible_state`
— the rc alone cannot tell these paths apart, every one of them exits 1 —
beside the in-process variant assert
`intercept/source/tests.rs::run_source_nul_byte_content_fails`, the printed
rows `tests/hash.rs::hash_name_write_failure_is_reported` and
`tests/hash.rs::hash_list_write_failure_is_reported` (the `/dev/full` write
probes), the listing-builtins rows
`tests/envvars.rs::envfilter_listing_write_failure_is_reported`,
`tests/local.rs::local_listing_write_failure_is_reported`,
`tests/ulimit.rs::ulimit_listing_write_failure_is_reported`,
`tests/ulimit.rs::ulimit_value_write_failure_is_reported`,
`tests/umask.rs::umask_write_failure_is_reported`,
`tests/set_cmd.rs::set_listing_write_failure_is_reported`,
`tests/set_cmd.rs::set_fd_listing_write_failure_is_reported` and
`tests/set_opts.rs::set_option_listing_write_failure_is_reported`, and the
printed row
`tests/signalfd.rs::signalfd_non_utf8_flag_value_names_the_argument`. Debug
builds add `at …` source frames to the report, so assert text, never a frame.

## `dispatch_builtin` exit codes belong in `Ok`, not `Err`
Exit codes (0/1/errno) are shell convention, not errors. `Ok(code)`, only
`Err(BuiltinError::Unknown)` on failure.

## `become` is a reserved keyword in Rust — rename modules
Rename `mod become` to `mod become_cmd` (file: `become_cmd.rs`). Only the
module identifier matters.

## Prefer `Result::is_ok_and()` over `map().unwrap_or(false)`
`result.is_ok_and(|v| pred(v))` vs `result.map(|v| pred(v)).unwrap_or(false)`.

## Keep execution-context counters in ShellState, not threaded parameters
A limit that must be visible to both the block executors and `$(…)` (the
`nesting` depth cap) should live in `ShellState`: a forked `$(…)` child
inherits the state copy, so the counter propagates for free. Threading a
parameter would have forced it through `substitute_arg` and its many callers.

## Clamp a `break`/`continue` count at the call site, not at the top-level handler
`loop_depth` lives in `ShellState` (the `nesting`/`eval_depth` precedent), so
a `break`/`continue` at the call site knows the loop nesting depth and can
clamp `n` to it. bash clamps silently (`break 2` in depth 1 and `break 5` in
depth 1 both exit that one loop with no warning — measured), which the
top-level handler cannot reproduce because by the time a leftover count
reaches `repl/control.rs` the loop levels are gone. Clamping at the site makes
`repl/control.rs`'s `Break(_)`/`Continue(_)` outside-loop arms unreachable
(depth 0 bails in `run_simple`), and `cargo mutants` kills all of
`repl/control.rs`'s mutants through the
`BreakOutsideLoop`/`ContinueOutsideLoop` pins (measured with the whole
`repl.rs` split of task #140, when these arms moved out of `repl.rs`), so the
dead arms are not an accepted-equivalent-mutant source. See `run_dispatch.rs`
(`n.min(&depth)`) and `loop_control.rs` (`in_loop`, `at_level` — the map a
loop level applies to a control raised inside it; task #205 renamed it from
`consume` when the loop **condition** started consuming too).

## `break`/`continue` set the exit status where the signal is raised, not where a loop consumes it
bash's `break`/`continue` are builtins, so the signal's own run succeeded and
`$?` is 0 the moment it is raised: a loop that ends via `break` reports 0, not
the status of the last command that ran (measured:
`for x in 1 2 3; do false; break; done; echo rc=$?` → bash `rc=0`, fdshell
`rc=1` before task #262). Set it at the dispatch site
(`run_dispatch/loop_ctl.rs`, beside the clamp), which is where every other
builtin sets its status (`Unset`, `Umask`, `Return n`, `finish_assignment`).
The loop-consumption sites cannot own it: the `AtLevel::Outer` propagation
path (`break 2` from a nested level, bash `rc=0` too) would need every
consuming level to re-zero, a control leaving a **function** frame is that
function's exit status and never reaches a loop site at all, and `loop_.rs`'s
`!ran_body` zeroing is the condition-false-first-test rule (adjacent to task
#164's), a different rule with a different owner. The status is only *final*
when nothing runs after the signal — a command after a `continue` in the same
iteration, or after the loop, overwrites it, exactly as bash's does. Pin the
shape with a row where the signal never runs
(`for x in 1; do false && break; done; echo rc=$?` → `rc=1` in both shells):
the zeroing belongs to the signal's run, not to the statement's parse.

## A cond-list run returns loop control — every consumer must bind it
`run_cond_list` and `run_script` return `Result<Option<LoopControl>, _>`, and
a bare `?` propagates only the error: the `Some(Break(_))`/`Some(Continue(_))`
is dropped on the floor. That is how a `break` written in a `while` condition
became an infinite loop (task #205): the loop body sites consumed the control,
while the three **condition** sites — `loop_.rs`'s condition and
`if_exec.rs`'s `if` and `elif` conditions — ran it with `?` and re-tested.
Rule: bind the `Option`. At a **loop** level map it with
`loop_control::at_level` (`Break(1)`→stop this loop, `Continue(1)`→its next
iteration, `n`→hand `n-1` outward, `Return`/`Exit`→unchanged) and treat a
condition exactly like the body — the condition runs inside the loop's own
level (`in_loop`), so consuming it there is what makes `break 2` in a nested
condition exit both loops; an early exit must return through the loop body's
`Ok(..)`, never past the `in_loop` restore (the unit pins assert `loop_depth`
is restored). At a **transparent** level (`if`, `{ …; }`, `case`, a
function-call frame, `time`) propagate the control whole and consume nothing:
clamping already happened at the call site (see
"Clamp a `break`/`continue` count at the call site"), so any level that
consumes a count it does not own loses one loop. Conditions run inside the
errexit gate (`cond/errexit.rs::gated` wraps them whole since task #491), so
`Exit` never comes out of one and the `AtLevel::Outer(Exit)` arm is defensive
— it is exercised through the body path (`set -e; while true; do false;
done`), so it is not an accepted-equivalent-mutant source. A `continue` in a
condition advances the loop to its next condition test, which is an infinite
loop in bash too (`while continue; do …; done`): never pinned, and every
integration pin of a loop condition runs under a bounded child
(`tests/loops.rs::run_bounded`, 5 s, strictly under nextest's 10 s
`slow-timeout`) so a regression panics with the script in its message instead
of hanging the suite.

## Never hold a ForkCell borrow across a recursive call that re-borrows
`nest::deeper` increments the depth, drops the borrow, runs the body (which
borrows the same cell), then re-borrows to decrement. Holding the `RefMut`
across the body would clash with the body's own borrows.

## A RefCell borrow conflict can masquerade as an unrelated domain error
`nest::deeper` bailed with `NestingTooDeep` both when the depth limit was hit
AND when `borrow_mut()` failed (a RefCell still borrowed). `substitute_args`
held a shared `cell.borrow()` across the whole arg loop, so any `$(` command
substitution inside a command arg hit `borrow_mut()`, got a borrow conflict,
and was misreported as "nesting too deep." Fix: scope the borrow to the
narrowest use (only the `$@`/`$*` branches needed `state.positional`). General
rule: when a `borrow_mut()` fallback bails with a domain error, a held borrow
elsewhere surfaces as that unrelated error and is hard to diagnose.

## `|` on disjoint bit flags produces equivalent mutants
`O_WRONLY | O_CREAT | O_TRUNC` mutates `|`→`^`, which is unkillable because
the O_* flags are disjoint single bits (`|` ≡ `^` ≡ `+` on them). Sum the
flags with `+` instead: same value, but `+`→`-`/`*` mutants change the value
and are killable by an exact-value test. See `RedirectDirection::open_flags`
and `memfd::CREATE_FLAGS` (the `MFD_CLOEXEC + MFD_ALLOW_SEALING` sum, pinned
by `create_flags_yield_a_cloexec_sealable_memfd`), and `options::DEFAULTS`
(task #596's third measured application of the same recipe: `EXPAND_ALIASES +
PROMPTVARS`, the `+`→`*` mutant killed by the existing `options/tests.rs`
rows, `+`→`-` a const-eval overflow).

The same trap sits on disjoint **value ranges**, not only flag bits, and the
sum is equally safe there: the hex-float significand `(1u64 << 52) | frac`
(`child/printf/fmt_hexfloat.rs`) has `frac` masked to the low 52 bits, and
`(h as u128) << 60 | frac60` (`child/printf/fmt_hexfloat_prec.rs`) keeps
`frac60` in the low 60 bits, so no input sets an overlapping bit and each
`|`→`^` is unkillable. Writing the composition as `+` leaves `+`→`-`/`*`/`/`
mutants that move the significand, killed by the exact `%a` rows
(`hex_float_form`, `hex_float_full_significand_is_fifteen_digits` — including
the subnormal `5e-324` row that pins the `expb == 0` arm — and
`hex_float_precision_rounds_half_to_even`).

Task #624 measured the same shape a third time, in the two UTF-8 decoders: the
accumulate step `(cp << 6) + (tail & 0x3F)` in
`safe/fdshell/src/repl/prompt/width.rs` and
`safe/fdshell/src/repl/line/keys/byte.rs` sums a shifted nibble and a masked
fraction, so it is written `+` and its `+`→`-`/`*` die on the
exact-codepoint/exact-width rows that already existed
(`repl/line/keys/tests.rs::a_four_byte_codepoint_is_one_key`,
`repl/prompt/width/tests.rs::a_combining_mark_written_as_octal_bytes_is_zero`).

## An `O_RDONLY` (== 0) flag is inert and makes a `|` flag expression unkillable
`O_RDONLY` is `0`, so `O_RDONLY | O_DIRECTORY` ≡ `O_DIRECTORY` but carries a
mutable `|`: the `|`→`^` mutant is unkillable (disjoint bits, `0 ^ X` ≡
`0 | X`) and the `|`→`&` mutant (`0 & X = 0`) still opens the same object and
passes the test. The fix is the same species as
"redundant open flags: drop them" — drop the `0` flag and keep only the
meaningful `O_DIRECTORY`. A single flag needs no operator, so there is no
equivalent mutant to chase. If two *non-zero* flags must combine, sum them
with `+` instead of `|`
(LESSONS: "`|` on disjoint bit flags produces equivalent mutants") so the
`+`→`-`/`*` mutants change the value and are killable. Task #624 applied the
rule to `safe/fdshell/src/history/file.rs`'s startup read —
`open(path, O_CLOEXEC)` names the one flag the call needs, so the retired
record's site left `--list` — and the `O_RDONLY + O_CLOEXEC` sum is gone from
the tree.

## Redundant open flags on a just-created path: drop them
In `mkdirat_exec`, the openat2 call that re-opens the just-created directory
used `(O_DIRECTORY | O_NOFOLLOW)`. Both flags are redundant: mkdirat
guarantees the path is a real directory, so the open succeeds regardless. The
`|`→`^` mutant was unkillable (disjoint bits, same value) and the `|`→`&`
mutant (flags=0) was also unkillable (open still succeeds). The fix is to pass
`0`: no flags means no redundant flags to mutate, and the code honestly
reflects that the flags have no observable effect. If the flags ever do matter
(e.g. to reject a symlink race), add them back with a test that exercises the
failure mode.

## `while cond` with an invariant condition produces equivalent mutants
In `read_paren_expr`, `while depth > 0` was always true at the loop top (depth
starts at 1 and the only path to 0 breaks immediately), so `>`→`>=` was
unkillable. A loop whose exit is fully decided by `break`/`bail!` inside the
body should be a bare `loop`; the redundant condition is both dead logic and a
mutant source. See `parse/backtick.rs`.

## Redundant boundary ±1 produces equivalent mutants
In `tokens_to_for`, `get(in_pos + 1..do_idx - 1)` adjusted bounds the
surrounding code already guaranteed: `find_preceded_by_semi` only returns a
`do` preceded by `;`, and `trim_semi` strips that `;` anyway — so the trailing
`- 1` was unkillable (`-`→`/` is identity). When a later step normalizes what
an offset excludes, drop the offset. Likewise, scanning from `in_pos` instead
of `in_pos + 1` is equivalent when the token at `in_pos` can never match the
needle. The same pattern in `tokens_to_loop` (`done_idx - 1` on the body
slice) was worse: `done` is *not* guaranteed to be `;`-preceded, so the offset
silently dropped the last body token in `while …; do cmd arg done`. Dropping
it fixed a real off-by-one, not just the mutant.

Same mechanism at **loop** granularity, task #327: `parse/wait_block/arm.rs`'s
leading-`;` skip loop carried a `pos < done_idx` bound, and `<`→`<=` was
unkillable. `tokens[done_idx]` is the block's `done` keyword —
`block_tail::closer_index` returns the **last** token the closer rule matches,
bare `done` or the redirection-glued `done>f` — so the extra probe can never
match the `;` needle, and `pos ≤ done_idx` is guaranteed by the callers
(`tokens_to_wait` starts at 1; `case_clause::extract::body` resumes at the
`;;` pair's end, at most `done_idx`, or at `done_idx`). Fix: drop the bound —
`.get(pos)` + `is_some_and` already stop the walk at the closer and past the
slice end, and the `pos >= done_idx` bail keeps the "only `;`s remain"
contract. The bail's own `>=` is **not** redundant, and is pinned: with `>` a
`;`-only tail before `done` is searched for a `)` and bails
`WaitMissingCloseParen`; all four rows of `parse/wait_block/tests.rs` (arm
ending exactly at `done`, `;`-only tail, leading-`;` run, a call starting on
the closer) fail under that mutation, measured by hand.

Task #248 measured the same shield on a text walk's end bound:
`scan/heredoc/line.rs::line_end_after`'s `while i < line.len()` head carried a
`<`→`<=` family no test can kill — the extra iteration at `i == len` is inert
(`line.get(len)` is `None`, and `ScanState::advance` returns `len + 1` in every
state, so the mutant terminates and answers `line.len()` identically). The
bound is load-bearing here (it ends the walk), so the fix is not a drop: the
walk ends through the line's own `get` — `while let Some(&b) = line.get(i)`
leaves no comparison operator at the head (CATCHING_MUTANTS rules 18/22; the
shape `next_boundary` and `depth_delta` already use) — and the newline `==`
mutant stays killable on the existing `line_end_after_*` rows.

## A conjunct mirroring the callee's own gate is measured only from the side where that gate passes
`parse/time_block.rs::inner_text` decides the timed text with
`!word_quoted(word, start, end) && keyword_delta(…).is_some_and(|d| d > 0)`.
The `delete !` mutant survived a 70-file sweep because every row that "covers"
it is a **quoted** row: `word_quoted` is true exactly when the word's raw span
is longer than its text, i.e. when the span carries a quote byte, and
`keywords::keyword_kind` opens with that very rule (`quoted_word` scans the
raw run back to a word break) — so on a quoted row the delta conjunct is
already `false` under **both** builds. Measured by hand: the whole `fdshell`
package suite is green under the mutation, `time "while" false; do :; done␠␠`
included.

The gate's twin is measured from the other side of the gate, by an
**unquoted** opener with bytes behind its last token: a block's timed text is
the segment text behind the prefix (`while … done`, `{ …; } > out`), so
`time while false; do echo x; done␠␠` keeps the trailing whitespace, and the
mutation shrinks **every** block to the token range.
`parse::time_block::tests::block_opener_inner_span_owns_the_bytes_behind_the_last_token`
pins the exact bytes for `while`/`if`/`case`/`{` and kills the mutation
(measured, one rebuild + 6 s). Two corollaries from the same measurement: an
escaped opener (`\{`, `\if`) is not even a `word_quoted` word — the tokenizer
keeps the backslash in the token's **text**, so span and text have equal
length — so
`parse::time_block::tests::escaped_block_keyword_inner_takes_the_token_span`
is a documentation pin of the command-word behavior and decides nothing about
the `!`; and the surface row
`tests/time.rs::heredoc_body_of_a_timed_block_statement_stays_inside` stays
green under the mutation, because a here-doc body reaches the inner text
through the body-region layer, not through the span length — a bash-parity
pin, not a kill pin. Rule: when a guard conjunct restates a rule the callee
already applies, the kill rows are the inputs on which the callee's rule
**passes**; rows that exercise the callee's rule measure the callee, not the
conjunct.

## `cargo mutants` gates here: the full-suite sweep costs a relink per mutant, and one harness-sensitive e2e row can make the baseline red
Two mechanics measured (task #327); both are about the **gate**, not about the
code.

1. **Cost.** A mutation inside `safe/fdshell/src` relinks every
integration-test binary (each one links the `fdshell` lib — visible in the
`rustc --extern fdshell=…rlib` lines), so in a scratch copy a mutant costs ~55
s build + 6 s test: ≈6 min per mutant, and a 4-file scope (73 mutants) is
hours. `cargo mutants --in-place` reuses a warm `target/`: the same mutant is
16 s build + 6 s test, the unmutated baseline builds in 0 s, and a 24-mutant
file finishes in 9 min. In-place is serial (`--in-place` refuses `--jobs`),
which is the honest setting anyway: the `-j4` sweep on a loaded host returns
false kills *and* false misses (the flaky-test entry above), so a parallel
run's split is only a hypothesis to re-verify by hand.
2. **Baseline.** `cargo mutants` runs the suite on the **unmutated** tree
first and aborts with
`cargo test failed in an unmutated tree, so no mutants were tested` if any
single test fails, so
**one harness-sensitive e2e row blocks every mutation sweep in the repo**
(`safe/fdshell/tests/redirect.rs`'s two harness-sensitive rows are now
harness-safe and the baseline is green with **no `-E` exclusion**: the
`cat <&{,3}` row asserted `fd 3 is not open` — a jobserver-inherited fd 3 made
it live, and task #460 made it harness-safe by routing it through the
`run_fd3_closed` spawn, so
`-E 'not test(brace_expanded_redirect_operand_parity_rows)'` is no longer
needed; the `/dev/fd/7` row of `dev_fd_target_is_canonical_digits_only`
asserted fd 7 is closed — a harness-inherited jobserver fd 7 made the magic
open succeed, and task #539 routed it through the `run_fd_closed` fd-7-closed
spawn). Nextest also stops at the first failure by default, so the command
needs `-- --no-fail-fast`. Corollary for test authors: an e2e row that asserts
a **process state** (an fd's openness, a pipe count, a wall-clock budget) must
be harness-safe, because the sweep is the only place its determinism gets
tested at scale.

## A block-keyword scan seed must measure the keyword, not the prefix
**The premise is "the length measures the keyword".** Score `kw_len` on the
*prefix-stripped* word: with a `time [-p]` prefix in front of the keyword,
testing `starts_with` on the raw run sends `if`/`for` down the 5-char `else`
branch, so the scan starts 3 bytes *past* the keyword and skips the head of
the condition. There the equivalence breaks — a nested keyword lives there:
`time for fi in 1; do echo $fi; done` scanned the seed after the nested `fi`
and closed the block at `done` (the unprefixed form closes at the nested
`fi`). `segment/block/keyword/tests.rs` pins the prefixed scan to end exactly
where the unprefixed one does (`+ time_prefix_len`), which makes the seed
measurable.

## A tilde-prefix scan is killable at the slash and at the word end (task #513)

fdshell has no password database, so `substitute/tilde.rs`'s arm expands only
a `~` followed by `/` or the end of the word, and pushes `~` **literally** for
every other `~x…` — byte for byte the text a suppressed prefix produces, with
the same mask bit and no provenance span. Task #281's `prefix_quoted` inherits
that split, measured with `cargo mutants`-style hand mutations on the full
suite:

- **Killable (the arm can change its mind):** the prefix check itself
(deleting it is the old bug),
  the **inclusive** `/` bound (`0..=end` → `0..end`: kills `~"/*"`), scanning
the whole word instead
  of stopping at the first `/` (`0..=end` → `0..bytes.len()`: kills `~/"x"`,
i.e. a quote *after* the
  slash), the short-mask padding `unwrap_or(false)` → `unwrap_or(true)` (kills
bare `~`), and `any` →
  `all` (kills `~"/*"`, whose `~` bit is `false`).
- **Resolved by task #569 (the accepted rows are measured now, not argued):**
the
  quoted-character **inside a `~user` prefix** (`~ro"ot"/x`) is pinned at
helper
  level by the unit rows in `substitute/tilde/tests.rs` — each row feeds the
  guard the text the program rejects and asserts the guard's own answer
  (rule 19), so `== → !=` on the slash, the disjunction's `|| → &&` and
  `<= → >` fail on it; the file gained the mutants map naming those rows plus
  the `env_assign`/`loops`/`quotes` e2e rows. The backslash branch is gone
from
  `prefix_quoted` ("deliberately not consulted"), so the `\X` half of the old
  claim has no site. Read `~"a"/x`, `~a"b"/x` and `~\/x` as documentation pins
  of the agreement, not as kill pins.
- **Resolved by task #513:** the no-slash fallback `position(...) → None`,
written
  `unwrap_or(bytes.len())` → `unwrap_or(0)` — the old
"whole suite green under it" proof is stale.
  Applying it on the current tree fails 20 rows (reproduced twice), killed by
the task #321 pinned:
  `substitute/tests.rs::quoted_tilde_prefix_stays_literal` plus the
`env_assign`/`loops`/`quotes`
  e2e rows. The source stays as written; the mutant is killable.
- **Task #321's span check is killable the same way:** deleting
`spans.iter().any(...)` is the bug
   (`~""` expands), the exclusive bound `1..=end` is killed by the `""~/x` row
(bash keeps it literal,
   so index 0 is in the prefix), the inclusive `i <= end` by `~/""` and
`~/x""` (the pair sits after the
   prefix's end and bash expands), and a whole-word span scan by `~/""`.
Resolved by task #513: the
   recording gate that accepted `span_open ==` → `<=` (equivalent because
`cur` only grows after a pair
   opens, so `<=` answered like `==` — re-proven by hand on the current tree)
is now written
   `matches!(cur.len().cmp(&span_open), core::cmp::Ordering::Equal)` — no
operator site, so the family
   is gone from `--list` (rules 3/22/24). The exact-list rows of
   `parse/token/tests.rs::empty_quote_pairs_record_their_closing_index` keep
both sides of the
   predicate pinned.

## Re-deriving an already-set flag is dead code with equivalent mutants
In `depth_delta` (quote-aware block scan in `comment.rs`), a per-char
`frag_quoted |= in_quote || in_backtick || depth > 0;` could never change the
result: a fragment that contains any quote, backtick, or paren byte can never
*exactly* match a keyword, so only the run-start state (caller
mid-quote/mid-backtick) can taint a keyword-shaped fragment, and that is
covered by the `frag_quoted` initialization. The dead line carried four
replacement mutants of its own and masked the initialization's `||`→`&&`
mutant (the tail re-tainted after the broken init). Drop the redundant
derivation instead of chasing tests; the init is killable by a unit test that
calls `scan_block` with `in_quote = true` and a closer inside the open quote.
Same species: a delegating `Iterator::size_hint` override (`Counting` in
`substitute/mask.rs`) is unobservable because no consumer consults the hint —
six replacement mutants all survived; removing the override removed the
source.

The `time_prefix_len`/`one_prefix_len` pair is the same species in *length*
form: `one_prefix_len` returned `4 + ws`/`6 + ws + ws2` (it had already
consumed the whitespace closing the prefix) and the caller's loop added its
own whitespace step on top of it, a term that was always 0. The dead step
masked the `4 + ws` mutants (`* ws` was rescued by the outer `+= ws`). Fix:
the helper returns the prefix's own length and the loop owns the closing
whitespace, so every term is load-bearing. Two more rules came out of it:
derive the shared word lengths from the matched bytes
(`const TIME_LEN: usize = b"time".len();`) so there is no integer literal for
`cargo mutants` to move, and pin each whitespace term with an exact length
(`time \t-p  ls` → 10).

## A run scanner's quote/backtick/`$( )` arms are killable only from a direct `depth_delta` pin
Task #308 cleared six survivors in `comment/depth_delta.rs`: the two `&&` of
`bare = !quotes.double && !quotes.single && !in_backtick`, the `!` of each
quote toggle (`quotes.single = !quotes.single`,
`quotes.double = !quotes.double`), the `$(` arm's second `&&`, and the
backtick arm's `bare != in_backtick`. Every scan-level shape the suite had for
these arms is *blind* to them, because it puts the closer in **argument**
position (`echo 'q' done`, `if a; then echo $(echo for); fi`): task #236's
command-position rule scores a closer behind a command word `0` under **both**
builds, so what the arm decides never reaches an assertion.

The kill lever is the run's own state, reachable only from a direct
`depth_delta` call: seed `quotes`/`in_backtick` (that is what sets
`frag_quoted` at the run start) and put the closer in command position
**behind a split**. A *quoted* fragment is skipped at a split **without**
calling `word_step`, and `word_step` is the only thing that moves `place`, so
`place` stays at the run's seed (`Place::Command`) and the word behind the
split scores. Pinned that way:
`comment/tests.rs::a_quoted_run_start_keeps_a_later_word_out_of_the_score`
(both `bare` `&&`, through the run-start flag skipping the run's first
fragment), `a_quoted_run_exits_its_scope_at_the_closer_byte` (the `"` toggle,
the `'` toggle — since task #519 the arm is symmetric and its run exits its
scope at the closing byte like the other two — and the backtick arm's `!=`),
`a_glued_open_paren_is_word_data_not_a_substitution` (the `$(` arm's `&&`,
with `$(fi` as the measured non-kill control). All six measured by hand in a
scratch worktree, `-1`/`+1` against the pinned `0`/`-1`.
`a_span_opened_in_a_run_swallows_the_closer_behind_it` and
`span_opened_in_a_run_keeps_the_closer_from_scoring` keep their values but no
longer kill the `'` toggle (the kill is the closing-byte test's, task #519):
they are documentation pins of the word rule — a completed quoted word is word
data (scored `0` by the word gate) and puts the closer behind it in argument
position, which is bash's own reason.

Two mechanics from the same measurement. (1) Measure the row values on the
**clean** tree before writing them into a doc comment: the plan's trace of
`'a fi' done` under the dropped `'` toggle was `-2`, the measured value is
`-1` — every fragment before a split carries a quote byte, so it is skipped
and only the run's tail fragment is scored. (2) A byte-string row table must
bind each row's text as `let raw: &[u8] = b"…";` — an array literal of
`&[u8; N]` rows with different `N` does not compile.

The same lever reaches the **substitution-depth counter** that decides which
spaces split the run. Its two guards are `comment/depth_delta.rs:126`'s
`$(`-detection (`raw.get(i + 1) == Some(&b'(')`: the `i + 1` offset and the
`==`) and `:129`'s nested-paren (`b == b'(' && depth > 0`: the `==` and the
`>`) — four mutants, two per guard. The split arm reads the counter, and a
split is what moves `place`, so a mutant of these
arms reaches an assertion **only** through a row that shows the counter's
answer, never through a row that shows a fragment's content. The substitution
seeds itself, which is cheaper than the `quotes`/`in_backtick` seeding above:
a `$( … )` fragment ends with `)`, and `keywords/position.rs::after` restarts
command position behind a `)`-ending word, so the word written after it scores
with no seeded state.

Rows of
`comment/tests.rs::substitution_depth_gates_which_spaces_split_the_run`,
measured on the clean tree: `$( a ) if` = `+1`, `$( ( ) if` = `0`,
`$( a ) $x b&&if` = `0`. Measured under each mutant, in the same row order:

* nested-paren `==`→`!=`: `0 / 0 / 1` — **row 0** kills it (every byte inside
raises the depth, so the depth never returns to `0`, the run stays one
fragment and the `if` is never scored).
* nested-paren `depth > 0`→`depth < 0`: `1 / 1 / 0` — **row 1** kills it (the
arm never fires, the first `)` closes the substitution, the space behind it
splits at depth `0`, and the `if` scores `+1`).
* `$(`-detection `i + 1`→`i * 1`: `1 / 1 / 0` — **row 1** kills it (no
substitution opens at all, every space splits, and the `(`/`)` fragments
restart command position, so the `if` scores `+1`).
* `$(`-detection `==`→`!=`: `1 / 1 / 1` — **rows 1 and 2** kill it (the guard
inverts, so a bare `$` opens the depth: in row 2 the run never splits and the
glued payload `b&&if` is scored at the substitution's command position; in row
1 the real `$(` stops opening one, and the splits make the `if` scorable).

Row 0 is **not** the killer of the `$(`-detection offset mutant, and that is
the transferable rule: a row whose score is the same under both builds kills
nothing. `$( a ) if` degrades to the fragments `$(`, `a`, `)` under it, and
the `)`-ending fragment restarts command position, so the `if` keeps scoring
its clean `+1`. Measure the whole row table under the mutation before naming a
killer row, and prefer the row whose clean score *depends* on the depth.

## Cap test memory with a nextest wrapper script, not shell `ulimit`
`ulimit -v` in the shell caps cargo/rustc too, which need more VA than the
tests. Nextest wrapper scripts (`.config/nextest.toml` with `experimental =
["wrapper-scripts"]`) wrap only each test binary: `prlimit --as=134217728 --`.
An allocation blow-up (infinite-allocation mutants under cargo-mutants) then
aborts that one test instead of tripping the host OOM killer, which was
killing unrelated processes and corrupting whole mutant runs. The cap must
stay above legitimate peak VA (this suite peaks well under 128MB). Nix builds
need `util-linux` in `nativeBuildInputs` — stdenv has no `prlimit`, and its
absence fails every test with exec ENOENT.

## Test fork-children must `sys::exit`, not `std::process::exit`
`std::process::exit` runs atexit handlers, which flush Rust stdio by taking
its mutex. If the fork happened while another thread (the libtest main thread
writing progress) held that mutex, the child inherits it locked and deadlocks
in `exit` on the futex — the parent's `wait_pidfd` then blocks forever.
Symptom: one random fork-based test times out, passes in isolation, different
victims each run. Fix: exit test fork-children with `sys::exit` (raw `_exit`,
skips atexit) — already required for production fork-children in
`pipeline.rs`. Remaining caveat: running one test binary with
`--test-threads>1` still races on other process-wide state (env, cwd); nextest
avoids this by running each test in its own process.

## A forked test child swallows its own panics unless you `catch_unwind` them
A test helper that does `fork()` then runs the assertions in the child and
exits 0 on the way out is silently wrong when an assertion panics: the child
is a full copy of the process *including the running libtest harness*, whose
per-test `catch_unwind` boundary catches the unwind, so the child still exits
0 and the parent's `wait_pidfd` sees `Exited(0)` — the failure is masked and
the test reports green (mutation testing surfaced this: a ready-fd arm test
passed with the readiness mask zeroed, because the "release on nonzero exit"
expectation happened to match the child's error exit). Fix: in the child, wrap
the body in `std::panic::catch_unwind(AssertUnwindSafe(f))` and `sys::exit` a
sentinel on panic; the parent re-panics on any nonzero status. Never rely on
"a panicking child exits nonzero" — a forked harness will catch it.

## Ignoring `close()` errors masks over-counted `SCM_RIGHTS` fds in `recv_fd`
`recv_fd` computes `nfds = (cmsg_len - sizeof(cmsghdr)) / sizeof(i32)` and
closes every fd after the first. The `/`→`*` mutant over-counts (1 fd → 16)
and `close()`s adjacent stack bytes. With the `close()` return ignored, the
invalid fds only yield discarded EBADFs and the first (real) fd is kept either
way — no observable difference, unkillable. Propagating the error
(`.change_context(RecvFdError::Never)`, per §4.4 discarding errors is
forbidden) turns the first EBADF into a returned `Never` and the existing
success-path test kills the mutant. Kernel-delivered fds always close cleanly,
so the check costs nothing on the happy path.

## `recv_fd` cmsg-type guard `&&`→`||` is equivalent — compare tuples instead
The `else if level == SOL_SOCKET && ctype == SCM_CREDENTIALS` branch is only
reached by cmsgs the kernel sends on a Unix socket, and the kernel delivers
only `SOL_SOCKET` `SCM_RIGHTS`/`SCM_CREDENTIALS` there: verified empirically
that `SO_TIMESTAMP`/`SO_TIMESTAMPNS` append nothing on AF_UNIX streams,
sender-side cmsgs of other `SOL_SOCKET` types are rejected with `EINVAL` at
`sendmsg`, and cmsgs of other levels are silently dropped, never delivered.
The mutant was genuinely unkillable — so, as with disjoint flag `|`→`+`,
remove the equivalence source: compare tuples, `(level, ctype) == (SOL_SOCKET,
SCM_RIGHTS)`. The `==`→`!=` mutants that replaces it with are killable by the
existing `NoFd`/`PidMismatch` tests.

## Test `argv[0]`-keyed behavior (busybox mode) by re-execing `/proc/self/exe`
To exercise a code path keyed on the invocation name — e.g. busybox-style
builtin dispatch — re-exec the running binary under a different name without
creating a symlink:
`builtin openat2 --flags O_RDONLY /proc/self/exe %>%exe; builtin exec_fd %exe <name> [args]`.
`exec_fd` sets `argv[0]` to `<name>`, so the re-exec'd process behaves as that
builtin. A plain symlink named `<name>` also works and, because `argv[0]`
carries the full path, additionally exercises the last-`/` basename split.

## Pre-writing more than 4 KiB into a fresh pipe can deadlock under system pipe-page pressure
`test_read_line_from_fd_multi_chunk` wrote 8192 B + `\n` before any reader
existed. Linux shrinks new pipes when the system exhausts
`fs.pipe-user-pages-soft` (observed: other processes holding thousands of
pipes shrank new ones to 8192 B), so the second write blocked forever in
`anon_pipe_write` — a random-environment hang that looked like a mutant-test
failure. Rule: a test that pre-fills a pipe must fit within the minimum
guaranteed capacity (4096 B), or the writer must run in a forked child that
blocks on `write` while the parent reads. The forked-writer form keeps
payloads arbitrarily large.

## Positional parameters: the deque is `$1..$N`, and `$0` is a separate parameter

`state.positional` holds **only** `$1..$N` (0-based storage, so `get(idx - 1)`
is `$idx`), and `$0` lives in `state.program_name`, which `set --`, function
calls, `source` and `shift` never touch. The entanglement that earned this
entry: the deque used to be the `$1..` store *and* the pseudo-`$0` slot, so
`set -- a b c` made `$1` = `b`, and a function call that pushed its name at
index 0 leaked it into `$0`, `$#`, `$@` and `$*`. The old index map was
bash-correct *only* in CLI mode, where a pseudo-`$0` sat at index 0 — so
fixing the index map without dropping the function-name push breaks function
`$1`, and fixing the push alone turns functions into the off-by-one case; the
two must land in one task.

Measured bash facts that fix the seeds (do not "fix" them toward a 0-based
deque): in **every** CLI mode bash's `$0` is argv[0] and
`set --`/functions/`source` never rebind it, so fdshell's existing 1-based
parameter numbering *is* bash's argv semantics — the CLI seeds must not be
re-based. `-c` mode is the sharp edge: `bash -c 'echo $0' a b` prints `a`, the
**first extra argument** (argv[1]), because bash re-bases the extras to
`$0..`; fdshell keeps them as `$1..` and pins `$0` to the invocation name
(accepted divergence, README), which is what keeps the `CliArgument(i)` traces
and `explain`'s `argv[i]` phrasing stable. Script mode seeds `$0` by popping
the path off the deque in `main.rs`, and the pop is keyed on `Origin::File`,
so `--fd N` (no path word) must not pop.

**Superseded claims, stated so they cannot contradict the code:**
"keep `set --` and `source` consistent by having both replace the whole deque"
is dead — the consistency rule is "both rebind `$1..` and leave `$0` alone". A
superseded lesson is rewritten in place (task #134), never left beside the
code it no longer describes.

## The splice word's length **is** the word path's name-run cap

To reuse the word expansion path for a construct whose own syntax already says
where the reference ends, hand it a word of exactly that length and an
all-`Unquoted` mask: `substitute/arg/arms.rs` caps a name arm at
`region_len(mask, idx) - 1`, so the cap is the word, not a parameter you pass.
The arithmetic pre-expansion pass's unbraced `$1` is the case that earned the
entry (task #517): the body byte after `$1` is often another digit, and a word
built from the whole digit run would read `$10` as positional 10 — bash reads
`${1}` then a literal `0`. A **two-byte** `$` + trigger word makes the cap 1,
which is what produces bash's `30` and keeps `$0..$9` the only unbraced
positionals. The same move is what makes `${…}` regions, `$*`/`$@` and the
`set -u` report free: they are the word path's, so no arithmetic code re-states
the join or the nounset rule.

Pins:
`safe/fdshell/src/arith/tests.rs::arith_unbraced_specials_splice_like_the_word_path`,
`safe/fdshell/tests/arith.rs::arith_unbraced_specials_match_bash_on_every_surface`.

## Non-raw string literals in escape-handling tests pre-interpret the escapes under test
Testing `printf` backslash escapes with `"a\nb"` fed the test *real* control
bytes — rustc interpreted the escapes — so only the unknown-escape path
(literal backslash-d) ever executed and seven `match` arms in `emit_escape`
had zero coverage (mutants unkillable). Use raw strings (`r"\n"`) when the
input must contain literal backslash sequences.

## A text-replacement drift counter must be signed when replacements can shrink
`alias_expand` tracked the byte-offset drift between original token spans and
the edited line as `usize`, doing `*delta += value.len() - (e - s)`. A value
shorter than the word it replaces (or an empty alias) underflows `usize` — a
debug panic (SIGABRT) and, in release, a wrapped offset that mispositions
every later replacement. The drift is a *net length change* and is
legitimately negative, so it must be an `isize`. For the
out-of-range/invariant path, cast the offset with `s as usize` and let the
`Option`-returning `get(..)` bounds-check it: a negative `isize` wraps to a
huge index that `get()` rejects with `None`, which maps to a `Never` — no
`try_from`, no panic.

## A match guard that re-peeks the scrutinee is always self-referential
`dollar_subst` matched on `peek.peek()` and guarded the `$_` arm with
`!name_continues(peek.peek())` — the guard re-peeks the SAME item (`_`
itself), so it always saw a name-continuation and the arm was dead code.
Peekable has no two-item lookahead: to branch on "the byte after `_`", consume
`_` first (or fold the special case into the shared name path, as done now).
Mutation testing found it: guard→false mutants were equivalent because the arm
never executed.

## A memfd passed via SCM_RIGHTS shares its file offset with the sender
The child wrote the `$_` word into a memfd (offset left at EOF) and sent the
fd to the parent; the parent's first `read` returned 0 bytes — the offset is
shared through the open file description, so the reader starts at EOF. The
receiver must `lseek(fd, 0, SEEK_SET)` before reading. Any string-via-memfd
channel needs the same seek.

The rule is the open file description's, not SCM_RIGHTS': a plain `dup` shares
the offset the same way, so in a test the **first** reader of a handed or
dup'ed directory fd owns its entry set and the second finds the offset at the
end (measured: an empty read).

Pins:
`safe/fdshell/tests/fdcontract.rs::the_glued_dirfd_spelling_arrives_verbatim_and_answers_the_same`.

## Shadowing a Ref guard does not drop it — scope it in a block
`let state = cell.borrow(); …use…; let mut state = cell.borrow_mut()…` failed
at runtime with "cannot borrow mutably – shared borrows are active": the
shadowed `Ref` guard lives until the end of the enclosing scope, not until the
shadowing binding. Compile-time borrow checking doesn't catch this (separate
`Ref`/`RefMut` types), so it survives review and clippy. Wrap the
shared-borrow section in a `{ … }` block before the mutable re-borrow (see
`run_set_xtrace`).

## Test tty-gated behavior from safe-crate integration tests via `script`
`safe/fdshell` has no `libc` dev-dep (safe crates forbid unsafe), so a pty
can't be opened in its tests. To exercise code gated on stdin being a
terminal, spawn the binary under util-linux `script -qec <bin> /dev/null` with
piped stdin — `script` attaches a pty and forwards the pipe into it, making
`isatty(0)` true. util-linux is already a test-environment requirement (the
nextest wrapper's `prlimit`), so this costs nothing. The REPL's tty-default
`ignoreeof` (`|=`→`&=` mutant) was unkillable by any piped-stdin test — only
the `script`-wrapped test reaches that branch. Closing the test's own stdin
**does** deliver a pty EOF (the shell prints the hint, then blocks in `read`),
so EOF-driven tty arms are pinnable this way; structure them
*wait for the row's bounded event (`try_wait` for the exit, `poll`-readiness for the hint) → `kill` → drain*
(`wait_with_output`), **never** a stdout read loop — after the hint a pty with
closed stdin delivers nothing, so a blocking `read` hangs until nextest's 10 s
slow-timeout ends the test; reads are issued only when `poll` reports
readiness and stop at the hint, and the event window is bounded (5 s, strictly
under the slow-timeout) because a wall-clock sleep instead of an event is
load-flaky — see
LESSONS: "A mutant "caught" by a flaky test is a false kill — re-run the gate honestly after fixing the test"
(a spin regression is still caught, by the hint-count assertion: the pty's
writer blocks on a full pipe); and pty output carries `\r\n` plus the echoed
input, so assert with `contains` / `matches(..).count()`, never exact stdout
equality. `safe/fdshell/tests/ignoreeof.rs::run_tty` is the converted shape
(task #444); its sibling `safe/fdshell/tests/repl.rs::run_tty` is task #538's.
The general testability rule behind it: caching a syscall's answer in
`ShellState` (`interactive`, seeded once where the syscall already ran) moves
the branch from *syscall time* into **data** a unit test reaches in-process,
and stops repeating the syscall — fd 0 can be re-pointed by `exec 0<file`, so
the answer is not even stable.

Prompt pins split the same way: a pty row's counts are deterministic only for
what lands **before** its bounded event, so a row whose pin is a prompt count
ends with `exit` (the exit is the event), while an EOF row — the tty's
`ignoreeof` keeps the loop reading past the event — pins `contains` plus the
event and nothing past it (`safe/fdshell/tests/repl.rs::tally`,
`safe/fdshell/tests/repl.rs::assert_buffered_until_eof`, task #615).

A pty harness **paces its write at the first prompt** (task #643): the bytes
it writes must land under the mode the row is about, and an unpaced write
lands in the startup one — the kernel then echoes the input as well as the
editor does, and every tally in the file is off by one echo. The wait is the
event (the first output the child draws), never a sleep, and what it reads
belongs to the observed stream. The consequence: how many EOFs the harness's
close of the pty's stdin delivers to a reader the session has put in raw mode
is **host state** — one pty answers the close, another only the Ctrl+`D` byte
written first, and a byte that lands in the startup mode is eaten by the
cooked line discipline and generates an EOF of its own — so a pty row whose
event is the `ignoreeof` hint pins the hint as a **lower bound** plus the
alive flag, never an exact count
(`safe/fdshell/tests/ignoreeof.rs::eof_on_terminal_keeps_shell_alive`). A
non-interactive shell drops `PS1` from its child's environment, so a row that
pins an **inherited** variable sets it after the shell:
`safe/fdshell/tests/repl.rs::an_inherited_env_value_reaches_the_prompt` runs
`script -qec "env PS1=… <bin>"`, because `script` may run the command through
a shell and the direct-exec form then measures the shell's own startup
environment.

A pty row **pins only the sizes the row itself sets**: `stty rows N cols M` is
absolute, while a fresh pty's `TIOCGWINSZ` answers `0x0` — host state, never a
baseline
(LESSONS: "A pty's termios baseline is host state, so pins are deltas against a snapshot").
`safe/fdshell/tests/winsize.rs` (task #646) is the shape: every row sets its
own size first and pins only what runs after it, so two rows that differ by
one option differ by nothing else, and the seed row is the single row allowed
to pin a default. A pty row that pins through an option can also move the
`DEFAULTS` assertion — adding a table row shifts that exact-value pin, the one
in `options/tests.rs` at `promptvars_is_on_by_default_and_shopt_turns_it_off`
— so run the in-process option rows before the pty ones.

A pty at the prompt is **not** canonical any more (task #643): the session
holds it in raw mode for the length of the prompt, the kernel's echo is off,
and a typed Tab is the editor's completion key — so `echo a<tab>b` runs as
`echo ab` and the row that used to pin the canonical boundary is now
`safe/fdshell/tests/repl.rs::a_typed_tab_on_a_prompt_pty_is_the_completion_key`
(task #647, #643); the canonical shape — the kernel expanding the Tab so the
printed line reads `a b` — is what the path looks like with no editor on it at
all, off a terminal.

`script -qec CMD` runs `CMD` **through the user's `$SHELL`** (task #636) — the
quoted `script -qec "env NAME=… <bin>"` form above is a shell command line, so
the direct form's `env` measures that shell's own startup environment, and a
value carrying an `ESC` byte has no business on a command line at all. What a
row cannot say on the command line goes through the harness's own environment
— `Command::env` / `env_remove` on the `script` child — and reaches the
program as a name the shell ships. `safe/fdshell/tests/starship_pty.rs` is the
shape (task #636);
`safe/fdshell/tests/repl.rs::an_inherited_env_value_reaches_the_prompt` is the
`env`-form half.

**The harness's child is not a session leader, and an interactive shell ignores `SIGTTOU`**
(task #18): that `$SHELL` is the session leader and the pty's leading group,
so the row's program starts *inside another session* — `TIOCSCTTY` answers
`EPERM`, and it can hold the terminal as its foreground group but can never
own it. That is enough for both `tcsetpgrp` calls of a hand-over **and** its
reclaim: the reclaim is policed with `SIGTTOU`, and from a group that no
longer holds the terminal the call answers `0` when that signal is
**ignored or blocked** and stops the caller when the disposition is default
(measured with a C probe of the exact harness shape). bash's `SigIgn` carries
`SIGTSTP`, `SIGTTIN` and `SIGTTOU` — read from `/proc/<bash>/status` while a
foreground job runs, in both shapes — so it needs no handler and no
stop/continue dance: the disposition is what makes the reclaim legal. fdshell
takes the same disposition in
`safe/fdshell/src/job_control.rs::take_the_group`, before its startup
`tcsetpgrp`, so a shell that starts in the background is not stopped by its
own call. Every pty row of `safe/fdshell/tests/job_control.rs` runs under it.

A pty **merges the output streams**, so a row that pins *which stream* a line
belongs to redirects one of them inside the `script` command line —
`script -qec "<bin> 2>errfile" /dev/null` — and judges the file and the pty
stream separately; the file is named after the row, so the rows stay
parallel-safe (task #679:
`safe/fdshell/tests/job_control.rs::the_status_message_is_stderr_and_the_listing_is_stdout`).
The prompt itself is the shell's stdout, so a channel pin says which side each
line is expected on, and a row that expects nothing on a stream says so with
an empty read.

## The parent-side `setpgid` is the racy one, so a group read back from `/proc` is a probabilistic pin (task #18)

The shape the plan chose —
"the parent sets the group after the fork, because the child could `exec()` before a child-side call"
— is exactly what the kernel refuses: `setpgid(2)` answers **`EACCES`** when
the target child has already exec'd. So the call is race-free against nothing;
a job whose first process exec's, reports and exits inside the fork's own
window keeps the group it was born into, and a loaded host — a coverage build,
a parallel suite — lets the child win that window. Measured on this host: one
loss in 25 quiet runs of
`safe/fdshell/tests/job_control.rs::a_command_substitution_owns_its_group` and
one in the pinned sandbox's coverage run, both on the same assertion (the
report naming the shell's own group).

Rule: the **decision** (which run owns which group) belongs in-process where a
deterministic pin reaches it (`safe/fdshell/src/job_control.rs`, pinned by its
own `tests.rs`), and the pty rows that read a group back from `/proc` are
**probabilistic** pins on the outcome — so they retry their own input a
bounded number of times through the file's shared helper, the shape
LESSONS: "e2e tests that assert `rc == errno` must *retry* the load-dependent errnos, never skip them"
prescribes, and they must keep failing when no attempt wins (a shell that
stopped giving groups loses every attempt, so the retry buys no false green).
Do not widen the window with a sleep: the rows were measured against bash at
their exact inputs, and a sleep inside a row is the thing
LESSONS: "A mutant "caught" by a flaky test is a false kill — re-run the gate honestly after fixing the test"
refuses as an event.

## `cargo mutants` runs only the mutated package's own tests unless `--test-workspace true`
By default cargo-mutants runs only the test targets of the package being
mutated. This repo's `unsafe/sys` wrappers are exercised mostly through
`safe/fdshell` / `safe/builtins` tests, so a mutation in a sys function no
`unsafe/sys/tests/` test covers is reported MISSED even when an fdshell test
would kill it — and the fdshell test binary is not rebuilt for a sys mutation
(symptom: the sys mutant's line shows `0s test` while an fdshell-only mutant
shows `~2s test`). Two fixes: pass `--test-workspace true` (slower — every
mutant runs the whole ~1800-test suite), or give each sys wrapper its own
integration test in `unsafe/sys/tests/` (preferred — keeps per-crate runs fast
and tests the wrapper at its own layer). The latter is the convention; e.g.
`unsafe/sys/tests/{access,tty,pipe}.rs` cover the `test` builtin's sys side.
When a tty is an *fd var* rather than stdin, `sys::pty::openpty()` (returns
CLOEXEC `LocalFd`s) is cleaner than the `script` wrapper above: register the
slave as an fd var and drive it through the normal `%var` path.

## `cargo clippy` (no `--all-targets`) skips the lib test target; CI lints it
Plain `cargo clippy -- -D warnings` does not lint `#[cfg(test)]` code, so a
`suspicious_open_options` / `needless_borrows_for_generic_args` in a
`tests.rs` passes locally but fails `nix flake check --build-all` (which runs
`cargo clippy --all-targets`). Lint test files like source: run
`cargo clippy --all-targets -- -D warnings`. `open`/`openat2` take `P:
AsRef<CStr>`, so pass `cstr(&p)` by value — `&cstr(&p)` trips
`needless_borrows_for_generic_args`.

<!-- Trimmed — covered by STYLE.md §2-7:
- "or" in Display → variants too coarse (§4.7)
- Never add #[allow(clippy::...)] in production (§4.9, §7.1)
- From impls discarding source error (§4.3, §4.5)
- Report<T> requires T: Error + Send + Sync + 'static (§4.6)
- displaydoc doc comments only, no #[displaydoc("...")] (§4.6, §4.13)
- ResultExt required for .change_context() (§4.5)
- Variants differing by flag name → parameter (§4.2)
- Do not use .map_err(|_| ...) (§4.4)
- Do not use unreachable!() (§4.10)
- Use ensure!() / bail!() (§4.4, §4.5) -->

## `readlinkat` empty path on a non-link fd is ENOENT, not EINVAL
The path form of `readlinkat` fails with `EINVAL` on a non-symlink, but the fd
form (empty path behind an open handle) fails with `ENOENT` — so
`readlink %fd` on a regular file exits 2, not 22. Don't assume both forms
share an errno; assert each against real kernel behavior (C repro:
`open("f", O_RDWR); readlinkat(fd, "", buf)` → ENOENT).

## pid + counter is collision-free only if the dir dies with its process

nextest runs each test binary in its own process, but tests *within* one run
on parallel threads sharing a pid — a scratch dir named `fdshell-foo-{pid}` is
shared by every test in that binary, so one test's `Drop` removes another's
dir mid-run (nondeterministic ENOENTs). Name per-test scratch with pid + an
atomic counter — the one shared guard is `testutil::scratch()` in
`safe/testutil/src/lib.rs`, a dev-dependency of all three crates, so the rule
lives once and every call site allocates exclusively through it (task #344).

That name is unique among **live** processes only, so a dir that *outlives*
its process is itself the collision: pids get recycled and a later suite run
inherits the earlier run's dir with that run's files in it (a pinned glob
listing gained an entry from an earlier run's leaked dir). Corollary: an
end-of-test `std::fs::remove_dir_all` is not cleanup — the failing test is
exactly the test that leaks, and so is a nextest slow-timeout kill. **Rule:**
every scratch dir gets a drop guard (`struct Scratch(PathBuf)` + `impl Drop`),
bound to a **named** binding (`let (dir, _scratch) = scratch();` — a bare
`let _ = …` drops at once and deletes the dir mid-test); keep the pid +
counter name itself, because parallel threads share the pid.

Corollary 2: the **creation must be exclusive**. `create_dir_all` accepts a
dir that already exists under any owner, so a pid+counter name allocated with
it is *inherited*, not allocated: a killed run's leak that a recycled pid
(`pid_max` wraparound) or a pid-namespace twin in one `$TMPDIR` lands on.
**Rule:** allocate with `create_dir`, bumping the counter on `AlreadyExists` —
it is monotonic per process, so each try names a fresh path, the loop
terminates, and the dir is provably private. Never delete a name whose create
failed: it can be another run's live dir. Why the verity family's symptom is
`EPERM`, and *permanent*: its leaked dir holds a verity-enabled file, and
`fsverity_file_open` refuses `MAY_WRITE` on an `IS_VERITY` inode with
`-EPERM`; the flag has no unset ioctl, so the leak is a **landmine** firing on
every later run whose pid matches: a *discovery* rate, not a transient rate,
and `EPERM` never joins a transient-retry set (rc 1 is a pin in
`safe/fdshell/tests/verity.rs`). Nothing else yields `EPERM` at
`open(O_CREAT)`: landlock says `EACCES`, `fs.protected_regular` needs a
**sticky** dir (`mkdir` sets none), fd/memory/fs pressure give
`EMFILE`/`ENOMEM`/`ENOSPC`. Pins: `scratch_dir_is_exclusive` in
`unsafe/sys/tests/fsverity.rs`, `safe/fdshell/tests/verity.rs`.

The rule holds at *file* level: a pid-named temp **file** in `$TMPDIR`
inherits exactly like a dir (measured: 542 leaked by one full-suite run). A
*fixed* name (no pid) is weaker: shared by every concurrent suite run, and no
teardown runs on a panic. Corollary: put pid-named files *inside* a guarded
pid+counter dir — the dir's `Drop` owns the files' lifetime, and per-file
`remove_file` teardowns disappear with it.

**Reproduce pid recycling deterministically** (the durable trick):
`unshare -pf --map-root-user env TMPDIR=$T <test-binary> <test-name>` is pid
**1** on every run, so two such runs in one `$TMPDIR` collide on counter 0.
Planting a verity landmine adds one seed step:
`unshare -pf --map-root-user sh -c 'd="$1/fdshell-verity-1-0"; mkdir -p "$d"; printf x >"$d/f"; cd "$d" && <bin> -c "builtin openat2 --flags O_RDONLY f %>%b; builtin verity %b --enable"' sh "$T"`,
then run the test binary as pid 1 in the same `$T`: pre-fix its write of `f`
panics `EPERM`.

That harness manufactures *concurrently live* equal pids, so it is a collision
**generator**, never a gate: N such runs in one `$TMPDIR` all name counter 0
of one dir, and one run's drop `remove_dir_all` deletes the others' in-flight
dir (task #339: 40/48 runs "FAILED" that way — the fix read as a failure by a
harness breaking its own premise). Gate pid + counter fixes on **plain**
concurrent runs, where the kernel keeps live pids unique, and read the guard's
own proof in the shared `$TMPDIR` being **empty** afterwards.

## `memfd_create` has no NULL/anonymous special case: a NULL name faults with EFAULT
`memfd_create(2)` always copies the name from userspace (`strncpy_from_user`)
— there is no NULL/"anonymous" form, so a NULL name (what the sys wrapper
passed for `Option::<&CStr>::None`) returns EFAULT (errno 14) in *any*
environment. "Anonymous" is the empty string: `memfd_create("")` succeeds and
the fd shows up in `/proc/<pid>/maps` as `memfd:`. The EFAULT was misdiagnosed
as an environmental block ("`memfd_create` is blocked in this dev container"),
which is why some tests (e.g. the copy_file_range exec tests) were written
with regular files from openat2 to dodge memfd — the designs were fine, the
stated rationale was wrong. Two takeaways: when a syscall that takes a string
argument fails with EFAULT, suspect a bad pointer, not the environment; and
cargo-mutants runs fine in the dev container — its
"cargo test failed in an unmutated tree" abort was caused by the failing memfd
tests, not the container, so once the baseline passes no host change is
needed.

## Exact-`COUNT` restore: kernel behaviors of `copy_file_range` short copies (C-verified)
`copy_file_range` into a **non-regular destination fails EINVAL** — the kernel
refuses pipes *and* `/dev/null`, so a short copy only ever happens on seekable
regular destinations. `lseek` on a pipe is **ESPIPE**, on `/dev/null` it
succeeds (returns 0); `ftruncate` on `/dev/null` is **EINVAL**, on an O_RDONLY
regular file EBADF; `ftruncate` preserves the offset when it is past EOF; a
short copy advances both offsets by the copied count. Design rules (in
`copy_file_range::restore`): no `ftruncate`-EINVAL tolerance — restore is only
reached after a *successful* `copy_file_range`, which means a seekable regular
destination, where the truncate cannot fail EINVAL; a tolerant arm would be
unreachable dead code, i.e. an unkillable equivalent mutant, so propagate the
error instead. Same species as the disjoint-flag `|` entry: remove the
equivalence source rather than test around it. The mirror case (skip the
offset capture on a non-seekable `%out`) is likewise left unguarded: a capture
failure and the `copy_file_range` failure both surface as the same plain
`Syscall` context, so the guard would be unobservable.

## `getdents` on an `O_PATH` fd fails EBADF: list with `O_DIRECTORY`
The glob walk originally opened intermediate directories with
`O_PATH + O_DIRECTORY` (no real access needed). Probed empirically:
`openat2(cwd, ".", O_PATH|O_DIRECTORY)` succeeds, but `getdents` on that fd
returns EBADF — an `O_PATH` open file description cannot be listed in this
environment; `O_DIRECTORY` alone lists fine. So every directory the walk
*lists* (root, descent, literal intermediates) opens with plain `O_DIRECTORY`.
A literal non-directory last component needs no open at all: its existence is
probed with `statx(dirfd, name, AT_SYMLINK_NOFOLLOW)` against the already-open
parent (a broken symlink matches, like bash — the name exists in the
directory).

## The glob star's `sn` never runs ahead of `ni` — one name test decides the backtrack guard
In `match_component`'s single backtrack arm the invariant `ni >= sn` holds: a
star is recorded with `sn = ni`, forward steps only raise `ni`, and an
extension sets `ni = sn + 1` = the new `sn`. So the guard needs exactly one
name test, `ni < name.len()`: the `sn < name.len()` conjunct it used to carry
is implied by that invariant, so it was a duplicate rule whose
`<`→`<=`/`==`/`>` family no test could see — task #455 deleted the conjunct
and the family with it. The surviving `<` carries the rule and is killed:
`<`→`<=` fails `glob/match/tests.rs::heavy_star_backtracking_stays_finite` and
three sibling rows (measured by hand). The same invariant is why the guard
needs no pattern-exhausted special case: an exhausted pattern with a fully
consumed name is a match regardless of star state.

## `dot_blocked`'s `[`-arm is pinned on both answers — a literal `[` never matches a leading dot
The glob dot rule's quote test is **one** gate:
`name.first() != Some(&b'.') || dotglob || bracket::quoted(mask, 0)` returns
early and each arm states only its own rule (task #455 hoisted the test out of
the two arms, where each arm carried its own `&& !quoted` copy). The hoist is
what killed the old `&&`→`||` acceptance: that proof
("a **quoted** leading `[` is blocked too, and the matcher reads it as the literal byte `[`, which can never equal a leading `.`")
covered the *quoted* half of the disjunction, and the hoisted gate now refuses
a quoted pattern byte before any arm runs — measured by hand, `109:36` and
`109:47` `||`→`&&`, `109:21` `!=`→`==`, and both `delete match arm` rows fail
the existing dot/dotglob rows. The `[`-arm is pinned on **both** answers now
(task #569):
`glob/match/tests.rs::the_bracket_arm_answers_only_for_a_closed_class` asserts
the closed class blocks the dot name and the **unclosed** leading `[` answers
`false`, leaving the matcher to read the literal byte — the shape the old
`with true` acceptance called unkillable at program level (no name can match a
literal `[` as a leading dot, so no program-level test tells the builds apart;
the helper-level rows measure the arm's answer instead, rules 2/9).
`glob/match/tests.rs::dot_rule_blocks_leading_bracket_class` kills
`with false`. Rule: when a guard's disjunct decides a byte class the matcher
can never match on the name, only the *blocking* direction is observable at
program level; pin that answer at the helper and stop chasing it at the
program.

## A heredoc body is an opaque span — every multi-line byte scanner must skip it

A heredoc body (`cmd <<EOF … EOF`) can contain any bytes, including `;`, `&&`,
`|`, `#`, quotes, `<<`, and keyword-shaped lines (`fi`, `done`, `}`, `;;`).
Every layer that scans multi-line bytes must jump from the heredoc command
line past its last delimiter line, or the body corrupts statement splitting
(`segment.rs`), cond-list splitting (`cond/boundary.rs::next_boundary`), block
keyword depth (`comment.rs::scan_block`), and brace depth
(`brace/block.rs::scan_brace_block`) — four call sites, all fed by the one
shared helper `scan::heredoc::skip`/`skip_region`. A body's bytes never fold
into the caller's quote/substitution state — a body legitimately carries
unbalanced `'`, `"`, backticks and `$( … )`. The same helper feeds the
tokenizer: `token::tokenize_statement` blanks the `body_regions` spans in a
copy before tokenizing, so an *unbalanced* quote in the body cannot raise
`UnbalancedQuote` (the body tokens are discarded anyway — `finish_command`
breaks at the first `;` token, pipeline stages trim at `;` — but the tokenizer
must not *fail* on them).

**One whole-text scan decides what every pre-parse/tokenize pass may see.**
`scan::heredoc::regions.rs` (`body_regions`) is the single place that defines
"opaque body", so widening it fixes every consumer at once and forbids a
second definition of the term. It answers at two granularities, and both must
carry the same rule: the segment layer's `scan::heredoc::line_bodies_for_line`
(regions, not only the span) and the whole-text `body_regions` that the
pre-parse passes and the tokenizer consume. A `;`-terminated command line
claims its body from its **physical line's** end
(`regions.rs::semi_terminated_regions`), one region per `<<` the line writes
in global per-line operator order: a single-line keyword block's arm ends its
command line at `;`, so a newline-gated scan finds no region, the body bytes
tokenize as ordinary words, and in append mode the body travels *inside* the
arm text that `brace_expand`, `alias_expand` and the tokenizer rewrite (`for
x in a; do cat <<T; done` + `{a,b}` + `T` → the measured ` a b` against bash's
`{a,b}`). A rule fixed at one granularity is a divergence at the other
(LESSONS: "A word-list rule lives at **two granularities**" is that lesson at
the word-list layer), which is why `body_regions`' consumers
(`tokenize_statement`, `brace_expand/protect`) inherit the rule rather than
re-implementing it. A `;`-terminated run with no `<<` and a comment-terminated
line keep the "no region" outcome. A missing delimiter line no longer does
(task **#364**): the operator claims the rest of the stream as its region, the
parse layer **accepts** the shape and prints its end-of-file warning, and the
`here-doc: missing terminating delimiter line` error is gone.

The granularity split matters at the cond layer, which must know the
**regions**: a run window that ends on a `;`-terminated operator line (`if
cat <<X; then`) has its bodies on the following lines, which `skip`'s window
rule cannot see. A statement's regions are skipped whole (they never travel
inside its text), while a keyword block's own regions are walked and scanned
for a top-level `&&`/`||` in a **fresh** `ScanState`
(`cond/boundary/body.rs`), because a block's bodies travel inside its text and
the pinned body-operator split
(`tests/heredoc.rs::block_heredoc_cond_run_and_and_in_body_splits_part`) is a
region-internal split. One physical-line anchor: `scan::heredoc::line_start` —
every window+skip pair keys on it, and a second copy of it is where a window
drifts.

The byte-level operator rule (`scan/heredoc::operator_delims`: word-break
before `<<`, not `<<<`, not after `|`, bare form takes the next word) and the
token-level rule (`parse/heredoc::operator.rs::is_operator`) must agree — if
they diverge, the scanned spans and the spec allocation per command/pipeline
stage silently diverge. Opacity runs **both** ways in a region: its operators
split only in block context, and its keyword-shaped *and* comment lines never
reach the block counter, so a `# done` / `# esac` inside a heredoc body region
is inert and the block closes on its real closer
(`tests/heredoc.rs::comment_block_closer_in_a_heredoc_body_region_is_inert`,
bash parity); the same comment in the block's **own** body line is inert too,
because the words behind `#` are argument position, so `# done` never drops
the counter
(`tests/heredoc.rs::comment_block_closer_in_a_block_body_line_is_inert`).

Two measurements worth repeating. (1) A rule that makes one shape opaque makes
its **neighbours** bash parity in the same commit — measure and pin them, do
not report them as scope creep (at task #311 the brace delimiter
`if true; then cat <<{a,b}; fi`, an unbalanced `'` in a body and the
`<<'Q'`-with-unbalanced-body rows flipped to parity, while the
**terminator**-line rows `cat <<'a <<b'`, `cat <<a\"b` stayed rc 1 — the
terminator entry's own scope). (2) A whole-text scan feeds the parse
tokenizer, so the token list of any text with a `;`-terminated `<<` loses the
body's words: verify that consumers truncating at the closing keyword
(`semi::closing::up_to_closing`) *drop* those tokens rather than reinterpret
them, and run the full suite — the body-shaped `fi`/`done`/`esac`/`;;` rows
are exactly the pins that catch a mis-truncation.

## The brace gobbler's `btype` overwrite: comma outranks `..` by construction
The gobbler's top-level comma branch sets `btype = Comma` unconditionally,
while the `..` branch sets `btype = Seq` only when `btype` is still `None`. So
a group is a sequence only if it contains *no* top-level unquoted comma, and
`valid_seqterm` is consulted only for such comma-free groups. `{1..2,3..4}` is
a comma group whose elements (`1..2`, `3..4`) are plain literal words — bash's
`expand_amble` never re-tries sequence expansion on an element, so the output
is `1..2 3..4`, not `1 2 3 4`. A refactor that makes the two branches
symmetric (first separator wins, or `..` allowed to overwrite a comma)
silently changes that output; pin it with a test.

## A pre-parse text rewrite is re-tokenized: generated `#`/keyword bytes are re-recognized
`alias_expand` and `brace_expand` rewrite the line text before `parse`, and
the tokenizer runs on the result — so a generated word that starts with `#` at
a word start begins a comment (`echo {#a,#b}` runs `echo` with no arguments)
and a generated word that is a block keyword in command position is recognized
as one (`{if,fi} hi` fails with `missing 'then'`). bash recognizes comments
and keywords in the *original* input and keeps the expanded bytes literal for
both (`echo {#a,#b}` prints `#a #b`, `{if,fi} hi` runs `if`). Any new
pre-parse rewrite inherits this behavior (the README documents it for brace
expansion).

A text-rebuilding pass must know the **parse-level role** of the word it
rewrites, and ask that role from the parser's own owners — never re-derive it
(task #324). Brace expansion rewrote `cat <&{3,4}` into two valid `<&3`/`<&4`
redirects, last one won, where bash refuses the operand outright (POSIX XCU
2.7 `worddef`: exactly one word — `{3,4}: ambiguous redirect`, rc 1, nothing
opened). The pair *(word as written, expanded words)* exists **only** inside
`brace_expand::rebuild`: every offset has moved, the parse layer cannot tell
`cat <&3 <&4` from a script that wrote exactly that, so no span-based
parse-time rule can express the constraint; the rule runs where the pair
exists (`brace_expand/redirect_guard.rs`), and its one role —
"at which byte does this token's redirect **operand** begin" — is answered by
`parse/redirect/operand.rs`, which delegates to the parser's owners
(`bare::is_bare`, `quoted_bytes`, `token_fd`, `redirect_op`, the `&>` family's
`op_end`) pinned against `parse_redirect`/`parse_bg_redirect` by
`parse/redirect/operand/tests.rs::the_operand_slice_is_the_operand_the_parser_derives`
(the ONE-predicate idiom: "A `|` preceded by `>` is the `>|` operator byte").
Four shape rules make the guard a one-liner, each buying a measured row: the
count is taken on the **operand region's** expansion, counting **non-empty**
words (bash's own count: `{,zz}` is `zz` and stays legal, `{,}` bails), so a
brace in an io-number prefix is outside the rule for free and the message
names the operand as bash writes it (`>x{a,b}`, `>%{a,b}`); the guard runs
**before** the parse, so the command opens nothing: `>{a,b} 2>z` leaves `z`
absent (bash parity), and a redirect that *precedes* it stays unopened too
(`echo x >out >{a,b}` leaves no `out`, where bash opens it); the protected
words of `brace_expand/protect.rs` (assignment, case words/patterns,
here-string words, heredoc delimiters, terminator lines) never reach it, and
`operand_offset` returns `None` for `<<`/`<<<` —
`tests/brace_expand.rs::a_protected_word_stays_literal_while_a_redirect_operand_bails`
is that detector; and the token-text answers are decoded by the tokenizer's
own record: a mask region ending strictly before the offset, and an empty-pair
anchor at or before it, each add two stripped bytes (one run per pair, one
anchor per empty pair — the tokenizer's own facts, pinned by
`parse/token/tests.rs`), exact on the reachable domain the io-number gate
draws. A quoted io-number prefix is outside the rule only after the mapping:
`cat "2">{a,b}`, `cat '2'>{a,b}` and the dup arm `echo x "2">&{a,b}` are rc 1
naming `{a,b}`, nothing opened, as bash does. Pins:
`tests/redirect.rs::brace_expanded_redirect_operand_is_ambiguous` (the
matrix), `…::brace_expanded_redirect_operand_parity_rows` (the kept
divergences — `>{,zz}`, `cat {3,4}>f`, the unopened preceding `out`, the
`<&word` rows #370 owns),
`…::ambiguous_redirect_fails_the_command_and_continues` (the guard's report
now fails only the command — bash parity, task #179). Coverage records the
guard's `span.get(off..)`/`ShortCStr::from_vec` and `operand_offset`'s
in-range slicing `?`s as **unreachable by construction** (a raw span is never
shorter than its quote-stripped text; source bytes are NUL-free).

## `literal_indices`: the pinned pattern tokens can't match the searched needles — delete an operator that restates that fact
In `parse/case_block/literal.rs`, each clause's `)` is pinned by the
`)`-search, and the walk steps into a `;;`-pair search. `close` **is** the `)`
token, so no `;;` pair can start at `close - 1`, `close` or `close + 1`: the
first pair found lands every step-offset build on the same `pos = pair + 2`.
The same fact makes a window trim redundant: probes past the searched zone
land on the token before the `esac` closer and the closer itself, where
`word_at(tokens, esac_idx, b";")` is false — no pair is found and the walk
ends at the same `break`. Task #477 **deleted** the operators that carried
these families — the step's `+`→`-` and `+`→`*` (equivalents re-measured by
hand on tasks #455 and #477, whole `-p fdshell` suite green) and the window's
`saturating_sub(1)` method swap (green on both #321's original record and task
#477's hand application) — so the code now reads `pos = close` and
`(pos..esac_idx)` and generates no family. The fact stays pinned by the
exact-index tests in `case_block/literal/tests.rs`: the step base
`base = in_idx + 1` (shared by the walk **and** by `out`'s range, so `+`→`-`
underflows and `+`→`*` drops a pattern word), the range's `base - 1`
(`-`→`+`/`/`/`*`), `pos += 1` (`+=`→`-=` fails
`case_block/literal/tests.rs::lone_semi_before_first_pattern`; `+=`→`*=` is a
deterministic livelock, killed at the 10 s nextest period by the same row),
the pair search's `&&`→`||` and its `i + 1`
(`case_block/literal/tests.rs::clause_body_with_lone_semi`), and
`pair.map_or(esac_idx, |i| i + 2)`'s `+`→`-`/`*` — measured **killed** on task
#455, so the old worry that the leading-`;` arm makes that step converge is
closed.

Task #455 **deleted** three sites of this entry, and their mutant families
with them: the rebinding `let esac_idx = tokens.len() - 1;` (a duplicate of
the truncation one line above — `tokens.get(..=esac_idx)` makes
`tokens.len() - 1 == esac_idx` by construction), the loop bound
`while pos < esac_idx` (now a bare `loop` exited by the searches' `break`,
whose ranges carry no operators), and the step base duplicated between `out`
and the walk. Rule: a loop bound that only re-probes tokens which cannot match
is a shield — drive the loop from the searches' own `break` and keep their
ranges. Do **not** replace such a bound with a slice `get(a..)` plus an
`unwrap_or_default` fallback: `replace … with None` **is** the fallback, and
the equivalence is back.

Re-derive the proof against the **current** shape whenever the sweep re-lists
a site (task #321's 70-file sweep re-listed the then-five; the step and window
pairs are now resolved by deletion, task #477). The gate's `||`→`&&` was the
survivor of that re-derivation — measured green by hand again — and task #501
**deleted the dead operand**: the truncation gate runs **first**, and
`list_closing_keyword_index(tokens, line, Closer::Esac, List::Case)` reports
`Some` only for a line whose word-list walk closes on an `esac`-shaped token,
so on every line that reaches the guard `!is_closer(last, b"esac")` is
`false`; the disjunct restated the gate's own rule and its `||` family died
with the operand (`--list` no longer shows a gate site). The guard keeps the
one rule left, and its `delete !` is killed by
`brace_expand::tests::case_word_and_patterns_protected`;
`case_line_closed_by_a_non_esac_closer_is_empty` stays as the pin of the
**truncation gate's** rejection (task #273 read it as the pin of the `||`), so
a gate that ever accepts a non-`esac` closer is caught there.

## A heredoc terminator line is structure, not command bytes: blank its syntax, keep its words (task #266)

The delimiter word is a word (task #207), so it may **contain** a `<<`, a `|`,
a substitution, an unbalanced quote — and the terminator line that carries it
travels **inside the statement text** (`cond/part.rs::reconstruct` = the
part's bytes + `\n` + its bodies), so the statement layers used to read it as
command bytes: its own `<<` counted as an operator at both levels
(`scan::heredoc::operator_count` over a part window,
`parse::heredoc::operator_count` over its tokens), the global per-line body
allocation shifted, and its quote byte reached the tokenizer's quote check
(`cat <<a\"b` + body + `a"b` → `unmatched quote`). Rule: a terminator line's
**structure bytes** (POSIX metacharacters, quotes, expansion/escape triggers,
fdshell's `%`, space/tab) are inert for the tokenizer, and its operators are
invisible to a **multi-line** window count — while its **words** and its
**newline** must survive, because every text slice of the block machinery
measures its extent by tokens (`parse/semi.rs::verbatim`, `token_range`) and
the `;` token of the newline is what keeps the statement behind a terminator a
separate statement. Blanking the **whole** line (the obvious design) is
falsified cheaply, and the real regressions are the verbatim-ness families —
`part_text_is_verbatim_in_extension_mode`,
`*_of_a_multi_line_block_stays_verbatim`, `heredoc_in_function_body`,
`heredoc_in_timed_statement_keeps_its_body`,
`a_heredoc_behind_an_ampersand_inside_a_block_prints_both_bodies`,
`comment_block_closer_in_a_heredoc_body_region_is_inert` plus 7
`scan::heredoc::tests::body_regions_*` coordinate pins; the "fix" of
`token_range`/`token_extent` to extend over the terminator is **unsound**,
because it inlines append-mode regions into a condition's text and changes
what bash-parity text the block prints.

The token-level half of the same rule: `tokenize_statement` blanks the heredoc
**body** (`body_regions` spans) but not the **terminating delimiter line**, so
a `cat <<{a,b} … {a,b}` leaves the final `{a,b}` as an ordinary word token
(after the `;` separator the preceding `\n` emits). A pre-parse rewrite that
rebuilds the line from tokens (brace expansion) brace-expands that terminator
into `a b`, so the heredoc's delimiter no longer matches its terminator and
parsing fails with `UnterminatedHeredoc` — even though the *operator*
delimiter `<<{a,b}` was correctly protected. A line-rebuilding pass must
protect every token that is heredoc structure, identified as the token whose
start offset equals a `body_regions` end (the terminator line), not just the
`<<` operator word (`brace_expand/protect::terminator_word`). More generally,
"opaque body" does not imply "opaque structure": anything the scanner leaves
unblanked (the terminator line, separators) still tokenizes and must be
treated as non-word by downstream rewrites.

Three mechanics keep it one rule. (1) **One scan**:
`regions::terminator_spans` is derived from `body_regions` (a region's
`(start, term_start)` → the terminator line is `term_start..terminator_end`),
so the body and its delimiter line cannot drift — the whole-text-scan rule in
the entry above, extended to the delimiter half. The derivation has a
mutant-shaped consequence: the two lists are **not** equivalent, because an
*empty* delimiter line yields a region and **no** span, so
`tokenize_statement`'s `regions.is_empty() && terminators.is_empty()` mask
decision must key on the body regions, and the empty-delimiter shape must stay
pinned (`cat <<''` + `'` + the blank line prints `'`, bash parity —
`parse/token/tests.rs::the_body_of_an_empty_delimiter_line_is_blank_too`,
`tests/heredoc.rs::the_body_of_an_empty_delimiter_line_is_data`; these pins
fail on the `&&`→`||` mutant, verified on the mutated tree in task #577). (2)
**Tokenizer**: `tokenize_statement` blanks the structure bytes
(`is_structural`) of those spans in the copy it tokenizes;
`brace_expand/protect::terminator_word` stays as it was — the two mechanisms
are complementary (`{`/`}` are deliberately *not* in the byte set, because
brace expansion runs on the original text, and blanking a brace would change
the token text that protection matches). (3) **Byte count**:
`scan/heredoc::operator_count_opaque` skips the regions claimed **inside** the
window, and is used by exactly the two call sites whose windows span multiple
lines (`cond/parts.rs::take_bodies`, an arm/cond text;
`segment/block/keyword.rs`'s `k`, a pre-block heredoc's regions precede the
block). The window-subset invariant of `regions.rs` (every counting window is
a sub-window of the physical line's window) is what keeps `segment/line.rs`,
`parse/cond_bodies.rs` and `segment/block/keyword.rs:125` on the plain
`operator_count`: a physical-line-bounded window cannot straddle a claimed
region. The region filter `line_start(line, start.saturating_sub(1)) >= from`
is load-bearing, not a detail: a region claimed by an operator written
**before** the window starts on the window's own line, and its body *covers*
the window's bytes, so subtracting it blinds the count to the block's closer
(`segment/block/keyword/tests.rs::skip_is_bounded_to_the_blocks_physical_line`
is the probe; dropping the filter makes the block skip its closer). The
byte/token agreement rule (the #207/#234 entries) names the pair explicitly:
`operator_count_opaque` ↔ `tokenize_statement`'s terminator blanking — one of
them alone leaves the counts disagreeing, which is why a token-level-only
design is not a fix.

Two build facts. `sites` was widened to `pub(crate)` and reused **unchanged**
by the new count rather than refactoring `ops.rs`, because LESSONS used to
record four accepted-equivalent mutants of `scan/heredoc/ops.rs` (and three of
`lines.rs`) with their proofs, and named the gate that kept them honest (a
focused `--iterate` run reporting **only recorded equivalents** as misses);
task #513 resolved all seven by writing their sites operator-free, and the
gate now reports exactly one accepted equivalent — the comment-skip arm
re-derived on the rewritten body (resolved by task #525, item 3). And the new
count lives in its own module `scan/heredoc/opaque.rs`: the same 31 lines
inside `ops.rs` measured **98 tokei LoC**, over the 90-line cap, so the module
split is the complexity fix, not a stylistic choice. The walk's
`if end <= pos { continue }` guard is **unreachable by construction** and
stays uncovered (`nix build .#coverage`): `body_regions` yields regions with
strictly increasing starts *and* strictly increasing terminator-line ends (the
scan resumes past each region, and a `;`-terminated line's own regions step
past the previous region's terminator line), so `pos` — a previous span's end
— is always below the next span's end. It is kept as the never-moves-backwards
guard (its mutant `<=`→`>` **is** caught: inverting it skips every span, which
the region-blindness pins see), and recorded so the coverage gap is not chased
(LESSONS: "A guard the window invariant makes unreachable is recorded, not chased").

## A harness jobserver's pipes are inherited by test processes: exclude own pipe targets in /proc fd-table assertions
cargo-mutants (and any jobserver-driven harness) passes its jobserver pipe
into every spawned test process as an inherited fd. Pipeline stages and other
forked children inherit that fd for their whole lifetime, so a
`/proc/<pid>/fd` assertion that counts "exactly N pipes" passes under nextest
alone but never holds under the harness. Rule: a test that inspects a child's
fd table must first snapshot its own `pipe:[…]` targets from `/proc/self/fd`
and count only pipes it did *not* open. Second half of the same lesson:
`/proc`-based checks need a stable steady state to inspect, so identify the
state by the full assertion itself (poll until some child satisfies it) rather
than by process position or a sleep — transient states (pre-exec, mid-cleanup)
are not inspectable and must simply be re-polled.

## A mutant "caught" by a flaky test is a false kill — re-run the gate honestly after fixing the test
A flaky test can "kill" a mutant by timing out: when a gate reports
"N caught, 0 missed" on a run that had flaky tests, distrust the miss list and
re-derive honestly (apply the mutation, run the suite) after fixing the test.
The fix for a genuinely missed mutant is a deterministic test that kills it,
not a re-skip of the baseline. The mechanism that made this task's case
observable: the `close_inherited` `j == i` skip inversion closes the stage's
*own* capture socketpair, so `true | builtin memfd %>%m` fails `EBADF` where
the clean build exits 0. Pins: the deterministic row
`safe/fdshell/tests/pipeline.rs::builtin_stage_keeps_own_capture_pair` asserts
both halves — clean rc 0 **and** the capture's success — and fails on the
inversion (verified on the mutated tree, task #577).

The same failure hits a **whole sweep** in **both** directions when
`cargo mutants` runs at `-j4` on a shared target dir on a loaded host: mutants
come back *caught* with logs full of failures of tests unrelated to the
mutation plus nextest 10 s per-test timeouts, and others come back *missed*
that hand-application kills in 0.15 s. A sweep's caught/missed split is a
hypothesis, not a measurement. Anything landing in the accepted-equivalent
registry, a residual census for the next sweep, or a "this mutant is dead"
claim must be re-derived by hand — apply the mutation, run the package's
suite, revert (one rebuild + ~6 s per mutant) — or be swept at `-j1` and
re-verified per mutant. Escape-rate figures from a parallel run are a
**lower bound**: the false kills hide escapes. At `-j8` it bites a
**pinned-boundary** test hardest, its CPU being unshrinkable:
`word0_deep_nesting_is_bounded` hit 9.11-9.76 s against 0.23-0.35 s quiet, and
its 10 s kill fake-killed a `safe/builtins/src/argparse.rs` mutant (now on a
40 s override). The three `safe/fdshell/src/tests/nest.rs` construct rows
(`case`/`while`/`for` bodies at the same pinned boundary) are the same
mechanism at three sites, and were the worst of them: the plain period killed
33/33/31 of 160 harness runs — a quarter of every sweep's runs, each killing
*every* mutant in that copy — and their un-truncated tail runs to 17.3 s
(median ~9.0 s, a quarter over the plain period); on a shared 40 s override
they log 0 kills in 320 runs.

Hand-application flakes too, and the culprit is a *wall-clock budget* in a
test: `safe/fdshell/tests/ignoreeof.rs::run_tty` used to sleep a fixed 500 ms
then `try_wait` the `script`-attached shell, so while 86 test binaries
competed for the CPU its two tty rows failed on an unmutated tree. Signature:
failures at ~0.5 s in the binary, in tests whose code path cannot touch the
mutation (a heredoc-region mutation "killed" by an EOF/pty test). Read the
failing test names, then re-run the mutant 2-3 times and the clean tree before
recording anything. **Rule:** a tty test whose verdict is a fixed sleep needs
a bounded *event* to be sweep-safe — the fix made both rows decide by one:
`try_wait` for the exit, `poll`+readiness for the hint, a 5 s window under the
10 s slow-timeout, reads only on readiness, none after, and the load loop is
the detector a fixed sleep can never pass: 50 runs of the binary while the
full package suite runs concurrently.

## `git checkout <file>` on an intent-to-add file wipes the file
`git add -N` (intent-to-add) records an *empty* blob for the path.
`git checkout <file>` restores the worktree from the index, so it replaces the
file with empty content — this bit twice in one session. For a file that is
only intent-to-add (never committed), git holds no committed copy to restore
from; to revert a change, rewrite the known-clean content (or keep a backup
copy). Same root as the nix `cleanSource` trap: until the path is actually
staged, the file is invisible to nix builds, and a half-staged (intent-to-add)
file is the worst state — present in git status, empty in the index.

## Paths longer than PATH_MAX: build by relative descent, clean up by relative ascent
A syscall's *path argument* is capped at `PATH_MAX` (4096), but a *result*
path (`getcwd`) can exceed it — so a CWD with a >4 KiB absolute path is only
reachable via a relative `mkdir`/`chdir` chain (one component per step).
Corollaries for tests: `std::fs::create_dir_all` cannot build such a tree
(each cumulative-path `mkdir` fails `ENAMETOOLONG` past the cap), and
`remove_dir_all` cannot remove it either — descend level by level, then
`chdir("..")` + relative `rmdir` per level, and only then remove the short
root. To *spawn* a process at a deep CWD, do the descent in the parent and
spawn with `Command::current_dir(".")` — the child inherits the deep CWD,
while passing the deep path to spawn fails `ENAMETOOLONG`. See the helpers in
`unsafe/sys/tests/env.rs` and `safe/fdshell/tests/pwd.rs` (task #31).

## `Vec::with_capacity(n)` + `resize(n, 0)` trips `slow_vector_initialization`
The two-pass zero-fill is denied by the repo's `clippy -- -D warnings`; the
one-pass form is `let mut v = vec![0u8; n];`. In `no_std` crates use the path
form `alloc::vec![0u8; n]` (the crate's `extern crate alloc;` makes the macro
path work without a `use`).

## Retrying on a foreign errno converges only while the loop's last answer is that errno
In `env/getcwd.rs` the buffer grew in two arms (a stack first attempt, then a
doubling loop) and the loop's terminal answer was `err` — the
**last errno it saw**. Four mutants then treated a non-too-small errno (e.g.
`ENOENT` on a deleted CWD) as "grow and retry": the initial arm's
`buffer_too_small(e)` guard → `true`, the loop arm's guard → `true`,
`buffer_too_small` → `true`, and its first `==` → `!=`. Each merely added
`getcwd` attempts in unchanged process state, where a retry fails with the
same errno — the returned error was byte-identical and only the syscall count
differed, so all four were recorded as accepted equivalents. All four are
killed (task #466): past `MAX_GETCWD_SIZE` the answer is
`SyscallError::E2BIG("getcwd")` — no buffer we will allocate fits, so it is
the loop's own terminal condition, not the last errno — and the initial stack
attempt and the growth loop are **one** loop with **one** `buffer_too_small`
guard (`from_stack = heap.is_empty()` keeps the common path allocation-free,
growth is `heap.len().max(INITIAL_GETCWD_SIZE).saturating_mul(2)`, so the size
counter duplicated from the buffer is gone), which leaves every guard mutant
changing the *answer* rather than the count: `getcwd_deleted_cwd_fails_enoent`
goes red on `buffer_too_small → true` and on the guard's second `==` → `!=` (2
becomes 27), `getcwd_over_cap_returns_error` asserts `E2BIG` and goes red on
the guard → `false`, on its first `==` → `!=` and on `||` → `&&`, and
`getcwd_returns_deep_path_over_4k` / `getcwd_returns_deep_path_under_cap` pin
the cap's three directions. The deleted-CWD tests (`unsafe/sys/tests/env.rs`,
`safe/fdshell/tests/pwd.rs`) still pin the observable outcome (errno 2, silent
exit). User-visible: a CWD whose path needs more than `MAX_GETCWD_SIZE` (1
MiB) now fails 27 (`E2BIG`) where it failed 34 (`ERANGE`). **Rule:** a retry
loop that returns the last errno it saw makes *every* too-small-guard mutant
equivalent at once; name the terminal condition as its own error and merge
duplicated attempt arms into one guarded loop (CATCHING_MUTANTS rule 21).

## `_IOW*` over a uapi struct with a trailing flexible array member must be sized to the header, not a fixed `digest[N]` field
The uapi `struct fsverity_digest` ends in a flexible array member
(`__u8 digest[]`), so `sizeof(struct fsverity_digest)` is only the 4-byte
`{__u16 algorithm, __u16 size}` header. `libc::_IOWR::<T>('f', 134)` encodes
`size_of::<T>()` into the ioctl command number, so `T` must be that 4-byte
header. A struct with a fixed `digest: [u8; 64]` field is 68 bytes and yields
a *different* command number → the kernel sees an unknown request and the
ioctl fails `ENOTTY` (25) with zero diagnostic value. Fixed by a 4-byte
`FsverityDigestHead` + `assert!(size_of::<FsverityDigestHead>() == 4)` in
`unsafe/sys/src/fsverity.rs`, which encodes the trap as a compile-time check;
the runtime buffer is the 68-byte header+digest. General rule: when wrapping a
`_IOW*` ioctl whose uapi struct has a trailing flexible array member, the type
passed to `_IOW*` is the fixed prefix (header), and the buffer you hand to the
kernel may be larger than that header.

## fs-verity uapi was redesigned in kernel ≥6.13; `FS_IOC_MEASURE_VERITY` returns the *file digest* (SHA of the on-disk descriptor), not the raw Merkle root
The pre-6.13 interface (`FS_VERITY_FL` via `FS_IOC_SETFLAGS` +
`FS_IOC_GET_VERITY_PROTECT`) is removed in ≥6.13, replaced by three ioctls:
`FS_IOC_ENABLE_VERITY` (133), `FS_IOC_MEASURE_VERITY` (134),
`FS_IOC_READ_VERITY_METADATA` (135). The new API cannot express the old one
and vice versa. `ENABLE` makes the kernel build the Merkle tree itself — on
≥6.13 it is the *only* way to create a verity file (no external
`fsverity-utils` needed). `MEASURE` returns
`{digest_algorithm, digest_size, digest}` = the **file digest**: the SHA over
the on-disk `fsverity_descriptor`, *not* the raw Merkle root (kernel
`fs/verity/measure.c`; the docs' "root hash" wording is loose). Expose it as
`digest=` and document it as the "file digest". Digest output is exactly
`digest_size` bytes (the kernel writeback size), never the 64-byte buffer.
Algorithm codes are 1-based (sha256=1, sha512=2, from the kernel's
`fsverity_hash_algs` table). The pinned sha256/sha512 constants in
`unsafe/sys/tests/fsverity.rs` are interop pins that fail loudly if a future
kernel changes descriptor hashing.

## The nix build sandbox's `/tmp` and `/build` are the host btrfs here, so fs-verity e2e tests run (with skip discipline) under `nix flake check`
The dev container's root and scratch are btrfs with `CONFIG_FS_VERITY=y`
(kernel 7.2.4); a probe derivation confirmed the nix build sandbox's `/tmp`
and `/build` are the *host's* btrfs, so `FS_IOC_ENABLE_VERITY` succeeds in e2e
tests even under `nix flake check`. But that is host-dependent: on a host
whose scratch is tmpfs or a verity-less fs, `ENABLE` fails `ENOTTY` (25) or
`EOPNOTSUPP` (95). Rule (see `safe/fdshell/tests/verity.rs`): fs-verity e2e
tests must skip gracefully on *exactly* those two errnos (`eprintln!` +
return) and treat any other rc as a hard failure. Complementary in-process
tests use a memfd (never verity-capable) so they deterministically exercise
the `ENOTTY` syscall-error path without depending on the host fs
(`safe/fdshell/src/child/verity/tests.rs`).

## The kernel silently drops empty `SCM_RIGHTS` cmsgs (sendmsg)
Sending a zero-fd `SCM_RIGHTS` cmsg (`cmsg_len = sizeof(struct cmsghdr)`) on
an AF_UNIX stream succeeds, but the receiver never sees a rights cmsg — probed
with raw `sendmsg`/`recvmsg`: only `SCM_CREDENTIALS` arrives, no `MSG_CTRUNC`,
no error. Consequence: attaching an empty control message to a fragment is
unobservable. That is why `net/sendmsg.rs`'s `attach_ctrl` condition reads
`!ctrl_sent && !fds.is_empty()` rather than `n > 0`: the `>→>=` mutant of
`n > 0` differs only in the zero-fd case — precisely the unkillable equivalent
— while every operator mutant of the `is_empty` form (dropping either `!`,
`&&`→`||`) changes what the first fragment carries and is killed by
`test_sendmsg_retries_eagain_until_fully_sent` (the fd must ride exactly one
fragment).

## Abstract-socket `addrlen` must be exact: a padded len folds the zero tail into the address
An AF_UNIX abstract address is `{sa_family, [sa_data: u8; 108]}`, and
`sa_data` starts with a NUL terminator. `bind` takes `addrlen` in bytes; the
kernel copies `addrlen - offsetof(sa_family)` bytes of the name
*including the NUL* into the hash key. Passing a padded len (e.g. the whole
`sockaddr_un`) folds the NUL *and every zero after it* into the stored name —
the socket is then only reachable at `@name\0\0…`, and a connect at the true
name fails `ECONNREFUSED` (111) with no error at bind time. The len is
`2 + name_bytes` (family + the name including its NUL). Symptom when it goes
wrong: bind succeeds, connect to the same string from another process fails
`ECONNREFUSED` — verify with a cross-process connect, not a same-process one
(the in-process `connect()` in the same address space sees the padded bytes
too, so a test that connects via the *same* padded struct would pass either
way). The exact length is built in one place, `unsafe/sys/src/net/addr.rs`,
and shared by `bind` **and** `connect`; a new caller must take the
`(sockaddr, addrlen)` pair from there, never re-derive the length.

## `inet_pton`'s `s_addr` is `from_ne_bytes`, not `from_be_bytes`
`struct in_addr { __be32 s_addr; }` is network-order *as a whole* — but on a
little-endian host, reading the four bytes of an IPv4 address into a `u32`
with `u32::from_be_bytes` byte-swaps them (`127.0.0.1` → `1.0.0.127`). The
bytes of an `in_addr` must be read with `u32::from_ne_bytes` (identity on the
wire byte order for a `__be32` field's *bytes*; the host-order `u32` value
then encodes the address correctly for the syscall, which compares raw bytes).
Symptom: `bind` succeeds, `connect` fails `EADDRNOTAVAIL` (99) — the socket
bound to an unusable address. Probed empirically before fixing (C repro: bind
both ways, connect to `127.0.0.1`).

## A bound (non-listening) TCP socket refuses connects by design; probe inet binds with UDP
`connect()` to a TCP port that is *bound* but not *listening* gets an
immediate RST (`ECONNREFUSED`), even though `bind` succeeded. So an e2e test
that proves "the inet address form works" must either `listen` first (which
tests `listen`, not just `bind`) or probe connectionlessly: bind
`--type dgram` and `send_to` a UDP datagram — if the port is bound the kernel
queues the datagram (a timed `recv_from` on the sender just times out,
`WouldBlock`); if it is not, the kernel's ICMP port-unreachable surfaces on
the sender's next `recv_from` as `ConnectionRefused`. See
`safe/fdshell/tests/sockets.rs::bind_inet_loopback`.

## Rust 1.95: `UnixAddr` is `SocketAddr`; abstract/inet constructors moved to `SocketAddrExt`
`std::os::unix::net::UnixAddr` was renamed `std::os::unix::net::SocketAddr`,
and its constructors for non-path families moved to
`std::os::linux::net::SocketAddrExt` (`from_abstract_name(bytes)`,
`from_inet_v4`-style builders). `UnixStream::connect_abstract` does not exist;
use `connect_addr(&SocketAddr)`. When a plan or doc names a std socket API,
check the *current* rustc (this env: 1.95.0) — the socket module churns per
release.

## A FIFO opened `O_RDWR` is a non-blocking self-pipe; create builtins default `--mode` to the umask-masked convention
`open(fifo, O_RDWR)` succeeds with no peer end (verified: C probe — write+read
on the same handle round-trips), which is why `mkfifoat` reopens its
just-created FIFO with a single `O_RDWR` flag (one bidirectional handle; two
separate blocking ends would need non-blocking tricks). The `--mode` rule for
the same builtin family: every create builtin ends with a reopen of the object
it just made, and the kernel stores the requested mode as `mode & ~umask`, so
the default must be the coreutils value — `0777` for `mkdirat` (a directory
needs the owner `x` bit for path lookups through the exported fd:
`0666 & ~022 = 0644` is a directory you cannot create files in by path) and
`0666` for `mkfifoat` and `openat2 --flags O_CREAT`. The builtin must **not**
pre-mask the mode: the kernel applies the umask, and the builtin only reads it
(`sys::umask::get()`) to *predict* the stored value. A mode whose masked value
lacks the bits the builtin's own reopen needs (`r|x` for `mkdirat`, `r|w` for
`mkfifoat`) is rejected in parse by `builtins::mode::require_reopenable`:
predicting the kernel's `EACCES` (13) beats relaying it, because the relayed
version runs after the object is on disk with no fd captured, and a bare errno
reads like a permission problem — the guard names `--mode` and `umask` and
creates nothing. Pin modes in e2e tests by putting `umask 0o022` as the first
command of the script (the shell applies it with `umask(2)`, forked builtins
inherit it, and `sys::umask::set` keeps the cache in sync); builtins unit
tests run with the cache uninitialized (`get() == 0`, so effective ==
requested) and assert pure bit boundaries. Never call `sys::umask::set()` in a
unit test: its `debug_assert_eq!` fires when the cache was never initialized
(nextest runs debug profiles) and it changes the umask for every test running
concurrently in the same binary.

## A cmsg control buffer sized by arithmetic has an unobservable over-reserving mutant and a silent stack-overflow twin (net sendmsg/recvmsg)
In `unsafe/sys/src/net/cmsg.rs` the two sizes were arithmetic: `cred_space()`
was `(size_of::<cmsghdr>() + size_of::<ucred>() + 7) & !7` and `MAX_CTRL` a
sum of two spaces. Their `+`→`*` mutants over-reserve the recv control buffer
(e.g. `MAX_CTRL` 320 → 11200), and `recvmsg` hands the kernel the *needed*
size as `msg_controllen` (computed from `max_fds`, not from `MAX_CTRL`) while
the kernel writes only as much control data as the message actually carries,
so over-allocation is invisible — which is why the four `+` mutants were
accepted, not chased, at the time; re-checked against `--list` for task #569
and no site of that old arithmetic remains. The `+`→`-` twins are different
animals: `cred_space` `-` (→16) truncates the cred cmsg in a combined fd+cred
receive and is killed by `test_recvmsg_creds_with_fd`; `MAX_CTRL` `-` (→240 <
the 280 a 64-fd rights cmsg needs) is a
**silent stack overflow, verified unkillable** — the wrapper still passes
`msg_controllen = 280`, stable rustc enables no stack protector, the 40
overflow bytes land inside the wrapper's own frame, and because the kernel
writes the *real* fd values there the cmsg walker reads exactly those bytes
back, so every assertion of `test_recvmsg_max_fds` and the whole 409-test sys
suite passes under the mutant. Both families are gone (task #466) without
paying for a sentinel canary on every `recvmsg`: the sizes are now `size_of`
over `#[repr(C)]` layout types (`CredCmsg` = 32, `CtrlLayout` = 304 — the same
numbers the arithmetic produced, with no operator left to mutate), and the
safety direction is a compile-time fact (three asserts:
`size_of::<CredCmsg>() == 32`, `MAX_CTRL == 304`, and
`MAX_CTRL >= rights_space(MAX_FDS) + cred_space()`), so a layout that shrinks
is a compile error with a name on it instead of a 40-byte overflow into the
wrapper's frame. `test_recvmsg_max_fds` still earns its place pinning the
max-size path against size-math regressions. **Rule:** for a buffer whose size
the kernel is *told* and must *fit*, arithmetic is a mutant family whose
dangerous direction no test can see; make the size a type and assert the fit
(CATCHING_MUTANTS rule 20).

## Slice the word vector, its quote mask, and its quoted-flag vector with the same offset
`CommandLine` keeps `args`, `args_mask` and `args_quoted` as parallel,
equal-length vectors: `args[i]` is described by `args_mask[i]` (per-byte quote
mask) and `args_quoted[i]` (the word's raw span contained quotes). Any
dispatcher that drops leading words — the binary in `exec`/`become`, the
`builtin` keyword, the `set`/`--` flag, the `timeout` keyword — must slice
**all three** by the same offset. `replacer/external.rs` passed
`args.get(1..)` against the *full* `args_mask`, so every argument carried its
predecessor's mask and `exec printf "[%s] " x "a b"` word-split both the
quoted format and the quoted argument. The defect is silent for single-word
commands, which is why it survived. A missed third slice is just as silent —
it disables the quoted-empty-word fix (task #76) for one path with no error.
Correct sites to copy from: `replacer.rs` (`.get(2..)` on all three),
`intercept/set_positional.rs` (`.get(1..)` on all three),
`intercept/timeout_cmd/parse.rs` (`.get(2..)` on all three). Rule for the
regression test: pin the *offset*, not just the symptom — use words with
**different** quoting (one fully quoted, one not), otherwise an off-by-one and
an off-by-two slice are indistinguishable.

The same rule at struct granularity (tasks #549/#550): the parallel carriers
are now **named fields of one struct** — `word`, `mask`, `spans`, plus the raw
`start`/`end` — so any method that shifts the word must shift every carrier in
the same step. `Token::take_open_paren` moves byte 0, mask bit 0, every
closed-span index (`saturating_sub(1)`) and `start` together — exactly the
shape task #321's rule predicted. Pins:
`parse/token_word/tests.rs::take_open_paren_answers_with_the_exact_shifted_tuple`,
`parse/tests.rs::test_token_mask_is_parallel_to_the_word`,
`parse/token/tests.rs::empty_quote_pairs_record_their_closing_index`.

## An empty quoted region contributes no bytes, so the per-byte mask cannot say "this word was quoted"
The tokenizer stores a word as its unquoted bytes plus a per-byte quote mask
parallel to them. A quoted region that expands to nothing — the `""` in
`""$(true)` — contributes **no bytes** to either, so the mask of `""$(true)`
is all-`false` over `$(true)`, indistinguishable in shape from an unquoted
word. `fully_quoted` (an empty or all-`true` mask) therefore cannot serve:
`""$(true)` is not fully quoted (the middle is unquoted), and the empty-mask
case it does catch (`""` alone) is already one word via the fast path. The
information has to come from the raw token span: `end - start > t.len()` ⇔ the
word contained quotes *or escapes* (an escape like `"a\"b"` keeps both bytes,
so the span is longer too — intended, since bash keeps such a word whole as
well). That derivation lives once in `parse/word_quoted.rs` and is carried as
a per-word `Vec<bool>` (`CommandLine.args_quoted`, `ForBlock.words_quoted`)
alongside `args`/`args_mask`; `substitute_args` and `expand_for_words` use it
to turn "zero fields after splitting" into one empty word (bash:
`set -- ""$(true); echo $#` → 1), **except** for a fully quoted whole-word
`$@`, whose mask is all-`true` and which *is* the positional words, so an
empty deque yields none at all (task #219 — see
"The quoted-empty rule must not fire on a fully quoted whole-word `$@`"). Do
not "fix" the span test into a quote-only test — the escape bytes are
load-bearing.

## A keyword word is gated on its raw span, and the span scan stops at the word break

POSIX §2.9.1 recognizes a reserved word only when it is unquoted, and
fdshell's gate is `keywords::quoted::quoted_word(line, word_end)`: the quote
bytes of the word's own raw span. It is **called**, never re-derived — keyword
recognition opens with it through `keywords::quoted::keyword_is_quoted` (byte
level: block-depth scan, closers) and the token level reaches it through
`parse::word_quoted::keyword_word` (dispatch openers, the `in` searches, the
definer, braces), because a byte-identical private duplicate of a quoting rule
is what drifts (task #323). **The gate measures the keyword's own bytes**
(task #413): a word carrying a byte that breaks it is a keyword *glued* to an
operand, the row's matched literal prefix proves those bytes carry no quote
byte, and what sits behind the breaking byte is the operand's — bash splits
the word there, so `done>f` and `done>f"f"` are one keyword word either way.
Only a word that is nothing but its keyword is measured on the span. That
proof is the **byte-level** readers' alone: the token-level reader hands the
gate quote-removed text with the *raw* span end, so its `word.len()` is not
the span's length and the keyword's own bytes have to be located in `line` — a
fully quoted word whose text carries a break byte (`"done x"`, `"fi>y"`) then
reads its own bytes, finds them inside the quote, and stays data as bash does;
taking the length off `word` instead moves exactly those words, silently. Pin
both answers:
`keywords/kind/tests.rs::closers_carry_their_block_closer` (glue, quoted
operand, `>>`/`>&`),
`keywords/kind/tests.rs::a_glued_opener_with_a_quoted_operand_is_scored`,
`keywords/kind/tests.rs::a_quoted_keyword_word_stays_data_at_the_gate`,
`keywords/kind/tests.rs::the_gate_of_an_unalignable_word_is_the_row` (the pin
that sees the alignment fail), e2e
`tests/block_redirect.rs::a_glued_closer_takes_its_redirection` and
`tests/block_redirect.rs::a_quoted_keyword_word_in_a_block_stays_data`; the
non-glue answer stays pinned by
`keywords/kind/tests.rs::non_keywords_and_the_time_prefix`. The per-byte mask
and `fq` are **not** the gate: `""if`/`''if` carry no mask bit on the keyword
bytes and are command words in bash (rc 127); `i"f"` is quoted but not fully
quoted (bash: `if: command not found`). A `\if` word needs no arm: its text is
`\if`.

The span scan stops at the byte that breaks a word, and that set includes `(`
and `)`. Consequence: the **POSIX definer token carries its trailing `(`**
(`f'oo'()` tokenizes as `foo(`), so a scan from the token's end breaks on that
`(`, never reaches the quote bytes before it, and `quoted_word(line, end)`
calls a quoted word unquoted. Both granularities need a fix: `is_definer`
pairs the span test `word_quoted` (span longer than the text ⇔ quotes *or* the
glued `(`) with `quoted_word`; at byte level
`keywords::function::function_def_name` measures the **name's own bytes**
(head minus its `(`, or the name word's end in the keyword form), since that
rule is the recognizer the quote-removal rewrites feed — ungated,
`function 'f'() { … }` defined `f`. Pin both: `f'oo'() { :; }` kills only the
token level, `function 'f' { … }` only the byte level.

Gating a keyword is a parity win only where a command of that name exists:
fdshell has `time`/`wait` builtins, so their quoted forms already match bash.
With **no** builtin of the name the site stays quoted-blind **permanently**:
`break`/`continue`/`return`/`umask`/`unset` are parse keywords, and the
decision has a mechanism. A command **argument** is an expansion surface, so a
builtin's argv receives `%f` as the fd's *number* (measured: with `%f` bound
`echo %f` → `8`) and `unset %name`, a documented feature, would close nothing
— reading the raw token word is why the word is a keyword. `LoopControl` is an
in-process return value, so a `break` builtin in a forked pipeline stage ends
the child silently and controls nothing; the visible `not found` is the honest
failure. A quoted-only gate leaves **two implementations of one rule**, so one
command answers differently by spelling (`'break' 1` rc 0 from a builtin,
`break 1` rc 1 from the keyword): quoting must not change what a command
means. Fences:
`tests/quotes.rs::the_quote_bytes_of_a_control_keyword_are_transparent`,
`tests/quotes.rs::a_quoted_break_and_continue_still_control_the_loop` (a gate
prints `after` where bash prints nothing),
`parse/detect_keyword/tests.rs::the_quote_bytes_of_a_control_keyword_are_transparent`;
cost: `tests/quotes.rs::the_five_names_have_no_builtins_pinned`
(`command umask`, `builtin break` rc 1, owner #473, closed).

**A byte-level gate must be fed the byte its own word starts at.**
`function_def_name(word, line, start)` walks `line` from `start`, so a caller
handing it *trimmed* text with the run's **untrimmed** start shifts the walk
left by the leading whitespace: `segment/group/prefix.rs::definer_at_run` did,
and the multi-line `function 'f' { … }` verdict flipped with the
**indentation width** — a verdict that moves with the indentation is the
signature of a misaligned byte offset. The sibling scan carries the term
already (`keyword_block` seeds with `start + leading_ws + kw_len`, see
"A block-keyword scan seed must measure the keyword, not the prefix"); the
definer needs it identically: each caller aligns itself (`segment.rs`,
`block::open_block`, `definer_at_run`; `midrun::span_end` by construction)
with `keywords::leading_ws`. Walk, don't sum: `head_len + gap + len` against
trimmed text is what hides the shift. Pin `start > 0` with a gap ≥ 2, the only
measurable shape, and the multi-line quoted-definer **stdout**
(POSIX_COMPATIBILITY.md: the body runs as a group statement).

## Token spans are the contract of the pre-parse rewrites: every word boundary must move `start` as well as the word flags
Every branch that ends a word must advance the tokenizer's `start` position in
addition to clearing the word flags (`word_reset` in `parse/token/step.rs`
clears only flags; `start` is the position half). The `|` arm reset the flags
but not `start`, so a word after an *unspaced* `|` inherited the previous
word's start (`a|b` → `b` spanned `(0,3)`). Task #83 filed it as
"latent, not user-observable" after checking the caret errors (which use the
live `pos` counter) and `semi::token_range` (first-token start); the real
consumers were the pre-parse rewriters, which slice the line with exactly the
token spans and run on every line: `alias_expand` (`command_positions` returns
the token after each `|` *with its span* and `expand_at` replaces that byte
range — `alias g=…; echo hi|g` rewrote `hi|g` and deleted `hi|`) and
`brace_expand::rebuild` (per-token `line[start..end]` + re-emission of the
`line[pos..start]` gap — a `start < pos` gap slice is invalid and the span
covers already-emitted text, so the prefix was duplicated: `echo hi|b{x,y}` →
`echo hi| hi|bx hi|by`). Rule: when auditing a span/index bug, grep for every
reader of the tuple element, not just the one the symptom names.

## A `saturating_sub` in a stage-index comparison aliases two different stages
`if j == i.saturating_sub(1)` in `pipeline/child.rs` matched `j == 0` for
**both** `i == 0` and `i == 1`, so the first pipeline stage's stdin was wired
to its own output pipe and `cat | cat` deadlocked. A saturating clamp is the
wrong tool for "the element before index `i`": it collapses the boundary case
onto the first element. Write the relation so it cannot hold at the boundary
(`j + 1 == i`) — the extra `i > 0` guard that looks clarifying is dead logic,
and both of its mutants (`> → >=`, `&& → ||`) were equivalent on the old
spelling; re-checked against `--list` for task #569, the guard is gone from
the source and the family left with it. A cheap, hang-free regression probe
for a miswired fd: have a builtin `statx` (or any non-reading inspector)
report `/proc/self/fd/0` as the *first* pipeline stage and assert on
`kind=`/`size=` — a read-based probe can only fail by deadlocking.

## A keyword that opens with `((` must be recognized on raw bytes, and the boundary scan must honour paren depth
The `((expr))` arithmetic command cannot be a token-level keyword: the
tokenizer splits `)` into a separator token and `|` into a pipe token, so
`((1+2))` reaches dispatch as the word `((1+2` and `((x|y))` as a two-stage
pipeline — no token rule can recover the expression. It must be detected in
`parse::inner_parse` on the *trimmed raw statement bytes* before
`tokenize_statement` (a leading `((` + trailing `))` ⇒ the keyword; a leading
`((` without a close ⇒ a clean parse error). The second half of the trap is
the cond-list splitter (`cond::next_boundary`), which cut on `&&`/`||`
*before* any parse and ignored paren depth, so `((a||b))` was sliced into
`((a` and `b))`. The `ScanState` already tracked `$( … )` depth; extending
`advance` to consume a top-level `((` pair (raising the same `paren_depth`)
and gating `next_boundary` on `paren_depth == 0` fixes the keyword **and** two
pre-existing breakages (`$((a||b))` and `$(cmd && cmd)` both failed to parse).
The same depth counter is what `scan::heredoc::operator_delims` already gates
on, so `<<` inside `((1<<2))` is no longer misread as a here-doc operator. A
single bare `(` still opens no depth, so ordinary word/paren splitting
(`echo (a) && echo b`) is unchanged.

`[[ … ]]` (task #457) is the same keyword at a third granularity, and it
**reuses the one counter instead of adding a field**: a bare `[[` raises
`paren_depth` and a `]]` above zero lowers it (`scan/advance/bracket.rs`), so
the body is opaque to the segment, cond and heredoc scans for free and
`[[ ( a ) == a ]]`, `[[ $(f) == x ]]` balance through the nested arms. The
opener and the closer are gated as **words**, not byte pairs — `[[a]]` is the
command word bash cannot find either, and `[[ a]]` is bash's syntax error — so
`detect` reads `[[` + whitespace and `whitespace` + `]]`. What the shared
counter costs is the one shape it cannot tell apart: a `]]` written *inside*
another open region lowers that region's depth (saturating, so no underflow).
Its own grammar then owns `&&`/`||`/`!`/`( )` and reads its primaries from the
`test` registry, while `==`/`!=`/`=` are intercepted before the lookup and
matched with the `case` pattern surface — LESSONS: "Word patterns have no
`FNM_PERIOD` rule" — so a pattern operand is `substitute::pattern::word`, not
an argument word.

## The arithmetic `for` is a second raw-byte keyword: the token layer cannot see `(( … ))`, and its clause split is the byte scan's
`for ((i=0;i<3;i++))` reaches `dispatch_keyword` as the words `for`, `((i=0`,
`;`, `i<3`, `;`, `i++`, `)`, `)`, `;`, `do` — the tokenizer splits every `)`
into a separator token and reads a `|` as a pipe, so no token rule recovers
the three clauses (the same reason the entry above gives for `((expr))`).
`parse/for_block/arith/region.rs` therefore measures the region on the
statement's raw bytes with `ScanState::advance`, the existing opaque-region
rule: consume the `((` pair, walk until the depth returns, require the byte
there to be the pair's second `)`. The clause cut reuses `scan::boundary`'s
separator predicate plus the `;`-byte test, because the separator is a `;`
**or** a newline and bash cuts clauses on `;` only: `for ((i=0;\ni<2;\ni++))`
is the loop, `for ((i=0\ni<2\ni++))` is its
`syntax error: arithmetic expression required`. Exactly three clauses, each
optional (empty cond = true, empty init/step = no-op), and the shapes bash
rejects (`((i=0))`, `((i=0;))`, `((i=0;i<2;i++;))`) stay parse errors — a
region that runs forever is the hang this shape invites.

The `do … done` tail **is** token-level, and the two layers join by byte
offset: take the tokens starting at or past the region's end, drop the **gap**
— at most one real `;` byte, then any run of newline tokens — and require
`keyword_word(…, b"do")` (task #400: bash gives this tail one
`simple_list_terminator` slot and absorbs newlines **behind** it, so
`)) ;\ndo`, `))\n\ndo`, `)) ;\n\ndo` and the gap's two `{ …; }` twins run —
measured, rc 0). The raw byte is the whole rule, exactly as on the clause cut
above: the tokenizer folds a `;` byte and a newline into one `;` token, so
without the byte test a `;` run and a newline run collapse into one set and
bash's rejections are lost — `; ;`, `;;`, a `;` **behind** a newline, and the
`&` that `is_list_terminator` counts stay parse errors (bash rc 2, measured).
The rule is this tail's own — the word-form `for`, `while` and `if` are looser
than bash at the same spot — and the same gap stands in front of the `{` of
task #394's group body, which is the rule decided once, as #394 asked. Task
**#559** made the word-form `for` measure this same rule at the same spot (its
list gate reads the run from the slice's end), so the byte test and both run
directions now have one owner, `parse/semi/gap.rs`, with the byte as data. Pin
both sides:
`parse/for_block/tests.rs::a_run_of_terminators_before_the_body_keyword_is_accepted`,
`parse/for_block/tests.rs::a_gap_that_breaks_the_run_stays_a_parse_error`,
`safe/fdshell/tests/loops.rs::c_style_for_a_terminator_run_before_the_body_matches_bash`.
Swapping the gap walk's two byte constants (the `;` slot and the newline run)
looks like an equivalent mutation and is not — measured on the branch: it
loses `))\n\ndo` and the pins above kill it, as they kill a byte test dropped
entirely (which folds `;` and a newline into one set and accepts `; ;`, `;;`
and newline-then-`;`). Two offset details are load-bearing. (1) The region end
is the byte after **both** closing parens, not after the first: the tokenizer
emits a `;` token *for the closing-paren byte*, so ending after the first
paren would leave `)) ; do` with two leading `;` tokens (and reject bash's
accepted spelling), while ending after both excludes the paren token by its
start offset and makes `))do` (glued), `)) do`, `)) ; do` and `))`+newline all
one rule. `)) ;; do` and `)) ; ; do` keep two `;` and are rejected, as bash's
rc 2 pair does. (2) The body text is built with `part_text(text, body_tokens)`
on the **statement's** `ScriptText` and statement-relative token offsets (the
word form's rule); re-tokenizing a tail slice would shift every heredoc region
offset.

The hook is in `parse/dispatch.rs`'s `is(b"for")` arm, not in `parse.rs`:
`dispatch_keyword` is the single entry both the statement path and the
pipeline-**stage** path (`parse/pipeline/stage.rs`) share, and `parse.rs` sits
at 89 LoC (STYLE 2.3 band) and never sees a stage. In the statement path the
detect runs *before* `heredoc::layout` counts the specs, so a `<<` shaped byte
inside the region (`i<(1<<2)`) claims no heredoc; the stage path counts them
first, and that predicted spec-share desync measured as **bash parity** (`echo
a | for ((i=0;i<(1<<2);i++)); do cat <<B; done` prints the body once per
iteration in both, pinned as
`c_style_for_a_stage_with_a_shift_and_a_heredoc_is_bash_parity`) — the pair of
the `(( … <<` count rule recorded above, and pinned so a future spec-cursor
change shows up.

Run side: the clauses are evaluated by `arith::eval` **in-process**, exactly
as `((expr))` does, so the loop var survives the loop in the parent and dies
with the fork in a stage. `continue` runs the step and re-tests the condition,
`break` skips the step (`AtLevel::Stop` breaks before it), `break
2`/`return`/errexit propagate through `AtLevel::Outer` without stepping. The
status is the body's last command, and `0` when the body never ran — task
#164's rule, so a clause evaluation must never touch `last_status` (only
`arith::eval`, no `set_last_exit`).

Measured divergences (bash 5.3.9), all pinned in
`safe/fdshell/tests/loops.rs`: every parse rejection is rc 1 here against
bash's rc 2 (the repo-wide convention); a clause that is not valid arithmetic
ends the loop with rc 1 like bash's (no body printed), and the `#
c`-in-a-clause shape is **parity** — the byte scan has no comment rule inside
the region, so the region stays closed and only the step's own arithmetic
fails, `0` then rc 1, where bash prints `0` then its
`((: i++ # c: arithmetic syntax error`. The statement-level unclosed-`for`
check (`script/unclosed.rs`) fires **before** this parser for whole
statements, so `for ((i=0))` reports `'for' is missing its closing 'done'` and
`ArithForMissingCloseParen` is reachable only from a fragment (a stage, a
mid-run part, a unit call).

Task **#394** closed the `{ …; }` body: bash's `for_action` ends with a
compound list, so a group opener written behind the region is the loop's body.
One byte rule answers both sides of it (`keywords/kind/arith_for.rs`): the
recognition-table row — the text behind the `for` word is a closed region with
the opener behind it, through the one `;` the tail rule allows — answers
**no keyword**, so the brace pair nets zero in every scorer and no `done`
frame is opened; the run gate's twin — the whole run is the head and the
opener stands behind the run — is what opens the block, and `span_start` pulls
the head into the span, the `time [-p]` prefix's design, so the parse layer
sees one statement. The parse path hands the tail to
`parse/group_block::tokens_to_group`, and from there the **group's** rules
answer the body: its `;`-before-`}` terminator, its emptiness rule, its
trailing redirections, its quote gates. Inheriting them also inherits the
group layer's pinned divergences at the positions it never claimed — a pipe
behind the body (`unexpected pipe`), the loop behind a pipe
(`group is missing a closing brace`), a here-doc in the body, a trailing `&` —
bash runs all four, fdshell reports the group's own error, pinned in
`safe/fdshell/tests/loops.rs`.

Task **#518** gave that byte rule its **comment arm**: a `#` row standing in
the gap between the region and the body keyword runs the loop for bash (`a a`,
rc 0, measured on every spelling), and the arm belongs in
`keywords/kind/arith_for.rs` alone *for a statement* — the tokenizer drops the
comment row before the parse walk (`parse/for_block/arith/tail.rs`) ever sees
it, which is why the `do`-body spellings of the same family already worked
with no code anywhere. The arm is the shared `scan::boundary` gate
(`Boundary::Comment`) plus `comment_end`, which lands **on** the newline that
ends the comment, and its position is load-bearing: the one `;` slot stays
**before** the comment rows, because that order is what keeps bash's rc-2
family rejecting — the comment-**before**-`;` row, the quoted `"#"` row, the
escaped `\#`, the `#` glued to a word, and the comment that swallows the
body's brace. The brace search `brace.rs::brace_block_behind_a_head` needed
the same arm: a brace written *inside* comment text is not the body's opener
(byte scanners are blind to comments), and the pair that differs only in
whether the comment's text carries a brace is the detector — bash runs the
definer twin `f()` + `# c {` + `{ echo a; }` + `f` as `a`. Pinned at
`keywords/kind/arith_for/tests.rs`,
`brace/tests.rs::a_comment_row_hides_a_brace_written_in_its_text`,
`parse/for_block/tests.rs::a_comment_row_in_the_gap_is_bash_parity` and
`safe/fdshell/tests/loops.rs::c_style_for_every_spelling_of_a_gap_comment_matches_bash`.
**The cond path is closed** (task **#560**, bash parity): the run gate gained
the cond arm — the run's tail after its last `&&` / `||` is the head, the same
run-tail rule `segment/group/prefix.rs` has read from the brace side since
**#394**, now read at the run's end — with the opener standing behind the
whole run and the `;` slot still **before** the comment rows (the load-bearing
order above). The cond parse needs **no** comment arm of its own after all:
the token list the tail walk (`parse/for_block/arith/tail.rs`) receives for a
cond part carries **no** token for a comment row — the tokenizer's drop serves
the cond path exactly as it serves the statement path, probe-verified on the
full suite — so `parse/semi/gap.rs`'s header
("Comment rows need no arm in either direction") stays true for the walks it
owns and nothing is to be re-added there. The family is pinned at bash's
measured values in
`safe/fdshell/tests/loops.rs::c_style_for_a_gap_comment_in_a_cond_list_is_bash_parity`;
the no-comment row keeps the proof that this is the cond path (it diverged
before the comment arm existed), and the two rows that keep diverging — the
loop behind a pipe (the group layer's inherited error) and the `true ||` row
(fdshell runs the body where bash skips the operator's right side) — are
pinned there at fdshell's measured value naming bash's.

Filed, measured, do not re-open blind: **#395** the spaced step `i ++` is
**parity** on both spellings (`i ++`/`++ i`, `i --`/`-- i`), pinned by
`safe/fdshell/tests/loops.rs::c_style_for_a_spaced_step_matches_bash` and by
`safe/fdshell/tests/arith.rs::arith_spaced_increment_spellings_match_bash`;
what it measured is the **fork-boundary** rule, shared by the glued and the
spaced form and pinned by
`safe/fdshell/tests/arith.rs::arith_increment_side_effect_stays_in_the_command`.
Mechanism: the lexer joins an operand to its `++`/`--` from the token stream
(postfix) and by whitespace-skipping lookahead (prefix), so whitespace cannot
separate the pair; only the same-command observation separates a parse claim
from the fork deviation, and it shows glued and spaced agree. **#396** the
glued `for((…))` has **landed** with the boundary rule (see
LESSONS: "The metacharacter boundary is a keyword-word rule"), **#397** a
`${…}` inside a clause **landed** with the pre-expansion splice through the
word path's non-split substitution entry (the scanner is the shared
`region_scan/brace.rs`), and the redirect-after-the-closer family **#298**,
since closed by `parse/block_tail.rs`.

## The metacharacter boundary is a keyword-word rule: one byte set, one reserved list, read at both granularities (task #396)
Bash's tokenizer ends **every** word at a metacharacter; fdshell's word
segmentation does not, and the open general break stays the work of tasks
**#316/#470/#422/#499**. What task **#396** adopted is the **narrow** rule:
the boundary applies only when the accumulated word is exactly a word of the
one reserved list (`safe/fdshell/src/keywords/reserved.rs`), read through the
one byte set (`safe/fdshell/src/bytes.rs::word_break`) at **both**
granularities so they cannot drift — the byte scans (the scan-back in
`safe/fdshell/src/keywords/quoted.rs`, the recognition boundary of
`safe/fdshell/src/keywords/kind.rs` as measured by
`safe/fdshell/src/segment/block/length.rs::opener_len`, the clause scorer
`safe/fdshell/src/keywords/position/clause.rs`) and the tokenizer's split arm
(`safe/fdshell/src/parse/token/step/keyword.rs`). A second word-break list or
a second keyword list on either granularity is the drift this entry exists to
prevent. **Not part of the rule:** the definer's glued `(` token (a
non-reserved name — `f'oo'()` and `function 'f'` keep their word, as that
rule's pins insist), and gated words — a quoted or escaped keyword keeps the
word whole (POSIX §2.9.1, the raw-span gate of
LESSONS: "A keyword word is gated on its raw span"). `wait` and `time` are
**not** on the list (`wait` is no bash reserved word, `time` a prefix), so
their glued spellings answer what they answered before. Pins:
`safe/fdshell/src/keywords/reserved/tests.rs` (the list),
`safe/fdshell/src/parse/token/tests.rs` (split and gates at token
granularity), the glued `for`/`if`/`while`/`until` family in
`safe/fdshell/tests/loops.rs`, and the glued-closer and definer families in
`safe/fdshell/tests/block_closers.rs` and `safe/fdshell/tests/group.rs`.

## `next_boundary`'s `run_start` reset is load-bearing for block text: word state, and (since #234) the region anchor
The `;`/`\n` `run_start` reset in `cond/boundary.rs::next_boundary` is
load-bearing **for block text** in two ways. (1) It clears `word_active`, so a
closer written at the start of a physical line is scored
(`state.at_word_start()`), and it anchors the group-opener rule
(`group_at_run`: a brace opens a group only at a run start). Forgetting the
reset swallows a block's trailing operator into its text. (2) Task #234
replaced the `heredoc::skip` window with a region walk anchored at the
**physical line start** of the run (`cond/boundary/body.rs::regions` →
`line_bodies_for_line`), which is what makes the pinned
`tests/heredoc.rs::block_heredoc_cond_run_and_and_in_body_splits_part` split
survive: block text (`if … fi`) travels whole through `run_cond_list` with its
condition bodies inside the span, so a `;`-terminated `<<` in a block
condition (`if cat <<X; then`) has its bodies on the block text's following
lines. Before #234 that was only visible through the run window — with it, the
region scan always sees the `<<` of the physical line and walks the body
region: its top-level `&&` splits the part (rc 1 `missing 'fi'`, bash rc 2),
while every other region byte stays opaque. Top-level statement segments are
not affected by either mechanism, because their part text is a subslice of the
command bytes only — the body regions travel separately as `run_cond_list`'s
`bodies` (Task #79) — so `next_boundary` never sees a `;`-terminated `<<` run
with a body at top level; the killing case is the block wrapper. The split
pins are `block_heredoc_cond_run_and_and_in_body_splits_part` and
`block_body_heredoc_delimiter_line_operator_is_region_data` in
`safe/fdshell/tests/heredoc.rs`; the top-level window semantics are covered by
`heredoc_after_semicolon_word_drives_boundary_skip` and
`heredoc_attached_operator_before_semicolon_is_not_a_delimiter`, which the
region anchor keeps green unchanged.

## A word-start `#` ends at its newline: the cond scan must land *on* it, not past it
A `#` at a word start comments out the rest of its **physical** line, so no
`&&`/`||` written in comment text may split a cond list (bash). The cond-list
boundary scan (`cond/boundary.rs::next_boundary`) is a byte walk with no token
layer under it, so the rule had to be added there: at a word start
(`state.at_word_start()`, the same gate the block scorer uses — a `#` inside a
word (`done#c`, `x#y`) stays data, and a `#` in a quote / backtick / `$( … )`
region is covered by the existing bare-guard) skip the comment with
`scan::comment_end`. Only the **keyword-block** paths showed the defect: the
segment scanner ends a *plain statement* at the `#`
(`segment/group/span.rs::statement_end`'s `Boundary::Comment` arm) and a
`{ …; }` group ends there too, so their text never reaches `run_cond_list`
with a comment tail; a keyword block's span (and task #232's mid-run span)
carries the closing keyword's whole run, **comment included**, because
`scan_block`'s runs break only at `;`/`\n`/end-of-input (trap 1 of
"A keyword block is opaque to the cond-list split"). Fixing the split is
enough because the **parse layer stops at a comment inside a part's text**:
`… done # c ; echo after` was already parity, so once the operator stops
splitting, the comment's tail text is inert — pinned
(R4/`a_comment_tail_next_to_a_block_stays_inert`) so the day the parse layer
changes, the pin names #296.

**Landing *on* the newline that ends the comment is the load-bearing choice**,
and `scan::skip_comment` (which lands *past* it) is the wrong helper here: two
arms of the scan are keyed on the `\n` byte — the heredoc **region** arm
(`body::step`) and the **run-reset** arm (`run_start = i`, `place =
Place::Command`, `state.word_active = false`, the entry above). A
`;`-terminated operator line whose run ends in a comment (`if cat <<X; then #
c`) must still reach the region arm for its bodies on the following lines:
`boundary_of(b"if cat <<X; then # c\nbody && x\nX\nfi") == (26, false)` is the
pin, and landing past the newline turns it into `(35, false)` — that row is
the mutant-killer for this decision. Landing on the newline also keeps the
comment's own run in the run-reset arm, so the operator on the **next** line
still splits (`… done # c\n&& echo x` → 36).

The rule is shared, deliberately: `cond/boundary/gate.rs::gate_end` (the gate
of a short-circuited `||`) takes the same arm, because the gate's own `\n` arm
is the gate's end — a `;` written inside the comment must never end the gate,
since `run_cond_list` resuming there resumes **inside comment text**
(`true || if :; then :; fi # fi ; echo tail` ran `echo tail`; bash prints
nothing). And deliberately **not** shared:
`cond/boundary/body.rs::operator_in_region` gets no comment rule. A here-doc
**body** region is literal text — bash reads a `#` there as data, and the
split inside a block-carried region is pinned
(`tests/heredoc.rs::block_heredoc_cond_run_and_and_in_body_splits_part`).
Neighbours filed with their own owners, all pinned with their current result
in
`tests/cond_blocks.rs::a_comment_at_a_block_edge_keeps_the_filed_divergences`:
**#404** a `#` line inside a `{ …; }` body **landed** in task #404
(LESSONS: "A comment-terminated line ends a brace group's body, and no keyword block's"),
**#405** a word after the closing keyword **landed** in task #405
(LESSONS: "The closer tail's stop is load-bearing: only an ordinary word bails")
— the `fi x#y` row reaches the house rc-1 convention now, and only its glued
`done#c` row, where the closer never closes, stays pinned at its measured
value, **#406** a `&&`/`||` at the start of a physical line **landed** in task
#406
(LESSONS: "An operator that opens a physical line reports; the join needs a command on the other side")
— its `echo a # c` + `&& echo y` row reaches the house rc-1 report now, and so
does the comment-head row `if :; then` + `#c` + `&& echo y` + `fi`, because
the parse layer reads comment text only up to its newline and the body the
cond layer is handed opens with the operator, **#304** the region position
gate (**landed**: a region claimed by a word of the block's *body* is the
body's own data, and the `# c` row of that family is **parity** — its region
half closed here, its **statement-level** half closed by the
comment-terminated line of task **#333**, pinned in
`tests/heredoc.rs::a_comment_behind_a_heredoc_line_is_the_statement_level_parity`;
the redirect after the closing keyword is no longer a divergence — task #298's
block tail).

## The attached-vs-bare delimiter rule is a raw-byte rule, and a pre-parse protection match must allow the line's optional leading bytes
`<<-` (tab stripping) broke two assumptions that both keyed on the *word* the
tokenizer saw, not the raw bytes. (1) `parse/heredoc::operator::attached`
decided attached-vs-bare from the *unquoted* token text
(`t.len() > 2 || end - start > t.len()`), which cannot see the `-` marker
buried in the raw span: a bare `<<-` token read its delimiter as `-` (the
marker byte) instead of taking the next word, so `<<- WORD` and `<<- -`
mis-parsed. The rule must read the raw operator bytes —
`scan::heredoc::op::operator_delim` now returns `(strip, delim)` and feeds
**both** the byte scanner and the token parser through one `Operator`, so the
two levels cannot diverge (the LESSONS.md
"byte-level and token-level rule must agree" trap, made un-recreatable). (2)
`brace_expand::protect::heredoc_terminator_indices` matched the terminator as
the token whose start *equals* a `body_regions` end. A `<<-` terminator line
is tab-indented, so its word starts *after* the tabs and the equality match
failed — the "protect the terminator line" failure in reverse (the terminator
was brace-expanded and the heredoc looked unterminated). The fix relaxes the
match to
"the first token that follows the region end across leading tabs only"
(`terminator_word`); a plain `>=` is wrong, because it would protect a real
statement that follows a *blank* terminator line, which must match nothing —
so the gap must be tabs-only. General rules: a token-text predicate that
decides raw-byte structure (attached vs. bare) must read the raw bytes, not
the unquoted word; and an offset-equality match against a line start must be
widened to exactly the region the structure permits — here, leading tabs only.

## A received `SCM_RIGHTS` fd is always `CLOEXEC`, so a sender's `MFD_CLOEXEC` / `O_CLOEXEC` cannot be observed at the receiver
`recv_fd` passes `MSG_CMSG_CLOEXEC`, and the sender's copy is closed before
the caller regains control, so a capture-based test can only observe *effects*
of the other flags (a seal applied, a size set) — never the `CLOEXEC` bit the
sender requested. Pin the creation flags with an in-process test that creates
the object and checks the invariant (`LocalFd::verify()`, a successful
`set_seals`) — the same reason the sys-level `| EFD_CLOEXEC` wrappers need
their own `unsafe/sys/tests/` coverage. See
`create_flags_yield_a_cloexec_sealable_memfd` (unit) and
`memfd_exec_seals_before_exporting_the_handle` (builtins integration).

Pins:
`safe/fdshell/tests/fdcontract.rs::a_received_descriptor_arrives_close_on_exec`
(the hand-off's two shapes: the fork window's dup arrives with the bit clear
and does work relative to the number; the no-fork `exec` hands over the number
and the exec'd image keeps nothing).

## `connect` returns once the peer is queued in the listen backlog — it does not wait for the peer's `accept`
For both AF_UNIX and AF_INET stream sockets, `connect()` completes the
three-way handshake with the *kernel* (the SYN-ACK comes from the listener's
backlog, not from user space), so it returns as soon as the connection is
queued — the peer's `accept()` may happen later. This is what lets one fdshell
script be both client and server sequentially
(`listen @N %>%l; connect @N %>%c; accept %l %>%s` in a single script, no
backgrounding — `connect_listen_accept_in_one_script_abstract`). Only a *full*
backlog (or an unreachable peer, `ECONNREFUSED`) makes `connect` block/refuse;
a backgrounded `accept` is the non-blocking form for the *server* side, not a
prerequisite for `connect`.

## FICLONE uapi was redesigned in kernel 7.x: the new `_IOW(0x94, 9, int)` is issued on the *destination* fd, and the old number is removed
The pre-7.x `FICLONE` (`_IOR(0x94, 0x42, int)`) is removed — issuing it on
7.2.4 fails `ENOTTY` (25). The redesigned ioctl is `_IOW(0x94, 9, int)`
(0x40049409, `<linux/fs.h>`), issued on the **destination** fd with the
**source** fd as the argument; `libc` (0.2.186) exports the new `FICLONE`
constant, so the sys wrapper re-exports it and pins the number with a
compile-time `assert!(FICLONE == 0x40049409)` (`unsafe/sys/src/ficlone.rs`).
Verified constraints (C probes, btrfs): the destination must be open for
writing and the source for reading — both `EBADF`s are checked *before* the
filesystem, so they are deterministic on any host; a non-empty destination
larger than the source is refused `EINVAL` (no shrinking); an empty source is
a no-op that leaves the destination size untouched; a memfd source is `EXDEV`
(a memfd is its own tmpfs instance, so cross-device on any host). Same species
as the fs-verity >= 6.13 entry: the wrapper targets only the new interface
(probing the old number is out of scope), and the reflink e2e tests keep the
fs-verity skip discipline (skip on exactly `EOPNOTSUPP`/`ENOTTY`, hard-fail on
anything else) for non-reflink hosts.

## The heredoc "unterminated" search must start at the logical line end, not the run end
The REPL's "is this `<<` run unterminated?" check
(`scan::heredoc::unterminated`) takes a `(run_start, run_end)` and asks
whether the delimiter line has arrived. The tempting `run_end` is
`off + stmt.len()` (the end of the statement from `scan_segments`), but for a
**complete** heredoc the segment's span is the command line *plus* body *plus*
the delimiter line, so `off + stmt.len()` lands past the delimiter and the
search (starting at the run end) finds nothing, reporting a *complete* heredoc
as unterminated (the REPL would read a spurious continuation line). The
run-end must be the command line's **own** terminator — the first `;`/`\n` at
or after `off` (`repl/complete::cmd_line_end`) — which bounds the *operator*
scan only. The delimiter search itself starts at the **logical line** end (the
first unquoted newline at or after the run start, `line_end_after`; the buffer
end when the line is unfinished): since Task #79 a `;`/`&&`/`||` after the
operator does not end the body search — `cat <<EOF ;` is a continuation, not a
hard error, because the body is read after the whole logical line — so keying
the search on the run end (the `;`) would miss the body and report a complete
`cat <<EOF ;\nbody\nEOF` as unterminated.

## A trailing `|` is a hard parse error, not a REPL continuation — the pipeline parser cannot span a newline
The REPL's completeness check treats a trailing top-level `&&`/`||` as
"keep reading" (the cond-list splitter, `cond::next_boundary`, splits on them
and happily re-joins across a `\n`), but a trailing lone `|` is **not**: the
pipeline parser (`parse/pipeline`) requires the next command on the *same*
line, so `echo a |\nwc -w` fails `expected command after pipe` even as a plain
script. Including `|` in the continuation rule would make the REPL swallow a
continuation line and then fail anyway — worse than the immediate error. So
`repl/complete::top_level_op` detects only `&&`/`||`; a lone `|` stays a hard
parse error. (A lone `&` is no longer in that family: task #326 made it the
async operator, so `echo hi &` is **complete input** that executes at once —
the scanner consumes the `&`, and `& echo b` with nothing to terminate is a
*split-time* parse error, not an incompleteness.) General rule: a
"trailing operator continues" REPL rule is only sound for operators the parser
itself re-joins across a newline — verify each operator against the parser,
not against bash.

Task #367 put the **report** for `&&`/`||` on this same mechanism (bash
refuses the list at rc 2; fdshell reports its own message at rc 1), and four
points hold for any rule on this side. The report fires **before** any part of
the list runs — the house pre-pass shape, like `script.rs`'s `AsyncInvalid`
check — so a list bash refuses runs nothing here too. The physical-line-end
cut is the one shape that **continues** the list, and the join implementing it
has exactly one owner (task #492, the shared walk in `scan/last_op.rs`): the
report side calls that walk and never writes a second byte scanner. The
pre-pass reaches **one** scan pass, so a statement that already ran before the
failing list stays run (`echo z; echo a &&` prints `z` then reports, where
bash parses the whole input and prints nothing). And the family's pinned rc-0
rows in `cond_blocks.rs` and `block_bodies.rs` are the baseline every flip
must be deliberate about, naming its owner and quoting bash's measured value —
task #406 flipped exactly two of them (its own comment-edge row and the
line-initial row of `midrun_adjacent_shapes_stay_measured_divergences`, both
renamed to the rule that owns them now) and left the mid-text rows (`echo
a && && echo b`, `false || && builtin true`, `echo a || |`) at their measured
values, because its rule reads the operator that opens a **physical line**; an
**unrun** body (`while false; do echo a ||` + newline + `done`) stays 0,
because a body that never runs never reports.

## A single-quoted literal is stored in the double-quote escape form
Task #141 gave the tokenizer a single-quote state, but the quote **mask**
stays `Vec<bool>` — it is read by ~15 consumers (word splitting, globbing,
param-op patterns, clobber/redirect detection, `word_quoted`, `args_quoted`,
for-list words), and a per-byte quote *kind* would touch every one of them.
**Task #285 paid that bill**, and this warning was right in shape:
`Vec<MaskBit>` touched ~95 sites in 48 files (`CommandLine.args_mask`,
`ForBlock.words_mask`, `Assign.mask`, `Token.mask`, `substitute_arg(s)`,
`fold_mask`, `pattern_mask`, the redirect and `spans` carriers). What made it
mechanical is the discipline the entry predicts: keep **one accessor** for the
`bool` reading (`MaskBit::quoted()` / `mask::quoted_at`), so a consumer that
only asks "quoted?" changes type and nothing else, and let exactly one
function (`region_len`) read the three-state bit. `args_quoted`/`words_quoted`
stay `Vec<bool>` — they are per-word flags, not a mask — which is why the
change is 48 files and not the whole crate. So a `'…'` span is encoded as the
text the **double-quote arms** of the word readers produce: `\` → `\\`, `$` →
`\$`, `` ` `` → `` \` ``, every other byte verbatim, all with mask bits `true`
(the `` ` `` pair exists because the substitution pass reads an unescaped
backtick as a command substitution, so the literal backtick of a `'…'` span
must reach it in the same escape encoding `$` uses). Word text is read by
exactly two layers, and both decode that encoding to the literal bytes:
`substitute/arg.rs` (quoted arm, POSIX 2.2.2: `\$`→`$`, `\\`→`\`,
`` \` ``→`` ` ``, any other `\X` keeps the backslash) and
`bytes/fold.rs::fold_mask` (the path for a word that never reaches
substitution — a command name and a redirect target, each a *no-trigger* word
since tasks #268 and #278 moved those two positions to substitution surfaces,
and a `builtin`/`hash` name), whose quoted arm #141 aligned with `arg.rs` so
one rule decides both. The encoding is **mask-independent**: `\$`/`\\` fold to
the same literals under the POSIX 2.2.1 (unquoted) *and* 2.2.2 (quoted) arms,
so an assignment value is right with and without the mask — the paths are
`run_dispatch/assign_str.rs` and `run_env::expand_one` (mask-carrying since
task #217, and pinned mask-independent by
`tests/env_assign.rs::single_quoted_value_is_mask_independent`) and the
empty-mask `case_exec` (task #269); that is why #141 needs nothing from #217.
Consequences to remember when touching a scanner: (1) inside `'…'` there is
**no escape pair** (POSIX 2.2.3) — every `in_single` test must precede the `\`
arm, or a span's `\` swallows the next byte (`echo 'a\'` → `a\`, `echo 'a\b'`
→ `a\b`); (2) `$'x'` decodes — bash's ANSI-C quoting (task #156): the
`b'$' if peek == SQUOTE` arm is the span's **opener** (the pair contributes no
byte) and every decoded byte then goes through this same encoding, so
`echo $'x'` is `x`; only the `$"…"` half of the family keeps the POSIX-sh
reading (the README's divergence row). The scanners that track the span stay
blind to its contents and lockstep on its boundary through
`bytes::escape_applies`; (3) `fold` and `fold_quotes` read quote bytes off raw
text and `fold_mask` reads the mask — keep all three in lockstep: they are one
state machine (`fold_impl`) with three contracts (task #207 added
`fold_quotes`, the raw-text **quote removal** a heredoc delimiter word gets;
`fold` keeps the quote bytes and is now used by its pins alone).

## tokei 14 miscounts every line after a `b'"'` byte literal — quote bytes are `bytes::QUOTE`
The LoC gate (`tools/complexity.py`, tokei 14.0.0) parses Rust, and its parser
reads a `b'"'` byte literal as the *start of a string*: from that line on,
comment and blank lines are swallowed into the "string" and miscounted as
code. `parse/token/step.rs` measured 81 (true ~73) and
`brace_expand/gobbler.rs` 89 (true ~77) purely from this artifact, which had
parked them in the 80–90 band that task #85 cleared. The fix is structural,
not cosmetic: shared quote bytes live in `crate::bytes`
(`pub(crate) const QUOTE: u8 = b'"'`), so the literal exists exactly once, in
a file too small for the inflation to matter, and the scanners match on the
named constant (`QUOTE => …`, `c == QUOTE`). Do not write `b'"'` (or reach for
`0x22`) at scanner use sites: it re-introduces the miscount and silently
re-inflates the file's LoC by every comment/blank line after it.

## A POSIX `[[:class:]]` inside a bracket carries its own `]`, so the class must be recognized before the span is closed
A bracket expression's content is delimited by the *first* unquoted `]` (after
the special leading-`]`-as-member rule). A POSIX class such as `[[:alpha:]]`
contains a `]` *inside* the class, so a naive span finder stops at the class's
inner `]` and treats the rest (`alpha:]]`) as trailing members — the class is
silently mis-parsed and `[[:alpha:]]a` no longer matches `a`. The span walker
(`glob/match/bracket/span.rs`) must detect the `[:name:]` sequence (an
unquoted `:` opening a class, closed by `:]`) and skip past its inner `]`, so
the bracket's real closing `]` is the one *after* the class. The membership
side (`bracket/class.rs::class_contains`) then maps the class name to a byte
predicate. Keep the two in lockstep: a class the span walker recognizes but
`class_contains` does not (or vice versa) re-opens the divergence. Unknown
class names fall through to literal members (bash treats an unrecognized
`[:…:]` as the literal bytes), so `class_contains` returns `Option<bool>` —
`None` means "not a class, treat as literal" — not `bool`, which would force a
guess.

## A dense scanner split into a `&mut self` newtype must keep every arm's order and cursor advance

The #405 accepted-equivalent list for the bracket membership scan was written
against the *state* of that loop (`c = bytes[i - 1]`, `i` one past it), which
is what made its `close + 1` → `close * 1` mutant equivalent there. Task #455
re-derived it against the new shape and **killed** it: the mutant re-reads the
class's own closing `]` position, so a class followed by a range
(`[[:alpha:]-z]`) turns the byte after the class into a range start and
`glob/match/tests.rs::class_then_range_keeps_the_cursor_one_past_the_class`
fails on the `5` row. Task #437 moved that loop out of `bracket.rs::contains`
into a scanner newtype: `glob/match/bracket/member.rs` keeps the state
(`bytes`, `mask`, `i`, `c`, `start`, `end`, `negated`), the prologue and the
turn dispatcher, `member/arm.rs` holds the arms (`class`, `range`, `tail`);
the three exits `Step::Matched` / `Step::Stop` / `Step::Next` are exactly the
old `return !negated` / `return negated` + `break`, and each arm keeps its `i`
arithmetic verbatim. That is the rule: turning a dense loop into methods is
semantics-preserving **only** while every arm keeps its position in the turn
and its exact cursor advances. An arm reordered, or `i` moved by one byte,
breaks the invariant the equivalence argument of #405 rests on — and every
test can still pass, because the pins exercise outcomes, not cursor states. So
when such a split lands, the mutation Chore must **re-derive** that file's
accepted-equivalent list against the new shape (the old `bracket.rs::contains`
list, and this entry's site name, are history, not the current sites).

## A heredoc body is a property of the logical line, not of a contiguous span — split the layers and re-attach

A here-doc's body is not part of the command line's bytes: it sits
**after the whole logical line** (the first unquoted newline), in the order of
the line's `<<` operators, so `cat <<A && cat <<B` reads `A`'s body then `B`'s
— and a body may contain the *other* here-doc's delimiter (the delimiter match
is byte-exact per line, in operator order). No contiguous span of the script
contains both the command and its body in the order the parser expects, so no
amount of skipping inside one span works; the pre-#79 rejection
(`here-doc: missing terminating delimiter line`) was the honest failure of
that assumption. The fix splits the layers: the scanner keeps the bodies as
**separate regions** attached to the statement
(`Segment::Statement { cmd, off, bodies }`, from
`scan::heredoc::line_bodies_for_line` — each region spans the body lines
*plus* the delimiter line and its terminating newline, so a reconstructed
command parses as a contiguous heredoc). The execution layer **re-attaches**
them: `run_cond_list` takes `bodies: &[Vec<u8>]` in global per-line operator
order, each part gets its share (`take_bodies`, count = the part's byte-level
`<<` operator count), and `run_part` reconstructs `cmd bytes + \n + bodies`
before `run_one` — the parse layer never changes. Block conditions travel
through the block text instead: the block span extends past `fi`/`done`
**only when the first body region starts at or after the closing keyword** (a
condition-position heredoc); a body-position heredoc inside the block keeps
the old span. `parse::cond_bodies::condition_bodies` extracts the condition's
bodies from the block text — token offsets are relative to the *full* block
text, so the token-level operator scan must run over the full line, not a
condition subslice. Invariant: bodies are allocated in
**global per-line operator order** — the byte-level count (`operator_count`)
and the token-level layout (`parse::heredoc::operators`) must agree per part,
or the allocation silently shifts (the
"byte-level and token-level rule must agree" trap, extended from one operator
word to whole regions). The block's trailing body data is kept out of
block-structure scanning by truncating the token slice at the closing keyword
(`closing_keyword_index`, depth-based).

**Every consumer of a line's body stream first subtracts the operators that already claimed *that physical line*.**
Statements in `segment/line/flush.rs::flush_line` (`assigned` = the operator
count before the first run), a keyword block in `segment/block/keyword.rs`
(claims come from `parse/cond_bodies.rs::claimed_regions`: the block claims
regions `p..p+k`, `p` = the `<<` written on the block's line *before* the
block, `k` = the count in its command text), a condition in
`parse/cond_bodies.rs` (`skip` = the operators on the condition's own physical
line before it), an arm exactly like a condition
(`parse/cond_bodies::claimed_regions` is the extracted arithmetic,
`condition_bodies` its `ShortCStr` view), and `parse/part_text::part_text`
re-attaches them to the arm's text at the four arm-body sites (`if`'s `then`,
an `elif` arm, `parse_else_body`, the `while`/`until` body). The scanner
computes `p` where it is knowable — it has the physical line, `line_start` and
`start` — and the claimed regions travel as the segment's `bodies`, so in
**append mode** the span stops at the closing keyword's separator and never
swallows a neighbouring statement's text; the block arm hands the claimed
regions to `run_cond_list` as **bodies** and keeps only its command bytes as
the text, i.e. exactly what the statement arm does
(`cond/parts.rs::take_bodies` gives the part that owns the `<<` its own body,
`cond/part.rs::reconstruct` re-attaches it). Inlining the regions into the
block text instead re-splits the appended body on its own `&&` and leaves a
split-off heredoc part bodyless. **Extension mode** (bodies interleaved with
the block's own lines) keeps the forward-only span and carries no regions,
which is why every multi-line shape stays byte-identical. A trailing statement
on the block's physical line continues from the line's start, with
resume/floor following the keyword branch's rule (one shared `new_start` in
`segment/block.rs::open_block`), so it skips the regions the pre-block
statements and the block's operators already claimed — `resume = end + 1` as
the trailing line start is the defect (`cat <<X; f() { echo hi; }; f; cat <<B`
fed `f`/the tail the pre-block statement's whole body region). The `{ …; }`
**group** branch carries its **own** `new_start`/resume pair
(`segment/group.rs::open` with `segment/group/block.rs`), not the shared one,
and it must state the same rule: the resume keeps only the group's own
statement end, and a pre-block region belongs to the **floor** alone (its end
is at/past the physical line's end, so flooring a trailing resume with it
jumps over the line's trailing commands and re-opens the region — task #332,
where `cat <<E; { :; }; echo t` lost `echo t`). A function definition claims
**no** regions of the line's stream because its body is re-scanned from the
span's own bytes (a `;`-terminated heredoc *inside* a single-line body was
task #305), and `flush_line`'s `assigned` counts the span's operators — which
is exactly why the trailing statement's region skips them. Skip counts are
bounded to the physical line that owns the stream: a pre-block statement on an
*earlier* line claims nothing here (`line_start` is always a physical-line
start), which is what keeps the `&`-deferred flush case inert (a
`#`-terminated line defers nothing: #333 made it flush on its own line).

Threading the skip count into the condition as a parameter — the literal
reading of the task — adds a parameter to five shared signatures (`run_one`,
`parse`, `dispatch_keyword`, `tokens_to_if`/`tokens_to_loop`/`parse_elifs`)
and ~40 call sites for a number meaningful to exactly one kind of text;
slicing the region list where it is computed is the same arithmetic with none
of it. The append/extension discriminator is
`regions.first().0 >= token_range(slice).end` —
**the same predicate the block scanner applies at block granularity**
(`segment/block/keyword.rs:82`), so it must stay one rule at both
granularities: a copy per call site is where it starts to drift
(LESSONS: "A word-list rule lives at **two granularities**").

Consequences measured against bash 5.3.9, all pinned: an arm's rebuilt text is
self-contained, so a body line that is exactly `fi`/`done`/`else`/`elif` is
body data at arm granularity too; an unrun loop body never parses, so
`while false; do cat <<T; done` + bodies stays silent (rc 0, bash parity); an
arm slice on a line carrying an *earlier* arm's here-doc claims only its own
region (`elif cat <<C; then cat <<T; fi`); and an `&&` written in the
**appended body text** does not re-split the arm's text
(`if true; then cat <<T; fi` + `body && x` + `T` prints `body && x`, rc 0 —
`tests/heredoc.rs::single_line_block_body_heredoc_with_and_in_body_runs_the_body`),
because the block segment delivers its regions as `run_cond_list` bodies
exactly like the arm bodies do. The former divergence
"**incomplete** body stream yields no regions at all" is closed by task
**#364**: the rule now has no first-operator exception — the operator whose
delimiter line never arrived claims the rest of the stream **and** the parse
layer accepts the claim, printing its end-of-file warning — so
`if true; then cat <<T; elif cat <<E; then echo b; fi` + `bodyT` + `T` prints
`bodyT`/`T` at rc 0. What stays measured-and-pinned is the warning **count**:
bash parses the whole script and warns twice, fdshell parses per statement and
warns once (the `elif` arm that never runs stays silent), and the
condition-position rule
`condition_bodies_of_an_incomplete_line_stream_take_the_empty_tail` is the same
claim rule at the other granularity. Refactoring `cond_bodies.rs` for the
shared arithmetic must keep its window+skip pair (the physical-line anchor,
LESSONS: "A region window and the skip derived from it are one pair")
byte-identical: the accepted-equivalent mutants and their killers refer to
that pair, not to the extraction's callers. The rule holds at the **nested**
granularity too — a block body that is itself a block has its subslice sliced
by the same allocator
(`tests/heredoc.rs::nested_block_body_heredocs_before_condition_and_after_run_in_order`)
and its trace stays the command text
(`tests/xtrace.rs::a_block_heredoc_trace_stays_the_command_text`).

**The split, in one sentence: the allocator claims, the parse layer accepts.**
Claiming is the allocation's whole job — one entry per operator (found region,
end-of-file claim, empty tail), so the window/skip/count arithmetic stays
exact and the claimed body lines never run as commands. Accepting is the parse
layer's: an operator whose delimiter line never arrived **is accepted** — its
body is whatever the claim covers (empty when the stream left nothing) — and
the parse layer prints the end-of-file warning once per operator it decides
for (`warn.rs`, through `crate::io::Stderr`, fdshell's wording, no line
number; a warning never rides the `Report<ParseError>` return channel). The
synthesis of a missing delimiter line retired with the decision, because its
only reason was a parse layer that rejected the shape; `contents()` now
returns each region's own text, and the `found == 0` exception arm retired
with it. Consequences to keep: the diagnostic owner prints only on the
**execution** path (`line_body_contents`, `claimed_line_bodies`,
`parse/cond_bodies` callers) — the tokenizer's `body_regions` and
`brace_expand/protect` must never print — parse-time warnings repeat per loop
iteration (pin single-iteration loops), and a branch that never runs stays
silent where bash, which parses the whole script, warns.

**A run whose own bytes span several physical lines applies the same rule at the run's granularity**
(task #403): each physical line inside the run owns exactly one body stream
and hands its regions out in global per-line operator order, so a rule fixed
at the single-physical-line granularity is a divergence at the other. The
allocation point is `scan/heredoc/line/span.rs::stream_start` — a window that
stops on the line carrying its operator keeps its own end (byte-identical for
every single-line window, which is what keeps
`segment/line/flush.rs::flush_line`'s `single_line` rule and the window+skip
pair of task #138 byte-identical), a window running past it starts the stream
after that line. What the run attaches is the same append/extension split:
regions **past** its end are re-attached
(`scan/heredoc/line/span.rs::run_line_bodies` via
`segment/line/flush.rs::spans_lines`), a region **inside** its bytes is
extension mode — already in the run's text, so nothing is attached and the
parse layer re-derives the allocation from the text; one rule with
`segment/block/claim.rs`, so the branches cannot drift. Consequences measured
against bash 5.3.9, all pinned: the closer search of a multi-line construct
already skips the claimed regions (the same single definition), so a construct
whose closer sits on a region line reports its own shape (rc 1 vs bash rc 2 —
the family in `tests/cond_blocks.rs`), and two operators on two physical lines
of one run get their bodies in global per-line order, swapping output when the
delimiter lines swap (a single-region accident cannot fake that pair). Where a
run's bytes stop being chopped at the line the run opened on, the line behind
the closer is a command again and runs — that row is bash-equal
(`false && while :; do cat <<T` + body + `T` + `done` + `echo tail` prints
`tail` at rc 0), and a `&`-deferred flush that used to swallow region data now
matches bash's output
(`tests/heredoc.rs::a_heredoc_delimiter_word_below_a_line_opening_ampersand_keeps_its_owner_468`).

## Task #273 completes the arm-granularity rule for `for`/`case`, and the closer search must know the block's word list

The two word-list blocks task #238 left out are not a mechanical copy. (1) The
truncation cannot be measured in bytes: the builders receive the
**reconstructed** text (`cond/part.rs::reconstruct` = the part's bytes + `\n`
+ its bodies), so a body's tokens sit in a text that has no marker for the
split point — "the last token ending inside the block's own text" is undefined
there, and a `for` whose bodies are appended has `done` *before* them, not at
its end. The only measure that identifies the closer in that text is the depth
walk of `closing_keyword_index`, so `semi::up_to_closing` is now the shared
truncation of all four builders (`if`/`while` keep it plain, `for` and `case`
pass a list rule). (2) The walk must read a
**word list the way bash reads it**: in `Place::Pattern` a `case` pattern and
a `for` word are word data, so `case x in done) cat <<T;; esac` + body + `T`
and `case x in fi) …` are bash parity (rc 0) while plain `scores` closed the
block at the pattern word; `List::Case` scores only `esac`, and only when no
pattern `)` follows it (`case x in esac` is a complete block,
`case x in esac) …` is a clause), `List::Words` scores nothing (a `for` list
is closed by `do`, a non-closer). `case`'s own leniency stays: a last clause
body that is not `;;`-terminated puts its `esac` in argument position, where
no closer scores (bash rejects it,
`parse::tests::case_last_clause_no_semi_semi` pins the accept), so
`case_block::up_to_esac` falls back to the whole list and requires its last
token to be `esac` — the master invariant. (3) A closer-shaped word is word
data for **every** consumer of the clause region:
`case_block::literal_indices` (bash applies no brace expansion to a `case`
word list, `brace_expand/protect.rs`) now walks with `List::Case` too, so
`case '{a,b}' in {a,b}) cat <<T;; esac` matches and prints `hit` (the pattern
of a body-carrying clause used to be brace-expanded out of the match).
Consequences measured against bash 5.3.9, all pinned in
`tests/heredoc.rs`/`tests/cond_blocks.rs`: multi-arm `case` bodies run in arm
order, a `for` body's two here-docs run per iteration (`for x in a b` prints
the second body twice, like bash), the body's `&&`/`||` is the block's own
cond list for `for`/`case` exactly as for `if`/`while` (the #234 rule, #273's
parity rows), blocks nested in a body close in order, body keywords
(`done`/`esac`/`;;`) stay body text, and quoted/`-` delimiters and
pipeline/`&&`/`||` tails behave. Five divergences were measured-and-pinned,
not "fixed"; task **#311** has since fixed the first and the last (its rule
sits at the other granularity — the entry above), the **terminator-line** half
is closed, and the other two stay: a `<<'Q'` delimiter whose body line carries
an unbalanced `'` reported `unmatched quote` (rc 1, bash prints the body) —
the **body-line** half of #266's opacity class, flipped to bash parity by #311
and re-pinned as
`tests/heredoc.rs::single_line_block_body_heredoc_of_a_quoted_delimiter_and_unbalanced_body_is_verbatim`;
the **terminator-line** half is closed at bash parity too (task **#266**:
`cat <<'a <<b'` + body + `a <<b` and `cat <<a\"b` + body + `a"b` each print
the body, rc 0 = bash), pinned by
`tests/heredoc.rs::a_terminator_line_with_a_chevron_is_data` and
`tests/heredoc.rs::a_terminator_line_with_an_unbalanced_quote_is_data`; the
mechanism and the whole pin family are the entry
LESSONS: "A delimiter word is a word: quote removal strips every quote byte";
`case x in x) cat <<T; done;; esac` reports `case: missing 'esac'` (rc 1)
where bash reports a syntax error (rc 2), the rc-1-vs-2 family; and a
closer-shaped word that must **match** (`for x in done; do echo "$x"; done`,
`case done in done) echo p;; esac`) ended the block *span* at the word-list
word, rc 1, where bash ran both — the byte-level scans (`segment/`, `scan/`)
did not know the list rule then; tasks **#306**/#309/#310 closed it at both
granularities (the seed is the entry below); and a
**brace word written in an arm body** is brace-expanded (` a b` where bash
prints `{a,b}`), because in append mode the arm's text is rebuilt from the
regions its own operators claim, so the body bytes travel *inside* that text
and the pre-parse `brace_expand::expand` pass rewrites them:
`for x in a; do cat <<T; done` + `{a,b}` + `T`, the `case` clause twin and the
`if`/`elif`/`else`/`while` arm sites — the four safe-arm sites printed ` a b`
(the shape #238 built) and `for`/`case` joined them on #273. Task **#311**
fixed the family (body bytes stay out of the pre-parse text passes at both
granularities) and re-pinned the rows at bash parity:
`tests/heredoc.rs::single_line_block_body_heredoc_of_a_brace_word_body_is_verbatim`.
The top-level statement path keeps the regions out of the line it
brace-rewrites, which is why `tests/brace_expand.rs::heredoc_body_is_verbatim`
prints `{a,b}`, and the body's `$`-expansion neighbours (`$X`, `$( … )`, a
literal `a,b`) stay in bash parity at the very same arm sites: bash's body
expansion is `$`-expansion only, never brace expansion. Rule: a closer search
is only correct together with the list kind of the block it walks, and every
scan that ends a block's text — token-level **and** byte-level — has to carry
the same rule; a rule fixed at one granularity, as #238 learned of its
append/extension predicate, is a divergence at the other. And the rule has a
**seed** half: the byte-level scan's `for` seed
(`segment/block/length.rs::list_seed`, `Place::Words`) must be the seed of
*every* walk that ends a `for` block — the token walk carried the list rule as
a `scores_at` arm with **no** seed, so the first word behind the opener, the
grammar's *name* (POSIX #2.9.1), stayed syntax and `for done in a; do …`
closed the block at a closer-shaped name (task **#522**: the walk starts in
the seed; pins
`parse/semi/closing/tests.rs::a_closer_shaped_name_of_a_for_block_is_walked_as_the_name`,
`parse/for_block/tests.rs::a_closer_shaped_name_of_a_for_clause_is_the_name`,
`tests/loops.rs::for_clause_without_in_iterates_the_positional_parameters`).

## Capping the shared line buffer caps the whole multi-line accumulation — and a capped reader must read in chunks
`repl/line.rs::read_line` appends stdin to the REPL's line buffer. Capping it
is a single pre-append check (`buf.len() + take.len() > limit` → bail, same
off-by-one convention as `cli::load_script`: exactly `limit` bytes allowed,
the next byte fails). Because `repl/run.rs` appends the continuation lines of
one logical input to the **same** `buf` in its `while !is_complete` loop,
capping inside the read helper bounds the *cumulative* multi-line construct
too: an attacker cannot accumulate N×cap bytes through an unterminated
`if`/heredoc; the worst case is `cap + 1` (the one `buf.push(b'\n')` in
`read_continuation` past the cap before the next `read_line` bails). Same bomb
class as the unbounded script loaders (#29) and the unbounded
command-substitution capture: every byte-accumulating path gets a `limit`
parameter and a pre-append check, with the constant passed in by the caller
(no hardcoded constants in the helper). Read stdin in
**4 KiB chunks with a persistent position** (`LineReader`, owned by `run`,
shared by all `read_line` calls): a chunk can end mid-line, and bytes after a
`\n` belong to the *next* line — a pipe has no pushback, so byte-at-a-time was
the only stateless option, and it costs one syscall per byte (~5 s for a 64
MiB line on a fast host; past nextest's 10 s slow-timeout in the nix sandbox,
where the suite must stay green). Testing a capped reader end-to-end: write
exactly `cap + 1` bytes in 4 KiB chunks — no 64 MiB allocation in the test
process (nextest caps each test binary's VA at 128 MB), and since the child
consumes every byte before bailing, the final write can never hit EPIPE after
the child exits. The exact-boundary test (a line of exactly `cap` must be
accepted) cannot use a command line:
**the child inherits the test's 128 MB VA rlimit**, so a 64 MiB line can never
finish in the child (line buffer + script copy alone fill the cap — it
SIGABRTs in `to_vec`), and a "command not found" report for a 64 MiB name
would be 134 MB of stderr. Use a `cap`-byte **comment line** (a no-op once
accepted) and assert only the *absence* of the size-limit error — under a
`>=`/`==` mutant the child bails on the cap-th byte with the error and the
test fails.

Task #630 joined the **parse side** to the buffer: on a stdin-fed session the
parse layer reads stdin through this reader *and* the `read` builtin through
the task #609 buffer, and bash answers both from one buffered reader, so they
must share one buffer. Two rules join the reader to it — **consult the buffer
before any syscall** (its bytes precede this reader's reads in stream order; a
buffered `\n` completes the line and its bytes past it go back to the buffer
for the next line, so take-once suffices — the buffer holds one chunk's tail
at most), and **yield what a line did not take** — so at every yield point the
reader's private chunk is empty and the buffer holds all unassigned stdin
bytes. Bytes before/at the `\n` still land straight in `buf`, so the cap
accounting above is unchanged and an empty tail stores nothing — the 64 MiB
cap rows stay byte-for-byte on the old path. Identity is validated through the
same state methods as the builtin side, so an `exec <` mid-session drops the
buffer from the parser side too. Pins: `safe/fdshell/tests/read.rs`
(`a_stdin_fed_session_shares_the_stdin_buffer`,
`a_read_consumes_the_parsers_buffered_line`,
`a_read_putback_is_visible_to_the_parsers_next_line` — the third pins stdout
only: stderr carries command-not-found reports on both shells and their exit
codes disagree).

Cross-reference (do not merge):
LESSONS: "A chunked reader that can stop mid-chunk needs a putback buffer, keyed by source identity (task #609)"
(the buffer this reader now drains first).

## `FS_IOC_READ_VERITY_METADATA` (≥ 6.13): the descriptor is the 256-byte redesigned struct; a single-block tree item is empty; an unsigned signature is `ENODATA`
The ≥ 6.13 on-disk descriptor is *not* the old 20-byte-header-plus-digest
format (the one a pre-6.13 plan would pin): it is the fixed 256-byte
`struct fsverity_descriptor` —
`{u8 version (=1), u8 hash_algorithm (1-based), u8 log_blocksize (log2 block size), u8 salt_size, le32 reserved, le64 data_size, u8 root_hash[64] (only the first `digest_size` bytes meaningful), u8 salt[32], u8 reserved[144]}`.
`READ_METADATA` is `pread()`-like: it returns a byte count (`0` past the
item's end and for a zero-length read), `EINVAL` for an unknown
`metadata_type` or a non-zero `__reserved`, `ENODATA` for a non-verity fd. Two
non-obvious item semantics (probed on kernel 7.2 with a C program before
pinning): a file with a **single data block** has an *empty* Merkle-tree item
(0 bytes — the root hash lives only in the descriptor), and the **signature**
item of an *unsigned* verity file fails `ENODATA` (it is not a 0-byte read).
Task #93's plan pinned the old 52-byte descriptor layout and a 32-byte tree —
both wrong on ≥ 6.13; the tests pin the probed real values instead. Rule: when
a plan pins an on-disk kernel format, probe it first; the descriptor layout is
uapi but is easy to misremember (two distinct formats have shipped).

## The `CHUNK` `*` → `+` in `dump_read` is equivalent — the hexdump output is chunk-boundary-independent
In `safe/fdshell/src/child/verity/dump_read.rs`, the streaming read buffer for
`verity %fd --dump` is sized by `const CHUNK`. The old `64 * 1024` product
carried a `*` family: the `*` → `+` mutant (CHUNK = 1088) was unkillable —
every hex row carries a **cumulative absolute** offset (not a per-chunk
offset) and rows are 16 bytes, so the rows concatenated for any chunk size ≥
16 are byte-identical on stdout; only the syscall count and the buffer size
changed, neither observable. Task #477 resolved the site at the source:
`CHUNK` is now the plain literal `65_536` (verified by `cargo mutants --list`
to generate nothing), so the family is gone. The `*` → `/` twin (CHUNK = 0)
was **not** equivalent — it was killed by `tests/verity.rs::dump_descriptor`,
`dump_non_verity` and `dump_offset_length`, which reach the read loop. The
chunk size bounds memory only (the whole point of streaming).

## Scoped `NAME=value cmd` assigns must apply **after** the child's `substitute_args`, and `restore` must save the first-touch values plus the old `state.ifs`
A leading `NAME=value` word on a command is scoped to that command (POSIX
2.9.1): expanded against the shell, applied to the command's execution
environment (exported to external children), never persisted. Three traps, all
pinned by `safe/fdshell/tests/env_assign.rs` and `run_env/tests.rs` (task
#120):

1. **Apply after substitution, in the forked child.** `child_main` calls
`run_env::apply_child` *after* `substitute_args` and `last_arg::send`, before
xtrace/dispatch. Applying earlier would let a scoped `IFS` re-split the
command's *own* words: `IFS=: echo a:b` must print `a:b` (the words were split
with the parent IFS); only the command's execution environment sees `:`. The
parent never applies for forked commands — it expands once
(`run_env::expand`), applies/restore **only** around the parent-side handlers
(functions, intercepts), and passes the expanded `EnvAssigns` to `launch` →
`child_main`.
2. **Expansion must not hold a `RefCell` borrow.** `expand_one` substitutes
each value word with no borrow held — a `$(…)` in a value *forks* (command
substitution runs a child that borrows the same cell; a held `borrow_mut`
would panic). `apply`/`restore`/`apply_child`/`drop_new_exports` are the only
functions that borrow, and only around plain map ops.
3. **`restore` saves the first-touch values, and the old `state.ifs` separately.**
`EnvSave` records, per name, the previous `strings` and `exports` values on
**first touch only** — `FOO=pre; FOO=1 FOO=2 cd /tmp; echo $FOO` must restore
`pre`, not `1`. And `IFS` is special: `set_var` syncs `state.ifs`, and the
split set is a **field** of the state, so the per-name entry restore cannot
reach it — without `old_ifs` a scoped `IFS=:` would leak into the parent
through `state.ifs`. `record` therefore captures `old_ifs: Option<ShortCStr>`
when the name is `IFS`, and `restore` writes it back after the entry loop.
(Since task #388 the entry loop covers the name as well: the shell seeds `IFS`
in `strings` at the default split set at startup — POSIX XCU 2.5.1, bash — so
a scoped `IFS=:` is an ordinary entry shadow; the field still needs its own
slot.)

Parse-side invariants: a statement of *all* assignment words (up to `;`) stays
a bare assignment (`AssignStr` / new `AssignStrs`); a non-assignment word
following the assignments makes it a command with a scoped prefix
(`parse/envassign.rs::has_command_word` drives the detect fall-through,
`prefix_len` + `collect_range` extract the words). `FOO=bar | cat`
(all-assignment pipeline stage) is a clean `expected command` parse error —
accepted divergence from bash's no-op subshell component, documented in the
README's "Shell variables" section.

## The scoped-prefix parse bounds are load-bearing; the `i + 1` lookahead is deleted

`parse/envassign.rs` counts the leading `NAME=value` words with **one** bound,
computed once in `prefix_len`: `stmt_end` is the first `;` (or the token end),
found by `take_while`, and the walk runs
`while i + 1 < stmt_end && assign_word(tokens, i).is_some()`. That single
comparison states both rules — `;` ends the statement, and the statement's
last word is never a prefix word, because a trailing assignment has no command
word to attach to. What it replaces is `assign_at`'s per-word lookahead (`let
next = tokens.get(i + 1)?; if next.0.eq_bytes(b";") { return None; }`), which
restated the same rule at every word; its `i + 1` → `i * 1` mutant was
accepted-equivalent because the re-check hit the token the guard above had
already cleared, and `detect` claims every all-assignment statement before
`parse_command` runs, so no production input reached the `;`-adjacent shape at
all. Deleting the duplicate deleted the family: `+`→`*`, `+`→`-`,
`<`→`<=`/`==`/`>`, `&&`→`||`, the bound's `delete !` and `take_while` →
`skip_while` are **all killed** now, by the two unit pins
`test_env_assign_prefix_len_stops_at_the_semicolon` (the `;` bound) and
`test_env_assign_prefix_len_never_counts_the_last_word` (the one-word-short
bound), measured by hand. Rule: a defensive lookahead whose failing case is
the caller's precondition **and** is computable once belongs in the caller as
one bound, with pins on both sides of it.

`parse/command_args.rs` — `finish_command`'s
`collect_range(tokens, args_from - 1)` end bound is **not** an accepted
equivalent mutant (the acceptance first recorded here is superseded).
"The command word is by construction never an assignment word — `prefix_len` stopped *there* precisely because it is not `NAME=value`"
holds only when the keyword prefix is empty (`kw == 0`): on the
`command`/`builtin` path `args_from = prefix_len + kw + 1`, so the widened
range swallows the command **name** word, which can be assignment-shaped.
`-`→`/` and `-`→`+` are killed by
`command_keyword_keeps_the_name_word_out_of_the_env_prefix`
(`safe/fdshell/tests/backslash.rs`); the full analysis is the entry
"`finish_command`'s `spec_at += 1` mutant became killable when duplicate redirect targets became legal; its `args_from - 1` neighbour is killable too"
below.

## Errexit fires on the final part's status, so a skipped `&&` tail must be excluded with a `ran` guard

Bash's errexit rule keys on *which command failed* (only the command following
the final `&&`/`||` can trigger it), but the executor only sees the list's
resulting `last_status`. In `cond::run_cond_list`, `false && echo x` skips
`echo x` and ends with an **empty final part** that never ran, leaving
`false`'s failure in `last_status` — an errexit check on the status alone
would exit where bash continues (`set -e; false && echo x; echo after` must
print `after`). The guard is `!is_empty_part(line, start, i)`: `run_part`
returns `Ok(None)` both for a part that ran cleanly and for an empty part, so
"ran" must be decided from the raw bytes, not from `run_part`'s result. The
same guard is what makes `true || false` (short-circuit returns before the
final segment) behave like bash; the `if`/`while` conditions behave like bash
by running inside the gate (task #491, below). Pinned by
`errexit_skipped_and_chain_does_not_exit` (unit) and the `set -e; false && …`
integration tests.

The rule's other half is an execution **context**, not a status. The exemption
covers *everything executed inside* a compound sitting in a gated position — a
`for`/`while`/`until` body, a `{ …; }` group, an `if` then/else body, a `case`
arm, a function frame — because each of them reaches
`cond/errexit.rs::should_exit` through its **own nested** `run_cond_list`,
which consults the flag. No parameter threaded down from `cond.rs` can reach
them all (every executor and `run_script` would have to forward it, and a
dropped argument is a silent regression), so the gate rides
`ShellState::errexit_gated`: `cond/errexit.rs::gated` sets it around the
**non-final** part's `run_part` — and, since task #491, around a whole
`if`/`elif`/`while`/`until` condition's run, wrapped by the condition callers
— and `should_exit` reads it as one extra conjunct; the final part of a list
reached ungated is unwrapped, so a compound that is the command following the
final operator keeps exiting. Three shape decisions carry the mechanism:

* a `FnOnce` wrapper in the `loop_control::in_loop` pairing idiom — a
  `Return`/`Exit` control and an `Err` raised inside the part escape it, and
an
  inline set/restore pair would leak the gate past them;
* the restore writes the **saved** value, never `false`: a gated part nested
in
  a gated part goes back to gated;
* `drop(state)` before running the closure — the borrow never spans the
  recursive body.

One mechanism now — the gate (task #491): the condition's old `exempt`
parameter is gone, and the condition callers wrap the condition's **whole**
run in `gated`, so a condition's failure is data for the test through the same
flag that carries a gated list position. The flag is state, so it rides the
fork copy into a pipeline stage and a background job, as bash's execution
context does. Pins: the unit pins `errexit_gate_reaches_a_group_body`,
`errexit_gate_reaches_a_loop_body`, `errexit_gate_reaches_a_function_frame`,
`errexit_gate_is_restored_after_the_list`,
`errexit_gate_is_restored_after_a_condition_runs`,
`errexit_gate_is_restored_on_a_returned_control`,
`errexit_gate_is_restored_on_an_error`,
`ungated_compound_as_final_list_element_exits` and
`ungated_compound_body_exits`; the whole bash-measured table, task #491's
condition rows included, is `safe/fdshell/tests/errexit.rs`.

Reproduction trick for any new errexit row: run it with `set -e` **removed**.
If the shell still stops there, the row is not about errexit. That is how
`set -e; for x in 1; do true; done > nodir/x && echo after` proved to be a
failing redirect-open (task #179: fdshell aborted the script with and without
`-e`; the open failure now fails only the command, so the row is a plain
gate-exempt row pinned at bash's value) and how `set -e; for x in 1; do
false; done | cat` stayed a real errexit row: task #490's non-final-stage
exemption, whose mechanism is the stage's own **fork** — the flag rides the
state copy, nothing is gated, and the row is pinned at bash's parity.

## Bash's `-c` mode exits 127 on an unbound-variable expansion error; script mode exits 1
`bash -c 'set -u; echo $x'` exits **127** on bash 5.3 (the `-c` path reports
the never-executed command as not-found), while the same two lines in a script
file exit **1**. fdshell's `-c` mode reports the child's substitution failure
and exits **1** (the script-mode status) — the plan pinned 1 after probing; do
not "fix" the integration tests toward 127 to match the `-c` quirk.

## A bare redirect operator token takes the next token as its operand; "bare" is a suffix test, not an emptiness test
A token whose suffix from the first `>`/`<` byte is exactly `>`, `>>`, `<`,
`<>` (an optional all-digit fd prefix precedes it) consumes the **next** token
as its path operand (`parse/redirect/bare.rs`), mirroring the bare `<<`
delimiter (`parse/heredoc/operator_at.rs::operator_at`, `extra = 1`) and the
bare `<<<` (`parse/here_string.rs`). Test bare-ness on the operator *suffix*:
`>>` and `<>` have a one-byte (`>`) `after_op`, which the attached path's
`redirect_op` rejects as `InvalidRedirect` — that is why `cmd >> file` was a
parse error while `cmd >file` worked, and the attached path's emptiness branch
is dead logic once the bare branch exists (deleted — a mutant source). A
non-numeric prefix (`a> file`) is two arguments, never a redirect. A
bare-operand site must **consume** its operand (`skip = extra` in
`finish_command`): left in place it re-enters the token loop as an argument —
`cmd &> file` opening `""` and passing `file` to the command. (The `&>` family
is bare *by* an emptiness test, and is one operator with one open: see
"The `&>` family is one operator".)

The operand guard is literally **one function**,
`scan/heredoc::op::invalid_delimiter`, imported by
`parse/heredoc/operator_at.rs`, `parse/redirect/bare.rs` and
`parse/bg_redirect/bare.rs`: lockstep is structural, not a copy — a
byte-identical private duplicate is what drifts, and it did:
`parse/here_string.rs`'s `is_bare_operand` read the post-quote-removal
**word text**, so `cat > "&f"` — a plain word in bash — was a syntax error in
all four bare families (task #323). One divergence inside the family used to
be deliberate: the bare `>` mapped a `/dev/fd/N` operand to a
`RedirectDef::dup` while `&>` kept it a plain path source. Task #337 removed
it: **every** family keeps the magic-path operand a path def, because bash
performs a real `open()` of it (a fresh description, the operator's flags) and
that open belongs to the resolver's magic arm, where the fd state is known
(see
"A redirect source resolves against the fd state the earlier redirections left").
A `dup` was never equivalent: it shares the target's open file description, so
its offset is shared and `>` does not truncate.

**The operator-byte arm reads the mask; the empty arm reads the raw span.**
`op::operator_word(word, mask)` fires only when the leading `<`/`>`/`&`/`%`
byte is unquoted (a missing bit pads to unquoted, the house idiom,
`substitute/tilde.rs::prefix_quoted`): POSIX #4.1 removes quotes after
tokenization, so `"&f"` is a plain word. Its byte-level twin is
`lines::delimiter_span`'s gate on the **raw span's** first byte, so the levels
agree on `cat << "<x"` (1, accepted) and on the unquoted `cat << <x` (the
scan's `None` arm, the parse's syntax error) — the
"byte-level and token-level counts must agree" framing. The empty arm took one
more gate (task #330): an empty text is undecidable in the mask, a zero-byte
quoted region having no bit (see
LESSONS: "An empty quoted region contributes no bytes, so the per-byte mask cannot say"),
so `parse/word_quoted.rs`'s span test is the only signal separating the quoted
empty pair `""` / `''` — the word a here-document delimits **on** (`<< ""`,
`<< ''`, `<<- ""`, `3<< ""` + body + a blank line print the body, rc 0) — from
the missing operand (`cat <<`, `cat << ;`). The split is **family-specific**:
the path families pass the flag as `false`, because bash parses `> ""` and
fails at the **open** (rc 1, `bash: : No such file`) — the rc already agrees,
only the message differs, and the parse keeps the pin's "no file created"
assertion. The byte level needs no twin: `delimiter_span` rejects an empty
**raw** word, and `""` is not empty. Two rules are NOT substitutes for the
mask gate: `word_quoted` accepts `&"f"` (bash is a syntax error, measured rc
2), and the token's zero-byte `spans` list is deliberately not consulted — a
`""` pair at index 0 does not quote the byte after it (`> ""&f` stays the
rejection). The `%`-arm divergence (`cat > %v`: fdshell rc 1 where bash
creates the literal `%v`) is owned by the `%`-namespace design, not by quoting
(its attached twins, #329, are the mask rule
`parse/redirect.rs::fd_var_operand` — see
"An attached `%var` target is a mask-gated rule").

Pins:
`scan/heredoc/op/tests.rs::invalid_delimiter_gates_operator_bytes_on_the_quote_mask`
(one row per arm byte, and both directions of the span flag — for an empty
text the flag is the *only* discriminator, so those rows are the kill rows),
`layout_bare_quoted_operator_delimiter_is_a_delimiter` and
`layout_bare_quoted_empty_delimiter_is_a_delimiter`
(`parse/heredoc/tests.rs`),
`bare_quoted_operator_delimiter_counts_one_at_both_levels`
(`scan/heredoc/ops/tests.rs`),
`safe/fdshell/tests/heredoc.rs::a_bare_quoted_empty_delimiter_delimits_on_the_empty_line`,
and the stays-errors family
`safe/fdshell/tests/redirect.rs::unquoted_operator_operands_stay_syntax_errors`
(the `> ""` family split, whose comment records the decision).

## A keyword that doubles as a builtin needs the *same* disambiguation at every byte-scanning layer, and the rule must key on what the scanner can actually see
`wait` is both the event-case block keyword and (POSIX #6.7) the `wait [pid…]`
builtin. The disambiguation must agree at all three layers that see `wait`
bytes, or the REPL (which reuses the byte scanners for completeness) diverges
from the parser: `segment.rs` (block vs statement segment),
`comment/depth_delta.rs` (block depth while hunting for `done` — it only sees
its own run, so `line`+`base` are threaded in to look across run ends), and
the token parser (`parse/wait_block::is_block`, which gets the `text` to
detect the newline and honors the quoted flag). The rule: a `wait` opens a
block iff the next word — skipping whitespace (incl. newlines) and whole-line
comments — is **on a subsequent line**, or is a **same-line** pattern keyword
(`readable`/`writable`/`finished`/`after`); a same-line pid/`$!`/name, a `;`
(statement separator), a quoted word, or EOF is the builtin. Two tempting
rules fail: a *pattern-keyword-only* rule misclassifies `wait\ndone` /
`wait\n sleeping` (existing block tests) as the builtin and `wait $!` as a
block (the byte scanner sees the literal `$!`, not the expanded pid — a pid
test fails for the same reason); a *not-a-pid* rule misclassifies
`wait; echo hi` as a block (the `;` is a statement separator, not a block
arm). The newline is the reliable signal that the arms are coming.

## Linux `struct rusage` has no child-time fields; accumulate them from each `waitid` out-parameter
The plan assumed `getrusage(RUSAGE_SELF)` yields the reaped children's times
via `ru_cutime`/`ru_cstime` — those fields exist only on BSD. On Linux
`struct rusage` has just `ru_utime`/`ru_stime` (self). The kernel does report
a child's `rusage` through the `waitid` out-parameter (what bash uses), so
fdshell reads it at every reap site (`sys::localfd::wait_pidfd_rusage`) and
accumulates it into `ShellState.child_utime`/`child_stime`
(`add_child_times`); `times` reports self times from `self_usage()` and
children times from the accumulators. Foreground, background, pipeline,
cmd-subst, timeout, and `wait`-arm reaps all feed the total.

## The post-block `line_start` `<`→`<=` in the block scanners is resolved: the comparisons are written operator-free (tasks #513, #525)
Both block-scanner residuals were recorded as unkillable so future
`cargo mutants` runs and reviews would not re-flag them; both are resolved
(2026-11):

1. Resolved by task #525 — `segment/block.rs::open_block` and its
`segment/group.rs::open` twin: both comparisons are written through
`matches!(resume.cmp(&line_end), Ordering::Less)` (rules 3/16/24 — a method
call and a macro expose no operator), so the `<`→`<=` family — and its
`==`/`>` twins, previously killed by the pins listed below — have no site to
land on. The equality-case argument lives at the sites' own comments: both
branches agree there because the equality case's resume was already pushed
past every body region of the line, so the remaining scan is a final flush of
an *empty* run buffer (pre-block runs were drained by the `pre_resume` flush,
and `flush_line` returns before reading `line_start` when the buffer is
empty). The rewrite was proven behaviour-preserving by a green full suite on
the clean tree, and the equality shapes from the original probe
(`cat <<X; f() { echo hi; }` + `bodyX`/`X`, `f() { echo hi; }echo hi`,
`cat <<X; { echo a; }` + `bodyX`/`X`, and the multi-line follow-on shapes)
stay green.
2. Resolved by task #513 — `comment.rs`'s heredoc branch of `scan_block`
(`i = resume; *start = i + 1;`, `replace + with -` and `replace + with *`),
where `resume` indexes the newline terminating the delimiter line. The old
"both unobservable, re-proven by running" proof covered only the path where
the loop *keeps going* (the run measured at the newline boundary contributes 0
either way and the `else` arm recomputes the value). Re-derived on the current
tree: `+`→`-` is **killed** — RED twice, by the existing `block_redirect` pins
`the_here_doc_tail_rows_that_keep_their_measured_values` and
`a_here_doc_or_here_string_on_a_closer_feeds_the_block`. `+`→`*` stayed green
by hand, and is killed by the rule-9 direct pin
`comment/tests.rs::the_heredoc_branch_records_start_past_the_delimiter_newline`:
when the run's own closer closes the pairing on the heredoc command line, the
loop exits right after the branch, so the assignment — not the recomputation —
is the final state, asserted exactly (measured on the clean tree). Coordinates
drift with every split: re-derive the site from the heredoc branch of
`scan_block`, never from the recorded line number, and re-prove a status
change by applying the mutation and running the suite — a parallel
`cargo mutants` log line is not proof (the entry
"A mutant caught by a flaky test is a false kill").

## glibc `%a` normalizes through long double; an f64-based renderer cannot reproduce the trailing hex digits
bash's `%a`/`%A` convert the decimal argument to a **long double** (80-bit on
x86_64) and print that value's exact binary significand. fdshell is
`f64`-based, so it prints the `f64` value's significand. The two agree on the
top 15 hex digits for any value both can represent, but they
**diverge from the 16th digit on**: `0.1` is `0xc.ccccccccccccccd…p-7` as a
long double (16th digit `d`) but `0xc.cccccccccccd000…p-7` as an `f64` (16th
digit `0`); `5e-324` is `0x8.18995ce7aa0e1b2p-1077` as a long double but
`0x8p-1077` as an `f64` (the `f64` minimum subnormal has no fractional digits
at all). This is a fundamental, unavoidable deviation: there is no stable
`f128` in Rust, so the long-double significand cannot be computed. The
renderer prints the `f64` form, zero-extended to 15 fractional digits (the
`f64` significand width); the deviation is documented in the `printf.rs`
module doc and pinned by `hex_float_full_significand_is_fifteen_digits` /
`hex_float_precision_above_15_zero_extends`. Do not "fix" the trailing digits
toward bash — the `f64` value is the honest result.

## bash `strtol`/`strtod` print the parsed prefix on trailing junk, not 0
A numeric conversion with junk after the parsed prefix (`42x`, `1.5x`, `0x1g`)
is an **error** (exit status 1, diagnostic to stderr), but the value printed
is the **parsed prefix**, not 0: `printf '%d' 42x` → `42`, `printf '%f' 1.5x`
→ `1.500000`. Only a *nothing-parsed* argument (`abc`) falls back to 0.
fdshell mirrors this in all three numeric parsers: `next_int`/`next_uint`
return the `IntParse::Trailing(v)` / `UintParse::Trailing(v)` value, and
`next_float` returns `p.value` (the prefix) when `p.consumed < a.len()`. The
re-work initially left `next_float` at `0.0` on trailing junk even though the
integer conversions had already been fixed to print the prefix — an internal
inconsistency and a divergence from bash; the float path now prints the prefix
too. Pinned by `integer_stops_at_the_first_invalid_byte` (ints) and
`float_trailing_garbage_is_an_error` (floats).

## The base-0 accumulation cap is observable on the negative side: name it from data, do not spell it `+ 1`
The base-0 integer parsers spelled the accumulation bound
`(i64::MAX as u128) + 1` / `(u64::MAX as u128) + 1` and broke out of the loop
on `value > limit`. The record here declared the `+`→`*` mutant (whose bound
*is* the representable bound, one lower) and the `value > limit`→`>= limit`
twin equivalent: the overflow *classification* is computed by `clamp`, not by
the loop, and the `end` index the loop leaves behind is consulted **only** for
the non-overflow `Exact`/`Trailing` split, so a break point shifted by one
digit looked unobservable. That argument holds only for the **positive** sign.
At a negative bound, a cap one lower (or a `>=` break) stops on the 19-digit
`2^63` prefix, `clamp` then reads `value == 2^63` as representable, and the
answer flips from `Overflow(i64::MIN)` to `Trailing(i64::MIN)` — the same
printed number, so only the variant shows it — and the same flip sits at
`u64::MAX` once the cap **is** the representable bound. Killed (task #466):

1. `shortcstr/int.rs` / `shortcstr/int/uint.rs` — both sites now read one
`const MAGNITUDE_CAP: u128` (`i64::MIN.unsigned_abs() as u128` / `u64::MAX as
u128`), shared by the loop's break and `clamp`'s comparison. A method call and
a cast generate no mutant, so the `+`→`*` family has no site to land on; the
cap is stated once, so the loop and the classifier cannot drift.
2. `shortcstr/int.rs` / `shortcstr/int/uint.rs` — `value > MAGNITUDE_CAP`
mutated to `>=` is killed by the new pins:
`base0_int_overflow_at_min_magnitude_plus_a_digit` (`-92233720368547758089` →
`IntParse::Overflow(i64::MIN)`) and
`base0_uint_overflow_at_max_magnitude_plus_a_digit` (`184467440737095516159` →
`UintParse::Overflow(u64::MAX)`) assert the **variant**, and the hand-applied
`>=` twin turns the int row red on `Trailing(i64::MIN)`.

The `+`→`-` neighbours (a bound-*minus*-one limit stops the loop at the max
value and reclassifies an overflow as `Trailing`) stay killed by
`base0_int_overflow_at_max_prefix` / `base0_uint_overflow_at_max_prefix`.
**Rule:** "the loop's `end` is unconsulted" is a claim about one sign — pin
the boundary value's variant on both sides, and derive the cap from the type's
own bound (CATCHING_MUTANTS rule 22).

## Two near-duplicate read loops diverge silently: one lost its `eof` flag
`read` had two byte-accumulation loops doing the same job — a byte-at-a-time
stdin loop in `io.rs` and a 4 KiB-chunked fd loop in `read_from_fd.rs` — and
they had drifted: the stdin loop never set the `eof` out-parameter, so
`read x < /dev/null` returned status 0 + an empty variable while the identical
`read -u 0 x` returned status 1. The divergence was invisible to every test
because the suite only exercised newline-terminated stdin, where `eof` is
never consulted. Rule: when two loops accumulate the same line with the same
termination rules, factor the state machine into one shared accumulator (here
`read/line.rs::Line`, driven by both paths through `read_line_from_fd`) so the
two sources cannot drift again; keep the source-specific fd handling in the
caller. A status out-parameter that only one of two parallel paths sets is a
latent divergence — give the shared state a single `end()` that both paths
populate.

Task #581 shared that body (`safe/fdshell/src/fd_read.rs`: read a chunk, hand
it to the sink, stop on EOF or on the sink's decision) and found the same
drift one level up: what differs per site is the
**answer to a failed syscall**, and four of the five sites had never been
asked. The handler is installed without `SA_RESTART` (task #582) so a caught
signal answers `EINTR` (task #585), and each site must state its own policy —
the shared loop takes it as a parameter (resume / finish with what it has /
report) and keeps no error type of its own. The table, first three rows
measured against bash 5.3.9 on this machine, 3/3 each (the last three are the
pre-existing reports, pinned by their own unit tests for their own errno):

| site | a caught signal | pinned by | | --- | --- | --- | | the `$( … )`
capture read | resume, keeping the bytes already read (`X=[end]`) — the bug
that started this (task #587) |
`a_signal_during_the_capture_read_keeps_the_bytes` | | the `read` builtin loop
| resume; the line poked after the action is what `read x` takes |
`a_signal_during_a_blocking_read_restarts_it` | | the `read -t` poll | resume
with the time that is left, so the deadline still decides; its status stays
each shell's own rule (fdshell 1, bash 128+SIGALRM) |
`a_signal_during_the_read_poll_restarts_it` | | `source`'s file read | report
and stop | `run_source_directory_fails_on_read`,
`read_to_end_over_limit_fails` | | the `$_` handoff socket | report and stop |
`send_recv_roundtrip` | | the `wait` block | report, its own chain |
`a_signal_during_the_blocking_poll_reports_its_own_chain` |

**Rule:** a shared loop takes the decision as a parameter; a loop whose error
arm is "propagate" is an *untested* policy in a shell that installs handlers,
so ask each site what a caught signal means there and pin the answer (task
#581).

## `Line::end_eof`'s `esc` reset is unobservable — an equivalent mutant, removed
`read/line.rs` had `end_eof()` (mark end of input) whose only body was
`self.esc = false` — resetting the pending-backslash flag after the last byte.
`esc` is private and read only inside `feed()`, and no path feeds a byte after
`end_eof()` (`read_line_from_fd` breaks on the empty read; `read_line` then
only reads `buf` and `end()`), so the reset is unobservable by any test: the
`end_eof()` → `()` mutant is equivalent. The fix removes the equivalence
source — `end_eof()` and its call site are gone (the empty-read arm is a bare
`break`); EOF is already expressed as `!done` → `LineEnd::Eof` via
`Line::end()`. A trailing `\` at EOF is dropped by construction (the backslash
is consumed into `esc` and no byte follows to store it), not by the reset.
Rule: a state reset that runs after the last observable input, on a field no
later code reads, is dead weight — delete it rather than test around it (task
#112).

## POSIX #4.1 escapes: the pair must be skipped by every byte-level scanner, and folded at every word surface
POSIX #4.1's
"outside quotes `\X` removes the backslash and `X` loses its meaning" (task
#109). The pair stays in the token text (mask `false`) so byte offsets and the
token-text syntax gates (`if`, `)`, `<<`, `#`, keyword prefixes) keep working,
and the backslash is dropped where the word's text is turned into what a
lookup sees: at substitution, and at every word surface that never goes
through substitution. Consequences recorded as rules:

1. Every byte-level scanner that classifies bytes must consume the pair
together, or it diverges from the tokenizer: `scan/advance.rs` (a `\<newline>`
would end the line, an escaped `"` would toggle the quote state, an escaped
`;` would break the word), `paren_scan.rs` (an escaped `)` closes `$( … )`),
`brace_expand/gobbler.rs` (an escaped `{` opens a group). The rule is
unconditional (inside double quotes too) — the quoting rule is applied by the
tokenizer/substitution, not by the scanner.
2. A pair jump must clamp to the slice end: `advance` returns
`(i + 2).min(line.len())`. The unclamped jump lands past EOF, so the caller's
end-of-line boundary never fires and the final word is dropped
(`printf "[%s]" a\` printed nothing).
3. Fold the escape pairs **in the same pass as** the quote removal, and never
after it. The heredoc delimiter rule lives in
`scan/heredoc/op.rs::Operator::new` → `bytes/fold.rs::fold_quotes` (one pass
over the raw word: quote tracking folds every unquoted `\X` pair and drops
every `"`/`'` **marker** byte), so the byte scanner and the token parser share
one decision. Folding inside `matches` breaks the quoted form: `<<"E\OF"` must
delimit the literal `E\OF`, and folding after the quotes are gone cannot tell
that the pair was quoted. The same reason covers the quotes (tasks #207,
#263): stripping first cannot tell an escaped quote from a marker (`<<a\"b`
delimits the literal `a"b`, and the folded pair **quotes** the word, so the
body is literal), so the fold and the strip share one state machine.
`Operator` lost its lifetime (`delim: Vec<u8>`, `Clone`) for the same reason.
4. `printf %s\n` is not a newline emitter: POSIX #4.1 folds `\n` to `n`, so
bash prints `n` and fdshell agrees. A test that prints one line per argument
must use the quoted `printf "%s\n"` form; `printf %s\n` pins the old fdshell
deviation.
5. **The escape pair must be folded at every word surface, not only at substitution.**
bash folds the pair in *every* word at tokenization, so any surface that
consumes raw word text and never substitutes it sees the folded text:
`e\cho hi` runs `echo`, `echo hi > a\*b` writes `a*b`, `for x in a\ b` binds
one word, `exec e\cho hi` replaces the shell with `echo`, `timeout 1 e\cho hi`
runs `echo`, `hash a\*` finds the `PATH` file `a*`. The tool is
`bytes::fold::fold_mask(bytes, mask)` / `fold_word(word, mask)` — the raw
`fold` cannot be used on word text, because the tokenizer strips the `"` bytes
from it, so the quote state must come from the word's mask. Surfaces folded
(each folds the word *and* its aligned mask): `command_word::expand` (word 0
is a **substitution** surface since task #268, so its pairs fold inside
`substitute::substitute_args`; the one expanded word feeds the command-name
glob, `exec::resolve_path`, builtin/`command`/`builtin`-keyword dispatch,
`intercept` dispatch, the function lookup, `set --`, `prehash`, xtrace and
`argv[0]`; see the section below), `redirect/open/target.rs::literal` (the
redirect target is a **substitution** surface too, task #278: a target with an
expansion trigger folds inside `substitute::word_fields`, `fold_word` being
the no-trigger fast path; `> a\*b` and `> a\*b$(true)` must yield the same
bytes), `replacer/external.rs` + `replacer.rs` (the `exec`/`become` command
word and the `builtin` keyword's name, whose words 0 `command_word::fields`
splits and globs), and `intercept/hash_cmd.rs` (`hash`'s name words, its pin
path and the `hash -r`/`-d` name lists, moved to a **substitution** surface by
task #279, so the pairs fold inside `substitute::substitute_args` and
`fold_word` is gone from that module; the table key is the *expanded* name,
the text word 0's expansion yields for `a\*`, so `prehash` and `hash a\*`
still share the key `a*` — see the section
"A parent-side intercept's words are a substitution surface"). Surfaces
deliberately NOT folded: the arith lexers (`$((1\+2))` stays a syntax error,
as in bash) and a backtick command-substitution body (its bytes are command
text, never a word surface — task #216 expanded the body through the argument
pipeline, yet the body reaches the child verbatim) — fold only the surfaces
that consume word text, and never before a check that keys on the raw bytes.
The for-list is not a fold surface (task #131): it delegates its words to
`substitute/arg.rs`, which folds the pair in its own `\\` arms, so
`for x in a\ b` binds one word through the substitution pipeline
(`tests/backslash.rs::for_list_words_fold_escape_pairs`). A folded word must
carry mask `true` on the escaped byte, otherwise the folded `*` becomes a
pattern again. The fold's `ShortCStrError` is a NUL-free invariant, so it
chains onto the domain's `Never` variant (never `ExecFailed`). Pin every
surface with a bash-parity test (see `tests/backslash.rs`); the accepted
divergences of the same design are the alias name lookup, the
`builtin`/`command`/`if` keyword recognition, and the identifier grammar — all
three run on the raw token text, so an escaped keyword word is a command name
(`b\uiltin echo hi` looks up `builtin`, rc 1, where bash prints `hi`), pinned
by `alias_name_keeps_the_escape_pair` and
`keyword_recognition_runs_on_the_raw_token`.

## Word 0 is a substitution surface: expand it once, in the parent, and gate on raw text
Task #268 made the command-name position expand like an argument:
`$(echo echo) hi` runs `echo hi`, and the same for backticks, `$(( … ))`,
`$name`, `%fd`/`%CWD` and a leading `~`. The design rules, each one a trap:

1. **Expand at the earliest point that covers every dispatch path, not at each lookup surface.**
`run/cmd.rs::run_cmd` expands word 0 before the function lookup, `intercept`
dispatch, the builtin keywords and the `PATH` lookup, so all of them see one
answer. Expanding in `child/external.rs` (the old word-0 glob site) left
`command`/`builtin`/`exec`/`become`/`timeout` and every pipeline stage a
literal name, and each surface had to re-implement the split.
`command_word::expand` returns `Cow<CommandLine>`, and a word with no trigger,
no escape pair and no unquoted pattern is returned **borrowed**, so the common
command line pays nothing for the pass.
2. **The gate is a raw-text test, never a mask test.** bash's double quotes
never suppress command substitution, so `"$(echo echo)" hi` runs `echo hi` —
and that word's mask is `true` on every byte, `$(` included. A mask-gated gate
(`trigger byte && !mask`) keeps the bash-parity case literal.
`fields::has_trigger` reads bytes only; the fast path
(`fields::passes_through`) is
"no trigger byte, no `\`, no *unquoted* pattern byte".
3. **Never fold the word before the substitution pass.** A `'…'` span reaches
word 0 in the single-quote encoding (`\$`, `` \` ``, `\\`), and the
substitution pass is what decodes it; folding first turns `'\$HOME'` into
`$HOME` and the pass then expands a variable the user quoted away (the same
reason the heredoc delimiter folds in the quote-removal pass, above). Word 0's
fold is now the fold inside `substitute_args` — the "fold at every surface"
rule keeps holding, the surface list only moved.
4. **Glob exactly once, inside the expansion.** The child globbed word 0
itself and split it (the word-0 path in `child/external.rs`, since deleted);
with the parent doing it, the child must not, or `$(echo ./e)*` globs twice
and the second pass globs the already-expanded `./ea`. The child's word-0 glob
and split are gone: it resolves the field the parent produced.
5. **The empty-expansion rule needs the quoted *span* flag, not the mask.**
"An unquoted empty expansion is not a word, so the next field becomes the command"
is a property of the *word*, and `command_mask` cannot say it — `"$(true)"`
has every bit set and is a word whose name is empty.
`CommandLine::command_quoted` (from `word_quoted::word_quoted`) is the flag;
with it set the field list gets exactly one (empty) field, the quoted-empty
rule shared with "For-list words".
6. **Fields 1.. of a multi-field expansion must reach the child unexpanded.**
They are re-injected as argument words, and a `$`/`` ` `` byte in the child's
argv is *its* trigger, so they arrive in the single-quote encoding with every
mask bit `true` (`command_word/args.rs::quote_encode`): `$(echo '$HOME') x`
looks up the literal name `$HOME`. Without the encoding the child expands it.
7. **Measure against `bash -c` before pinning, and pin the report, not only the rc.**
The empty command name and an unmatched literal pattern are fdshell's
missing-command error at rc 1 where bash prints `: command not found` at rc
127; a pin that only asserts `rc != 0` passes for the wrong reason when the
lookup is skipped entirely (an empty name, a name consumed from the next
field, a fold that produced the wrong text). The quoted word-0 name `""` is
asserted with `err.contains("\"\"")` for that reason.
8. A scoped `NAME=value` prefix is applied **around** the word-0 expansion
(the command name sees `E=echo; $(echo $E)`) and restored before the launch,
because the child applies the prefix itself after substituting its args. The
visible corner: `IFS=: $(printf "echo:hi") zz` splits word 0 on the scoped
`IFS` (fdshell runs `echo hi zz`), where bash splits with the shell's `IFS`
and reports the name `echo:hi`. Documented in README "The command word
(word 0)", pinned by name in
`safe/fdshell/tests/cmd_subst.rs::word0_scoped_ifs_divergence` (which also
pins the bash-parity form `IFS=:; $(printf "echo:hi") zz` — the same split
when `IFS` is set as its own statement), not by accident.
9. **The rule holds at dispatch granularity too (task #481): the stage child keeps ONE decision point, `child_main`.**
A name written as a pipeline stage is a full command, so it resolves the plain
path's way — user function first, then **both** builtin tables, then `PATH` —
and the function arm belongs at `child_main`'s existing decision, where the
capture socket, the stage's redirects, arg substitution, the scoped prefix and
the trace have already run; putting it in `pipeline/child.rs` would
re-implement all of them. The arm is reached only through the caller that owns
the **stage's own text** (the plain launch passes `None`): the parse layer
carries each stage's slice — the block stage already carried one for
`run_parsed`, and `parse/cmdline/stage.rs` now carries one per command stage —
because `function_call::call` needs the text for the positional/frame traces,
and an arm that synthesised one would lose the stage's position. The plain
path's functions stay in `run/parent.rs` (they already run there), and
fdshell's own forked keywords must not gain the arm: `timeout 1 f` resolves as
an external command, as bash's coreutils `timeout` does.
**Task #381 was the same rule, not an exception to it — the trap this entry set:**
the intercepted table gains its own arm at the same decision, and the
**whole** table moves, because the stage's fork is the child's own copy of the
state, so every handler's mutation (cwd, options, positionals, exports,
aliases, frames) dies with the fork — bash's stage-subshell rule, arrived at
by the design instead of special-cased per builtin. The arm re-enters
`intercept::try_intercept` with the stage's text so the owners stay put:
`child_main` decides which arm runs, `try_intercept` keeps the intercepts'
trace (raw arguments; `set` traces itself) and the `$_` set, and the generic
trace is gated on the answer so one line is printed per command on both paths.
A handler's own report maps to `ChildProcessError::StageFailed` because the
parent cannot tell a stage's failure from a forked builtin's, while the `Ok`
arm reports the child's own last status — which is why a middle stage's
`exit 3` is invisible and only the last stage's is the pipeline's code. Pins:
`safe/fdshell/tests/pipeline.rs::a_function_stage_runs_the_function` and the
redirect/status/subshell/trace/prefix tests beside it, plus
`parse/pipeline/stage/tests.rs::a_command_stage_carries_its_own_text_slice`,
and task #381's family in `safe/fdshell/tests/pipeline.rs` (its headline pin
`an_intercepted_stage_runs_the_intercept_table`); the fork is a subshell, so a
`cd`, an assignment, `exit` and a loop control raised by the body die with the
child. Neighbours that must not move: task **#490**, closed at parity (bash
exempts every stage but the last from `set -e`), task **#186**, closed at
parity by the fold this file's task #292 entry asks for (a `{ … }` written as
a stage runs the group: `tests/group.rs::the_group_runs_as_a_pipeline_stage`),
and its twin **#190**, the same scope, which moves with it, and task **#433**
(the def-prefix redirection), closed at parity, the member that completed
`safe/fdshell/tests/heredoc.rs::function_body_heredoc_shapes_that_stay_divergent`;
the third member, a function stage with a here-doc in its body, is closed here
and now pins bash parity.


## The redirect target is a substitution surface: expand to fields, glob at the target's own base
The target of `>`/`>>`/`<`/`<>`/`>|`/`&>`/`&>>` expands like a word (task
#278): `echo hi > $(echo f)` writes `f`, not a file literally named
`$(echo f)`. The surface is `redirect/open/target.rs::resolve` →
`redirect/open/target/expand.rs`, and the pipeline is
`substitute::word_fields` → per field: strict ban → `glob::names` (the raw
`glob::matches(…, base)` plus the shared `glob::no_match` policy) →
`one_name` (`word_fields` is the **pre-glob** half of `substitute_args`,
extracted so the two surfaces share the expansion and keep their own glob
base). Each rule below is a bash 5.3.9 measurement:

1. **The quote mask is never the gate.** bash's `"` does not suppress command
substitution, so `> "$(echo f)"` writes `f`; only `'` suppresses
(`> '$(echo f)'` creates the name `$(echo f)`). A gate of the shape
"trigger byte && `!mask`" keeps the bash-parity case literal — word 0's trap,
same shape. `substitute/surface.rs::has_trigger` reads bytes only; the no-trigger word
keeps the pre-#278 fold-and-glob path, so `> a\*b` and `> a\*b$(true)` print
the same bytes.
2. **The rule counts *fields*, not words.** 0 fields (`> $(true)`, `n=; > $n`,
`> $@` with no positionals) and >1 fields (`n="a b"; > $n`,
`> $(echo a; echo b)`, `> $(echo \*)` re-globbed to two matches, a two-match
`> a*`) are bash's `ambiguous redirect` with **nothing** created;
`> $(echo "f g")` splits into two fields and is ambiguous, while
`> "$(echo 'f g')"` is one field naming `f g`. `target::one_name` is the
single owner, shared by both paths, and reports the word **as written**.
3. **The target keeps only the *base* of its own; the no-match policy is
shared.** `substitute_args` globs CWD-rooted, so a target shares just the
pre-glob half and globs at the strict `%CWD` base
(`glob::matches(…, base)`). The no-match decision is one owner,
`glob::no_match` (`safe/fdshell/src/glob.rs`), applied **per field** by
`safe/fdshell/src/redirect/open/target/glob.rs` (task #369): `nullglob`
deletes (0 names is the `ambiguous redirect`), `failglob` errors naming the
field — the redirect's own `OpenRedirectError::GlobNoMatch` renders
`no match: <field>`, not the resolve domain's — otherwise the literal word
(`> zzz*` creates `zzz*`, and `set -f` passes the pattern through, so the
policy never runs).
4. **The strict absolute ban runs on the *expanded* field, before the walk.**
Banning `> /etc/x` on the word alone leaves `: > $(echo /etc/x)` resolving at
the filesystem root under `shopt -s strict` — exactly the hole strict mode
exists to close. Measure it against README "Strict mode", never against bash:
bash has no base to compare with.
5. **Keep `%` out of the target's trigger gate** — the deliberate deviation
from word 0's gate. bash expands no `%` form in a redirection word, and
fdshell's fd targets are decided at **parse** time (the attached `>%var` is a
variable source and `>&N` is a dup form; a `/dev/fd/N` word is an ordinary
path word, the magic meaning being read by the resolver at open time — task
#337), so a `%` byte inside a target word is file-name data: `> a%b` creates
`a%b`, `> a%CWD/x` is ENOENT on that name.
 A word carrying *another* trigger still reaches the `%name` arm, so
`> a%log$(echo x)` expands `log`; accepted, owned by task #371. The
`&`-operator's operand word is a target word on this same surface (task
#370): it expands, and the open pass classifies the resolved name, so
`>&$(echo 1)` dups fd 1; only a plain digit run, the `-` and the `%` name keep
a parse-time fast path (task #461).
6. **The here-doc *delimiter* word is not a substitution surface; do not "unify" the neighbours.**
`cat <<$(echo EOF)` delimits on the literal `$(echo EOF)` in bash, and the
`<<<` word right beside it already expands (`cat <<< $(echo hi)` → `hi`).
Folding the delimiter into the target pipeline would break a delimiter bash
matches; the delimiter's own surface stays `bytes::fold::fold_quotes` (quote
removal only, see the POSIX #4.1 entry).
7. **The target opens where the command is opened.** `redirect/open` runs in
the parent for a simple command and inside the forked stage child for a
pipeline stage, so a `$( … )` in a stage's target forks a **grandchild** (the
shape argument substitution already has in the child). The `%fd` cache is
created per open call, the IFS is cloned out of the `ForkCell` before the glob
re-borrows it, and every borrow stays block-scoped (see
"Never hold a ForkCell borrow across a recursive call that re-borrows").
8. **Pins encode behaviour; an rc change is a visible edit.** Task #179 closed
   the divergence this rule used to pin: a failed redirection now fails only
   the command — stderr report, status 1, the shell continues — at bash's
   parity: `echo hi > $(true); echo after` prints `after` at rc 0. Special
   builtins and `exec` keep the POSIX abort scope (bash's default mode
   continues; `set -o posix` agrees with fdshell), and non-redirect failures
   on this surface (expansion, write failures) stay on the abort channel with
   their own pins.
9. **Its one accepted-equivalent mutant is now killed, by narrowing the
   accessor.** The dup arm's gate in `parse/redirect/attached.rs` read the `&`
   bit through the 2-byte window `quoted_bytes(mask, op_pos + 1, op_pos + 2)`,
   whose `op_pos + 1`→`op_pos * 1` mutant only widens a range whose first byte
   the operator gate above has already proven unquoted — green suite, recorded
   as "do not chase". The same bit is now the one-byte
   `mask::quoted_at(mask, op_pos + 1)`, so that mutation answers *unquoted*,
   the dup arm fires on `2> "&" 1`, and
   `attached::tests::quoted_dup_ampersand_falls_through_to_the_path`,
   `redirect::tests::quoted_continuation_byte_makes_the_operand_a_path` and
   `quoted_dup_ampersand_after_a_multi_digit_io_number_is_a_path` go red (the
   `+`→`-` twin dies on index underflow in `parse::block_tail`). Rule: a range
   accessor that is provably equivalent on a one-byte range is a round-trip
   through a wider interface — call the accessor that takes one byte.
10. **The child reports its own failure; the parent's bash-parity message must
    not name a cause the parent cannot observe.** The child's only channel is
    stderr (its stdout *is* the capture pipe) and its exit status is pinned as
    never the command's status
(`tests/cmd_subst.rs::word0_pipeline_stages_and_set_e`),
    so an unresolvable program under strict leaves an *empty* expansion and
rule
    2 answers `ambiguous redirect`. The positive control for a strict
    substitution is a relative `PATH` entry; the pins use `builtin …` or the
    helper binaries so the program ban does not shadow the row.


## A parent-side intercept's words are a substitution surface: expand before borrowing the state
`hash`'s words expand (task #279): `hash $(echo ls)` hashes the name `ls`, not
the literal `$(echo ls)`, `hash -d $(echo ls)` deletes it, `hash *` names the
matches. The surface is `intercept/hash_cmd.rs::run_hash` →
`substitute::substitute_args` (the argument pipeline: the same call `source`
and `set --` make, and the one-word shape of `command_word::fields`), and the
option word is then parsed on the **expanded** fields. Each rule is a bash
5.3.9 measurement:

1. **Expand before `cell.borrow_mut()`, never inside it.** `substitute_args`
re-borrows the `ForkCell` (IFS, `dotglob`, `%fd`, and a `$( … )` forks), while
`hash`'s whole body used to open with `let mut state = cell.borrow_mut()` on
the line right after the trace. Holding that borrow across the expansion is
the "Never hold a ForkCell borrow across a recursive call that re-borrows"
panic, and the conflict would surface as whatever domain error the borrow's
fallback carries. The shape is `source`'s and `set --`'s: expand, then borrow,
then dispatch on the fields.
2. **The table key must be the same text `prehash` stores for word 0.** The
table is keyed by what word 0's expansion produced (`launch.rs::prehash`
stores the *expanded* command word since task #268), so `hash`'s name words
must go through the same pipeline — fold, substitute, split, glob — or the two
key shapes drift. `hash a\*` with a `PATH` file `a*` is the pin (key `a*`, and
the folded `*` is mask-protected so no glob runs, pinned in a directory full
of `aa`/`ab` matches): the fold did not stop being a rule, it moved surfaces
into `substitute/arg.rs`.
3. **Options are parsed on the expanded fields.** `hash $(echo -r)` clears the
table and `hash $(echo -d) ls` is the delete form, because bash parses options
after expansion. The flag test is `eq_bytes` on the **field**
(`words.first()`), never on `cmdline.args`, and `-d`/`-r` take the *rest* of
the fields as their (expanded) name list.
4. **bash's `hash` is not fdshell's `hash`: pin the extensions, do not "align" them by accident.**
Measured: `hash -r NAME…` **ignores** the names (and `-r nosuch` reports
`not found` while clearing the table), `hash NAME PATH` hashes **each name**
(`hash a b c` reports `a` and `c`, hashes `b`), `hash NAME` on a resolved name
prints **nothing**, the listing is a `hits`/`command` table with `hash -l` as
the re-input form and an empty table prints `hash: hash table empty`, a name
with a `/` (`hash ~/bin`) is accepted silently and stores nothing, and
`-l`/`-t`/`-p`/`--`/unknown-option are a whole option surface. fdshell's
`hash NAME PATH` pin, `hash -r NAME…` removal, printed resolved path,
`name<TAB>path` listing, `not found` for a slash name and `hash: bad usage …`
for 3+ fields (and for a bare `hash -d`, where bash has a getopt diagnostic)
are extensions — every one is pinned and owned by task #375, which owns that
option/list surface. `-d` is the plain delete (present → removed rc 0, missing
→ `hash: NAME: not found` rc 1).
5. **0 fields is the bare listing, not an empty name.** `hash $(true)`,
`hash $@` with no positionals, an unset `$zz` and
`shopt -s nullglob; hash zzz*` all expand to zero words and therefore list the
table, rc 0. A 3+ field line is fdshell's usage error, and both the usage
error and a `failglob` miss **abort the run** where bash skips only the
command (the accepted task #179 family) — pin the rc and the missing
`echo after`.
6. **A unit pin of a substitution surface must pass real masks.** An empty
`args_mask` entry reads as *fully quoted*, so `hash a\*` and `hash *` both
stay literal, `hash $n` never splits, and the row passes for the wrong reason
(LESSONS "No substitution surface takes an empty mask"). Build
`vec![false; w.len()]` per word and, for the quoted rows,
`vec![true; w.len()]`. The pair that legitimately keeps empty masks is the pin
that proves an empty mask **is** a quoted word.
7. **Integrate the glob rows in a scratch CWD.** `hash *` is a real filesystem
query; the row's fixture is this file's `Scratch` guard (pid + counter,
removed on drop, LESSONS #255/#342) with `run_in(bin_dir, cwd, script)`, never
the checkout's directory — otherwise the suite's result depends on the
repository's file names.

## An intercept's operand is a substitution surface, and the raw word decides the fdshell-only forms (task #284)
Task #284 made `cd`'s operand expand: `cd $V`, `cd "$@"`, `cd ~`,
`cd "$(echo sub)"`, `cd $((1+1))` and `cd s*` move the base to the directory
the **expansion** names, where master opened the literal text of every one of
them. The surface is `intercept/cd.rs::run_cd` →
`substitute::substitute_args`, and the decision is handed to `crate::cd::cd`
as a `CdTarget`, which keeps no word rule of its own. Each rule below is a
bash 5.3.9 measurement in a scratch directory holding `sub/`, `aa`, `ab`,
`a b/`, `2/` and a directory literally named `-`:

1. **Expand before `cell.borrow_mut()` — this file borrowed first.** `run_cd`
opened with `let mut state = cell.borrow_mut()` on the line right after
validation, exactly the shape #279 item 1 names. The expansion re-borrows the
`ForkCell` (IFS, `dotglob`, `%fd`), and a `$( … )` in the operand forks a
**grandchild** when `cd` runs in a pipeline stage (the shape #278 item 7 has
for a redirect target). The borrow discipline is the whole requirement, and it
is why the target decision sits between the expansion and the borrow.
2. **The decision is the caller's, so `cd()` takes a `CdTarget`.** Letting
`cd()` match on the words forces it to apply the `-`/`%` rules to the expanded
fields (breaking the fd form) and needs `CmdError` for the usage error — a
cross-domain chain out of the `CdError` module (STYLE §4.3). Four arms
(`Home`/`OldCwd`/`Var`/`Path`) state the rule once. The fd table is keyed by
the **bare** name (`substitute/percent.rs` looks the same key up), so the
caller strips the `%` and it is never added back: the obvious-looking
`ShortCStr::concat(&[&"%", name])` inside the lookup fails every `%` row, and
`cd_to_self` (`Var(c"CWD")` opens `%CWD`) is the pin that dies on it.
3. **The `%name` gate runs on the raw word and skips the pipeline entirely.**
Stronger than "the gate is a raw-text test" (#268 item 2): the pipeline must
not *run* on this word, for two reasons — its `%` arm expands `%dir` to the fd
*number*, so `cd %dir` through it becomes `cd 7`, and a missing name fails
**inside** the pipeline, reporting a `Resolve` error where the fd form's
answer is `fd variable not set` under `CmdError::Cd`. Quoting is no gate
(`cd "%d"` is the fd form; bash has no `%` rule, so parity is free and the
stored fd's `Origin`/trace survives). `cd \%d` starts with `\`, so it takes
the pipeline, folds the pair and reports ENOENT on the literal `%d`, as bash
does. A word carrying another trigger too (`cd %d$(echo x)`) is still the fd
form with the name `d$(echo x)`; master behaves the same, and the
per-substitution owner is task #371.
4. **The `-` form fires on the *expanded* field, not on the literal word.**
The task's hypothesis — that `cd -` is a literal-word rule, because bash cds
into a directory named `-` — is falsified by measuring
**in a directory that contains one**: `cd sub; D=-; cd "$D"` and
`cd sub; set -- -; cd "$@"` both return to `OLDPWD`. `cd ./-` is how that
directory is reached, and the pair is the pin: a `Path("-")` target on such a
directory opens it (`cd/tests.rs::cd_path_dash_opens_the_literal_dir`, which
proves the caller owns the rule because `cd` has none).
5. **The field count is the target rule, and 0 fields is the bare `cd`.** No
word at all and a 0-field expansion (`cd $(true)`, `cd $zz`,
`set --; cd "$@"`, `shopt -s nullglob; cd zzz*`) reach the decision
identically and mean `$HOME` — that is the `set --; cd "$@"` probe shape that
surfaced the bug in #219. One field is the directory (the `-` of rule 4
included); two or more are `cd: too many arguments` and open nothing
(`cd a b`, `cd sub extra`, `cd *` in a busy directory,
`cd $(echo a; echo b)`), which replaces master's
"open the first word, ignore the rest". Pin the rc (fdshell's 1, bash's 2) and
the missing `echo after`: the failure aborts the script (the accepted #179
family).
6. **Keep the pipeline's own policies; write none of them here.** `"` never
suppresses an expansion and `'` does, `set -f`/`nullglob`/`failglob`/`dotglob`
apply exactly as they do for arguments (so `cd zzz*` keeps the literal pattern
and fails, while `nullglob` gives the 0-field form), a fully quoted word is
one field even when empty (`cd ""` is the open failure on the empty path where
bash says `cd: null directory`), and escape pairs fold inside the word
(`cd su\b` is `sub`; `cd s\*` is mask-protected, so it never globs). A
**literal** word never splits — `IFS=:; cd a:b` is one name in both shells,
because field splitting cuts *expansion* bytes only — while a scoped prefix
does split the expansion (`v=a:b; IFS=: cd $v` is two fields here, one name in
bash): the `tests/cmd_subst.rs::word0_scoped_ifs_divergence` family, named in
the pin.
7. **Strict mode: measure the ban list, do not extend it by accident.** `cd`
is absent from README's ban list and `cd ..` is the list's own escape hatch,
so `cd`'s operand stays unbanned **on the expanded value too**
(`shopt -s strict; d=/tmp; cd $d` moves the base); the pin makes the flip a
visible edit, and adding the ban is a user decision, not part of a
substitution fix. Never probe strict with a `$( … )`: the ban covers every
absolute `PATH` entry, so `cd $(echo sub)` under strict expands to nothing and
the row silently measures rule 5. The substitution shape itself is owned by
LESSONS: "The redirect target is a substitution surface" rule 10, whose pins
use the helper binaries and a `builtin …` row so the program ban cannot shadow
them.
8. **The two surfaces the fix did not reach are now closed.**
`V=sub; cd $V; echo $_` printing `$V` where bash prints `sub` was the `$_`
half — task #376 closed it, and the row is now the bash-parity pin
`tests/cd_expand.rs::cd_last_arg_is_the_expanded_field` plus its `'…'` twin,
with the unit pair in `intercept/cd/tests.rs`; the rule itself is in the entry
titled LESSONS: "`$_` is the last expanded field". The option half is task
#380: the accepted words are parsed on the **expanded** fields from the head
of the list (`intercept/cd/options.rs::operands`), `--` is consumed and
**ends** the parsing, a lone `-` stays the `OLDPWD` operand, and the first
other word starts the operand list — so every field-count rule above is
untouched, and `$_` keeps the **whole** list because bash sets it from the
last word it read, option words included. Pins:
`intercept/cd/tests.rs::target_consumes_the_accepted_option_words`,
`tests/cd_expand.rs::cd_parses_the_accepted_option_words`, and the `cd --`
rows of the `$_` pin.
9. **A mask pair for an expanding intercept is `false`-mask vs the `'…'` encoding, never an all-`true` mask.**
`run_cd`'s expansion row passes `vec![false; w.len()]`; its literal twin is
the single-quote encoding (`\$V` with every bit set), because a fully
**double**-quoted `$V` expands in bash and in fdshell alike — an all-`true`
"quoted" twin asserts a word bash expands (the pair that legitimately keeps
empty masks is the existing "an empty mask **is** a quoted word" set, #279
item 6). `cd` fchdir's the **process**, so every unit row that moves the base
runs in the `child_test` fork, like `cd/tests.rs`.
10. **A help line's `[-@]` is the getopt magic-`@` marker, not an option** —
accept
    exactly what getopt accepts. `cd: usage: cd [-L|[-P [-e]]] [-@] [dir]`
reads as
    five options, yet `cd -@` measures `invalid option` (rc 2); the real
surface is
    `--`, `-L`, `-P`, `-e`, and the last three are no-ops for a shell whose
move is
    a pinned `O_DIRECTORY + O_NOFOLLOW` fd. Two whole-word pins carry the
divergence
    from bash: a cluster (`-LP`) is not split — a getopt character walker for
a
    no-op option set is unkillable-mutant ground — and the message names the
**whole**
    word (`---` is reported as `---`, where bash names the first bad char,
`--`).
    Pins: `intercept/cd/tests.rs::target_reports_an_unaccepted_option_word`,
    `tests/cd_expand.rs::cd_parses_the_accepted_option_words`.

## The `scan/heredoc/ops.rs` walker, its `pipe.rs` arm and the `lines.rs` neighbour: seven families resolved, one accepted equivalent re-derived (task #513)

The `<<` operator scan walks the run with `advance`-driven bounds. Task #513
resolved the seven mutants this entry used to accept as equivalent: each site
is now written with no operator to mutate (rules 18/22/24), so the families
are gone from `--list`, and the focus run
`cargo mutants -f safe/fdshell/src/scan/heredoc/ops.rs -f safe/fdshell/src/scan/heredoc/ops/pipe.rs -f safe/fdshell/src/scan/heredoc/lines.rs`
reports no miss at all since task #525 resolved item 3 — every family on the
list is operator-free or killed, nothing else. Verify with a **focused** run —
this file's build takes ~40 s per mutant, so a big `-j6` sweep over all
changed files scores them as *caught* (the per-mutant timeout expires before
the mutant is tested) — the sweep's count is not the truth for this file.
**The file list is part of the record:** the walker was split, so
`-f …/ops.rs` alone generates mutants for only one of its files, and a gate
whose list omits the file holding a site reports a clean sweep, not a truthful
one (task #318). A suite that times out under the sweep's own load reports
*caught* for everything, which is why killing the load-flaky tests comes
before chasing any of this.

1. `ops.rs::sites`'s word walk — the old `while i < next` bound was the shield
   (the extra step processed one word-break byte that `advance` classifies
   identically, so no answer could see it; measured green by hand twice, task
   #318). Resolved by task #513: the walk ends through the range's own
   `is_empty` — no operator site (rules 18/24). Its
   outer twin `while i < to` → `i <= to` is    **killed**, not equivalent
   (re-proved by hand): at `i == to` the read is `line.get(to)` of the
   **whole** line — `None` only when the window ends the line — and a token
byte
   there (`\n` is one, task #261) sets `seen_token`, which is exactly what
   `ops/tests.rs::window_end_is_exclusive` pins
(**task #345 rewrote this body**
   — the `seen_token` flag is gone: the site test is `ops.rs::opens_word`,
whose
   run-start arm `run == from` is what a window-end `\n` now feeds — the pin
   kills on the current body too). Coordinates drift as the file
   gains helpers and doc comments, so re-derive them from the loop rather than
   trusting line numbers. The `sites` list is `pub(crate)` and is reused
   **unchanged** for the window-blind count in `scan/heredoc/opaque.rs`.
2. `ops/pipe.rs::precedes_pipe`'s `while k > 0` → `k >= 0` (the walk back to
the
   `|`) — the equivalence had been unproven since task #345 deleted the guard
   that made the extra `line.get(0)` step unreachable; re-proved by hand on
the
   current body (green, task #513). Resolved by writing the walk over the
exact
   range `(0..i).rev()` — the byte tests terminate it, the read at index 0
   answers, and the range carries no operators (rule 18).
  3. Resolved by task #525 — the comment-skip arm's `i + p + 1` → `i + p * 1`
     (the site's second description is item 3 of the task #276 entry, and its
     rule-24 shape is what resolved it): **the recorded mutant is now the
     source** — the entry's own proof licensed it (the extra iteration touches
     only the index, which converges, `advance` consuming the newline being
     state-neutral) — and the jump is written as a method call
     (`Some(p) => i = i.saturating_add(p),`) so no operator is left at the
site
     (rules 22/24): the family — `+`→`*` and its `-` twins at both operands,
     which the focus runs kept scoring as caught — has no site to land on.
      The focused `-j1` run over the five rewritten files reports **no miss**
from
      any of the seven resolved sites; its four misses were the pre-existing
      `segment/bg.rs::line_continues` family (drift from task #313's sweep,
not a
      registry record).
      Task #534 closed that family with a pin at the predicate's own answer
      (`segment/bg/tests.rs::the_three_cursor_rows_are_pinned_at_their_own_answer`:
      comment behind the `&`, command behind it, the line ending at it — each
row
      carries a `<<` so the region jump it decides is real): all seven mutants
of
      `line_continues` now fail a row, measured one by one — the two
      function-head mutants, the `amp + 1` pair, the `&&`→`||` and both
      `delete !`. The segment face alone cannot see the split (every row keeps
its
      segments under `line_continues → true`), which is why the answer itself
is
      what has to be pinned (rules 2/9).
      What stays from the old entry is its rule: an equivalence argument must
      cover every variable the extra iteration can reach — a flag is as
      load-bearing as the index — and a recorded equivalent on a rewritten
body
      is a **new** finding to re-prove by hand.
4. Resolved by task #513 — the **three** `scan/heredoc/lines.rs` loop bounds
this
   entry accepted (each proven equivalent by applying it and running the whole
   suite green, twice, task #318):
   `word_span`'s `while k < to` — the extra step reads `line.get(k)` past
`to`,
   which is `None`, and `k.saturating_add(1).min(to)` clamps to `to`, so a
span
   that runs to the run end ends at the same index; `delimiter_span`'s
whitespace
   skip — at `j == to` the body condition reads `line.get(to) == None`, which
is
   not a space/tab, so the extra bound is never entered;
`first_unquoted_newline`'s
   `while i < line.len()` — at `i == line.len()` the newline test fails and
   `advance` returns `i + 1` with the local state left unread (the function
returns
   `None` either way). All three now end through the range's own `is_empty`
   (rules 18/24), bodies and clamps unchanged — and the file's one remaining
   mutant, `substitution_span`'s guard `||`→`&&`, was re-pinned at the
helper's
   exact value by
   `tests.rs::the_substitution_guard_demands_the_full_dollar_paren_pair` (a
   non-`$` word byte before a `(` with a matching `)` inside the window: the
guard
   must fall through, and under the mutant the paren scan jumps the walk past
the
   `;`). Item 1's lesson sharpens the
   *why* the old bounds were safe: each body **tests its own condition** at
the
   extra index (`matches!(…)`, `!= Some(&q)`) and `word_span` clamps with
   `.min(to)` — not because `line.get(to)` is `None`, since a window's `to` is
a
   real byte of the physical line.
## A delimiter word is a word: quote removal strips every quote byte, not one surrounding pair

`<<a'b'c` must delimit `abc`, as bash does (task #207). The delimiter text is
built from **raw line bytes**, so it is the one word the shell does not take
from the tokenizer — and it had its own private quoting rules: `Operator::new`
folded escape pairs with `bytes/fold.rs::fold` (which keeps the quote bytes)
and then a private strip in `scan/heredoc/lines.rs` removed
**one surrounding pair**, so `<<'x'y'z'`, `<<ab'c'`, `<<""Q"x"`, `<<a"b c"d`
kept quote bytes, their terminator lines never matched, and the delimiter's
quoting never reached the body's expand/literal flag. All three rules are now
decided in `Operator::new` (shared by the byte scanner and the token parser,
so the two levels cannot diverge):

1. Quote removal strips **every** `"`/`'` marker byte, in the **same pass**
that folds the escape pairs: an escaped quote is data, and a pass that strips
first cannot tell `<<a\"b`'s escaped quote from a marker (`<<a\"b` delimits
the literal `a"b`, and the pair that produced it is what quotes the word — see
item 2). The machine is one private `fold_impl(raw, keep_quotes)`; `fold`
keeps the bytes, `fold_quotes` applies quote removal and reports `quoted` = a
POSIX **quote operator** was seen.
2. `quoted` is *any* POSIX quote operator in the word, in any position: a
`"`/`'` marker byte (`<<a'b'c` is literal exactly like `<<'abc'`)
**or a folded unquoted `\X` pair** — POSIX XCU 2.3 counts `\` a quote
operator, so `<<E\OF`, `<<\E\O\F` and `<<\$HOME` make the body literal just
like `<<"EOF"` (task #263, which re-pins
`parse/heredoc/tests.rs::layout_escaped_delimiter_folds` to
`expand == false`). The flag is decided in `fold_impl`'s escape arm, on the
pair the pass consumed, **never** by a second scan of the raw word:
`raw.contains(&b'\\')` is a byte-identical private copy of the quoting rule
(the drift trap this file names for tasks #323 and #247) *and* it cannot tell
a `\` inside a `'…'` span from an escape pair (POSIX §2.2.3: a single-quoted
span has no escape pair). A trailing lone `\` escapes nothing, so it is no
pair and quotes nothing (`E\` → `quoted == false`, pinned in
`scan/heredoc/op/tests.rs`). The exception landed with task **#555**: a
`\<newline>` pair the pass **drops** sets no flag — XCU 2.3 counts the pair
that *folds* into a byte, and a dropped pair produces none (measured:
`X=zzz; cat <<a\` + `b` + `$X` + `ab` prints `zzz` and is silent — the joined
word is unquoted, so the body expands; pinned in
`bytes/fold/tests.rs::fold_quotes_drops_a_newline_pair_without_the_flag`). A
quoted body is also verbatim w.r.t. `\<newline>`: `parse/heredoc.rs` gates
`strip_continuations` on the same flag, so flipping it changes the body's
**bytes** as well as its expansion — measure both.
3. The byte-level word span must consume **both** quote kinds:
`scan/heredoc/lines/word.rs::word_span` consumed a `'…'` span whole (added by
#141) and a "…" span byte-by-byte, so `<<'a <<b'` and `<<"a <<b"` cut the word
at the quoted space and counted the inner `<<b` as a **second** operator — the
"byte-level and token-level rules must agree" trap in its pure form. A word
rule written at the byte level is only valid for both quote kinds.

Standing rule, measured today against bash 5.3.9 (this entry shipped it as an
open residual; the superseded task #266 owned it, and task #446 owns it
today): the delimiter word **may contain** a `<<`, and the heredoc
**terminator line is not command bytes** — the pre-parse passes blank the
terminator line's structure bytes, so its own `<<` is heredoc data (the
per-line body allocation stays aligned with the token count:
`operator_count_opaque` counts 2 where the plain `operator_count` sees 3 on
`cat <<'a <<b' <<EOF` + two bodies + `a <<b` + `EOF`), an unbalanced quote
byte on it never reaches the tokenizer's quote check, and its `|` never splits
a pipeline. Both shapes print their body at rc 0, bash parity: `cat <<'a <<b'`
+ body + `a <<b`, and `cat <<a\"b` + body + `a"b` (the escaped-quote delimiter
of rule 1). Pins: `tests/heredoc.rs::a_terminator_line_with_a_chevron_is_data`
(quote, trailing-statement, pipeline and block twins),
`a_terminator_line_with_an_unbalanced_quote_is_data`,
`scan/heredoc/tests.rs::terminator_spans_of_an_unbalanced_quote_delimiter_line`,
`scan/heredoc/opaque/tests.rs::a_window_spanning_a_body_and_its_terminator_blinds_the_terminator_chevron`.
The mechanism is the entry
LESSONS: "A heredoc terminator line is structure, not command bytes"; the
body-line half of the class is #311's, pinned by
`tests/heredoc.rs::single_line_block_body_heredoc_of_a_quoted_delimiter_and_unbalanced_body_is_verbatim`.

Measured boundary of the same entry: the delimiter word's *flag* rule is now
bash-parity, its *word-span* rule is not, and the two must not be conflated.
An escaped whitespace byte inside the word (`<<a\ b`, `<<\ b`, `<<a\<TAB>b`)
and a `\` at the end of the word before the newline (`<<E\`) still diverge —
bash joins the word across the pair (delimiter `a b`, ` b`, `a<TAB>b`, and
`<<E\` joins the next line into `Ezzz` with its EOF warning, rc 0) where
fdshell splits the word at the whitespace byte and reports a parse error at rc
1. `bytes/fold.rs` is not the fix for those rows: the span is built by
`scan/heredoc/lines/word.rs::word_span`/`lines.rs::delimiter_span`, which step
one byte at a time. The owner was task #349 (the flag flip then left every one
of those rows rc 1, unchanged).

**Closed by task #347 for the pair half, and the boundary is narrower now**
(measured against bash 5.3.9): `word_span` consumes an unquoted `\X` pair
whole, so the escaped-whitespace rows are bash parity — `cat <<a\ b`, `<<\ b`,
`<<a\<TAB>b`, `<<a\;b`, `<<a\|b`, `<<a\)`, `<<\;`, `<<\|`, their `<<-` and
io-number twins, and `X=v; cat <<a\ b` + `$X` (the pair quotes the body) all
print their body at rc 0. The **`\` at the end of the word** member is
narrowed but not closed: the tokenizer's continuation join (`<<E\` + `zzz` →
the word `Ezzz`, `<<a\` + `a\` → `aa\` — the pinned script's last line has no
final newline, so bash's trailing lone `\` keeps its backslash; give that line
a newline and the pair joins and the word is `aa`) is decided by task **#489**
and landed with task **#555**, in
`tests/heredoc.rs::an_escaped_delimiter_word_at_the_line_end_keeps_its_owners`
— since task **#364** both shells run these rows at rc 0 with an end-of-file
warning, so only the word text (and the warning count it produces) stays with
#489. #349's remaining scope was that join (its pair half landed in #347); the
pins are `scan/heredoc/tests.rs::skip_escaped_delimiter_word_is_one_word` and
`parse/heredoc/tests.rs::escaped_delimiter_words_fold_the_same_at_both_levels`.

**The join's owner, decided on #489's measurements (the arm landed in #555)**:
it belongs to the folding machine the delimiter word already shares —
`bytes/fold/raw.rs::fold_impl`'s escape-pair arm — not to a pre-region-scan
text pass and not to `parse/heredoc/strip.rs`. The arm landed as planned (task
#555): a new branch after the two quote-toggle arms, gated on `!single` (POSIX
§2.2.3 — a `'…'` span has no escape pair), dropping **both** bytes of a
`\`+newline pair inside double quotes as well as outside, the same arm
`parse/quotes.rs` runs, and setting no quote flag (the measured exception is
in rule 2 above). The word text decides both the warning *and* the
delimiter-line match, and both come from `Operator::new` → `fold_quotes` →
`fold_impl`, the machine this entry names as shared by the byte scanner and
the token parser; the rule decided anywhere else is a private copy of the
folding rule (the #323/#247 drift trap). The word **walk** is already right at
both levels (`scan/advance.rs` consumes a `\X` pair whole,
`parse/token/escape.rs::read_escape` keeps the pair in the word text), only
the pair's **fold** is the odd one out — and it must agree with the house's
own substitution pass for the same word (`substitute/arg/escape.rs::unquoted`
drops a `\<newline>` pair). A join *before* the region scan is not available
at the byte level: the windows end at the newline by construction and
`word_span` clips a pair to `to` (pinned by
`scan/heredoc/tests.rs::delimiter_span_clips_a_trailing_escape_pair_to_the_window`,
load-bearing for the window/subset invariant of `scan/heredoc/regions.rs`), so
the byte level's raw word stays clipped and the text rule is where the join
can live. The body side already implements the rule and is at parity
(`strip_continuations`, pinned by
`tests/heredoc.rs::heredoc_body_line_continuation_joins_the_lines` and
`heredoc_body_pairs_backslashes_left_to_right`), so the word side was the
missing half; the control row proves the rule is about the pair and not the
newline — POSIX gives a `'…'` span no escape pair, and `cat <<'a\` + newline +
`b'` is parity today. `bytes/fold.rs::fold_mask` (the `>a\` + `b` redirect
target — bash writes `ab`, fdshell a file named `a` + newline + `b` — the
`command`/`builtin` name fold, the replacer) **took the arm** (#555, decided
once): it is mask-blind, because a single-quoted span's literal backslash
reaches the word text as the encoded `\\` pair, so a `\`+newline pair reaching
this arm is the tokenizer's own escape pair — the same reasoning as
`substitute/arg/escape.rs::unquoted`, which drops the pair regardless of the
mask state. The five surfaces it feeds move to bash parity, pinned by
`tests/backslash.rs::escaped_newline_joins_the_word_on_the_mask_surfaces`
(word 0, `builtin`, `command`, `exec`, the redirect target, and the
single-quote control that must stay parity).



## `finish_command`'s `spec_at += 1` mutant became killable when duplicate redirect targets became legal; its `args_from - 1` neighbour is killable too
`cargo mutants` on `parse/command_args.rs` (task #109) found two mutants on
lines that are not escape-fold code:

1. `command_args.rs:33:73` `collect_range(tokens, args_from - 1)`: the `-`→`/`
mutant (range widened by one token, to `args_from`) and the `-`→`+` mutant (to
`args_from + 1`) are **killable, not equivalent** — recorded here because the
first analysis got it wrong. The claim
"the command word is by construction the first *non*-assignment token, which `collect_range` skips"
holds only when `kw == 0`. On the `command`/`builtin` keyword path
`args_from = prefix_len + kw + 1` with `kw = 1`, so the widened range includes
the command **name** word, which can be assignment-shaped: with a `PATH` file
named `X=1` that echoes `$X`, the real code prints `[]` for `command X=1`
(bash prints `[]`) and both mutants print `[1]`. Pinned by
`command_keyword_keeps_the_name_word_out_of_the_env_prefix`
(`tests/backslash.rs`), which also runs the `A=2 command X=1` shape. Rule: a
range widened by "the word before the args" must be checked on every path that
computes `args_from`, the keyword path included. Task #146, which #101's
review opened as a request to *accept* this neighbour as an equivalent mutant,
is closed by that correction plus the two pins: the integration test above and
the in-process unit pin
`test_env_assign_prefix_stops_before_the_keyword_name_word`
(`parse/tests.rs`), whose `env_assigns.is_empty()` assertions fail on `-`→`/`
and `-`→`+` for `command X=1`, `builtin X=1` and `A=2 command X=1` with no
fork and no scratch `PATH` file. A focused run on that tree
(`cargo mutants -j4 --test-tool nextest -f safe/fdshell/src/parse/command_args.rs`,
11 mutants) measures every generated mutant of this file **caught**, the one
exception being `command_args.rs:23:5`
(`replace finish_command -> Ok(Default::default())`), which is Unviable — so
the file has no accepted equivalent mutant and its `args_from - 1` bound must
stay load-bearing for any future refactor (task #151's split).
2. `command_args.rs:61:21` `spec_at += 1` → `spec_at *= 1`: `spec_at` indexes
the heredoc body specs of the *next* `<<` operator of the same command. It was
accepted-equivalent **only while single-heredoc-per-command-fd stood** (two
heredocs on fd 0 were rejected at parse with `duplicate redirect target`, so
index 1 was never read). Task #105 made duplicate targets legal (POSIX #2.5
last-wins), so the mutant reads the first body for the second operator and
prints it twice: killed by `test_heredoc_twice_keeps_both_bodies_in_order`
(unit, two distinct bodies) and
`heredoc_bodies_of_one_command_are_read_in_operator_order` (integration,
`wc -c` of the second body = 3 bytes, not 2). Rule:
"equivalent because the input that reaches here is rejected" is a *temporary*
claim — it must be re-checked when the rejection is removed, and the
acceptance note should name the rejection it depends on; and a spec walk that
consumes a list positionally is observable the moment the list can hold more
than one entry, so a parse test asserting the **exact list contents** with
distinct entries is the cheap kill.

The neighbours of `command_args.rs:24:24` (`tokens.get(args_from - 1)`, the
command mask) are **not** equivalent: `-`→`/` and `-`→`+` read a later word's
mask, and a quoted command word with an escape pair (`"e\cho" hi`) exposes
them — the mask must be word 0's, so the pair stays in the name and the lookup
misses. Pinned by `command_name_folds_escape_pairs`.

The stage-level twin is `parse/pipeline/stage.rs`'s `*spec_at += count` (`:53`
block, `:77` command); its `*=`/`-=` mutants hand the next stage the first
body, caught by `parse/pipeline/stage/tests.rs` and, for `count`,
`test_heredoc_pipeline_spec_window_advances_by_operator_count`
(`parse/tests.rs`); the plain shape is pinned by the new rows.

## A function-call frame must be popped on **every** `try_call` exit path
`local` needs a per-call variable frame (`state/frames.rs`).
`function_call::try_call` pushes it right after `swap_positional` and pops it
*before* propagating the body's result, exactly as `restore_positional` is
called before `result?` (task #108). The three exit paths are: the body fails
(a `Report` propagates), the body `return`s (`LoopControl::Return` → converted
to `None`), and the body `break`s out of a loop inside the body
(`LoopControl::Break` propagates to the caller's loop). A frame left on the
stack is a silent corruption: the next `local` in a later call writes into the
stale frame, so `end_frame` restores the wrong values. Rule: pair the push/pop
around the recursive call and pin every exit path with a test
(`failed_body_restores_the_frame`, `return_in_body_restores_the_frame`,
`break_out_of_the_body_restores_the_frame` in `function_call/tests.rs`).

## A save/restore frame must carry `strings`, `exports` and `IFS` together
The `local` frame is the `run_env::EnvSave` shape (see the scoped-assignment
lesson above), and the same three fields are needed for the same reasons:
writing `state.exports` is what makes a `local` visible to children forked
*inside* the call (`export E=env; f(){ local E=loc; env | grep ^E=; }; f` →
`E=loc`, bash parity), and `IFS` needs its old value saved separately because
`set_var` syncs `state.ifs` and the split set is a **field** — the per-name
entry restore cannot reach it, so a `local IFS=:` would leak through the field
without `old_ifs`. (Since task #388 the entry half of the frame covers the
name too: `IFS` is seeded in `strings` at the default split set at startup, so
the seed is what `end_frame` puts back — the field and the entry must agree,
and both are pinned.) The declare form (`local NAME`, no `=`) must leave
`exports` untouched: bash keeps the export attribute global, so
`export E=env; f(){ local E; env | grep ^E=; }` still shows `E=env`. Restore
the recorded `IFS` last, after the entry loop.

**Extension (task #593):** the rule is about **every mirror field**, not just
IFS — any field a setter syncs from a store name must be carried by both
save/restore structures under the same first-touch discipline. The `OPTIND`
counter (`state.optind`, synced by `set_var`/`unset_var`) is the second such
field: `end_frame`'s per-name `restore()` helper writes the stores directly
and never goes through `set_var`, and `EnvSave::restore`'s entry loop only
syncs the field through the setter when an entry existed — the unbound-name
branch removes the entry **without** the setter, and bash reaches exactly that
branch after `unset OPTIND`. Record `old_optind` on the same first touch and
write it back after the entry loop. Pins: `state/frames/tests.rs`
(`a_local_optind_restores_the_counter`,
`first_touch_keeps_the_caller_counter`), `run_env/tests.rs`
(`apply_syncs_optind_and_restore_reverts_it`,
`restore_reverts_the_counter_when_the_name_was_unbound`,
`drop_new_exports_keeps_the_optind_entry_and_the_counter`).

**Extension (task #532):** the **array store** is the third store a `local`
must carry, beside `strings` and `exports`. `state/frames.rs::VarFrame` gained
an `arrays` map recorded on the same first touch and written back by the same
`restore()` helper (now generic over the value type), and
`intercept/local.rs::store` takes the store entry away for **both** forms —
bash's `a=(1 2); f(){ local a; echo "[$a]"; }; f` answers `[]` inside and
`1 2` outside, and `local a=zz` shadows the array with the scalar. Miss it and
the frame restores a name whose array the call has already mutated.

## `local`'s name comes from the raw word; its value from `substitute_arg` with the assignment mask
The name is the raw word up to the first `=` (never substituted, so
`local '$x'=1` shadows the literal name `$x`), and the value goes through
`substitute_arg(value, mask, cache, cell)` + `run_origin::assign_origin`
exactly as `run_dispatch/assign_str.rs::set` does — no IFS splitting, no
globbing, so `local x=*` stores `*` and `local v2=$v` with `v="a b"` keeps the
space. Since task #217 the mask is the **value word's own** quote mask, not
`&[]`: `local` reads `CommandLine::args_mask` by index (never `zip`) and
slices it at the `=` with `parse::envassign::value_mask`, the same offset the
`Assign` of the other two surfaces carries (see
"A value substituted with an empty mask folds quoted escape pairs as unquoted").
`substitute_args` would glob `x=*` into a file list. Rule: any new
assignment-shaped builtin expands its values with the bare-assignment path,
not the command-argument path, and passes the value's own mask. Task #632
extends the rule to the **name** half of `export` (LESSONS: "Every word of an
intercepted command is a substitution surface"): the name runs the same pass on
the word's own mask prefix (`parse::envassign::name_mask`/`name_spans`), so
`export "$n"` names what `n` holds; `local` keeps its raw name.

## Verify the syntax against fdshell itself before pinning a bash-verified expectation

The single-spelling families are where this bites. The braced word-carrying
operators were implemented for the **colon** spelling only (`:-` `:=` `:+`
`:?`), so `echo "[${v+set}]"` printed the literal and the pins wrote around it
— `safe/fdshell/tests/local.rs` used to read
"`${v+set}` is not fdshell syntax". Task #628 implemented the bare spellings
(`-` `+` `=` `?`) as **the same arms**, the spelling reduced to the two facts
the operator table answers: the operator's byte width, and whether a null
value counts as unset (bash: `v=; ${v+x}` prints `x`, `${v:+x}` prints
nothing). Writing the arms twice is what let one arm drift; one arm plus one
bit of data is the shape that cannot. The rule that earned this entry its keep
is unchanged: measure fdshell before pinning, because a pin written around a
missing arm pins a limitation instead of the feature. The family's pins are
now `safe/fdshell/tests/colon.rs` (both spellings, the `set -u` rows, the word
pipeline) and `safe/fdshell/tests/local.rs`. (Single quotes are supported
since task #141 — a `'…'` span strips both quote bytes and masks every byte in
it, so integration tests may use them freely; `safe/fdshell/tests/quotes.rs`
is the pinning file. This entry used to be about their absence.)

## Integration tests contribute **no** coverage — the fdshell child exits without flushing gcov data
`nix build .#coverage` counts in-process hits only. An integration test spawns
`CARGO_BIN_EXE_fdshell` (instrumented), and that child finishes on
`exit_group`, not `exit()`/main return, so the gcov runtime never writes its
`.gcda` file; the child's lines read 0 hits in `coverage-report.txt` no matter
what the test asserts. The repo's print-path code is therefore covered by
**unit** tests in the `<module>/tests.rs` file that call the builtin with a
real cell and assert the state it leaves behind
(`envfilter/tests.rs::list_prints_rules` is the precedent), while the
integration file pins the exact bytes on stdout. Rule: when a new builtin
prints, pin the bytes in `safe/fdshell/tests/<name>.rs` *and* exercise the
print path from a unit test, otherwise `.#coverage` shows the loop as
uncovered (the pre-existing 0-hit loops in `set_list.rs::list_fds`, `set -o`
bare listing and `alias_cmd.rs` are this same effect).

## The unset-parameter rule is one rule shared by all four arms
POSIX 2.6.2 makes an unset parameter expand to the empty string, and `set -u`
makes it an error. The four parameter arms (`$name`, `${name}`, `${#name}`,
`${!name}`) must agree, so the empty + nounset decision lives in one place:
`resolve_var_name` is the rule for `$name` and `${name}`, the `${#name}` arm
bails on the same `UnboundVariable` and prints `0` otherwise (POSIX 2.7.1: the
length of an unset parameter is 0), and the indirect arm reuses
`UnboundVariable` with the **whole braced body** as the name, which is what
makes the nounset message bash's `!q: unbound variable`. A per-arm literal
fallback is the drift source: the #118 nounset commit added the bail to
`$name` only, and the braced arms silently kept printing literal text. Rule:
put the unset policy in the shared lookup, never in the arm that renders the
value. Deleting `literal_braced` is part of the same rule — dead code with no
coverage is a coverage hole, so remove the literal path once no arm can reach
it.

## A mask-alignment test must bind the variable it probes
`var_name_consumption_keeps_mask_alignment` checks that a consumed name's
quoted mask bit does not leak onto the following byte. When an unset name
expands to empty, the assertion becomes vacuous: an empty expansion has no
bytes, so the trailing byte's bit is the same under any mask bug. Bind the
name (`v=W`) so the expansion contributes bytes and the trailing `:` keeps its
own bit; pin both the bytes and the mask vector. The same rule applies to any
test that asserts a property of the *expansion* — an empty expansion asserts
nothing.

## Grep for literal-printing tests is not enough: state-asserting unit tests hide the same dependency
The plan's grep over `tests/` found the three integration tests that printed
literal text (`set_opts.rs`, `read.rs`, `last_arg.rs`), and the full suite
surfaced a fourth: `src/tests/run.rs::string_assign_unknown_var_is_empty`
asserts the *state* `x=$nonexistent` leaves behind, so it fails with no
visible printing. Rule: after changing a value-producing rule, run the whole
suite (`--no-fail-fast`); the state-asserting unit tests are the ones grep
cannot see.

## A new bail must not steal an accepted literal divergence: guard the degenerate name before dispatching
`${!}` (an empty indirect name) reached `resolve_indirect` because the `!`
dispatch in `brace.rs` ran **before** the `${}` empty-name guard, so the new
`InvalidIndirect` bail turned a pinned rc-0 literal divergence into an rc-1
divergence. Rule: when a task adds a bail, walk the dispatch order for each
degenerate input (an empty name, an empty body), and keep accepted divergences
rc-identical to master. Write the literal guard **once, before** the dispatch,
so every arm shares it (`${}` and `${!}` are the same case), and give every
accepted divergence both a README bullet and a test pin — a divergence in
neither is an undocumented rc change.
The audit that rule asks for is what let task #260 retire half of it: `${!}`
became bash parity (the last background pid, empty with none) at the **same**
rc 0, so the guard split into `${}` (kept literal) and `${!}` (a value), and
the rc-invariance is why the change needed no rc audit — the pin moved with the
behaviour (`tests/unset_expand.rs::empty_indirect_name_is_the_last_bg_pid`).
An rc-identical divergence may still be *retired* by a parity change; the rule
is about the rc, not about the literal.

## The operator scan can manufacture the empty name, so the degenerate guard runs ahead of it
Task #106 moved the `${}`/`${!}` guard ahead of `split_operator` and still
left a nameless message: the scan of `${%x}` returns the empty name (a pattern
operator at index 0), so `param_value` bailed `UnboundVariable { var: "" }` →
`: unbound variable`, which names nothing (STYLE §4.7) and broke master's
`%x: unbound variable`. Rule: a scan that *produces* a name is a new source of
degenerate input — guard an empty scan name before the dispatch and resolve
the whole braced content as the parameter name, so every nounset message
prints a name. Pin the scan result (`scan(c"#x")` is a scan fact, not an
expansion) **and** the expansion (`set -u; printf "[%s]" "${%x#y}"` rc 1,
nounset-off rc 0 empty).

## Verify bash's real output before pinning a test, not the task text

Three faces of *measure, don't quote*.

- **A task description's example output is a claim, not a measurement.** Task
  #106's description claimed `${v#a*c}` → `bcabc` and `${v##a*c}` → `bc`; bash
  5.3.9 gives `abc` and the empty string, and the plan's "measured" table had
one
  more wrong row (`${!ind%bc}` → `abcab` is really `abca`). Task #176's
  description had two more: its `${!v+z}` row described the **bare** `+` (not
a
  colon operator at all — #257's family, and master's output is rc 1
  `v+z: invalid indirect expansion`, not `[]` rc 0), and its pin
  `v=undef; ${!v:-z}` → rc 1 was the **target-unbound** case, which bash
answers
  `z` rc 0 (the rc-1 case is the *name* being unbound: `${!undef:-z}`). Rule:
  check every claimed example against `bash -c` on this machine before writing
  the assertion, and pin the measured value. Shortest/longest anchored
matching
  is computable by hand; a row that mixes up a name with its target reads
  plausibly and is still wrong.
- **Measure the plan's bash table on the rows it labels "fdshell-identical"**
  Three rows of task #276's table are not — `{ cat 3<<T; }`,
  `f(){ cat 3<<T; }; f` and the group's plain-`<<` row — all for pre-existing
  reasons the table did not test. Each row's outcome is a property of its
  **shape**, so write the shape beside the number: this file cites the same
  shape strings for two opposite outcomes. **Terminated** (script form — the
  `<<` line, the body lines, then the delimiter line): the **group** rows
  diverged, because a here-doc in a **group** body claimed no body region —
  `{ cat <<T; }` + body + `T` reported
  `here-doc: missing terminating delimiter line 'T'` rc 1 where bash prints
  the body at rc 0, and `{ cat 3<<T; }` + body + `T` the same rc 1 where bash
  prints nothing at rc 0 (a numbered here-doc feeds fd 3, not `cat`'s stdin).
  Task **#315** closed the gap — the group branch claims its own
  regions like the other two block branches — and the rows are pinned at bash
  parity, with the nested-group def body, by
  `tests/heredoc.rs::heredoc_in_a_single_line_group_body_prints_its_region`.
  The **function-definition** form is at parity, closed by task **#305**:
  `f(){ cat <<T; }; f` + body + `T` prints the body rc 0 and
  `f(){ cat 3<<T; }; f` + body + `T` prints nothing rc 0, measured,
  pinned by `tests/heredoc.rs::heredoc_in_function_body` and
  `heredoc_of_a_terminated_function_body_line_prints_on_every_call` (the plain
  `<<` rows); the numbered row is pinned by its own
  `tests/heredoc.rs::numbered_heredoc_in_a_function_body_feeds_the_descriptor`
  (numbered form only).
  **EOF-starved** (one `-c` line, no delimiter line): all four shapes — both
   group and both function forms — reach **parity** with task **#364**: bash
   warns `delimited by end-of-file` and exits 0, and fdshell matches with its
own
   wording. That was the statement-level missing-delimiter family, owner task
   **#429**, closed by the accept-and-warn rule; its line
   with #315 is drawn in the entry
   LESSONS: "A function-definition body is a block body for the region rule too"
   (the starved first operator was **#429**'s; the group's unclaimed region
was
   **#315**'s and is closed). The **mid-run** keyword-block row of this family
is bash-equal,
  pinned in `tests/heredoc.rs::mid_run_heredoc_parity_family` and
  `midrun_block_body_heredoc_is_region_scanned`; `( cat 3<<T )` was not a
  subshell at all (before task #316); `cat 3<<T <&3`/`1>&3` **reported** `fd 3 is
  not open` because a `>&N`/`<&N` source was resolved against the *parent's*
  fd table, never against a descriptor a sibling redirect of the same command
  opened (task #178; the gap closed with task #337).
  Recording the measured behaviour as pins and naming the owning task is the
  deliverable; inventing a bash-parity assertion for a gap this task does not
own
  is not. The same table defect reappeared on task #312 (`N<<<word`): its
  acceptance row `cat 3<<<str <&3` (bash prints `str`) was #178's gap,
  unchanged by that task's here-string fix — the pins were `fd 3 is not open`
  in `prefixed_here_string_sibling_dup_cannot_see_the_descriptor`, renamed
  `prefixed_here_string_sibling_dup_sees_the_descriptor` and pinned at parity
  by task #337. The content rows still use `exec 3<<<x; cat <&3`, which *is*
  observable (the descriptor is in the shell's table by the time the next
  command runs).
- **Re-measure a bug on `master` before planning its fix: the task that pins a
  divergence may be the task that closes it** (task #295). A filed divergence
  ("a here-doc in the **body** of a multi-line mid-run keyword block claims no
  body region, so `true && while :; do cat <<T; break; done` + `bodyT` + `T`
  reports `here-doc: missing terminating delimiter line 'T'` rc 1 while bash
  prints `bodyT` rc 0") turned out to print `bodyT` rc 0 in **both** shells on
  `master`. The description stayed true about the mechanism it blamed
  (`segment/line/flush.rs::flush_line` does emit a body-less run, `single_line
==
  false`) and false about the shape reaching that branch:
  `segment/block/midrun.rs::skip` keeps the block's bytes inside the run and
  never moves `book.line_start`, so the multi-line run's `off` is `>=
  line_start`, `single_line` is true, the flush takes the physical line's
whole
  region stream, and the run's `<<` gets its body. The body-less branch is
  reached only by a flush **deferred past a newline** — a line-opening `&`; a
  trailing `#` left the family when #333 decided a `#`-terminated line owns
its
  body stream (`segment/line.rs::end_comment` flushes on the comment's line,
so
  the branch is a defense, not the comment path's behavior). A report measured
  on an intermediate state of a task branch reads as a divergence on `master`.
  - **Bisect such a claim in minutes.** The repro is a two-line script, so a
    build-and-measure loop is enough:
`git worktree add /tmp/opencode/wtN <base>`
    (the repo worktree stays clean), `CARGO_TARGET_DIR=/tmp/opencode/tgtN`
(the
    repo's `target/` untouched), a loop that runs
    `cargo build -p fdshell && target/debug/fdshell -c "$script"` and compares
    stdout/rc to `bash file < /dev/null`. An incremental build is ~2 s, so a
    binary search over a couple of hundred commits is a handful of builds —
and
    the answer is usually the feature task's own commit, with the reported
shape
    unparseable at its parent. The earlier measurement was simply never
re-taken
    against the merged version.
  - **The deliverable of a bug that no longer reproduces is pins, not a fix.**
    Pin the reported row and its family at three levels — the integration
table
    (`tests/heredoc.rs::mid_run_heredoc_parity_family`, 19 bash-measured rows:
    the operator in the block's condition, two `<<` in one body, every
keyword,
    the `|` stage, `<<'T'`/`<<-T`/`3<<T`/`<<<`, a `#` behind the run), the
unit
    level
(`segment/line/tests.rs::flush_line_a_multi_line_run_claims_its_line_stream`
    locks the flush bookkeeping that the reported bug would break), and the
    divergence family next door
    (`tests/cond_blocks.rs::multi_line_mid_run_constructs_with_a_body_heredoc_stay_measured`,
    rc 1 vs bash rc 2). Then correct every doc that lists the closed task as
an
    owner (the plan table entry, `README.md`, `POSIX_COMPATIBILITY.md`) and
name
    the owner of each residual member. **Never** implement the residual family
    inside the measuring task: the `single_line == false` fix was #333's, it
    needed #333's decision, and it pins behaviour in `segment/bg/tests.rs`
that
    #333 owned. #333 decided it: a `#`-terminated line **does** own a body
stream
    (bash reads the body after the *logical* line, comment included), the
flush
    and the region jump sit at the cursor in `segment/line.rs::end_comment`,
    and
    the `single_line == false` arm is the total-function defense for the
    `&`-deferred runs alone. A pins-only task's biggest risk is the temptation
    to fix the neighbour rows it discovers.
- **A measurement taken through a quoting layer measures that layer** (task
  #621). bash expands the **right side of an assignment** — `PS4="$(echo S)"`
  stores `S` — so a row spelled that way proves nothing about the expansion it
  claims to measure. Task #621's `promptvars` row did exactly that:
re-measured
  with the script passed **verbatim** as one argv word (`PS4='[$v] '`, single
  quotes inside), bash leaves it unexpanded, so the shopt gates `PS4` as it
  gates `PS1`/`PS2`, and the plan's decision built on the row was wrong. Pins:
  `safe/fdshell/tests/xtrace.rs::ps4_follows_the_promptvars_shopt`,
  `safe/fdshell/src/repl/prompt/tests.rs::ps4_follows_the_promptvars_shopt`.
- **Re-measure fdshell's `master` too, not only bash** (task #256). A task's
  table is a claim about the codebase as it was when the task was *filed*, and
  the codebase moves between filing and execution: #256's cases 1 and 2 had
  already aligned by the time it was planned. #106 made the pattern family
  answer a bound-but-empty target through `param_value`'s `Some(val)` arm, so
  its claimed `rc 1 !v: unbound variable` row never reproduced on any master
  since, and #176's merged spelling rule matched bash on the bare `+` row the
  task predicted would diverge in value. Measure both shells on the current
  `master` and pin the measured pair; a pins-only task whose divergence has
  already closed documents the parity, it does not "fix" it.

## Word patterns have no `FNM_PERIOD` rule
`${d#*c}` on `d=.abc` strips the whole value, while the pathname glob with
`dotglob` off refuses the leading dot. A word pattern is not a pathname: pass
`dotglob = true` into `match_component` from `substitute/param_op/pattern.rs`
and pin the leading-dot case, or the shared matcher's glob rule leaks into the
expansion.

## The nounset rule is operator-family-dependent, the indirect rule is not
`set -u` bails `${undef#q}` (rc 1, `undef: unbound variable`) but prints `x`
for `${undef:-x}`: the colon family carries its own word, so it never needs
the parameter, and the pattern family has no fallback. Only that **bail** is
family policy — pass it *into* the shared lookup (`resolve/param_value.rs`) as
a flag: `param_value` checks `set -u`, `colon_value`/`colon_target` are
exempt, and the `!name` resolution (strip the `!`, the target validation, the
nounset message naming the **whole body** `!p`) lives in exactly one place
(`indirect_target`/`indirect_value`). Duplicating the `strip_prefix` per arm is
the drift source. Three consequences, measured on bash 5.3.9 (task #176): the
exemption is about a **value**, not about the reference —
`set -u; v=undef_target; ${!v:-z}` prints `z` at rc 0, while an unresolvable
reference is rc 1 in every family (`${!undef:-z}` →
`undef: invalid indirect expansion`; `p=""; ${!p:-z}` →
`: invalid variable name`), word or no word; `:=` resolves its
**write target** through the same rule, so `${!v:=q}` assigns the parameter
`v` points at (`x` when `v=x`), never a variable literally named `!v`, and
bails before writing when the reference is unresolvable; and the degenerate
empty indirect name is *unset* for the colon family (bash `${!:-z}` → `z` rc
0) while the pattern family keeps master's rc-1 bail — the
`target_name.is_empty()` guard is colon-local, because a new bail must not
steal an accepted literal divergence. Task #256 measured the pattern side
(bash 5.3.20, 2026-12-11) and **kept** it; task #260 (bash 5.3.20,
2026-12-11) moved the **scan**, which is what made the `##` rows reachable: a
`#`, `%` or `?` at index 1 behind a leading `!` is the indirect name's own byte,
not an operator, so `${!%a}`/`${!%%a}`/`${!#a}` reach the `!` dispatch and bail
rc 1 naming the swallowed body (`%a: …`, `%: …`, `#a: …`), `set -u` or not,
while `${!##a}` is `${!#}` plus the **short** `#` arm and answers at bash parity
(`set -- p q` → `[q]`, `set -- ax ay` → `[y]`, no positional → `$0`). The
asymmetry between `%` and `##` is the scan rule's, and task #173 owns
`${#!v}`; pins
`tests/unset_expand.rs::empty_indirect_name_with_a_pattern_operator_rows`.
The exemption follows from the arm **carrying a word**, not from the spelling:
the bare family is exempt exactly like the colon family (`set -u; ${undef-x}`
prints `x`, `${undef+x}` prints nothing, `${undef=q}` assigns — all at rc 0),
and its `?` arm bails only on an unset name, with bash's `parameter not set`
as its default message where the colon arm says `parameter null or not set`.
Verify every one of these against bash before pinning it; the rows live in
`safe/fdshell/tests/colon.rs`.
The rule is per **arm**, so a target value that is not a valid name is a
divergence of every arm that resolves it, and each face needs its own pin and
its own README bullet (task #258, measured bash 5.3.20, 2026-12-11):
`indirect_target` (`safe/fdshell/src/substitute/resolve/param_value/lookup.rs`)
bailed only on an unbound or an empty target, so `p="a b"` made the read face
take the family's word (`${!p:-z}` → `[z]` rc 0) while the write face of
`param_op/colon.rs::assign` created a variable literally named `a b` —
`r=${!p:=q}` and the bare `r=${!p=q}` both printed `[q]` at rc 0 — where bash
reported `a b: invalid variable name` at rc 1 on both faces. Recording a
divergence on one face only leaves the other face undocumented and unpinned.
Task #260 **closed** that divergence by validating the target itself: it must be
claimed by the parameter gate or be a valid variable name, and the read, colon
and write faces all bail `ResolveError::InvalidVariableName` (`{target}: invalid
variable name`) at rc 1 — one rule, three faces, one pin each.

## The pattern's quote mask is the word's mask slice
The tokenizer strips `"` bytes from the word text, so a pattern byte is a
*masked* byte, never a `"` byte, and the mask index is
`content_start + name.len() + op.word_offset()` (`word_offset` is 1 for
`#`/`%`, 2 for `##`/`%%`). Two consequences to pin: a fully quoted word makes
every pattern byte literal (`"${v#a*c}"` does not strip), and — since task
#217 — the assignment path expands a value with the value word's **own** mask,
so a quoted pattern byte stored in a variable stays literal there (`x="a[b"`
with `${x#"["a]}` strips nothing, pinned in
`tests/pattern.rs::quoted_pattern_byte_in_an_assignment_value_stays_literal`;
the empty mask that used to make the quoted `[` strip was the bug of
"A value substituted with an empty mask folds quoted escape pairs as
unquoted"). A mask-alignment test must bind the variable it probes — an
expansion of an unset name prints empty and asserts nothing (existing rule).
Since task #174 the slice is what the matcher reads only on the no-trigger
identity path — a word that **carries** a trigger byte runs the pipeline and
the matcher gets the pipeline's **output** mask, whose expansion bytes come
back unquoted: an expansion's `*` stays a metacharacter while a quoted
reference's result stays literal (the pinned pair in
`tests/pattern.rs::the_matcher_sees_the_output_mask`; the pattern surface's
policy — escape pairs kept, tilde and `%fd` off — is the module doc of
`substitute/param_op/pattern.rs`).

## `printf` emits no trailing newline and `echo` drops empty unquoted words
Pinning an expansion that can be empty needs the assignment form:
`r0=${v##a*}; printf "[%s]" "$r0"` keeps the empty result visible as `[]`,
while `echo ${v##a*}` drops the word and `printf "[%s]" ${v##a*}` collapses
the fields. Write pattern/expansion tests as
`defs; rN=<expr>; printf "[%s]" "$rN" ...` and expect no trailing newline.

## A side table that must stay sorted by key and stable within a key needs `partition_point`, not `binary_search_by_key`
When a keyed side table must land an entry **after the last equal key**, the
insertion point is `partition_point(|x| key(x) <= k)` — total (no indexing,
§4.11), stable within the key. `binary_search_by_key` returns an arbitrary
index inside the equal-key block, so it cannot express
"insert after the last equal key", and its `Ok(_)` invites reading a duplicate
key as an error. Rule: when the semantics is "the last entry for a key wins",
the list is a *stable* ordered table; a `HashMap<key, T>` is not equivalent,
because a consumer that zips the table with a parallel vector **by position**
mis-assigns entries the moment two keys collapse. Live user of the rule:
`substitute/origin.rs` takes both bounds of a region with `partition_point`
over `(index, _)` pairs. Predicate mutants of such a predicate: `<=`→`>`
(cargo-mutants generates it) and `<=`→`<` (cargo-mutants does **not** generate
it — it reverses the order among equal keys, so verify it by hand).
**Retired example (task #337):** `parse/bg_redirect.rs::insert_redirect` kept
a command's redirect list sorted by target fd with exactly this insertion, and
the sort was wrong — POSIX #2.5 applies every redirection
*in the order written*, and that order is observable wherever two redirections
touch one fd, so the list is a plain append now. See the entry below for the
rule and its pins.

## POSIX redirect order is observable at the filesystem: pin the created-empty-file fact
`echo hi >a >b` does not merely write `hi` to `b`; the first redirect
**opens and truncates `a`**, so `a` exists and is empty. bash 5.3.9 measures
exactly that, and so does fdshell once every entry is kept. A last-wins design
that deletes the earlier entry at parse time passes the "b contains hi" test
and fails `a`-exists, `cat <missing <f2` (rc 1 — the earlier open aborts the
command), `set -o noclobber; echo hi >x >y` (rc 1, `y` absent, because the
first target blocks) and `set -o noclobber; echo hi >y >x` (rc 1, `y` created
empty). Rule: when a spec says "all of them take effect", test the
*side effects of the losers*, not only the winner's output — integration tests
must read the files the earlier redirects created
(`tests/redirect.rs::duplicate_write_redirect_last_wins_and_first_is_created`,
`noclobber_duplicate_write_first_target_blocks`).

The rule extends across fds, and it is why the def list is a plain append and
never an fd-sorted table (task #337): POSIX #2.5 applies a command's
redirections **one by one in the order written**, so the opens of *different*
fds also run in that order and stop at the first failure —
`echo x 2>missing/dir/e >f` creates **no** `f`, while
`echo x >f 2>missing/dir/e` creates the empty `f`. A fd-sorted list opens fd
1's target first and leaves the `f` of a redirection the command never
applied. Pins:
`redirect/open/tests.rs::opens_run_in_source_order_and_stop_at_the_first_failure`,
`tests/redirect.rs::an_earlier_failed_open_creates_no_later_target` and the
written-order rows of
`a_redirect_only_statement_with_an_unopenable_target_fails`; the append itself
is pinned by the parse shape rows `test_targets_stay_in_written_order` and
`test_stderr_dup_and_write_redirect_keep_written_order`. The same order is
observable in the **fd state** a later source resolves against
(`cmd > f 2>&1`), and that half of the rule has its own entry below.

The rule holds **within** each pass of the pipeline, not across their boundary
(task #482): a `/dev/fd/N` def's own `open()` runs in the resolver pass — the
pre-open pass flags the magic word and opens nothing on the plain arm — so a
**failing** magic def no longer stops the pass from opening the defs **after**
it: `echo e > z 2> /dev/fd/3 > w` (fd 3 closed) creates only the empty `z` in
bash but `z` **and** `w` empty in fdshell, and `echo e 1>&- 2> /dev/fd/1 > w`
creates nothing in bash and the empty `w` in fdshell. The killers of that
exception are its pins:
`tests/redirect.rs::a_failing_magic_open_no_longer_stops_a_later_target`
(bash's columns in the doc comment, fdshell's side pinned);
`POSIX_COMPATIBILITY.md` keeps the rows.

## A redirect source resolves against the fd state the earlier redirections left
POSIX #2.5's "one by one, in the order written" gives a `Dup` source (`2>&1`)
and a `/dev/fd/N` target the descriptors the command's **earlier**
redirections leave, which a resolve-then-export pipeline does not have for
free: `redirect/resolve.rs` resolves every def before any consumer exports
one, so a `Dup(from)` that dups the *process* fd snapshots the pre-command
descriptor and `cmd > f 2>&1` sends fd 2 to the terminal, where bash sends it
into `f`. The resolver keeps its shape (five consumers, none of which touches
the shell's fds) and carries an **fd-state table** of the entries it has
already built, plus a `seed` — `redirect/resolve/table.rs`. Three arms, one
per bash mechanism: an entry for `from` → `try_clone_above(min_fd)` of *its*
descriptor, so `F_DUPFD_CLOEXEC` shares the open file description
**and its offset** and exporting the clone is bash's `dup2` of the
post-redirect fd; a `Close` entry → `FdNotOpen` (`echo x 1>&- 2>&1` fails rc
1, bash's `1: Bad file descriptor`), the same variant the `>&N` arm already
produces, with no syscall attempted; no entry → the inherited process fd, as
bash's plain `dup` of an untouched fd.

The `seed` is the pipeline child's pipe ends: bash applies a stage's
redirections on top of them, so `cat missing 2>&1 | cat > g` puts the message
in the **pipe** (`pipeline/child.rs` passes them; every other caller passes
`&[]`). The seed is older than every def, so a stage's own `> f` wins fd 1 and
its `2>&1` lands on `f`. Two rules this design must not lose: the walk is
**reverse** (`latest`), because the last entry to a fd is its winner — and
that half is reachable only through
**two defs on one fd followed by a source from that fd** (`cmd > a > b 2>&1`),
so the shape needs its own pin, or a forward walk passes the whole suite; and
the clone takes `min_fd`, because a source landing on a target makes the
`dup2` a no-op whose `Drop` closes the target. `Scope`'s per-entry save stays
sound: the first *save* of a fd precedes its first *export*, so the shell's
original value is the earliest copy and the reverse restore replays it last.

The same table answers the **magic path**: `/dev/fd/<n>` and
`/proc/self/fd/<n>` are ordinary `Path` defs whose `open()` the resolver runs
at resolve time, through the number the table gives for `n`
(`redirect/resolve/fd_path.rs`; the parse layer used to turn the word into a
`RedirectDef::dup`, and that shortcut is gone). bash's open follows the
kernel's symlink to the file the fd points at *then*, so the def gets a
**fresh** description: `f > z 2> /dev/fd/1` leaves `z` = `e\n\n` (two
descriptions racing at 0, `>` truncating), `cat < /dev/fd/0` after a partial
read starts at byte 0, and a seed entry behaves like a def. A `dup` is **not**
that effect on Linux: it shares the description, so the offset is shared and
nothing truncates. The reading is on the **final expanded name** the open pass
resolves (`redirect/open/target/fd_path.rs`), in canonical decimal only — so a
target that only *expands* to the magic form is opened at resolve time too
(task #479) — and the kernel's entry for fd 1 is named `1`, so `/dev/fd/01`,
`/dev/fd/1x` and `/dev/fd/-1` are plain paths whose open fails (bash rc 1),
and a `Close` entry fails it too. Say that **"then"** all the way (task #482
closed the boundary): the table now answers the magic open's **success** too —
the pre-open pass runs the expansion pipeline, keeps the noclobber gate on the
expanded word (its refusal and its exclusive create stay the pass's, their
errno *is* the decision), and opens nothing for a flagged magic word, so the
def's `open()` runs at the resolver's point in the walk and a target naming an
fd that an **earlier def of the same command** opens succeeds there, as bash's
per-def application does (`echo e 3> z 2> /dev/fd/3`: both shells rc 0, `z`
empty, fd 2 = `z`; `POSIX_COMPATIBILITY.md` the rows). What the two-pass shape
can no longer do is order **across** the boundary, recorded in the entry above
with its killers.

Pins:
`tests/redirect.rs::stderr_dup_after_a_write_redirect_lands_on_the_file`,
`stderr_dup_before_a_write_redirect_keeps_the_shell_fd` (the fd-major trap a
sorted table cannot answer),
`stderr_dup_after_duplicate_write_redirects_lands_on_the_last_file` (the
reverse walk's killer), `dup_from_a_fd_the_command_closed_fails`,
`stderr_dup_after_a_write_redirect_in_a_pipeline_stage` (the seed, both
precedences), `exec_and_group_scopes_apply_in_written_order`,
`dev_fd_target_is_a_fresh_open_of_the_file_that_fd_points_at`,
`dev_fd_read_target_starts_at_byte_zero`,
`dev_fd_target_is_canonical_digits_only`,
`dev_fd_target_in_a_pipeline_stage_lands_on_the_pipe`,
`dev_fd_target_expands_to_the_magic_form`,
`dev_fd_target_names_an_fd_an_earlier_def_opens`,
`dev_fd_target_names_an_fd_a_here_string_def_opened` (the success half, task
#482), `set_c_on_an_expanded_magic_target_loses_the_refusal_to_the_pipe`
(flipped to fdshell's side of the boundary by task #480, its bash column in
the doc comment); unit:
`redirect/resolve/tests.rs::dup_after_a_path_def_shares_the_preceding_def_s_description`,
`dup_shares_the_last_def_s_description_when_two_defs_target_one_fd` (the same
killer at the resolver), `dup_after_a_close_def_reports_the_fd_as_not_open`,
`dup_clone_of_a_process_fd_sits_above_every_target`,
`dup_from_a_seed_entry_shares_the_seed_s_description`,
`seed_entries_are_older_than_every_def`,
`dev_fd_target_is_a_fresh_open_of_the_named_fd_s_file`,
`a_magic_def_opens_through_the_fd_an_earlier_def_left` and
`dev_fd_target_after_a_close_def_fails_the_open` (the pass→resolver contract:
flag, no fd),
`redirect/open/target/tests.rs::dev_fd_word_is_recognized_only_in_the_exact_form`,
`redirect/open/tests.rs::an_expanded_magic_word_flags_the_entry_and_opens_nothing`
(the pass's side of the hand-off),
`redirect/scope/tests.rs::interleaved_scope_restores_both_fds_after_a_dup`,
and task #183's pins of the same rule, measured against bash 5.3.20:
`tests/redirect.rs::forked_command_writes_its_error_into_the_file_of_a_write_redirect`,
`tests/redirect_scope.rs::function_write_and_dup_redirect_lands_on_the_file`,
`cd_write_and_dup_redirect_lands_and_the_cd_persists` and
`the_scope_restores_both_fds_after_a_write_and_dup`. Closing the gap retired
the sibling-dup divergences of tasks #178/#183/#363 (`cat 3<<<str <&3`,
`cat 3<<T 1>&3`, `cat 3<<'a <<b' <&3` now match bash):
`herestring::prefixed_here_string_sibling_dup_sees_the_descriptor` and the
`*_known_divergences` rows of `tests/heredoc.rs`.

## The redirect scope restores in reverse apply order, on every exit path
The last redirection to a fd is its winner, so restoring forward leaves the
loser in charge. `Scope::restore` iterates `saved.iter().rev()`, exports the
copy (`Drop` closes it) and closes a `None` target. Like `run_env::restore`,
the restore runs on the success path with `?` and on the handler's error path
as `let _ =` (the handler's report is the actionable error). Pins, all through
`Scope::restore()` and never through a copy of it:
`last_wins_within_one_scope` (fd 1 comes back past the loser),
`reverse_restore_leaves_the_shell_fd_on_its_original_target` and
`post_restore_write_lands_on_the_restored_target` (a write after the restore
must land on the restored target, so a forward restore leaves the loser's file
holding that write).

**The apply arm and the restore arm agree: a close of a fd the process does not own is not an error.**
`close(2)` answers `EBADF` for such a fd, the requested end state already
holds, so there is nothing for the user to fix (§4.12) — bash calls
`close(2)`, ignores that errno and continues, and `Redirect::export()`'s
`Close` arm maps `EBADF` to success for the same reason. The other errnos keep
the `CloseFd` chain: only a fd that *is* open answers `EIO`/`ENOSPC`/`EINTR`,
and its close really lands, so what gets reported is the consequence (a failed
read from the fd, a lost saved copy). Silence is the whole shape —
`exec 4>&-`, `4<&-`, a double close, `set -e`, a special builtin — rc 0, no
message, the run continues, because POSIX's special-builtin abort needs an
error and there is none. Pins:
`redirect/tests.rs::close_of_a_never_opened_fd_is_silent` and
`close_of_an_open_fd_actually_closes_it` (the two unit arms),
`tests/redirect_scope.rs::closing_a_never_opened_fd_is_silent` (every shape,
its fds closed in the child's start state),
`tests/redirect_scope.rs::a_body_that_closes_a_never_opened_fd_is_silent`,
`tests/block_redirect.rs::a_body_that_closes_a_never_opened_fd_is_silent` and
its `a_tail_that_closes_a_never_opened_fd_is_silent` (the call, block and
group scopes), and the live-fd controls
`tests/redirect_scope.rs::a_close_of_an_opened_fd_lands_and_the_next_command_reports`
and `tests/fddup.rs::close_redirect_closes_fd_in_shell` (asserts the
`fd 3 is not open` report: it must stay unsilenced).

**The saved copy sits above the range a script can name (fd >= 10, as bash's save does), so the parent-level restore failure needs a fd at or above the floor.**
Task **#184** floored every fd the shell allocates for itself — the saved
copies, the re-homed opens and the source clones — at 10. A body that closes
one of them: the close succeeds, the restore's `dup2` has lost its source, and
the report is the two-context `redirection failed` + `Bad file descriptor`
with **no** `failed to close redirection target fd N` middle frame, at rc 1.
Pins: `run/parent/tests.rs::body_that_closes_the_saved_copy_fails_the_command`
(the copy fd measured by opening the same scope once, so it is the proof of
the mechanism, not of a number),
`redirect/scope/tests.rs::restore_of_a_lost_saved_copy_is_a_redirect_error`
(the deterministic unit version) and
`tests/redirect_scope.rs::body_that_closes_the_saved_copy_above_the_floor_fails_the_restore`
(with fds 3-9 closed in the child the open pass takes fd 10, the source clone
11 and the saved copy 12, so `exec 12>&-` closes the copy and the restore
fails). A fd sweep used to see rc 1 from `exec 4>&-`, `5>&-` and `7..11>&-`;
those are silence now, so rc 1 names only this arm or a close of a live fd
(the middle frame present). The shell's `-c` fd table is `0,1,2,3` plus
whatever the harness left above it (the original strace saw `8,9`), not
"0-2 plus its own CLOEXEC fds" — which is why a low fd was once nameable, and
why the floor is 10.

## A test that hand-copies the implementation pins the copy, not the code
Four `redirect/scope/tests.rs` pins copied `Scope::restore`'s loop by hand
(`saved.iter().rev()` in the test body) and asserted through that copy, so
they never called `Scope::restore()`. Deleting `.rev()` from the
implementation — the exact regression the reverse-order rule exists to prevent
— left **all 3760 tests green**, and `cargo mutants` cannot catch it (it
generates no `rev` mutator). Fix: assert through the real entry point, and
make the assertion observable at the fd level (a `/proc/self/fd/N` readlink
plus a post-restore write into a file), not through the data structure the
code walks. Prove an ordering pin by mutating the order and watching the suite
fail; a green suite means the pin is tautological. The same session committed
30 `dbg` `eprintln!` lines: `cargo clippy -- -D warnings` does not see them,
`cargo nextest run <filter> --no-capture` does — debug scaffolding never goes
into a commit.

## `exec`/`become` must opt out of the redirect scope restore
They replace the process image, so `exec >file` stays permanent.
`run/parent.rs` gates on `is_in_process` (the intercepted set minus the
process-replacing family), so the in-process set and the dispatch table must
stay in sync: `is_intercepted` includes the `quit`/`.` aliases that
`INTERCEPTED_COMMANDS` (`help`) does not list; a dispatch-table word missing
from the set is silently sent to the forked launch path. Pinned by
`intercept/tests.rs::intercepted_commands_are_in_process_except_the_replacers`.

## Closing fd 2 in a test silences the harness
A test that closes fd 2 (e.g. to leave a low fd hole for a scope test) loses
its panic messages: libtest reports FAILED with an empty failure block, and
later `eprintln!`/`println!` diagnostics vanish. Reopen fd 2 (`/dev/null`)
before the remaining assertions.

## A `|` preceded by `>` is the `>|` operator byte, and the byte-level and token-level rules must call ONE predicate

POSIX #2.2 `>|` (clobber: a write that bypasses `noclobber`) makes the
tokenizer's `|` rule load-bearing: a `|` absorbed into a `>`-terminated word
is an operator byte, not a pipeline pipe, and the byte-level heredoc scan must
see the same byte the same way, or the two `<<` counts drift silently.
`cat >| <<EOF` counts 1 token-level and 0 byte-level (the scan hits the
absorbed `|`), `echo a>|<<EOF` 1 byte-level vs 0 token-level, and a real
script breaks observably: `cat "a>"| <<EOF` then the body then `EOF` reports
`missing terminating delimiter` on the divergent tree, where master and bash
read the body (rc 1 / rc 0). Task **#364** retired the error half of that
counterfactual: the parse layer now accepts the end-of-file shape and warns,
so a byte/token count drift of this kind would show as a warning, not a
failure.

ONE predicate decides both layers: `parse/redirect/clobber.rs::clobber_word`,
over the word's RAW bytes + quote mask — the word's last byte is `>`, unquoted
and not the second byte of an escape pair, and no unquoted `>`/`<` byte comes
before it; a `%`-leading word (the capture operator) keeps its own absorption,
where earlier operator bytes do not disqualify it. The tokenizer passes its
word text and mask (`parse/token_pipe.rs`); the byte scan rebuilds the word
from the line with the mask scanned from the line start (`scan/heredoc/ops.rs`
→ `clobber_pipe` + `quote_mask`), so a word that begins with a closing `"`
gets the quote state it really has. Reading the *unquoted* word text, or the
byte right before the `|`, is NOT the same rule: `echo "a>"|b` absorbs the
pipe (one word, rc 0) where master and bash give a pipeline (rc 1, 127);
`cat "a>"| <<EOF` measures byte=0 token=1; `cat x\>a>| <<EOF` measures byte=1
token=0 under the word-text rule — the same trap as
"a token-text predicate that decides raw-byte structure".

Corollaries: a `|` separated by whitespace from a bare `>` stays a pipeline
pipe (`> | f`); `>>`, `>&`, `<>` and `a>b` never absorb (an unquoted operator
byte precedes the last byte); a quoted `>` never terminates a word, and `x\>`
never does.

Pins: `parse/token/tests.rs::clobber_pipe_absorbed_into_operator`,
`quoted_word_is_not_terminated_by_the_operator_byte` and
`prefix_word_absorbs_pipe_is_one_word` (`echo x\>a>|b` is one word — the
word-break deviation from bash, recorded in README), the byte/token count
agreement list in
`parse/heredoc/tests.rs::operator_count_clobber_forms_agree_at_both_levels`
with
`scan/heredoc/ops/tests.rs::clobber_pipe_is_an_operator_byte_not_a_pipeline`,
and the real-script pair
`tests/redirect.rs::quoted_operator_word_keeps_the_pipe_and_consumes_the_body`
(renamed by task #345, which made the pipe-position `<<` a stage's own
redirection, so the body is consumed) /
`quoted_operator_word_does_not_shift_the_next_heredoc_body`. The *run-start*
half of the `cat >| <<EOF` / `>| <<EOF` divergence (the byte scan required a
preceding command word, so a `>|`-leading run counted 0 against the token
layer's 1) was closed by task #185 and pinned by
`parse/heredoc/tests.rs::operator_count_leading_operator_forms_agree` and
`scan/heredoc/ops/tests.rs::redirect_operator_leading_run_counts_the_operator`
— see the entry
"The byte scan's 'preceding token' test must mirror the token layer's `i != 0 && prev != |`".

## Model a redirect bypass as a `RedirectDirection` variant, not a flag on the def
`>|` clobber is the direction `Clobber`: `redirect/open.rs` gates the
noclobber check on `matches!(r.direction, RedirectDirection::Write)`, so a
direction that is not `Write` *structurally* cannot be gated, and the bypass
needs no change in `open.rs`. A `clobber: bool` field on `RedirectDef` would
have touched the def struct, `insert_redirect`, the `Scope`, and every
`RedirectDef` constructor (`var`/`dup`/`heredoc`/…), and clearing the
`NOCLOBBER` bit during the redirect would mutate shell state (the `set -o` /
`shopt -q` contract, pinned by `tests/shopt.rs`, and reentrancy). The
mutation-cost record this design carried is retired (task #693): neither
`bare::direction` nor `redirect_op` generates a `Write`→`Clobber` mutant any
more, and the noclobber pin that made the shared arm observable,
`shopt.rs::clobber_bypasses_noclobber_on_an_existing_file`, keeps both answers
green.

## Recognize the `{ …; }` group at the byte level, and skip a nested group whole
`segment/group/word.rs` holds one boundary rule (`is_opener_boundary`) used by
the word predicate `opens(word, line, word_end)` (the `keyword_delta` `+1`)
and by the byte predicate `opens_at(line, i)` (the scanner, `cond/boundary`).
A word predicate alone is not enough for the scanner: the first version passed
a hard-coded `b"{"` word to `opens`, so the byte at `i` was never checked and
`local v=1; g` started a "group" at `g`
(`function_call::tests::nested_calls_restore_the_inner_frame` failed with a
parse error). `opens_at` checks the byte; `ScanState::at_word_start()` is the
shared four-guard
(`!in_quote && !in_backtick && paren_depth == 0 && !word_active`) the scanner,
`statement_end`, and `cond/boundary` all need.

The group's span is the **statement** it opens (`group_block` →
`statement_end`), so `} > out`, `} && echo b`, `} | cat` stay inside the group
and the parse layer decides the trailing operators. `statement_end` must treat
a **second group in the same statement as opaque** (`skip_group` jumps past
its closing brace): with the plain `;`-based scan,
`{ echo a; } && { echo b; }` spanned only up to the first `;` after the
closing brace, cutting the second group, and the cond split reported
`group is missing a closing brace` for `{ echo b`. The `cond/boundary`
group-depth counter (`&&`/`||` only split at `group_depth == 0`) relies on
every group in the statement being a whole span — and the `group_at_run` +
`skip_group` design **enforces** that span: a cond-part group is skipped whole
inside the run, so its inner `;` is never a top-level separator and the
counter sees balanced open/close pairs.

A group is the current shell, not a subshell, so `exec >file` inside the body
is **permanent** (bash agrees): `Scope::restore` undoes the group's own
trailing redirections at the group end, and must not be "fixed" to undo
`exec`. Pinned by `tests/group.rs::exec_in_a_group_is_persistent` (stdout
empty, the file holds `after`). The same fact makes the group's assignment
persist (`group_body_runs_in_the_current_shell`), which is the fork-free
proof.

A statement **prefix** written in the run before the brace is transparent to
these run tests: a `time [-p]` prefix, and since task #394 an arithmetic-`for`
head (`for ((…))`) — neither is a word of its own, so the brace behind it is
the same group and `span_start` pulls the prefix into the span for the parser
that owns it; behind a `&&` / `||` each is the cond part's group
(`trails_cond_op`, `trails_cond_head`). The group's rules then own the body
whole — its terminator, its emptiness rule, its trailing redirections — and
the positions these rules never claimed (a here-doc, a trailing `&`) stay the
pinned divergences they are, which is exactly what an arithmetic-`for` brace
body reports in those shapes. The two pipeline positions closed with task #186
*for the group itself*: the parse layer asks the closer-tail walk before the
group builder, so a pipe behind `}` splits a stage and a brace behind the
tokenizer's pipe is an opener. The arithmetic-`for` body keeps its divergence
there, because its own builder parses the group and the group tail's refusal
of a pipe answers on its behalf (bash runs those lines, rc 0).

The two predicates do **not** share the end-of-input boundary (task #402): the
byte form counts it — a lone `{`, an `x && {` and the arithmetic-`for`'s
`)) {` written last are openers in bash, and the definer family already rows
this on its side — while the word form does not, because it is reached in
argument position too, where bash keeps the brace a word (`echo {` prints
`{`). The asymmetry therefore lives on the predicate, and every byte-form
caller brings the `group_at_run` command-position rule: the segment scanner
and the cond boundary already AND it in, and `statement_end`'s tail arm must
state it explicitly, or an **argument** brace at the end of input takes the
arm and buffers where bash answers at once (`{ echo a; } && echo {`). Pins:
`segment/group/word/tests.rs`, `segment/group/tests.rs`, `cond/tests.rs`,
`keywords/kind/arith_for/tests.rs`, `repl/complete/tests.rs`,
`tests/repl.rs::a_brace_at_the_end_of_input_buffers_in_command_position`,
`tests/group.rs::a_brace_at_the_end_of_input_reports_its_missing_closer`.

## Gate the brace word by the clause rule; a definition's body brace is the carve-out

A `{`/`}` is a keyword like every other, so
`keywords/position/score.rs::scores` gates it by **place** and no longer
short-circuits on `opens || closes` (task #189, POSIX #1.2): an opener scores
in command position, a closer in command position or at a `case` pattern list.
A literal brace written as an argument inside a block body is therefore word
data — `if true; then echo { x; fi` prints `{ x` and
`if true; then echo }; fi` prints `}`, both at rc 0 as bash does — while a
command-position brace still opens, so `if { true; }; then echo yes; fi` and
`f() { { echo nested; }; }; f` close at their own keyword.

The one carve-out is a **definition's body brace**. `function f { … }` writes
the `{` at `Place::Data` (`function` is an ordinary word to the place
machine), so the opener gate would refuse it; `definer_body_brace` claims it
by asking `segment::group::definer_at_run` — the one implementation of
"this text is a definer head" — about the brace's run read as its **tail**.
Reading the tail is load-bearing for a nested definition: the inner head is
`function g`, and a whole-run read only ever sees the outer head, whose `{` is
no definer filler. The POSIX `f() { … }` form needs no carve-out — its `()`
already ends the word in command position. Pins:
`keywords/position/tests.rs::brace_words_follow_the_clause_rule` and
`tests/group.rs::literal_brace_argument_in_a_block_body`.

The byte-level brace counter reaches the same rule (task #193). Both counters
counted every bare `{`/`}` byte with no place knowledge:
`brace/block.rs::scan_brace_block` and the cond-list walk (`cond/boundary.rs`,
`cond/boundary/gate.rs`), so `{ { echo a; } && { echo b; }; }` was a parse
error where bash prints `a b` and `f() { echo {; }; f` stayed rc 1. Both now
read **one** predicate — `segment/group/depth.rs` — built from the run rules
(`segment/group/prefix.rs`'s `group_at_run` and `definer_at_run`) and the
recognition table (`keywords/position/clause.rs`, `keywords/kind.rs`), so a
rule fixed at one granularity cannot diverge at the other. Two constraints the
gate had to keep:

* **A counted opener restarts the run.** A nested group written at the group or
  definer body start otherwise sees the enclosing `{` inside its own run, so the
  run rule answers "not a clause" and the opener never counts — the depth reaches
  0 at the inner `}` and the `&&` behind it splits the line. Restarting the run
  makes the nested group a run start, and it is also what keeps the
  closer-after-a-closer case (`{ { echo a; } }`) closing.
* **The clause row reads the whole run tail, not its last word.** `while :; do
  { …; }` counts because the walk restarts the run at every `;`, so the tail
  *is* the keyword; `echo then {` does not count, because its tail is `echo then`
  and bash rejects that line at rc 2. A last-word reading would count the
  keyword-shaped argument and lose the rejection.

A `}` adds one row the opener does not carry: a **compound command's closer**
(`fi`/`done`/`esac`/`}`/`)`, the set `parse/semi/preceded.rs` reads at the
token layer, because bash makes the separator before a closer optional. Pins:
`tests/group.rs::nested_group_at_the_body_start_keeps_the_depth`,
`tests/group.rs::literal_brace_argument_in_a_block_body` and
`tests/block_bodies.rs::the_def_site_needs_a_terminator_before_its_closing_brace`.

## A comment swallows the newline that ends its line: emit the separator it earned

`skip_comment` consumes the comment **and** the `\n` that ends it, so the word
behind a comment-terminated line never sees the separator its line earned.
Once the brace gate became clause-aware that swallow was observable: the `}`
of `{ echo a # c` + `}` landed in argument position and the group went
unclosed (task #189). The tokenizer's comment arm now emits `;` when the byte
behind the comment is a `\n`, guarded on `!self.tokens.is_empty()`: the
segment layer splits a cond continuation before the tokenizer runs, so
`echo a && #c` + `echo b` hands the comment arm an **empty** token list, and
an unguarded separator there is a leading `;` the cond layer rejects with
`expected command`. Measured, not guessed: emitting unconditionally fixed the
five comment-body rows and broke seven cond/heredoc/tokenizer rows (21
failures against 19). The keyword-block rows keep their old answers —
`if true; then # c` + `fi` still reports at rc 1 where bash stops at rc 2 — so
the guard is what keeps the predecessor set of `parse/semi/preceded.rs`
unchanged. Pins: `parse/tests.rs::tokenize_comment_shifts_positions`,
`parse/tests.rs::tokenize_comment_with_trailing_token_position`,
`parse/semi/gap/tests.rs`,
`tests/group.rs::a_comment_line_inside_the_body_terminates_the_group`.

## A group after `&&` is a cond part: skip its span, never flush the run before it
Flushing the text before a mid-run group opener as a statement and pushing the
group as its own `Segment::Block` were both wrong. `false && { echo g; }` ran
the group (bash skips it, rc 1): the group left the cond list, so the
short-circuit could not skip it. And the flushed run's offset was the *raw*
run start, not the trimmed part's first byte, so a leading space shifted the
statement slice and cut its tail: inside `$( echo inner && { echo g; } )` the
substitution body starts with a space, the statement became `echo inner &`,
and the parse reported `unexpected character`. The fix: `group_at_run`
classifies the brace (empty run → block; run ends with `&&`/`||` → cond part;
else word data), and a cond part's group is **skipped whole inside the run**
(the same `skip_group` `statement_end` uses), so the body's `;` is never a
top-level separator, the run keeps the group's text, `cond` splits the
operator into one part per group, and `&&`/`||` short-circuit apply to the
group. Pinned by `tests/group.rs::group_part_respects_the_cond_short_circuit`
and `substitution_group_after_operator_keeps_the_run_before_it` (both fail on
the flushing version), and by
`segment/group/tests.rs::group_after_and_stays_a_cond_part_not_a_block`.

## A `max(0)` clamp on the closer does NOT make `+=`→`-=` on the opener equivalent
`cond/boundary` counts group depth: the opener is `group_depth += 1`
(**unclamped**), the closer is
`group_depth = group_depth.saturating_sub(1).max(0)` (clamp on the
**closer only**). The `+=`→`-=` mutant drives the depth negative; the next
closer clamps `max(0, -n)` back to `0`, so a negative depth is
indistinguishable from `0` **at that closer** — the true and mutated counters
agree on every *single-open* statement. They diverge only on the
**counted-open, counted-open, closer, then operator** sequence: true depth is
`+1` at the operator (no split) while mutated depth is `0` (split), so the
mutant splits inside the body and reports `group is missing a closing brace`
rc 1. Kill it with
`tests/group.rs::nested_group_at_a_cond_part_start_keeps_the_body_depth`
(`{ echo a && { echo b; } && echo c; } && echo d` → bash `a b c d`, plus the
`||` variant). The rule: a per-closer clamp keeps the depth's
**sign observable through the clamp**, so the test must cover the nested-open
sequence — not just the `== 0` predicate. Do not assume an unclamped counter
is sign-blind.

## A guard duplicated inside the callee is an equivalent mutant
`cond/boundary` skipped a heredoc body with
`if b == b'\n' && let Some(resume) = heredoc::skip(line, run_start, i)`.
`skip_region` already returns `None` unless `line[run_end]` is `'\n'` (or the
line end), so the `b == b'\n'` test adds no behavior: the `==`→`!=` mutant is
unkillable. It is **pre-existing on `master`** (`cond/boundary.rs:19:18`), not
task #97 work — the same mutant is missed in the `master` mutation run. Task
#477 **resolved** the site by following the rule: the conjunct is deleted (the
gate arm in `cond/boundary/gate.rs` now folds onto the callee's own answer),
the hand-applied `==`→`!=` mutant was re-measured green on the whole
`-p fdshell` suite, and the simplified arm keeps the pins that name the
surviving behaviour — the region rows of
`cond/tests.rs::gate_end_skips_the_gated_and_list_to_its_separator` and
`cond/boundary/body/tests.rs`. Delete the outer test when the callee guards
the same byte (CATCHING_MUTANTS rules 11/15).

## An unclosed brace scan ends at the line length, so the group's span end needs no clamp
`scan_brace_block`'s walk runs to the end of the text when a group never
closes, so in `segment/group/block.rs::group_block` the span end of that arm
**is** `close`: the `min` it used to carry had nothing to clamp and its `+ 1`
was a `+`→`*` identity no test could see (measured green once more) — so the
operand is gone and the family with it (CATCHING_MUTANTS rule 24). The
operators left are pinned in both directions, and they are the reason the
shape is worth keeping: the closed case's `close + 1` feeding `statement_end`
is killed under `+`→`-` by
`segment/group/tests.rs::span_ends_past_the_closing_brace`,
`glued_comment_after_the_closing_brace_ends_the_statement` and
`a_multi_line_group_claims_no_bodies`, and under `+`→`*` by
`glued_comment_after_the_closing_brace_ends_the_statement`; the unclosed arm's
`open_end + 1` resume is killed by
`segment/group/tests.rs::unclosed_group_is_open` (`+`→`*` answers 8 where the
pin asserts 9). All measured on the current tree.

## Byte-level definer words must be the tokenizer's tokens
The `function name { … }` definer rule is one implementation
(`keywords/function.rs`: `name_len` + `function_def_name`) shared by the
byte-level span scanner (`brace::scan_function_block`) and the token-level
parse dispatch (`parse::function_block`), so the segment span and the dispatch
accept exactly the same shapes. The byte word split must equal the tokenizer's
word split, and the tokenizer emits `)` as a separator **token** (`(` is a
word char): a lone `)` is a word of its own, not a terminator to skip.
Skipping it shifts the following words, so `function ) f {` pairs `function`
with `f` at the byte level while the token layer pairs it with `)` and rejects
it — the span would be claimed by text the parser runs as commands. A definer
word `)` is therefore produced by the byte split and rejected by `name_len`
(which rejects `)`, `{`, `}`, whitespace, and any `(` that is not the word's
last byte). The same rule covers a `)` **glued to the preceding word**:
`function)f` splits into `function` + `)`, and the rest returned with a word
must start at the `)` (never past it), so `)` is always the next word, never
consumed — consuming it claimed `function)f g { … }` as a `g`-named block the
token layer rejects and `echo hi` was silently dropped (rc 0, killed by
`keywords/function/tests.rs::glued_close_paren_after_the_keyword_is_its_own_word`).
The same alignment makes `function f ( ) {` work, and keeps `f ( ) {` (POSIX
form, split parens) rejected by both layers.

**A byte-level word rule must be stated over the unit the tokenizer emits, and the tokenizer's unit here is a whole `$( … )` region.**
`parse/token/step.rs` reads `$(` with `read_dollar_paren` and returns the
closed region as **one word token**, so the byte word split must consume a
`$(` region whole (task #277: `keywords/function/walk.rs::word_end` jumps to
the region's end through `paren_scan::scan_at` — the shared entry point
`scan/advance/subst.rs` and `arith/expand.rs` use, one implementation at both
levels, no per-position special case). Ungated, the split stopped at the
whitespace inside the region: `$( echo true )` at a run start became the word
`$(`, `name_len` read it as the definer of `$` (a `(` is legal as a word's
last byte), the scan found no `{`, and the statement died as a bare
`parse error` rc 1 where bash runs `true`; the same walk owns `x=$( echo a )`,
whose head word was `x=$(`. The `$(echo true )` spelling was never broken —
`name_len` already rejected `$(echo` (its `(` is not last), the
space-after-`$(`-only pattern. Consequences, both pinned: an unterminated
region claims the rest of the word (`region_end` answers `None`, the walk
takes the remainder) so the gate can never pair a word behind a region the
tokenizer rejects with a `{`, and the jump stays terminating
(`keywords/function/tests.rs::definer_word_consumes_a_substitution_region`; an
`unwrap_or(0, …)` mutant hangs the scan, so the unterminated rows are the
kill); the byte gate now rejects **every** word that carries a substitution
region, so the definer-position shapes bash rejects at parse time
(`$( echo hi ) { :; }`, `x$( echo hi ) { :; }`, `$() { :; }`) stay simple
commands — their `}` closes no open group, so since task **#467** the
stray-closer rule refuses the whole line (bash rc 2, house rc 1, nothing run —
the family task **#499** had filed), and the name-validity rule (`a$b()`,
`$F()`) belongs to task **#166**, which is why `def(b"$F() {")` is pinned to
`Some(b"$F")` here.

**The production's shape is what makes a word a name slot** (task #368). A
region word that lands in it — the unquoted `{` token behind the `name(` + `)`
pair, or behind `function` behind the name word — is *reported*, rc 1, naming
the word (`parse/function_block/definer_region.rs`); a region word the shape
does not match runs its words. The report rides the parse/dispatch layer and
never `name_len` — that `None` is the scan's own answer and the pins above are
what keep it — and the quote gate stays first, so a quoted word and the
escape-folded `\$(…)` (whose text only *looks* like a region) stay word data.
Pins: `keywords/function/tests.rs`,
`segment/tests.rs::scan_substitution_region_at_a_run_start_is_a_statement`,
`tests/cmd_subst.rs::word0_substitution_body_starting_with_a_space_*`,
`tests/cmd_subst.rs::definer_position_substitution_word_is_not_a_definition`,
`parse/function_block/tests.rs::a_definer_word_carrying_a_region_is_reported`
(asserts the variant) plus
`parse/function_block/tests.rs::only_the_production_shape_reports`,
`keywords/function/tests.rs::carries_region_arms`,
`tests/function_keyword.rs::a_definer_word_carrying_a_region_reports_the_stray_closer`.

**The walk between the definer and its `{` belongs to the parse layer** (task
#433). A **redirection** word written there — the here-doc (`<<E`, `3<<T`),
the path operator (bare and attached), the here-string, the dup, the `&>`
family, in both definer spellings — is bash's
`syntax error near unexpected token` at rc 2 and a report here (rc 1, naming
the word), with no definition made and nothing else in the script run; a
**plain** word there stays the documented leniency (task #247), so the rule is
the redirect vocabulary and nothing wider. The report lives at the
parse/dispatch layer (`parse/function_block/definer_prefix.rs`) while
`keywords/function` keeps its span claim untouched: the claim is what puts the
whole shape in front of the parser, and widening the byte rule instead drops
the claim, moves the statement boundary and leaves the parse layer nothing to
report. The word predicate is the same owners the collection loop uses, in the
loop's own order (the principle `parse/command/redirect_first.rs::leads`
states) — `parse_bg_redirect`, `parse_here_string`, `parse_redirect`, the
here-doc `is_operator` — each carrying its own quote gate, so a quoted `">"`
word stays word data for free and no vocabulary is re-derived. The rows that
keep the rule honest are the ones on which each owner **passes**, one pin per
arm
(`parse/function_block/tests.rs::a_redirection_in_the_definer_prefix_is_reported`),
plus the message-order pair
`parse/function_block/tests.rs::the_prefix_gate_runs_before_the_empty_body_rule`
(the gate runs before the builder, so `f() <<E { }` is the prefix message and
`f() { }` keeps the empty body's) and the non-reporting controls
`parse/function_block/tests.rs::a_prefix_of_plain_or_quoted_words_stays_a_definition`;
the e2e family is
`tests/function_keyword.rs::a_redirection_before_the_opening_brace_is_a_parse_error`.
**The definer's claim extends over the redirect tail behind its closing brace — redirect words only**
(task #180). POSIX #2.4 and bash perform a redirection written **on** a
definition at every call, not at definition time, so `f() { …; } > a` is one
statement: `keywords/function/tail.rs::claimed_tail_len` extends the definer's
span over the redirect words (the byte rule stated over the tokenizer's word
split, as this section's rule demands), and the parse layer collects them at
the closer through the block tail's one owner (`parse/block_tail.rs`, the same
call the `if`/`while`/`for`/ `case`/`wait` arms make), so the definition
stores body + redirects (`state/functions.rs::StoredFunction`) and each call
opens them as a scope **inside** itself (`function_call/def_scope.rs`) —
inside the call's own scope, so the definition wins a composition and restores
first, back to the call-time state, then the caller's scope (the
reverse-apply-order rule). The store keeps the **parsed** list, never a
pre-expanded path, because the target word is expanded at call time (`> "$v"`,
`> "$1"` name what the call supplies); the positional swap therefore precedes
the scope. The claim is redirect-only and that is what keeps the neighbours
intact: the plain-word define-and-call idiom (task #368), the glued-byte
resume pin, and the prefix report (task #433) all stay exactly as pinned — at
the parse layer a plain word behind the `}` is still `BlockTrailingWord`, and
an empty stored list opens no scope at all so the per-command boundary (and
the procsub drain of task #19) does not move. Pins, one row per arm on
**both** sides so the byte rule and the collectors cannot drift:
`keywords/function/tail/tests.rs` (every collected arm; the declines — a
quoted `">"` word, a plain word, the pipeline `|`, the background `&`, a
comment, and the region/escape rows that keep the walk's flags individually
live), `keywords/function/tests.rs`,
`brace/tests.rs::the_span_covers_the_redirect_tail`,
`segment/tests.rs::the_definer_span_claims_its_redirect_tail` beside the
untouched `scan_function_block_trailing_statement_offset` and
`scan_function_block_resume_gap_eats_glued_byte`,
`parse/function_block/tests.rs::every_collected_arm_survives_a_definer_tail`
and
`parse/function_block/tests.rs::a_word_behind_the_brace_that_is_not_a_redirect_is_reported`,
`function_call/tests.rs` (the scope opens and is put back, an empty list opens
nothing, a failed open fails the call with its body unrun and the frame
popped), `state/tests.rs`, and the bash-measured end-to-end table in
`tests/redirect_scope.rs` (per-call application, the definition-only row that
creates no file, a failing target that fails the call not the definition, the
definition winning a composition, append re-applied per call, call-time
expansion, last-wins per fd, the backgrounded and pipeline-stage rows where
bash loses the definition with the fork, and the plain-word control).


## `cargo mutants` dies with a nutmeg "View mutex" panic when the filesystem is full
Symptom: the run aborts in its first two minutes with
`thread '<unnamed>' panicked at .../nutmeg-*/src/lib.rs: View mutex is not poisoned: PoisonError { .. }`,
and `mutants.out/outcomes.json` stops after ~10 outcomes (`success: false`).
The run's `missed.txt` is then empty, so a crashed run *looks* like
"0 missed": the only honest completion signal is the
`N mutants tested in ...m: ... caught, ... unviable` summary line.
cargo-mutants builds every mutant in a fresh copy of the tree under `$TMPDIR`
(default `/tmp`), so a full filesystem makes its child processes fail to
write, one worker thread panics, and the progress view takes the whole run
down (with `-j1` too — parallelism is not the trigger). Rule: `df -h` the
whole filesystem (not just `/tmp`) before a mutant run; if it is at 100%, free
the space the crash itself leaves behind (`/tmp/cargo-mutants-*.tmp` lab dirs,
stale `/tmp/nix-shell.*`, an old `CARGO_TARGET_DIR`) or send the labs to a
roomy filesystem: `TMPDIR=/path/to/space cargo mutants ...`.

## A statement-prefix keyword must be transparent in *every* first-word scorer
`time [-p] <statement>` only stays one statement if each place that scores a
statement's first word sees through the prefix: the segment scanner's
block-keyword test (`keywords::keyword_delta`), the group opener's run test
(`segment::group::group_at_run`), and the group span's start (`prefix_start`).
The token list of a statement stops at the first `;`, so a prefix missed
anywhere in that set splits the block and the parse hook never sees it:
`time while x; do y; done` scanned as `Stmt "time while false"` produced
`expected 'done'`. Rule: when a new prefix form is added, enumerate the
scorers of the statement's first word and make each one strip it, then pin
each with a test.

**Sharing the scorer is not enough — the *strip* must be the same rule.**
`segment::group::prefix.rs` stripped the whole prefix run with
`time_prefix_len` for the statement case and hand-stripped one `-p` plus one
`time` for the cond-part case, so `true && time time -p { sleep 0.2; }` left
`time` at the end of the run: the cond test said "not a cond part", the `{`
became word data, and the group split at `;` ("group is missing a closing
brace"). All three spellings work in bash. Rule: one strip helper used by both
scorers (`strip_prefix` / `strip_trailing_prefix`), pinned per spelling of the
run (`&& time {`, `&& time -p {`, `&& time time -p {`).

The scorer that *consumes* the run is the third one to keep in step, and it
drifts the same way: `parse/time_block.rs` took every `time` token plus a
*single* `-p`, so `time -p time -p :` consumed `time -p time`, left `-p` as
the inner statement, and ran a command named `-p` (exit 1; bash consumes each
`time` with its own flag, exit 0). Rule: the consuming loop must accept `time`
+ its own optional `-p` as a *pair*, repeated, and pin the agreement in bytes
against the measuring helper — `parse_prefix_run_matches_time_prefix_len`
asserts the inner text is exactly the line behind `time_prefix_len(line)`, so
a run of four prefixes with two flags cannot leave a word behind in one scorer
and not the other.

## A verbatim token span cannot reach a block's closing keyword
`parse::semi::verbatim(text, tokens)` spans the first token's start to the
last token's end, which is right for commands and pipelines (and carries their
heredoc bodies). For a block it is wrong: tokenization stops at the first
separator, so `while false` is all the tokens cover and the span ends long
before `done`. A timed block's text must be the *segment* span minus the
prefix (`text.subslice` from the block keyword to the text's end). Rule: use
the token span for statement-level text, the segment span for block-level
text.

## `saturating_sub` hides an inverted time delta as a silent zero
`start.saturating_sub(now)` for an elapsed time compiles, passes every test
that only checks the layout, and prints `real 0.00` for a 3-second sleep. The
delta is `now - start`; with saturating subtraction the inverted order is
invisible. Pin the direction with a lower bound on a sleeping statement
(`time -p sleep 1` → `real >= 1.00`), not with a layout-only assertion.
- **Where the decision takes stamps as data, pin the direction as data too**
(task #654): only a pair with a **moving start** separates the subtraction
from an addition — the zero-start boundary rows cannot — pin
`safe/fdshell/src/cmd_duration/tests.rs::the_span_is_end_minus_start`.

## A CPU-burn timing test measures nothing in a release build
`monotonic_advances_across_a_cpu_burn` (200M-iteration counting loop,
`core::hint::black_box`) passed every local debug run and failed under
`nix flake check`: release LLVM computes the loop's result directly, the burn
costs ~0 ms, and 5 ms was asserted for work that never ran. **Rule:** measure
elapsed time against a blocking syscall (`libc::nanosleep`) — it cannot fold —
bounded on both sides (≥ 10 ms slept, far below the clock reads). The same
fold hits `utime` assertions:
`unsafe/sys/tests/getrusage.rs::self_usage_succeeds` burned
`n = n.wrapping_add(1)` up to 50M with `black_box(n)` *after* the loop, so
release builds reported `CpuTimes { utime: 0, stime: 2888 }` and
`nix flake check --build-all` failed the suite intermittently. A burn must be
un-foldable to be assertable: keep the accumulator inside the loop under
`black_box` (`burn_cpu()` in `unsafe/sys/tests/getrusage.rs`, self and child
burns), and never assert a positive CPU count for folded-away work. The two
signatures, in the sandbox's release profile: an un-folded burn costs ~10–18
ms of real user time (`utime ≈ 18_000 µs`); a folded one costs ~0 ms, leaving
`{ utime: 0, stime: ~3000 }` — ~3 ms of process-startup system time, the
*folded* signature.
- **For a `getrusage`-style assertion the floor is 1 µs of *reported* CPU: the count is bounded below by the release per-iteration cost, above by the debug wall under load**
(µs mirror of the print-floor rule below). The shipped 5M is sized by it: sums
≥ 1.2 ms release / ≥ 5.0 ms debug, worst wall 0.24 s under 8× load, ≥ 40×
under the 10 s kill — no override.
- **How a process's CPU splits between `ru_utime` and `ru_stime` is the kernel's choice, no test controls it**;
a positive-`utime` assertion is a scheduler coin flip (it bit `self_usage` and
`wait_pidfd_rusage`, with `CpuTimes { utime: 0, stime: 3124 }`). Self and
reaped-child CPU-time assertions are on `utime + stime`. Keep the burn — it
makes the reported numbers real — but read a `> 0` sum as "non-degenerate",
never as "the burn ran"; that claim belongs to the un-foldability rule.
- **The same coin flip reaches the `times` builtin's *children* fields:**
`safe/fdshell/tests/times.rs::times_children_total_time_increases_after_wait`
burned CPU in a backgrounded child, `wait`ed, asserted the
*children user time* field `> 0.00`. `times` prints `child_utime` and
`child_stime` as separate fields (`safe/fdshell/src/intercept/times.rs`, fed
by `add_child_times` from each reap's `waitid` rusage) — a reaped child's CPU
attributed wholly to system zeroes the asserted field while the child ran.
Fixed the same way: assert the printed sum, keep the burn, read `> 0` as
"non-degenerate". The centisecond print floor is the rule this adds: `centis`
truncates the two fields separately (`us / 10_000`, `(us / 100) % 100`), so a
printed sum is not the truncation of the total and its floor sits on a
*single* field — one field prints `0.00` below 100 µs, so the sum is `0.00`
only when *both* are, i.e. child CPU under 200 µs. **Rule:** measure a
`times`-style burn against that print floor, never the nominal resolution (the
centisecond = 10 ms; resolution a hundredth of it). At **500** iterations the
worst field is `0.28` = 2800 µs, 28× above the per-field floor, so the sum's
`> 0` is attribution- and floor-proof.
- **A burn test's wall time is its CPU ÷ its share of the machine, so an over-sized burn is a nextest `slow-timeout` kill under mutation load, and one timed-out test is a *false* kill of every mutant in that copy's sweep**
(the entry "A mutant caught by a flaky test is a false kill"). The `times`
children burn's 5000-iteration form (~0.65 s of child CPU) took
**25.8–26.4 s** wall in 8 concurrent full-suite runs (the `cargo mutants -j8`
profile, 32 cores) against the 10 s period. **Rule:** size the burn to the
assertion's floor and measure both margins — floor (worst observed field vs
the print floor) and timeout (wall time under the load profile vs the kill).
500 iterations: 0.16–0.20 s for the script, 0.33–3.99 s for the test, so the
kill was widened for that test only (`[[profile.default.overrides]]` +
`slow-timeout = { period = "10s", terminate-after = 4 }`), never by
lengthening the global 10 s period — the suite's self-bound
(`safe/fdshell/tests/loops.rs::run_bounded` bounds its child at 5 s *because*
the kill sits at 10 s); widening it delays every hang regression. Verify an
override fires: period `1ms`, exactly the named test must die; a filter
matching nothing is a comment, not a fix.
**The mirror is the pinned-boundary test, whose CPU cannot be shrunk, so the kill moves:**
`safe/fdshell/tests/cmd_subst.rs::word0_deep_nesting_is_bounded` is the
smallest pair pinning `MAX_NESTING = 100` (a fork + pipe + reap per level):
0.23–0.35 s quiet against 1.82–7.75 s at the same profile — 1.3× under the
plain kill, so its own 40 s override carries it. Its three
`safe/fdshell/src/tests/nest.rs` siblings (`case`/`while`/`for` bodies at the
same pinned boundary) are the rule at three more sites, and were worse:
0.59–2.29 s quiet, 5.25–17.29 s loaded, a quarter of harness runs killed by
the plain period; one shared 40 s override, 0 kills in 320 runs.
- **A CPU-time delta measured around a forked child is the fork's CPU.**
`time -p sleep 0.2` reports `user 0.20` in fdshell where bash reports `0.00`:
the child's fork/exec (PATH walk, arg substitution) is the shell's own CPU,
inside the window. A test may pin `user`/`sys` to `0.00` only for statements
that fork nothing (a bare `time`, `:`, an in-process-body `if`); asserting
`user == 0.00` around a fork is a coin flip.
- **Two harness facts:** a plain `nix flake check` repeat is a store hit
running nothing; re-run with
`nix build .#checks.x86_64-linux.default --rebuild`;
`nix build .#coverage --rebuild` exits 1 on its embedded timestamps tripping
the determinism check, not a test failure.

## A pid-derived test port is a shared name; "passes on re-run" is pid luck, not timing
`connect_listen_accept_in_one_script_inet` failed once in the
`nix flake check` sandbox and passed on re-run, and was filed as
timing-sensitive (task #239). The script has no inter-process timing
dependency at all — `listen`, `connect`, `accept` run in one process and
`connect` returns once the peer is queued in the listener's backlog. The real
collision is in the port the test *picks*: `10000 + pid % 20000 + offset`. (a)
nextest runs test binaries as separate processes in one network namespace, so
two binaries with adjacent pids `P`, `P+1` and offsets `a`, `a−1` name the
**same port**; the second `bind` exits 98 (`EADDRINUSE`) and the test's
`code == 0` fails. (b) The range overlaps the kernel's ephemeral source-port
range (20000–60999): a loopback `connect` picks its source port there, and
source == destination fails `connect` (99/22). (c) The actively closed
connection leaves the port in `TIME_WAIT` ~60 s and the `bind`/`listen`
builtins set no socket options, so a port reused by a run that happens to
share a pid binds 98. Every signature is pid-dependent, so every one of them
"passes on re-run" — read that signature as **shared-name luck** before
calling anything timing-sensitive. The same luck hides the bug under a load
loop: 16 concurrent copies × 12 iterations, and 48 full-suite runs, measured
**0** listen failures on the host while the observed rate was 1-in-48, so
"reproduction failed to fire" is compatible with the bug — size the loop to
the observed rate before concluding absence.
**The rule has two halves, and they are not interchangeable.** A *shell (e2e)*
test cannot let the kernel pick the port: the child binds a kernel-assigned
port it cannot report back through the script. So name the port uniquely
**per call site** (the same sequence counter the abstract socket names use),
keep the band **below** the ephemeral range, step the pid so adjacent pids do
not land on the same port, and retry only the port-busy errnos 98/99 with a
fresh port on each attempt (`inet_port` and the bounded retry in
`safe/fdshell/tests/sockets.rs`). A retry may re-attempt such a test but may
never widen its tolerance — no sleeps, no `let _ =` on a client connect; a
retry that swallows other statuses converts a real failure into a pass.
*In-process* tests must not name a port at all: no naming scheme beats not
naming. `bind(127.0.0.1:0)` gets a kernel-assigned free port — free
*at assignment time*, so concurrent suite runs cannot collide, and the
assignee never re-binds a port that is `TIME_WAIT` for itself — and
`LocalFd::getsockname` reads the port back off the socket the test captured
(its pins in `unsafe/sys/tests/sockets.rs`; the test shape is
`listen_handler_addr_alias_sends_listening_socket`, which derived
`30000 + pid % 10000` and failed once in 48 full-suite runs under
`cargo mutants -j4`). Reading back works exactly when the socket is in the
test's own fd table (the unit tests receive it via `recv_fd`); where it is
not, the e2e band+retry scheme above stays right. Pin the read-back for
exactness, not just non-zero: a live `TcpStream::connect` to the reported port
kills the `from_be`→`from_le` byte-order mutant (both AF_INET listen tests and
the sys pin fail on the swapped read-back; cargo-mutants does not generate
byte-order mutants, so apply it by hand). The product-side half is not a test
artifact: a real server rebinding its own `TIME_WAIT` port needs
`SO_REUSEADDR`, landed in task #331:
LESSONS: "SO_REUSEADDR frees a TIME_WAIT name, not a live one". Three
`ok_or(SyscallError::Never)?` arms in `net/getsockname.rs` are unreachable
*by construction*: the
`min(sun_path.len())` clamp makes `get(..n)` always `Some`;
`first().is_some_and(…)` implies non-empty, so `get(1..)` is always `Some`;
`position(…).unwrap_or(len) ≤ len`, so `get(..end)` is always `Some`. Their 0
coverage hits are the proof, not a gap: STYLE §4.10 sanctions the `Never` +
`?` shape, so a later "coverage fix" must not delete these guards. The
**retry half sees only the script's final status.** `;` separators let a
script continue past a failing builtin, so a port collision at `listen` leaves
`%l`/`%c` unset, the statements after it die on their redirects, and the
process exits **1** at a launch failure — a status the 98/99 retry must not
accept, so the collision escapes the retry entirely (1-in-48 full-suite runs
at 4-way concurrency, task #341). Prefix `set -e` in the retry helper itself,
so the first failing builtin's errno *is* the exit code the retry reads; widen
`PORT_BUSY` never — under errexit a `111` (`ECONNREFUSED`) from the
self-connect can only mean the script's own listener died, i.e. a real bug,
and it must fail the test (`run_inet` in `safe/fdshell/tests/sockets.rs`). The
two spawn-form rows (script is the server, the test is the peer) had no retry,
so the collision landed on the **test** side: TCP `connect` answers 111 (a
panic inside the loop is fatal — return the peer outcomes and assert them
after the loop) and the dgram row's guard is its **status**, because an
*unconnected* UDP probe answers `WouldBlock` whether or not the port is bound
(measured; only a *connected* probe sees the 111). `set -e` is what makes the
status readable: un-prefixed, the script walks past the failed builtin and
exits 1. A std pre-check is no substitute — std's `bind` sets `SO_REUSEADDR`,
so it calls a `TIME_WAIT` name free while the shell's bind answers 98; the
shell's own bind is the faithful probe. A pin can force the collision
deterministically: hold the name in the test process **in the same family**
(cross-family holders do not collide, measured) and hand the retry a sequence
whose tail is band naming — a name the pin itself holds must be refused, so
the loop must rename. Pins:
`listen_accept_inet_roundtrip_renames_a_port_held_by_another_process`,
`bind_inet_loopback_renames_a_port_held_by_another_process`.

## Measure every spelling of a command you put in a classification list
`time_exec`'s `TERMINATING` list
("the statements that end the shell process, so the report prints *before* them")
carried `.`. `.` is the `source` alias: it runs the script in the *current*
shell and returns, so `time -p . slowsrc.sh` printed `real 0.00` *before* the
sourced output, while the identical `time -p source slowsrc.sh` printed
`real 0.30` after it (bash prints `sourced`, then `real 0.30`). The same list,
the same builtin, two spellings, opposite behavior — and the comment
justifying the entry
("the statement itself returns, so its own report prints normally")
contradicted the entry under it, which the README then repeated. Rule: a list
that classifies commands by their first word is a claim about each command's
*behavior* — measure each one (and each alias of it) against the shell, and
never record a claim like "not anticipated" in its place.

## A shared parser must gate the flag only one builtin honors — a flag that parses and does nothing is a usage error
`netaddr::parse_net_args` is shared by `bind`, `listen` and `connect`, and it
accepted `--backlog` for all three. `bind`/`connect` never call `listen(2)`,
so `builtin bind --backlog 99 @x` succeeded with the flag silently discarded —
the user reads "exit 0" as "the backlog is 99". A flag that parses and does
nothing is worse than a rejection (STYLE.md §4.7: the error must be
actionable). Rule: when a parser is shared, a flag whose effect depends on the
caller is passed in as a capability (`allows_backlog`), checked *before* the
value is consumed, and rejected with a `Suggestion` naming the builtin that
accepts it. The same file also shows the flag-shape half of the lesson:
`--bind ADDR --port N` reads as a local bind, which is exactly wrong for
`connect`, where the pair names the **peer**; the fix is a neutral alias
(`--addr`) accepted by all three, not a peer-shaped flag that would be
nonsense on `bind`/`listen`. **Corollary (mechanical):** `Suggestion` strings
are pinned by the `tests/sockets.rs` parse-error tables via
`err.contains(suggestion)`, so changing one (the missing-address text moved to
`--addr ADDR --port N`) must update every pin **in the same commit**, or the
integration suite fails for a wording change.


## Rust std ignores SIGPIPE, so *both* process hand-off boundaries must clear it for the child
`fdshell` is a Rust std process, and std installs `SIG_IGN` for `SIGPIPE` at
startup; `clone3` inherits the disposition **and** the signal mask. A stage
that wrote to a pipe with no readers therefore got `EPIPE`: the error path
printed `cmd: write error: Broken pipe` and exited non-zero, where bash kills
the stage silently and the stage reports 141. Restoring the disposition is
only **half** the fix: `signalfd %v PIPE` blocks SIGPIPE in the mask as well
(measured: `signalfd %p PIPE; seq 1000000 | echo got` was still noisy with
only `sigaction`), so `sys::signal::reset_sigpipe` does
`sigaction(SIGPIPE, SIG_DFL)` **and** `sigprocmask(SIG_UNBLOCK, {SIGPIPE})`.

Rule: the reset lives at the two boundaries where fdshell hands off to another
program — the fork wrapper `ForkCell::fork_pidfd` (the single choke point of
all four shell fork sites: pipeline, launch, `$(…)`, `wait` arm) and the
parent-side image replacement in `replacer/external` (which runs
**in the shell process**, so `exec seq 1000000` with a closed stdout is
signaled by SIGPIPE, as in bash). Per-site resets in
`child_main`/`launch`/`cmd_subst`/`wait/arm` are four call sites to remember
forever, one easy to miss; the plain test-only `fork_pidfd` deliberately stays
untouched. The shell process keeps its own ignore on purpose (the REPL must
survive a closed stdout; `bash -c` has `SigIgn=0` — an accepted divergence, in
the README). Pin std's install in a test (`sigpipe_disposition() == SIG_IGN`
in the parent): a toolchain that stops installing it must fail loudly, not
silently un-fix the bug.

Test corollary: a deterministic broken-pipe test must make the writer emit
**more than the pipe capacity** (64 KiB default, so ≥128 KiB here), otherwise
the writer finishes before the reader closes and every assertion is a coin
flip — the reported `echo hi | echo got` was noisy in 14 of 40 runs. A 50-run
loop of the racy shape is a *detector*, not a flaky assertion: post-fix every
interleaving is silent (the stage either writes cleanly or dies of the
signal), so it fails on the broken build and cannot flake on the fixed one.

## A quoted region is a unit for *every* byte scanner, not just the tokenizer
`"$(echo "a; b")"` failed in two independent layers. The tokenizer's quoted
scanner (`parse/quotes.rs::quoted_char`) knew only `"`, `\\` and
"literal byte", so the inner `"` closed the outer region and the bytes after
it went through the *unquoted* step arm, where `)`, ` `, `|` and `<`/`>` do
their normal damage. The byte-level scanner (`scan/advance.rs::advance`)
computed `bare = !in_quote && !in_backtick`, so inside a quote a `$(` never
raised `paren_depth` and the inner `"` toggled `in_quote` off — and
`scan.rs::boundary`, `cond/boundary.rs`, `segment.rs`, `segment/group.rs`,
`comment.rs`, `brace.rs`, `repl/trailing.rs` and `scan/heredoc` all consume
`advance`. Fixing only the tokenizer made `echo "$(echo "a; b")"` tokenize and
then split the *statement* at the region's `;`;
`echo "$(printf "x && y")" && echo ok` split the cond list;
`echo "$(printf "<<EOF")"` opened a heredoc;
`if echo "${u:-"a && b"}"; then echo yes; fi` lost its `fi`.

Rule: the rule "a region is a unit" is expressed in **both** scanners, fed by
one shared scanner pair (`paren_scan::scan_at` + `region_scan::{scan_brace_at,
scan_backtick_at}`), exactly like `scan::heredoc::skip` feeds every scanner.
Task #156 added the second half of the same rule: the **escape-pair test** is
one shared predicate, `bytes::escape_applies(in_single, ansi, b)` — no pair
inside a plain span (POSIX 2.2.3), the pair inside a `$'…'` span, and the `$'`
opener itself consumed as a unit by every scanner that walks a span. An
escaped `'` therefore never closes an ANSI-C span, and a `;`/`|`/`#`/`)`/`}`
written behind `'` is still span data — in the tokenizer and in every byte
scanner at once. The escape test runs **before** the close test there, the
exact inversion of a plain span, so the two kinds cannot share a hand-written
pair test. with one helper (LESSONS #183). A fix in the tokenizer alone leaves
every byte scanner blind; a fix in `advance` alone leaves the words
mis-tokenized.

Corollaries measured here: `advance`'s skip must **not** touch `in_quote` (the
outer quote stays open across the region) and must **not** touch `paren_depth`
(the region is consumed whole, not nested); and an unbalanced region returns
`None`, so the scanner falls back to byte-at-a-time — which is exactly the
pre-existing behavior for unbalanced input, never a new error class.
(`parse/quotes/subst.rs` mirrors it: an unterminated `${ … }`/backtick pushes
what it got and lets `State::finish` report the *outer* quote.)

## `pos` counts raw bytes, `cur`/`mask` count token bytes
A region reader that drops quote bytes (the `${ … }` and backtick bodies drop
them) advances `self.pos` by the **raw** consumed count while `cur`/`mask`
shorten by the dropped bytes. Getting these apart breaks two things at once:
token spans `(start, end)` feed the pre-parse rewriters (`alias_expand`,
`brace_expand::rebuild`, LESSONS #255) and `word_quoted`'s span test
`end - start > len` (#253), and the per-byte mask goes out of parity with the
word text, so a later slice indexes the wrong bit.

Rule: in the tokenizer's word state, `pos` is a raw-line offset and
`cur`/`mask` are token bytes; every new code path must keep
`mask.len() == cur.len()` (one bit per pushed byte, no bit for a dropped
quote) and `pos == raw exclusive end`. Unit-test both — do not assume them.
The region scanners return the consumed byte count
(`scan_brace`/`scan_backtick` return `(body, consumed, closed)`) precisely so
the caller can advance `pos` by the raw count while pushing the shorter body.

## Quote bytes inside a region: kept in `$( … )`, dropped in `${ … }` and backticks
Whether a nested region's quote bytes belong in the word text is a
**per-region decision**, set by what consumes the body downstream:
* `$( … )` — kept verbatim: `cmd_subst` re-parses the body quote-aware, so the
  quotes are markers *there* (the existing `cmd_subst_paren_in_quotes_is_data`
  pins it); `echo a"$(echo "x y")"` → `ax y`.
* `${ … }` — dropped: `substitute/brace.rs::read_until_close` takes the braced
  content verbatim and `param_op::colon::apply` pushes it verbatim, so kept
  quotes would print literally. `"${u:-"z w"}"` must expand to `z w` (bash
  parity); kept quotes give `z w` with literal `"` around it.
* backtick — dropped, for the same reason: task #216 expanded the body through
  the same `cmd_subst` path as `$( … )`, so the body text is handed to the
  child verbatim (the drop is the accepted divergence: `echo "`printf "q r"`"`
  prints `q`, bash `q r`).

Rule: write the reason next to the choice. The same byte is a marker in one
region type and content in another; a "consistent" rule applied to all three
breaks one of them.

## Mask bits, not just text: a quoted region's bytes must carry mask `true`
`"$(printf "a b")"` tokenizes to one word with the right text, and still
became two words. `substitute/words.rs` decides field splitting from
`fully_quoted(mask) == false` → split on IFS, so a region whose bytes carry
mask `false` (the unquoted path's bit) re-splits its expansion.
`set -- "$(printf "a b")"` printed `n=2`; `"${u:-"z w"}"` and
`"a$(printf " b")c"` behaved the same way.

Rule: the mask bit is a *parameter of the reader*, not a constant:
`read_dollar_paren(bytes, line, quoted)` takes it from the call site — `false`
on the unquoted path (`token/step.rs`), `true` from `parse/quotes/subst.rs`
(inside double quotes). Pin the split-count divergence with words of
*different* quoting around the region (`IFS=:;
builtin printf "[%s]" x$(true)":z"` → `[x:z]` stays 2 words,
`"x$(printf "a b")"z` → `[xa bz]` is one): a test with only fully quoted words
cannot tell a correct mask from an inverted one.

## A word list that must keep per-word provenance expands **word by word**
`substitute/words.rs::substitute_args` returns a flat `Vec<ShortCStr>`: after
a whole-list call the word→fields mapping is gone, and with it the per-word
quote mask, the per-word `words_quoted` flag, and the per-word provenance. A
`for … in` list needs all three, so `expand.rs::expand_for_words` delegates to
`substitute_args` on `slice::from_ref(word)` — one call per word — and
classifies the provenance from the **source** bytes in that loop:
`Origin::CommandOutput` is decided by `run_origin::has_cmd_subst` on the word
as written, and a whole-list call would classify the *expanded* text, which no
longer contains `$(` or `` ` `` (`explain` then reports a literal for a `$(…)`
/ backtick word). Cost: a fresh `%fd` export cache per word — nothing
cross-word depends on it. The per-word loop must not hold a `RefCell` borrow
across the call (LESSONS.md #56/#119): `substitute_args` forks inside a `$(…)`
and reborrows for `nullglob`.

## Command-substitution output takes its split protection from the word's quote mask
`for w in "`echo a b`"` iterated twice. The whole-word backtick arm of the for
list split its output with its own `split_whitespace`, hardcoded to space,
tab, CR and LF, which was wrong twice over: it split **quoted** output (bash
keeps a quoted substitution whole, spaces *and* newlines), and it ignored
`IFS` entirely — `IFS=:; for w in \`printf %s
"a:b"\`` gave one word where bash gives two, `IFS=; for w in \`echo a b\``
gave two where bash gives one, and CR split where bash keeps it. Task #216
deleted that arm and moved the form into `substitute/arg.rs`, so the whole
argument pipeline now shares the one rule — the arm is gone precisely because
a per-surface splitter is a second copy of the mask rule (see
"A command-substitution form belongs in the argument pipeline").

Rule: the **word's** quote mask decides, never the output's bytes — command
output carries no quote protection of its own, so an unquoted substitution
goes through the pipeline's own splitter with an empty mask (`split_word(&out,
&[], &ifs)`: nothing protected, all `IFS` bytes delimiting) and a fully quoted
one (`fully_quoted(mask)`) is one field with no split at all. Do not key the
rule on the per-word `quoted` flag: it means "the raw span contained quotes",
so it cannot express partial quoting (it would split `"\`echo a b\`"x`) and it
exists only for the quoted-empty rule.

Test design for `IFS` pins: quote the value inside the substitution body
(`IFS=:` + `` `printf %s "a:b"` ``, never `` `printf a:b` `` — a literal word
is never split, task #133); single quotes are unavailable; a real TAB needs
`printf %b` (`%s` keeps `\t` as text in both shells); and a **quoted**
backtick body must not nest quotes (the region scanner drops them — the
accepted divergence of task #216), so get a newline from several commands: ``
`printf x; echo; printf y` ``.

## A command-substitution form belongs in the argument pipeline, not in a per-surface arm
Task #216 added backtick expansion. The tempting shortcut was a per-surface
arm in the `for … in` list (`substitute/backtick.rs`, which recognized a
whole-word `` ` … ` `` and ran it) — it existed only because
`substitute/arg.rs` had no backtick arm. That arm diverged: its fields skipped
pathname expansion (task #220), so `for w in` a `` `echo "*"` `` word never
globbed while the `$(echo "*")` shape did, and any second surface that
substitutes (assignments, `local`/`let`, `set --`, here-strings, `case` words,
heredoc bodies) would have needed its own copy. The fix is one arm in the
substitution loop, mirroring the `$( … )` arm: scan the body, run it through
`cmd_subst::run_and_capture`, push the output with
`mask::push_expanded(out, out_mask, &output, quoted)`. Every surface gets the
form with that one arm, and the mask / split / glob / quoted-empty /
`expanded`-gate rules apply uniformly, for free.

The deleted arm's doc comment had already commanded this ("Delete
this arm when task #216 expands backticks inside `substitute_arg`") — a
per-surface arm for a form the pipeline should own is a staging device, so
write that intent in the comment and delete the arm (and its unit tests, now
covered by the pipeline's) when the pipeline arm lands. Watch the file budget:
the arm pushed `substitute/arg.rs` into the 80–90 LoC band; keep the arm lean
(one call + the `idx = consumed.get()` re-sync) and prefer a helper module
(`substitute/backtick.rs`) over growing `arg.rs` past the limit.

Rule: implement a shell expansion **once**, in the pipeline every surface
already shares; a per-surface arm is a bug generator (divergence on the rules
the pipeline applies) and a coverage liability.

## Field splitting is an expansion-only rule; a text-comparison proxy for "did it expand" is unsound

`IFS=,; printf "[%s]\n" a,b` printed `[a] [b]` and
`IFS=:; set -- a:b; echo $#` printed `2`: `substitute/words.rs` ran
`split_word` on *every* non-fully-quoted word, so a literal word's own bytes
split on the current `IFS`. A mask of all `false` means "nothing is
protected", not "this word is splittable" — POSIX 2.6.5 splits the
**result of an expansion**, and a word with no `$`, no `%` and no leading `~`
has no result to split: it is one field.

Rule: track the signal, never infer it from the text. `substitute_arg_marked`
takes `expanded: &mut bool` as an **output** and sets it in exactly the five
expansion arms (`~` only when `$HOME` was pushed, `%`, `$(`, `` ` ``, `$`).
Every text proxy flips a real case: with `IFS=,` and `a=,`, the word `$a` (2
bytes) expands to 1 byte, so `out.len() != arg.len()` calls it unexpanded and
yields `$,` where bash yields one empty field; with `a=b,` the word `$a` (2
bytes) expands to `b,` (2 bytes), so the length proxy,
`mask.len() != arg.len()` and `expanded_text != arg` all call *that* word
unexpanded and keep `b,` whole where bash yields `b`. Pin both directions:
`equal_length_expansion_of_*` plus
`expansion_with_space_still_splits_on_default_ifs` (a 3-byte word whose 3-byte
expansion must split).

Rule: an output flag is cleared by the callee, and its negative test starts at
the *wrong* value. The wrapper's `let mut expanded = false` is invisible to a
test that also starts at `false` — the assertion `!expanded` then passes
without the callee writing anything (the first `literal_word` pin passed for
exactly this reason). `substitute_arg_marked` clears the flag at its entry,
and every "marks no expansion" pin starts at `true`.

Rule: the trailing-empty rule is only about the very end of the expansion. The
`trailing` flag in `split_word` is load-bearing in the whitespace arm — a
non-whitespace delimiter at the end of a field merges with the whitespace run
that follows it and is trimmed with it (`IFS=" ,"; set -- $v` with `v="a, "` →
one field `a`), so drop only its use in the *final* flush (`if
!cur.is_empty()`, not `|| trailing`) and keep the flag and its three
assignments; `delimiter_then_trailing_whitespace_merges` is the pin that kills
the "delete the flag" shortcut. `split(":")` is one empty field, not none: the
leading delimiter delimits it, and the word end adds no second one (bash:
`IFS=:; set -- $(printf ":")` → `$#` = 1).

The mechanism named above has moved once, so read the two rules through it:
the `expanded` bit was exactly the information the structural fix needed, and
task #222 replaced it with **byte provenance** (`substitute/origin.rs` — the
splitter cuts only the bytes an expansion produced), so `is_empty()` (no
splittable byte recorded) is the one signal and the tilde arm is the arm where
the two ever differed (it produces bytes that must not split). Since task
#252 the `%` arm's literal fallback records nothing either: a plain `%`, an
unbound `%name` and an unbound `%?` copy literal input bytes, and literal
bytes never delimit — bash, which has no `%` namespace, keeps `a%nosuchfd`
and `a%%b` whole under any `IFS`. The shape the
flag was flagged for — a literal `IFS` byte after an embedded expansion
cutting the word (`IFS=,; v=$(echo "b c"); printf "[%s]" x$v,y` → `[xb c][y]`
here, `[xb c,y]` in bash) — landed as provenance, not as per-part splitting,
because per-part splitting needs the whole-expansion trimming rules across
part boundaries. `safe/fdshell/src/substitute/arg.rs` is in the STYLE §2.3
80–90 band reported by `tools/complexity.py`, which is the standing complexity
chore's work list; the entry no longer files it as an open refactoring flag.

## A capability base that tracks the process CWD must be pinned by a test that diverges them

Strict mode's resolution base is the shell's pinned `%CWD` fd, not `AT_FDCWD`.
`cd` calls `fchdir`, so inside one process the two are the same directory and
a `base → AtFd::cwd()` mutant is *in-process unkillable*: `openat2(%CWD, rel)`
and `openat2(AT_FDCWD, rel)` open the same inode. The pin has to diverge the
state: spawn with the process CWD at a scratch root, run `cd in` (moves `%CWD`
only), then assert the effect lands in `in/` —
`strict_redirect_base_follows_cd` (`cd in; builtin echo hi > f` must create
`in/f`, never the root `f`) — and for the PATH search park a same-named decoy
in the launch dir that *cannot* be exec'd
(`strict_exec_search_base_follows_cd`: root `probe` is mode 0644, so the
`O_PATH` probe succeeds and `execveat` fails) and pin the pinned program by
its exit 42. Same species as the "pin with a test that diverges the state"
entries.

Rule: a ban inside a search loop must *escape* the loop. `search_path_str`
probes entries with `if let Ok(..)`; the strict absolute-`PATH`-entry ban
returns an `Err` from inside that arm, so the loop swallowed it and the search
ended in a plain `NotFound` — the ban compiled, ran, and was unobservable
(harness `PATH=".:nonexistent:/bin"` proved it). Hoist the ban to the loop
head as its own `bail!`, and pin it with a `PATH` whose relative entries miss
and whose absolute entry is reached.

Rule: a shell-behavior test must make the *shell* own the redirect. A script
body's `echo x > f` is the child shell's redirect — it tests bash, not
fdshell. fdshell is PATH-first for bare words (a builtin needs the `builtin`
keyword or `shopt -s builtin_first`), and `<>` on a bare command lands at a
free fd with no dup to 1 (bash: `exec 3<>f` is the way to write through it),
so the strict pins are `builtin echo hi > out` /
`exec 3<>f; builtin echo z >&3`, run with the harness `PATH` set to relative
entries, and use helper *binaries* (`EXEC_OK_PATH`, `ARG_PRINT_PATH`) copied
into the scratch dir: no `/bin/sh`, no coreutils dependency, deterministic
exit codes.

## A keyword block is opaque to the cond-list split — and `scan_block`'s end is a *run* end, not the closer's end

`&&` / `||` inside a `while`/`until`/`if` condition, a loop body, an `if`
body, a `case` arm or a `wait` arm is the block's *own* cond list: the block
executors run a condition through `run_cond_list` (inside the errexit gate
since task #491) and parse bodies inside the block. So
`cond/boundary::next_boundary` must not split a block text in half — it counts
the block's keywords (`cond/boundary/block.rs::word_delta`, the shared
`keywords::keyword_delta` scorer) and only splits at
`group_depth == 0 && block_depth == 0`, exactly the rule it already had for a
`{ …; }` group. The counter's brace rule is layered the same way: inside a
block (`block_depth > 0`) `{`/`}` score `keyword_delta`'s ±1 (the rule
`comment::depth_delta` uses to find the span, so a literal `}` argument eats
the closer there — the accepted divergence
`tests/group.rs::literal_brace_argument_in_a_block_body`), and at top level a
group opener scores 0 because the group arm applies the segment scanner's
clause-position rule (`group_at_run`), keeping `echo { && echo b` a split. A
`time [-p]` prefix needs no special case: `keyword_delta` already strips it,
so the depth fires at the keyword behind it.

1. **`comment::scan_block` returns the closing keyword's *separator*, not its
word
   end.** Its runs break only at `;`/`\n`/end-of-input — spaces are not run
   boundaries — so a "jump over the block" built on it swallows everything
written
   after the closer on that run: `while true; do a; done && echo b` jumps to
the
   end of the line, the trailing `&&` disappears, `echo b` runs
unconditionally,
   and `run_one` gets `… done && echo b` as one part (a parse error). A depth
   counter over the words `next_boundary` already walks has no such boundary,
so
   the scan resumes exactly where the block ends. The **segment** scanner's
   mid-run span (`segment/block/midrun.rs`) **relies** on the run-end
semantics:
   the run keeps everything the closer's run carries (so `done && echo y`
rides
   inside the statement and `cond` re-splits it), and it resumes at the
separator
   closing that run, not past it, so a `;` after the closer still ends the
   statement (LESSONS: "A keyword block after `&&` is a cond part").
2. **The opacity rule must be region-aware, not gated on a heredoc-free text.**
A
   block's condition bodies travel *inside* its span
(`segment/block/keyword.rs`
   extends `end_pos` past them), so making that text opaque also hides the
`&&`
   written in a *body* line, which must stay a split point:
   `tests/heredoc.rs::block_heredoc_cond_run_and_and_in_body_splits_part` (rc
1
   `missing 'fi'`, bash rc 2) is the alarm. A blunt gate (the block is opaque
only
   when `heredoc::operator_count(line, i, line.len()) == 0`) leaves *every*
   `&&`/`||` of a heredoc-carrying block broken. The rule: the block counter
is
   **always** active, and the heredoc **body regions** of the run are walked
   region by region — skipped whole in a statement's text, scanned for their
   earliest top-level `&&`/`||` in a block's text (`cond/boundary/body.rs`).
Only
   regions the text actually carries take part: a statement's regions start
past
   its command bytes and drop out, so its bodies stay fully opaque. The
alarm's
   body-`&&` split survives unchanged and the block's *command* bytes stop
   splitting
   (`tests/cond_blocks.rs::and_in_a_block_that_carries_a_heredoc_runs_the_block`);
   a block whose heredoc has no delimiter line inside its text stays a
   parse-error divergence (rc 1, bash rc 2 —
   `tests/cond_blocks.rs::and_in_a_block_with_an_unterminated_heredoc_is_a_parse_error`).
   The *position* half: the region scan asks `keywords::position` for the
**place**
   of every word of the block's text (`cond/boundary/block.rs::Modes`, fed
from
   the same `word_delta` the block counter uses) and scans a region **only
when
   its `<<` sits in the block's clause** text; a region claimed by a word of
the
   block's **body** is the body's own data. The clause row keeps splitting (rc
1,
   bash rc 2 — the accepted clause family), the body row is bash parity again
(rc
   0, body printed):
   `tests/heredoc.rs::and_in_a_body_position_heredoc_region_is_body_data` and
   `a_body_position_heredoc_region_in_every_block_shape_prints_its_body`
   (`if`/`elif`/`else`, `for`/`while`/`until`, `case` arms, nested blocks,
   `{ …; }`, two operators on one line, a run entered behind a `&&`), while
   `a_clause_position_region_still_splits_the_block_text` pins the clause rows
   that did **not** move. Two facts come with it: (1) the mode is carried by
the
   *innermost open block*, so a closer hands the mode back to its outer block,
and
   a block closer written **inside** a body region never reaches the stack
(the
   region is skipped whole) —
   `cond/boundary/body/tests.rs::a_block_closer_inside_a_body_region_never_reaches_the_stack`;
   (2) a word **ending** with `)` sets the body mode only in a block whose
clause
   *ends* with an arm `)` — a `case` arm and the event-`wait` arm (task
**#430**): the
   mode stack gates that one row on the kind of the block its frame belongs
to,
   decided once at the push through the shared recognition table, while
   `keywords/position::after`'s `)` rule stays ungated (its glue and payload
rows are
   mask-gated since task #530) because it answers **command position**, not
the mode.
   So in an `if` *clause* a `)` from a subshell (`if (cat) && cat <<X; then`)
moves
   nothing, the region behind it stays scanned, and the shape is back in the
accepted
   rc-1-vs-bash-2 family, fdshell rc 1 `missing 'fi'` against bash's rc 2
   (`tests/heredoc.rs::a_word_ending_in_close_paren_in_an_if_clause_splits_the_region_again`).
   The rows of the family that still run at rc 0 against bash's rc 2 get their
body
   answer one word later, from `after`'s ungated row (the `then` behind `a)`
puts the
   clause keyword in command position), and that same pin names them as such.
The
   `# c` row of the same family
   (`if :; then cat <<Q # c`) is **not** a region-rule row: it reproduces
without
   any block (`cat <<Q # c` + body + `Q` → rc 1 on `master` where bash prints
the
   body), so it split into two halves — the `missing 'fi'` half closed by
#304's
   region rule, the statement-level half closed by #333's comment-terminated
line
   and pinned in
   `tests/heredoc.rs::a_comment_behind_a_heredoc_line_is_the_statement_level_parity`.
   The twin case — a `&&` in a function-definition group body, where
   the definer word keeps the `{` off the run start — is closed: the group arm
   counts a definer's body opener, see "A definer word makes its body brace a
   group opener for the cond layer".
3. **A keyword scorer must ask *command position*, not word start.**
   `keywords::keyword_delta` scores `if`/`while`/`for`/`case`/`until` as `+1`
   wherever the word sits, and a word start is not a command position: scoring
   `echo if && echo b` as a block loses the part's `&&` and prints one
argument
   `if && echo b`; `echo x > if && echo b` wrote `x && echo b` into the file
named
   `if` and never ran `echo b` — data corruption. Every other layer already
knows
   the rule — bash, the segment scanner, and this scan's own group arm
   (`group_at_run`: the run is empty, or it ends with `&&` / `||`, a
`time [-p]`
   prefix transparent) — so the keyword arm must call it too, with `run_start`
   passed in. Gating the *top level* only leaves the in-block half as the gap
   (argument-position keywords inside a block body, comment lines inside a
body:
   `# done` drops the counter and re-opens the split). The shared state
machine
   (`keywords/position.rs`: `Place` + `scores` + `after`) and its gates are
the
   "One clause rule, three scorers" entry; pins of the *split* shapes are
   `cond/boundary/block/tests.rs::keyword_shaped_argument_words_keep_the_split`
   and `in_block_words_follow_the_clause_rule`, `keywords/position/tests.rs`,
   `tests/cond_blocks.rs::keyword_words_in_argument_position_split_the_body_operators`,
   and `tests/heredoc.rs::comment_block_closer_in_a_block_body_line_is_inert`
   (the comment parity, gained through the shared rule).

**A heredoc's place inside a keyword block — clause vs body — decides whether
its body region is a cond-list split point** — the gate on the region rule
(task #304); the position half is rule 2 above.

**`block_depth` cannot answer the question, so the rule needs the clause keywords.**
`then` / `else` / `do` score `0` in `cond/boundary/block.rs::word_delta` (they
are clause keywords, not block openers), so the depth is `1` both in
`if cat <<X; then` — where the `<<` is in the condition and the split ends
where bash also rejects the text — and in `if :; then cat <<X` — where the
`<<` is in the body and bash prints the body. The discriminator is the same
clause rule `keywords/position::after` runs (`then`/`else`/`do` and a `case`
arm's `)` open a body, `elif` and `in` open a clause), read by the cond scan
as a mode (`cond/boundary/block/clause.rs`), and the keyword set is shared
with `after` through `keywords/position/clause.rs`, pinned as one set by
`keywords/position/tests.rs::the_clause_keyword_set_is_one_set_with_after`.

**Feed the mode from the walk that already exists** — a copy per call site is
where it starts to drift. The mode stack takes the `(delta, place)` pair the
cond-boundary scan already computes at every word start, so it inherits that
walk's heredoc-region, comment and quote skips and its command-position rule.
A second walk over `line[..site]` inside `body.rs` would duplicate all of them
and would re-walk region bytes, where a body line's `fi` / `done` must stay
inert
(`tests/heredoc.rs::comment_block_closer_in_a_heredoc_body_region_is_inert`).
Its twin, region → site alignment, is the one-region-per-operator allocation
invariant: `step` zips the regions with `scan::heredoc::operator_sites` over
the **same window**, never a wider one.

**The fallback is the conservative side.** `Modes::mode_at` answers
`Mode::Clause` for a site the walk never recorded (a run whose window starts
past the opener, a synthetic unit-test text — the tripwire pin is the
`cat <<A <<B` row of
`cond/boundary/body/tests.rs::block_regions_split_on_their_earliest_operator`):
an unknown site stays scanned, so the gate can only *lose* a split relative to
the pre-gate behaviour, never invent one. Failing toward opacity is the known
parity gap, not a new divergence.

**Braces push nothing.** A `{ …; }` group is counted by `cond/boundary.rs`'s
`group_depth`, never by `block_depth`, so a group written in a block's
**clause** keeps the clause mode (`if { cat <<Q; } then` stays in the
rc-1-vs-bash-2 family) and a group in its **body** keeps the body mode
(`if :; then { cat <<Q` gains parity). A `)`-ending word is the one row the
two rules do **not** share (task **#430**): the mode stack gates it on the
kind of the block its frame belongs to — only a block whose clause *ends* with
an arm `)`, a `case` and the event-`wait` — while `after`'s `)` row stays
ungated, because it answers command position and the pinned
`keywords/position/tests.rs::glued_case_clause_close_moves_the_place_to_command`
keeps it that way.

**Parity is carried by pins, not by a table.** Every body-position shape
(keyword block, nested block, group in a body, `case` arm, loop body, `else`
arm, `&&`/`||` prefix, a statement after the closer, the `<<-` twin,
multi-operator line) prints its body at rc 0, byte-identical to bash 5.3.9:
pinned by
`tests/heredoc.rs::and_in_a_body_position_heredoc_region_is_body_data` and
`a_body_position_heredoc_region_in_every_block_shape_prints_its_body`.
**Rows that must not move** are the accepted clause family — the `<<` in a
condition, an `elif` condition, a group in a condition, two operators in a
condition, a nested block's condition — all bash **rc 2**, fdshell **rc 1**
(`tests/heredoc.rs::a_clause_position_region_still_splits_the_block_text`).
Unchanged as a pair: `f() { cat <<Q` / `z && y` / `Q` / `}` / `f` is rc 0 on
bash and fdshell alike (a definition group is no block, so no mode). The
**unbounded** `while :; do cat <<Q` / `z && y` / `Q` / `done && echo tail`
twin loops forever on bash and on fdshell alike (rc 124 under a timeout): not
pinnable in this suite, so the pinned shape is the bounded one (`break` in the
body, rc 0). Two rows of the `)` family stay
**documented accepted divergences** (rc 0 against bash's rc 2, because their
body answer arrives one word later through `after`'s still-ungated `)` row —
the `then` behind `a)`): `if (echo a); then cat <<X; then` and
`if :; then echo a); cat <<X`, pinned with the `if (cat) && cat <<X; then` row
of task **#430** by
`tests/heredoc.rs::a_word_ending_in_close_paren_in_an_if_clause_splits_the_region_again`.
The comment-terminated delimiter row `if :; then cat <<Q # c` / `cat <<Q # c`
(task **#364** brought it to bash's side: both shells run at rc 0 with the
end-of-file warning) is pinned by
`tests/heredoc.rs::a_comment_terminated_line_starved_rows_reach_parity_and_deferred_rows_keep_their_owners`.

## A cond-list heredoc arm's `b == b'\n'` guard: a missing mid-run pin, then a dead-code equivalence, then a kill

`cond/boundary.rs` skips a heredoc's body with
`if b == b'\n' && let Some(resume) = heredoc::skip(line, run_start, i)`. Its
`==`→`!=` mutant moved through three states as the tree changed, and each
state has a mechanism worth keeping:

- It survived for a long time because every cond-list heredoc pin the suite
had put the `<<` at a **run start**, where the two forms agree; the mutant
differs only for a `<<` written **mid-run** whose body follows
(`cat <<X && echo b` + body + delimiter inside a cond list). Naming the shape
is the fix: the mid-run pins
`tests/cond_blocks.rs::mid_run_heredoc_keeps_the_body_inside_the_part`
(bash-measured) and
`tests/heredoc.rs::midrun_block_body_heredoc_is_region_scanned` close the gap.
- Under the old `heredoc::skip_region` the guard required
`line[run_end] == b'\n'` (`run_end` is the arm's `i`), so the mutant's
`b != b'\n'` contradicted the `Some` condition and the arm body was
unreachable for every input:
**dead code, the species of LESSONS: "Re-deriving an already-set flag is dead code with equivalent mutants"**.
Verified by hand — the mutated binary passed the new pins byte-identically.
- The region rewrite (task #234) made the arm body reachable for every
non-newline byte (`body::regions(line, run_start, i)` runs with
`line_end = i + 1`, so the mutant computes regions for a truncated line and
jumps), so the mutant is now genuinely **killed**:
`cond::boundary::body::tests::statement_regions_are_skipped_whole` and
`cond::tests::line_start_words_keep_the_closer_and_argument_gates` fail under
the hand-applied mutation while the unmutated tree is green. The
"accepted equivalent" label on it is retired.

**Rules:** before recording a mutant as equivalent, prove the branch is
reachable at all; and when a survivor is a *pin gap*, write down the shape
that would pin it — the survivor then dies with the pin, as it did to the
±1-offset site recorded here (`segment/block/keyword.rs`'s unclosed-block
resume, `+`→`*` and `+`→`-`): the segment **text** is the same in both builds,
so the cursor is the only observable half, and the pin asserts the cursor —
`segment/block/keyword/tests.rs::an_unclosed_block_resumes_one_past_the_text_end`.

## The cond-boundary region rule: its `+ 1` terms and the region `end` bound are pinned at the helper's granularity

The `+ 1` terms here were the **identity** mutations (`+`→`*`) of a window
bound, recorded as unobservable, and the region bound's `<`→`<=` was recorded
with them; all three are now killed at the helper's own granularity:

1. `line_bodies_for_line(line, anchor, nl + 1)` — the `+`→`*` mutant is
`nl * 1`,
   the identity, and the old record's argument was that no input **the program
   can produce** distinguishes it: the difference needs an unterminated quote
in
   the delimiter word (e.g. `cat <<'a b` + `a b`, where the raw window end
   decides the match — `nl` finds the raw delimiter `a b`, `nl + 1` matches
   `a b\n` and never a delimiter line), and the parse layer rejects the
unmatched
   quote before the cond layer ever sees such a text. That is a statement
about
   the **program**, and the helper is unit-tested with exactly the text the
   rejection forbids:
`cond/boundary/body/tests.rs::window_end_is_one_past_the_runs_newline`
   calls the window directly and asserts the triple — at `to == nl` the quote
   region stops at the window edge, the delimiter reads `a b`, the next line
    matches it and the run owns a region `(11, 14)` to skip; one past the
newline
    the quote swallows the newline byte, the delimiter is `a b\n`, no line
matches
    — and since task **#364** the run owns the same region there too (no match
is
    the end-of-file claim now), so the test's **window** assertion is what
    separates the two answers. Same accepted species as
   `parse/cond_bodies.rs`'s `n + 1` → `n * 1`
   (LESSONS: "A region window and the skip derived from it are one pair") —
that
   file has no `n + 1` site left, so the pair lives only here now. The `+`→`-`
   twin, a real shift of the window's end, stays **killed** (measured).
2. `scan/heredoc/line_start`'s `.map(|n| n + 1)` — `+`→`*` is again the
identity,
   answering with the newline's own index. A loaded mutation run listed it
   *caught*: that is the flakiness the entry
"A mutant caught by a flaky test is a false kill" warns about (measured
quietly twice on
   the mutated tree, the whole suite passes), so it was accepted-equivalent,
not
   killed. It is now killed by
   `scan/heredoc/opaque/tests.rs::a_window_starting_on_the_claiming_line_blinds_the_terminator_chevron`:
   the region filter in `scan/heredoc/opaque` compares this anchor with the
   window's `from`, so a window that starts exactly on the line whose operator
   claimed the region drops out of the filter under the mutant — the
terminator
   line's own `<<` is counted, and the opaque count collapses to the plain
count
   (1 vs 2 on the pinned text). The `+`→`-` twin stays killed, by
   `cond/boundary/body/tests.rs::region_window_is_the_runs_own_physical_line`:
at
   `p == 0` the mutation computes `0 - 1` in `usize` — a debug panic, and in
   release `line.get(0..usize::MAX)` is `None`, so the anchor collapses to `0`
and
    the window widens. `region_window_is_the_runs_own_physical_line` no longer
    kills the helper's literal mutants `→ 0` and `→ 1`;
    those are killed by the opaque pin above and by
`scan/heredoc/line/tests.rs::line_start_anchors_past_the_preceding_newline`,
    which also kill the `+`→`*` mutant (both fail under it). The anchor
is
    the run's **own physical line**, and widening it to the
    text start drags an earlier line's unterminated heredoc into the region
list
    (since task **#364** that heredoc arrives as an end-of-file claim — the
list
    is never emptied any more — so what the pins assert is the changed claim),
    while a window starting one byte right stops recognizing a `<<` that
    opens its line after a word break.
3. `operator_in_region`'s `while i < end` — `<`→`<=` was accepted because a
   region's `end` "is the newline that closes the region (or nothing, at the
   end of the text)". It is not: the allocation ends a region **one past** the
   delimiter line's newline (`(end + 1).min(line.len())` in
   `scan/heredoc/full`), so when the delimiter line is not the last line the
   byte the bound lands on belongs to the *following* line — and a real
   `&&` / `||` pair written there is exactly what the bound excludes. Pin the
   helper with that text:
   `cond/boundary/body/tests.rs::a_pair_written_past_the_region_end_is_not_the_regions_operator`
   answers `Skip` (the delimiter line's newline) while the mutant answers
   `Split(12, false)` on the same call (measured by hand).

**Killed** (verified on the hand-mutated tree): the pair test's successor read
`line.get(i + 1)` — `+`→`*` compares a byte with *itself*, so every *lone* `&`
(a background, a `&>` redirect) and every lone `|` (a pipe stage) becomes an
operator — and each conjunct of the scan's top-level test, where `&&`→`||`
loosens exactly one state (a double quote, a single quote, a backtick). Pins:
`cond/boundary/body/tests.rs::a_lone_ampersand_or_pipe_in_a_scanned_region_is_data`
and `an_operator_inside_a_quote_or_substitution_is_data`.
**Rule for this shape:** an operator test that reads a successor byte must be
pinned at the *lone* byte — passing on a real `&&` says nothing about a scan
that never reads the successor.

A sweep residual that outlives the new pins is usually pre-existing code, not
the new module: the sites left outside the touched files were
`cond/boundary/gate.rs` (`b == b'\n'` → `!=`, the region rule consulted at
every byte) and `scan/heredoc/ops.rs` (`while i < next` → `<=`, one `advance`
past the delimiter word) — tracked as task #431 with the probes that failed to
kill them (CATCHING_MUTANTS rule 23 covers false kills from probes leaked into
the crate root). The gate.rs site is resolved (entry:
 "A guard duplicated inside the callee is an equivalent mutant"); the ops.rs
 residual is resolved too — task #513 ends the inner walk through the range's
 own `is_empty`, so the `while i < next` site is gone (entry:
 "The `scan/heredoc/ops.rs` walker … seven families resolved").

**Rule:** a `+ 1` identity is never accepted on a program-level reachability
argument: pin the helper with the very text the program rejects
(CATCHING_MUTANTS rule 19). A "±1 offset is equivalent" claim must name the
byte the offset lands on and prove the scan treats it identically — item 3
named the wrong byte, so the bound has a kill now and the rule has no survivor
left.

Not an equivalence but dead code: the old `regions()` ended with
`.filter(|&(start, _)| start < line.len())` and a doc claim that the filter
keeps a statement's bodies fully opaque. It never dropped anything *then* —
`body_regions_full` returned `Err` before it could push a region whose start
was `line.len()` (its `pos = end + 1` reaching the text end made
`next_delimiter` fail), so that filter's `<`→`<=` mutant was unkillable by
construction, and statement opacity is the shared helper's own
`body_start >= line.len()` guard in `scan/heredoc/line.rs`. Deleting the
filter deleted the mutant (the species of
LESSONS: "Re-deriving an already-set flag is dead code with equivalent mutants").
**The dead-code verdict would now go the other way** — with the end-of-file
claim the allocation can push a tail region whose start is at or past
`line.len()` (`pos` one past the text end when the last delimiter line has no
terminating newline), so the filter would no longer be a no-op and its mutant
would be killable; the filter stays deleted, and the reversed-range tail
region is documented in `full.rs` instead.
## A region window and the skip derived from it are one pair — only on the success path

`parse/cond_bodies.rs` anchors both halves of a condition's body extraction at
`line_start_of(line, cond_start)`: the **window** `operator_delims` scans for
the line's operators (their regions are laid out contiguously after the
condition line's newline, in operator order) and the **skip** `operator_count`
computes for the operators that claimed the head of that stream. Prepending
`k` operators to the window prepends `k` regions and raises the skip by
exactly `k`, so the slice `regions[skip .. skip + ops.len()]` is identical for
every anchor: the pair-shift is invariant **on the success path**.

- **The accepted/missed mutants of the anchor** (the `n + 1` of `line_start`,
  `scan/heredoc/line.rs:128`, reached from `parse/cond_bodies.rs` through the
  shared helper; the private copy this record was written against is gone).
  `n + 1` → `n * 1` was accepted on the argument that the newline byte is
never
  part of an operator, so on a line whose head is not `<<` the anchor shift
counts
  the same operators — that argument is **retired**: the shift now also moves
the
  end-of-file claim (task **#364**), and the mutant is killed, by
  `scan/heredoc/opaque/tests.rs::a_window_starting_on_the_claiming_line_blinds_the_terminator_chevron`
  and
`scan/heredoc/line/tests.rs::line_start_anchors_past_the_preceding_newline`
  (re-derived by hand). `n + 1` → `n - 1` is still **killed**, by
  `condition_bodies_of_a_text_starting_with_a_newline` (the same equivalence
only
  for `n ≥ 1`: at `n = 0` it computes `0 - 1` in `usize` — a debug panic
(release
  wraps to `usize::MAX`), emptying the window; verified). The `line_start`
  **literal** mutants `→ 0` and `→ 1` are **not** equivalent — still killed,
but
  no longer by
  `parse/cond_bodies/tests.rs::condition_bodies_window_is_bounded_to_the_conditions_line`
  (it passes under both since #364): the killers are the two pins
  above plus the `cond/` region pins
`a_body_position_region_is_the_bodys_own_data`,
  `block_regions_split_on_their_earliest_operator`,
  `region_bytes_never_fold_into_the_callers_state` and
  `gate_end_skips_the_gated_and_list_to_its_separator`. The `b == b'\n'` →
  `b != b'\n'` mutant (the newline search now inside `line_start`'s
`rposition`,
  `scan/heredoc/line.rs:127`) is likewise **not** equivalent: killed by
  `condition_bodies_of_an_incomplete_line_stream_take_the_empty_tail`
(verified —
  the claim, not the old `found == 0` fallback, is what the pin asserts) and
  `condition_bodies_skip_the_regions_claimed_before_them`
  (`condition_bodies_skip_is_exact_when_a_tail_region_is_present` pins the
same
  `skip` with a tail region in the list, so the pair stays exact).
  `condition_bodies_claim_the_mid_line_region_of_a_multi_line_condition` pins
the
  non-trivial anchor (operator mid-line in a multi-line condition, the shape
bash
  rejects with a syntax error) and the exact region it claims
(`cat <<A; echo x` +
  `Z`, bytes 18..36).
- **The missing-delimiter path is anchor-invariant again, because it is a
claim
  like any other.** `body_regions_full` (`scan/heredoc/full.rs`) is **one
entry
  per operator**, and since task **#364** no path empties the list: the
*first*
  operator of the window's line whose delimiter line never arrived claims the
rest
  of the stream (the old `found == 0` exception is gone; only a line with no
  readable operator yields nothing). Widening the window to an
  earlier line makes *that* line's unterminated heredoc the window's first
  operator, and it now arrives with its claim, so the anchor's observable half
is
  no longer narrower than the pair rule suggests — the pair-shift invariance
holds
  on every path, and the heading's "only on the success path" is the retired
  history of the exception arm.
- **Scope an equivalence claim to the path it argues about** — a shift that is
  invisible once the regions are consumed is visible on the path that refuses
to
  consume them. A blanket "a window starting before, at, or after the newline
  counts the same operators" is exactly the over-claim this entry forbids. And
  never record a mutant as unkillable from a loaded run: measure it quietly
(no
  parallel load, the suite twice) first — a `-j4` mutation run reports the
  equivalent anchor mutant *caught*, which is load flakiness — and write down
  which tests kill the ones that are killed.

**A region is a byte range; a region whose structure line is missing carries only its own bytes.**
Allocation hands out **byte ranges**, and every consumer rebuilds a
**command line** from bytes (`cond/part.rs::reconstruct` =
`cmd + "\n" + bodies`, and `parse/part_text.rs` for an arm body). A region
`(body_start, delimiter_line_end)` stands for a complete heredoc only because
its last line *is* the delimiter line, and a region whose delimiter line never
arrived is the end-of-file one — which task **#364 accepted**: the body is the
range the claim covers, the command runs at rc 0, and the parse layer prints
its end-of-file warning. The synthesis of the missing delimiter line retired
with the rejection: `contents()` copies each region's own text verbatim, so
the rebuild is a text the parse layer can still decide for and warn from —
exactly once, per operator the parse layer decides for, on the **execution**
path only. Synthesis existed solely because a parse layer rejected the shape;
when the decision moved, the `found == 0` exception arm retired with it.

* A region's bytes are **whole lines**, except the last region's. The bodies
are
  **concatenated** into one text and a `-c` script may end mid-line, leaving
its
  last delimiter line unterminated: an unclosed region glues the next body's
first
  byte onto its delimiter line (`…\nT` + `E\n` = `TE\n`, which terminates
nothing —
  the arm then re-parses its own `<<T` bodyless). So close every region that
is
  followed by another one; leave the last region byte-exact, which is what the
  exact-bytes pins (`condition_bodies_extracted_from_block_text`) keep green.
* `found == 0` **no longer keeps a refusal**: the exception arm retired with
task
  **#364** — the first operator whose delimiter line never arrived is claimed
by
  the same tail-claim rule as the operators behind it, and the parse layer
accepts
  the claim with its warning. The
  `condition_bodies_of_an_incomplete_line_stream_take_the_empty_tail` /
  `a_heredoc_behind_an_ampersand_reports_a_missing_body` families now pin
bash's
  warn-and-run parity as measured (the second test's name is historical: it
  asserts warnings and rc 0).
* **One entry per operator** is what keeps the pair rule above alive: the
  rest-of-stream claim and the empty regions behind it are entries of their
own,
  so the window's `skip`/`take` arithmetic stays exact in
  `segment/line/flush.rs::flush_line`, `segment/block/keyword.rs` and
  `parse/cond_bodies.rs`. The tail claim's `resume` is the **text end**: the
bytes
  it claims are body data, so the scan must not resume inside them
  (`cat <<T; cat <<E` + `bodyT`/`T`/`extra` prints `extra` — it is a body, not
a
  command).
* An extension-mode span grows with the tail claim (`keyword_block`'s
  `end = end.max(e)`), so a closing keyword written in the swallowed lines
becomes
  body data: `if true; then`/`cat <<T`/`T`/`cat <<E`/`fi` never closes. bash
  consumes the same lines as body data and stops at a syntax error (rc 2),
fdshell
  at the block parser's `is missing its closing 'fi'` (rc 1) — pinned as the
  accepted divergence
  `tests/heredoc.rs::a_multi_line_block_with_a_tail_claim_past_the_closer_is_a_parse_error`.

Pins: `scan/heredoc/full/tests.rs::contents_keeps_the_regions_own_text`,
`…_closes_a_region_that_ends_mid_line`, `…_of_a_spent_stream_is_empty`,
`…_rebuild_stays_an_end_of_file_shape` (the region's-own-text property, so the
parse layer keeps the decision),
`scan/heredoc/line/tests.rs::line_bodies_of_a_partial_stream_keep_the_complete_regions`,
`tests/heredoc.rs::single_line_block_body_heredoc_of_an_incomplete_line_stream_prints_the_complete_arm`,
and the residual rows in
`a_line_whose_first_heredoc_is_unterminated_claims_the_stream`.
## A catch-all short-flag parser must be the last arm of the builtin that owns it

`set` used to claim several flag-shaped words before its short-flag word was
treated as a cluster: `--`, `-o`/`+o`, `-x`/`+x`, `-F` (the fd list) and
`--stdout-capture-limit`. Task #142 turned the single 2-byte `-c`/`+c` mapping
into a cluster parser (`set_short.rs::word_items`) that accepts **any**
sign-shaped word, so it has to run after every one of those arms: `F` is not
one of the cluster's bytes and `--stdout-capture-limit` is a long sign-shaped
word, so moving the cluster above them silently converts two working fdshell
forms into `set: unknown option '-F'` / `set: unknown option
'--stdout-capture-limit'`. Nothing in the cluster parser changes — the defect is
pure arm order. Task #249 replaced the arms with the word walk
(`set_scan.rs`), which keeps the same ordering one level up: the two fdshell
extension words are claimed **before** the byte loop
(`set_scan/word.rs::own_form`), so `-F` at word 0 is the fd list and `-F`
anywhere else is the unknown-byte error. Plain flag tests (`set -e`, `set -eu`)
stay green under it, so the only pins are the flag-shaped ones:
`intercept/tests.rs::try_intercept_set_cluster_keeps_the_flag_shaped_arms_first`
(pins `-F`, `--stdout-capture-limit` and the `-eF` cluster error),
`set_scan/tests.rs::first_word_forms_are_claimed_only_at_word_zero` and the
pre-existing `tests/set_cmd.rs::set_dash_f_lists_fd_variables` and the
`--stdout-capture-limit` tests. Rule: when a parser grows into a catch-all
over a shape, re-audit every arm that already claimed a member of that shape.

## A slice-range `get` is `Some(empty)` at the length, so write the length guard as a filter

Scanning the bytes after the sign looks like the `ulimit_cmd/parse.rs:38`
precedent: `bytes.get(1..).unwrap_or(&[])` behind a `len() >= 2` guard. That
guard makes the `None` arm **unreachable** (`get(1..)` on a slice of length ≥
1 is `Some(&[])` when `1 == len`, never `None`), and an unreachable arm is an
unkillable equivalent mutant to be recorded, not tested around. Expressing the
same guard as a filter on the slice —
`let Some(flags) = bytes.get(1..).filter(|flags| !flags.is_empty()) else { return Ok(None) }`
— has no dead arm: the lone `-`/`+` word (length 1) takes the `else`, so the
arm is reachable and killable, pinned by
`set_short/tests.rs::signless_empty_and_lone_sign_words_carry_no_flag` and
`intercept/tests.rs::try_intercept_set_handles_every_form` (the
`filter` → `is_empty()` mutant flips exactly those words into empty clusters).
Rule: a `get(range)` whose `None` case is excluded by a length guard above it
is dead code in disguise — fold the guard into the `Option` (filter) so the
fall-through arm is real.

## Apply cluster flags one by one: a mask sum is the disjoint-`|` trap, and `+` is a bug

The cluster's bits go into a `Vec<u32>` in word order and each is applied by
its own `options::set()` call (`set_short.rs::apply_bit`). Folding them
into one mask with `|` recreates the disjoint-flag equivalence source of the
`|`→`^` entries above, and folding with `+` is not merely unkillable but
**wrong**: the bits are powers of two, so a repeated byte carries into its
neighbour — `ERREXIT + ERREXIT` = `512 + 512` = `1024` = `NOUNSET`, i.e.
`set -ee` would enable nounset (bash: errexit twice, nothing else). Keeping
the bytes as repeated entries in a vector makes the duplicate free and
idempotent by construction; `set -ee` is pinned at both levels
(`set_short/tests.rs::duplicate_flag_bytes_stay_repeated`,
`tests/set_opts.rs::cluster_duplicate_flag_is_idempotent`), so a `+` fold
fails a test and a `|` fold has no mutant to record. Rule: for a list of
disjoint flags, accumulate a *list* and apply per item; never build a mask by
arithmetic.

## The shell must not consume bytes a builtin owns: `%%` is printf's, not the shell's

`arms::percent` had a dedicated arm for a following `%`: it pushed one `%` and
**consumed the second**, a shell-level escape bash does not have. The argv
that reached `printf` was therefore `%` where bash passes `%%`, and a trailing
`%` is POSIX's *missing format character*: `printf '%%'` ended at rc 1,
`printf 'a%%b'` printed `a`, `echo '%%'` printed `%`. The arm is gone
(`substitute/percent.rs`): `%%` is two ordinary literal bytes and the `printf`
builtin (`child/printf/render_loop.rs:41-44`) interprets its own escape, which
is the only semantics that can match bash — a shell collapse and bash-parity
output are mutually exclusive.

* The `%` arm consumes **exactly the trigger byte** for a non-name `%`, so
  `arg.rs`'s `realign` keeps the quote mask 1:1 for it. Pin the mask, not just
  the text:
`substitute/tests.rs::percent_double_percent_keeps_the_quote_mask`.
* The literal-`%` escape is the POSIX #4.1 pair **outside** quotes
  (`\%s` → `%s`, pinned by `percent_escaped_percent_with_bound_fd_is_literal`
  and `tests/quotes.rs::percent_bytes_are_data_in_a_span`). The open decision
is
  closed: the `%` arm fires only on an **unquoted** trigger byte
  (`b'%' if !quoted` in `substitute/arg/arms.rs::dispatch`), so a quoted
  `%name` is an ordinary byte exactly as bash: with fd `s` bound
  `printf '%%s' x` prints `%s` at rc 0 and `printf "%s\n" hi` prints `hi` —
  pinned by `tests/printf.rs::printf_double_percent_with_bound_fd_name`
  and the quote-table rows in `tests/quotes.rs`. The two gate levels stay
   distinct: the **word-level** raw-text gate
`substitute/surface.rs::has_trigger`
  must never read the mask (a masked-out trigger byte still enters the
  pipeline — `"$(echo ls)"` must expand), while the **arm-level** gate reads
  the mask bit; on the redirect-target surface the whole arm is off
  (task #371), decided once at the surface's entry point and threaded to the
  arm as data.
* The `%` arm records expansion bytes **only when it substituted** (task
  #252): the literal fallback — a plain `%`, an unbound `%name`, an unbound
  `%?` — records nothing, so an unbound `%name` never splits on IFS. Bash has
  no `%` namespace and keeps the word whole (`IFS=b; set -- a%%b; printf
  "[%s]" "$1"` → `[a%%b]`, measured bash 5.3.20); the splitter cuts only what
  an expansion produced (LESSONS: "Field splitting is an expansion-only
  rule"). Pinned by `unbound_percent_fd_marks_no_expansion` and
  `percent_arm_records_only_a_substitution_in_a_mixed_word` (per-arm
  granularity: the bound `%v` digits split, the literal fallback's bytes do
  not) and the `tests/wordsplit.rs` rows
  `unbound_percent_word_with_ifs_byte_stays_whole`,
  `unbound_percent_name_with_ifs_byte_stays_whole` and
  `double_percent_word_with_ifs_byte_stays_whole`.
* An undocumented "feature" pinned only by a unit test is a divergence to fix,
  not a contract to preserve: `percent_double_percent_is_literal` asserted the
  collapse (`a%%b` → `a%b`) and nothing in the README ever documented it.
  Measure against bash first, then re-pin the test
  (`percent_double_percent_stays_literal`), exactly as tasks #107/#109/#141
did.

## e2e tests that assert `rc == errno` must *retry* the load-dependent errnos, never skip them

The shape that reveals the class: the **unmutated baseline** of
`cargo mutants -j4` aborts on a `rc == errno` pin
(`verity::double_enable_is_eexist`), and the immediate re-run is green. The
mechanism is the exit-code channel itself: `handle_builtin_error` returns
`Ok(e.errno())` for a syscall failure, so a kernel/fd transient reaches the
test *as the exit code*, and the suite pins exit codes (`17` EEXIST, `61`
ENODATA, `1`, `42`). Under `cargo mutants -j4` — hundreds of concurrent test
processes doing kernel work — the work `FS_IOC_ENABLE_VERITY` does is exactly
the work that fails transiently: Merkle-tree build + fs transaction (kernel
allocations, btrfs metadata reservations → `ENOMEM`/`ENOSPC`/`EIO`/`EBUSY`),
`openat2` racing the system-wide fd table (`ENFILE`), fork/exec of the tiny
child under memory pressure (`EAGAIN`), a concurrently rebuilt target binary
(`ETXTBSY`).

Rules:

- Classify the transient set **in the shared helper** and retry it with a
bounded budget (`tests/verity.rs`: `TRANSIENT` + `run`'s 9 attempts, 8 × 10 ms
sleeps), never *skip* it. A skip that swallows transient errnos hides the
pressure, and it corrupts the gate's accounting: a mutant "caught" by a test
that retries past its failure is a false kill (the flaky-test entry).
- Keep the graceful-skip set exact: only `ENOTTY`/`EOPNOTSUPP` (fs lacks
fs-verity) skip. A transient is retried, a non-transient rc is a hard failure.
No pinned rc (17, 61, 1, 42, …) is in the transient set, so no pin can be
masked by a retry.
- Absorb spawn failures as well: `Command::output()` reports fork
`EAGAIN`/`ETXTBSY` as an `io::Error`, never as an rc, so a
`.output().unwrap()` in a helper is itself a flake.
- Retrying a *failed* enable is safe for exactly this set: the kernel sets the
verity flag only in its final success step, so a transient failure leaves the
file non-verity and the repeat re-runs the identical first-enable path — which
is why `EEXIST` must stay out of the set (a half-enabled file must stay
visible).
- Give `--enable` a script **of its own**, never a composite
`--enable; <query>`: `;` is a sequence, not a stop (the script's rc is the
*last* command's rc), so a composite hides a step-level transient — a
transient at the enable step leaves the file non-verity, the query step prints
`enabled=no`, the composite reports rc 0, and `run`'s retry then re-runs the
whole script against an inode the first attempt already enabled (`--enable` →
`EEXIST`, and `;` swallows that too), so the hard failure names no errno at
all (`stage 1 stdout="enabled=no"`). One idempotent step per `run()`:
enable-only, then query-only (`verify_then_exec` stage 1).
- Name the errno in the helper's output (`transient rc …, retrying`,
`enable failed: rc=… stderr=…`) and hand the last output back to the assertion
when the budget is exhausted: a real gate failure then identifies the errno,
and the set grows by one constant.
- **Verify with fault injection, not with load.** A wrapper at the suite's
`CARGO_BIN_EXE_fdshell` path that fails 1-of-N invocations with a chosen rc
(and an interpreter symlink deleted/recreated for the spawn-failure class)
reproduces the whole class deterministically: injected
`EAGAIN`/`ENFILE`/`ENOSPC` → suite green with visible retries; injected
`EINVAL` (22) → suite fails hard; injected `ENOTTY` on the **enable-bearing**
invocations → graceful skip. An *invocation-level* injector cannot show that
skip as "suite green": forced on every invocation it also breaks the tests
that never enable (`query_non_verity`, `error_paths`, `dump_non_verity`,
`dump_error_paths`), which legitimately fail — a verity-less host is a
*step*-level fault (the ioctl), not an invocation-level one. A step-level
injector (run the real enable, then exit with a transient rc) is the only way
to prove the composite-script rule. A load loop alone is worth less: it is
rare enough to hide behind other flaky tests.

## A positional parameter is a parameter, not a variable name
`${1}` used to be the variable named `1` because only the bare `$` path had a
digit scanner, so every braced arm (plain, pattern, colon) read
`strings`/`environ` and a positional expanded to empty — and under `set -u` it
bailed `1: unbound variable` for a parameter that *is* set. The fix is one
`positional_value` shared by both paths, reached from the braced side through
the same lookup that owns the nounset rule (the existing
"unset-parameter rule is one rule shared by all four arms"), so the four
families agree by construction. Two corollaries: the **write** arm must refuse
exactly the same names (`:=` cannot store a positional — the write would be
unobservable, because the read path now prefers the positional), and the rule
reaches the operator families only if the lookup, not the arm, does the
resolving. Discriminating measurements matter: bash's `${1#a}` → `[]` is the
coincidence fdshell already produced (pattern `a` strips the whole value `a`,
and the unset name `1` expanded to the same empty string), while `${1#c}` →
`a` is the row that distinguishes the parameter from the unset name
(LESSONS: "verify bash's real output before pinning a test").

A parameter name is **exclusive**: a digit run must be answered by the
positional and never fall through to the variable lookup, because the
inherited environment can supply the very same text as a variable name
(`env 4=x`). `positional_value` reports an out-of-range index as unset, so the
plain fall-through re-enters `var_value` and expands `${4}` to `x` while the
bare `$4` stays empty — the two paths drift, and `:=` refuses to write a name
the read arm still reads. Measuring the fix therefore needs an environment
that *contains* the digit name (`env 4=x bash -c …`): a plan's ground-truth
table measured in a clean environment cannot see the fall-through at all. Keep
the exclusivity in the lookup (`is_digit_run` →
`return positional_value(..)`), not in the arm.

The write arm's "unobservable write" rationale covers the plain names only. An
indirect **target** used to keep the plain lookup (the accepted D4 divergence),
so `${!p:=q}` with `p=1` read nothing and the refusal was rc 1
`1: cannot assign in this way` where bash prints `[a]` at rc 0. Task #260
**closed** that face: the target resolves through the parameter layer like every
other name, so `${!p:=q}` with `p=1` prints `[a]` at rc 0, `p="#"` prints `[0]`,
and a target that is neither a parameter name nor a valid variable name bails
`{target}: invalid variable name` on the read, colon and write faces alike
(`p="a b"`). The guard's justification survives for the **target** it now
resolves: a parameter has no slot, so `p="@"` and `p="-"` still refuse at rc 1
(`@: cannot assign in this way` / `-: …`, where bash answers `@: invalid
variable name` and `[hBc]`) — "a parameter has no slot", never "the read path
prefers the positional". Document the face with its own bullet and pin
(`tests/unset_expand.rs::indirect_target_naming_a_parameter_resolves`).

## Special parameters render values, so the shared lookup returns owned `ShortCStr`s
`${#}`, `${?}`, `${$}` and `${@}` are counts, statuses, pids and a join — none
of them is a borrow of the state, so the braced lookup cannot return
`&ShortCStr` any more; it returns owned `ShortCStr`s (STYLE §6.3: `clone` is
documented as very cheap) and every call site owns its value for the length of
its statement. Keep the nounset flag a **parameter** of the lookup rather than
reading `options` inside it: the exemption is family policy (the colon family
is exempt), and a lookup that reads the flag itself silently nounset-checks
the family that must not be checked. `colon::assign` is the one site where the
ownership matters for borrows: the shared borrow must end at its block before
the `set_var` re-borrow, with the value and the target crossing as owned
values (existing "shadowing a Ref guard does not drop it" rule).

## A digit run that overflows keeps the pinned `TooLarge` bail
Sharing `positional_value` between the two paths makes the braced
`${99999999999999999999}` hit the `usize` parse, and the tempting bash parity
(fall through to a variable lookup, expanding to empty at rc 0) would break
`tests/herestring.rs::here_string_expansion_failure_is_reported`, which pins
the bare path's rc-1 `TooLarge`. Keeping the bail makes the braced form rc 1
where bash is rc 0 — an accepted divergence with a README bullet and a unit
pin, chosen over a per-path parse so one index map stays honest. Rule: when
two paths share a helper, audit what each path's pinned rc is *before* moving
the shared logic, and prefer the documented divergence over duplicating the
parse.

## The pipeline-pipe test is the tokenizer's pipe token — unquoted, unescaped, not `>|`-absorbed; the arith region stays opaque to the byte scan
The leading-redirect-operator class of the byte/token `<<`-count divergence
(task #185) left four shape classes. The byte count is
`scan::heredoc::operator_count(line, 0, len)`, the token count
`parse::heredoc::operator_count(line, &tokens)`; the measured rows,
byte/token:

`\| <<EOF`, `x\| <<EOF`, `echo x\| <<EOF` → 1/1; `"|" <<EOF`, `'|' <<EOF` →
1/1; `>> << <<EOF`, `cat <<- <<EOF` → 2/2; `cat << <x`, `cat << &x`,
`cat << %x` → 1/1; `cat <<- <<EOF ; cat <<B`, `>> << <<EOF && cat <<B` → 3/3;
`cat <<A ; cat <<- <<X ; cat <<B` → 4/4; `if true; then cat <<- <<X; fi` →
2/2; `\n<<EOF`, `\n<<EOF <<B` → 1/1, 2/2; `((1<<2))`, `echo $((1<<2))`,
`x=$(cat <<EOF … )` → 0/0; and the two pinned exceptions `(( <<EOF`, `(( 1
<<EOF`, `(( x <<EOF`, `(( 1 << 2 ))` → 0/1 and `(( 1 << 2 )) && cat <<B` →
1/2.

Four rules came out of them:

- **The pipeline-pipe test is a property of the bytes, never of a neighbouring token text.**
`parse/redirect/clobber/pipe.rs::pipeline_pipe(line, k)` is the ONE predicate:
the `|` at `k` is the tokenizer's pipe token iff it sits outside every quote
span (`quote_mask`), is not the tail of an unquoted `\X` pair
(`clobber_word`'s escape walk, started at the shared `word_start`, must land
exactly on `k` — `x\|` is one word), and is not absorbed into a `>`-terminated
word (`clobber_pipe`). `scan/heredoc/ops/pipe.rs::precedes_pipe` is its only
byte reader; the escaped-pipe shapes were exactly its missing mask/pair walk.
- **The token side has the same trap, in the other direction.** `is_operator`
tested the preceding token's *text* (`p.eq_bytes(b"|")`), and quote removal
makes `"|"`, `'|'` and `\|` word tokens whose text *is* `|` — measured byte 1
/ token **0**. The test is
`parse/redirect::pipe_token_span(line, start, end)`: a pipe token's span is
exactly one `|` byte. The **pipeline split** reads the same predicate
(`parse.rs`'s "this line has a pipe" and `parse/pipeline.rs`'s stage boundary)
and `alias_expand::command_positions` too, because splitting a line at a `|`
is the same structural decision as counting an operator after one:
`echo "|" <<EOF` is one command (rc 0, prints `|`, bash-equal), not a pipeline
whose second stage's command word is `<<EOF`. Two `|`-text readers were
deliberately left out of that migration (`parse/case_clause/patterns.rs`'s
pattern separator — measured `case '|' in "|") echo hit;; esac`: fdshell rc 1
`case: empty pattern`, bash rc 0 `hit`; `parse/group_block.rs`'s trailing-word
test — measured `{ true } "|" out`: fdshell rc 1 `expected ';' before '}'`,
bash rc 2): message/pattern family only, nothing feeds the heredoc counts.
**Both readers landed**, so no token layer reads `|` text any more:
`parse/case_clause/patterns.rs::collect_patterns` threads `line` out of the
`ScriptText` (the `as_bytes().change_context` idiom every block builder uses)
and `parse/group_block/tail.rs::redirects` (the site task #354 split out of
`parse/group_block.rs`) both call `pipe_token_span`. The review check is
`grep 'eq_bytes(b"|")' safe/fdshell/src`: the only hit is
`scan/heredoc/op.rs`, the byte-level reader of a raw byte run with its own
`span_quoted` gate, which owns its rule. Task #336's `span_word` gate had
already removed the rc divergence of the two measurements above — today
`case '|' in "|") echo hit;; esac` is rc 0 `hit` (bash-equal) and
`{ true } "|" out` is rc 1 `expected ';' before '}'` vs bash rc 2 (message
family; with the terminator, `{ true; } "|" out` reports the tail's own
`group: unexpected word after '}'`). The migration is behavior-preserving by
the token invariant: `tok.span_word(b"|")` ⇔ `pipe_token_span`, because a
span-gated token has span ≤ text, so its span is one byte and that byte is the
raw `|`, while a quoted `"|"` / `'|'` (span 3, text 1) and an escaped `\|`
(the pair stays in the text, `parse/token/escape.rs`) fail both gates. Pinned
by task #336's rows of `parse/case_clause/tests.rs` and
`parse/group_block/tail/tests.rs` plus #346's `case '|' in "|")`,
`case x in "|")`, `case x in \|)` and group rows.
- **The third `|`-text reader is `scan/heredoc/op.rs`, and it owns its rule**
(task #347). `invalid_delimiter`'s `;`/`|` arms read the operand's **text**,
gated on `mask::quoted_at(mask, 0)` — the mask every caller already owns; the
raw-span flag (`parse/heredoc/operator_at.rs` passes
`word_quoted(word, start, end)`) is the **empty** arm's input alone since task
#530. For a word whose text is the **one-byte** separator that span test *is*
the quote-mask decision the task asked for: span longer than text ⇔ the span
carries a quote byte ⇔ `mask::quoted_at(mask, 0)`, and the span form is the
canonical separator gate (`parse/token_word.rs::Token::span_word`). Escape
spellings reach **neither** arm: `\;` / `\|` keep the pair in the token text,
so their text is never `;`/`|`. The four headline rows of the report —
`cat <<"|"`, `<<'|'`, `<<"|x"`, `<<"|EOF"` (plus `<<";"`, `<< ";"`), each with
its delimiter line, **empty body** — measure rc 0 and silent, bash-equal:
`tests/heredoc.rs::a_quoted_separator_delimiter_with_an_empty_body_is_parity`
(the with-body shape is #336's `a_quoted_delimiter_may_be_a_separator_word`;
the report's rc-1 numbers were measured before #336's gate). The path-redirect
callers pass `span_quoted=false` because that flag is the **empty** arm's
input alone (task #530): the separator arms read the mask themselves, so
`echo x > ";"` is the file name at rc 0 — bash parity, #475 closed — while
`> ""` keeps its documented parse error. The arms' gating is pinned by
`scan/heredoc/op/tests.rs::invalid_delimiter_gates_operator_bytes_on_the_quote_mask`,
the path families' answers by
`parse/redirect/tests.rs::a_quoted_separator_operand_is_a_path_and_the_unquoted_one_is_not`.
- **A byte walk over a delimiter word consumes `\X` pairs whole** (task #347,
closing #349's scope). The tokenizer keeps the pair in the word text
(`parse/token/escape.rs::read_escape`), so
`scan/heredoc/lines/word.rs::word_span` that steps over the `\` alone ends the
word at the separator byte **behind** it (`token_word_end`'s set: ` `, tab,
`;`, `|`, `)`) and the region layer delimits on the truncated word while the
parse layer compares the **folded** word — the signature is the false
`missing terminating delimiter line 'a b'` for `cat <<a\ b` + body + `a b` (rc
1, bash rc 0, delimiter `a b`). Twin rules: `read_escape`, and
`pipeline_pipe`'s escape walk (the word walk must land exactly on the `|` byte
— `x\|` is one word); the general form is
"byte-level and token-level counts must agree". The pair is clipped at the
window end (`min(to)`): a `\` at the physical line's end stays a lone byte
(`fold_quotes` keeps the backslash, so the delimiter is the literal `a\`), and
the `\`+newline continuation join is decided by task **#489** and
**landed in the folding machine with task #555** — the arm in
`bytes/fold/raw.rs::fold_impl`, gated on `!single` (POSIX §2.2.3), and the
mask-blind twin in `bytes/fold.rs::fold_mask` (the single-quote-encoding
reason); the clip at the window end stands. Pins:
`scan/heredoc/tests.rs::skip_escaped_delimiter_word_is_one_word`,
`scan/heredoc/tests.rs::delimiter_span_clips_a_trailing_escape_pair_to_the_window`,
`parse/heredoc/tests.rs::escaped_delimiter_words_fold_the_same_at_both_levels`
(the byte layer's `Operator`s fold to the token layer's),
`tests/heredoc.rs::an_escaped_delimiter_word_is_one_word_at_both_levels`
(every row bash-measured: the `<<-` form, the io-number form, two operators on
one line, the escaped-tab word, and `X=v; cat <<a\ b` + `$X` + `a b`, whose
folded pair quotes the body), and the flipped #349 pin
`tests/heredoc.rs::chevron_terminator_known_divergences`. When #555 landed the
arm, its pinned test moved to **bash's values**: the rows whose joined word
matches a line are now silent in both shells, and the word-text rows name the
joined word. What stays pinned as measured is what the fold cannot decide
alone: `cat <<a\ ` + `a ` (bash is **silent** — its word `a ` matches the
terminator line — while fdshell's word is `aa`, the escaped trailing space
having vanished from the word text before the fold; owner: the pass that drops
a trailing space before a newline, not the fold) and the no-newline script
`cat <<a\` + `a\` (bash's trailing lone `\` escapes nothing and keeps its
backslash — word `aa\` — where fdshell's word text ends in a `\`+newline pair
the arm drops, answering `aa`), both running at rc 0 in both shells (**#364**
narrowed the family to the word text and the warning's absence) in
`tests/heredoc.rs::an_escaped_delimiter_word_at_the_line_end_keeps_its_owners`;
the EOF-starved delimiter rows (**#275** / **#429**) these tests used to pin
are parity now.
- **A region's first body/delimiter line is data for the deferral rule too.**
The line-opening-`&` deferral (`segment/bg.rs::async_ahead`, the #326/#333
family) read the **next** physical line's raw bytes *before* the flush
computed this line's region claims, so it swallowed the region the current
line's operator owns whenever that next line was the region's body or
delimiter line. **#468** landed the gate at the deferral decisions (the
newline arm of `segment.rs` and the comment arm of `segment/line.rs` ask the
**one** definition of an opaque body — `scan::heredoc::skip` for the physical
line — and the deferral survives only when it answers `None`): a line that
claims a region ends itself with the region attached, the `&` line below it is
region data, bash never sees an operator there, and the gate needs kills on
both answers. The delimiter-word family (`cat <<"&x"`, `<<'&x'`, `<<\&x`, `<<
"&x"`, `<<-"&x"`, `<<"&&"`, `<<"& x"`) and the `&`-body rows (`cat <<EOF` +
`&x` + `EOF` prints `&x` rc 0, `wc -c <<EOF` + `&x` + `EOF` says `3` rc 0) are pinned at bash's values — silent, no command report, no end-of-file warning (the swallowed-delimiter shape of task **#364** is gone for them: the delimiter line arrives on the claim) — in `tests/heredoc.rs::a_heredoc_delimiter_word_below_a_line_opening_ampersand_keeps_its_owner_468`, with the two answers pinned at segment granularity in `segment/bg/tests.rs::a_line_opening_with_ampersand_defers_the_flush_above_it`. The deferral keeps its documented shapes for lines that claim nothing (POSIX_COMPATIBILITY "Line deferral").
- **the byte scan's word-break test is the tokenizer's separator arm byte-wise**
(the helper was `is_token_byte`; task #345 folded its byte set into the
word-break / run-start arms of `scan/heredoc/ops.rs::opens_word`):
`token/step.rs` emits a `;` token for `\n` and `)` and nothing for ` `/`\t`,
so a newline-leading run *has* a preceding token (1/1). The space/tab-leading
rows are **task #345's** change: every word break *and the run start* open the
operator, so ` <<EOF`, `\t<<EOF`, `\n<<EOF` count **1/1** and their statements
are redirections-only commands. Pinned as measured: `\n<<EOF` + body and
`true &&\n<<B` + body print nothing at rc 0 and run no `body`/`EOF` command
(`tests/redirect.rs::a_heredoc_only_statement_is_a_redirect_only_statement`).
The whitespace-leading rows remain the kill pins of this byte set (the #185
rule above), and
`ops/tests.rs::word_break_bytes_and_the_run_start_open_the_operator` is the
row list.
- **The count is a shape count; the region scan keeps its `None`.**
`operator_count` counts *sites* (`scan/heredoc/ops.rs::sites`), the delimiter
gate stayed in `operator_delims`, and the split is allocation-neutral by the
window-subset invariant named in `regions.rs`: every counting window is a
sub-window of the physical line's window, and a line with an unreadable
delimiter yields an empty region list, so
`skip(…).take(n)`/`take_bodies`/`claimed_regions` take nothing, which is the
pinned behavior on every class-3 pin
(`heredoc_invalid_delimiter_keeps_the_parse_errors`,
`scan/heredoc/ops/tests.rs::count_counts_sites_delims_keeps_none`).
Consequence: `semi_terminated_regions`' empty-`ops` guard is **live** now (an
unclosed `((` hides the operator from the line window while the run window
counts it — `(( x ; cat <<B; fi`), pinned in
`scan/heredoc/tests.rs::semi_terminated_regions_guard_is_live`. The inverse
pair is recorded too: `precedes_pipe`'s final `false` (a run whose every byte
before the `|` is whitespace) has **0 coverage hits** and is unreachable by
construction — its call site is gated on `preceded`, and a preceding token
byte is exactly a non-whitespace byte in front of the operator, so the walk
always finds one first. LESSONS pattern: keep the underflow-safe guard, record
the unreachability, do not chase the coverage.

**Two rules must NOT be aligned, and the measurements that prove it.** The
byte scan treats `$( … )` and `(( … ))` as opaque regions
(`ScanState::advance` consumes `((`/`$(` as one unit; `operator_delims`'
`bare` gate requires `paren_depth == 0`). (1)
`x=$(cat <<EOF\nbody\nEOF\n); echo "$x"`, `echo "$(cat <<EOF\nb\nEOF\n)"` and
`cat <<A\n$(echo x <<Q\nq\nQ)\nA` are rc 0 **only because** the outer byte
scan ignores the `<<` inside the substitution; taking the gate away makes the
outer scan claim and blank those body lines. (2) Counting the arithmetic `<<`
is worse than a divergence: `(( 1 << 2 )) && cat <<B` + body is rc 0 `body`
(bash-equal), and if the byte scan counted that `<<`, `operator_delims` would
read `2` as its delimiter, `body_spans` would find no `2` line, and the line's
first operator would end in the end-of-file claim of task **#364** — `cat <<B`
behind it would get an empty body and the script would run with a stray
warning where bash prints `body`. So the `((`-leading pairs are pinned as the
accepted byte≠token exception
(`parse/heredoc/tests.rs::arith_region_count_divergence_is_pinned`,
`scan/heredoc/ops/tests.rs::arithmetic_and_substitution_regions_are_opaque`),
and the token layer's count is unobservable because `((expr))` with trailing
words is intercepted in `parse/arith_cmd` before any heredoc allocation.
`((1<<2))`/`echo $((1<<2))` agree at 0/0 through `io::word_start` (a digit run
glued to a longer word is no io-prefix), not through the paren gate — do not
credit the gate for them.

Rule: mirror the tokenizer on both sides with **one** predicate per structural
question (pipe byte, pipe token, token byte, operator site), and check what a
"count agreement" would do to the *region stream* before aligning a byte scan
with a token count: the byte scan's job is the region stream, and an opaque
substitution/arith region is a feature it owns. All pinned in
`safe/fdshell/tests/heredoc.rs` (bash 5.3.9, stdin `/dev/null`):
`echo x\| <<EOF` + body is **rc 0 `x|`**, `echo \| <<EOF` rc 0 `\|`, `echo
"|"`/`echo '|'` rc 0 `|` (bash-equal); the `(( …` rows, every class-3 row,
`echo "a>"| <<EOF` + body and `x\n<<EOF` + body keep their pinned rc and
messages; the "heredoc with no command word" family (bash rc 0) stays task
#345's.

**Mutation residuals of this fix.** The `i + 2 + usize::from(dash)` form of
`sites`' `tail` has an *equivalent* `+`→`-` mutant (it re-reads the operator's
own bytes, which set the same flags), and the rule is to remove the
equivalence, not accept it, so `tail` is `if dash { i + 3 } else { i + 2 }`;
its offsets are killable, and the two kill pins are
`dash_marker_leaves_the_next_operator_visible` (`cat <<-A <<B` → 2 sites with
delims `A`/`B`, so any "walk too far" mutant reads as 1 site) and
`window_end_is_exclusive` (`cat <<A <<B` window `0..8` → 1, so `sites`'
`i <= to` mutant's phantom site at `to` reads as 2). `line_start`'s `n + 1` is
killed by `line_start_anchors_past_the_preceding_newline` (every row has the
newline at index > 0, where `n * 1` is off by one) and
`line_bodies_for_line`'s `line_end > 0` by
`line_bodies_of_an_empty_window_are_empty` (with the guard gone the
`line_end - 1` read underflows at 0 and the test panics).

## A value substituted with an empty mask folds quoted escape pairs as unquoted
The three assignment surfaces — `run_env::expand_one` (a scoped `NAME=value`
prefix), `run_dispatch/assign_str.rs::set` (a bare `NAME=value` statement) and
`intercept/local/expand.rs::expand_value` (`local NAME=value`) — all called
`substitute_arg(value, &[], …)`. An empty mask means every byte takes the
POSIX 2.2.1 (unquoted) arm, so a `\<char>` pair written
**inside double quotes** — which POSIX 2.2.2 keeps, dropping the backslash
only for `\$`, `\\`, `` \` `` and `\<newline>` — folded as an unquoted escape:
`x="a\ b"; printf "[%s]\n" "$x"` printed `[a b]` where bash prints `[a\ b]`,
and the same folding reached a child verbatim (`x="a\ b" env` showed `x=a b`
vs bash's `x=a\ b`) and a stored pattern (`${x#"["a]}` stripped the quoted
`[`). All three now take the value word's **own** mask:
`CommandLine::env_assigns` is `Vec<Assign>` (name, raw value, mask) and
`ParsedLine::AssignStr(Assign)`/`AssignStrs(Vec<Assign>)` carry it to the bare
statement; `local` slices its own word's `args_mask`. The slice offset
`name.len() + 1` exists in exactly one function,
`parse::envassign::value_mask`, so the three consumers cannot drift
(LESSONS: "Slice the word vector, its quote mask"); it rests on the
tokenizer's 1:1 invariant (`cur.push_byte` ⇔ `mask.push`, pinned as a test in
`parse/tests.rs::test_token_mask_is_parallel_to_the_word` — not as a
`debug_assert!`, because nextest runs debug binaries) and pads short masks as
unquoted, the same padding `substitute/arg.rs` applies. Two shapes carry the
pins: `"\$b"` (the escape pair *is* the value's first byte, so a shifted slice
misreads it) and the two-word pair `x="a\ b" y=b\ c cmd`, whose masks differ
(`[true;4]` vs `[false;4]`) — the LESSONS rule that a same-quoting pair cannot
tell an off-by-one from an off-by-two. The mask changes **folding only**: the
value is stored whole (`substitute_arg` never splits and never globs —
splitting lives in `substitute/words.rs::substitute_args`, which no assignment
path uses), so `x="a b"` keeps its space, `x="a *"` stays a literal star, and
the `&[]` → mask change cannot introduce a split; the *use* of the value still
splits on IFS (`x="a\ b"` used unquoted splits into `a\` and `b`, as bash).
The single-quote encoding is mask-independent (its `\$`/`\\` fold identically
under both arms — `x='a\ b'` prints `[a\ b]` with and without the mask, pinned
in `tests/env_assign.rs::single_quoted_value_is_mask_independent`), so task
#141's claim that it needs nothing from #217 stands. The same `&[]` literal
survived in `redirect/herestring.rs`, `redirect/heredoc.rs` and `case_exec.rs`
(here-string word, here-doc body, `case` word) until task #269 threaded those
masks too; `export` substituted nothing at all until task #667 gave it the
plain-assignment pass. LESSONS: "`export` expands the declaration's value
through the assignment substitution pass".
## No substitution surface takes an empty mask: the mask travels with the text
`substitute_arg(text, mask, …)` decides the *folding* of escape pairs from the
mask alone, so a mask shorter than the text pads as unquoted and an empty mask
makes the whole text take the POSIX 2.2.1 arm — the shape that folded
`\<char>` written inside double quotes in an assignment (task #217). Its
siblings (here-string word `redirect/herestring.rs`, here-doc body
`redirect/heredoc.rs`, `case` word `case_exec.rs`) carry their masks too, and
the review check is one command:
`grep -rn "substitute_arg.*&\[\]" safe/ --include=*.rs | grep -v tests` must
print nothing (unit tests of the substitution itself legitimately pass `&[]`).
Four shapes of "the real mask":

- **A mask sliced from a token has exactly one owner of its offset.** The
here-string offset lives in `parse::here_string::word_mask` and is
`prefix + 3`: `prefix` is the io-number digit count `string_span` reports, 0
for `<<<word`, 1 for `3<<<word`; the unshifted offset 3 reads `3<<<x` as `<x`
and `3<<< T` as attached on `< T` (task #312). The assignment offset
`name.len() + 1` lives in `parse::envassign::value_mask`; the attached form
slices, the bare form clones the next token's mask verbatim. The attached/bare
length test has one owner too (`has_attached_word`, `len > prefix + 3`),
because two consumers read it, the parse and the brace-protection
`word_indices`: a shift in one and not the other is a protection/parse
divergence, so both are pinned on the same spellings
(`io_number_prefix_shifts_the_attached_test`, `here_string_word_protected`,
`parse_here_string_prefixed_bare_form_takes_the_next_word`). Pins:
`cat <<<"a\ b"` (all-quoted 4 bytes) and the two-word pair
`cat <<<"a\ b" b\ c`, whose masks *differ* (`[true;4]` vs `[false;4]`) — a
same-quoting pair cannot tell an off-by-one from an off-by-two; the prefixed
pair `cat 3<<<"a\ b" b\ c` pins the shifted version of that rule
(`parse_here_string_prefixed_word_mask_is_shifted_by_the_prefix`). `<<<""`
keeps the empty mask, which `substitute::fully_quoted` reads as quoted (an
empty quoted word is one word): do not "improve" it to `vec![false; 0]`;
`word_quoted`'s span-length rule is prefix-independent, so `3<<<""` is the
same shape for free.
- **A body is a quoted context, not a token.** POSIX 2.2
"the here-document is equivalent to double-quoting" means the mask is
`vec![true; body.len()]`, derived at the substitution site (no parse-layer
mask exists for a body), and the body's `\<newline>` continuations must be
removed in the *parse* layer (`parse/heredoc/strip.rs`), because the quoted
arm of `arg.rs` keeps `\<newline>` and the mask flag would have to ripple
through every caller. That pass must pair backslashes left-to-right exactly as
the substitution's quoted arm pairs them, and only these three shapes prove
it: `a\`+newline is the continuation (`ab`), `a\\`+newline is a pair plus a
body newline (two lines), `a\\\`+newline is a pair plus a continuation (`a\b`)
— bash agrees on all three, and a strip that scans for a bare `\`+newline
folds the second shape into the first.
- **A quoted context expands the tilde it should not.** With an all-true body
mask, `substitute/tilde.rs`'s `~` arm pushed `$HOME` for a body `~` and for
`<<<"~"`, where bash prints `~` (POSIX expands tildes *before* quote removal).
The gate must stay in `tilde.rs`: `substitute/arg.rs` is at 88 tokei LoC and
cannot host an inline predicate. It is **not** the mask's first bit alone
(task #281, POSIX #2.6.1): `leads` rejects a word whose tilde-prefix — the
bytes from `~` through the first `/` **inclusive**, the whole word when it has
no `/` — carries **any** quoted byte, the `~`'s own bit (#269) included, so
`prefix_quoted` scans `0..=end` with `arg.rs`'s short-mask padding. The bound
is measured, not inferred: bash 5.3.9 prints `~/*` for `~"/*"`, `~/*/sub` for
`~"/*"/sub`, `~/x` for `~"/x"` and for `~'/'x` — the terminating `/`'s own bit
*is* in the prefix — while `~ro"ot"/x` is `~root/x` and `~/"x"`, `~root/"x"`
keep expanding, because their quote sits **after** the `/`. Two consequences
for pins: a mask-alignment test may not use a quoted `/` in the prefix — `~/a`
with `[true,false,false]`, and the same shape unquoted at bit 0 as
`[false,true,false]`, is a literal-tilde row that tests the gate, not the
alignment; the alignment shape is `~/a` with `[false,false,true]` (`~/"a"`),
pinning the `/` bit `false` **and** the byte after it `true`. Every
"the gate is the first bit only" comment is wrong: the gate is the whole
prefix. The missing `~user` lookup bounds what the widened rule can change,
and with it which parts of the scan are killable: see
"A tilde-prefix scan is killable at the slash and at the word end (task #513)".
- **A quote pair that contributes no bytes is invisible to the mask (task #321).**
The mask is one bit per *word-text* byte, so `""` and `''` own no bit and
`prefix_quoted`'s short-mask padding reads them as unquoted: `~""`, `~''`,
`~""/x` and `~''/x` expanded where bash 5.3.9 keeps them literal (POSIX #2.6.1
counts the pair as a quoted character in the prefix). The mask cannot be bent
to carry it — parallelism is pinned by
`parse/tests.rs::test_token_mask_is_parallel_to_the_word`, and marking the
*following* byte's bit would claim the `/` of `~""/x` is quoted (IFS/glob
 semantics). The fact is recorded where it exists: the tokenizer's quote state
machine keeps a per-word `spans: Vec<usize>` of the word-text indices at which
a pair closed **contributing nothing** (`~""/x` → text `~/x`, mask all-false,
spans `[1]`; a trailing pair records the word's length, `a~""` → `[2]`), and
the list travels with every mask into the gate, which stays in `tilde.rs`. A
pair the tokenizer never sees — one nested inside a quoted `${ … }` **body** —
gets its span from the body scan instead, under the same equality rule and in
the same word-text coordinates (`region_scan/brace.rs::scan_brace_spans`,
threaded by `parse/quotes/subst.rs`, task #571: `"${u:?""}"` records the pair
at the `:?` word's start).
Five consequences: (1) every structure with an
`args_mask`/`command_mask`/`Assign.mask` carries the parallel `spans` and
every substitution surface takes them (`substitute_args` takes `args_span`) —
a surface without spans is #217/#269's bug family; (2) the assignment slicing
shares `value_mask`'s single `name.len()+1` offset (`envassign::value_spans`),
never a whole-token "word had quotes" flag, which is false for `x=~""`; (3)
synthesized masks pass `&[]` — a here-doc/herestring **body**'s quote chars
are data, not shell quotes; (4) spans are input-side only, never an output
mask nor a split/glob input; (5) the span scan is inclusive of index 0: bash
keeps `""~/x` literal, so quotes *before* the `~` suppress too. `~$''/x` is
**parity** since task #156: `$'…'` decodes, the empty span contributes
nothing, and the tilde rule applies to the resulting `~/x` — pinned by
`tests/quotes.rs::quoted_leading_tilde_is_literal`.
**The lists must be walked by a test:** a span slice/join whose closures no
data reaches is a free mutant, so the three offset owners are pinned on raw
lists — `parse::semi::tests` (the join shift: `~/a b""` joins to `[4]`,
`case ~"" x""` to `[1, 2]`),
`here_string::tests::word_spans_slice_at_the_operator_offset` (`prefix + 3`),
`parse::tests::test_env_assign_value_spans_slice_at_the_equals`
(`name.len()+1`; a 1-char name cannot tell `i - off` from `i / off`,
`abc=~/x""` can) — plus the bash-measured surfaces `cat <<<""~/x`,
`cat <<<~/x""`, the long-name assignment rows and the `case` word/pattern rows
of `tests/case.rs::case_word_and_pattern_keep_the_zero_byte_quote_span` (task
#328: the joined `word_span` and `pattern.spans` are substitution surfaces).
- **The tilde gate is mask-driven; the `HOME` lookup is state-driven (task #282).**
The gate (#269 + #281) reads only the mask, and `expand` must read `HOME`
through exactly one lookup: `ShellState::var_value(c"HOME")` — the shell's
`strings` first, the inherited `environ` snapshot as the documented fallback —
the same `resolve.rs` lookup `$HOME` and `crate::arith` use.
`sys::env::getenv(c"HOME")` reads the **live process** environment, so a shell
assignment moved `$HOME` and not `~` (`HOME=/tmp/H; echo ~/x` printed the
inherited home; POSIX #2.6.1 says the shell variable drives `~`). One fact,
one lookup: a second `HOME` source in the arm is the
"a second table for one fact" pattern. Measured in bash 5.3.9, pinned:
`HOME=/tmp/H` drives `~`, `~/x`, `~/"x"`, `export HOME; ~`, `for w in ~/x`,
`cat <<<~/x`, `case /tmp/H/x in ~/x)`, `local HOME=/tmp/H; ~` (the shadow
lives in `strings`, so it follows for free) and an assignment value `x=~/x` —
the threading is one argument, `cell`, at the single call site `arg.rs:41`,
and every surface inherits through `substitute_arg`. Keep the timing of the
scoped **prefix** form (`HOME=/h/o/m/e printf %s ~` → the inherited HOME):
tilde expansion runs before the prefix is applied, and fdshell's child
substitutes its args first, so it agrees — do not "improve" it;
`HOME=/h/o/m/e printf %s "$HOME"` shows the two share one timing. Two accepted
divergences, pinned as measured: `HOME` in neither table gives nothing
(`env -u HOME; printf %s ~` → bash's login directory, fdshell `[]`, no
password database), while `HOME=""` is **bash agreement** — POSIX's
unset-or-empty fallback is not what bash does: `HOME=; printf %s ~/x` is `/x`,
never align that row with POSIX. `nounset` must never fire on `~`: `var_value`
is not the `param_value` path, so `set -u; printf %s ~` is `[]` with rc 0. The
trace wording is a known gap: a leading-`~` for-list word is reported as
`Origin::EnvVar(HOME)` → "environment variable HOME" (`run_origin.rs`,
`child/explain.rs`), imprecise for a state-driven `HOME`; renaming a
`sys::Origin` variant touches `unsafe/sys`, so it is a separate change. `cd`
with no argument resolves `HOME` through the same `var_value`
(`cd.rs::cd_home(state)`, task #287), so the shell-assignment, `export`,
scoped-`HOME=/tmp/H cd` prefix and `local HOME=/tmp/H` rows that move `~` move
the bare `cd` (the threading is one argument, `state`, at the single
`CdTarget::Home` arm, exactly the tilde's shape). Three rows of that family
stay measured, not aligned: an **empty** `HOME` is a value, so the bare `cd`
takes the empty path and fails the open at rc 1 (`HOME=; cd` — bash 5.3.9
leaves the directory alone at rc 0, the `cd ""` family, and fdshell's report
aborts the script, the task #179 family); `HOME` in **neither** table is
`$HOME not set` at rc 1, where bash's `cd` answers `cd: HOME not set` at that
same rc — the login-directory fallback is `~`'s, not `cd`'s, so that row is
agreement; and `unset HOME` **cannot probe the fallback** here, fdshell's
`unset` being fd-only (`variable must start with '%'`), so the environ
fallback row is pinned by an inherited-only `HOME` (and by clearing
`state.environ` in the unit rows), never by an unassignment. The
`Origin::EnvVar(HOME)` provenance of the moved CWD stays as-is, so the explain
wording carries that same known gap.
- **A joined word needs its mask joined by the same loop.** `case WORD in`
joins several token words with an inserted space, so the mask join must insert
a `false` bit in the *same* loop (`semi::try_join_masked`, whose `.0` **is**
the word at every call site) — two loops means two space rules that drift. A
text-only `try_join` wrapper over it is dead code: unreachable, so its only
mutant is unkillable. The pin pair is `case "a\ b" in` (mask `[true;4]`) vs
`case a\ b in` (mask `[false;4]`: the escape pair stays in the token text, so
the word is 4 bytes `a`,`\`,` `,`b` and folds to `a b`, exactly bash's word).
- **Measuring is not optional.** A planning table's fdshell column inferred
from the `&[]` literal is guesswork; three rows were wrong: `cat <<<a\ b`
already printed `a b` (the escaped space keeps the word whole — no
divergence), body `\\\$(echo hi)` already printed the text `\$(echo hi)` (the
pair protects the `$(`), and `case ~ in "$HOME")` never matched (fdshell
substitutes no patterns, so a `$name` pattern is literal — task #280, with the
quoted-escape pattern rows `case "a\ b" in "a\ b")` and
`case "a\b" in "a\b")`, which the word fix turned into *new* divergences, and
which #269 closed by carrying the mask, not an empty one).

## The quoted-empty rule must not fire on a fully quoted whole-word `$@`: bash's `"$@"` *is* the positional word list
`set --; set -- "$@"; echo $#` printed `1` where bash prints `0`, and
`for w in "$@"` iterated once where bash iterates zero times.
`substitute_args`' tail rule
("the raw span contained quotes and zero fields came out ⇒ push one empty word",
task #76) fired on `"$@"` with an empty positional deque, because the word
contains quotes. bash has no such word: a fully quoted whole-word `$@` *is*
the positional word list, so an empty deque is no word at all. The fix is a
`continue` after the push loop in the `$@`/`$*` branch of
`substitute/words.rs`, keyed on `fully_quoted(mask) && !is_star`.

The discriminator is the **mask**, never the per-word `quoted` flag — that
flag means "the raw span contained quotes", so `""$@` carries it too (mask
all-`false`) and keying the suppression on it re-creates the bug in the other
direction (see
"An empty quoted region contributes no bytes, so the per-byte mask cannot say 'this word was quoted'").
Keying it on `fully_quoted` alone is also wrong: `"$*"` is fully quoted and
*does* keep its single empty join word (bash: `set --; set -- "$*"; echo $#` →
1, `for w in "$*"` iterates once). The `fq && !is_star` pair is the whole
rule, and the empty deque's word counts are the **minimum pin triple**: `"$@"`
→ 0, `"$*"` → 1, `""$@` → 1. A test with only one of the three cannot tell the
fix from the regression it must not cause, so pin all three (unit:
`substitute/tests.rs::fully_quoted_dollar_*`, integration:
`tests/wordsplit.rs::fully_quoted_dollar_at_*` plus the `""$@` pins beside
them).

**Probe rule:** measure the word count with `echo $#`, a `for` loop, or
`arg_print`'s argv count (`tests/bins/arg_print.rs` prints `[arg] ` per argv
entry, so zero args print a bare newline). Never `printf "[%s]\n" "$@"` —
printf reuses its format with empty substitutions, so it prints `[]`
**in bash too** and reads as agreement (it did exactly that in the planning
measurement). The word-0 surface inherits the rule through
`command_word::args::consume` (an empty field list takes the next word), so
`set --; "$@" echo hi` runs `echo hi` (bash-equal); with nothing after it,
`set --; "$@"` is the pre-existing empty-command-name divergence, not new
behaviour.

**Measure the surface's own pipeline before probing through it.** The plan's
builtin probe was `set --; cd "$@"; echo rc=$?; pwd` → HOME, assuming `cd`
receives expanded words. It does not: `intercept/cd.rs` hands `cmdline.args` —
the raw parsed words — to `cd::cd`, so `cd "$@"`, `cd $1` and `cd "$HOME"` all
look up the literal text on master (measured: ENOENT reports for every form,
with and without positionals). `cd` therefore cannot probe this fix at all;
the pipeline/`become`/`timeout` shapes with `arg_print` are the
bash-comparable builtin/external probes. `cd`'s missing word expansion is its
own divergence (tracked as a task, not fixed here — it is a `cd`-local
substitution gap, orthogonal to the word count).
**Task #284 later closed that gap**: `cd`'s operand goes through
`substitute_args` now, so `set --; cd "$@"` reaches `$HOME`, and the probe
shape works; the lesson recorded here — measure the surface's own pipeline
before probing through it — is what found the gap.

## A peeked byte must not count as consumed
`mask::Counting` counted bytes for the substitution loop, and it was wrapped
in `Peekable`: `Peekable::peek()` pulls through `Counting::next()`, so every
byte a helper only *looked at* was already in `consumed` — and `realign`
assigns `consumed` to the loop's `idx`. `idx` therefore ran
**one byte ahead of the mask** after every arm that peeks, and `mask.get(idx)`
handed the byte that directly follows an expansion its *neighbour's* mask bit.
The visible shape (task #223): `a%%b` read the second `%` at mask index 3
instead of 2, and any quantity computed from `idx` at the loop top (task
#223's name cap) is off by one.

Fix shape: the counting iterator owns its peek buffer (`Counting
{ inner, consumed, peeked }`, `peek()` fills the buffer without counting,
`next()` takes from it first), so `consumed` is exactly the index of the next
unread byte and the loop's documented `idx == consumed` invariant is true
rather than approximate. Consequences worth knowing before touching this
again:

- The stream type is now fixed to the word's bytes
  (`Copied<slice::Iter<'_, u8>>`), so substitution helpers take `&mut
  mask::Counting<'_>` instead of `&mut Peekable<impl Iterator<Item = u8>>`.
  Helpers that only ever call `next()` (`paren_scan.rs`) take
  `&mut impl Iterator<Item = u8>` and stay callable from both worlds; the
  generic `I: Iterator<Item = u8>` parameters that only existed to build a
  `Peekable<Counting<I>>` (`subst_paren.rs`) disappear with the wrapper.
- `Counting` carries its own `Cell` and exposes `consumed()`, so the caller no
  longer borrows a cell through the iterator; `realign`'s second parameter is
  the stream (`*idx = peek.consumed()`), which makes the coupling explicit.
- The accounting change is **global**: every arm's mask bits for the bytes
  following an expansion change from neighbour-bit to exact-bit at once.
Expect
  state-asserting unit tests to be the ones that move; run the whole suite
with
  `--no-fail-fast` (LESSONS: "Grep for literal-printing tests is not enough")
  and re-derive any moved pin
  from bash/POSIX — never encode the old index.
- The two faces of task #223 compose: with the accounting fixed alone the
bytes
  after an expansion keep their own bits, and with the name cap alone every
  quantity derived from `idx` is one byte off. Pin both faces (unit:
  `substitute/tests.rs::counting_ignores_peeked_bytes` plus the region-cap
  tests; integration: `tests/wordsplit.rs::quoted_expansion_glued_to_*`).

## A bare name is capped at the quote region of its trigger byte
bash ends a `$name`, a `%name` and a positional `$N` at the closing quote of
the region that contains the `$`: `"$v"bc` is the parameter `v` plus the
literal `bc`, and `"$1"2` is `$1` plus `2`. fdshell's name scans were greedy
over the word text, so they read `vbc`/`12` and swallowed the literal bytes
with the name. The cap is a **region** cap, not a length cap:
`mask::region_len(mask, from)` is the length of the run of mask bits equal to
the bit at `from`, and the arms get
`limit = region_len(mask, idx).saturating_sub(1)` computed at the loop top,
where `idx` is the trigger byte's own index (before the arm peeks — see the
sibling rule above, which is what makes that index trustworthy).

- **Greedy stays greedy inside the region.** `"x$vbc"` is `VBC`; the unquoted
  `$vbc` is `VBC` too. The cap only forbids crossing the region boundary.
- **A missing mask bit is no information.** `region_len` returns `usize::MAX`
  when `mask.get(from)` is `None`, and in production that only happens where
the
  mask is **shorter than the word text**: the padding rule (`arg.rs` reads a
bit
  past the mask as unquoted) makes the rest of the word unquoted, and an
  unbounded scan is exactly bash's unquoted behaviour. Unit calls that pass
  `&[]` are the other caller. Callers with a real mask never take the
missing-bit
  branch: a heredoc body passes `vec![true; body.len()]` and `case_exec`
passes
  its joined word mask, so each is one full run and stays greedy by the *run*
  rule. Do not go looking for a substitution caller that passes an empty mask
—
  there is none (LESSONS: "No substitution surface takes an empty mask").
  Pinned: `region_len_measures_the_trigger_byte_region`,
  `region_len_stops_at_the_next_region_start`, and the heredoc row `$v"bc"` →
  `q"bc"`.
- **`limit == 0` means the next byte starts a new region**, so the trigger is
  literal and consumes nothing: `$"v"` → `$v`, `"$"v` → `$v` (bash prints `v`
  for the locale `$"…"` spelling — the README's divergence row for it, the
ANSI-C
  `$'…'` half decoding since task #156 — and `$v` for `"$"v`, so that spelling
is parity).
  `expanded` stays **set**: the arm ran, which is what
  `bare_dollar_marks_expansion` pins; do not "clean up" the flag here.
  The `%` arm needs no special case: an empty name takes the existing
  literal-`%` fallback and consumes nothing.
- **Every arm of the `$` arm shares that one guard** (tasks #286, #384):
  `dollar::region_ends_at_dollar(limit, out)` is the whole rule, called as the
  first statement of `dollar_subst`, **before** any arm consumes its trigger
  byte — consuming the first digit unconditionally was once the asymmetry,
  and it made `$"1"` expand positional 1 (`[A]`) in a family where
  the name arm prints the literal (`$v`). Measured on bash 5.3.9, fdshell
after
  the guard: `$"1"` → `$1` (bash `1`), `$"12"` → `$12` (bash `12`), `a$"1"b` →
  `a$1b` (bash `a1b`), `$"0"` → `$0` (bash `0`, no program name), `"$"1` →
`$1`
  and `"$"12` → `$12` (**parity** — bash prints the same), `"$"v` → `$v`
  (parity). One consequence is a status change worth knowing: in this family
  `set -u` stops bailing, because the arm expands nothing and an expansion
that
  expands nothing has no unbound name — `set -u; set --; printf "[%s]" $"1"`
is
  `[$1]` rc 0 in fdshell, and bash prints `[1]` rc 0. Pinned by
  `substitute/tests.rs::positional_at_region_end_is_literal_and_consumes_nothing`
  and `tests/quotes.rs::locale_family_digits_obey_the_region_cap`; README's
  Parameter-expansion section states the family rule.
  The **cap is a region cap, not an "is the region empty" test**: one byte of
  region is enough to expand, so `"$1"2` is `[A2]` and `"$1a"` is `[Aa]` —
those
  rows are the discriminants that keep the guard honest (and keep the digit
arm
  alive, see the sibling entry). bash extends the same cap to the
  **special-parameter** arms (`"$"?` → `$?`, `"$"#` → `$#`, measured, all
literal
  in bash), and fdshell now ends **every** arm at the boundary through the one
  hoisted call; the whole-word `$@`/`$*` path of `substitute/fields.rs` is the
  loop's own shape and takes the same cap (`"$"@` → `$@`, `"$"*` → `$*`,
  `"$"{v}` → `${v}`, `x"$""$"` → `x$$`, bash parity). Pinned by
  `tests/quotes.rs::special_parameter_arms_obey_the_region_cap`.
- **A region boundary is a bit, not an index (task #285).** `"$v""b"` is the
  text `vb`, and under a `bool` mask every byte of it is `true`: one region,
so
  the name collects `vb` and fdshell printed `[VB]` where bash prints `[qb]`
  (`"$1""2"` → `[]` vs `[A2]`). The mask is now `Vec<MaskBit>`
  (`Unquoted | QuotedStart | Quoted`): `QuotedStart` closes the region before
it,
  `region_len` compares **bits**, so the run stops there and the name ends at
the
  closing quote — bash's rule, now at parity. Pinned by
  `tests/quotes.rs::adjacent_quoted_regions_end_the_name` (the four report
rows)
  and the adjacency rows of the `wordsplit`/`env_assign` glued-literal tables.
  Three rules keep the bit honest:
  1. **Only the tokenizer mints a `QuotedStart`** — `State::push_masked` /
     `push_masked_run` in `parse/token/mask.rs`, the two places that know the
     quote state machine (`word_reset` and `close_span` clear the
"region open"
     flag). Every mask derived from a plain `bool` — expansion output, a
folded
     word, a synthesized operator word, `command_mask` — goes through
     `MaskBit::from_quoted` and so never invents a boundary it cannot see. A
mask
     **slice** keeps its bits verbatim: a slice starting mid-region starts
with
     `Quoted`, which is the correct reading.
  2. **`quoted()` is the old `bool`.** A consumer that only asks "is this byte
     quoted?" reads one accessor (`MaskBit::quoted` / `mask::quoted_at`) and
     changes type and nothing else; exactly one function, `region_len`, reads
the
     three-state bit. That accessor is what made a 48-file type change
mechanical.
  3. **A derived mask is region-blind by construction.** `region_len` over a
     derived all-`Quoted` mask returns the full run, so the heredoc-body and
     `case_exec` callers stay greedy under the *run* rule above, and the `&[]`
     padding is untouched (`region_len(&[], 3) == usize::MAX`).
- **Bind every name a mask-alignment test probes** (LESSONS): with `vb`
  unbound, `"$v"b` prints `[]` for the greedy scan, for the cap *and* for the
  byte loss, so a test that binds nothing measures nothing. The pins glue a
  literal to a **name prefix** (`vb=VB` next to `"$v"b`) — that pair is what
  distinguishes a capped scan from a greedy one.
- **Re-measure the plan's table against bash; two of its rows were wrong.**
  The plan predicted bash `v` for `"$"v` (bash prints `$v` — parity, so the
  pin is a parity pin, not a divergence) and `"${v}"x` → `VX` for the
  adjacent-region divergence (the braced form is unaffected: the name ends at
  `}`, both shells print `[qx]`; the bare-name spelling `"$v""b"` is the shape
  that diverges). A pin typed from a plan table, not measured, pins a
  prediction.
## `dollar_subst`'s digit arm is load-bearing: a name arm that also accepts digits is not its equivalent
`cargo mutants` deletes `substitute/dollar/name.rs`'s `Some(c @ b'0'..=b'9')`
arm (the arm moved out of `substitute/dollar.rs` on task #439) and the whole
suite passes, and the arm looks redundant: the generic name arm below accepts
digits (`is_ascii_alphanumeric`) and the shared lookup routes a
**pure digit run** to the positional (`param_value` → `direct_value` →
`is_param_name` → `positional_value`, `resolve/param_name.rs`), with
`collect_name(peek, limit)` capping the run at the same `limit` as
`resolve_positional_index`'s `while num.len() < limit`. The argument only
covers runs that are all digits. Measured on task #223's branch (arm deleted,
`target/debug/fdshell` against bash 5.3.9,
`/home/damir/tmp/opencode/mut223_table.py`): 8 of 10 probe shapes change, and
the shell goes from bash-agreeing on 8 of them to bash-agreeing on 2.

| shape (`set -- A B;` prefix) | arm present | arm deleted | bash | | --- |
--- | --- | --- | | `printf "[%s]" "$1a"` | `[Aa]` | `[]` | `[Aa]` | |
`printf "[%s]" "$1abc"` | `[Aabc]` | `[]` | `[Aabc]` | | `printf "[%s]" $1a` |
`[Aa]` | `[]` | `[Aa]` | | `printf "[%s]" "$1_2"` | `[A_2]` | `[]` | `[A_2]` |
| `set -u; printf "[%s]" "$1a"` | `[Aa]`, rc 0 | `1a: unbound variable`, rc 1
| `[Aa]` | | `set -- "$1a"; printf "[%s]\n" "$@"` | `[Aa]` | `[]` | `[Aa]` | |
`printf "[%s]" $"1"` | `[A]` (pre-#286; `[$1]` now) | `[$1]` | `[1]` |

bash ends a positional reference at the first non-digit, so the digits are the
index and the name bytes after them are literal text; a scan that reads the
whole name looks up the parameter `1a`, which is unset (empty, and a `set -u`
bail). The mutant is therefore **observable** — a missed mutant is a *test
gap*, not an equivalence, and the fix is a pin, not a record. The old pins
could not see it because they glue their literal **outside** the trigger
byte's region (`"$1"2`, `"$1"abc`, `$1"2"`): the region cap truncates the run
to one digit there, which is exactly the reading the name arm produces too.
Pinned inside the region by
`tests/positional.rs::positional_digit_run_ends_at_a_name_byte`; the
`delete match arm` mutant is killed by it.

Two rules. (1) An arm is not redundant just because a catch-all arm accepts
its bytes: check what the catch-all does with **more** than the arm's byte
class, not with the same bytes. (2) An equivalence claim for a mutant is a
measurement over shapes, never an argument over the shared lookup — record it
as accepted-equivalent only after a probe corpus shows no difference (the
sibling entry below is one that genuinely has none). The `$"1"` row is now
pinned, at `[$1]` (task #286 resolved the `$"…"` family it was waiting on):
the digit arm obeys the name arm's region cap through the shared
`dollar::region_ends_at_dollar` guard, so inside that family the arm expands
nothing and the shape prints `[$1]` **with and without** the arm. It therefore
no longer discriminates the arm at all. Measured by deleting the arm on this
task's branch: exactly two tests fail —
`tests/positional.rs::positional_digit_run_ends_at_a_name_byte` (the `"$1a"` →
`[Aa]` vs `[]`, `"$1abc"`, `set -u; "$1a"` rows) and
`tests/quotes.rs::locale_family_digits_obey_the_region_cap` (its own `"$1a"` →
`[Aa]` row; the `limit >= 1` rows `"$1"2` → `[A2]` and `$1"2"` → `[A2]` print
the same with and without the arm). The rule to keep:
**an arm-guard probe must put the name byte inside the region** — a literal
glued outside it (`"$1"2`) is the reading both arms produce, so it measures
nothing.

## `$@` has two join rules, selected by the trigger byte's quote bit
Task #222's provenance splitting replaced the `expanded` flag, and the natural
model — push each positional adjacent, let a word-boundary mark split every
one of them — is **wrong for the unquoted arm** with a **non-empty** `IFS`,
which is what bash's own rule measures. bash joins an unquoted embedded `$@`
(and any `$*`) with the first `IFS` byte, and that separator byte is what
splits: `IFS=:; set -- a b; printf %s x$@` → `[xa][b]`,
`IFS=" "; set -- "a b" "c d"; printf %s x$@y` → `[xa][b][c][dy]`. The boundary
model reproduces that row too (the positional bytes are splittable, so
`IFS=" "` splits `a b` inside the first positional), so the join is not forced
by whitespace `IFS`; it is what bash measures for every non-empty `IFS`
measured on task #222 (≈30 shapes: multi-byte positionals with whitespace
`IFS`, empty positionals at the start/middle/end, `"a,"` positionals, `$*`).
The **residual divergence is the empty `IFS`**: with no join byte the unquoted
`$@`/`$*` give one field (`IFS=; set -- a b; printf %s x$@y` → `[xa by]`, bash
`[xa][by]`, pinned in
`wordsplit.rs::empty_ifs_joins_an_unquoted_dollar_at_into_one_field`) —
pre-existing on master, and the quoted `$@` is unaffected because it never
used a join byte. Only the *quoted* `$@` emits no separator at all
(`IFS=,; set -- "a b" c; printf %s x"$@"y` → `[xa b][cy]`, no comma in bash's
output); it needs the boundary marks, and carries the quote bit there because
a quoted positional ending the word keeps its empty field
(`IFS=,; set -- a ""; printf %s x"$@"` → `[xa][]` unquoted `[xa]`).
**Record spans for the splitter, and join only where a splitter consumes the text**:
the joining arm belongs on the path that runs `split_word`, never on a surface
that stores the substituted text (an assignment value, a here-doc body, a
here-string word, a `case` word, `local`/`let`), and the separator-free text
is what makes the *splitting* path bash-accurate — re-adding a separator there
breaks `x"$@"y` → `[xa b][cy]`. **Join only where no splitter consumes the
text (task #288, enforced by `Join::Text`)**: the non-splitting surfaces —
`substitute_arg`'s wrapper (assignment/`local`/`export` values, the `case`
word, here-doc/herestring bodies, the arithmetic `${…}` splice) and `let`'s
arguments — run the arm in `Join::Text`, which space-joins `$@` whatever the
`IFS` is and however the trigger byte is quoted (bash's non-word join), and
joins `$*` with the first `IFS` byte, concatenating on an empty one. The
boundaries the Text arm records after each join space have exactly one
consumer: `let`'s word list (`substitute/words.rs::substitute_text_word`, the
boundary-only cut that makes `set -- 3 4; let "x = $@"` evaluate `x = 3`,
then `4`).
**A `case` pattern adds a third shape, and it is a *word* rule (task #319).**
bash expands a pattern word and keeps only its **first expanded word**
(`execute_case_command`, `es->word->word`), never one pattern per positional —
`set -- a b; case a in "$@")` matches, `case b in "$@")` prints nothing — so
the arm's adjacent-push + boundaries is right *because*
`substitute/pattern.rs` cuts on the boundaries and takes the first piece. The
rows that must drop nothing emit **no** boundary: an empty `IFS` space-joins a
quoted `"$@"` (`IFS=; set -- a b; case "a b" in "$@")`), an unquoted `$@`
space-joins whatever the `IFS` is
(`IFS=,; set -- a b; case "pa bq" in p$@q)`), and `$*` joins with the first
`IFS` byte while an empty `IFS` **concatenates** it
(`IFS=; set -- a b; case ab in $*)`) — the pattern surface must not share the
word path's space-when-empty byte.
"Join only where a splitter consumes the text" survives: the pattern's cut is
a boundary cut, never an `IFS` split. One divergence is pinned, not fixed, and
it is the same row for both spellings: `IFS=; set -- a ""` in the pattern
`x"$@"y` is **unmatchable in bash** — its quoted-null byte (0x7f) leaks into
the pattern text — where fdshell space-joins to `xa y`
(`tests/case.rs::an_empty_positional_with_an_empty_ifs_diverges_in_a_pattern`).
**On this surface the braced spelling equals the unbraced one (task #452):**
`"${@}"` takes the first positional, `${@}` space-joins, `${*}` joins with the
first `IFS` byte and concatenates on an empty one, because
`substitute/brace.rs` routes the exact `@`/`*` contents to the *same* arm —
one arm, no drift
(`tests/case.rs::braced_dollar_at_in_a_case_pattern_takes_the_unbraced_matrix`).
Task #177's D1 join survives only on the braced `${@}`/`${*}` spellings of
the text surfaces (`substitute/brace.rs` routes them to the resolve path off
`Join::Pattern`; task #743 owns that join), pinned in `tests/positional.rs`.
Record spans for the splitter,
never guess from `expanded`; measure every shape in bash before pinning — the
earlier "bash cuts here" pins for literal `IFS` bytes after an expansion
(`x$(true):y` → `[x:y]`, not `[x][y]`) were master-behavior pins, not bash
facts.
## Field splitting cuts expansion bytes only; `$@` positionals are word boundaries
POSIX 2.6.5 "Fields are produced by splitting the expansion of the word" is a
**provenance** rule, not a quote rule. The splitter
(`substitute/split.rs::split_word`) cuts a byte only when it is in `IFS`, its
mask bit is `false`, **and** `substitute/origin.rs` marks it as produced by an
expansion; the word's own literal bytes are always content, so a literal `IFS`
byte glues to the field it touches (`IFS=,; v=$(echo "b c"); printf %s x$v,y`
→ `[xb c,y]`, `IFS=,; v=q; printf %s "$v"b,c` → `[qb,c]`). The mask model
alone cannot say this — it knows quoting, not origin — and a per-part split
("split each expansion part, then glue") is wrong, because `IFS` whitespace
trimming and empty-field elision are properties of the **whole** expansion:
`IFS=" " v="a "; w="b"; printf %s $v$w` → `[a][b]` (the first expansion's
trailing space is not at the end of the expansion, so it delimits) and
`IFS=" " printf %s x$(printf " a")` → `[x][a]` (the leading space of an
expansion that is not at the start of the word delimits). Both rows are the
reason the algorithm stays **one linear scan** over the concatenated text with
a provenance vector (the parts are spans, the gaps are literal);
`IFS=,; v="a,"; w="b"` → `[a][b]` is the same fact with a non-whitespace byte.
Trimming corollaries, all pinned: the elision is at the end of the expansion
only (`IFS=,; set -- a ""; printf %s x$@` → `[xa]` — the join byte is the
expansion's last byte; `IFS=,; v="a,"; printf %s x$v` → `[xa]`), leading and
middle empties survive (`IFS=,; v=",a"; w="b"` → `[][ab]`, `v="a,"; w=",b"` →
`[a][][b]`), and a word with no spans has no delimiter bytes at all, so it
comes back as one field — which is why task #133's `expanded` gate is now
redundant and the tilde arm records **nothing**: bash never splits the
expanded `$HOME` (`IFS=,; HOME=a,b; printf %s ~` → `[a,b]`, `~/x` →
`[a,b/x]`), and `"~"$HOME` → `[~a][b]` shows the two provenances side by side
in one word. A `$@` positional glued into a larger word is a
**word boundary**: the boundary flush reuses the non-whitespace-delimiter
condition `!cur.is_empty() || trailing || i == 0`, and each arm of it is
pinned separately — flush the pending empty field a delimiter just produced
(`IFS=,; set -- "a," b; printf %s x$@y` → `[xa][][by]`), flush a leading empty
field at index 0 (`IFS=,; set -- "" b; printf %s "$@"y` → `[][by]`), and
**skip** the flush when the preceding text was a whitespace run just consumed
(`IFS=" "; set -- " " b; printf %s x$@y` → `[x][by]`). The end-of-word case
needs the positional's quote bit on the boundary: a quoted positional ending
the word keeps its (empty) field (`IFS=,; set -- a ""; printf %s x"$@"` →
`[xa][]`, two empties → `[xa][][]`) while the unquoted join drops it (`[xa]`).
A boundary is *not* needed in the whitespace-run look-ahead: a byte the run
consumes can never flush (`cur` empty, `trailing` false, `i != 0`), and
boundaries only exist for a quoted `$@`, whose positional bytes inherit the
trigger's quoted mask bit — so the mask test already stops the run there. That
guard was dead code and an equivalent mutant; task #222's review deleted it.
The two `$@` **code paths** — the whole-word form (`substitute/words.rs` →
`substitute::positional::expand_positional_word`, per-positional splitting)
and the embedded form (`substitute/dollar/at_star.rs`, spans + boundaries) —
are the drift risk of this design: they are not shared code, so pin both
spellings side by side (`"$@"`, `""$@`, `"$@"y`, `x"$@"y`, `x$@y`, `x"$@"`) in
`tests/positional.rs::whole_word_and_embedded_dollar_at_paths_agree` and never
move a pin to match fdshell's output — every expectation in task #222's tables
was re-measured in bash 5.3.9 first.

## A second table for one fact is how a documented flag goes missing

`options.rs::OPTIONS` carries each option's `set` short flag in its third
field (`(b"noclobber", NOCLOBBER, b'C')`, `(b"ignoreeof", IGNOREEOF, b'i')`),
and `options::flags` prints exactly those bytes for `$-`.
`set_short.rs::flag_bit` kept a **second** table for the same fact — a match
over `e u f v x` — and it was the one `set` consulted. So `set -o noclobber`
worked, `set -o noclobber` put `C` into `$-`, and the flag `$-` advertised was
rejected by the very word that sets it: `set -C` → `set: unknown option '-C'`,
rc 1, where bash enables noclobber; `set -i` likewise. Task #231 deleted the
duplicate: `flag_bit` now asks the table (`options::flag_lookup`), so the
cluster's accepted bytes **are** the table's third field, and auditing every
non-zero one of them is mechanical — it yields `e u f v x C i`, i.e. `-C`
(noclobber) and `-i` (ignoreeof) come for free, as does any flag a later
option adds. `-i` is accepted with fdshell's own meaning where a
non-interactive bash rejects it (`set: -i: invalid option`); that divergence
is documented in the README rather than carved out, because a carve-out would
reintroduce a parser-side list. The diagnostic trap is worth remembering too:
before the cluster parser existed (task #142) a rejected short-flag word fell
through `run_set` and went to the external lookup, so `set -C` under a
relative `PATH` reported `failed to resolve command path: "set"` — a missing
builtin flag surfaces as a *path* error, and the symptom names the command,
not the flag. **Rule:** when two modules encode one fact, make one of them
read the other, and pin the **correspondence** between the two, not each
side's own view —
`options/tests.rs::every_table_short_flag_is_accepted_and_unique` asserts
every table entry with a short flag resolves to its own bit, that no byte is
shared by two options, and that the accepted set is exactly those bytes, so a
table entry the parser would reject fails there rather than in a user's shell;
the observable side is pinned by
`set_short/tests.rs::table_short_flags_are_flag_words` and
`tests/set_opts.rs::short_noclobber_flag_blocks_overwrite`.

## A keyword block after `&&` is a cond part: the group rule applies verbatim
The segment scanner's run-start scorer (`first_word_end` + `keyword_delta` on
the run's first word) is **not a command-position scorer**.
`true && while :; do echo hi; break; done` scored the run
`true && while [ … ]` only at its first word `true`, so the block was not
recognised, the block's own `;` split the run, and `while [ 1 ]` reached
`tokens_to_loop` without its `do`/`done` (`expected 'done'` rc 1). The rule
already existed —
LESSONS "A group after `&&` is a cond part: skip its span, never flush the run before it"
— and applies verbatim to keyword blocks and `name() { … }` definitions: the
three-way classification `segment/group.rs::group_at_run` (run start → the
block path owns it; cond part mid-run →
**skip the span whole inside the run**; argument position → word data) must be
applied by the segment scanner (`segment/block/midrun.rs`, the twin of
`skip_group`), by the cond layer (`cond/boundary/block.rs::word_delta`), and
by the block executors — three layers, one rule; pin the tri-state
classification per layer.

Four edges the twin rule carries:

1. **The span end is the closer's run *separator*, not the run end.**
`comment::scan_block`'s run end swallows the `;` written after the closer
(`true && while … done; echo tail` loses `echo tail`: the whole rest of the
line joins the block statement and the tokenizer stops at the first `;`).
Resume at the byte `scan_block`'s `start` minus one — the `;`/`\n`/EOF closing
the closer's run — so the statement ends at the closer's separator and
everything between the closer and that separator (`done && echo y`) stays in
the run for `cond` to re-split (measured: `hi` `tail`; `hi` `y`).
2. **The `time [-p]` prefix must be stripped by the mid-run scorer too** (see
"A statement-prefix keyword must be transparent in *every* first-word
scorer"): `group_at_run` strips it on both sides of the run, `opener_len`
measures the keyword behind it, and the scan seed adds `time_prefix_len`. Pin
the three spellings mid-run (`&& time while`, `&& time -p while`,
`&& time time -p while`) and pin the `{` twin (`&& time { …; }`) to the group
arm, not to `midrun`.
3. **Sharing the length rule needs the boundary check.** The extracted
`opener_len` (seed of the keyword scan, shared by `keyword_block` and
`midrun::skip`) must reject glued keyword prefixes (`whileish`, `iffy`) with
the same boundary rule `keyword_delta` scores with, and answer `None` for the
group brace (`segment/group.rs` owns `{ …; }`). A measured length on a
`starts_with` prefix seeds the scan inside the word, and the scan then
swallows the rest of the run.

4. **The mid-run scorer must *call* `keyword_delta`, not parallel it.** The
span's gate is the shared run-start scorer, not the length: `opener_len`
measures a word, only the scorer says whether that word opens a block. `wait`
is the proof — `opener_len` answers `Some(4)` for the POSIX builtin too, and a
span over it swallows the whole rest of the run **harmfully**: the cond layer
re-splits `&&`/`||` only, never a `;`, so `true && wait; echo tail` printed
nothing with rc 0 and no diagnostic, and
`while :; do true && wait; echo tail; break; done` hung, because the swallowed
text held the `break` (bodies are re-scanned, so mid-run applies inside them).
Take the keyword branch only on `keyword_delta == Some(1)` (`span_end`): the
event-case `wait` (pattern keyword behind it) keeps its span, a `wait` that
opens no block stays **word data** and the run splits at its `;` as it did
before the mid-run rule. The same gate is what keeps a `name()` word with no
`{` body word data — the run-start path requires `scan_function_block` to
match, so the mid-run path requires the brace body to exist. Pins:
`segment/block/midrun/tests.rs::the_scored_gate_keeps_the_builtin_wait_word_data`,
`tests/cond_blocks.rs::builtin_wait_mid_run_stays_word_data` and
`event_case_wait_mid_run_keeps_its_block_span`,
`tests/loops.rs::mid_run_builtin_wait_keeps_the_loop_body` (bounded: a
regression must panic with the script, never hang the suite),
`tests/wait.rs::builtin_wait_after_a_cond_operator_stays_the_builtin`.

Pins: `segment/block/midrun/tests.rs` (tri-state, openers, agreement, the
scored gate, `time`, function definitions, unclosed → resume = end of input,
quotes, comment, brace words),
`segment/tests.rs::midrun_keyword_block_stays_one_statement_in_the_run`,
`tests/cond_blocks.rs::operator_adjacent_to_a_block_makes_the_block_a_cond_part`
and its siblings.

## A run reset must clear `word_active`
In `cond/boundary.rs` the `;`/`\n` arms reset `run_start` (the group/keyword
counters' command-position anchor) — and *only* that. `word_active` stayed
`true` from the last word of the closed run, so a closing keyword written at
the start of the next physical line was not at a word start, never reached
`block::word_delta`, the block depth never returned to 0, and the operator
written after the multi-line block was swallowed into the block's text:
`while :; do / echo a / break / done && echo x` printed `a` only (bash gates
the tail on the block's status and prints `x`). The tell is the indentation:
the indented block (` done && echo x`, closer preceded by a space) worked, the
unindented one did not — the space made the scanner `advance` over it, which
cleared `word_active`, and the closer scored. Rule: every arm that starts a
new run (`;`/`\n` and the heredoc body-skip) must start a new word:
`state.word_active = false`. Pins:
`cond/tests.rs::line_start_closer_scores_the_blocks_trailing_operator` (both
indentations, the `if` twin, the nested multi-line row) and
`line_start_words_keep_the_closer_and_argument_gates` (stray closers clamp at
0, the argument-position gate keeps `echo if` word data at a line start too).
The heredoc arm's clear is bookkeeping symmetry: the block rule is off on any
`<<`-carrying text, so that arm's clear is not observable through `word_delta`
(its observable behavior — resuming past the delimiter line — is pinned there
as well; the arm's mutation follow-up is task #248's).

## An empty block arm body is a parser rule, not a syntax nit
bash requires a non-empty `list` after `then`, after `elif … then`, after
`else` and after `do` (`if x; then; fi`, `while x; do; done`, `for i in a; do;
done`: bash 5.3.9 rc 2, measured). An empty `do` body is not a cosmetic
defect: `while true; do; done` is an **unbounded loop** the moment the body is
empty — the condition stays true and the no-op body returns, and nothing at
run time bounds it (it hung to the 3 s measurement timeout). Grammar rules of
the form "the grammar requires a non-empty list" therefore live in the parser,
never in the executors: one helper (`parse/semi.rs::block_body` beside
`trim_semi`) is called at the five arm-body sites (`if_block.rs`, `elif.rs`,
`while_block.rs`, `for_block.rs`) with one plain `ParseError` variant per
keyword so the message names the arm to fill in. The tokenizer drops comments,
so a comment-only body is an empty range and is rejected — exactly bash's rule
(a comment is not a command). Two boundaries are load-bearing, cf.
"Redundant boundary ±1 produces equivalent mutants": the `first_end - 1` in
`tokens_to_if` is what makes the glued form `if a; then b fi` an empty `then`
body, and `while_block.rs`/`for_block.rs` must **not** gain such a `-1`
(`done_idx` is the closer's own index and `trim_semi` eats the `;`). The rule
is scoped: `case` clause bodies stay allowed empty (`case x in a) ;; esac` is
bash rc 0), and the `is_empty` filter on `IfBlock::else_body` became
unreachable once the empty `else` body is an error — a guard that can never
fire is an equivalent-mutant source, so it was deleted, not kept "defensive".
Sibling forms deliberately left open (measured, filed): `case x in a) esac`
(#300, **closed** by the entry below — bash allows that arm), missing `;`
before `done`/`fi` (#301, **closed** by the closer-rule entry beside
"One clause rule, three scorers" — bash's rule plus its compound exception),
empty function body (#302), redirect-only command (#303, **closed** by the
entry "A statement of redirections **is** a command"). Pins: `parse/tests.rs`
(`empty_then_body_is_err`, `empty_elif_body_is_err`, `empty_else_body_is_err`,
`empty_do_body_is_err`, `for_semi_before_done_reports_before_the_empty_body`,
`empty_condition_pins_the_body_message`,
`non_empty_and_case_bodies_stay_green`) and `tests/block_bodies.rs` (every
form rc 1 with its message; the two empty-`do` hang forms under the bounded
child so a regression panics, never hangs; the heredoc arm-body pins; the
bash-parity green pins).

The **condition** sibling closed the same way (task #299): bash rejects an
empty `if`/`elif`/`while`/`until` condition (rc 2) and an empty condition is
**true** at run time, so `while ; do echo x; done` ran forever. One helper
`block_condition` **beside** `block_body` is called at the three condition
sites (`semi.rs::span_verbatim` for the `if`, `elif.rs`, `while_block.rs`),
each with the keyword family's **existing** variant — `missing condition` for
`if`/`elif`, `expected condition` for the loops — so no variant was added and
the two that were unreachable became live. Two rules came out of it.
**Test the trimmed slice, never the raw one**: the raw slice between the
keywords always carries POSIX's `;`, so a raw `is_empty` never fires, and the
`&`-only slice (`if & then`, `while & do`) is raw-**non**-empty / trimmed
empty — that is the row that pins the choice (and the `&` is cut by
`trim_condition`, not by the rule).
**The minimum reachable index is the bound**: `while_block.rs` carried
`ensure!(do_idx >= 2, ExpectedCondition)`, dead code, because
`find_preceded_by` only scores a keyword preceded by a `;`/`&` and token 0 is
the block's own keyword, so 2 is the smallest reachable `do_idx` — a `>= 2`
guard can never fire and `while ; do` walked straight through it (the
"redundant boundary ±1" pattern read from the other side: a guard at the
minimum is as dead as one past it, and deleting it is the fix, not keeping it
"defensive"). The rule stays scoped: a `for` **word list** may be empty
(`for i in; do …; done` iterates zero times, bash rc 0), a `case` word is not
a condition (its own rule, task #415, is the paragraph below), and the arith
clause's empty condition is true in bash, so `for ((;;))` is untouched. Pins:
`parse/tests.rs` (`empty_if_condition_is_err`, `empty_elif_condition_is_err`,
`empty_loop_condition_is_err`, `non_empty_conditions_stay_green`),
`parse/semi/trim/tests.rs` (`block_condition_rejects_a_trimmed_empty_slice`)
and `tests/block_conditions.rs` (every form rc 1 with its message; the loop
forms under the bounded child — the empty condition is true, so the regression
is a hang; the neighbouring leniencies green).

The **`case` word** closed the same way (task #415): POSIX #2.9.1's
`case_clause` production requires a `word` between `case` and `in`, so bash
rejects every spelling whose slot trims to nothing (`case; in`, `case ; ; in`,
`case` + newline `in`, a comment-only word — all rc 2, measured) and fdshell
answers its own `case: empty word` at rc 1. The same **trimmed**-slice test as
above, with the span gate on the other side: a quoted empty pair and a quoted
`";"` are **words**, so `case "" in esac` and `case ";" in esac` stay green,
as bash leaves them at rc 0. `block_condition` is **not** called there — the
`case` word keeps the plain `trim_semi` (the `& ;` glue is statement text, and
a word slot is not a condition), so the guard is the builder's own. Pins:
`parse/case_block/tests.rs` (`the_empty_word_is_the_word_error`) and
`tests/case.rs` (`an_empty_case_word_is_a_parse_error`).

## A `case` arm is a command list: empty at `esac`, and its stray `)` is the missing `;;`

bash's `case` grammar reads an arm body as a command sequence; every rule
below comes out of that one place (measured against bash 5.3.9):

- **An arm may be empty**, closed straight at `esac` (`case x in a) esac` rc
0; so
  is an empty **last** clause). Deliberate opposite of the
`then`/`elif`/`else`/`do`
  rule of the entry above: `parse/semi.rs::block_body` is **not** called for a
  `case` arm and must not be. An empty **clause list** is not this rule's
empty body
  (task #415's guard is one slot earlier; bash accepts the newline spelling,
rejects
  a real `;`). A pattern list ended *by position* misreports
`case x in a) esac` as
  `case: missing ')'`; the fix is the flag the position was imitating
  (`ensure!(closed_paren, CaseMissingCloseParen)`, set at the `)` break): the
  tokenizer turns a newline into a `;` token, so a position test hides a shape
a
  flag test catches.
- **A depth-0 `)` in the arm region — bounded by the `;;` **window**, so the
next
  clause's own pattern parens are never in scope — is judged** by the shared
machine
  ("One clause rule, three scorers"), in this order: a predecessor word in a
  **word-list place** (`Place::Pattern` behind `in`, `Place::Words`) is the
arm's own
  pattern paren and passes; a command-position predecessor that is not an
operator
  token is the clause pattern paren of the missing `;;`
(`case x in a) b) ;; esac`
  answers `case: missing ';;' between clauses` — task #300's arm, no caret);
  **everything else at depth 0** — behind an **argument** (`a) echo hi) ;;`),
behind
  an **operator token** (`| )`, `& )`; the `;& )` row is **gone** — task
**#420** made
  the `;&` behind the arm's `)` the terminator, so the paren is past the
window and
  the verdict comes from the next clause's empty pattern list) or with
**no word before it at all**
  (`a) ) ;;`) — is a paren the command list cannot take (bash rc 2): fdshell
rc 1,
  `case arm: unexpected ')' — a command list cannot take a paren` — task
#419's arm,
  pinned by **text**, riding with a caret at the judged token's span start
(the
  mechanism `report_unbalanced_quote` uses; the layer that detects owns the
message;
  the sibling keeps no caret). The `i > 0` guard belongs to task #300's arm
only.

Five facts carry the gates. (1) The **place gate**: `opens_groups` — the arm's
own paren depth (definer `f(`, subshell `(cat`, the mid-word **array literal**
`m=(1`: every group-opening `(` byte, read through the token's **quote mask**,
so a quoted `(` is word text and an **escape pair** is one literal byte) — is
asked only in command position, where bash's grammar recognises `(` as an
operator; an argument-position word contributes no openers (the paren behind
`echo (b` is a depth-0 candidate), while `a) (echo sub) ;;` (bash rc 0, task
#316's shape) closes the group the arm opened itself. The gate is the call
site's; the counter's byte contract, its hand-written-mask tests and the
unconditional decrement stay its own. (2) The **`((` region owns two closers**
(bash's arithmetic command is `(( … ))`): `a) ((1)) ;; esac` is rc 0, each
closer consumed in order, every other token inside the region data. A `((`
word **outside** the region — the clause's stripped first pattern — seeds the
walk with the closer the production did not spend, so
`case abc in ((a*)) echo m` stays accepted while `case abc in (a*) ) echo m`
is refused. A region that never closes swallows later parens (a closer can sit
glued inside a word): pin as measured, do not chase. `((` is **not** an
`opens_groups` paren at a word's edge (`m=$((1))` is one word; counting its
parens would hold the depth above 0 and swallow the clause paren of
`a) m=$((1)); b) ;; esac`, bash rc 2, like `a) ((1)); b) ;; esac`). The old
operator-rescue of the region's second `)` died with the two-closer count. (3)
The operator-predecessor test stands for task #300's arm: a `)` behind
`;`/`|`/`&` closes that operator, never a pattern list — those rows answer
with the new variant now. (4) The span gate `keyword_word`, the same one the
keyword scorers open with, for a quoted `")"` (an escaped `\)` keeps its pair
in the word text). (5) **The neighbouring word is not enough** (a byte test on
one token sees the tokenizer, not the command — `a) g() ( : ) ;; esac` is bash
rc 0) and **the word's two edges are not enough either** (the array literal's
`(` is mid-word): the scan counts the arm's own opens and closes over every
byte and its mask. Two cheaper rules were measured and rejected: a whole-arm
`((` exemption loses `case x in a) ((1)); b) ;; esac` (bash rc 2), and
"any `)` in an arm is an error" rejects `case x in a) (echo sub) ;; esac`
(bash rc 0) — it survives only with the place gate. One shape the tokenizer
**cannot** show: a quoted backslash enters the word as a *pair* of quoted
bytes (`'\'(x)` and `"\\"(x)` are both the word `\\(x`), and skipping the pair
one byte at a time lands on the same byte as one jump of two — the kill is a
direct call on the counter with a hand-written mask (`[Quoted,
Unquoted, Unquoted]` — `MaskBit::from_quoted`): a quoted `\` consumes nothing
behind it, an unquoted escape pair consumes its second byte. Running an array
assignment was task **#422**'s word-model half and **landed** there (the
region is assembled at the token level in `parse/array_literal.rs`, the
elements live in `state/shell_arrays.rs`, the reads are
`substitute/array_fields.rs` — the arm's `m=(1)` is an assignment, nothing
dispatches the literal's `)`); the **parse** gate is this rule's.

Two layer facts. **A heredoc body is never in the region**:
`parse/token/statement.rs::tokenize_statement` blanks it, so
`case x in x) cat <<T` newline `x)` newline `T` newline `esac` prints `x)`
verbatim at rc 0. **The scan layer is a separate traversal**, so a shape is
answered by the layer whose word unit holds it: the tokenizer splits `b` `)`
`esac`, so the clause walk reads the spaced spelling, while the byte run gets
`b)esac` whole and reads the closer from the word's **interior** — the
inside-word payload of `keywords/position/paren.rs`, consumed by
`comment/depth_delta/word_step.rs::word_step` beside the cond pair's, scored
at the word's own place so the place, kind and stray-closer gates keep firing,
one score per word with the word-start row winning, and the arithmetic
region's `)` still region bytes (task #396). Bash parity follows for every
glued-closer spelling, and the word-list half keeps its own rows: a
closer-shaped **pattern** stays word data (`case x in done) echo p;; esac`
matches the word `done`) and `case x in esac)esac` keeps its measured rc — the
two granularities of
LESSONS: "A word-list rule lives at **two granularities**". The lenient
brace-protection walk of `case_block/literal.rs` already accepted the shape
and stays lenient (pinned there, so the two traversals of one `case` line
cannot drift apart; its `echo ";" b)` row pins the *literal walk's* indices,
not the rc). Pins: `parse/case_clause/tests.rs` (the `esac`-closed clause's
shape, the missing-paren/empty-pattern verdicts that stayed, the `((`
production word), `parse/case_clause/stray/tests.rs` (every gate, called on a
token region directly) plus `stray/verdict/tests.rs` (the classification arms,
the place gate, the seed), `keywords/position/paren/tests.rs` and
`comment/tests.rs` (the closer payload, its gates, the one-score guard),
`parse/tests.rs::case_*`, `parse/case_block/tests.rs`,
`parse/case_block/literal/tests.rs` and `tests/case.rs` (the bash-parity
table; runnable rows byte for byte; the accepted leniencies —
`case x in a) ; esac`, the `&` closer, the closer-shaped word in an arm, the
quoted-backslash arms; the refused family is
`a_paren_the_arm_command_list_cannot_take_is_refused`, the glued closer is
`a_closer_glued_behind_a_pattern_paren_closes_the_block`). The `;&` closer and
the `;& )` rows are not here any more: the clause-terminator family finished
in task **#420** and they are pinned there
(`tests/case.rs::the_semi_and_ampersand_clause_terminators_run_the_next_clause`,
`tests/case.rs::the_glued_only_boundary_stays_as_measured`,
`parse/case_clause/terminator/tests.rs`). The subshell half of the family
**landed** in task **#316**: `( … )` is a real compound, and a `case` clause's
`)` inside one is read by the subshell closer scan's place gate (the #418
arm-level rule and #422's word-model half stay as pinned there — the arm's
`m=(1)` is an assignment, pinned in `tests/arrays.rs`). **Follow-up (task
#750):** when `(` becomes an operator token, the two **byte readers** of
`stray.rs` — the `((` region rule and the `opens_groups` **depth counter**
(mid-word `(` bytes included) — move to the token list, so a subshell's
`(`/`)` pair becomes operators there and `(w`/`f(`/`m=(1` stop being word
bytes; the classification reads the token-level machine already.
## A definer word makes its body brace a group opener for the cond layer
`f() { echo a && echo b; }; f` split at the body's `&&` because the cond-list
group counter (`cond/boundary.rs`) judged the brace by the *run* rule alone:
`group_at_run` accepts an empty run, a run ending with `&&` / `||`, and a
`time [-p]` prefix made transparent in both — and a definer word (`f() `,
`function f `) in front of the `{` is none of those, so the brace was word
data, the depth stayed 0, and the body's operator cut the definition in half
(`function definition is missing a closing brace` rc 1). The fix is the `time`
transparency's twin (`segment/group/prefix.rs::definer_at_run`, consumed by
`cond/boundary.rs` through `segment/group/depth.rs`): a `{` is a group opener
when the run before it is exactly the definer words (`definer_len` in
`keywords/function.rs` — one implementation with `function_def_name`) plus
`(`/`)`/whitespace filler.

Three decisions the rule carries:

1. **The layers need *different* answers, so `group_at_run` stays untouched.**
   The segment layer asks "may I flush what precedes the brace as a
   statement?" — with a definer: **no** (flushing `f()` as a command means the
   definition is never claimed). The cond layer asks "is this brace's text
   opaque?" — **yes**. Folding the definer into `group_at_run`'s `Some(true)`
   answers the first question wrongly; the asymmetry is the rule, and the doc
   comments must say so.
2. **The run rule is strict: word filler never joins a definer run.**
   `f() echo { a && b; }` and `f() x( ) { … }` are bash syntax errors (rc 2);
   a loose "definer prefix" rule would turn fdshell's visible rc 1 parse
   error into *silent* acceptance (the no-`&&` twins already run rc 0). The
   `(`/`)` filler allowance is byte-permissive exactly as far as the parse
   layer goes (`function f ( ) {`, `f() ( ) {` are accepted there, LESSONS
   "Byte-level definer words must be the tokenizer's tokens"); `f ( ) {`
   (POSIX split parens) stays rejected and its operators stay visible.
3. **The definer's brace scores 0 in `block::word_delta` — count it in the
   group arm only.** Routing the definer through `block_depth` would score
   `+1` for the definer *and* `+1` for the body's `{` against a single `}`,
   the counter never returns to 0, and `f() { echo a; } && echo b` (a green
   pin) stops splitting. The `{`/`}` pair is naturally balanced in
   `group_depth`; keep its `+= 1` unclamped and the closer's
   `saturating_sub().max(0)` (LESSONS "A `max(0)` clamp on the closer does
   NOT make `+=`→`-=` on the opener equivalent").

Mutation kills (unit, `cond/tests.rs`): the counted-open / counted-open /
closer / operator row kills the opener's `+=`→`-=` (the inner `{` is counted
only after the `;` run reset, so the true depth at the body `&&` is 1, the
mutated depth 0); the word-filler row kills the filler test's `all`→`any`.
Pins: `keywords/function/tests.rs::definer_len_*`,
`segment/group/prefix/tests.rs::definer_*`, `cond/tests.rs::definer_*` and
`operators_around_a_definition_split_the_list`,
`tests/cond_blocks.rs::definer_body_operators_keep_the_definition_one_part`
and `definer_with_cond_operators_around_it_splits_the_list`,
`tests/group.rs::definer_body_keeps_the_nested_group_depth`.

## A block's closing keyword has a rule of its own: `;` before it, except after a compound command

POSIX #2.9 puts a command-list terminator in front of a block's closing
keyword and bash enforces it (rc 2), while the terminator
**after a compound command** is optional: `while :; do if :; then :; fi done`,
`if true; then { echo a; } fi`, `while false; do case x in a) echo c ;; esac
done`, `for i in a; do if :; then echo f; fi done` are bash rc 0 (5.3.9) and
every one was an rc 1 *missing closer* in fdshell. The fix's **shape** is the
lesson: one predicate, read at the scan and at the builders, that knows both
halves.

- **Scan side** (`keywords/position.rs::after`): a closer
**in command position**
  restarts command position, gated on `Place::Command` so a closer-shaped
  *argument* (`echo fi`) leaves the place alone. `after` is read by four
scorers
  ("One clause rule, three scorers"), so the block-span scan
  (`parse/semi/closing`), the cond-boundary counter (`cond/boundary/block`),
  `comment/depth_delta` and `parse/case_clause/stray` gained the mid-run and
  pipeline-stage parity **in the same commit**: a builder-side fix alone
cannot
  reach `true && while false; do if :; then echo y; fi done`, whose *span* the
  byte scans own, and a scan-side fix alone rejects every bash-accepted form
  (`for`'s `;`-only ensure already mis-rejected `… fi done` once the closer
was
  found).
- **Builder side** (`parse/semi/preceded.rs::is_closer_predecessor` +
  `ensure_before_closer`, called at the `if`/`while`/`for`/`for ((…))` and
  function-definition sites (task #424): a
  terminator (`;`, the newline token, the plain `&`) **or** a closer keyword.
  `keyword_word`'s raw-span gate keeps a quoted `"fi"` out, and the glued
  `}>f`/`esac>f` words out — bash rejects `while false; do { :; }>f done` rc 2
and
  the token test says no, so that row stays rc 1. The **group** arm reads the
same
  predicate since task #425, through its comment-extended one
  (`group_block/comment.rs::terminates_closer`) — the shared set is its base,
and
  the comment-closed line is the group's extra half (LESSONS: "A
comment-terminated
  line ends a brace group's body, and no keyword block's").
- **The clause keywords carry the same gate**, read from the transition side:
  `if`/`while`/`until` and `then`/`do`/`else`/`elif` restart command position
only
  where they are not an argument, so the `else` of
`if true; then echo a else fi`
  is `echo`'s word and the `fi` behind it stays data (bash rc 2, fdshell rc 1,
its
  own missing-closer message). The guard is `!Place::Data`, **not**
  `== Place::Command`: the `case` word list (`Pattern`) keeps the old row,
because
  the glued pair-payload rows of `after` read the place the pair set and a
list
  ends at its own `)`; narrowing the guard to `Command` breaks those pins.
`in`
  stays ungated — the closer-shaped word of a `case`/`for` list is the
word-list
  rule's, not this one's.
- **Message ownership**: the check runs **after** the condition (so
  `if ; then; fi` keeps `missing condition`) and **before** the bodies, so a
  closer glued straight behind a clause keyword reports the missing `;` and
not an
  empty body. Four forms moved message, none moved rc: `if true; then fi`,
  `if a; then b; elif c; then fi`, `if a; then b; else fi`,
`while true; do done`
  — `for`'s `expected ';' before 'done'` pin was the precedent. Every form
with a
  real `;`/newline in front of the closer keeps the empty-body/condition
message:
  a real `;` is the whole difference between the two rules.
- **The `;;` rows are *not* this rule's.** An empty *token range* is rejected
and
  a `;;` token is not empty, so `if true; then echo a ;; fi` stays rc 0 (bash
rc
  2); `tests/block_closers.rs` pins the split so it is visible.
- **A body that never runs is never parsed — the rule's own side effect.** A
block
  body is parsed only when it runs, so an unparseable nested block inside a
body
  that never runs is closed by the compound exception and its inner parse
error
  never surfaces: `while false; do for i in a do :; done done` and
  `while false; do if true; then fi done` are rc 0 here, **bash rc 2**. They
are
  exactly the false rejections this rule exists to remove, so no code fix
here;
  the pin `tests/block_closers.rs::a_never_run_body_is_never_parsed` names the
  owners of each half (the word lists, the opener/closer pairing, and the
  lazy-body-parse family for the message). Lesson for the rc-identity audit of
a
  *closer* rule: count the `(bash≠0, old≠0, new=0)` rows as their own category
—
  the parity-gain and regression categories leave this class invisible, and a
"0
  regressions" claim then reads as more than it measured.
- **A gate change moves the pins that imitate the old shape.** The
  `cond/boundary/block/tests.rs` pins recording the *transition* — "an
  `if`-shaped argument puts the *next* word in command position" — flipped
with
  the closer gate (`while :; do echo in done; …` went from a hang to rc 1). A
  scorer pin of the ungated shape is not a parity pin: gate the rule once and
the
  pins imitating the old shape must follow.
  `tests/group.rs::literal_brace_argument_in_a_block_body` moved its stdout
and
  message (rc stays 1, `expected ';' before 'fi'`) with the brace gate
untouched
  (a `}` behind `echo` is still data, `echo {` still prints `{`) — the closer
rule
  simply answers first, and the divergence from bash (rc 0, prints `}`) is the
  same accepted one.

- **A dangling operator at a body's end is invisible to this gate:** behind a
  `||` at a line end the closer's predecessor is the newline's `;` token
  (LESSONS: "A `;` token is a newline in disguise"), and the leniency sits one
  layer below, in the empty part `cond/part.rs::run_part` answers `Ok(None)`.
  Bash **accepts** an operator at a line end, and the continuation is decided
one
  step earlier, in the scan: the newline behind a top-level `&&`/`||` is part
of
  the operator token (POSIX #2.9, task #492), so this leniency never sees a
  line-ending operator — it answers only for an operator with nothing behind
it in
  the statement text it is given, and `echo a &&` + newline + `echo b` still
prints
  `a` and `b` (parity).
- **A rule that *restores* an rc a sibling task flipped is audited as a triple**
—
  owner, flipper, restorer, in the pin comment (#301 restored the rc 1 #354's
  body slice turned to 0): a two-column audit reads it as a reverted fix.

Pins: `keywords/position/tests.rs` (the closer arm, the clause gate),
`parse/semi/preceded/tests.rs` (the predecessor set, index 0, off the list),
`parse/semi/closing/tests.rs` (the walk closes behind `fi`/`}`/`esac`/`)`),
`parse/tests.rs`
(`glued_closer_reports_the_missing_semicolon_not_an_empty_body`),
`tests/block_closers.rs` (every row measured against bash; the loop forms
under a bounded child, because a mis-paired closer is a hang),
`tests/block_bodies.rs`, `tests/cond_blocks.rs`, `tests/group.rs`; task #358's
accepted side, owner named per row,
`tests/cond_blocks.rs::a_dangling_cond_operator_in_an_if_body_…` and
`tests/block_bodies.rs::a_dangling_cond_operator_before_a_block_closer_…`.
## One clause rule, three scorers: closers and openers do not share one gate

One shared state machine (`keywords/position.rs`) is consumed verbatim by
every scorer that walks block text: the cond-boundary block counter
(`cond/boundary.rs` + `cond/boundary/block.rs`, which carry a `Place` flag),
the block-span scan (`comment/depth_delta`), the parse closing-keyword search
(`parse/semi/closing.rs`), the `case` arm's stray-paren walk
(`parse/case_clause/stray.rs`), and the `case` clause's `;;` window walk
(`parse/case_clause/extract.rs`, which calls the closing search's loop as
`parse/semi/closing/walk.rs` — point 10). Two gates: the word's *place* and
the closer's *kind*. All measured against bash.

1. **The gate is place-based, and the closer's gate is wider than the opener's.**
   Openers score in `Command` only; closers score in `Command | Pattern` — the
   `Pattern` place (after `in`) is a `case` word list, whose `esac` is the
list's
   terminator (`case x in esac` is complete; `case x in if) …` is a pattern,
not
   a block). "Closers and openers share one gate" is the mutation: it kills
   `case x in esac`. Pins
   `tests/cond_blocks.rs::case_list_position_scores_closers_not_openers` +
   `keywords/position/tests.rs::closers_score_in_command_and_pattern_positions`.
   A `max(0)`-clamped depth hides the imbalance until the split lands *inside*
   the block: the gate symmetry, not the clamp, is the invariant.
2. **The flag transitions apply to *every* word, scored or not, and read the
same
   gate as the score.** A keyword-shaped argument (`echo if`) is data and
keeps
   the next word data, so it can never hand command position to a keyword
behind
   it: an unscored `if`-shaped argument moves the place to Command **only from
a
   non-argument place** (guard `!Place::Data`; a `case` word list keeps the
row,
   its `)` ends the list). Other transitions: a **closer** in command position
   restarts command position (the `;` bash makes optional after a compound
   command — see the closing-keyword entry); a glued `x)` moves the place to
   Command via the word's *last* byte; `in` moves it to `Pattern` (ungated —
the
   word-list rule's); a whole `time [-p]` word is transparent (keeps the place
—
   `keyword_delta` already strips the prefix for the score, so the double
   transparency is deliberate); `#` moves it to Data, which is what makes a
   `# done` comment line inert (no comment rule of its own).
3. **Braces are gated by the same place
rule** (task #189): `scores` counts `{`/`}` only where the grammar allows a
clause start — an opener in command position, a closer in command position or a
`case` pattern list — with a definition's body brace as the one carve-out
(`definer_body_brace`). The asymmetry (`echo done` is data, `echo }` is not) is
gone, and `tests/group.rs::literal_brace_argument_in_a_block_body` was rewritten
to the gated shape. The **byte-level** counters reach the same rule too (task
#193, `segment/group/depth.rs`), so an argument brace is word data at every
granularity.
4. **The closer's kind is the second gate.** The `i32` depth each scorer kept
is
   now a typed stack of the open blocks (`keywords::Closer`,
   `keywords::Pairing`); every scorer **seeds** it with the closer of the
block
   it enters, and a closer mismatching the innermost block scores `0` *and*
   leaves the place at `Data`, so a closer written *behind* it stops scoring —
   `while :; do echo if; fi done` never closes its `while` (the unclosed
report),
   which is the point, not a regression. `after`'s closer row is a *pairing*
row
   firing only for the innermost block's own closer, so the decision lives in
one
   predicate (`keywords/position/score.rs::closer_matches`) and no scorer
copies
   it. The stray-paren walk owns no block stack, so it passes `None` and keeps
   the unpaired row (arm-level pairing is the case builder's); the same
   `open: None` behaviour is the pinned stray-closer **clamp**
   (`cond/tests.rs::line_start_words_keep_the_closer_and_argument_gates`) — do
   not "fix" it. **Stacks are per-scorer by construction**: the block-span
scan
   pairs braces (`{ echo if; }` in a loop body — `}` pops `Brace`, `done` pops
   the loop), the cond-boundary scan never pushes `Brace` because its group
arm's
   `group_depth` owns braces. Seeding with the block's own closer makes a
`done`
   of a `case` **pattern** list a list word, so the word-list rule lands for
free
   at *both* granularities
   (LESSONS: "A word-list rule lives at **two granularities**"); the
   `esac`-shaped list word stays the list gate's own job.
5. **The gate moves *accepted* forms into the unclosed-construct class**,
where
   the run-level message is the bare unmatched-keyword EINVAL: `while true; do
   echo x done`, `if a; then b fi`, `if test fi`, `case … *) echo no esac`
report
   `parse error` rc 1 (bash rc 2). The detailed frames (`expected 'done'`,
   `missing 'fi'`) survive at the parse layer, pinned in `parse::tests`; the
   README's "unclosed mid-run construct" bullet carries the framing. Add no
new
   error variants for the degraded run-level text.
6. **The short-circuit gate's scope is the statement.** A short-circuited `||`
   chain gates bash's *AND-list*, and the first `;` at group/block depth 0
ends
   it; the scan must resume *ungated* behind that `;`
   (`cond/boundary/gate.rs::gate_end`). Two traps, each a hang: the gate scan
   inherits the boundary scan's word state, so `state.word_active` must be
reset
   at the gate start; the gate's block depth must *close* — score with the
full
   `word_delta` (the `;`/newline restarts the run at *every* `;`, inside
blocks
   included) — so a block the gated text opens ends at its own closer and the
`;`
   behind it ends the gate. A block opened by a glued pair's payload that
never
   closes swallows the rest of the line. The two short-circuit scopes are
   **deliberately asymmetric** (parity today — do not "fix" one side): a
   short-circuited `||` ends its gate at the `;` (`gate_end`), the
`&&`-failure
   path keeps skipping to the next `||` (`parts::skip_to_or`).
7. **A cond pair opens two word starts; the payload is a word.** The byte
scans
   carry this as `Glue` (head/tail strip in `keywords/position/payload.rs`);
the
   token- and run-layer scorers see the glued word whole (`a||if` is ONE
token)
   and must score the payload behind the pair themselves —
`keywords::pair_payload`
   + payload arms in `parse/semi/closing.rs` and `comment/depth_delta.rs`.
Both take the
   word's **quote mask** since task #530 (`pair_payload(word, mask)`,
   `payload(…, op_quoted)`), gated on the operator's own bytes; the byte-level
callers
   pass the neutral `&[]` and stay byte-identical. Never
   put the pair rule inside `keyword_delta` itself: it is also the *run-open*
   test (`segment.rs`, `midrun::skip`), and scoring a payload there makes
   `echo a && if …` open a block from the whole run, collapsing the midrun
   cond-part semantics. The run-open test is leading-word-only by design.
8. **There is no profile split on these shapes — do not invent one.** A probe
   claimed a "rustc codegen anomaly" at `opt-level = 0` in the payload/glue
arms
   of `keywords/position/payload.rs`, so the dev and release binaries disagree
on
   glued cond pairs and glued forms are "unpinable" in unit tests. Measured on
   glued shapes (`echo x&&if …`, `echo x||if …`, glued closers, in-block
clause
   rows): `target/debug/fdshell` and `target/release/fdshell` print
**identical
   stdout with identical rc**, and the payload/glue arms pass as plain
   `cfg(test)` unit pins. The only profile difference is error-stack's
   source-location frames (present in a debug report, absent from a release
one),
   so stdout+rc pins are profile-independent; `package.nix` sets **no**
   `opt-level` at all. The probe's "miscompile" *is* the rule: a pair payload
   behind data is deliberately `Place::Data` (`after`'s place rule scores the
   payload of a pair glued behind an argument word as an argument; the
pipeline
   `|` twin sits on the command side with its stage arm — the place is a rule,
   not a fixed answer), so a probe expecting `Command` behind `Place::Data`
   asserts the divergence away and fails: a test bug. Pin the place the rule
   sets; never exempt a shape from unit pins on a toolchain excuse.
9. **A closer of a foreign kind written in a body is word data, so the body
keeps
   its tail** — point 4's typed pairing, which closed the type-blind pairing
   class where one `block_depth` let any closer close any block (worst row
   `while :; do echo a | case x in a) echo y;; esac; break; done; echo after`
   ran forever, rc 124, where bash exits 0 printing `after`). Such rows run at
   rc 0 printing their body — and the word stays an argument only while it
*is*
   one (`echo fi`, a `case`/`for` word-list word, `failed to resolve command
   path: "fi"`, rc 127 in the body) where bash refuses the line at rc 2. Task
    **#436** closed the other half: a closing keyword word in
**command position**
   with an **empty** pairing — the scan's own top level — closes no block,
bash's
   grammar has no command that is a lone `fi`/`done`/`esac`, it refuses the
line
   at rc 2 and runs nothing, and fdshell answers at its house rc 1 with the
closer
   named (`stray '"'"'fi'"'"' — it closes no open block`, plus a `Suggestion`)
and nothing
   run. The decision is a read of **this** stack and of the **one** keyword
table,
   never a second rule, and it moves no score: `Pairing::decision` answers
   `Paired`/`Stray` and `Pairing::apply` keeps the arithmetic exactly as
before, so
   the mismatch arm (a block of another kind open) stays word data — it only
says
   the scanner did not pair the word, and those rows are bash rc 0. Task
**#467**
   implemented bash's rule for a lone `}` (measured against bash 5.3.9 rc
2,
   nothing run; house rc 1): the decision answers the brace like the other
   closers, and the boundary moved from `decision` to the **two ask-sites** —
the
   run path's mark (`segment/marks.rs`) asks it directly and is where the
stray `}` reports,
   while the `comment` walk's recorder `Pairing::observe` keeps not recording
   braces (its pairing counts exact brace words only, so a glued definer's `{`
   keeps no depth and a glued body's legitimate closer would read as stray).
   The score is still untouched by all of this.
   With no closer of the block's own kind left the
   line is the "unclosed mid-run construct" report. Two shapes stay divergent
   **by rule**, both pinned: a body whose **own** closer ends it above the
   `break` runs forever — **bash parity** where the line has no second closer
   (`while :; do echo while; done; echo after` hangs in bash too) — and the
rows
   that keep a second closer of the block's kind now report (they ran forever
   before, which was the acceptance divergence; bash rc 2 both ways). Pins
   `tests/cond_blocks.rs::a_stray_closer_in_command_position_reports`,
   `mismatched_closers_in_a_loop_body_are_word_data`,
   `a_mismatched_closer_that_leaves_no_closer_is_a_parse_error`,
   `a_closer_shaped_case_pattern_list_word_is_a_word`,
   `a_loop_body_that_never_returns_is_bash_parity` (the hang **is** the
parity:
   terminating these rows is a regression),
   `a_loop_body_that_never_returns_reports_where_bash_refuses_the_line`,
   `keywords/pairing/tests.rs::the_decision_reads_the_same_stack`,
   `comment/tests.rs::the_scan_records_a_top_level_closer`; the README's
   "Conditionals and loops" pairing paragraph carries the disclosure. Disclose
   the family by rule and pin a sample — the sample is never the extent (a
   sweep's count is a lower bound). `Place::Pattern` pays the same
type-blindness
   for `case x in esac`: a `done` in a `case`/`for` *list* is a pattern word,
not
   a closer, and the seed carries the `case`-**pattern**-list half for free
    (`case x in done) echo p;; esac` reaches its real `esac`, rc 0 = bash
parity);
    the rest of the list rule is the word-list entry's.
10. **A `;;` window is the arm's only *at the arm's level*** (task #418): the
    `case` clause walk's separator search reads this very state machine — seed
+
    `List::Case` + `Place`/`after` + `Pairing` — and the only difference
between
    it and the closing-keyword walk is the **stop predicate**, so the walk is
one
    function (`parse/semi/closing/walk.rs`), not two copies: the closing
search
    stops where the pairing empties, the clause walk at a `;;` window where
the
    pairing is back at its **seed** (its own level). A `;;` inside a nested
    `case`/`for`/`while`/`if`/`{ …; }` belongs to that block and ends *its*
arm,
    so the outer arm takes the whole nested clause. The pairing counts keyword
    openers and exact brace words only; definers, array literals, `((` and
    subshell parens are word bytes and keep no depth, which is why a `;;`
inside
    a *subshell* in an arm stays unfixed by this rule. The predicate is asked
at
    the payload's apply **and** at the end of every token, because one word
can
    score and carry a payload at once (`{&&fi`: opener + closer) and the
window
    sits on separator words, which score nothing. The stray walk's bound is
the
    same window, so a nested block's own pattern parens are in its scope: the
    nested clause right behind `in` is word-list data (unchanged), a
**second**
    nested clause is not — its pattern sits in command position and the stray
rule
    answers where bash runs both clauses (measured, pinned as a divergence).
    Pins:
    `parse/case_clause/tests.rs::the_window_search_skips_a_nested_block_s_own_window`,
    `keywords/pairing/tests.rs::depth_is_the_level_the_walk_reads`,
    `parse/case_clause/stray/tests.rs::the_window_test_reads_the_region_it_now_spans`,
    `tests/case.rs::a_nested_block_in_an_arm_keeps_its_semi_semi`,
    `parse/semi/closing/tests.rs::closing_index_walks_the_block_depth`.
11. **A clause keyword is the builder's own *at the builder's level*** (chore
    #544, kills #556/#558): the "what may precede a clause keyword" search
    (`parse/semi/preceded.rs::find_preceded_by`) is a consumer of that same
walk,
    with the `;;` walk's stop test — `depth == seed` — and the seed pair each
    caller already feeds its own `up_to_closing` (`for` keeps `List::Words`,
the
    others `List::Plain`). A needle keyword written *inside* a nested block
belongs
    to that block, so the builder takes the outer one: `if if true; then :;
fi;
    then echo y; fi` answers the **outer** `then`, `while for x in 1; do
false;
    done; do :; break; done` the loop's own `do`. The cross-table has one
broken
    cell per parent and it is the cell where the nested child **carries the
    parent's needle** — a nested `if` inside an `if`/`elif` condition
(`then`), a
    nested `for` inside a loop condition (`do`); every other pair was parity,
which
    is why the flat scan it replaces looked right. Past the caller's closer
the walk
    is back at the top level, so the **seed** half is what refuses a needle
written
    there, and `for_block` — which searches the raw list *before* its
    `up_to_closing` — is the caller that reads it.
    Pins
`parse/semi/preceded/tests.rs::a_needle_inside_a_nested_block_belongs_to_that_block`
    (both kills, their flat controls and the seed pair on one input),
    `tests/block_conditions.rs::a_block_written_in_a_condition_slot_is_the_test`
    (the killed rows at bash's values) and
    `tests/block_conditions.rs::a_nested_block_that_does_not_carry_the_needle_stays_at_parity`
    (the parity cells).

Pins: `cond/boundary/block/tests.rs::in_block_words_follow_the_clause_rule`,

`keywords/position/tests.rs`, `tests/cond_blocks.rs` (the in-block section,
the `echo done` row bounded like `tests/loops.rs`),
`tests/heredoc.rs::comment_block_closer_in_a_block_body_line_is_inert`.
## Disclose a divergence family by rule, pin a sample — never a list as the extent (task #236)

Task #236's "body that never returns" class is a *rule* (an argument-position
keyword opener plus a mismatched closer in a loop body ⇒ the body never
returns, rc 124), and two rounds of that task each claimed a complete count of
its rows, both numerically false: "0 new hangs", then "six shapes hang". The
round-5 sweep measures ≥15 shapes beyond the disclosed rows, and its own count
is a lower bound, so no report from this repo may present a row list as the
family's extent. The rule:
**disclose the family by *rule*, pin a *sample* under a bounded child, and say in the disclosure that the sample is not the extent.**
The README bullet, the LESSONS entry above and the pin's doc comment in
`tests/cond_blocks.rs::a_loop_body_that_never_returns_is_bash_parity` (the
test this class's pin became) each state it, and a green run on the pinned
rows therefore never means "the family is N rows".

Task #309 re-measured the same class after the typed pairing and the
rule-shaped disclosure is what made the re-measurement cheap: the sweep is 57
rows, the pinned samples are ~45, and **neither count is the extent**. The
post-fix family is three-shaped, and the disclosure says so: (i) the body runs
and the stray closer is reported as a command (rc 0 with a 127 inside the
body, bash rc 2); (ii) no closer of the block's own kind is left, so the line
is the unclosed-construct report (rc 1, bash rc 2); (iii) the body's **own**
closer ends the block above its `break` ⇒ a hang, which is bash **parity** on
some rows and the acceptance divergence on others. Every row that can end at
124 runs under a bounded child (`run_capped` where 124 is the expectation,
`run_bounded` where it is a failure): a pinned hang must be able to fail *with
the script*, never stall the suite, and a hang pin whose expectation flips is
a disclosure, not a test-failure to be patched.

Where the closer word stands in **command position** with the pairing
**empty** — the scan's own top level — bash refuses the line at rc 2 and runs
nothing, and fdshell reports it at its house rc 1
(`stray 'fi' — it closes no open block`, with a `Suggestion`); arm (i)
survives only where the word really *is* an argument, arm (iii)'s
"acceptance divergence on others" is now that report, and the bash-**parity**
hangs are untouched. The decision is a read of the same stack and the one
keyword table (`Pairing::decision`, recorded by `Pairing::observe`), it moves
no score, and it excludes the brace — the group scanner owns the brace, and
bash has a rule for a lone `}` that fdshell does not. The pinned samples:
`keywords/pairing/tests.rs::the_decision_reads_the_same_stack`,
`comment/tests.rs::the_scan_records_a_top_level_closer`,
`tests/cond_blocks.rs::a_stray_closer_in_command_position_reports`,
`tests/block_closers.rs::a_stray_closer_reports_at_preflight` (the preflight
order: the async `&` arm, the stray-`;;` arm, the stray closer). A green run
on these rows still does not mean the family is that many rows.

## A hand-written score derived from a recognition table moves its `Some(0)` to `None` — audit `is_some` consumers first (task #309)

`keyword_delta` answered **three**-valued: `Some(±1)` for a block keyword,
`Some(0)` for the POSIX builtin `wait` (recognized, scores nothing), `None`
for a word that is no keyword. Task #309 put the recognition in one table
(`keywords/kind.rs`, `keyword_kind → Opens(Closer) | Closes(Closer)`) and made
the score a *projection* of it, which cannot express `Some(0)`: the builtin
`wait` becomes `None`. Every production consumer reads the two identically —
`keywords::position::scores`'s `_` arm, the `.unwrap_or(0)` sums, the
`is_some_and(|d| d < 0)` closer test, `segment::block::midrun`'s `== Some(1)`
gate — so the projection moved exactly one pin
(`keywords/tests.rs::keyword_delta_wait_block_vs_builtin`). Two rules came out
of it. (1) When a hand-written scorer becomes a derivation,
**the three-valued answers of the old version are the surface to audit**, not
the ±1 ones: a consumer asking `is_some()`/`is_none()` reads the collapse as a
behavior change, and the cheap audit is to grep for `is_some`/`unwrap_or`/`==
Some(` at the call sites before shipping the derivation. (2) Keep the
derivation **one line** (`Opens → 1`, `Closes → -1`) — the moment the
projection grows an arm it is a second table again, and the whole point of
`keyword_kind` is that the block *kind* and the *score* cannot drift apart.
The same derivation fixed a report message for free:
`script/unclosed.rs::closer` now reads the opener's `Opens(…)` answer, so an
unclosed event-`wait` block names `'done'` where the hand-written list said
`'}'` (pinned in `script/tests.rs::OPENERS`).

## An interactive-shell probe measures the shell that actually starts (task #236)

Every bash claim of this task's REPL pin was first measured with
`script -qec "bash -i"`, and the prompts and error texts it printed were
**fish's**: this box's `~/.bashrc` ends its interactive-startup branch with
`exec …-fish-4.7.1/bin/fish`, so a plain `bash -i` never runs bash. The
measurement was real, the attribution was not, and a doc comment inherited the
wrong shell's prompt as "bash's user-set `PS2`". Before citing an interactive
shell, check what starts: `--norc`/`--noprofile` bypasses the user rc (that is
what reaches bash here — `bash --norc --noprofile -i`), and a prompt, a
completion, an `exec` line or a version string in the probe's output names the
shell that answered. Quote the exact command that reproduces the claim, never
a shorter spelling of it.

## A gate start measured from the operator pair has a `-2` twin that is killable at the one-byte glued offset (task #236, re-derived by task #477)

`cond.rs::run_cond_list` names the gate start once (`let after = i + 2;` — the
byte just past the `&&`/`||` pair the boundary scan stopped on) and hands it
to `gate_end` and `take_bodies`; measuring the start from the pair is the
honest expression (the pair *is* the boundary). The `+`→`-` twin (`i - 2`)
agrees with the honest start for every shape with a **multi-byte** left
operand — the bytes it starts on are the pair's own bytes and the whitespace
before them, and the gate's run rules normalize that start to exactly the
state the `+2` start has on the gated list's first word (`strip_at` classifies
a `|`/`&` word as a pair head/tail and leaves `Place::Command`, `group_at_run`
treats a run ending in `&&`/`||` as command position, so the gate ends at the
same byte and `take_bodies` counts the same `<<` operators) — but a
**one-byte** left operand glued to the pair puts the operator at `i == 1`,
where `i - 2` underflows: in the dev profile (what nextest and `cargo mutants`
build) the shell dies with rc 101, so the mutant is **killed by its pins**,
not an equivalent; in a release profile the wrapped index finds no separator
and the mutant is equivalent there. Pins (both fail on the applied mutant,
task #577):
`tests/glued_pair.rs::one_byte_operand_glued_to_the_pair_keeps_the_gate_behind_the_pair`
and
`safe/fdshell/src/tests/run.rs::the_or_gate_skips_from_behind_the_operator_not_the_left_word`
(rule 28, measured). The `+`→`*` twin (`2i`, past the gated text) is killed by
`cond/tests.rs::gate_end_skips_the_gated_and_list_to_its_separator` and
`tests/run.rs::short_circuit_gate_consumes_the_gated_list_bodies`.

## A guard whose true arm returns what the code below it returns is a mutant source — delete it (task #236)

In `keywords/position.rs::after` (the payload rules now live in
`keywords/position/payload.rs`, task #439) two rules answered `Place::Data`
for exactly the inputs the plain `_ => Place::Data` fall-through answers, so
no input could tell them apart and every mutant in them survived the whole
suite:

- the `Glue::None` flag `pipeline = glue::tail(w).is_some()`, feeding
`pipeline && (place == Data || rest.starts_with("|")) → Data`: a `|`-leading
word's first byte matches no keyword arm, a `&`-leading word's too, and a word
ending in `)` returned `Command` two arms earlier — so the fall-through says
`Data` for all of them. Its `glue::tail -> Option<&[u8]> with None` and its
guard's `||`→`&&` mutants were unkillable.
- the all-operator payload arm `rest.iter().all(|&b| b == b'&' || b == b'|') →
Data`: an all-operator payload reaches no keyword arm, so it lands on `Data`
without the arm. Its `||`→`&&` mutant was unkillable.

Both sources are now **deleted**, not tested around: `glue.rs` keeps only
`strip`, and the payload rules read
`matches!(glue, Glue::Head | Glue::Tail) && (place == Data ||
rest.starts_with("|"))`. The pinned rows pass unchanged
(`pair_payloads_take_the_place_the_pair_sets`,
`operator_pair_halves_keep_the_place_the_pair_set`), and the arms that *are*
load-bearing are pinned on the words that need them: `|usr` stays data (the
guard is the whole payload, not its first letter) and `||x)` opens the arm's
body (the last byte decides). General rule: if a guard's `true` arm and the
code below it return the same value for every input that reaches the guard,
the guard is a mutant source, not a rule — delete it and pin the fall-through.


## A region arm keyed on the newline is immune to its `!=` twin (task #236; resolved by task #477)

`cond/boundary/gate.rs::gate_end`'s heredoc-region arm used to read
`b == b'\n' && let Some(body::Step::Skip(resume)) = body::step(line, run_start, i, block_depth)`.
The `==`->`!=` mutant survived the whole suite *and* a 30-shape differential
sweep of the gate run through the binary (single- and multi-line: a
short-circuit `||` before a block, a nested `{ ...; }` group, a glued pair,
quoted `;`s, one- and two-operator heredocs, a `<<-` body, a subshell, a
pipeline, a `case`/`for`/`while` list) - every shape is byte- and
status-identical to the unmutated build. The reason is the region helper's
contract: `body::step` reports regions only for a run whose body and delimiter
lines are complete, and its `Skip(resume)` *is* the newline terminating the
last delimiter line. At a non-newline byte where the regions are already
complete, the jump lands on that same newline - the byte the unmutated scan
reaches one step later - so the depth-0 separator the gate returns is the
same. The `==` restated the callee's contract, so it was not a branch with two
behaviors — and the entry's own prescription was the fix:
**task #477 deleted the conjunct**, folding the arm onto the callee's answer
(the family is now generated nowhere), so the surviving rule is
CATCHING_MUTANTS rules 11/15 (delete a duplicated guard/gate at the call site;
pin the surviving behaviour). The arm's behavior stays pinned by the region
rows of `cond/tests.rs::gate_end_skips_the_gated_and_list_to_its_separator`
and `cond/boundary/body/tests.rs`. Re-probed by hand before the deletion (task
#466): the mutation left all 5 076 `fdshell` tests green, as recorded — a
probe that reported 27 failures there was measured with files an aborted
mutated run had leaked into the crate root, a pollution artifact, not a kill
(CATCHING_MUTANTS rule 23).

## `getdents64` entry order is a filesystem property, not a kernel guarantee

`tests/getdents64.rs` had two tests that asserted the **first** record of a
fresh scratch directory is `.` (`assert_eq!(first.name, b".")`), and both
failed on this box: the first record returned was `sub`. `getdents64` returns
entries in the directory's own internal order, and the kernel guarantees only
that each entry appears exactly once per `readdir` pass and that records are
walked by `d_reclen` — nothing orders `.` and `..` first. Measured on this box
(`/tmp` is ext4, scratch dir created as `a`, `b`, `c`, then `sub`): the batch
came back `sub`, `b`, `a`, `c`, `..`, `.`, i.e. `.` last.

Fix: assert **membership**, not position.
`reports_type_and_reclen_for_a_record` now walks records by `d_reclen` from
each record's own offset (a record's header read at a fixed `buf[16..18]` is
only valid when that record is first), finds `.`, and checks its
`d_type == DT_DIR` and `d_reclen >= 24`.
`dir_batch_iter_yields_dot_with_dir_type` scans the batch for `.` instead of
taking `next()`. General rule: any test over a directory listing is a set
assertion; only the *set* and the per-record header layout are portable, never
the order.

## An io-number prefix is a raw-byte rule, so both count levels must read the same helper (task #276)

`[N]<<word` is a here-doc operator; `[N]<word` is the read redirect (bash
5.3.9 measured). Making it work meant one predicate for two layers:
`scan::heredoc::io::io_prefix` (raw bytes, walking back from the `<<` to the
digit run, gated by `word_start`) is the byte scan's gate, and
`scan::heredoc::io::span_operator` (the operator's *raw span*:
`span[line[..at]] == [digits] <<`, never `<`) is the token layer's, so
`is_operator`, `delimiter_token_indices` and `operator_at` all read the span
and not the token text. The failure mode this avoids is the count mismatch
that tasks #261/#274 recorded: the token text of `cat 3"<<"T`, `cat "3"<<T`
and `cat \3<<T` is exactly `3<<T`/`3<<T`/`3<<T`, so a token-text rule counts 1
where the byte scan counts 0, and the region allocation shifts. Pinned:
`operator_count_io_number_forms_agree` (byte == token on 26 lines) and
`io_number_prefixed_operators_carry_their_fd`.

Related rules that must stay separate: the *word-start* test (`word_start`,
space/tab/`;`/`\n`, deliberately **not** `|`) decides whether a digit run
begins the operator's word; the *preceding-token* test (the old
`token_before`, the `is_operator` mirror `i != 0 && prev != b"|"`) decided
whether the operator was a command word.
**Task #345 deleted that third rule**: a word-0 operator is a redirection, so
nothing may veto a site, and `ops.rs::opens_word` is the surviving gate — its
io arm is `word_start` with `io::is_chevron` (one io-number helper at both
levels, which is this record's rule), and its `|` arm is
`ops/pipe.rs::precedes_pipe`, the **pipeline-split** rule, not a command-word
rule. Merging them breaks the pinned `a | <<B` / `cat a|3<<T` rows (the
pipeline's command word) and the `> <<EOF` rows. `parse::redirect::parse_fd`
is the single fd rule (`N>file` and `N<<word` share it), so the fd-number
semantics cannot drift between the two operators.

**The `<<<` sibling (task #312).** `[N]<<<word` is the here-string on fd `N`,
and it reuses this architecture exactly: the digit walk is extracted into
`scan::heredoc::io::digit_run` (the run that ends at `op`; `io_prefix` keeps
its `word_start` gate on top of it) and `scan::heredoc::io::string_span` is
the here-string's raw-span predicate, mirroring `span_operator` arm for arm.
The byte scan **keeps ignoring `<<<`** — `is_chevron` (`<<`, never `<<<`)
gates `io_prefix`, and `ops.rs`/`body_regions`/`delimiter_token_indices` never
see a here-string, which `io_prefix_never_reads_a_here_string` and
`span_operator_is_none_for_word_data` (its `cat 3<<<x` row) pin. Loosening
`is_chevron` to share one chevron test between the operators is the
count-mismatch door: the here-doc body regions would start claiming
here-string "bodies". `heredoc_fd` is renamed `io_fd` and is the descriptor
rule of all four operators (`N>file`, `N<file`, `N<<word`, `N<<<word`), so the
fd-number semantics cannot drift; its `None` is `InvalidRedirFdWord` at a `<<`
and at a `<<<`. Pinned: `string_span_reports_the_chevron_and_prefix`,
`string_span_is_none_for_word_data`, `io_fd_is_the_redirect_fd_rule`,
`prefixed_here_string_shapes_that_are_not_digits_are_word_data` (the `<<`
family's twin) and `io_number_prefixed_operators_carry_their_fd`.

## A heredoc source must be allocated above every export target, the target included (task #276)

`redirect/resolve.rs`'s `HereDoc`/`HereString` arms now clone the body memfd
with `heredoc::here_doc(…)?.try_clone_above(min_fd)` (and the `here_string`
twin), where `min_fd = RedirectDef::max_target(redirects) + 1` is the maximum
over **all** the command's targets — the here-doc's own `export_to` included.
With the unprefixed form the source was always a free slot ≥ 1 and `export_to`
was 0, so the ordering was invisible. With `N<<word` the source can be handed
to the very descriptor it was allocated on: `exec 3<<T` whose source lands on
3 dup2s a memfd onto itself, which truncates it to 0 bytes (measured:
`cat <&3` prints nothing). `cat 3<<T 1>&3` and the unit test
`numbered_here_doc_source_sits_above_the_export_targets` pin the same rule.
Any new source-allocating redirect arm must take the same minimum.

**Redirect source fds must be allocated above the command's highest target.**

`resolve_path`/`resolve_dup` cloned sources with `F_DUPFD_CLOEXEC(0)` (lowest
free fd), which can land exactly on a redirect target. The
`dup2(local, target)` then no-ops and the local's `Drop` closes the target fd
— silent truncation (data to fd N is lost, targets closed, multi-redirect
interleave clobbers the pre-opened `open_redirect_files` temp). Fix: compute
`min_fd = max(export_to)` over the whole redirect list + 1, and allocate/clone
open fds (`open.rs` re-home, `resolve.rs` path/dup/var arms) strictly above
it. That arm list is not exhaustive: every source-allocating arm takes the
same minimum, the `HereDoc`/`HereString` memfd arms included (task #276).
Empirical note: the same hazard in `pipeline/child.rs` pipe clones does NOT
reproduce — children inherit the low pipe-fd numbers, so a clone never lands
on a file target.

**Saving a target fd is the same rule on the save side, `dup_cloexec` included.**
It returns the **lowest** free fd, which can be a hole below a later target;
the next `dup2` (e.g. `2>&1`) closes its target fd and clobbers the saved
copy, so the restore resurrects the wrong fd. The fix is
`try_dup_above(max_target + 1)`, the `resolve_redirects`' `min_fd` rule above.
A closed target saves as `None`. Since task **#184** the minimum is
`max(max_target + 1, 10)`: the floor swallows every target below fd 10, so the
fold is only observable for a command that names an fd at or above it, and the
pin for the fold is
`redirect/scope/tests.rs::saved_copy_above_the_floor_survives_a_lower_target_dup2`
(it fills the table below the floor with its own opens, so the hole the later
`dup2` closes is the lowest free fd); the neighbouring
`saved_copy_survives_a_later_dup2` now tests the floor, and
`saved_copy_lands_above_the_shell_fd_floor` pins the floor alone.

## `operator_delims`' bound, backward-scan and comment-skip mutants are equivalent — scanner invariants close every probe (task #276)

Task #276's mutation runs on the touched files missed, consistently, four
mutants in `ops.rs` plus the two new-code ones the pins now kill
(`pipeline.rs` `+=`→`*=` by
`test_heredoc_pipeline_spec_window_advances_by_operator_count` +
`heredoc_pipeline_spec_window_survives_a_two_operator_stage`, `io.rs`
`run == start`→`true` by the quoted-space rows of
`operator_count_io_number_forms_agree`/`io_number_prefixed_operators_carry_their_fd`
+ `numbered_heredoc_shape_inside_a_quoted_word_is_word_data`). The four were
accepted equivalents, unkillable by scanner invariants; all four are now
resolved — items 1–3 by task #513, item 4 by task #525:

- `ops.rs` `while i < to`→`<=`: **killed** (task #698, re-derived) by
  `scan/heredoc/ops/tests.rs::window_end_is_exclusive`, which asserts
  `operator_count(b"cat <<A <<B", 0, 8) == 1` — the bound is load-bearing, and
  the phantom site the extra iteration reads at `to` makes the count 2. The
  task #513 entry above owns this re-derivation.
- `ops.rs` `while i < next`→`<=`: **resolved** (task #513) — the inner walk
  ends through the range's own `is_empty`, so the bound carries no operator
  (rules 18/24); the `seen_token`/`token_before` argument above describes
  deleted code.
- `ops.rs` `while k > 0`→`>=` in `precedes_pipe`: **resolved** (task #513) —
  the walk is written over the exact range `(0..i).rev()`, which carries no
  operators (rule 18); the `preceded` argument above describes deleted code.
- Resolved by task #525 — the comment skip: **the recorded mutant is now the
  source** (`Some(p) => i = i + p,`, rule 1). The entry's own proof licensed
it —
  landing **on** the comment's newline, one byte short of `i + p + 1`, costs a
  state-neutral extra iteration (`advance` consumes the newline: `word_active`
  was already false, no quote is open, `paren_depth` unmoved) and resumes at
the
  same index with the same state; #276 measured it three ways and #513
re-proved
  it green twice. The full suite is green on the rewritten source,
  and the one operator the site now carries (`i + p`) keeps the `-`/`*`
mutants
  that were **caught** by the existing comment tests — the `+`→`*` shape's
  `i = 1, p = 1` livelock lives on in the new form (a deterministic hang on
the
  comment rows, rule 17: counted as a kill, attributed to those rows). Do
**not**
  "simplify" the jump by reusing `line_end_after`: it is quote-aware and this
raw
  search is not — `# it's` makes them disagree.

## A pin that asserts "the parent's fd N is closed" must close it in the child's start state (task #276)

`cat 3<<T 1>&3` diverges (rc 1, `fd 3 is not open`) only when fd 3 is closed
in fdshell's inherited fd table. `run()` inherits whatever the harness holds,
and cargo-mutants hands every test process its jobserver pipes on fds ≥ 3 — so
the pin passed under nextest, failed under a shell with `exec 3< /dev/null` in
the parent, and aborted the mutants' unmutated baseline outright (no mutant of
the 14 files got tested). The fix is not to drop the assertion (the #178
divergence is real) but to make the child's start state deterministic: spawn
through `sh -c 'exec 3>&-; exec "$BIN" -c "$1"'` (`run_fd3_closed`) — or
occupy fd 3 with a pipe and pin that outcome. Rule: a process-level pin whose
expected behaviour depends on a descriptor's *inherited* state must create
that state in the child itself, never rely on the harness (the precedent for
the inherited-fd class is
"`/proc` fd-table assertions must exclude the harness's own pipe targets").

## A `case` pattern is a word: fold it, expand it, and match it with its own mask (tasks #280, #334)

`case_exec` matched the clause patterns with `envfilter::glob::glob_match`,
the `*`-only matcher that takes no mask and folds every `\X` pair, while
`CaseClause::patterns` was the joined token text, quote bytes stripped. One
rule, five consequences:

1. **A pattern is folded before the matcher reads it, and only
   `substitute_arg`'s quoted arm folds it.** `match_component` reads a
*masked*
   `\` as a literal backslash, and the single-quote encoding
   (LESSONS: "A single-quoted literal is stored") puts `\$`, `\\`, `` \` `` in
   every `'…'` span, so a pattern taken straight from token text stops
matching
   its own span (`'a$b'` demands a literal backslash in the word) —
   `glob_match`'s built-in `\X` fold hid that. `substitute_arg(text, mask, …)`
   is fold **and** expansion in one call.
2. **The mask it returns is the pattern-quoting signal for the expansion.**
   Expansion bytes inherit their trigger's bit (LESSONS:    "Command-substitution output takes its split protection"), which is bash's
   `"$p"`/`$p` pair: `p='a?x'` with `case aXx in $p)` matches, with `"$p")` it
   does not. A folded-but-never-expanded pattern cannot express that pair.
3. **A word pattern is not a pathname.** `dotglob = true` (LESSONS: "Word
   patterns have no `FNM_PERIOD` rule", cited by
   `substitute/param_op/pattern.rs`), `set -f` does not touch it (measured:
   `set -f; case abc in a*)` matches in bash), and a pattern word is never
   IFS-split (`v="x y"; case y in $v)` matches nothing in bash). Pass
   `match_component(pat, mask, name, true)`; nothing in `options` belongs in
   `case_exec`.
4. **bash expands patterns lazily, one at a time, stopping at the first
   match.** `case a in z) echo x;; a|$(touch f)) echo m;; esac` prints `m` and
   creates **no** `f`; `case q in z|$(touch f)|a) echo m;; esac` creates `f`.
   The substitution sits *inside* the match loop; hoisting it per clause
changes
   a side effect.
5. **A clause may open with the optional `(` of POSIX 2.9.4.3's
   `( pattern-list )`, and bash strips exactly that byte** (#334):
     `parse/case_clause/patterns.rs` asks the token's own
     `parse/token_word.rs::Token::take_open_paren` about the clause's
**first**
     token, and the byte goes only when mask bit 0 is `Unquoted` **and**
     `ShortCStr::strip_prefix(b"(")` matches — the two signals
   `stray::opens_groups` reads for a paren, and the mask (never
`fully_quoted`)
   is the discriminator: `"("a*`, `'('a*` and the escape pair `\(a*` keep the
   byte as text (bash agrees), a `(` behind a `|` is never reached, `((a*))`
   keeps its inner `(`. Byte 0, bit 0 and the span indices
   (`saturating_sub(1)`) move together, because the token is handed to
   `try_join_masked`, the mask's only owner. POSIX's spaced `( pattern )`
makes
   the `(` a **whole token**, so the token goes: the join gains no leading
   space, and `case x in ()` keeps the `case: empty pattern` verdict (rc 1)
   instead of matching the empty word
   (`the_leading_open_paren_is_taken_off_the_clause_s_first_pattern`). The
span
   decrement is pinned by `case_pattern_span_survives_the_stripped_paren`:
   `HOME=/tmp/H; case /tmp/H/x in (~""/x)` prints `n` in bash; without it the
pattern expands to `/tmp/H/x` and prints `m`. Resolved by task #525: the accepted `start + 1` → `*start` (`+`→`*`; its `-` twin was already killed) is killed by the rule-19 helper-level pin `parse/token_word/tests.rs::take_open_paren_answers_with_the_exact_shifted_tuple` — the old "a pattern token reaches no raw-span reader" is a program-level claim that does not bind a unit call, so the pin feeds the helper a token with `start > 0` and a quote span behind the `(` and asserts the exact returned
tuple, measured on the clean tree. The `*fully_quoted` → `false` half of the
old record generated no mutant in 27.1.0 (a tuple field deref, not a call), so
it is no longer a live family; the span-covers-text invariant (`word_quoted`'s
`end - start`) it guarded stands.

`Pattern { text, mask, spans }` (`parse/case_clause/pattern.rs`) is joined by
`semi::try_join_masked`, #269's single owner of the mask's offsets, so the
inserted inter-token space carries an unquoted bit and #321's spans ride
along.

Left measured, not fixed: a `case` pattern is **one** word (**#319**,
LESSONS: "`$@` has two join rules"), bracket negation `[^…]` (**#320**,
LESSONS: "Bracket negation takes bash's `^` beside POSIX's `!`"), and the
multi-token pattern fdshell joins (`case "a b" in a b)` matches, the inserted
space is a literal byte) where bash is a syntax error — the
"Operators are recognized at word starts" leniency family, pinned as
`multi_token_case_pattern_is_accepted` beside
`case_pattern_leading_paren_shapes_bash_rejects_are_accepted`, which pins the
strip's rc-2 shapes with their owners: **#469** (a `(` glued behind `in`) and
**#470** (a `(` in the `case` **word**); the `(a*)"b"` row rides on fdshell's
own not-found rc 1 where bash is 127. The arm-command-position `(`/bare-`)`
rows are refused now — LESSONS: "A `case` arm is a command list"

And a here-doc operator written as the **pattern word** (`case
x in <<EOF) echo hit;; esac`) stays measured too: the pattern is an ordinary
word, nothing matches, the arm body never runs, rc 0 silent — where bash is a
rc-2 syntax error (task #488, pinned in
`tests/heredoc.rs::a_heredoc_word_in_another_owner_family_keeps_its_reading`).

## A guard the window invariant makes unreachable is recorded, not chased (task #311, `scan/heredoc/regions.rs`)

`semi_terminated_regions` states its two opening rules as their own early
returns — `if line.get(semi) != Some(&b';') { return None }`, then
`if operator_count(line, run_start, semi) == 0 { return None }` (rules 11/24)
— and closes with `if ops.is_empty() { return None }`. Task #693 re-derived
the reachability argument on the current body (rules 7/10/14): the closing
guard is **live**, an unclosed `((` (or `$(`) region hides the operator from
the line window that `operator_delims` scans while the run's own window counts
it, and the guard is pinned by
`scan/heredoc/tests.rs::semi_terminated_regions_guard_is_live` — the
`(( x ; cat <<B; fi` shape the source comment names. The guard sits at a
method call with no operator (rule 24), so it keeps no mutant site. The
accepted-equivalent mutant and coverage record that grew this entry, and the
task #525 split that resolved the first of them, are history — git keeps the
proofs.

Rule: prove the invariant in the comment where the guard sits, record the
residual here, and let the killers of the reachable guards stay the suite's
business.
## "Closed" is the block text's completeness, not its body stream's — the REPL check applies the unterminated rule to closed blocks too (task #322)
`repl/complete.rs::blocks_or_heredoc_open` decided "keep reading" from open
blocks (`Segment::Block { closed: false }`) and unterminated **statement**
runs only, so a single-line keyword block that closed on its own line
(`for x in a; do cat <<T; done`) reported complete and ran before any body
line existed: the delimiter error plus the body lines executed as ordinary
statements, where bash attaches the body and prints it. The fix is one arm:
`closed: true` +
`heredoc::unterminated(line, block_start, cmd_line_end(line, end_pos))` keeps
the prompt reading. Three boundaries make the arm correct rather than merely
more conservative. (1)
*Window vs search split, the #319 rule at block granularity*: the window
bounds the **operator scan** to the block's own span extended to its command
line's terminator (`cmd_line_end(line, end_pos)` — the first `;`/`\n` at/after
the closer, so a trailing `; cat <<A` is claimed by its own Statement arm, not
by the block), while the delimiter search starts at
`line_end_after(block_start)` — the physical line's end — exactly like the
statement arm. (2)
*A bare `<<` in a closed block is a hard error, not a continuation*:
`unterminated` answers `false` when `operator_delims` finds no delimiter word,
so `if true; then cat <<; fi` reports at once, mirroring the pinned statement
rule. (3) *A closed block whose bodies arrived stays complete*: the regions
resolve, the arm does not fire, and `{ cat <<EOF\nhi\nEOF\n; }`, the
quoted-delimiter pins and the function/group open-and-close pins stay green —
any flip there is a bug in the arm. Over-approximation
("ask for one more line") is the safe direction: it is exactly bash's PS2 for
these shapes, and EOF always breaks the loop and executes the buffer
(`eof_mid_heredoc_executes_buffer`), so over-prompting cannot hang. Uniformity
is free: every `Segment::Block` gets the arm — all six keyword arm sites,
groups, and function bodies; groups **buffer** at the prompt now
(`{ cat <<T; }` reads its body lines) and runs the buffer with the body
attached — `{ cat <<T; }` + `{a,b}` + `T` prints `{a,b}` at the prompt, pinned
in the parity family `tests/repl.rs::single_line_block_heredoc_spans_lines`
(task #315 closed the script-layer group gap, so the prompt and the parse
layer agree). The elif-at-EOF row is the same rule as
`condition_bodies_of_an_incomplete_line_stream_take_the_empty_tail` seen from the
prompt: an incomplete body stream yields regions (whose claims cover the body
lines), the buffer executes and prints `{a,b}`/`T` with the end-of-file
warning at rc 0 — **parity** with bash, pinned by
`tests/repl.rs::closed_block_heredoc_prompt_reaches_parity`.
`repl/trailing.rs` needs nothing: it walks `skip_region` for
quote/substitution state and is not a `body_regions` consumer — #311's opacity
inheritance reaches it through the shared scanners, not through this arm. Rule
(the #311 one-opacity-rule at prompt granularity): a construct is complete
only when its **body stream** is complete; a closer closes the block's text,
never its bodies, so every completeness check that knows a block is closed
must also ask `unterminated` about the block's own runs.

## The `&>` family is one operator, so one open, so one description shared by fd 1 and fd 2 (task #251)
`cmd &> f` is bash's `> f 2>&1`: one `open()`, `dup2`'d onto fd 1 **and** fd
2, so the two streams share one offset and append to each other. fdshell
emitted **two** `RedirectDef`s with the same `Path` source (fd 1 and fd 2),
and `open_redirect_files` opens one fd per `Path` source — two descriptions at
independent offsets, fd 2's open truncating at 0 and overwriting fd 1's bytes
(`echo hi; echo e >&2` wrote `e\n\n`, bash writes `hi\ne\n`). The second face
of the same double open is `noclobber` on a **fresh** target: fd 1's exclusive
create makes the path exist, fd 2's second exclusive open hits its own file
and reports `Noclobber`, so `set -o noclobber; cmd &> fresh` failed where bash
succeeds (`noclobber_creates_fresh_combined_target`). Rule: the sharing is
keyed on the **operator**, never on the path. A path-keyed share in
`resolve_redirects` would fix `&>` and silently break `> f 2> f`, whose two
operators mean two opens; that shape is pinned byte-for-byte (`e\n\n`, in
`redirect/resolve/tests.rs::two_path_defs_keep_two_independent_opens` and
`tests/redirect.rs::separate_write_and_stderr_redirects_keep_two_opens`) so
the sharing cannot be generalized to paths. Data model:
`RedirectDef::combined` carries fd 1 in `export_to` and fd 2 in the new
`extra_to`, and `max_target` folds **both** — `extra_to` is a *target*, and a
source clone landing on it makes the `dup2` a no-op whose drop closes the
target (the "redirect source fds above the highest target" rule above). fd 2
is fed by a **second clone of the same source fd** (`F_DUPFD_CLOEXEC` shares
the description, `dup2` shares it too), *not* by emitting
`RedirectDef::dup(2, 1)`: the clone needs no fd state at all, so the open
cannot depend on how the def list is ordered. Task #337's fd-state table (the
entry above) makes a `dup(2, 1)` at the `&>`'s own slot resolve to that same
open description, so the two forms agree today — the clone stays as the
shorter path to it, one open and no table lookup. Pin layers, one per
observable (a missing pair, a second open, a wrong order): parse shape
(`combined_def`, one def with `extra_to: Some(2)`), open count
(`combined_def_opens_the_path_once`: exactly one fd, fd ≥ 3), resolve shape
(`combined_path_def_resolves_to_a_pair_from_one_open`: two `Redirect`s, fd 1
then fd 2, distinct fds ≥ 3, one consumed source, file bytes `hi\ne\n`), the
in-shell scope (`combined_def_shares_one_description_between_fd1_and_fd2`) and
the integration bytes (`combined_redirect_shares_one_file_description`,
`exec_combined_redirect_shares_one_file_description`, the append order, the
`/dev/fd/N` operand, `combined_redirect_noclobber_blocks_existing_file` and
`combined_redirect_noclobber_creates_fresh_file`). The `Option<i32>` arms are
mutant-prone (`extra_to: Some(2)`→`None`, `pair_of -> Ok(None)`, the pair's
clone losing its `min_fd`, the pair pushed before its fd-1 twin). The fd-≥-3
assertions alone do **not** kill the `min_fd` mutants — with fds 0–2 open in
the test process `try_clone_above(2)` already returns ≥ 3 — so the pin that
folds `extra_to` into `min_fd` is
`combined_def_target_folds_into_the_source_minimum`, which closes fd 2 first:
the hole is what makes a source landing on the fd-2 target observable (its
`Drop` closes the target, and the fd-2 write fails). The def shape's one real
cost was **ordering**, and it belongs to the def list, not to the def: the old
fd-sorted table (the retired `partition_point` example above) applied the fd-2
half in **fd 1's slot**, i.e. before every def that targets fd 2, so a `2>&-`
/ `2>&1` written *after* `&>` won fd 2 — `f(){ echo e >&2; }; f 2>&- &> f` was
rc 1 with `f` created empty (bash rc 0, `e\n`), `f 2>&- &>> f` left `hi\n`
(bash `hi\ne\n`), and `f 2>&1 &> f` leaked `e\n` onto the **pre-redirect** fd
1 (bash `hi\ne\n`, terminal silent). Task #337 closed all three by making the
list a plain append (POSIX #2.5: apply every redirection in the order it was
written), which puts the fd-2 half
**immediately after its fd-1 half, at the def's own slot** — one `&>`
operator's semantics, no def-shape change. Pins: the three bash rows
`tests/redirect.rs::combined_redirect_after_close_stderr_reopens_stderr`,
`combined_append_after_close_stderr_reopens_stderr` and
`combined_redirect_after_dup_stderr_to_stdout_reopens_both`, and the bash
orderings `cmd &> a > b` (fd 1 = `b`, fd 2 = `a`), `cmd &> a 2> b` (fd 1 =
`a`, fd 2 = `b`), `cmd 2> b &> a` (both streams on `a`). The two *table*
entries sharing one open by identity that this entry used to prescribe are
only worth building while the table is fd-sorted: under source order they
would add an `Rc`-keyed open registry, churn ten test files, and still leave
`2>&1 > f` broken. Sorting the whole def by its max target is **not** a valid
shortcut either — it moves fd 1's half out of fd 1's slot and breaks
`cmd &> a > b`.

## Cargo's incremental cache served a stale MIR body for edited predicates — `[profile.dev] incremental = false` is the fix
While executing task #326 the `fdshell` lib repeatedly compiled the
**previous** body of a small predicate (`scan::bg::is_bg`) while picking up
its freshly edited callees: probe tests printed values that no source version
of the function could produce, and `cargo clean -p fdshell` did not reliably
help. The symptom class: a rebuilt binary behaves like an older revision,
`touch`+rebuild changes nothing, and only a *semantic* edit (negate the
predicate, add a `+2` to an index) proves which body is in the artifact. The
fix is `incremental = false` in the workspace `[profile.dev]` (the crates are
small, the rebuild is ~4 s). Discipline it demands of every agent here:
**verify behavior empirically, not compilation success** — a `cargo build`
that prints `Finished` in ~0.01 s with no `Compiling` line relinked nothing,
so the binary you are measuring is the old one; after editing a lib, measure
the acceptance shape on the binary and, when a measurement contradicts the
source, force the rebuild (`touch` the edited file, check a `Compiling` line
appears) before believing the measurement.

## Validate `&` at split time: the scanner consumes it, so the parse layer never sees a bare one
fdshell's parse layer is fed contiguous statement text, and bash rejects an
async `&` **before executing anything** (`echo a & ; echo b`: syntax error, no
output). Keeping that preflight property needs the check where the split
happens: `scan::boundary` classifies the bare `&` (`scan/bg::is_bg` —
glued-byte rules, a `>`/`<` before it across spaces owns the byte, a word
character after it makes it fdshell's task-name word), `segment/bg::mark`
validates the split (a target exists: a buffered run, the word being scanned,
a statement flushed by the deferral, a closed block; and no `;`/`|`/`&` peeks
behind the `&`) and marks the target `background`, appending
`Segment::AsyncInvalid` when it is invalid; `script::run_script`'s pre-pass
bails on that marker **before executing any segment** (rc 1, no output). Two
consequences to keep: (1) an `Async` boundary must **own the cursor** —
`segment.rs` `continue`s after `mark`, because the separator bookkeeping would
advance past the `&` a second time and eat the *next* line's first byte
(`f &\nwait` ran `ait`); (2) the `&` terminates only the command list since
the previous `&`, so `mark` **flushes** the buffered runs it marks — leaving
them buffered lets a later `&` re-target them and silently drops the statement
between the two (`echo a & echo b &` printed only `a`). `book::resume_past`
takes the max of the resume and `sep + 1`, so a flush that resumed further on
(a heredoc body region, a block's line floor) never adds a byte on top of it.
**Exception (task #354):** the scanner *skips* a block's span, so inside block
text the parse layer **does** see a bare `&` — it must read it as a
command-list terminator and keep it in a body slice, where the body's own
`run_script` scan creates the job; see the #354 entry below.

Task #588 fixed the **order** of that target list: the word being scanned wins
the tie with the buffered runs, and `has_target` and `mark` must ask in the
same order. The word between a `;` and the `&` **is** the run the `&` faces —
bash's `async_list` target — so `echo a; echo b & echo c` prints `a`, `b`, `c`
at rc 0 (measured 5.3.9), and so does `echo a; echo b &`. The `sep_since_run`
gate answers only for a `&` with **no word of its own** (`echo a ; & b` —
bash's rc 2, which the preflight mirrors); gating the pending word on it
refused a shape bash accepts, and `mark` marking runs first would background
`echo a` and silently lose `echo b`. The tie (runs non-empty **and** pending
non-empty) is reachable only through a `;`-family separator — `&&` and `|` are
word bytes at scan time — so the order is the whole fix, and the flush rule
above (the `&` terminates only the list since the previous `&`) still owns the
rest. Pins:
`segment/bg/split/tests.rs::the_pending_word_wins_the_tie_with_a_sep_closed_buffered_run`
and
`segment/bg/split/tests.rs::mark_pushes_the_pending_word_of_a_sep_closed_run`
(one per reordered function, each kills the other order; the mark pin also
pins `pending_off`), and
`tests/async.rs::the_word_between_a_separator_and_the_ampersand_is_the_job`
(both bash-accepted rows pinned at the filesystem: one file per writer,
`wait`, never stdout order).

## POSIX `wait` with no operands returns 0, whatever the reaped jobs exited with
POSIX 2.14 (`wait` with no arguments) is not "the last job's status":
`false & wait; echo $?` is `0` in bash 5.3.9 and in POSIX. fdshell's
`reap::wait_all` returns `Exited(0)` for the same reason the pid form keeps
the child's status: the no-operand form's contract is
"reap everything, succeed". `wait <pid>` keeps reporting that child's exit
code (`false & wait $!; echo $?` → `1`, pinned in `tests/wait.rs` and
`tests/async.rs`). Do not "fix" the no-operand form to propagate a child's
failure — it is parity, not a gap.

## A background-job pin must pin the **job record**, never the output (task #326)

`run_parsed`'s `Pipeline(pipeline) if background` arm was a missed mutant:
with the guard replaced by `false` a backgrounded pipeline runs
**foreground**, and every output-based pin in the suite passes anyway — the
pipeline prints the same bytes either way, the parent's status is 0 in both
shapes (POSIX no-operand `wait` reports 0 whatever the jobs exited with), and
the script's rc is 0. Two rows kill it, and both pin state the output cannot
see: `tests/run.rs::async_pipeline_records_one_nameless_job` (asserts
`jobs.anon_len() == 1`, `$!` equals the deque's pid, and one `wait` empties
the table) and `tests/async.rs::pipeline_is_one_async_job` (asserts the `$!`
line is numeric and `> 0`: a foreground pipeline never sets `last_bg_pid`, so
`$!` prints empty and the row fails). Rule: for a `&` job, the observable is
the **record** (`jobs` table + `last_bg_pid`), because the child's stdout and
the parent's status are deliberately identical to the foreground run. The same
rule explains why every async pin ends with `wait`: a background child
inherits the parent's stdout, so the reaping is the only observable — part of
the pin, not hygiene bolted on.

Task #354 extended the rule **into a block body**, where it matters more: a
statement backgrounded inside `for`/`case`/`if`/`{}`/function text lands in
the same shell job table, so the pins are `jobs.anon_len() == 2` for
`for i in 1 2; do builtin true & done` (one job **per iteration** — the count
is the iteration pin) and a numeric `$!` after the block. Output cannot see
any of it: the body's text prints the same bytes foreground or background, and
a job that is never reaped leaks silently. The one shape the file name cannot
carry is a per-iteration target: a redirect target's `$i` is **not** expanded
by fdshell (measured, a pre-existing divergence), so
`for i in 1 2; do echo $i >f-$i & done` writes a single literal `f-$i` file.
Use `>>` on a fixed name and count lines.

## The cond-list gate window starts behind the pair; its 2-byte back-step is equivalent until it underflows (task #326)

The cond-list gate window starts behind the pair: `gate_end` scans for the
first depth-0 `;`/`\n` from `after`, and for every shape with a **multi-byte**
left operand the 2 bytes a `+`→`-` back-step adds to the window's front are
the pair's own bytes plus the whitespace before them — a statement's text has
no top-level `;` or newline there (the segment split consumed them) and the
pair bytes score nothing (`|` is no keyword, opens no group) — so the scan
returns the same gate end and takes the same bodies: equivalent at that
offset. It is killable at exactly one offset: a **one-byte** left operand
glued to the pair (`:||echo b`) puts the operator at `i == 1`, where `i - 2`
underflows — in the dev profile (what nextest and `cargo mutants` build) the
shell dies with rc 101 where bash and fdshell print nothing at rc 0; in
release the wrapped index finds no separator and the mutant is equivalent
there. Pinned by
`tests/glued_pair.rs::one_byte_operand_glued_to_the_pair_keeps_the_gate_behind_the_pair`
(`:||echo b`, `:||echo b; echo after`, the `&&` twin and the spaced twins, all
measured against bash 5.3.9): the row pins the shape, the dev profile does the
killing — the pin fails on the applied mutant (task #577).

## A clamp the tail guard already enforces is a provably equivalent mutant: delete it, and pin a cursor rule with the rows that need it

`segment/bg::mark` advanced its cursor twice over:
`book.i = resume.max(amp + 1)` after flushing the runs the `&` terminated,
**and** the tail guard
`if book.i <= amp { book.start = amp + 1; book.i = amp + 1; }`.
`cargo mutants` missed `replace + with *` in the clamp:
`resume.max(amp) == resume.max(amp + 1)` wherever the clamp runs (on the valid
path `resume.max(amp + 1) ≥ amp + 1`, so the guard was inert; on the invalid
path the clamp line never executes), so **no input distinguishes the arms** —
a test cannot kill it. Rule: when two consecutive rules compute the same
advancement, keep exactly one and say in a comment that it is the sole rule.
The clamp is gone (`book.i = resume;`; the tail guard is now the only
advancement rule) and the file's mutant count drops by two.

The same run *also* missed `replace += with -=` in `bg::async_ahead`'s
blank-skip loop, and that one **is** killable: every deferral row so far wrote
the `&` immediately after the newline, where the loop performs no iteration,
so an advancing and a backwards loop agree there. Rows whose `&` is
**indented** (`echo a\n & echo b`, plus the tab and space-tab twins) separate
them — with `j -= 1` the loop stops on the newline, `async_ahead` reports
"no `&` ahead", the runs flush above it, and the `&` below is targetless
(`AsyncInvalid`, rc 1, whereas the deferral runs both statements). Pinned in
`segment/bg/tests.rs::a_line_opening_with_ampersand_defers_the_flush_above_it`
and
`tests/async.rs::indented_ampersand_on_the_next_line_claims_the_statement_above_it`
(bash on those shapes: `a`, then rc 2 — the documented line-deferral
divergence). Rule for the next mutation run: a whitespace-skipping loop is
only pinned by rows that **have** whitespace to skip, so such a loop needs at
least one indented row.

## An operator parser gates on `fq` first and on the mask for the operand; the `&>` family was missing the first gate (task #250)

A redirect parser has two quoting rules to read, on two different bytes. The
**operator word** was gated on the token's `fq` flag — POSIX #4.1 removes
quotes after tokenization, so a fully quoted word is a plain argument
(`parse_redirect` and `parse_here_string` opened with
`if *fq { return Ok(None); }`, #250 added the same to `parse_bg_redirect`;
#264 replaced all three with the mask gate of the next entry). The bare
operator's **operand** is gated on the leading `<`/`>`/`&`/`%` byte's mask bit
(`scan::heredoc::op::operator_word`, task #323: `> "&f"` opens `&f`).
`parse_bg_redirect` read only the text and the mask, so `echo '&>q.txt'`
created `q.txt` where bash prints the literal. `fq` is **not**
`fully_quoted(mask)`: the mask of a fully quoted word with an expansion
(`"&>$(echo x)f"`) is all-`true` and an emptiness-based gate reads it as an
operator, while `""$(true)` has no mask bit at all (see
"An empty quoted region contributes no bytes…").

The gate belongs at the **top of the parser**, never on the redirect
construction: `parse_bg_redirect` has four arms over the same word start
(`&>f`, `&>>f`, the bare `&>` + next token, `&>&name`, `&>|&name`), and a
path-arm-only gate leaves `echo hi '&>&name'` recording a background job (the
literal word eaten, its output arriving *after* the next statement's) and
`echo hi '&>' f` eating `f` as its operand. The minimum pin set is therefore
each arm fully quoted, in both layers: `parse/tests.rs` for the parse shape
(`args`, `redirects.is_empty()`, **`pidvar.is_none()`**, **`!bg_force`** — the
last two are what a partial fix passes without) and `tests/redirect.rs` for
the filesystem fact (the scratch listing must be empty: the stdout assert
alone cannot tell a redirect from an argument that happens to print nothing).

One side effect is worth naming: the top gate also aligns the byte-level
heredoc count with the token layer. `echo a '&>' b <<EOF` counted one body at
byte level while the token layer turned the quoted `&>` into a bare operator
that swallowed the next word — `b`, or the `<<EOF` itself, an
`invalid redirect` parse error. After the gate both layers see the same words
and the line runs, as bash
(`parse/tests.rs::test_fully_quoted_bare_operator_does_not_swallow_a_heredoc`).

No arm is needed for a `\&>`-leading word: its token text starts with `\`, so
`strip_prefix(b"&>")` already fails — the same rule LESSONS records for `\if`.
The **partially quoted** forms (`'&>'f`, `"&">y`, and the mask side `2'>'g`,
`'1'>f`) are a different decision on a different byte, and #250
**pinned them as-is** (`tests/redirect.rs`, naming owner #264) — pinning a
deviation is coordination, adopting it silently is not. #264 ruled the family
and flipped those pins; the general mask gate and the deleted `fq` guards are
the next entry.

Mutation note for the gate line: `cargo mutants` (27.1.0) generates **no**
mutant for an `if *fq {` gate — a deref of the `&bool` bound by the token
pattern is not a mutation site for it, in `parse_bg_redirect` and in the two
older gates (`parse/redirect.rs`, `parse/here_string.rs`) alike (all three
`fq` guards are gone since #264, subsumed by the mask gate below — the blind
spot applies to any future `fq`-style deref gate). What it does generate for
the parser is the whole-function value mutants; the `Ok(None)` one is caught,
the `Default::default()` pair is unviable (`BgRedirectResult` has no
`Default`). So a mutation run reporting no mutant at the gate line reports the
tool's blind spot, not a hole in the pins — the pins that own this rule are
the four-arm set above, and they fail on the ungated tree (verified by
stashing the gate: 7 unit + 4 integration pins fail, the deviation pin
passes).

## A redirect is made of unquoted bytes: one mask gate per parser, the `fq` guards are its redundant copy (task #264)

POSIX XCU 2.9.1 (`<redirection> ::= [[io-number] redirection-operator] word`)
reads a redirect from **unquoted** bytes, so a quote byte ends the operator
and begins the word (R1), and quoted digits are no io-number — the operator
takes its default descriptor (R2). One gate function,
`parse/redirect.rs::quoted_bytes(mask, from, to)` (mask slice, pad-past-end =
unquoted, the house idiom), plus `token_fd` for the digit rule; each parser
calls it once: `bare.rs` (whole operator suffix), `attached.rs` (first
operator byte, the dup arm's `&`, the operator tail into `redirect_op`),
`bg_redirect.rs` (the `&>`/`&>>`/`&>&`/`&>|` operator prefix). The
operand-side twin is `scan::heredoc::op::operator_word` (#323); the byte-level
twins that already encode the rule structurally are `clobber_word` (a quoted
`>` never terminates the operator word — `'1'>|f` absorbs the `|` at **both**
levels) and the raw-span readers `io_prefix`/`span_operator`/`string_span` (a
quote byte between the `<`s kills the heredoc/here-string operator; the digits
must begin the span). The `%`-prefixed capture operator (`parse/capture.rs`)
is exempt: `clobber_word`'s percent arm is its own rule, do not extend the
gate there. The byte scan never recognizes a `>`-family operator, so
**do not build a byte-level copy of the gate** — the two layers already agree
through `clobber_word`.

R2's rationale is measured, not guessed: the naive
"quoted digits ⇒ no redirect at all" **regresses** `'1'>|f` (bash-parity
clobber of fd 1 today: the operator bytes are unquoted, the redirect stands,
the quoted digit takes the default fd 1 — the descriptor bash used).
`token_fd` encodes exactly that: digits ∧ quoted ⇒ empty prefix ⇒ `parse_fd`'s
default.

`fq` is a **weaker copy of R1**, derivable from `parse/token/step.rs`: the
flag is set only when a quote opens an empty word and cleared by
`word_start()` on the first unquoted byte, so a fully quoted word has every
operator byte quoted and the mask gate fires on it. The three
`if *fq { return Ok(None); }` guards (`parse_redirect`, `parse_here_string`,
`parse_bg_redirect` #250) were guards duplicated inside the gate — deleted.
Order that proves it: land the gates, run the **full** suite, delete the
guards, run the full suite again (#250 measured `cargo mutants` to be blind at
an `if *fq {` line, so only the suite can show the redundancy). Here-string
`fq` was redundant for a second, structural reason: `string_span` requires the
digits at the raw span's start, and an `fq` word's raw span starts with a
quote byte.

The operator-end offset has **exactly one owner**: `path_offset` in
`attached.rs` and `bg_redirect.rs` *is* the gate's `to` bound (one past the
operator's last byte) — name it in a comment at both sites, do not add a
second offset (LESSONS: "Slice the word vector, its quote mask"). Mutation
notes for the gates: the dup arm's `&`-bit read (`attached.rs`,
`quoted_bytes(mask, op_pos + 1, op_pos + 2)`) has a provably equivalent mutant
— `op_pos + 1` → `op_pos * 1` widens the range by the operator byte at
`op_pos`, which the first-byte gate has already proven unquoted, so no input
distinguishes it (the surviving `replace + with *` in a mutation run here is
this equivalence, not a pin gap). The killable arms: the `op_end` width of the
`&>` gate needs rows quoting the **third** byte of the three-byte forms
(`&">"&p`, `&>"&"p`, `&>"|"&p` — a shortened gate turns them into pidvar jobs,
so pin stdout *order* and the no-file listing), and the multi-digit dup
fall-through (`12>"&"x` opens the file `&x` at fd 12, bash parity).

Measured flips worth naming: a coincidental parity turned into a documented
divergence (`echo a "&">x`: fdshell today wrote `x` = `a` like bash's `x` = `a
&`; under the gate the word prints `a &>x` and no file — the word-split family
owns it); rc 1 → rc 0 (`echo hi 1'>'` was an `invalid redirect` parse error,
`echo a '<'f` an ENOENT open, `echo a '&>'%v` an unset-fd-variable error); a
report-text flip (`cat "<f_in"x` now reports `cat: '<f_inx'`, the argument, as
bash does). Pin a redirect bug's fix at the **filesystem** (the scratch
listing), not only stdout: every row of the family shows its truth in which
files exist.

## The block-opener gate is a separator rule, so every arm that flushes a run must consult it (task #354)

A plain `&` inside a block's text (`for i in 1; do echo hi & done`,
`{ echo hi & }`, `case x in x) echo a & ;; esac`, `f(){ echo hi & }`) was the
statement split's async marker: the run behind the `&` was flushed as a
backgrounded statement and the block's closer never arrived, so the whole line
died as a parse error. The gate that decides "does this run open a block"
lived in the scanner's *separator* arm only; the `Async` arm duplicated the
flush and skipped the predicate. Rule: a predicate that classifies the text
being flushed has **one owner** (`segment/block/opener.rs::opens_run`), and
*every* arm that flushes a run — separator, `&&`/`||`, and the `&` — has to
call it; two copies of the gate drift apart the moment one gains a case.
`open_at_amp` is the same story one layer deeper: the block opener must be
opened with `word_active` cleared, exactly as the separator arm does, or the
opener word is scanned a second time.

At the parse layer the fix is a **terminator set**, not a flag. A word-start
`&` is a command-list terminator (`parse/semi/preceded.rs`, `Term::Semi` /
`Term::SemiAmp`) at every closer position, and the body slice **keeps** the
`&`: the body's own `run_script` scan marks the background flag, so no
`background` parameter threads through `run*`. Do not "propagate" the flag
from the outer parse — the outer parse does not know the body's shape, and a
flag threaded through three layers of `run*` signatures is a second source of
truth for a fact the text already carries.

Keep the leniency in the layer that needs it. Relaxing the statement-level
`peek` guard (`segment/bg/split.rs`, a `;` behind the `&` is bash's
"syntax error, nothing runs") would have been the one-line fix for the
`case x in x) echo a & ;; esac` shape, and it leaks: `echo a & ;; echo b` at
statement level is bash's rc 2 and fdshell's parse error, and it stays so
because a case arm's `;;` behind a `&` never reaches that guard — the block
scan owns the run. Measure each shape against bash before choosing the layer;
the two shapes look identical and are not.

The suite's own artifact is worth remembering: `tests/async.rs`'s
`scratch(tag)` was a **cwd-relative** name (`async-<tag>-<pid>`, removed by
`contents()`), and `glob::tests::relative_pattern_walks_from_the_base_fd`
asserts that `a*` matches **nothing** in the crate directory. A leaked
`async-*` file — trivially produced by a per-iteration redirect target, see
above — fails an unrelated test with a message that names neither. After a
suite run, check `git status --porcelain` for `??` in the crate directory, and
never name a scratch file with something the shell is supposed to expand.

Task #465 made that rule mechanical, in both directions:
**no test may create a file in the package directory** — the package dir is
the CWD of the unit tests and of the integration binaries, so a killed row
poisons an unrelated CWD-relative assertion (and the mutation baseline)
instead of just itself. Every file-creating row runs inside its own guarded
pid+counter scratch dir (`tests/async.rs`: `scratch(tag)` returns a path
inside one, its `Drop` owns the files, `contents()` is read-only; the dir is
allocated exclusively per
LESSONS: "pid + counter is collision-free only if the dir dies with its process"),
and a pin that depends on the process CWD pins its own scratch CWD
(`glob/tests.rs::relative_pattern_walks_from_the_base_fd` chdirs into its own
**empty** guarded dir — the two arms must keep answering differently; the
process-global `chdir` is safe exactly because nextest runs each test in its
own process, which is why the workspace forbids `cargo test`). A SIGKILL (a
nextest slow-timeout) runs no `Drop` at all, so the fix is *where* the file is
created, never a smarter teardown.

## A physical line's region list is one global stream, so a boundary that flushes mid-line must leave the cursor on the line (task #313)

`cat <<A & cat <<B` + four body lines printed `x` and then ran `y`/`B` as
commands: the plain `&` flushes the runs it terminates, and
`segment/bg.rs::mark` parked the cursor at that flush's **resume** — the end
of the physical line's **last** body region — while also bumping
`book.line_start` past the `&`. The command text behind the `&` was therefore
never scanned, and its body lines became statements. Every other separator is
fine because it flushes at a boundary the region stream does not straddle: the
`;`/newline flush sees the whole line, and the `&&`/`||` layer hands out
bodies by the same global count (`cond/parts.rs::take_bodies`).

The invariant ("bodies are allocated in **global per-line operator order**",
the entry above) has a cursor half that the `&` split was missing: a physical
line's region list is **one** stream, so a boundary that flushes *inside* a
line must (1) claim only its own prefix regions, (2) leave the cursor
**on the line** (`amp + 1`) so the text behind it is scanned as runs, (3) keep
`line_start` at the physical line's start, so the suffix flush's `assigned` =
`operator_count(line, line_start, run.off)` picks the suffix's region by its
**global** index, and (4) publish its resume as `book.body_floor`, so no later
flush of that line resumes inside a claimed region. `mark`'s tail guard (`if
book.i <= amp`) stays the sole advancement rule (see the #326 entry);
`segment.rs` still `continue`s after the `Async` arm.

**Measure the plan's fix, not only its bug.** The plan's §2.1 widened
`flush_line`'s region window from the flush's to the physical line's bounds
(`heredoc::line_start` / `line_end_after`). Measured, that widening is
**unnecessary** — with `line_start` untouched, the suffix flush's window *is*
already the physical line — and it **costs** the glued form: the window that
swallows the `&` reads the operator's word as `A&` (`&` is an ordinary word
byte for the tokenizer, `scan::heredoc::lines::token_word_end`), so no line
matches that delimiter — and since task **#364** that is the end-of-file
claim: the glued line's first operator claims the rest of the stream and the
suffix behind it carries an empty tail region instead of flushing body-less;
the two shells still part on the warning (fdshell warns, bash reads `&` as the
operator, pinned in
`segment/bg/tests.rs::both_the_glued_and_the_comment_suffix_carry_their_bodies`).
One unit pin
(`segment/line/tests.rs::flush_line_indexes_the_line_stream_globally`) records
the two flushes of the same line and the index each uses; keep the window
where the caller put it. The two rows the widening was meant to fix
(`cat <<A & cat <<B # note`, glued `cat <<A& cat <<B`) are not new rules: a
run that trails its physical line is flushed body-less
(`flush_line_multi_line_runs_are_body_less`) and a line whose operator word is
unreadable claims no regions (#275's all-or-nothing granularity). They stay
pin-as-measured divergences.

Pin-writing rules, both of them bitten here: a background-job pin **reaps**
its job, and `wait` must be the script's **last** line, written `wait;`, or
`wait $!` — a bare `wait` at the end of a line inside a multi-line script
opens fdshell's event-`wait` **block** (`POSIX_COMPATIBILITY.md`), so a pin
ending `…\nwait\necho tail` is a parse error at `script.rs:53`. Async output
has **no** order: the *same* binary printed `x y` and `y x` on consecutive
runs of the same script, so compare line **sets** (the `lines()` helper sorts)
or give each writer its own file; pinning the concatenation is a flake. fd-3
rows go through `run_fd3_closed` (LESSONS/#312), and `git status --porcelain`
after the run catches a leaked `async-*` scratch file before it breaks
`glob::tests::relative_pattern_walks_from_the_base_fd`.

Task #463 adds two facts to that rule. A line **missing** from a
`Command::output()` capture is not a scheduling race: the harness reads to
EOF, EOF needs every writer closed, and the pin's `wait` precedes the exit — a
write that happened is never left behind, so a missing line means the writer
wrote nothing, died, or wrote elsewhere. The load-dependent channels of these
rows sit **outside** the assertion: nextest's 10 s per-test slow-timeout, and
the harness's spawn failure, LESSONS: "e2e tests that assert" (a
`.output().unwrap()` in a helper reports fork `EAGAIN`/`ETXTBSY` as an
`io::Error` and is itself a flake) — which is why the fix here is the
per-writer shape and never a retry. Second: a **direct** run of a test binary
is not a load detector for a file whose rows share a pid-named scratch file,
because libtest threads share the pid and two rows using one tag collide on
one file (measured: 16 of 50 direct runs of the async binary red on an
unmutated tree, all of them in the two rows sharing `mla`/`mlb`); the loop
must run under nextest, where every test gets its own process.
`safe/fdshell/tests/async.rs::a_conditional_with_a_heredoc_prints_its_body_and_records_a_job`
is on the per-writer file shape now, and it is green in 350 focused runs under
concurrent full-suite load.

Resolved by task #525 (rule 17): `mark`'s `amp + 1` is now computed **once**
(`let past_amp = amp + 1;`) and shared by both consumers, so the family sits
at one site and a mutation there hits the load-bearing consumer too — the two
mutants this entry recorded as **provably equivalent** (`+`→`*`, `+`→`-`) are
now **caught**, killed by existing pins
(`segment/bg/tests.rs::invalid_splits_are_marked` and
`tests/run.rs::block_body_ampersand_then_semicolon_records_no_job` go red at
`-j1`). Why they were equivalent before the sharing: the sole advancement rule
directly below normalized every value ≤ `amp` to `amp + 1`, so the fast path's
mutated write was recomputed away and the final `Book` state was identical
byte-for-byte — the convergence became observable the moment both consumers
read one value. Deleting the tail guard is *not* an option (that entry pins
what it protects).

## A `;` token is a newline in disguise: the body-slice rule must read the token's byte (task #355)

`for i in 1; do echo a & ; done` ran `a` with rc 0 where bash stops with rc 2:
`trim_semi` cut the trailing `;` **token** off the body slice, the body text
ended at the `&`, and `segment/bg/split.rs::peek` saw end-of-input behind it —
a valid split. The fix is one rule, in the layer that cuts the slice: a `;`
token glued right behind a plain `&` is kept **in the body text**
(`parse/semi/trim.rs::trim_body` / `body_end` / `trim_condition`, predicate
`preceded::amp_semi`), and the body's own `run_script` scan marks the split
invalid and runs nothing — no new error path, no flag threading, exactly the
#354 rule "the body's own scan is what marks the flag" read one byte further.

The tokenizer emits a `;` **token** for a `;` byte, a newline **and** `)`
(`parse/token/step.rs`), with the token's byte range pointing at the real
byte. So every body-slice rule that wants bash's *same-line* semantics must
test `line[token.start] == b';'` — `do echo a & ; done` is bash's rc 2 while
`do echo a &\ndone` is bash's rc 0, and the two differ **only** in a byte the
token list spells identically. A "newline in the gap" test cannot fire (a
newline emits its own `;` token, so no newline can sit between the `&` and the
glued `;`), and the body's own scan stays inert to a trailing `;`/newline byte
in body text — so rc/output pins cannot see a kept `;` and
**body-text unit pins** measure the predicate's arms
(`parse/semi/trim/tests.rs` asserts the slice's text, never the rc). Both maps
(`preceded.rs`, `trim/background.rs`) run with no miss, and the equivalence
record this entry used to carry is gone.

`;;` is a **glued** pair (`head.end == tail.start`), `; ;` is not, and the
glue is what distinguishes a `case` clause separator from a statement
terminator: `x) echo a & ;; esac` keeps the accepted `echo a &` body (the pair
head is the separator), `x) echo a & ; ;; esac` keeps the `& ;` in the arm
(the head is a terminator, the leftover tail is absorbed by `parse_clauses`'
leading-`;` skip). Read the glue from the pair's byte ranges, never from the
token words.

Keep the leniency in the layer that needs it (the #354 entry): relaxing
`split.rs::peek` fixes nothing (`echo a & ; echo b` at statement level is
already bash's rc-2 shape fdshell reports rc 1) and relaxing the **token**
check rejects `… &\ndone`, which bash accepts — the token's byte is the only
shape that separates the two. And the body-slice rule is a **statement-text**
rule: `case` patterns, the `case` word and the `for` word list keep the plain
`trim_semi`, because there the `&` is no slice boundary at all. In the `for`
word list a plain `&` **is** bash's async operator, and the rule at that
granularity is a **token gate at the builder** (task #360, it flipped the
pin-as-measured): `for_block/words.rs::rejects_operator_word` reads the list's
tokens through the ONE predicate of task #524, and
`for_block.rs::tokens_to_for` bails with the `do` expectation, so the slice
`trim_semi` owns never carries a plain `&`. Three facts of that gate: bash
reports the **earliest** offending token, so the gate precedes the closer and
empty-body validators (`for i in 1 & ; do; done` says `expected 'do'`, not
`'do' body is empty`); the gate reads the **untrimmed** slice, because
`for i in 1 ;&; do` tokenizes as `1`, `;`, `&` and `trim_semi` leaves the `&`;
and the rule is **parse-time**, so a `&` that expansion produces (`for
i in $(echo '&')`) stays a word, as in bash. Quoting is the span gate's, not a
byte compare — `"&"`, `'&'`, `\&` (the pair stays in the word text), `x&` and
`x&&` stay words; the **standalone** `&&`, `||` and `|` are operator words and
the whole set is read through ONE predicate now (task #524) —
LESSONS: "A separator-shaped word needs the span gate" The rule has
**one granularity** and no scan-side twin: the run layer never re-derives a
word list, unlike the closer/opener scoring of task #306, whose rule lives at
the scans' place **and** seed.

The same layering decides the newline **behind** a top-level `&&`/`||` (task
#492): POSIX #2.9 makes that newline part of the AND-IF/OR-IF terminator, so
the join is decided in the scan — the one granularity that sees physical lines
(`segment/join.rs`) — and every granularity that never re-scans keeps its own
answer: the body-slice trim above, the REPL's own completeness rule (its pins
are in `repl/complete/tests.rs`). One shape cannot travel through the scan: a
physical line that claims a body region — its `<<` in the joining run's own
text **or** in a `;`-separated run ahead of it — cannot hand the scan its
region text and keep the body attached, so the scanner leaves per-line
segments, each with its own bodies, the runner's mark rides on the run whose
own text ends on the terminator (never on a `;`-separated run flushed beside
it), and the concatenation of the physical lines the operator continues onto
happens in the runner (`script/merge.rs`) **as the same-line spelling**: the
links share one line, separated by spaces, because the parse layer reads a
newline as a `;` token — an operator left at the end of a synthesized line is
no operator token for it, so a newline separator splits a chain of two
operators back into statements and loses every operator but the first (pinned
in `tests/heredoc.rs`). A link that is itself a scan-joined run carries the
newlines the scan stepped over **inside its own text**, so the scan leaves
their offsets on the segment (`Segment::Statement::joins`, claimed per run by
`segment/line/flush.rs::run_joins`) and the chain writes each of those as a
space too. A newline that is **data** stays a newline: a quoted word's, and
the one that ends a `#` comment (the parse layer reads comment text only up to
it, and a space would let the comment swallow the links behind it). The
exception has a visible cost, pinned as measured in `tests/heredoc.rs`: a
chain with a comment on one of its middle links still splits at the comment's
newline, so that one shape does not produce what bash does; closing it means
discarding comment text, a rule the parse layer owns and the runner must not
re-derive. The condition granularity closed its own half there (task #498) and
closed the other half through the **same** scanner (task #557): the slice
**inherits** the scan's join verbatim — the cond walk splits on operators
only, so the join rows sit at bash's value — and the run layer now splits a
condition at a real **separator** too, asking `scan_segments` rather than
re-deriving it, so a condition runs every command and gates on the last, at
bash's value; both are pinned at
`tests/cond_blocks.rs::the_condition_runs_every_command_and_gates_on_the_last`,
and the splitter's own answer is pinned in `cond/units/tests.rs`.

The byte is read at a second place now (task #415): the `case` clause list,
whose POSIX #2.9.1 production is a `newline_list`. An empty slot there is
legal when a newline spells it (`case x in` + newline `esac`, bash rc 0) while
a **real** `;` in it is the violation (`case x in; esac`, bash rc 2) — the
same split the tokenizer cannot see, so the guard asks the one owner the byte
rule already has, `parse/semi/preceded.rs::semi_byte`. It reads only the slot
the walk left **empty**: the leading-`;`-before-a-clause leniency (task #300)
is a different question, and making the byte rule general there would flip
those pins. Pins: `parse/case_block/tests.rs`
(`a_semicolon_byte_in_an_empty_clause_list_is_the_clause_error`), whose two
accepted rows kill the byte test from both sides, and `tests/case.rs`
(`a_semicolon_byte_in_an_empty_clause_list_is_a_parse_error`).

The byte is read at a third place now (task #423), from the other side: the
stray-`;;` predicate is **one rule at two granularities** — the byte reader
answers at a real pair's head byte (gap spaces/tabs only), and the token
reader answers inside body slices with the `case` clause walk's own stop test
— and because that walk asks its stop at the end of **every** token, the
newline's `;` word pairs with the real `;` before it and the token reader
would fire on `echo a || ;\ndone` (#367's row) and `;\n;` shapes (#487's
family), both pinned must-not-fire. So the token-level stop re-reads bytes:
the tail token's start byte must be a real `;` and the gap spaces/tabs only
(`parse/semi/semisemi.rs::real_pair_gap`) — the byte reader's rule restated,
never the token words. Pins: `parse/semi/semisemi/tests.rs` (one test per arm)
and `tests/semi_semi.rs` (the two readers' families, each row commented to its
owning rule).

## A condition slice **cuts** the `&`: the job fact travels as a parsed-block field (task #356)

`if true & then echo x; fi` parsed and ran (task #354) with **no** job: the
condition text goes to `run_cond_list` (`if_exec.rs`, `loop_.rs`) with its `&`
already **cut** by `trim_condition`, so nothing marked a part background, the
arm gated on the condition's own status, and `cd`/`exit` in a condition
reached the parent. bash records one background job per condition run.

Body and condition are **different carriers** of the same fact, and the #354
rule
("the body slice keeps the `&`, its own scan marks the flag — a flag threaded through the `run*` layers is a second source of truth")
has its boundary there. A body is **re-scanned** (`run_script` →
`segment::scan_segments`, the single validator), so its text carries the `&`.
A condition is never scanned **by the parse layer** (task #557 added a
run-layer scan of a multi-unit condition, through the one shared scanner —
this rule is the parse layer's and survives): `run_part` → `run_one` →
`parse`, and the parse layer rejects a bare `&` (`parse/command_args.rs`
`UnexpectedChar { ch: b'&' }`), so keeping the `&` there turns every accepted
`&`-terminated condition into rc 1. Making the text carry it would need a
**second** split-time validator in the run layer (`segment/bg::mark`'s
glued-byte rules, `cond/part.rs::reconstruct`'s heredoc rebuild), on every
statement of every script, where a statement's text never ends in a bare `&`.
The cut is load-bearing (it feeds the condition's `cond_bodies` heredoc
indexing and the `& ;` scan of #355), so the fact lives nowhere in the text:
the parse layer computes it once (`parse/semi/trim.rs::condition_background` →
`IfBlock`/`ElifArm`/`LoopBlock::cond_background`) and hands it to
`run_cond_list`'s **existing** `background` argument. No `run*` signature
grew; the flag has one owner.

The predicate reads the `;` **token's byte** (#355's rule reused): a newline
byte steps the walk back — `if true &` newline `then` is a job, measured like
`& then` — while a real `;` byte stops it, so `if true & ; then` stays #355's
rc-1 parse error with no job. The two arms are killable
**only as a pair of slice-level unit pins** (`parse/semi/trim/tests.rs`
asserts the bool on the very slice `trim_condition` receives); rc pins cannot
tell them apart, and the flag's effect is invisible to rc where the
cond-list's last part is empty: `if true && & then` sets the flag and records
**no** job (`cond/part.rs` returns early on an empty part; measured rc 0, no
job, bash rc 2) — a mutant on the predicate's `&` arm that flips only that
shape is an equivalence class, and that pin is the proof. The `for` word list
never calls the predicate (its `do` search stays `Term::Semi`), so the
acceptance's "must not leak" half holds by construction.

Job pins for a condition: the **record** is the observable, one per condition
**run** — a `&`-terminated loop condition records one job per iteration (the
count is the iteration pin), every pin ends with `wait`, loop rows go through
`run_bounded` (a dropped control signal makes such a loop re-test forever; a
background child must be killed on the bound), and in `tests/cond_blocks.rs`
the pid comes from a **file** in the scratch dir
(`run_in` + `builtin echo $! >pid`), never stdout (10 contaminations in 300
runs, that file's own comment).

Two shapes the measurements named as their own tasks, both the same arm list:
a compound condition (`{ … } &`, `for … done &`) and a short-circuited last
part (`if false && true &`) stay foreground (**#352**); a loop-control
**keyword** with the `&` (`while break & do echo x; break; done`) is a **job**
too (**#362**, closed) — the arm list in `run.rs::run_parsed` is the flag's
single owner, so it gained the three keywords: the child runs the keyword in
its own copy of the state (`loop_depth`, the function frame) and its signal
dies there, while the parent records the job and continues with the async 0
(`exit &` was parity, `exit` being a builtin). Pins:
`src/tests/run.rs::a_loop_control_keyword_with_the_ampersand_records_a_job`
(one row per keyword),
`run/async_job/tests.rs::loop_control_dies_with_the_child` (the `spawn`
level), `tests/async.rs::a_loop_control_keyword_with_the_ampersand_is_a_job`
(stdout+rc parity only; bash's stderr wording of a top-level keyword differs).

## A parse-level keyword inherits an operand grammar — check the grammar you inherit (task #290)

`unset` is a parse-level keyword (`parse/detect_keyword.rs`), and it was
written as the fd-variable keyword's twin: its operand list reused the
`%`-prefix grammar, so `unset v` — bash's spelling, advertised by fdshell's
own `help` ("Remove variable") and listed in the README — was a
**hard parse error** (`variable must start with '%'`). The failure mode is
worse than the missing feature: a parse error is a statement-level loss, so
`unset v; echo hi` printed **nothing** and exited 1, and no shell variable
could ever be unassigned. The check to apply before reusing another keyword's
operand grammar is to write down what that grammar **rejects**; every
rejection at parse level is a whole statement, not one word.

Measurement set the scope, and it says **accept everything**: bash 5.3.9
validates no operand of `unset` at all — `unset 1abc`, `unset a-b`, `unset
""`, `unset 1`, `unset '$#'`, `unset -v v` are all rc 0, the ones naming no
variable silent. So the parity fix is
"each word is a name, an unbound name is a run-time no-op" and the detector
becomes **infallible**; adding `not a valid identifier` validation (the shape
task **#166** proposed) would be a parity loss, and retires `unset` from that
task's list (**#387** records the measurement; `export`/`read`/`for` keep
bash's check). The one measured divergence was option *validation*:
`unset -x` is bash's rc-2 `invalid option`, fdshell's rc 0. Deleting the two
now-unreachable `ParseError` variants (`ExpectedVariableNameAfterUnset`,
`VariableMustStartWithPercent`, STYLE §4.16 / §4.17) is the signal that the
parse layer has no decision left to make — a future option surface (`-f`,
`-v`, namerefs) must reintroduce errors deliberately, not keep them around.
Task **#510** did exactly that, and the deliberate reintroduction is the
lesson's proof: the surface scans at parse level and **reports at run level**,
so the detector stays infallible and the statement survives (LESSONS: "The
option-word grammar is said once; the spec is data and each surface keeps its
meanings, status and wording").

One fact, one owner: a shell variable lives in **four** places — `strings`,
`exports`, the inherited `environ` row, and `ifs` when the name is `IFS` — so
the removal is one `ShellState::unset_var` sitting next to `set_var`, which
owns the write side and the `IFS` sync. Missing the `environ` half is
invisible to a naive test and breaks the real ones:
`substitute/resolve.rs::var_value` answers `$HOME` / `${HOME:-x}` from the
inherited snapshot, and `exec/environ.rs::get_environ` keeps exporting the
name, which is exactly the row task #287 had to record as
**"not expressible"** in `tests/cd_expand.rs` (`unset HOME` could not be
written at all). With the `environ` half, `unset HOME; cd` is bash's
`HOME not set` at rc 1, and the fallback lookup has a test that reaches it.

Namespaces and `$_` are the parts that stayed: `%name` is the fd namespace
(STYLE §5) — it closes the descriptor, drops the fd array of that name and
detaches a **named** task only (a plain-`&` job is unnamed and stays `wait`'s,
task #326) — and a plain name touches no fd, so `unset x` and `unset %x` on
the same name are different statements, both pinned. `$_` is the
**last operand's** stored name (the word as written for a shell variable,
`%`-stripped for an fd one, the array name for `%arr[%src]`), and for a
keyword with **no** operands bash's fallback is the command word itself
(`unset; echo $_` → `unset`), the same shape fdshell already had for `true`. A
quoted operand needs no extra code: a `Token`'s text is already the unquoted
word, so `unset "v w"` names `v w`.

Two divergences stay open on purpose and are pinned as measured, not fixed
here: `unset NAME` leaves a **function** of that name defined (**#386**, bash
removes it → `command not found`), and `unset` reached through `builtin`
(`builtin unset %x`) is still `"unset" is not a shell builtin`, owned by
**#335** with the rest of the quoted-keyword gate.

## EOF is sticky on a pipe and an event on a terminal: an "ignore it" policy needs the interactivity gate, not only its option bit

The REPL's EOF policy was the option bit alone: `ignoreeof` on ⇒ print
``use `exit' to leave`` and read again. `read(2)` on a pipe at EOF returns 0
**forever**, so the loop livelocked — `printf 'set -i\n' | fdshell` printed
4,607,705 hint lines in 2 s and was killed by the timeout (rc 124), same for
`set -o ignoreeof`, both on `master`. A terminal hides the bug: there EOF is
an **event**, so the shell prints exactly one hint and blocks in `read`, which
is what the old pty-adjacent tests saw and pinned as "stays alive". **Rule:**
an option that means "ignore this EOF" is the conjunction of its bit **and**
"this loop is interactive" wherever the input can reach a permanent end — bash
shapes it identically (a non-interactive shell exits at EOF:
`echo 'set -o ignoreeof' | bash` → rc 0, and `echo 'set -i' | bash` is
`set: -i: invalid option` rc 2, so a bash script never reaches the policy).
Pin the whole 2 × 2 matrix in-process on the cached state (`repl/tests.rs`:
`ignoreeof` × `interactive`, with the `true`/`false` pair at equal option
values killing the `&&`→`|`, `&=`→`|=` and `== 0`→`!= 0` mutants), because the
tty arm of a *syscall-time* branch is unkillable from the safe crates (see the
`script`-wrapper lesson above) — caching the answer is what makes the cell
reachable at all. Then pin the end-to-end rows: exit code, hint **count**
(pipe mid-continuation emits one hint per EOF read — the continuation read
that breaks, then the next primary read, so two), and aliveness.

## A keyword block behind a `|` is a command: the command-position rule has a fourth arm, and every reader of that rule must carry it

`echo a | while :; do echo b; break; done` printed the loop's text as data,
because the classification the scan applies to every word — run start, cond
part behind `&&`/`||`, argument — had no arm for the word behind a pipeline
byte, and the parse model could not represent the answer anyway:
`Pipeline.commands: Vec<CommandLine>` typed **every** stage as a command line.
Task #292 added the arm and the type (`Stage::{Command, Block}`), and the
lesson is that this is one rule with many readers, all of which move together:
`segment/block/stage.rs` (skip the block's span inside the run, so the block's
own `;` never splits the statement), `segment/group/stage.rs` (the arm's gate,
asked by the cond layer too), `keywords/position/payload.rs` (the tail behind
a `|` is `Place::Command`, so the block's keywords nest; the rule moved out of
`position.rs::after` on task #439), `cond/boundary/block.rs` (the in-block
depth walk scores the same word), `parse/pipeline/stage.rs` (a stage parses as
a block), `pipeline/child/block.rs` (the fork runs it through
`run::run_parsed`, the background-job shape). A subset of those six is a
half-state, not a partial fix: the span skipped while the parser types stages
as commands cannot be represented, and a block stage handed to the parser
while the scanner split at the block's `;` never arrives.

The gate's byte test is `parse::pipeline_pipe` — the tokenizer's own pipe rule
— never a byte compare, so a quoted `"|"`, an escaped `\|` and a `|` absorbed
into `>|` / `&>|` / `%>|` stay word data, exactly as the token layer reads
them (the standing rule that the byte- and token-level scans must agree). The
`||` pair is not this arm's (its payload belongs to the cond arm, task #236).
A `{ …; }` at the stage position **joined** the arm with task #186, and it
joined at the reader that owns the brace: `segment/group/stage.rs`'s arm is
now the classification's `Some(false)` answer inside `group_at_run`, so
`echo a | { echo b; }` runs the group in the stage's fork exactly as bash does
— the fold this entry's "one rule, many readers" lesson asked for, not a
second gate. Its pins: `tests/group.rs::the_group_runs_as_a_pipeline_stage`,
the byte rule's direct pin `segment/group/prefix/tests.rs`, and the splitter's
`parse/pipeline/tests.rs` (a pipe *inside* the braces is the body's own).

Two consequences came from measuring, not from the design. `time` behind the
`|` is seeded past by the *shared* span rule, so the span covers the loop
while the parse layer keeps `time` as the stage's word 0 (rc 127, where bash
rejects the line with rc 2). And a stage is a **fork**, so the fork's known
gaps show through the new shape: a stage's `cd`/`wait` (**#381**, since closed
— the stage's fork answers the intercepted table, so these rows moved to bash
parity), a redirection written after the block's closer (**#298**, since
closed by the block tail), and `while read` (`read`'s own divergence) all
behave as they already did for a command stage. Pin the family, not the
headline row: `tests/loops.rs` (every loop keyword, `break`/`exit` scope, the
builtin-`wait` gate), `tests/pipeline.rs` (a middle block stage, the stage's
own redirect, captures, `time`, heredoc, function definition),
`tests/cond_blocks.rs` (the seven rows that left the "body that never returns"
list) and `segment/block/stage/tests.rs` (span ends, glue, quotes, comments,
the builtin gate).

## A construct opened mid-run is invisible to the REPL unless the scan records its closedness (task #294)

`repl/complete.rs` keeps the prompt reading on a
`Segment::Block { closed: false }`, and a construct opened **mid-run** —
`true && { …`, `true && while :; do …`, `echo a | while :; do …`,
`true && f() {` — is never a block: the mid-run scanners skip its span *inside
the run*, so it flushes as a plain `Segment::Statement` and the REPL answered
the first line with the parse error. The closedness existed in all three arms
and was dropped at each of them; the fix carries it as one flag
(`Book::midrun_open` → `flush_line` → `Statement::midrun_open`). Four edges
the measuring cost:

1. **Three arms, one flag.** `group/opener.rs::scan` (the `{ …; }` cond part),
   `block/midrun.rs::skip` (a keyword block after `&&`/`||`) and
   `block/stage.rs::skip` (a keyword block behind `|`) each set it; a flag set
   by only one of them reproduces the bug for the others, so each arm gets its
   own unit row, never one shared row. The flag is inert for `run_script`: the
   parse layer owns the missing-closer message and its pinned rc (decided in
   #232/#236, both closed), the REPL owns the buffering. Do not "unify" them
by bailing in `run_script`.
2. **The end-of-input resume is what makes stamping the whole flush sound.**
   Both span rules resume at `line.len()` when unclosed, so the flag is set
   exactly once, at the very end of the scan, and no boundary or later flush
   follows it. Hence `echo a; true && { echo g` stamps **both** statements
(the
   physical line as a whole is unfinished), and `bg::mark`'s `&`-flush can
   never see the flag set. A per-run stamp would be a `Run`-level field and
   change no observable REPL decision.
3. **bash runs nothing of a line with a broken construct; fdshell executes the
   buffered prefix at EOF.** `echo a; true && { echo g` prints `a` and reports
   `group is missing a closing brace` (rc 1 in a script), where bash parses
the
   whole line first, prints its `unexpected end of file`, and exits 2 — the
   REPL's rc-1-vs-2 family. Pin it (`tests/repl.rs::
   statements_before_an_unclosed_midrun_run_at_eof`), never "fix" it silently.
 4. **A heredoc body is never scanned for mid-run openers** (the flush's
resume
    skips the body regions), so `cat <<T` + `true && {` + `T` stays complete:
    the flag inherits the region skipping, and adding a body scan would break
it
    (`segment/tests.rs::a_heredoc_body_hides_a_midrun_opener_from_the_stamp`).
    The same skipping is why the body's opener text is never a statement.
 5. **A construct's `closed` measures only its own closer**, so a span that
    swallows a statement tail has to report the tail's unclosedness separately
—
    a run-start span has no flush for this flag to land on. Hence
    `Segment::Block::midrun_open`, set by the group builder alone; the keyword
and
    definer arms already report a tail through their own `closed`. Pins:
    `segment/group/tests.rs`, `repl/complete/tests.rs`,
    `tests/repl.rs::a_closed_group_with_an_unclosed_tail_group_buffers`.

Do **not** model the fact as a fourth `Segment` variant: every exhaustive
`Segment` match in the suite enumerates all three variants (~35 arms), so a
new variant forces an arm at each; the `Statement` field cost 7 sites, and
`background` (task #326) is the precedent for a scan-level flag travelling on
the statement. One shape stayed out of reach, and was pinned as complete: a
brace whose next byte is not an opener boundary is a **word** (the
`group/word.rs` rule, task #141), so `true && {` at the end of input recorded
no span at all — the twin of the run-start `{` gap, an opener-word limitation,
not a mid-run one. Task #402 closed it: the **byte** predicate now counts end
of input as a boundary (both title shapes buffer, pins flipped in
`repl/complete/tests.rs` and `tests/repl.rs`), while the **word** predicate
deliberately does not — it is reached in argument position too, where bash
keeps `echo {` a word, so the byte form's callers each apply the
command-position rule (`group_at_run`) that keeps the argument brace a word.

## A block's tail is parsed **at** its closer, by one module every builder shares (task #298)

A redirection written after a keyword block's closing keyword belongs to the
whole block (bash: `while :; do echo a; break; done > f` files the loop's
output). It is invisible to every builder: the closer's own separator (`;`,
newline) ends the block span, so the tail rides in the block's text and
`semi::up_to_closing` truncates it away. The fix is not a per-builder patch:
`parse/block_tail.rs` parses the tail **at** the closer — the closer index,
the glue split, the operator family (`>`, `>>`, `<`, io-number, `>&N`, `>&-`)
— and each of the six owners (`while`/`until`, `if`, `for`, arithmetic `for`,
`case`, event-`wait`) stores a `redirects` list the executor opens with
`redirect::Scope::run`. `{ …; }` had its own `split_close` for years; the
lesson is that a rule shared by six parsers needs one module, not six copies.

**The closer is one rule read by two scans.** The byte scan
(`keywords::keyword_delta`, `boundary(word, len, extra)`) decides where a
statement ends; the token scan (`block_tail::is_closer`) decides which token a
builder truncates at and where the tail starts. `done`/`fi`/`esac` already
accepted `&`/`|` as a boundary byte (`done&`, `done| cat` — the tokenizer
splits those); adding `<`/`>` to the same set made the glued `done>f` a closer
for the byte scan, and the token-side set had to gain the pair to match. The
two sets are documented as a pair in both files. A glued closer costs the
word-list leniency: `for x in done>f; do echo A; done > f2` used to parse, now
it is a parse error — bash rejects the line outright, so this is parity
gained.

Three measurement facts that changed the design:

* The scope opens **before** the block's own word list / condition runs, so a
  failing open stops the block before anything expands (`for x in $(touch m;
  echo a); do :; done > /nope/x` leaves no `m`); the restore at the block's
end
  also undoes an `exec > z` written in the body. Bash's ordering, pinned.
* The closer index is the **last** match, not the first: `while :; do echo
  done; break; done>f` has a `done`-shaped body word. Word data wins; the
  pattern `case x in done) … esac>f` is the same rule at the arm position.
* A chained glued redirection (`done>f>g`) opens the single file `f>g`,
because
  fdshell never splits a word at an operator byte — the documented rule of
  `POSIX_COMPATIBILITY.md` ("Operators are recognized at word starts"),
identical
  for `echo a>f>g` on `master`. Do not fix it inside a block-tail task.

Re-measure on `master` before calling a shape a regression of this change:
`for x in done; do echo $x; done > f` was already `expected 'do'` rc 1 there
(the closer-shaped word-list word of the byte-level scans, tasks **#306**
and **#310**, is closed since), and the file-creating `echo a>x` family is
the documented no-split-at-an-operator word rule of
`POSIX_COMPATIBILITY.md`. Pin both as
pre-existing, name their owners, and let the block tail ship.

**A glued closer inherits the operand's whole grammar, quote spans included.**
Splitting `>f` off the closer word makes the tail word a *slice* of it: its
mask starts at `kw.len()` and its zero-byte quote spans — a `""` pair that
adds no byte is recorded at the index it opens at, in the **word's own** text
(task #321) — must shift by that same `kw.len()`. `envassign::value_spans`
looks alike and is off by one, it steps past the `=` as well. A text assertion
cannot see the shift: the target text is driven by the mask, so an emptied,
unshifted, or divided span list prints the same text. The statement level runs
the shape now that the gate reads a glued keyword's own bytes (**#413**) —
pinned end to end in
`tests/block_redirect.rs::a_glued_closer_takes_its_redirection` — but it can
only assert the file's contents, so the module's own test has to compare the
whole `RedirectDef` with the spaced spelling's **and** name the exact span
values, or the shift ships untested.

The same module lost a `||` to the same lens: stopping the walk at a
`<<`-shaped token needs the token test alone (`<<T`, `<<<hi`), because
`parse_redirect` never reads a `<<` as a path redirect, so the io-number form
`3<<T` stops there anyway. The extra raw-span `span_operator` disjunct (the
group's shape test) never carried the rule alone — an equivalence's source,
removed, not documented away.

## A statement of redirections **is** a command: gate on the loop's own predicates plus the here-doc-operator arm (task #303)

`>f` reported `failed to resolve command path: ">f"` / `">f" not found` at rc
1. POSIX #2.9 makes a list of redirections with no command word a **command**:
the redirections apply, the shell's descriptors come back, the status is
**0**, and **no fork** happens. Two surfaces, one small each. The parse gate
(`parse/command.rs`) calls `parse/command/redirect_first.rs::leads` right
after `envassign::prefix_len`, and `build` constructs a `CommandLine` with an
**empty** command word; `run/cmd.rs` runs that shape in-process through
`redirect::Scope` (the `: >f` machinery, so a failed open fails the command rc
1 with the fds put back) and `child/run.rs` has the matching arm for forked
pipeline stages, placed **before** the `$_` send because the child's `$_` dies
with the fork (the arm's `$_` rule is at the end of this entry: bash does
**not** leave `$_` alone).

**The load-bearing shape is the loop's own predicates plus the here-doc arm — one disjunction, in the loop's order.**
The gate fires on the raw word-0 token through the
**same predicates the collection loop uses** (`parse_bg_redirect`,
`parse_here_string`, `parse_redirect`) with task **#345**'s here-doc arm
(`is_operator`) as a member, so it inherits every operator-quoting gate and
adds no operator vocabulary. The `specs.is_empty()` branch that used to
**replace** the predicates for a statement carrying a here-doc body was
over-broad, and task **#488** deleted it: a here-doc body behind word 0 no
longer closes the gate for an operator that **carries its operand** — `>f`
written alone is already this family (this entry's rule), so `>f <<EOF` and
its siblings `>x <<EOF`, `>>x <<EOF` and `>| x <<EOF` are too, at bash's rc 0
with the operand created. The surviving guards are the **bare** operator words
(`> <<EOF`, `>| <<EOF`), and they now report the loop's own parse error, not
the operator-word report. The rows the old branch decided are pinned at
`tests/redirect.rs::a_heredoc_only_statement_is_a_redirect_only_statement`,
`parse/command/redirect_first/tests.rs::the_gate_fires_on_a_heredoc_word_zero`,
`parse/command/redirect_first/tests.rs::a_bare_operator_without_operand_keeps_the_parse_error`
and
`tests/heredoc.rs::a_heredoc_word_in_another_owner_family_keeps_its_reading`
(word-list, `case` pattern and subshell rows, each kept as measured by its own
owner). The tail collector moved into `parse/command/collect_tail.rs` with one
added parameter, `word0_slot`: the **first** plain word becomes the command
word (`>f g` runs `g` with the redirect), every other word is an argument — a
move, not a copy, so `finish_command`'s behavior is byte-identical.

**The run-side guard is `command_quoted == false`, and it is not decoration.**
It is the only thing that distinguishes the parser-built empty command from a
**quoted** empty word 0 (`"" >f` — bash 127, and the redirect still applies,
so the file is created) and from an **expanded**-empty word 0
(`command_word::with_fields` sets `command_quoted: true`, the family **#426**
owns). A guard on `command.is_empty()` alone turns `"" >f` into rc 0.

**Persistence is a deliberate skipped restore — of the shell store only.**
`run_env::apply` is applied, the scope runs, and the `EnvSave` is **not**
restored: bash keeps `VAR=x` from `VAR=x >f`, because there is no command for
the prefix to scope to. POSIX 2.9.1 adjusts
"the shell variables but not the execution environment", so the exports the
apply **added** are put back after the scope by `run_env::drop_new_exports`
(`run_env/shell_local.rs`): the arm keeps the `strings` store and the `ifs`
field, plus every name already visible to a child — an `exports` entry, or a
row of the inherited `environ` the env filter allows, the same predicate
`exec/environ.rs::export_entry` applies so the two cannot drift. The drop
lands **after** the scope because a redirect target is expanded inside it
(`VAR=x >$(printenv VAR)`). Two rows must not regress:
`export VAR=y; VAR=x >f; printenv VAR` answers `x` and
`HOME=y >f; printenv HOME` answers `y` — the apply updated an export that
already existed instead of adding one. Pinned by
`safe/fdshell/tests/redirect.rs::a_prefix_on_a_redirect_only_statement_stays_shell_local`
and the `drop_new_exports` pins in `safe/fdshell/src/run_env/tests.rs`.

**Inheriting a parser's vocabulary inherits its divergences — measure the inherited rows, not only the fixed ones.**
`>>&x` is a path redirect in fdshell's loop (`>>` with the operand `&x`, the
same reading `echo a >>&x` has always had), so the gate makes it an rc-0
redirect-only command while bash rejects the word outright (rc 2). Pin the
inherited shape with the bash reference beside it. Two more measured rows that
read as fixes and are divergences: `>f <nofile` creates **no** file here
(every target is opened before any is applied — the all-or-nothing rule
`: >f <nofile` has always had) where bash leaves `f` behind, and a
`%tag>%name` capture word on a redirect-only statement is dropped (nothing is
launched) at rc 0 while bash reports job-control noise. A `%o`-style word is
not a capture operator at all, so it is the command word — the capture arm's
`None` branch shares the plain-word arm.

**A pin of the old behavior is part of the fix's blast radius.**
`tests/herestring.rs::prefixed_here_string_at_a_run_start_is_a_redirection_only_command`
pinned `3<<<x` as the command word; the io-number form is a redirection token,
so the row became
`prefixed_here_string_at_a_run_start_is_a_redirection_only_command` (rc 0, and
`3<<<x; cat <&3` is rc 1 from the **trailing** command, which is exactly
bash's row). Re-measure every name that mentions the old rule, and update the
owner lists that name this task (`POSIX_COMPATIBILITY.md`, `tests/heredoc.rs`,
`tests/redirect.rs`) in the same commit.

**Task #426 took the expanded-empty family and made it the same arm** (POSIX
#2.9.1): a word 0 whose expansion produces **no field** — `$(true) >f`, ``
`false` >f ``, `$unset >f`, `set --; "$@" >f` — is bash's *omitted* command
name, so the arm applies the redirections, launches nothing, and answers with
**the status of the last command substitution performed, 0 when none ran**.
The `command_quoted` clause above stays load-bearing: `with_fields` sets the
flag for anything an expansion produced, so `!command_quoted` is the
parse-shape half only, and the zero-field half arrives as a `ShellState`
scratch pair — `word0_vanished` + `last_substitution` — because `expand`'s
`Cow<CommandLine>` return cannot carry it ("Keep
execution-context counters in `ShellState`, not threaded parameters"). Both
fields reset at the top of `command_word::expand`, i.e. per command and per
pipeline stage, and the reset is load-bearing in **both** directions:
`$(false); $unset; echo rc=$?` answers 0 only because the earlier substitution
is forgotten, and `$(false) >f; $(true) >g` answers 0 only because the *last*
one wins. A *quoted* empty expansion (`"" >f`, `"$(true)" >f`) yields one
empty field, so it stays a lookup — bash 127 against fdshell's rc 1 — and the
clause is what keeps it there.

**The status rule needs the substitution child's exit code.**
`cmd_subst::run_and_capture` reaped its child and threw the `WaitStatus` away
("exit code irrelevant"); the reap site is the one path both `$( … )` and ``
` … ` `` share, so it records the status in the scratch slot and the child
exits with its script's status — the only way a `$(false)` in word-0 position
can report
1. Task **#533** was the general rule that paragraph deferred, and it is
written at the **same site**: the reap records the status as the shell's `$?`
the moment the substitution completes, left to right inside a word, because
bash's update happens at completion time — `echo "$(false) $?"` answers ` 1`,
`echo "$? $(false)"` answers `0 `. The two `$?` renderers stay untouched (they
already read `last_status`), and the slot's `None` is the only thing that can
answer "none ran → 0": that answer is the **bare assignment's** POSIX #2.9.1
decision (`run_dispatch::state::finish_assignment`), not the renderer's, so
both halves land. A statement whose own command or builtin runs takes *that*
status — bash's `local x=$(false)` and `export x=$(false)` rows stay 0.

**An assignment statement never reaches `command_word::expand`**, so the
per-command scratch reset needs a per-statement twin at the top of the
statement dispatcher. Only a substitution the **parent** ran can leak into the
next statement — an argument-position one is reaped by the child that launches
the command, into the child's own copy of the state — so the reset's kill
tests are the parent-side shapes: `x=$(false); y=1; echo rc=$?` → `rc=0` (both
spellings) and the omitted-name arm's `$(false); x=1; echo rc=$?` → `rc=0`;
delete the reset and both answer 1. Pins:
`tests/cmd_subst.rs::a_command_substitution_updates_the_exit_status` (the
family, every row bash-measured),
`cmd_subst/tests.rs::the_reap_records_the_substitution_status`,
`state/tests.rs::the_word_scratch_is_per_command`, `tests/last_arg.rs` (the
`$_` half) and `src/tests/run.rs::the_substitution_scratch_is_per_statement`.
The `&` row cannot move here — the backgrounded **assignment** is a job
(task **#705** closed owners **#352**, **#353**), so the substitution runs in
the child and `$?` after the `&` is the async 0 while `wait $!` reports the
job's own status; pinned by
`tests/async.rs::a_backgrounded_assignment_reports_the_job_status`.

**The arm must not swallow an async statement.** A `&` job is a fork in bash
too, so the gate says "not background" (`bg_force`/`pidvar`) and the forked
job runs the arm through `child/run.rs`; the pid-var spelling `&>&x` is
registered under its name. Both are pinned as a family
(`an_ampersand_operand_follows_the_loops_own_vocabulary`, `tests/heredoc.rs`).

**The per-stage reset means only the last stage's word still knows it
vanished**: the parent expands every stage's word 0 before forking any of
them, so a stage's state copy holds the *last* stage's values — which is
exactly the stage whose status the pipeline reports (task #381).
`cat | $(false) >f` is full bash parity at rc 1, while `$(false) >f | cat`
answers bash's rc 0 but keeps fdshell's lookup message: the measured residual,
pinned on rc only.

**Correction, measured against bash: bash sets `$_` to the empty command name**
for this arm — which is what
`tests/last_arg.rs::plain_assignment_clears_last_arg` has always pinned for
the assignment arm — so the arm clears it; both spellings are pinned by
`tests/last_arg.rs::the_omitted_command_name_clears_last_arg`.

**Pins of the old rule moved:**
`word0_empty_expansion_consumes_the_next_field` split its loop — the quoted
`"$(true)" echo hi` keeps the message, the unquoted `$(echo )` row is silent
rc 0; `empty_dollar_at_alone_in_word_zero_reports_the_empty_name` became
`empty_dollar_at_alone_in_word_zero_omits_the_command_name` (bash prints
nothing at rc 0); `word0_deep_nesting_is_bounded`'s depth-101 row answers
**0** with no report, because past the cap no substitution runs to record a
status — bash, which has no cap, answers 127 through its own lookup, and
*under* the cap the status now travels up the chain, which is how bash's 127
travels. New pins:
`command_word/tests.rs::only_a_vanished_word_marks_the_name_omitted` (both
sides of the flag), `state/tests.rs::the_word_scratch_is_per_command`,
`cmd_subst/tests.rs::the_reap_records_the_substitution_status`,
`tests/redirect.rs::a_word_that_expands_to_no_word_is_the_omitted_command_name`,
`tests/cmd_subst.rs::the_omitted_command_name_reports_the_last_substitution_status`.

**The shared collectors answer for the *statement* detectors now (task #181).**
`unset`, `umask` and the assignment form read their operands out of them, so a
word that *begins* with an unquoted operator byte is a redirection and the
operand scan must stop there: taking it as data is what makes `umask 022 > f`
the second-operand error and `unset > f` an empty name. The classifier is
`parse/statement_redirect.rs`, run by both statement detectors and by the
assignment collectors; it answers through the owners' own parsers —
`parse_bg_redirect`, `parse_here_string`, `parse_redirect`, in the order the
words are written — and stops at the `;` that ends the statement's token list,
so it adds no operator vocabulary of its own. Its arm list is exactly the
owners the statement path can execute: the here-doc arm is **not** on it,
because a here-document body is collected at the parse layer, which these
detectors never enter, so `umask <<EOF` and `umask 022 <<EOF` stay the operand
grammar's own errors at rc 1 where bash feeds the body at rc 0 — measured and
documented in the README, not an oversight. Rule: a word-consuming statement
parser consults the shared classifier before it takes a word as data, and
every arm it cannot run is pinned as the divergence it is. The collector's
caller contract is part of the rule too:
**the open word-0 slot takes an assignment-shaped word into the scoped prefix**
(POSIX #2.9 — `x=1 > f y=2` applies both assignments), so `word()` asks
`envassign`'s own judgement before filling the slot and leaves the slot open
for the next word; with the slot already closed, an assignment word is an
ordinary argument. Both answers are pinned at the collector's own granularity.

**The array-assignment arm is such a parser too, and its ordering is the
opposite of the block executors' (task #612).** Outside a region the arm asks
the same owners per token, so `A=(1) >f` is its statement with a redirection
instead of a word that ends its claim — the `Cmd` walk it fell into ran `)` as
the command word, so even a *successful* open answered `")" not found` at rc 1.
The run applies the assignment, finishes it, and **then** opens the scope: a
failing open keeps the array at status 1 (`A=(1) >d` → `[1] rc=1`, bash 5.3.20),
the ordering `run/cmd/gate.rs::run_name_omitted` already gives the scalar arm.
The block executors open **first** and the body runs inside — their body needs
the scope, an assignment needs nothing from it — so the two orders are not a
contradiction, and the conversion stays in `run/failing.rs::pass` because a bare
assignment is not special. The in-region `>` stays an element (`A=(1 >f 2)`), and
a here-doc tail is not on the classifier's arm list, so both keep their measured
readings.

Pins: `safe/fdshell/src/parse/tests.rs`
(`an_unset_statement_carries_its_words_and_its_redirect`,
`an_unset_statement_keeps_the_written_order`,
`an_umask_statement_carries_its_operand_and_its_redirect`),
`parse/detect_keyword/tests.rs`
(`the_owners_mask_gate_answers_for_both_statements`), the arm tables in
`parse/detect_keyword/unset/tests.rs` and
`parse/detect_keyword/umask/tests.rs`, and
`parse/command/collect_tail/tests.rs` (the three slot answers). End-to-end
rows: `tests/redirect_scope.rs`, `tests/umask.rs`, `tests/unset.rs`,
`tests/env_assign.rs`. The array arm's rows:
`parse/array_literal/tests.rs` (`a_trailing_redirect_is_the_arm_s_own`,
`a_spaced_operator_takes_its_operand`, `a_dup_operator_keeps_its_target`,
`a_quoted_operator_word_stays_word_data`) and
`tests/redirect.rs::failing_open_fails_the_command_and_continues`.


## A function-definition body is a block body for the region rule too: claim at the branch, re-attach at the builder (task #305)

`f() { cat <<E; }; f` + body + `E` reports
`here-doc: missing terminating delimiter line 'E'` (rc 1) where bash prints
`body` at rc 0. The multi-line form was green — its delimiter lines sit
**inside** its span — while a `;`-terminated operator's regions start **past**
the closing brace, and nothing claimed them. Two halves, one owner each, and
neither is new:

- `segment/block/claim.rs` — the append/extension claim the keyword branch
inlined is now one function both block branches call (`claimed_bodies`: the
window-blind `k`, `claimed_line_bodies`, the `first.start >= end`
discriminator, the forward-only extension). The definer branch's
`resume`/`floor` bookkeeping **already** treated those regions as claimed
(task #240's fix), so the claim adds only the delivery — pin the five
`scan_*function*` pins unchanged, plus the extension-mode pin
`scan_multi_line_function_body_claims_no_bodies`: that set is what proves the
claim never moves the scan's cursor arithmetic.
- `parse/function_block.rs` — the stored body is built with `parse/part_text`,
the arm-granularity rule every block arm already uses (#238/#273): append mode
slices the body text and appends `\n` + the claimed bytes, extension mode
stays verbatim. The definer builder was the last block body using `verbatim`;
the group (`parse/group_block.rs`) is the third block branch and carries the
same rule, with `segment/block/claim.rs` as its reuse point (task #315).

**The stored body is a script, so the append is what makes the capture re-usable per call**:
the body text `cat <<E\nbody\nE\n` re-runs on every call (a called-in-a-loop
function prints the body every iteration) — the same fact bash reaches by
parsing the input once. `block_body` trims the body line's `;`, so the stored
text is `cat <<E` + the region and **not** `cat <<E;` + the region: pin the
bytes, not the shape you expected.

**Body regions are blanked, terminator lines are not — that asymmetry decides the closer search.**
`tokenize_statement` blanks a **body** region's words (task #266), so a
`}`/`{`/`done` line written inside a body is data. A **terminator** line's
words stay tokens by the same rule, and so do an operator's
**delimiter words** — the tokenizer keeps every word of the structure, so the
gate belongs on the closer search's **score**, not on tokenizing — and that is
where it lives now: the def builder reads the shared walk of
`parse/semi/closing`, its private `rposition` gone (task **#432**), which is
only sound because a structure word scores nothing there. The rule, its two
granularities and its pins:
LESSONS: "A brace-shaped here-doc delimiter word is structure".

**The group adds one consumer the definer never had: its tail.**
`parse/group_block.rs` parses the words written **after** `}`, so the appended
region's heredoc structure lands right where the tail analysis looks: a
**body** region's words are blanked and a **terminator** line's words stay
(#266's asymmetry), so the delimiter word and the newlines around the region
are tokens and `tail::redirects` bails `GroupTrailingWord` on them. The cut is
the newline the append inserts **before** the first claimed region that has
**bytes** — every token at/after it is heredoc structure, and every pinned
tail message (`GroupTrailingWord`, `UnexpectedPipe`, the `&`, `} > out`)
survives because its word starts **before** that newline. The bytes test is
what keeps an **empty** claim uncut: task **#364**'s accept-and-warn rule
hands a delimiter-less operator the empty claim it covers, so its region
appended no line, and the tail's own operator word has to stay in the walk to
be judged
(`parse/group_block/tail/tests.rs::an_eof_starved_operator_is_accepted_with_an_empty_body`).
Since task **#187** the tail is no longer only a *victim* of the append: it
takes the two here-family arms the keyword block's tail drives — one dispatch
order, here-doc → here-string → `&>` → path, four readers — and reads its
claim from the **reconstructed** text the builder is handed, because
`cond/part.rs::reconstruct` appends the regions the run's operators claimed,
so a tail operator's region sits in that text exactly like a body one. That is
why the cut's `regions` list is the whole **text**'s, not the body slice's:
the two lists coincide whenever the body has the operator, and only the tail's
is left when it does not — and a delimiter word the group's own text wrote
after `}` is a tail word, never heredoc structure (the glued `{ echo a; }<<T`
counts no operator at all and stays the group's trailing-word report, where
bash prints `a` at rc 0). The `block_body` terminator trim follows the same
discriminator: trim only when the mode is **not** extension, because in
extension mode the slice's **last token** is what makes `verbatim` cover the
region, and trimming the bracketing `;` truncates the body text at the
operator.

**A claimed region is re-scannable text only for the scan that owns it.** A
keyword block written **behind** the definition on the same line ended its
line with `floor = 0` and a resume of its own, dropping the definer's floor,
and the body lines came back as commands (`f() { cat <<E; }; if :; then f; fi`
printed `body` as a command, rc 1). `Book::rewind` now takes a `line_ends`
flag: a block that ends its line floors its resume with the floor the line
already carries, a block with trailing content on its line keeps its own
resume (that text is commands, never a region), and the floor a block leaves
is the deeper of the two. Put the rule where the cursor moves, not in the
branch that computes the resume — the block and the group callers share it.
**Each caller must state its own mode, not the friendliest one:** the group's
span ends the **statement** it opens, so a group behind a region-claiming
block (`if :; then cat <<E; fi; { :; }; echo t`) has a statement after its own
`;`, and passing the flag as always-true dropped that statement (bash prints
`t`; the group caller derives the flag from its own span end and the physical
line). The statement-level twin `cat <<E; { :; }; echo t` — a here-doc
statement in front of the group, no region-claiming block behind it — dropped
that statement too, and task **#332** closed it by stating the same rule at
the group's own resume in `segment/group/block.rs`: a group with trailing
content on its physical line resumes at its **own** statement end, and
`pre_resume` — a body-region end, hence at/past the physical line's end —
floors the **floor** only. Flooring the *resume* with it jumps over the line's
trailing commands and re-opens the region, so the body lines are scanned as
statements (script mode silently drops the trailing statement). The
`#`-terminated twin `cat <<X; { echo a; }; cat <<B # note` is the same rule at
the comment arm of `Book::resume_past`: it jumped past the comment's newline
and reset `line_start` there, landing **inside** the line's body region (its
lines came back as commands), and left the line's runs buffered, so a later
line's flush emitted them **body-less** (the
`missing terminating delimiter line` half). #333 closed both halves:
**a `#` is an end of the physical line**, so `segment/line.rs::end_comment`
gives the line the newline arm's bookkeeping — flush with **that line's**
region stream in operator order, keep the line-opening `&` deferral
**only for lines that claim no region** (the gate **#468** landed, at both
deferral decisions: the decision asks the **one** definition of an opaque body
— `scan::heredoc::skip` for the physical line — and the deferral survives only
when its answer is `None`), jump past every region the line claimed, with
`line_start` and the floor travelling to the resume so the regions are gone
for every later flush. bash reads a here-doc body after the **logical** line,
comment included, so a `#`-terminated line owns a body stream:
`cat <<X # note` + body + `X` is the same end of line as a plain newline, and
`# note; echo after` is comment data. Pins:
`segment/tests.rs::a_comment_terminated_line_flushes_its_runs_and_jumps_its_regions`,
`tests/heredoc.rs::a_comment_terminated_line_owns_its_body_stream`; and the
`&`-deferred members reached parity when the gate landed: the title shape
`cat <<X\n& echo b\nbody\nX` and its `#`-terminated twin print `& echo b` and
`body` at rc 0, silent (bash's values). Task #347's delimiter-word members of
the same deferral — `cat <<"&x"` + `&x`, `<<'&x'`, `<<\&x`, `<< "&x"`,
`<<-"&x"`, `<<"&&"`, `<<"& x"` — and the `&`-body rows (`cat <<EOF` + `&x` +
`EOF`, `wc -c <<EOF` + `&x` + `EOF`) are pinned at bash's values in
`tests/heredoc.rs::a_heredoc_delimiter_word_below_a_line_opening_ampersand_keeps_its_owner_468`.
The deferral still owns the rows whose line claims nothing: `echo a # note` +
a line-opening `&` stays the accepted divergence, and the gate's two answers
are pinned at segment granularity in
`segment/bg/tests.rs::a_line_opening_with_ampersand_defers_the_flush_above_it`.


**In a shared module, record the arm one caller cannot reach instead of padding a test for it**
(#311's rule): the extension arm of `claimed_bodies` never moves the
**function** branch's `end`, because `scan_brace_block` skips a heredoc region
whole and so the definer's closer is always past the region's end. The
keyword-branch pins cover the arm; the function branch's pin asserts the mode
(no bodies, span unchanged).

**Measure the neighbours of the shape you fix — a plan's expectation column is a hypothesis.**
Six rows a plan expected to reach parity did not, and each keeps its owner: a
command-not-found is rc 1 here and 127 in bash, `{ cat <<E; }` and the nested
`f() { { cat <<E; }; }` were **#315**'s (both closed), `f() { …; }; f | cat`
is **#182**'s, the starved first operator (`f() { cat <<E; }; f` + body, no
delimiter line) was **#429**'s — closed by **#364**'s accept-and-warn rule,
pinned in
`tests/heredoc.rs::function_body_heredoc_of_an_incomplete_line_stream_is_a_divergence`
— and a def-prefix redirection (`f() <<E { cat <<G; }`) printed the def body
at rc 0 where bash rejects the syntax at rc 2 — task **#433**, **closed**: the
parse dispatch now reports the operator word at rc 1 and makes no definition,
pinned in
`tests/function_keyword.rs::a_redirection_before_the_opening_brace_is_a_parse_error`
(**#180** is the accepted *trailing* form, `f(){ …; } > a`). Pin each as a
measured divergence with the bash value beside it; the def-prefix row in
particular reads as a fix and is a widening. The **loop row** of that heredoc
test is the one member that has since closed — it is bash parity through
LESSONS: "A loop's own status is the body's last command"

**Add the body rule at the call site, never re-derive the trim (task #302).**
`f() { }` defined a function at rc 0 where bash stops at rc 2. The predicate
the fix needed already had one owner: `parse/semi/trim.rs::block_body` trims
the bracketing `;`s (`trim_body`, with the `&`/`& ;` carve-out of #354/#355)
and `ensure!`s the slice non-empty with a caller-chosen variant; every block
arm calls it, and the group (`parse/group_block.rs`) writes the same predicate
as an inline `ensure!`. So the whole fix is
`block_body(body_tokens, line, ParseError::FunctionEmptyBody)` in
`function_block.rs::tokens_to_function` — both definer forms (`name() {`,
`function name [()] {`) and the pipeline-stage path go through it.

**The def site is the only body whose slice is judged at definition time while its text is judged at call time.**
The statement layer stores the body as `ScriptText`, so a definition written
*inside* a body is text: `f() { & }` and `f() { f() { }; }` define at rc 0 and
their **calls** are the parse errors (`f() { & }; f` is the `&` split's
message, not the empty body; `f() { f() { }; }; f` is the empty body), where
bash parses the whole input and rejects the definition outright, rc 2. Pin the
pair (`def`, `def; call`) in both `tests/block_bodies.rs` and
`POSIX_COMPATIBILITY.md`, and keep the `&`-family rows asserting
`!err.contains("body is empty")` — that is what stops a future `trim_body`
change from silently swallowing them.

**Check order is a message contract.** The group's order is closer search →
empty-body → terminator rule, and the def follows it, so `f() { }` reports
`function definition body is empty` today and kept that message when **#424**
inserted `ensure_before_closer` after it. A rule inserted between the closer
search and the empty check flips pins the moment its neighbour lands.

**Grep for the script shape, not the message, when looking for pins of the old behaviour.**
`grep -rn '() *{ *}'` finds `f() { }` and misses `function f { }; f`, which is
exactly where the repo's other accepted-empty-body pin lived
(`safe/fdshell/tests/function_keyword.rs::definer_extra_words_and_trailing_run_are_dropped`,
which used the empty body as a convenient no-output body). Rewrite such a row
in place, keep the row's own point (there: the definer-word leniency), and
point at the rule's integration home from the comment.

## A word-list rule lives at **two granularities**: the builder's `List`, and the byte scans' place **plus seed** (task #306)

`for i in done; do echo x; break; done; echo after` was `expected 'do'` (rc 1)
where bash prints `x` / `after` (rc 0). The rule — *no keyword scores in a
`for` word list* — already existed at the token/builder level
(`parse/semi/closing::List::Words`, task **#273**); the byte-level scans run
**first**, so the builder never saw the text: `segment/block/keyword.rs` seeds
`comment::scan_block` just past the `for`, the first run ` i in done` maps
`in` to `Place::Pattern` (where a closer **does** score, as `case x in esac`
needs), `done` scores `-1`, and the span ends at the list word. The same place
machine drives `cond/boundary/block::word_delta` (the run split) and
`parse/semi/closing` (a nested list word closes an **enclosing** block).
**A rule fixed at one granularity is a divergence at the other**; put it in
the shared place machine, not in one scan.

**The list kind is the opener's fact, never `in`'s.** `in` is shared by the
`case` pattern list (`esac` terminates it) and the `for` word list (nothing
scores), and it cannot see which block it belongs to — so re-gating `in` is
impossible. The row is `for` in **command** position → `Place::Words`, one of
four places of the machine, and the place is **sticky**: only a separator word
(`;`, `&&`, `||`, `&`, a paren) or the list's own `do` leaves it.
`Command`-only matters: a `for` in a `case` list stays a pattern word, and the
arith `for ((…))` reaches the row as the single glued word `for((…))` and
never matches.

**The block's own list needs a seed; a nested one needs the row — measure both halves.**
The scan starts *after* the opener, so no opener word is in the scanned text:
`segment/block/keyword.rs` and `segment/block/midrun.rs` seed `Place::Words`
for a `for` opener, using the `FOR_LEN` the opener scan already measured
(derived from `b"for".len()`, no second keyword table). Seeding alone left the
nested rows broken (`while :; do for i in done; …`), the row alone left the
top-level rows broken. The seed is read by the **first run only** — a word
list never crosses a separator, so the block's body runs start at command
position again. That boundary is also the blast-radius bound:
`if done; then echo T; fi` and `while done; do echo W; break; done` keep their
messages, which is exactly the pair that kills the `kw_len == FOR_LEN` `!=`
mutant (it would seed every block as a list).

**The seed is the opener's own `after` transition — read it, do not guess a
place per opener (task #310).** A block's first scanned word sits where the
opener's own `after` row would put it, so the seed is that place and nothing
else: `for` → `Place::Words` (the `list_opener` row), `case` → `Place::Data`
(`case` has no row in `after`, it falls through to the argument row, and at
`Data` **nothing scores** — openers need `Command`, closers need
`Command|Pattern`). That one place closes the whole `case` **match-word**
family at the byte level: `case esac in x) echo p;; esac`, `case if in …`,
`case { in …` are all words in bash, and an opener-shaped match word used to
*push an extra pairing frame*, so the span never closed at the real `esac`.
Two rules keep it from leaking: the seed must not be a **new** `Place` variant
(`Data` is the honest "every word here is data" place, and a variant would
touch every `match` on `Place` for one seed site), and `Place::Words` is not
reusable for `case` (`list::step` leaves the `for` list only at a separator or
`do`, never at `in`). `case` and `wait` share `kw_len == 4`, so the seed takes
the **closer the caller already computed**: `Closer::Esac` is `case`'s alone in
the one recognition table, and the event-`wait` block keeps the `Command` seed
— its first run is an arm pattern, not a match word. The `in` row of `after`
is **place-ungated**, so the trajectory from `in` onward is provably unchanged.
The token half is the same rule at the other granularity: the `case` closing
walk starts **at** the `in` token, not at token 1 and not at `in + 1` (the
first pattern would then be read at `Command`, where an `esac`-shaped pattern
scores), and the seed place stays `List::Case`'s `Command` — shared with the
clause-body walk that starts after `in`.

**Gate the list on places, not on words, and keep the two lists asymmetric on purpose:**
at `Place::Words` nothing scores — no opener, no closer, **no brace** (bash
reads `for i in { 1 2` and `for i in }` as words). The brace gate is
list-only; the body divergence of
`tests/group.rs::literal_brace_argument_in_a_block_body` is gated by the place
rule since **#189**, and by the byte-level counters since **#193**.
`Place::Pattern` keeps scoring `esac`, so `case x in esac` stays a complete
`case`; the `case` **match word**'s seed (`Place::Data`, task **#310**) is the
entry's seed rule above. Write the pins that *name* the
divergence (`…_until_310`,
`tests/block_redirect.rs::closer_shaped_words_stay_word_data`) so they
**flip**: the flip is how the parity rows were recognised as real. The family
grows accepted-divergent in the same direction: a closer-shaped list word
glued to an operator (`for x in done>f; do echo A; done>f2`) is word data, so
fdshell runs at rc 0 what bash rejects at rc 2 — measured and pinned beside
`tests/cond_blocks.rs::for_list_with_and_is_a_parse_error` (task #524 flipped
that row to parity); rejecting them instead would have kept every parity row
broken.

**Mechanics notes.** Budget the 90 LoC of a shared machine **before** writing
rows into it: with the new rows `keywords/position.rs` measured 95, so the
gate moved to `keywords/position/score.rs` (importers unchanged) — run
`python3 tools/complexity.py` on the draft, not after the commit. When a split
moves an item into a child module, **spell its reach**: `pub(super)` in the
new file is `pub(in <parent>)`, one level narrower than the same token in the
parent, so the tokenizer `State` that moved to `parse/token/state.rs` (task
#439) had to be spelled `pub(in crate::parse)` — its `impl State` blocks live
in the `crate::parse` *siblings* of `parse/token.rs` — and `parse/token.rs`
then re-exports it (`pub(super) use state::State;`) so every importer path,
`parse/token/*` and `parse/*` alike, stays unchanged. Rust rejects the
re-export of the narrower item (`E0365`), which is the check that catches the
mistake; a plan that assumes "`pub(super)` means the same thing in the child"
does not compile. And in a byte-level pin, index the word's **first byte**:
`keywords::first_word_end` breaks at whitespace **and** `;`, so an index
landing on the separator scores the **empty** word, which every place machine
maps to a command start — an assertion that passes for that reason kills no
mutant (this task's own `for i in done; do` rows had two).

**Pinned as measured (task #488):** the list-word row of the here-doc family —
`for x in <<EOF` + body + `EOF` + `do echo "[$x]"; done` — is bash rc 2 and
fdshell rc 1 `expected 'do'` (fresh measurement; the row's first filing read
rc 0 with the list printed). The two granularities answer the same word
differently: the byte scan treats `<<EOF` as an operator site at a word start
and claims the body lines, while the builder keeps the word in the list, so
the parse layer's `do` lands where a body line was — and the same shape with
**no** body (`for x in <<EOF` + `do …; done`) answers
`'for' is missing its closing 'done'`. Pin:
`tests/heredoc.rs::a_heredoc_word_in_another_owner_family_keeps_its_reading`.

## A tool that skips every `target/` directory mis-resolves source references (task #441)

`safe/fdshell/src/redirect/open/target/` is a real source package (STYLE
§2.9), and `.gitignore` re-includes it because the unanchored `target` rule
hides it — an ignored file is silently dropped from the nix build (AGENTS.md).
A tree walker that skips **every** directory named `target`, the usual
cargo-build filter, reports `redirect/open/target/expand.rs` as missing, and
any gate built on that walk then fails a correct document. Rule: prune the
build directory only at the repository root, never a nested one. Pin:
`tools/lessons_check.py` walks `root` and prunes exactly `root/target` and
`.git`, so its own nested-`target` reference resolves.

## A boundary comparison whose equality case does nothing is a mutant source

`<`→`<=` (and `>`→`>=`) is unkillable when the equality case performs a no-op:
a zero padding, a one-element sequence, a discarded final iteration. No test
can kill it — no input makes the equality observable. Rewrite the comparison
as a **predicate** or an **explicit delta**: the equality stops being a
boundary, and the mutants the generator can still produce must force a
*value*, which ordinary boundary pins kill.

- `v < 0` → `v.is_negative()` (`child/printf/conv.rs`, the negative `*`
  width): the surviving value-forcing mutants invert left-justification, and
  both sides of the sign are pinned in `negative_star_width_left_justifies`
  (`%*d -5 42` → `42   `, `%*d 5 42` → `   42`, `%*d 0 42` → `42`).
- `digits.len() < p` → `let fill = p.saturating_sub(digits.len()); if fill
  != 0` (`child/printf/fmt_int.rs`): the padding is a value, killed by the
  exact rows in `int_precision_zero_is_empty` — `%.2d 42` → `42` is the old
  equality row, `%.3d 42` → `042` its neighbour.
- `(start < end) == (incr < 0)` → `start.cmp(&end) == Ordering::Less` and
  `incr.is_negative()` (`brace_expand/seq/mkseq.rs`): every surviving mutant
  flips the direction, killed by `mkseq_direction_is_a_predicate_pair` and
  `mkseq_generates_elements`.
- the same shape inside a loop or scan: drop the `e > 0` guard in front of
  `b = b.wrapping_mul(b)` (`arith/pow.rs` — the last square it skipped was
  never read) and the `i + 1` seed of the octal scan (`arith/lex_num.rs` — a
  leading `0` is value 0 in base 8 and advances the run by exactly one),
  pinning the walk in `arith_pow_exponent_walk` and the values in
  `arith_octal`.
- a dead **gate** is deleted at its **call site**: removing the caller's
  conjunct deletes the callee's whole mutant family, which deleting the
  callee alone does not (`repl/trailing.rs`: `top_level_op` is no longer
  gated on `is_bare`; the balanced/unbalanced scope rows of
  `quoted_cond_list_operator_is_complete` pin both sides).

Keep the contrast: the neighbouring `*` **precision** guard `v < 0` stayed a
comparison, because a `*` precision of 0 *is* a precision — pinned by
`star_precision_zero_rounds_to_integer`. And a guard deleted because a
downstream rule already reports the same thing (the arithmetic
"value too great for base" guard: the out-of-base digit ends the digit run and
the parser's trailing-input rule bails) moves only the `╰╴at …`
source-location line — the message and the exit status are unchanged, so pin
that pair at the user surface
(`arith_digit_outside_base_reports_the_syntax_error_and_fails_the_command`).

## Bracket negation takes bash's `^` beside POSIX's `!`, so the span and the membership scan share one prologue (task #320)

POSIX XCU 2.13.2 defines **only** `!` as the first byte of a bracket
expression; bash's matcher accepts `^` in the same slot, for pathname globs
**and** word patterns (`a[^c]` ≡ `a[!c]`, `case ab in a[^c])` matches). The
`^` arm is bash parity, not a divergence to "fix" back to POSIX. Its
neighbours, measured against bash 5.3.9: the leading-`]`-as-member rule
applies behind either marker, so `a[^]c]` is a negated `{']', 'c'}`; `^` is a
marker only in that slot, so `a[b^]`, `a[\^]` and `a["^"]` take it as a
literal member — the quote **mask** gates the test, which is why an escaped or
quoted `^` never negates; `[^^]` is negation plus a `^` member; `[^]` is
**unclosed** (its first member is the `]`), so the `[` becomes a literal byte
and `[^]` leaves the pattern-trigger set: `echo [^]*` prints `[^]*`,
`${v#[^]}` strips nothing, `case ab in a[^])` matches nothing. A leading
`[^…]` keeps the pathname dot rule (`echo [^a]*` never takes `.hidden`), while
word patterns keep ignoring `FNM_PERIOD` (`case .b in [^x]b)` matches).

The mechanical part: the prologue exists **once**, as
`glob/match/bracket/span.rs::negation` — bytes, mask, `[` index in; first
member index and negation out — and both scans call it, `span` there and
`glob/match/bracket/member.rs::scan`. Two copies of the marker test drift the
moment one side gains a marker, exactly as the class rule says
(LESSONS: "A POSIX `[[:class:]]` inside a bracket carries its own `]`, so the class must be recognized before the span is closed"):
a bracket's span validity is its membership's precondition, so a marker known
to one scan and not the other makes `[^]c]` and `[^]` disagree about the same
bytes. Only the prologue moved; the membership loop's arms and cursor advances
stayed verbatim, per
LESSONS: "A dense scanner split into a `&mut self` newtype must keep every arm's order and cursor advance"
— its accepted-equivalent mutants are keyed to that loop state, not to the
prologue.

Pins: `glob/match/tests.rs::bracket_caret_negation_is_mask_aware` (masked
marker, escape pair, mid-bracket `^`, `[^^]`, unclosed `[^]`, dot rule),
`bracket_negation`, `bracket_leading_close_is_literal`,
`has_unquoted_pattern_table` (the trigger-set consequence); integration twins
`tests/glob.rs::bracket_expressions_match`,
`tests/case.rs::case_pattern_globs_like_a_bash_pattern` — its `[^c]`
divergence pin is now a match — and
`tests/pattern.rs::bracket_ranges_negation_and_classes`.

## A redirect source's access mode must be enforced by a fresh open file description at export (task #325)

`dup`/`dup2`/`fcntl(F_DUPFD)` copy a descriptor **inside** one open file
description, and the access mode is a property of the description, so no clone
in the redirect path can make a read/write source refuse writes. fdshell's
here-doc/here-string body is a memfd (memfds are always RW), so the descriptor
the redirect opened was writable: `exec 3<<<x; echo hi >&3; cat <&3` wrote
`hi\n` over the body at offset 0 and left the shared offset at EOF, so the
read back printed nothing — silent data loss in the shell's own fd table,
where bash opens its source read-only and reports
`echo: write error: Bad file descriptor` with the body intact. The rule: the
arm that **creates** a source fd picks the mode with a new open file
description, before the clone/export. `LocalFd::reopen_read_only`
(`unsafe/sys/src/localfd/reopen.rs`) re-opens `/proc/self/fd/N` with
`O_RDONLY` through `openat2::open`; measured on Linux 7.3.0:

- the re-open is a fresh description, so its offset starts at 0 independently
of
  the source fd's offset — which is why both redirect arms dropped their now
  unobservable `lseek(0, SEEK_SET)` (LESSONS: "Re-deriving an already-set flag is dead code with equivalent mutants");
- `write` on the re-open fails `EBADF` (bash's diagnostic) and so does `write`
  on a `dup` of it: the mode travels with the description, which is what makes
  `exec 4<&3` share fd 3's refusal;
- `/proc` reopening does **not** restrict the mode by itself — `O_WRONLY` on
the
  same memfd succeeds — so the caller must ask for the mode it exports with,
and
  the wrapper takes no mode parameter at all;
- `F_SEAL_WRITE` is **not** the mechanism: sealed writes fail `EPERM`, so the
  report stops matching bash ("Operation not permitted" versus "Bad file
  descriptor"), and `MFD_ALLOW_SEALING` would be an open flag whose only
  consumer is a seal.

`O_RDONLY` goes in alone, never inside a `|` expression, so the flag
expression carries no unkillable operator
(LESSONS: "An `O_RDONLY` (== 0) flag is inert and makes a `|` flag expression unkillable").
The source still takes the minimum of every export target — the re-open
changes only the mode, and the `try_clone_above` clone is still what `dup2`s
onto the target
(LESSONS: "A heredoc source must be allocated above every export target, the target included").
Cost, accepted: `/proc` becomes a runtime dependency of here-docs and
here-strings, and each one holds one extra fd for the length of the redirect
(the writable memfd dies at the return).

The magic-path redirect's outcome on such a descriptor is decided by the
**backing**: a regular inode takes the operator's `O_TRUNC` and writes at
offset 0, a pipe ignores `O_TRUNC`, appends, and shares its offset per stream
— so `>` onto a here-body fd diverges while `>>` is parity, and the parity row
is the proof the direction rule and the open rule are both intact.

Pins: `memfd.rs::reopen_read_only_hands_back_a_fresh_fd_at_offset_zero`,
`reopen_read_only_refuses_writes` (the errno, the dup, the surviving body),
`redirect/resolve/tests.rs::here_string_source_refuses_writes` and
`here_doc_source_refuses_writes`, and the integration rows
`tests/herestring.rs::here_string_source_refuses_writes_and_keeps_the_body`,
`here_string_write_failure_sets_the_status`,
`here_string_offset_survives_a_refused_write`,
`tests/heredoc.rs::heredoc_source_refuses_writes_and_keeps_the_body`,
`heredoc_write_dupe_refuses_writes`,
`tests/redirect.rs::dev_fd_target_on_a_here_body_fd_writes_through_its_backing`
and `dev_fd_target_on_a_regular_file_backing_reaches_parity`.

## An attached `%var` target is a mask-gated rule: the parse layer, the operator gate and the bare-operand guard state one quoting rule

POSIX #4.1 removes quotes after tokenization, so the attached fd-variable
target — the `%` right after the operator — names a descriptor only while that
byte is **unquoted** (task #329; `>"%v"` is the file `%v` in bash). The rule
has three call sites and gets ONE predicate,
`parse/redirect.rs::fd_var_operand(operand, mask, at)`:
`parse/redirect/attached.rs` (the `%` arm, below the hoisted `path_offset`),
`parse/bg_redirect.rs` (the `&>`/`&>>` source decision,
`path_offset == op_end`), and `parse/redirect_op.rs` (the `>>` reject, where
the operand's first byte is index `1` of `after_mask`, i.e. `after_op[1]`). A
byte-identical private duplicate at any site is the drift #323 named
(LESSONS: "A bare redirect operator token takes the next token as its operand")
and an equivalent-mutant source. The mask index `at` **is** `path_offset`, the
same offset `path_word::suffix` slices the word, its mask and its spans with
(LESSONS: "Slice the word vector, its quote mask"). The off-by-one killers pin
both directions: `>%v"w"` → `Var("vw")` (a gate reading the byte *after* the
`%` sees the quoted `w` and wrongly yields a path) and `>"%v"x` → `Path` with
a quoted first mask bit (a gate reading the operator byte at index 0 wrongly
yields a var). A missing mask bit pads to *unquoted* (the house idiom, shared
with `quoted_bytes` and `scan::heredoc::op::operator_word`), so a short mask
degrades to today's text rule — pinned, and no site may flip it to
pad-to-quoted.

The fix needs no word-path change and must not get one "for symmetry": a
quoted `%v` lands as a `RedirectSource::Path` word, and the target's expansion
gate — `substitute/surface.rs::has_trigger(bytes, PercentArm::Off)`, called
from `redirect/open/target.rs` (commit 2a74c348 collapsed the old
`substitute::target_trigger` pair) — **excludes `%`**, so even a bound `%v` is
no more expanded in a target than bash expands it —
`tests/redirect.rs::a_bound_fd_variable_does_not_capture_a_quoted_target` pins
the parity; removing that gate creates `a<fd>`-shaped names and re-opens
#371's leak. Quoting is the escape at **both** layers (task #252 closed): a
bound `%name` inside quotes stays literal at the word layer, as bash, and the
**redirect target** goes one step further — the `%` arm is off for the whole
surface (task #371), decided once at the surface's entry point and threaded
to the arm as data. One rule per layer, stated once in the README's
fd-variables section and in POSIX_COMPATIBILITY "`%` is a file descriptor
namespace".

The measured asymmetry: the **dup** arm `2>&%var` (`parse/fd_dup.rs`) stays
mask-blind. bash answers `ambiguous redirect` rc 1 for `2>&%v` **and**
`2>&"%v"` — with an io-number a `>&word` operand is never a file name — so
quoting offers no file-word escape, and gating the arm would turn today's
rc-parity row into fdshell printing the word at rc 0. Without an io-number
bash's file-word rule does reach the dup — `>&%v` creates the file `%v` at rc
0 — and the `%` arm answers first there too (task #461). Non-arms, pinned so
nobody re-litigates them: `\%` needs no rule (the token text starts with `\`,
the text rule never fires); `> ""%v` stays fdshell's parse error where bash
creates `%v` (an empty quoted region contributes no bytes and no mask bit, as
#323's `> ""&f`); `> %`/`>%` (empty name) stays `fd variable ''' is not set''`
where bash creates `%`; `>>%v` keeps its `InvalidRedirect` arm (bash appends
to the file `%v`) while `>>"%v"` became the append — same predicate, and its
empty-tail half stays quote-blind.

Pins:
`parse/redirect/attached/tests.rs::quoted_percent_target_is_a_path_not_an_fd_variable`
(the pairs, the mask-offset asserts, the mask-blind dup rows),
`parse/redirect_op/tests.rs::append_rejects_the_fd_var_target_only_while_unquoted`
and `the_other_operator_tails_are_unchanged`,
`parse/bg_redirect/tests.rs::quoted_percent_target_is_the_combined_path_word`
and `the_unquoted_var_and_pidvar_arms_are_unchanged`, and the filesystem rows
`tests/redirect.rs::attached_quoted_percent_target_creates_the_plain_file`,
`quoted_clobber_target_carries_the_noclobber_rule`,
`quoted_combined_target_takes_stdout_and_stderr`,
`quoted_read_target_opens_the_plain_file`,
`unquoted_percent_targets_stay_fd_variable_lookups`,
`the_dup_percent_target_stays_mask_blind`,
`a_bound_fd_variable_does_not_capture_a_quoted_target`,
`the_empty_pair_and_the_bare_percent_stay_documented_divergences` — each at
the **filesystem**, per the #264 entry.

## A separator-shaped word needs the span gate, because the scan-back breaks on the separator byte itself

POSIX §2.9.1 recognizes a metacharacter only **unquoted**, so bash reads
`";"`, `';'`, `"|"`, `"&"`, `")"` as ordinary **word bytes**: `echo a ";" b`
prints `a ; b`, `case x in a) echo A ';;' ;; esac` prints `A ;;`, and a quoted
`;` never restarts command position inside a block body. fdshell's tokenizer
emits each of them as a **word token whose text is the separator**, so every
whole-word separator test in the parse layer reads word data as a statement,
pipeline or `case`-clause boundary. One gate owns the fix: the token's own
`parse/token_word.rs::Token::span_word` — text **and** the span test, now
`ShortCStr::is_shorter_than_span` (task #545) — called at every site. A
call-site copy of the `te - ts == t.len()` arithmetic is the byte-identical
private duplicate that drifts (the entry above "An empty quoted region…").

The gate is the **raw span**, never the mask and never the scan-back:

* the mask is blind — `"";` is an empty word token **plus** a real `;` token
(the
  pair owns no bit, and the `;`'s span is one byte), and `a";"b` is **one**
word
  whose text is `a;b`, so no separator-shaped text exists to gate at all;
* `keywords::quoted::quoted_word`'s scan-back stops at the byte that breaks a
  word, and **that set contains `;`, `|`, `&`, `(`, `)`, `<`, `>`** — for a
  separator-shaped word the walk ends on its own byte, so the scan-back is
sound
  only where the word ends in a *letter*: it stays the **keyword** gate
  (`keyword_word`), and the separator gate cannot be it. The span form is also
  the only one computable at the sites that have the token and no `line` in
  reach; two of them are where the rule was born (`semi/trim.rs`,
  `semi/preceded.rs`), and because the gate's only data is the token's own
  fields it sits on the type — `parse/token_word.rs::Token::is_semi` and
  `parse/token_word.rs::Token::is_list_terminator` — with those files as its
  callers. The rest reach it through the same method
  (`pipeline/stage.rs::trim_at_semi`, `envassign.rs`'s statement bounds,
  `case_block/literal.rs::word_at`) — one gate for all of them, no `line`
  threaded through the parse layer.

The **escape** spellings need no arm, and that is the tokenizer's standing
rule (#109, "POSIX #4.1 escapes"): `\;`, `\|`, `\)` keep the pair in the token
**text** (`parse/token/escape.rs`), so their text is `\;`, not `;`, and no
separator test fires — `echo a \; b` is parity today. Pin them: the pin kills
anyone who "widens" a separator text test into a quote-removed comparison,
which is what would split `echo a \; b`.

The byte test one gate away is real:
`semi/trim/background.rs::is_newline_semi` asks `line[start] != b';'` of a `;`
token to tell a newline from a `;` byte
("A `;` token is a newline in disguise", task #355) — for a quoted `";"` that
byte is `"`, so it read **word data as a newline** and let the `&`-terminator
flag walk over it. Gating the text test first is what makes the byte arm mean
what it says.

Byte/token lockstep: the byte splitters (`segment`, `cond`, `scan/advance`)
need no gate, because they read raw bytes where a quoted separator's word text
is `";"` / `"|"` and no separator row can fire;
`parse/redirect/clobber/pipe.rs::pipe_token_span` is this rule for the `|`,
and its doc is the template. A token-level rule that fires on word data is the
divergence; a byte-level rule that sees the quote bytes is not.

Pins: `parse/token_word/tests.rs::span_word_gates_every_separator_spelling`
(the `";"` / `';'` / `"";` / `a";"b` / `\;` spellings — `"";` is the
mask-blindness pin, `\;` the no-widening pin), `parse/semi/trim/tests.rs` +
`parse/semi/preceded/tests.rs` (slice **text**, never the rc, per #355),
`tests/quotes.rs::a_quoted_separator_word_is_word_data`, and the fence the
blast radius names: `tests/heredoc.rs`, `tests/block_bodies.rs`,
`tests/cond_blocks.rs`, `tests/case.rs`, `tests/group.rs`,
`tests/pipeline.rs`, `tests/async.rs`, `tests/env_assign.rs`,
`tests/glued_pair.rs` green untouched.

## A word-0 redirection operator is a **three-layer** rule: the byte site gate, the token index and the parse gate open together (task #345)

POSIX XCU 2.1 `simple_command = [NAME=value …] REDIRECT… [word…]` has no
mandatory command word, so a `<<` / `<<-` written as a statement's
**first word** is a redirection of a **redirections-only** statement: the body
feeds the *empty* command's stdin, the statement is silent, rc 0, and the
io-number form (`3<<T`, `0<<T`) opens the descriptor it names. That is task
#303's rule, extended to the here-doc operator — and it lives in three places
that must open **in one step**:

- the **byte site gate**, `scan/heredoc/ops.rs::opens_word` (a `<<` is an
  operator site at a run start, after a word break, or behind a pipeline `|`);
- the **token index**, `parse/heredoc/operator.rs::is_operator` +
  `operator_indices` (the scan starts at index **0**: no `i != 0` skip, no
  pipe-predecessor bail);
- the **parse gate**, `parse/command/redirect_first.rs::leads()` (the loop's
own
  predicates, in the loop's own order, with the here-doc arm as a member: the
gate
  recognizes exactly what the loop consumes. Task **#488** removed the
spec-count
  branch that used to **replace** them whenever a body was collected — the
branch
  was over-broad, it refused an operator word carrying its operand).

**The operator count is the region contract between the scan layer and the parse layer.**
Opening one layer alone shifts the body-region allocation: with only the parse
gate open, `cat&&3<<T` + body + `T` reported
`here-doc: missing terminating delimiter line 'T'` — the **part window**
counted 1 operator and the **physical line** counted 0, so the part asked for
a region the line never claimed
(LESSONS: "A region window and the skip derived from it are one pair"). Rule:
change the count at **both** levels in the same commit and run the
`operator_count_*_agree` pairs (`parse/heredoc/tests.rs`) before anything
else.

**Do not add a window-local io-number arm.** The temptation at the byte layer
is to let a window look back so `3<<T` at a window start reads as an io-number
(`cat&&3<<T`). A per-window io rule diverges from the line-level count and
breaks the glued-pair invariant (every counting window is a sub-window of the
line's window — `regions.rs`). The glued spellings are **three signatures**:
the word-glued `x<<EOF` is word data at both levels (the tokenizer never
splits a word at an operator byte), so its lookup fails rc 1 and the body
stays free, pinned. The `&&`-glued word-0 spellings (`cat&&3<<T`, `true&&<<B`)
count 0 on the physical line (`&`, `(`, `<`, `>` are word bytes for the
tokenizer; `;`, `\n`, `)`, space and tab are word breaks) and their two
members diverge from their cond part windows **differently** (the cond
splitter cuts the part right after the `&` of the glued pair; both members
report the **false** `here-doc: missing terminating delimiter line` — the body
*is* present and terminated — rc 1 where bash is rc 0, pinned as measured in
`tests/redirect.rs::a_heredoc_word_zero_keeps_its_owner_guards`):

- **Chevron `true&&<<B`**: the part `<<B` opens **on the operator**, the
  window-relative `run == from` arm of `opens_word` opens the site gate, and
  the window counts 1 where the line counts 0 — a byte-vs-byte mismatch (the
  window-start arms pinned by
  `scan/heredoc/ops/tests.rs::window_end_is_exclusive`), and the part asks
  for a region the line's list never claimed. Owner: the **glued-pair
  family** (the window must report the physical line's word-start status,
  i.e. the cond splitter cutting at a word boundary for a glued pair).
- **Io-number `cat&&3<<T`**: the part `3<<T` opens on the **digit run**,
  `io_prefix` rejects it and `opens_word` is false at the chevron, so the
  byte layer reports 0 in the window **as on the line** (pinned by
  `scan/heredoc/ops/tests.rs::io_number_prefixed_operators_carry_their_fd`)
  — it agrees with itself. The 1 comes from the **token** level:
  `cond::part::reconstruct` hands `run_one` the part text `3<<T` and
  `parse/heredoc/operator.rs::is_operator` / `operator_indices` start at
  index 0 — a byte(0)↔token(1) disagreement: the parse layer expects a body
  the byte layer never allocated, while the part asks for **no** region
  (`cond::parts::take_bodies` takes 0). Owner: the **byte/token word-0
  agreement for a part whose text begins with an io-number operator** — the
  glued-pair word-boundary cut changes nothing for this member.

**Measure a position-dependent shape with its real prefix.** The
bare-separator scripts that read like the shape are bash syntax errors *for
the separator*: `; <<EOF`, `&& <<EOF`, `| <<EOF`, `& <<EOF` as a script's
first line are bash rc 2 (`syntax error near unexpected token`), while
`echo a; <<EOF`, `true && <<EOF`, `cat | <<EOF`, `echo x & <<EOF` are bash rc
0. Every one of those rc-2s is a leading-separator artifact, not a here-doc
rule, and a "bash is rc 2 → keep rc 1" decision taken from such a script is a
**fake divergence**. Re-measure with a real command in front before writing
any divergence bullet.

The **guards** of the family must not start succeeding because word 0 became
an operator: `<<EOF` with **no body** is the end-of-file shape of task
**#364** now (both shells warn and run at rc 0 — the pins assert the warning);
a `>`-led statement keeps its own rc-1 reading for the **bare** operator words
`> <<EOF`, `>| <<EOF` (bash rc 2), whose report is now the collection loop's
own parse error — the same one `cat >| <<EOF` gives; and the **glued** word
keeps its lookup rc 1 with the body free. Task **#488** decided the row listed
here as the divergence: `>f <<EOF` **is** the family because `>f` written
alone already is, per the entry above — and a spec count is not a predicate,
it decided which slot word 0 landed in, which is exactly what `leads()`'s
disjunction of the loop's own predicates already answers.

Pins:
`tests/redirect.rs::a_heredoc_only_statement_is_a_redirect_only_statement`
(every position: run start, cond part, block arm, group, pipeline stage,
io-number, `&`, the persisting `NAME=` prefix),
`…_with_a_word_runs_that_word`, `a_heredoc_word_zero_keeps_its_owner_guards`,
`tests/pipeline.rs::heredoc_only_stage_is_a_redirect_only_stage`,
`tests/heredoc.rs::numbered_heredoc_known_divergences`,
`scan/heredoc/ops/tests.rs::word_break_bytes_and_the_run_start_open_the_operator`,
`parse/heredoc/tests.rs::operator_count_counts_word_zero` /
`operator_count_pipe_position_is_an_operator`,
`parse/command/redirect_first/tests.rs::the_gate_fires_on_a_heredoc_word_zero`
/ `a_heredoc_operator_without_a_body_never_reaches_the_gate`,
`tests/heredoc.rs::a_heredoc_word_in_another_owner_family_keeps_its_reading`
(task **#488**: the three shapes whose here-doc word sits in another owner's
position, pinned as measured, with the with-operand rows in
`tests/redirect.rs::a_heredoc_only_statement_is_a_redirect_only_statement`).

**Renaming a pin is a LESSONS.md edit.**
`python3 tools/lessons_check.py --check` gates a dangling heading citation and
an unresolved `<file>.rs` **path**; the `::ident` rows are **report-only in
this file** and check-fatal in `*.rs` comments (task **#483** extended the scan
to the source tree) — see
LESSONS: "The doc pointer is a dependency the health tool cannot gate".
Deleting a helper (`is_token_byte`, `token_before`, `seen_token` — all folded
into `opens_word` by this task) breaks the citations of records that
*reasoned* about it, so add "task #N rewrote this body / renamed from X" to
each record instead of rewriting its measurement.

**The byte scan's "preceding token" test must mirror the token layer's `i != 0 && prev != |`.**

`scan/heredoc/ops.rs` counted a `<<` only after a *command word* (`seen_word`,
set from `state.word_active`) while `parse/heredoc/operator.rs::is_operator`
counts it whenever a **token** precedes it and that token is not a pipeline
`|`. `is_word_break` ends a word at `>`, `<`, `|`, so a word-seen flag can
*never* express the token rule: re-measured on master, `> <<EOF`, `>| <<EOF`,
`>> <<EOF`, `>& <<EOF`, `<> <<EOF`, `< <<EOF`, `; <<EOF`, `& <<EOF`, `&&
<<EOF`, `( <<EOF`, `>> >& <<EOF`, `> << EOF`, `> <<EOF <<B` (1/2) and
`> <<EOF && cat <<A` (1/2) diverged (byte 0 / token 1 where not noted), while
`<<EOF` (run start), `| <<EOF`, `> | <<EOF`, `>x<<EOF`, `><<EOF`, `> "<<EOF"`,
`# x\n<<EOF`, `\< <<EOF`, `>>x <<EOF`, `cat ; > <<EOF` and the multi-statement
forms `cat <<A ; <<B`, `cat <<A && <<B`, `cat <<A && cat <<B`,
`cat <<A | tr <<B` agreed. The fix is a flag with the token layer's meaning
(`seen_token`), not a wider word rule. The measured shape of the mirror:

- `;`, `&&`, `&` and `(` **are** tokens for the tokenizer, so they set the
flag: `; <<EOF` is 1 at both levels, `cat <<A ; <<B` is 2. A flag reset at
`;`/`&&` was measured (task #185's planning worktree) and **rejected** — it
re-diverges in the other direction (`; <<EOF` 0 vs 1, `cat <<A ; <<B` 1 vs 2).
"Count agreement" pins must be measured against the token layer, never against
intuition about what starts a statement.
- A pipeline `|` never sets the flag; the `|` absorbed into a `>|` clobber is
operator content of its word and is decided by
`precedes_pipe`/`parse::redirect::clobber_pipe`, never by this flag.
- The flag's byte is read **before** `state.advance`: the `\<`, `$(`, `((` and
quoted-region arms jump 2+ bytes, so a post-jump read misses the token of a
run that opens with an escape pair (`\< <<EOF` counts 1).
- Do not derive the predicate from `scan::advance::is_word_break`: that list
names bytes that *end* a word, and `;`/`&`/`<`/`>` are word-enders **and**
tokens.
- Whitespace never sets the flag, so the pins that kill the `is_token_byte`
mutants are the **whitespace-leading runs**: `  <<EOF`, ` <<EOF`, `\t<<EOF`,
`  <<EOF x`, `  <<-EOF`, `   | <<EOF` → 0 at both levels.
**Task #345 inverted this row set**: a word break *and the run start* open a
site, so all of them are **1/1** and their statements are redirections-only
commands (rc 0); the kill pins for the byte set moved to the rows of
`ops/tests.rs::word_break_bytes_and_the_run_start_open_the_operator`. Every
other pin of this rule has a token between the run start and the `<<`, so its
flag is already set by that token and a mutation that turns *every* byte into
a token byte (`is_token_byte -> true`, `delete !`, `&& -> ||`) cannot be seen
there. Pinned in
`scan/heredoc/ops/tests.rs::redirect_operator_leading_run_counts_the_operator`
and `parse/heredoc/tests.rs::operator_count_leading_operator_forms_agree`.

Rule: when two layers count the same thing, write the predicate on the layer
that owns the definition (the tokenizer here) and mirror it byte-wise; a
*word*-shaped approximation is equal only on the lines that happen to carry a
command word. The delta is pinned, not "fixed" silently: the line-level count
claims the body region, so a token-leading line now consumes its body and
reports its operator word (`> <<EOF` + body → rc 1 `">" not found`, `; <<EOF`
+ body → rc 1, message `expected command before ';'` since task #487
re-decided this row as the line-leading separator report (bash rc 2 names the
`;` — the message matches exactly; the `">" not found` row stayed #185's own
(both closed)) where master ran the body lines as commands; bash is a syntax
error (rc 2) on all of them (task #185,
`tests/heredoc.rs::heredoc_leading_*`).

## The delimiter word is structure for the byte walk too: its region is one unit, and the pair that differs only in quote bytes is the detector (task #372)

`cat <<$(x)` + `body` + `$(x)` + `echo after` prints `body` and `after` at rc
0 (bash 5.3.9), so a `$( … )` / `$(( … ))` region opened
**on the delimiter word** is one word for the byte walk:
`safe/fdshell/src/scan/heredoc/lines/word.rs::word_span` consumes it whole
through the shared paren scan, exactly as it consumes a quoted region
(LESSONS: "A quoted region is a unit for *every* byte scanner"). Before that,
the walk stepped byte at a time and stopped at the `)` closing the region, so
the word read as `$(x`, its own terminator line could never match, and
everything from the terminator's newline onward was dropped — the tail after
the terminator never ran (`set -x` shows the here-doc command run and the
script end). An unbalanced region is not a region: the walk falls back to byte
at a time, so `cat <<$` delimits a lone `$`. The arm where the scan finds no
closer inside the window is a **guard** no input reaches — a here-doc word
whose `$( ` is never closed is a parse error in both shells (bash
`unexpected EOF while looking for matching ')'`, fdshell `unexpected end of
input`) — so it is unpinned on purpose.

The block half of the same shape: extension mode must own the **whole**
terminator line. `safe/fdshell/src/parse/part_text.rs::owned_span` widens the
verbatim span to the end of every terminator line it reaches, because a
terminator whose word sits mid-line leaves its tail bytes behind every token —
on `master` the arm text stopped at the surviving word `x`, the block never
saw its closer, and the group / definer / `if` / `case` rows reported a
missing closer where bash prints the body. The newline behind the terminator
stays out of the slice exactly as it does on a plain-word terminator (the `;`
it tokenizes as drops out of the body), so the `end.max(reach)` guard is
load-bearing, not a clamp.

The detector is the pair differing **only in the quote bytes** of the
delimiter word — the quoted `cat <<'$(x)'` (the quote rule already consumed
the word whole: parity) beside the unquoted `cat <<$(x)` (the divergence). Pin
both operator counts on the shape whose word blanks to nothing for the
tokenizer (`cat <<$`): the byte walk still counts the operator there, so a
design that blanks a word for the tokenizer changes every rule reading the
word text/mask and the counts part company (the byte/token agreement rule,
LESSONS: "A heredoc terminator line is structure, not command bytes").

Pins:
`scan/heredoc/tests.rs::a_substitution_region_on_the_delimiter_word_is_one_word`,
`parse/token/tests.rs::the_substitution_delimiter_word_pair_differs_only_in_its_quotes`,
`parse/part_text/tests.rs::extension_mode_owns_a_terminator_line_whose_word_sits_mid_line`,
`parse/heredoc/tests.rs::operator_count_byte_and_token_levels_agree`,
`tests/heredoc.rs::a_delimiter_word_with_a_substitution_region_keeps_the_tail`,
`tests/heredoc.rs::the_substitution_word_family_keeps_its_parity_controls`.

## The errno leaf frame of a printed chain reads as the standard description, and the syscall name rides only when it is known (task #374)

`echo hi > ~` and `echo hi > /tmp` fail at the open with `EISDIR`, and until
this task the leaf frame read `unknown (errno 21)` — rc 1, chain shape and
errnos right, nothing created, but the message named nothing (STYLE §4.7).
`error_stack` renders the leaf frame through `Display`, so the single place
that decides the text is the lookup
`unsafe/sys/src/errno/description.rs::standard` — the 10 errnos the enum names
plus the open-path neighbours `EACCES`, `ENOTDIR`, `ELOOP`, `ENAMETOOLONG`,
`EISDIR`. The descriptions are the standard (glibc) ones, verified against
`os.strerror` and against bash 5.3.9 (row per shape, rc 1 in both shells,
nothing created; bash prints the words after `<path>: `): `2 No such file or
directory`, `13 Permission denied`, `20 Not a directory`, `21 Is a directory`,
`36 File name too long`, `40 Too many levels of symbolic links`.

The rule lives in the shared lookup, never in one arm: when the syscall is the
placeholder (`syscall_error_from.rs`'s `UNKNOWN`, the `.into()` path) the
rendering is the bare description — exactly what bash prints after the word;
when the syscall is named, the parenthesis stays (`Invalid argument
(sendmsg)`) so the diagnostic keeps the syscall that failed; an errno with no
table entry keeps `"<syscall> (errno <n>)"` unchanged. Two rules for one errno
table is the drift source. Hence the lookup returns `None` for everything
outside the table, **including 0** (`errno::HELP`) — that keeps the fallback
arm reachable — and `Never`, whose `errno()` is 0 (STYLE §4.10), answers
before the lookup. rc and chain shape are untouched: this changed only the
words.

Pins:
`unsafe/sys/tests/syscall_error.rs::display_renders_standard_descriptions`
(both arms per entry: bare through `.into()`, `<desc> (openat2)` with a named
syscall), `unsafe/sys/tests/syscall_error.rs::display_never`,
`unsafe/sys/tests/syscall_error.rs::from_errno_unknown` (the no-description
fallback),
`tests/redirect.rs::open_failures_render_their_standard_descriptions` (the
four deterministic rows, substrings not whole lines; `EACCES` is
root-dependent — `safe/fdshell/tests/openat2_path.rs::can_read` — so it is
pinned only in the unit table), and the extended `> ~` row
`tests/redirect.rs::tilde_in_a_target_expands_with_its_own_rules`.

## `$_` is the last expanded field: expanding intercepts hand their list to one frame (task #376)

**`$_` is the last field the command consumed** — the expanded field when the
handler ran the substitution pipeline, the parsed word when it consumed raw
words, and the command word **only** when there were no operand words at all.
A fully quoted word that expands to nothing is an (empty) field, so it wins
over the fallback (`eval "$zz"` leaves `$_` empty, as bash). Measured against
bash 5.3.9 on every row pinned below.

The field list travels as the dispatch tuple (`intercept/dispatch.rs` →
`intercept.rs::try_intercept` → `intercept/last_arg_frame.rs`): the handlers
whose words go through the pipeline report their list, and a handler that does
not report `None` and keeps the raw-word rule. Task #632 moved nearly every
intercept to the expanded rule; four keep the raw one and each for a reason —
`become`/`exec` replace the process image (their words expand inside
`replacer::execute`), `times` consumes no operand word, and `export` reports the
word as written until #712 lands.
**Why the handler reports and the frame does not expand:** the pipeline
already ran, and a frame that expanded on its own would re-run command
substitutions and forks. Two adapters (`handled_fields` for an optional list,
`handled_words` for a handler's own) and one rule site (`last_arg::last_word`)
keep the sentence in one place.
`cd`'s `%name` path reports `None`, because its pipeline never ran; `local`
reports the **consumed** word — name, `=`, expanded value — because that is
the word it processed.

`eval`/`source` land their value *after* their run returns, which is exactly
bash's timing: the `with_eval_frame` rule suppresses inner updates, so the
command's own field is what survives. `set --` hands the shared rule its
**whole** consumed list — the `--` word itself plus the expanded operands (the
frame skips it: the handler decides which form ran), so a bare `set --` leaves
`--` (task #508 closed). Function-call `$_` is the same rule applied after the
body returns (task #509 closed): inner updates stay visible inside the body —
a call is **no** `eval`/`source` frame — and the call stamps its last expanded
argument, its command word when it consumed none, on every exit path including
`return`. Loops keep the body's last command, as bash does.

Pins: `tests/last_arg.rs` (`eval_reports_its_expanded_word`,
`let_reports_the_expanded_expression`, `local_reports_the_consumed_word`,
`wait_reports_the_expanded_pid`, `source_reports_its_expanded_path`,
`eval_reports_the_quoted_word_that_expanded_to_nothing`,
`zero_field_expansion_falls_back_to_command_name`,
`expanded_command_name_is_the_fallback`,
`bare_set_positional_stores_the_dashdash_word`,
`function_call_reports_its_last_expanded_argument`,
`function_call_falls_back_to_the_command_word`,
`function_call_stamps_after_the_body_returns`,
`pipeline_function_call_keeps_the_parents_value`), the flipped
`tests/cd_expand.rs::cd_last_arg_is_the_expanded_field` and its `'…'` twin,
`tests/hash.rs::last_arg_is_the_expanded_field`, and the unit pins that go
through `try_intercept` — `intercept/cd/tests.rs`,
`intercept/hash_cmd/tests.rs`, `intercept/source/tests.rs`,
`intercept/local/tests.rs`, `intercept/tests.rs` — each with real per-word
masks (LESSONS: "No substitution surface takes an empty mask").

## The cwd's printable path is `getcwd`, not its `Origin` (task #378)

**A print of "the current directory" goes through `sys::env::getcwd()`, the same mechanism `child/simple.rs::handle_pwd` uses**
— never through the cwd's stored `Origin`. `Origin` is *provenance*: the
startup cwd carries `Origin::Shell` (no path at all,
`state/setters.rs::insert_cwd`), a hop typed `cd sub` records
`Origin::File("sub")` (relative, as typed), a hop typed `cd ~` records
`Origin::EnvVar(HOME)` (a name). None of those is a printable path and there
is no logical-path store to fall back on, so `getcwd` is the shell's single
source for the cwd's path — one fact, one lookup, one source
(LESSONS: "A second table for one fact").

`cd -` is where the print shows up: POSIX XCU 4.57 makes the `-` form write
the new directory to stdout, and bash prints its own `PWD` value. fdshell
prints what its `pwd` prints — the physical path — so the two are
byte-identical wherever both shells can move; `cd`'s `O_NOFOLLOW` open means
fdshell never takes a symlink hop, and bash's logical value can only part
company on a chain that has one. The gate is per-form (the expanded-field `-`,
and only after a **successful** move) and lives in `intercept/cd.rs`, the
form's owner — not in `cd.rs`, whose doc is a pure-move contract — and the
print runs **before** `set_last_exit(0)`, so a write failure never reports
success.

Pins: `tests/cd_expand.rs::cd_dash_prints_the_new_directory` (plain form,
double bounce, `$( … )` capture, strict row),
`tests/cd_expand.rs::cd_dash_fires_on_the_expanded_field` (every route to the
field, exact bytes; the path-form row stays silent),
`tests/cd_expand.rs::cd_dash_print_goes_where_the_redirect_goes` (the line
follows the redirect, into the cwd *at redirect time*),
`tests/cd_expand.rs::cd_dash_prints_the_physical_path` (the named divergence),
`tests/cd_expand.rs::cd_dash_prints_only_after_a_successful_move`, and
`tests/cd_expand.rs::cd_dash_write_failure_is_reported` (kills the two
`write_all` arms; bash continues after its rc-1 error, fdshell aborts — the
task #179 family).

## A namespace-selection predicate must cover every store the delete path owns

`unset NAME` with no options is bash's **variable first, function second**
rule — `bash -c 'help unset'` states it outright — and the predicate that
picks the namespace must consult **exactly** the stores the delete path owns,
no narrower and no wider. `unset_var`'s footprint is the string table, the
export attribute, the inherited `environ` row *and* the single-name `IFS` sync
— but that last one is a **mirror** of the entry, not a store, so it answers
nothing in `state/functions.rs::is_variable`. `IFS` is a variable
**while a store holds it**, and since task #388 the startup seed is what holds
it; the standalone `IFS` clause this predicate carried from task #386 (written
before the seed existed) answered "variable" for a name no store has any more,
and so **kept** a function on the second `unset IFS` that bash removes. The
row where the name lives in the function store only is bash's parity row, not
a caught removal, and the state-dependence is pinned from both sides — seed
present, seed gone.

The same rule at pinning granularity: the priority is only observable from a
name that lives in **two** stores at once, so a single-store pin decides
nothing about it — pin one store each, and measure the row on the clean tree
before naming a killer
(LESSONS: "Verify bash's real output before pinning a test, not the task text").

The half that is easy to get wrong is the frame asymmetry. Variables are
frame-restored — a `local` records its first-touch value
(LESSONS: "A save/restore frame must carry") — while function definitions are
global, so a removal performed inside a call
**outlives the frame that performed it**, and a numeric name is no variable
either: positionals are not one of the stores, so `unset 1` reaches a function
named `1` while `$1` stays.

Pins: `state/tests.rs`
(`a_name_in_both_stores_loses_the_variable_and_keeps_the_function`,
`a_name_only_the_function_store_has_is_removed`,
`the_export_attribute_is_a_variable_so_the_function_stays`,
`the_inherited_environment_is_a_variable_so_the_function_stays`,
`ifs_is_a_variable_so_a_function_named_ifs_stays`,
`once_no_store_holds_ifs_the_function_goes_too`,
`an_unbound_name_leaves_both_stores_alone`) and `tests/unset.rs`
(`a_bare_unset_names_a_variable_first_and_a_function_second`,
`a_function_removal_outlives_the_frame_that_performed_it`,
`a_positional_name_is_not_a_variable_so_the_function_goes`,
`a_function_named_ifs_survives_unset_ifs`,
`a_second_unset_ifs_reaches_the_function_store`), plus
`src/tests/run.rs::unset_reaches_the_function_store_through_the_dispatch_arm`
for the dispatch arm.

## A comment-terminated line ends a brace group's body, and no keyword block's

The tokenizer drops comment text — at a word start only,
LESSONS: "A word-start `#` ends at its newline: the cond scan must land *on* it, not past it"
— and the newline that **ends** the comment goes away with it, so no `;` token
ever stands for it. That is right for the **keyword** closers, where bash
stops at rc 2 (`if true; then # c` + newline + `fi`, pinned in
`tests/block_bodies.rs::empty_then_body_is_a_parse_error` and
`empty_do_body_is_a_parse_error`), so the predecessor set of
`parse/semi/preceded.rs` stays the set those blocks share. Bash's
**brace-group** grammar decides that one case differently — `{ echo a # c` +
newline + `}` runs, rc 0 — so the extra predecessor (a word whose line is
closed by a comment) lives in the group arm alone, in
`parse/group_block/comment.rs`, and reads the **raw bytes of the gap** the
tokenizer left between the word and the closer, because comment bytes reach
nowhere else. Those gap bytes sit outside every quote — what is quoted,
escaped or substituted is inside a token — so the shared
`boundary`/`ScanState` walk starts fresh there and its word-start rule is the
tokenizer's own; a byte compare would be a second rule. The body slice stays
the tokens' own span, so the comment's words are excluded and never run.

Task **#189** does emit a separator token for a comment's newline, and the
guard that keeps the keyword rows above answering is that it is emitted
**only where the text already holds a token**.
LESSONS: "A comment swallows the newline that ends its line: emit the separator it earned"
owns the mechanism, the measurement and the unchanged predecessor set of
`parse/semi/preceded.rs`.

The **function-definition body's** `}` is the other brace closer, and bash
reads a comment line in front of it the same way (rc 0). Task #189 brings that
row to parity: the def site runs too, so `f() { echo a # c` + newline + `}`
and `f() { echo a # c` + newline + `}; f` are rc 0 in both shells, and the
measured divergence task #424 pinned is closed.

Pins: `tests/group.rs::a_comment_line_inside_the_body_terminates_the_group`
(every row measured against bash 5.3.9; the `{ false # c` row's rc 1 is
**earned by running**, so its pin asserts the parse message is **gone** — the
only shape that tells "runs and fails" from "always errors") and
`parse/group_block/comment/tests.rs` — the arm from both sides of the gap: a
comment-terminated line, and `{ echo a }` without one. The def site:
`tests/block_bodies.rs::the_def_site_needs_a_terminator_before_its_closing_brace`,
whose comment rows are now rc 0 in both shells.

## The closer tail's stop is load-bearing: only an ordinary word bails

The walk in `parse/block_tail.rs` takes the operators written after a keyword
block's closing keyword **in source order** — path, here-doc, here-string —
and since task #405 its stop **decides**: an ordinary word of the block's own
text is a report (bash: rc 2, the house parse-error convention is rc 1,
nothing of the block runs), while everything the stop covers stays accepted.
Task #408 turned the two here-doc/here-string stops into arms
(`parse/block_tail/heredoc.rs`): each is gated on its own raw-span shape rule,
the here-doc one additionally on the **byte scan's** list of the operator's
physical line — the count-agreement rule, and the reason a `<<` glued inside a
word is declined rather than claimed. The stop is still the load-bearing half,
because the block span ends at the closer's **run** end
(LESSONS: "A keyword block is opaque to the cond-list split"), so the tail
walk sees the run's leftovers: the tokenizer's separator and word-break
tokens, comment text, and — since `tokenize_statement` blanks a body region's
words but keeps a **delimiter line's** words — an appended heredoc's delimiter
word. Keying the rule on "not a redirection" would report that delimiter word
— the closer-position heredoc's own delimiter word since #408, and the
word-behind-a-heredoc report with it; the group's tail solves the same shape
by *cutting* the appended region (`group_block::tail::command_tail`), which it
can key on its body-token range and its append/extension pair. A keyword
builder has no body-token range at the tail, so the keyword side reads the
delimiter's own span (`scan/heredoc/regions.rs::terminator_spans`) — one rule
per granularity, never a second list
(LESSONS: "A `|` preceded by `>` is the `>|` operator byte").

The shapes that reach the report are the bare word, a quoted one, a `$( … )`
word, an assignment word, and a `#` **inside** a word — all word data, so the
raw span's first byte decides, and a quote or escape byte means data (task
#336's reading, shared with the group so a quoted `";"` / `"|"` / `">"` cannot
drift between the two). The shapes that stay stops: the separator and
word-break set read through `bytes::word_break` (#316/#396 — so `done (x)`
stays accepted, and so is the `<<` glued inside the closer's word `done<<T`,
which the byte scan never counts and the here-doc arm therefore declines: bash
feeds the body, that row keeps its measured value), the tokenizer's pipe
token, and a word-start `#` comment (#296 — the tokenizer swallows its text
today, so that arm is the pinned boundary, not a reachable one). The `&>`
family left that stop list when task #409 made it an arm of the walk (see the
rule below: the closer position splits the family's arms). A closer **glued**
to a word (`done#c`) is no closer at all and answers as the unclosed block;
that row keeps its measured value. And a body that never runs never reports,
so `while false; do if :; then :; fi x; done` runs the statement after the
block where bash prints nothing.

The stop gained a **second reader** (task #490): the tokenizer's pipe token is
the one stop that is not silent. `parse/block_tail/pipe.rs` asks the same arms
in the same order and answers for the stop alone, so `for … done | cat` is
read as the pipeline bash reads it, with the block as stage 0, while the
keyword arm keeps every line whose tail is not a pipe. The judge still decides
words alone — the report above is its answer, unchanged — and the arm is only
ever asked after a successful parse, so a word behind the closer stays the
report. It answers only for the closers this family walks: the group, the
definer and the arithmetic `for` (whose body decides its own closer) keep
their pinned readings, and a comment word stays a stop. Nothing here gates
`set -e`: the stage's fork is the exemption, the flag rides the state copy.

Pins: `parse/block_tail/tests.rs` (one row per exemption arm, and the report
for each closer `done`/`fi`/`esac`, plus the fdshell-only `wait` twin whose
landing is a decision, not bash parity), `parse/block_tail/heredoc/tests.rs`
(one row per arm spelling — attached, bare, `<<-`, io-number, quoted delimiter
— the global-order pair, the end-of-file and no-delimiter-word arms, and the
glued row),
`tests/block_redirect.rs::a_here_doc_or_here_string_on_a_closer_feeds_the_block`
and
`tests/block_redirect.rs::the_here_doc_tail_rows_that_keep_their_measured_values`
(every value measured against bash 5.3.9; each non-parity row names its owner:
the glued closer, the `&&`-run granularity of the body allocation, the
rc-1-vs-2 pair and the `wait` round; its loop-status row is bash parity (see
LESSONS: "A loop's own status is the body's last command"),
`tests/block_redirect.rs::the_pinned_divergences_behind_a_closer`,
`tests/cond_blocks.rs::a_comment_at_a_block_edge_keeps_the_filed_divergences`,
`tests/loops.rs::a_word_after_the_closing_keyword_is_a_parse_error`,
`tests/block_closers.rs::a_closer_shaped_word_directly_behind_a_closer_reports`
(a word that looks like a keyword: the `}` row keeps this walk's message, the
stray closer rows answer with task #436's report — the preflight rides ahead
of this walk — and
`tests/block_closers.rs::a_stray_closer_reports_at_preflight` pins the order
against the async-`&` and stray-`;;` arms; bash rc 2 on every row),
`parse/block_tail/bg/tests.rs` and
`parse/group_block/tail/tests.rs::the_family_at_the_closer_names_its_extra_to`
(the `&>` family's arms — the rule below),
`tests/block_redirect.rs::the_combined_redirect_family_on_a_closer` and
`tests/group.rs::the_combined_redirect_family_on_the_group_closer` (task #409,
measured against bash 5.3.9; the `%var`, pidvar and rc-1-vs-2 rows name their
owners), and the group twin `parse/group_block/tail.rs` with
`GroupTrailingWord`.

## The closer position splits the `&>` family: its redirect arms land, its pidvar arm reports

Task #409 taught the two closer tails (`parse/block_tail.rs` with
`parse/block_tail/bg.rs`, `parse/group_block/tail.rs`) the `&>` family, and
the rule is **position-split**, not operator-split: the redirect arms — bare
`&>` / `&>>` taking the next token, the attached spellings, the mask-gated
`%var` target — belong to the whole compound command and land at a closer
exactly as they do on a simple command, while the **pidvar** arms (`&>&name`,
`&>|&name`) stay a simple-command position: bash rejects the family's pidvar
spelling behind a closer (rc 2), so the house answer is fdshell's rc-1 parse
error — the same `UnexpectedChar { ch: b'&' }` the group's tail already gave
every `&` shape — and not a backgrounded block. The `&&` shape at the same
position stays #352's (the async list); the **bare** `&` at the group's closer
became the group's background flag in task #188, so the sentence's
"every `&` shape" is the pidvar family's, not the bare operator's. The `%var`
target is not a gap either: it is POSIX_COMPATIBILITY's documented fd-variable
divergence of the whole family, pinned with its owner at the closer and not
"fixed" there.

**One parser, three readers, and a dispatch order that is not load-bearing.**
All three tail walkers — `parse/command/collect_tail.rs`,
`parse/block_tail.rs` and `parse/group_block/tail.rs` — call the one
`parse/bg_redirect`, in one order (here-doc/here-string → `&>` → path-redirect
→ their own word/report arms). The order is provably non-contending:
`parse_redirect` declines a `&`-prefixed token (its prefix is not all digits)
and the `&>` arm fires only on a `&>`-prefixed one, so reordering the two is
an equivalence — say so in the doc, and do not buy a test for it. The same
reasoning keeps `block_tail/word.rs::stops()` the byte-level list it was: the
arm decides the pidvar refusal itself, so no `&`-family carve-out enters the
stop list (a guard that only re-states its caller is the mutant source this
repo refuses).

**The mutation traps are the two counters.** The pidvar discriminator must be
pinned on both sides (`done &> f` taken, `done &>&p` reported), and the
operand consumption — the `extra` the family reports for a bare operator — is
only visible through a tail that reads a second def after it (`done &> f 2> g`
vs `done 2> g &> f`), because a combined def is indistinguishable from a plain
`>` def unless the assertion names `extra_to`. So the family's unit rows
(`parse/block_tail/bg/tests.rs`,
`parse/group_block/tail/tests.rs::the_family_at_the_closer_names_its_extra_to`)
spell their own shape helper: the existing three-tuple `shape()` cannot see
the field the family exists for. Integration tests contribute no coverage, so
those unit rows are the arm's coverage, and the integration matrices
(`tests/block_redirect.rs::the_combined_redirect_family_on_a_closer`,
`tests/group.rs::the_combined_redirect_family_on_the_group_closer`) are the
behavioral proof: a body writing to **both** streams files `a\ne\n` in one
file, in bash's order.

Pins: the two unit files above (one row per arm spelling, glued closer,
`%var`, pidvar, `&>|f`, no operand, both orders), the two integration matrices
above, the simple-command rows in `tests/redirect.rs` that keep the pidvar
extension working, and
`tests/times.rs::times_children_total_time_increases_after_wait` — its script
used `done &>&j`, so the pidvar moved to the documented simple-command
spelling (`builtin true &>&j; waitpid &j`) and the per-profile CPU ranges in
its doc are the measurements of the new spelling.

## An operator that opens a physical line reports; the join needs a command on the other side

Bash's AND-IF/OR-IF grammar is `command (TERMINATOR command) …`, so an
operator needs a command on **both** sides. Task #367 owned the empty-*right*
half (`cond/parts.rs::dangling_operator`, reading the shared `last_op::walk`
of task #492); task #406 landed the mirror, `cond/parts.rs::empty_left_side`:
an operator that **opens a physical line** (or opens a **part** of a text that
is one) — `echo a` + newline + `&& echo y`, or an operator written as the
first line of an `if`/loop body, a `case` arm, a function body or a `{ …; }`
group — reports `expected command before '&&'` / `'||'` at the house rc 1
where bash stops at rc 2, and the report fires **before** any part of the list
runs, in the pre-pass that already carries #367's arm. The order of the two
arms is load-bearing: `echo a || &&` violates both and is pinned on the
right-side message. Two facts make this layer the only possible home, and both
are traps if read too wide.

**The rule is the shared walk, over a text that *is* a physical line.** The
first operator whose left part `is_empty_part` calls blank, with a command
behind it, reports — so the mid-text spellings (`echo a && && echo b`,
`false || && builtin true`, `echo a &&` + newline + `&& echo b`) report too,
exactly where bash rejects them at rc 2; those rows moved from the divergence
pins into the family.
`tests::run::an_operator_opening_a_part_reports_before_anything_runs` is the
same shape at unit level (it asserts the report and that nothing ran); the
loop's `is_empty_part` guard answers these rows, the helper's mutants die on
the pinned rows — and if that loop is ever split, re-derive `cond.rs`'s
equivalence list, because that test was the only pin walking an empty head.

**A text that begins mid-line is the tail of a line whose head another layer claimed**,
so the operator *does* have its command in front of it:
`f() { echo hi; } && echo done` arrives as ` && echo done` (the definer
claimed the definition, task #235) and a here-doc's delimiter/body line
arrives as its own text (tasks #326/#403) — both are bash parity at rc 0,
pinned in
`tests/function_keyword.rs::definition_at_run_start_keeps_the_cond_parts`,
`tests/cond_blocks.rs::definer_with_cond_operators_around_it_splits_the_list`
and
`tests/heredoc.rs::a_heredoc_delimiter_word_below_a_line_opening_ampersand_keeps_its_owner_468`.
That is why the rule keys on the text's own position (`text.start.column == 1`
in `cond.rs`): the position is the only carrier of
"this text *is* a physical line", and
`unsafe/sys/src/importedstr/text.rs::subslice` computes it per segment. A text
that is **only** an operator has a blank side on both ends, and each rule
declines it — the shape stays the deferral's; the two halves are pinned at
this granularity in
`cond/tests.rs::an_operator_that_opens_the_text_is_the_report_s` and
`cond/tests.rs::a_command_behind_the_operator_keeps_the_rule_off`.

The comment boundary **moved**: a `#` line inside a block body no longer keeps
the answer the #296 scan rule gave it, because the parse layer reads comment
text only up to its newline, so the body the cond layer is handed opens with
the operator — `if :; then` + `#c` + `&& echo y` + `fi` reports now, on bash's
side (rc 2). Flip list, each renamed to the rule that owns it: the
line-initial row of `midrun_adjacent_shapes_stay_measured_divergences` and the
#406 row of `a_comment_at_a_block_edge_keeps_the_filed_divergences`. The
family lives in
`tests/cond_blocks.rs::an_operator_that_opens_a_physical_line_reports` with
its boundaries in `the_operator_that_opens_a_line_keeps_its_boundaries`; the
pipe neighbours (the pipe rule owns those reports, this rule never reaches
them) are in `tests/pipeline.rs`, the interactive shape — the report fires on
the line-initial line and the session reads on to the REPL's own end-of-input
answer — in `tests/repl.rs`, and README "Pipelines and lists" plus
POSIX_COMPATIBILITY's newline paragraph state the rule.

## An optional grammar slot is not the empty one (task #416)

POSIX #2.9.1 writes the `for` clause as
`for name [in compound-list] [newline_list] do …`, and bash implements the
brackets: a clause with no `in` iterates the **positional parameters** — one
word per parameter, verbatim, the words `"$@"` expands to, and
**no word at all** when none are set (measured against bash 5.3.9). The empty
list written right next to it, `for name in; do`, iterates **zero** times —
that neighbour is what makes the rule: both rows reach the run layer with an
empty `words`, so the distinction cannot live in the word list. The parse
carries it as a field of the block
(`parse/for_block/types.rs::words_default_to_positional`, read by
`for_run.rs::positional_words`), per
LESSONS: "A condition slice **cuts** the `&`: the job fact travels as a parsed-block field (task #356)".

Synthesizing a `"$@"` word into the parse tree was rejected: it invents a word
with an invented per-byte mask and span list — the invention #269/#321/#336
keep honest for words that *are* in the source text — for a word no script
wrote, every word-form pin would then assert data nobody typed. The run arm is
one clause: clone the deque **out** of the cell, so no borrow is held across
the body run
(LESSONS: "Never hold a ForkCell borrow across a recursive call that re-borrows").

The clause shape belongs to `parse/for_block/head.rs`, which owns the head and
its three errors and answers **before** the closer/body validators (task
#360's gate-order doctrine): a clause with no `in` is `for name` only when the
slot behind the name holds the clause terminator — the same span-gated `;`
test `parse/semi/preceded.rs`'s `Term::Semi` arm makes — so the newline
spelling before `do` is the same clause, and every **word** there (`for i 1
2`, `for i "in"`, `for i &`, a quoted `";"`, a quoted `"do"`) stays
`ExpectedIn`. Task #521's half: POSIX's `newline_list` behind a wordless
clause's name is **optional** and bash accepts it **empty** (`for i do …` runs
at rc 0), so the head's gate accepts the clause keyword `do` there and the
caller searches with `Term::SemiOrEmpty`, which admits the needle **only** in
the first slot behind the clause word. Each half keeps its own span/keyword
gate; the arm is variant-gated, so the `if`/`while`/`until`/`case` rows of the
shared search are untouched. A **second** `do` behind the empty slot is body
data: the row parses and the run layer runs the `do` word (bash rc 2).

The keyword-name family rides the scan's existing rule that nothing behind
`for` scores (task #306): `for in;`, `for fi;`, `for do;`, `for then;` name
the variable and iterate the parameters at bash parity — and task **#522**
completed the family: the block's **own** closer written as the name is the
name too, because the closing-keyword walk starts in the word list's seed, so
`for done;`, `for done do` and `for done in a;` all run at bash parity (the
rule is the #273 entry).

Pins:
`parse/for_block/tests.rs::a_clause_without_in_has_no_words_and_the_default_flag`,
`parse/for_block/tests.rs::a_word_where_the_optional_in_belongs_stays_the_heads_error`,
`parse/for_block/tests.rs::the_in_form_still_distinguishes_an_empty_list`,
`parse/for_block/tests.rs::a_closer_shaped_name_of_a_for_clause_is_the_name`,
`parse/for_block/tests.rs::a_second_do_behind_the_empty_newline_list_is_body_data`,
`parse/semi/preceded/tests.rs::semi_or_empty_admits_the_first_slot_behind_the_clause_word`,
`parse/for_block/tests.rs::an_operator_shaped_name_of_a_wordless_clause_stays_the_name`,
`for_run/tests.rs::a_for_clause_without_in_takes_the_positional_parameters`
and its four neighbours
(`for_run/tests.rs::an_empty_in_list_still_iterates_zero_times` is the flag's
`false` side and the kill for a flipped flag), and
`tests/loops.rs::for_clause_without_in_iterates_the_positional_parameters`
with `tests/loops.rs::the_default_for_list_is_quoted_dollar_at`. README
"Conditionals and loops" states the rule.

## Data-driven descents ride one shared depth cap (`depth.rs`)

A descent whose depth is a property of the **data** — the arithmetic
evaluator/parser, `test` expressions, brace expansion — cannot ride the
`ShellState` counter
(LESSONS: "Keep execution-context counters in ShellState, not threaded parameters"):
these sites have no state to ride, so they share `depth.rs::MAX_DATA_DEPTH`
and one guard call. The bounds are the rule: above the pinned-legal nesting
(100 — `nest.rs`, `arith/var.rs`), below the lowest measured crash depth (2
200, brace expansion), so the cap bites on hostile input only.
LESSONS: "Recursive glob_match caused stack overflow on long inputs" says
*prefer* iterative; for these descents the accepted shape is the cap, because
the recursion is a precedence-climbing/mutual one whose side-effect order must
not move (arith short-circuits, `update` pre/post, the brace cross-product
order).

One guard, one boundary-test family, one pin per site. The boundary pins are
**integration** tests on purpose: a unit test's thread stack is too small to
*reach* the cap, so a deep pin there would be the thing that overflows. Where
a guard sits at a production's entry, the boundary is one input level early
(the parser's own level counts) — pin the measured boundary, not the intended
one.

Pins: `depth/tests.rs::at_the_cap_the_closure_runs`,
`depth/tests.rs::past_the_cap_the_guard_reports`,
`tests/arith.rs::arith_flat_chain_from_data_is_capped`,
`tests/arith.rs::arith_paren_nesting_is_capped`,
`tests/test.rs::nested_groups_and_negation_chains_are_capped`,
`tests/brace_expand.rs::deep_nesting_reports_the_depth_cap`. README "Security"
states the rule for users.

## An operator word in a word slot is ONE predicate's answer; each position supplies only its owned set

The parse layer used to test "is this token this operator word"
**at every site separately**, and each site listed only the words it happened
to notice: the `for` word list knew the plain `&` (task #360), the `case`
pattern list only the `;` it skips. One missed site is exactly one bug — tasks
#495 and #496 were two of them. The rule is now one predicate,
`parse/word_quoted.rs::operator_word`: the set
`keywords/position.rs::separator_shape` plus the pipeline `|`, which stays
`parse/redirect/clobber/pipe.rs::pipe_token_span`'s byte, read through the
span gate of task #396's — see
LESSONS: "A `|` preceded by `>` is the `>|` operator byte, and the byte-level and token-level rules must call ONE predicate"
and
LESSONS: "The metacharacter boundary is a keyword-word rule: one byte set, one reserved list".
A quoted `"&&"`, `'&'`, `\&` or glued `x&`/`x&&` fails the gate and is word
data. The only per-site variation is **data**: the `owned` closure naming the
words this position's own grammar puts in a word slot — the `for` list owns
its `(`/`)` (task #470 decided them) and the `;`/newline terminator before
`do`; the `case` pattern list owns `|`, `(`, `)`, `;` (`;;`, `;&` and `;;&`
are two tokens each, and task #420 owned that family in the
**clause-terminator** position). Everything a position does not own is
reported, and each site answers with its own error: the `do` expectation at
the `for` list, `case: empty pattern` at the pattern list, because there the
operator word leaves the pattern empty.

The owned half must be a **word**, so the `for` list's terminator cannot be
decided inside the closure — the caller hands the predicate the list minus its
trailing terminator **run**: at most one real `;` byte, then any run of
newlines, read from the **end** of the slice (task #559 — this gap is one rule
with the arithmetic tail's, and the byte test plus both run directions now
have one owner, `parse/semi/gap.rs`, the byte as data; comment rows need no
arm because the tokenizer drops them, so the newline of the row **before** a
comment is what stands in the run). The trim stays **asymmetric**: the leading
side is not the gap. That is why the gate reads the **untrimmed** slice and
lands before `trim_semi`: `for i in ; 1; do` is the leniency flipping to
bash's side, and the rule stays a builder rule, per
LESSONS: "A word-list rule lives at **two granularities". Both directions of
`owned` are pinned at each site: a parameter that never changes the answer is
an equivalent mutant, per
LESSONS: "A shared parser must gate the flag only one builtin honors".

Task **#420** finished the `case` half of this rule, on the
**clause-terminator** side only: the family is `;;` stops, `;&` runs the next
clause's body, `;;&` tests the next clause's patterns against the same word,
and it is **glued-only** — the tokenizer emits a token for `;` alone and `&`
is an ordinary word byte, so `;&` and `;;&` arrive as two and three tokens and
the raw span **is** the rule. `; &`, `; ;&` and `;; &` stay body data with the
answers they already had, and the scan that finds the window and the kind it
assigns are one predicate (`parse/case_clause/terminator.rs`: `kind_at` plus
the resume step), because "which window" and "which kind" are the same
decision (STYLE 2.1/2.6). The **pattern-slot** rows are untouched and stay
this site's own answer: `collect_patterns` runs first and never lets an
operator word into a word slot, so `case a in a;& b) echo B;;` and
`case x in 1 ;& ) echo hit;;` answer `case: empty pattern` (fdshell rc 1, bash
rc 2).

One cost is pinned: a terminator's **head must be a real `;` byte**. The
tokenizer's newline-as-`;` token is bash's *list* separator, not the
terminator's head (see
LESSONS: "A `;` token is a newline in disguise: the body-slice rule must read the token's byte (task #355)"),
and that is exactly what makes bash's accepted `echo A` + newline + `;& b)`
answer the chain's `A`,`B`: the newline ends the list and the real bytes
behind it are the terminator. The price is the mirror row `echo A;;` + newline
+ `& b)`, which bash stops at rc 2 and fdshell answers through the plain `;;`
and the pattern-slot error — pinned as measured, not fixed.

Pins: `parse/word_quoted/tests.rs::operator_word_reads_the_gate_and_the_owners_set`, `parse/case_clause/terminator/tests.rs`, `tests/case.rs::the_semi_and_ampersand_clause_terminators_run_the_next_clause`, `tests/case.rs::the_glued_only_boundary_stays_as_measured`,
`parse/for_block/tests.rs::an_operator_word_in_the_word_list_is_a_parse_error, `parse/case_clause/tests.rs::an_operator_word_in_a_pattern_slot_reports_the_empty_pattern`, `tests/loops.rs::a_standalone_operator_word_in_a_for_word_list_is_a_parse_error`, `tests/loops.rs::the_parens_of_a_for_word_list_are_rejected` (renamed and flipped by task #470, which decided the parens it used to leave), `tests/case.rs::an_operator_word_in_the_pattern_list_is_a_parse_error`; the flipped fences `tests/cond_blocks.rs::for_list_with_and_is_a_parse_error`, `tests/block_redirect.rs::closer_shaped_words_stay_word_data` (`done|cat`: the `|` breaks the word, so it was never glued) and `tests/loops.rs::other_operator_words_in_a_for_word_list_stay_words` (the glued and quoted spellings that stay divergences); the gate's own LESSONS: "A separator-shaped word needs the span gate, because the scan-back breaks on the separator byte itself". Task **#559**'s gap run is pinned at its owner — `parse/semi/gap/tests.rs::the_byte_test_separates_the_semi_byte_from_the_newline` and `parse/semi/gap/tests.rs::the_gap_is_one_rule_read_from_both_ends` — with the word-form builders `parse/for_block/tests.rs::the_terminator_run_before_the_do_belongs_to_the_word_list`, `parse/for_block/tests.rs::the_gap_that_breaks_the_run_stays_a_parse_error_for_the_word_form` and `tests/loops.rs::a_terminator_run_before_the_word_for_body_matches_bash`.

## A text comparison in the recognition layer is the ONE quotedness gate's answer; the glue row, the payload row and the bare-operand arms are one rule at three granularities (task #530)

A rule that compares a **word's text** to a separator shape —
`word.eq_bytes(b";")`, `tokens[j].0 == word`, `rest.starts_with(b"|")` — has
already answered the quotedness question, and answered it wrong: POSIX §2.9.1
builds syntax out of **unquoted** bytes, so every site must supply the gate
rather than trust the text. The gate is the one
LESSONS: "A separator-shaped word needs the span gate, because the scan-back breaks on the separator byte itself"
names, and the three copies that read text now call it:

- **the glue row** — `parse/semi/closing/word.rs::glue_at` decided a split
`||`/`&&`
  pair's head/tail from the neighbours' **texts**, so a quote-protected `"|"`
word
  standing next to a real `|` read as a pair half; both comparisons go through
  `parse::Token::span_word` (`parse/token_word.rs`, text **and** span).
- **the payload rows** — `keywords::pair_payload` and
`keywords/position/payload.rs`
  read the payload behind a glued pair or pipeline byte from quote-removed
text, so
  `a"&&"if` scored a pair with payload `if` and `x"|"` took the pipeline-stage
row.
  The gate is an input now (`mask` / `op_quoted`) and it reads **the
operator's own
  bytes** — the pair's offset inside the word, byte 0 for the `|`-prefix rows
— so a
  word whose *payload* is quoted and whose operator is not keeps scoring (the
#413
  rule, LESSONS: "An operator word in a word slot is ONE predicate's answer; each position supplies only its owned set").
- **the bare-operand arms** — `scan/heredoc/op.rs::invalid_delimiter` gated
its `;`/`|`
  arms on a flag whose value each family chose, so the path families' `false`
made
  `echo x > ";"` a syntax error where bash writes the file `;`. The arms read
  `mask::quoted_at(mask, 0)`, exact for a word that **has** bytes, and the
empty arm
  keeps the raw-span flag as its own input (`empty_span_quoted`) because a
zero-byte
  quoted region has no mask bit; the path families pass `false` and keep their
  documented `> ""` answer.

A byte-level caller passes the neutral `&[]` and stays byte-identical: a short
or empty mask pads to *unquoted*, so the gate degrades to the text rule it
already implemented.

Measured against bash 5.3.9 (stdout, rc, files created): `> ";"`, `> ';'`, `>
\;`, `> "|z"`, `>> ";"`, `&> ";"`, `<> ";"`, `> "|"`, `> "&"`, `> \&` and
`> ";" ; echo after` are bash-equal now; `cat < ";"` is rc parity (both rc 1,
the message style differs); `> ""` and `> %v` keep their owners' answers. The
#474 shapes (`echo "|" | cat`, `echo "|" \| cat`, `echo "&&" && echo Y`,
`a"&&"if`, `x"|"`) are bash-equal **before and after** — what the gate moves
shows in-process, which is why the fence is a unit pin and the end-to-end rows
are parity pins.

Pins: `parse/semi/closing/tests.rs::a_quoted_operator_word_is_no_pair_half`
(runs red on the ungated glue rule),
`keywords/position/tests.rs::a_quoted_operator_word_starts_no_stage_and_no_pair`,
`keywords/pair/tests.rs::a_quoted_operator_byte_carries_no_pair`,
`scan/heredoc/op/tests.rs::invalid_delimiter_gates_operator_bytes_on_the_quote_mask`,
`parse/redirect/tests.rs::a_quoted_separator_operand_is_a_path_and_the_unquoted_one_is_not`,
`tests/redirect.rs::a_quoted_separator_operand_is_the_file_name`,
`tests/glued_pair.rs::a_quoted_separator_word_is_word_content_end_to_end`,
`tests/heredoc.rs::a_quoted_delimiter_may_be_a_separator_word` (flipped to
bash parity), `tests/redirect.rs::quoted_empty_target_stays_a_parse_error` and
`tests/redirect.rs::unquoted_operator_operands_stay_syntax_errors`. Every new
input is pinned on **both** answers at ≥2 families — a parameter that changes
nothing is an unkillable mutant.

## A brace-shaped here-doc delimiter word is structure at the brace rules (task #432)

A word that is **here-doc structure** — an operator's operand word (attached
`<<}` / `<<{`, bare `<< }` / `<< {`) and a word whose span starts inside a
terminator line — is never brace syntax. It stays a **token** (task #266: the
verbatim families measure their text slices by tokens), so the rule is a gate
on **scoring**, never on tokenizing, and never on the place transitions —
those apply to every word, scored or not
(LESSONS: "One clause rule, three scorers").

The rule lives at both granularities the brace machinery has, once each:

- **Byte scan** (`brace/block.rs`, shared by the definer and group spans): a
here-doc
  operator's word — the operator bytes **plus** its operand word — is one
unit,
  so no brace byte inside it moves the depth. The helper is
  `scan/heredoc/op/word.rs::word_with_operand_end` and it asks the owners
  (`span_operator`, `operator_delim`, `attached`, `lines::word_span`) instead
of
  re-deriving their quote/escape/`$( … )` decisions (LESSONS task #324). A
  **quoted** operand is handed back: the helper answers `None` and the scan's
own
  quote state owns it, because a quoted brace word is word data.
- **Token walk** (`parse/semi/closing`): a word at a here-doc-structure index
—
  the operator's delimiter word, or a word inside a `terminator_spans` span
(tabs
  included, so the `<<-` form is covered) — never scores. The set is built
once
  per walk from the two owners,
`parse/heredoc/operator.rs::delimiter_token_indices`
  and `scan::heredoc::terminator_spans` — exactly what `brace_expand/protect`
  protects, for the same reason.

Braces are gated by the place rule for ordinary words (**#189**), and the
detector of that rule is a **pair that differs only in the operand's shape**:
a `}`-shaped operand must not close the block, a `{`-shaped operand must not
open it, at both spellings. The definer and the group are the only builders
whose closer is a brace word, so they are the only builders the rule can reach
— which is why the definer **moved onto the shared walk** (its private
`rposition` search is gone; the walk is seeded with `Closer::Brace` and starts
just after the `{` word) instead of gating its own search.

The **keyword blocks need nothing**: their closers are gated keyword words, so
a brace-shaped delimiter word is an argument there —
`if cat <<}; then echo t; fi` + `}`, the `while` and `case` twins, and the
bare `if cat << }; …` twin are parity.

Pins:
`tests/heredoc.rs::a_brace_shaped_delimiter_word_of_a_function_body_is_structure`
and
`tests/heredoc.rs::a_brace_shaped_delimiter_word_of_a_group_body_is_structure`
(the matrices, every row bash parity; the `;`-terminated rows print through
the end-of-file claim in fdshell's wording);
`brace/tests.rs::a_glued_operator_word_moves_no_brace_depth`,
`brace/tests.rs::a_bare_operator_word_moves_no_brace_depth`,
`brace/tests.rs::a_quoted_operand_stays_with_the_quote_state`,
`parse/semi/closing/tests.rs::a_heredoc_structure_word_never_scores`. Two
existing pins moved here from the divergence lists they carried:
`tests/heredoc.rs::function_body_heredoc_shapes_that_stay_divergent` and
`tests/heredoc.rs::group_body_heredoc_divergences_keep_their_owners`.

## A mutation filter rooted at a module's `tests` excludes its submodules

The first `// mutants:` map for `parse/case_block.rs` anchored its nextest
filter at `test(/^parse::case_block::tests::/)`, so
`parse::case_block::literal::tests::*` never ran under the gate. That hid a
real miss: `tokens_to_case`'s empty-slot guard
(`closed.get(in_idx + 1..esac_idx)`) mutated to `in_idx - 1` scans the token
before `in`; `case x; in esac` (accepted because the case word is `;`-trimmed)
then sees a real `;` and reports the empty-clause error, but the filtered
suite was green. Broadening the filter to the module prefix
(`test(/^parse::case_block::/)`) ran 20 tests and killed the `-` twin;
`a_separator_before_in_is_trimmed_out_of_the_word_slot` pins the accepted trim
directly. The `*` twin (`in_idx * 1`) no longer sits in the registry:
re-running this map for task #569 caught it on the current tree, so its old
equivalence claim (the slot starts at the `in` keyword, never a `;` byte, so
the guard's answer cannot change) no longer holds. Rule: a per-file filter
must anchor at the module (or the crate), not at its `tests` submodule, or the
gate silently under-tests every nested test module.

## An error-mapping arm needs a test at the mapping boundary

`timeout`'s `validate_intercept` result is converted variant by variant
(`CmdError::CapturesNotSupported` → `TimeoutError::CapturesNotSupported`), but
the whole `timeout_cmd` suite tested only `parse`, so deleting the capture arm
was green until the gate's
`test(/^intercept::timeout_cmd::tests::/) | binary(timeout)` filter ran it.
The kill is direct: `captures_are_rejected_with_the_timeout_error` builds a
`CommandLine` with a `Capture` and calls `run_timeout`, so the mapping arm —
not just the validator underneath it — is observable. The sibling
`CmdError::Never => TimeoutError::Never` arm is the invariant fallback:
`command_word::expand` reaches `CmdError::Never` only through internal
`ForkCell` borrow or `ShortCStr` failures, and `timeout` calls it with no
outstanding borrow, so no script reaches the arm — but a unit row can: holding
an active shared borrow on the cell feeds the fallible producer, and
`a_held_shared_borrow_answers_the_never_arm` pins the arm's own mapping at the
boundary (rule 9's in-process probe, task #570; the registry record this entry
used to carry was retired by task #569 after re-running the file's map). Rule:
test the error conversion at the function that owns it, and allowlist only a
fallback whose producer is unreachable from that call path.

## bash's dup-word rule is not one rule: measure each spelling separately (task #461)

`>&word` and `<&word` look like one rule and are not. bash files the word only
for `>&` **without** an io-number (`>&x` creates the file `x`, rc 0); every
spelling with an io-number, and every `<&` spelling, answers
`ambiguous redirect` rc 1 naming the word and opens nothing (`2>&x`, `<&x`,
`3<&x`). Quoting the word is not an escape (`>&"x"` files `x`), a digit run
with any other text is not a number (`>&1x` files `1x`), and a word that needs
an expansion is decided **before** the expansion — the parse site reads the
literal word, which is why `>&$(echo 1)` files `1` where bash dups fd 1 (task
#370). The `%` namespace arm sits in front of both answers, so `>&%v` stays
fdshell's fd lookup where bash creates `%v`.

The reproduction: `bash -c` 5.3.9 against this tree's build,
**one scratch directory per row** — the io-number and the operator byte each
change the answer, so never generalise from one spelling, and a shared
directory hides the file a file-word row created behind the ambiguous row that
follows it. Pins:
`tests/redirect.rs::the_dup_word_files_only_without_an_io_number`, plus the
unit rows in `parse/redirect/attached/tests.rs` and
`parse/redirect/operand/tests.rs`.

The word-split family caveat stands: bash splits a word at an unquoted
operator byte and fdshell never does, so `>&>f`, `>&|f` and `>&-5` are syntax
errors or separate words in bash and **whole** words here — the pins encode
fdshell's own readings and name the divergence.

## A predicate whose only data is the domain type's state is a method; the orphan rule marks the border

`parse/word_quoted.rs` owned the span test `end - start > t.len()`; ten files
called it, and every argument but the span was `ShortCStr`'s, so STYLE §6.4
moved it to `ShortCStr::is_shorter_than_span`
(`unsafe/sys/src/shortcstr/len.rs`). The same move took the `as_bytes()` byte
helpers `get_byte`/`first_byte` (`access.rs`), replacing two local copies used
from four files each; the documented `BadState` answer is `None`. The parse
module keeps the span reading as "quotes or escapes" and the gates combining
the test with a `Token`. Mirror case: `extend_from_slice_fallback(this,
bytes)`, first argument named `this`, became a method beside the `push` family
it serves.

Same mechanism on the read side: seven `child/` builtins each carried a
byte-identical `resolve(var: &ShortCStr, state: &ShellState)` whose body was a
lookup in `ShellState`'s own `fds` table, so the getter became
`ShellState::fd_var(&self, name) -> Option<&FdVar>` in `state/fds.rs` — the
read half of `set_fd_var`, kept in the `FdVar`-owning family. The error
mapping stays with the caller (STYLE §4): each site maps `None` itself.
Operators follow the state too: `ShellState::option_on(bit)` answers for the
`options` field thirteen files copy-pasted as `options & FLAG != 0`, and
`strict()` delegates.

What cannot cross stays free; each family's reason is in its own module doc —
four answers, because that is what the code does.
**What reads only the domain type's own fields goes onto the type:**
`parse/token_word.rs` carries the seven methods `span_word`, `is_semi`,
`is_list_terminator`, `separator_data`, `is_operator`, `glued`,
`take_open_paren`.
**What reads the raw script text `line` — through `quoted_word`, `pipe_token_span` or the byte scanners — stays free:**
the `parse/word_quoted.rs` family (`keyword_word`, `gated_word`,
`operator_word`, `is_the_word`) and its neighbours `parse/block_tail/word.rs`,
`parse/semi/preceded.rs::semi_byte` and `parse/function_block.rs::is_definer`.
**What the orphan rule blocks stays free for that reason alone:** the
`&ScriptText` family `parse/cond_bodies.rs` and the `&ShortCStr`/`&[MaskBit]`
family `parse/redirect.rs` — no `impl ScriptText` or `impl ShortCStr` here may
take a parse-layer type; and the four `last_status_code` copies over
`ForkCell<ShellState>` (`child/intercepted.rs`, `child/user_function.rs`,
`pipeline/child/block.rs`, `run/async_job.rs`) — the `impl` belongs to sys,
which cannot name `ShellState`, and the copies share only one field read.
**What answers about another module's own data** (a `Term`, a `CommandLine`,
the operator parse's offset) **or serves exactly one caller** stays free for
that reason: `parse/semi/preceded.rs`, `parse/block_tail.rs`,
`parse/command/collect_tail.rs`, `child/printf/spec_helper.rs`, and the
two-copy families whose each copy has a single caller, `swap_positional`
(`function_call.rs`, `intercept/source.rs`) and `write_trace`
(`child/explain.rs`, `child/fdexplain.rs`).
**And a method that returns another owner's type or calls that owner's private helper keeps its `impl Token` block in that owner's module**
— `parse/redirect/path_word.rs`, `parse/redirect/attached.rs`,
`parse/array_literal/words.rs` — the shape `ShortCStr` already uses inside its
own family.

Pins: `tests/shortcstr.rs::span_longer_than_the_string`. The sys crate's own
test binary is the only scope the gate gives a sys file, so the rows live
there, one per mutation of `end - start > self.len()`: equal span and text, a
longer span, a non-zero `start` so `-` → `+` changes the answer, and a
quotient short enough that `-` → `/` changes it too; plus the byte-accessor
rows — `get_byte` in-range and past-the-end, `first_byte` non-empty and empty,
and `BadState` answering `None` for both. Getter pins: two rows in
`state/fds/tests.rs`, one per answer — a name nothing holds answers `None`, a
`set_fd_var`-ed name answers `Some` with its fd; `option_on` pins: two rows in
`state/options/tests.rs`, one per answer — flag set alone `true`, flag off
with another bit set `false`.

## A probe only counts if the mutation landed and the filter is the map's filter

Hand-fed mutation probes during task #549's gate lied twice. A `sed` whose
pattern doesn't exist rewrites nothing, and the "green under the mutant"
reading that proves equivalence (CATCHING_MUTANTS rule 1) then just reports
the clean tree; and a probe run with a narrower filter than the file's
`// mutants:` map answers a different question — the map's binaries are where
several kills live. Both checks are cheap: `diff` the file against the
pre-mutation backup before trusting a probe, and run the probe with the map's
own `-E` filter, binaries included. The tool's verdict is the only
authoritative one; when a hand probe disagrees with a gate run, the probe is
wrong.

Pins: this is process, not behavior — the first probe written for
`parse/wait_block/gate.rs` (rule 19's one-row-per-operand test
`each_gate_operand_decides_once_on_its_own`) survives every mutant it should
kill in the hand loop yet kills them all under the tool.

## A mass rename of a domain type is a gate task, not a diff

The recipe that made an 84-file rename plus a 52-file method move mechanical:
keep the re-export (`pub(crate) use token_word::Token;` in
`safe/fdshell/src/parse.rs`) so every `use` site stays put; give the type a
**new** sibling file (STYLE §2.9) and leave the old file's name alone when the
docs' citations bind to it — `parse/token.rs` keeps the tokenizer precisely
because entries cite
`parse/token/tests.rs::empty_quote_pairs_record_their_closing_index`. Three
mechanical shapes carry the whole rename: construction sites, whole-shape
destructurings, and positional reads.

The cost a plan under-assumes: a rename makes previously-ungated files
**gateable**. The first changed-file gate run over the freshly-mapped files
surfaced 35 missed mutants — 28 closed by one row per decision, 7 recorded as
provably equivalent — so a mass rename must budget the mutation gate
**inside** itself and expect test churn wherever its plan says "pure rename".
Pins: the seven #549 records in `tools/mutants_allowlist.toml` (their proofs
are this paragraph's evidence), and the re-export line above, which is the
first paragraph's.

## The doc pointer is a dependency the health tool cannot gate

`python3 tools/lessons_check.py --check` exits 1 on a cited heading that
matches no heading, on a `*.rs` **path** that resolves to no file in the tree,
and — since task **#483** — on a `<file>.rs::ident` reference inside a `*.rs`
comment whose ident is gone (a source comment is exact-or-wrong). In this
file's own prose the ident rows stay **report-only**. So `--check` stayed green
through all of #549 and #550 while seven prose pointers in this file named
functions that no longer lived in the files they named; only the two that also
named a *test* surfaced as report rows, because a test name is unique enough to
be noticed missing.

Rule: a move/rename task lists the doc pointers it strands, or schedules the
reconciliation as a sibling task — epic #547 did exactly that, and this
entry's task is that schedule. "The gate is green" is not evidence the docs
are. Pins: the two report rows this task closed,
`parse/token_word/tests.rs::span_word_gates_every_separator_spelling` and
`parse/token_word/tests.rs::take_open_paren_answers_with_the_exact_shifted_tuple`
— both resolve to a real file **and** a real ident, which is the whole point:
a pointer the checker cannot resolve is invisible to it.

## A word-slot operator rule sees the tokenizer's word granularity, not the bytes

At a **word slot** (POSIX 2.9.4.3's `case WORD in`, POSIX 2.9.1's `for` word
list) the reject rule runs on the tokenizer's granularity, and that is exactly
enough: a `(` at a word **start** is the word's first byte (word-opening
`(`abc`), a bare `)` arrives as its own separator token, and both land inside the rule. The two signals of the word-opening reading are the same ones `take_open_paren`/`opens_groups` read — the mask bit of byte 0 plus the leading byte — and the predicate's only data is the token's own state, so it is a method (see LESSONS: "A predicate whose only data is the domain type's state is a method; the orphan rule marks the border"). A `(` **inside** a word stays word data where bash rejects it (accepted divergence, pinned as measured); escape spellings never fire because the pair keeps the backslash as the leading byte, so a per-byte "word contains an unquoted `(`" scan is the wrong shape — it would over-reject the escaped `\(` the span-gate family keeps out of text tests (see LESSONS: "A separator-shaped word needs the span gate, because the scan-back breaks on the separator byte itself"). Each side of the rule's `||` must carry the verdict on its own (CATCHING_MUTANTS rule 8): the word-opening row `(abc` never reaches the ONE set, the predicate- only row `a
) b` never opens with `(`.

Pins:
`parse/token_word/tests.rs::opens_with_open_paren_reads_the_two_signals`,
`parse/word_quoted/tests.rs::slot_rejects_pins_both_sides_of_the_or`,
`parse/case_block/tests.rs::the_word_slot_rejects_the_operators_bash_rejects`,
`parse/for_block/tests.rs::a_quoted_ampersand_in_the_word_list_stays_a_word`,
`tests/case.rs::a_paren_in_the_case_word_slot_is_rejected`,
`tests/loops.rs::the_parens_of_a_for_word_list_are_rejected`.

## A pre-parse rewriter runs per statement, so a mid-run option toggle moves the later statements (task #471)

**Rule:** alias expansion is **mode-independent** in fdshell — REPL, `-c` and
a script file alike — because the rewriter sits inside the per-statement run
(`run.rs`'s `run_one`, reached one statement at a time from
`script.rs`/`cond.rs`) and reads the **live** `ShellState`. So an option
written as an *earlier* statement decides what a *later* statement's rewriter
sees: `alias e=echo; shopt -u expand_aliases; e hi` does not expand (the
resolve layer's error naming `e`, rc 1) while
`shopt -u expand_aliases; alias e=echo; shopt -s expand_aliases; e hi` does.
bash parses the **whole** `-c` input before running anything and substitutes
aliases only in the interactive shell — non-interactively it needs `shopt -s
expand_aliases`, and that row therefore stays unexpanded — so each row of the
measured table is an accepted divergence, pinned at fdshell's value with
bash's in the assertion message: `alias e=echo; e hi` prints `hi` at rc 0
where bash gives rc 127 `e: command not found`; `alias x=true; x; echo rc=$?`
prints `rc=0` against bash's `rc=127`; `alias ls=x; ls` names `x` at rc 1
where bash runs the real `ls`; `alias e=echo; case abc in (a*) e m;; esac`
prints `m` at rc 0 where bash gives rc 127 — the row #334 exposed by making
that arm reachable (its `(`-strip pins stay in `tests/case.rs`, which never
aliases a word, so the two suites do not overlap). `options::DEFAULTS` already
ships `expand_aliases` on for every mode and its own doc comment names bash's
interactive-only rule, and the sibling rewriter (`brace_expand`) runs in every
mode for the same reason, so the decision is to keep the mode-independent rule
with the `shopt` toggle as the user's control; making the default
mode-dependent is a behavior migration (DEFAULTS → 0, an interactive seed in
`repl/run.rs`, ~20 flipped pins, pty tests) this task does not own.

Not the same mechanism as
LESSONS: "A pre-parse text rewrite is re-tokenized: generated `#`/keyword bytes are re-recognized"
— that entry is about what the tokenizer re-recognizes in rewritten bytes;
this one is about *when* the rewrite runs relative to the statements that set
its options.

Pins:
`tests/alias.rs::expansion_is_not_gated_to_interactive_accepted_divergences`,
`tests/alias.rs::a_mid_script_shopt_enable_takes_effect_on_later_statements`,
`tests/alias.rs::expand_aliases_gate_disables_expansion`,
`tests/shopt.rs::expand_aliases_on_by_default`, plus the README "Aliases"
paragraph.

## POSIX `umask` mandates no output for a mode operand: bash's `-p` prints only for the no-operand report, and fdshell follows bash's `-S`

POSIX `umask` (XCU 2.95) lists `-S` as its only option and says
"If a mask operand is specified, there shall be no output written to standard output."
The `-p` bash 5.3.9 implements (measured) is the historical/BSD option, and it
prints the `umask MODE` form **only for the no-operand report**; with a mode
it applies silently. fdshell matches the measured bash column (task #472):
`-p` is accepted before the operand and may repeat (XBD Utility Syntax
Guidelines), and a `-p` after an operand **is** that second operand. The
single-operand rejection is kept as the keyword's own documented decision
(bash ignores extras at rc 0; POSIX defines one `mode` operand, so extras are
undefined; the report catches the typo `umask 022 077`), and the `0o` octal
prefix stays an fdshell extension (bash answers `octal number out of range`).
The report's trailing newline is script-visible and pinned in exact bytes:
`safe/fdshell/tests/umask.rs` and the quotes-family rows
`safe/fdshell/tests/quotes.rs::a_quoted_umask_applies_the_mask`.

The symbolic half is bash's `umask.def` rule, not chmod's (task #554): the
mode is applied to the **complement** of the mask — `bits` starts at `!mask &
0777`, each clause moves it, and the result is complemented back — so a
symbolic mode can only be evaluated where the live mask is, never in the
parser. Inside it: a copy spec (a `u`/`g`/`o` letter in the action run)
**replaces** the permissions the run had accumulated, and it and `X` read the
**initial** allowed bits, not the bits an earlier clause moved — that is why
`u=Xg` and `u=gX` answer differently and why a later copy erases an earlier
`X`. `s` and `t` add only bits above `0777`, which `perm &= who` erases:
accepted, doing nothing. The operator is mandatory at the start of a clause
and after a comma (bash's `%c` of the end of the word prints as the empty
character, and fdshell's operator error names the same empty name), and any
letter the action run does not know is the character error — bash's rc 1 for
both, fdshell's parse error at rc 1.

`-S` prints after a mode operand too — bash prints, POSIX wants silence, and
fdshell follows bash (recorded in `POSIX_COMPATIBILITY.md`); `-p`'s reusable
prefix stays on the no-operand line only. Options cluster and repeat (`-pS`,
`-SS`) and a lone `--` ends them, which is bash's `internal_getopt`; a lone
`-` is an **operand** — its operator is that `-`, so it is a no-op. Pins:
`parse/umask_mode/symbolic/tests.rs` (the bash-measured apply and `-S` tables)
and the rows in `safe/fdshell/tests/umask.rs`.

## The `builtin`/`command` prefix is a lookup-layer rule: it reaches name lookups, not parse-level keywords (task #473)

**Rule:** the prefix is decided at the **lookup layer**
(`safe/fdshell/src/parse/command.rs`): word 0 after the `NAME=value` prefix is
`builtin`/`command`, and the word behind it goes to the name lookups — the
`safe/builtins/` table, `safe/fdshell/src/parse/builtin.rs::is_builtin`, and
the in-process intercept table (`safe/fdshell/src/intercept/dispatch.rs`);
`command NAME` falls through to the `PATH` search for a name no table has and
`builtin NAME` answers `is not a shell builtin`. A word that lives
**only in the parser** — `umask`, `unset`, `break`, `continue`, `return`,
recognized as the statement's word 0 by `safe/fdshell/src/parse/detect.rs` and
`safe/fdshell/src/parse/detect_keyword.rs` — has no entry to reach, so both
prefixes answer the lookup failure at rc 1 while bash reaches its builtin
(`umask` prints the mask and `unset x` clears the variable at rc 0,
`break`/`continue` warn at rc 0, `return` warns at rc 2 — bash 5.3.9,
measured). The same rule decides the rest of the class, so it reads as one
rule: **accepted** on the in-process commands whose semantics the prefix can
carry — `wait`, `local`, `times`, `export_fd`, `let`
(`safe/fdshell/src/intercept/validation.rs::validate_intercept_no_builtin`,
capture check only) plus `shift`, `become`, `exec`, `colon`, which carry no
prefix check at all — and **reported** as `prefix is not supported` on the
ones whose shell state the prefix cannot honor (`check_builtin_not_supported`
via `validate_intercept`).

Why no builtin can take the five words over, which is what keeps the rows
pinned at fdshell's values: a builtin's argv is the **expansion** surface
(`%f` → the fd's number), so `unset %name` would stop closing the descriptor
its keyword parse path closes; `break`, `continue`, `return` are in-process
control signals (`safe/fdshell/src/loop_control.rs`) and a pipeline stage's
forked child cannot raise one to its parent (task #381); and a builtin of only
the quoted spelling would leave two implementations of one rule, so quoting
would change what a command means — the layer rule this entry extends,

LESSONS: "A keyword that doubles as a builtin needs the *same* disambiguation at every byte-scanning layer"

Pins:
`safe/fdshell/tests/command.rs::prefix_reaches_name_lookups_not_parse_keywords`
(the ten rows of both prefixes, plus one reaches-half row so a flip on the
lookup side fails),
`safe/fdshell/tests/command.rs::a_prefix_row_loses_the_state_change` and
`safe/fdshell/tests/command.rs::a_prefix_row_raises_no_loop_control` — the
cost, bash's column in each comment — and the quoting side
`safe/fdshell/tests/quotes.rs::the_five_names_have_no_builtins_pinned`; the
accepted/reported half of the rule stays pinned by
`safe/fdshell/tests/command.rs::command_prefix_rejected_on_intercepts`,
`safe/fdshell/tests/set_opts.rs::cluster_error_reports_before_the_builtin_keyword_check`,
`safe/fdshell/tests/timeout.rs::builtin_prefix_on_timeout_prints_the_message_twice`
and the `echo a | command cd sub` row of `safe/fdshell/tests/pipeline.rs`.

## The noclobber refusal is bash's own stat gate, not kernel leniency (task #480)

**Rule:** bash's `noclobber_open` (`redir.c`) **stats** the target before it
opens: a regular file is the refusal; nothing there opens as an
**exclusive create** (the create stays atomic, and a create that fails with
another errno reports its own errno); an existing non-regular target opens
with the direction's flags and `O_EXCL` off. The kernel is **not** lenient —
`O_WRONLY|O_CREAT|O_EXCL|O_TRUNC` answers `EEXIST` for a FIFO, a character
device and a pipe reached through `/proc/self/fd/1` alike (measured with
Python and bash 5.3.9) — so an errno-based rule cannot express bash's rows and
fdshell must classify the target itself: the shared decision in
`redirect/open/noclobber.rs` feeds both routes (the process-CWD path and the
strict/`openat2` route), each with its own anchor (`stat` on the path, `statx`
through the pinned `%CWD` fd — both follow symlinks, like bash). A divergence
doc that attributes behaviour to the kernel must itself be measured: this
entry's doc line said "Linux ignores `O_EXCL` for a non-regular file", which
was wrong, and it had pinned fdshell's refusal where bash opens — the
mechanism decides the implementation (task #480 flipped the row to parity).

The harness-coupling half: a **unit** test must not assert on the type of the
harness's fd 1 — it must own the fd it redirects to. nextest's fd 1 is a pipe,
so the magic-word row backed by it flipped the moment the gate matched bash;
that row now opens a regular file in its scratch dir and spells its word
`/dev/fd/<n>`, and the pipe row builds its own `pipe2`.

Pins: `redirect/open/noclobber/tests.rs` (the pure-decision arms),
`redirect/open/tests.rs` (the both-route matrix and the re-backed magic row),
and `safe/fdshell/tests/redirect.rs`
(`set_c_on_a_pipe_backed_magic_target_writes_through`,
`set_c_on_a_character_device_target_opens_it`,
`set_c_on_a_directory_target_reports_the_errno`,
`set_c_on_a_symlink_to_a_regular_file_refuses` — bash columns measured; the
FIFO row stays documented only, its open blocks without a reader).

## A test that measures wall-clock under load cannot pin the number (task #484)

**Rule:** a number a test *measures off a clock* is pinnable at a
**bounded upper limit**, never at an exact value; exact pins are only
deterministic for quantities that cannot drift — CPU-time deltas around a null
statement, counters, structure. Scheduler delay rides into a `clock_gettime`
delta under concurrent-load pressure, and a suite run under load is exactly
that: a bare `time` printed `real 0m0.006s` and `0m0.001s` across 4-concurrent
full-suite runs, where the row's exact-zero assertion had nothing left to
grip.

Why the CPU half of the *same* report stays exact: `getrusage` charges only
CPU actually consumed, and the null statement between the two marks consumes
none — time spent descheduled is not CPU time — so the delta is structurally
zero and load-independent. The two halves of one report are asserted
differently because they are measured differently: `real` is a clock delta,
`user`/`sys` are a CPU delta. One bound plus two exact pins are deterministic;
three exact pins are not.

Pins: `safe/fdshell/tests/time.rs::bare_time_reports_zeros` — the converted
row (rc 0, three fields named in order, bounded `real`, exact CPU zeros). The
sibling proof at scale is
`tests/time.rs::quiet_statement_after_child_cpu_reports_zero_cpu`: it already
pairs `real < 0.10` with exact `"0.00"` CPU pins, and it survived the
campaigns that killed the exact-`real` row.

Detector: the load loop — full nextest runs under concurrent full-suite load
(the #340/#254 harness shape), per-run logs kept so a failing row can be
classified; it is also the acceptance bar, because a quiet solo run never
shows the drift. Cross-ref: LESSONS: "A mutant" — a flaky row fakes a mutant
kill at scale, so a load-flaky row is fixed before any sweep's verdict on its
file is trusted.

- **A value reported in whole milliseconds answers `0` for a sub-millisecond
  run, so a lower bound is pinnable only well above that floor and the
assertion
  stays a window, never a number** (task #654). "Bigger than before" is
  therefore only pinnable across a syscall that blocks; the shipped window
  bounds a `sleep 0.2` at ≥ 100 ms (100× the floor) and < 2000 ms (10× the
  sleep). Exact-value pins live in-process as data
  (`safe/fdshell/src/cmd_duration/tests.rs::the_answer_is_a_plain_decimal`
  pins the `0` answer itself); the window rows are
  `safe/fdshell/tests/cmd_duration.rs`.

- A measurement record pins the way a test does:
**a delta between two harness runs**,
  medians over runs with the spread, on a named machine, date and harness size
  (task #657). The mechanism is the harness's own fixed cost — pty
  setup plus process startup, ≈270 ms per run here — sitting *above* the
quantity
  being recorded (≈4–15 µs per prompt), so a 201-prompt absolute is ~99%
harness and
  only a difference of two runs on the same harness cancels it. The difference
is
  not scale-free either: the fork-per-prompt cost measured ≈0.85 ms at 201
prompts is
  ≈1.8 ms at 1000–2000, so the record states its harness size or the number
cannot
  be re-read. Pins: the measured-cost paragraph under the prompt section in
  `README.md` (measured on this host), with the per-run tables in task
  #657's attachments; the reproduced blocks are the proof, not any single run.


## A separator the splitter erases: the parse layer never sees a line-leading `;`

The segment splitter drops the empty run before a separator token
(`segment.rs`, `if !part.is_empty()`), and `parse/semi/trim` trims bracketing
`;`s off bodies — so a statement whose line **opens** on a separator is a fact
only the segment scan can see, and the rule lives in the preflight-marker
family (`Segment::LeadingSeparator`, marked at a scan unit's head: top-level
scan units are physical lines). bash 5.3.9 rejects every member of the family
with rc 2 (measured table in the task); the house convention is fdshell's own
message at rc 1 (task #367's pre-pass shape — the report rides **first**,
because bash names the leftmost token — the order is pinned by
`; echo a ;& echo b`). The message reuses
`ParseError::ExpectedCommandBeforeOp` naming the token (the #406 family — its
column-1 gate is this rule's cond-list twin; STYLE §4.7). Three gates keep it
narrow: byte-gated on the real `;` (the newline's `;` and end of input keep
their measured leniency — `echo a` + blank line + `b` is parity, and the
`;\n;` spellings arrive at the top level as one ScriptText, so their `;` is
mid-scan: measured divergences, the `&` owners' deferral precedent of
#326/#468 — cross-ref
LESSONS: "A word-0 redirection operator is a **three-layer** rule", and the
`;\n;` delegation entry above, whose reader must-not-fire pins across newlines
stay true at both granularities); empty-run-gated at the scan-unit head
(`x ; y`, `x;`, the `;;` pair's own single mark — `;; x`, `x ;; y` — stay
their owners'); and `!in_block`-gated (task #300's parse trim leniency —
`{ ; x; }`, `then\n; x`, `do ; x` — "stay as they are";
`if :; then\n; echo hi\nfi` is pinned rc 0 naming the gate). The #492 join
rule and the split.rs `peek` comment
("the `;` line is fdshell's accepted divergence") describe where the rule does
**not** reach.

Pins:
`segment/tests.rs::the_line_leading_mark_fires_at_the_scan_unit_head_only`
(both sides of every gate, each gate killed), the flip rows and new pins in
`tests/semi_semi.rs::the_measured_families_stay_measured` (lone `;`, `x\n; y`,
`# c\n; x`, the order row, `; >f`, the rc-0 gate pin),
`tests/heredoc.rs::heredoc_after_semicolon_with_no_command_word_reports_the_separator`
+ its `cat`/`> f` twins,
`tests/pattern.rs::unset_parameter_expands_to_empty_with_a_pattern` (surfaced
pin: an empty def makes the helper's script open on the `;`), and the
unchanged `segment/bg/tests.rs` scan pins (`&\n;` stays a whole-string
divergence — `newline_ends_the_peek`).

## A condition runs every command and gates on the last (task #557, closing task #498)

`if true; false; then echo y; fi` prints nothing and
`if false; true; then echo y; fi` prints `y` — bash's answers, and fdshell
gives them now. Task #498 had accepted the first-command answer as the
condition granularity's, because a condition was never re-scanned and a
run-layer split "would need a second split-time validator"; the reversal
honours that refusal — the validator is the **one** shared scanner
(`crate::segment::scan_segments`), and `cond/units.rs` only dispatches the
units the scan produced, so the "no scan-side twin" rule stands. Two rules
survived the move. The parse-error pre-passes stay the entry's, run over the
**whole** text before anything runs, because bash parses the whole input
before running anything — the pinned rows of #367/#406 were measured on them
and the units dispatcher invents no error paths. And the plain-`&` flag rides
on the **last** unit only: a plain `&` ends the statement before it (task
#326), and a condition slice carries no `&` byte (task #356), so the flag is
the parse layer's, handed to the entry as an argument. A text that yields one
unit — every top-level statement and every condition whose separators are all
data — runs the operator walk (now `run_list`) byte-identical to the pre-#557
entry. Loop control raised by **any** unit leaves the condition at once, and
the last unit's status is what the state carries to the test: no bookkeeping.
**Body accounting is one cursor over one list.** A unit's bodies are the ones
the scan assigned it, else its share of the caller's list — and the two are
the **same** bodies: the caller's list is the global per-line order ("A
heredoc body is a property of the logical line, not of a contiguous span"),
and a scan of a text that spans physical lines hands the same body to the unit
whose region sits in it. So a unit served from the scan must consume its share
of the list: in a text that mixes a region inside it with a region travelling
in the list, serving the scan's copy without advancing the cursor hands the
first body to the second unit too. Pins: `cond/units/tests.rs` (the split
shapes, the per-unit body allocation — including the mix of the two sources —
the flag on the last unit only, the immediate control exit) and
`tests/cond_blocks.rs::the_condition_runs_every_command_and_gates_on_the_last`
(this task's table and the flipped #498 family, at bash's measured values; the
file shape that mixes the sources is pinned at fdshell's value and names
bash's, because the parse layer hands the condition only the first logical
line's region — that half is the parse layer's rule, not the split's).

## An export dup is only ever created in a forked child (task #503)

`%name` renders the fd variable's **own** number in the process that owns the
fd table; the `dup` into `ExportedFd` belongs to the after-`fork`, pre-`exec`
window (STYLE §5.6). The guard is process identity: `state.shell_pid` is the
startup `getpid()` (`$$`, `state/ctor.rs`), so it equals `getpid()` exactly in
the process that built the state — the shell — and a `fork()`ed child takes
the `dup` branch. POSIX_COMPATIBILITY.md's `%`-namespace row already
documented the answer ("`%name`
expands to the number of the descriptor bound to `name`"); the code matches it
now.

Populating the export cache **in the shell** was the bug. `dup` does not
inherit `FD_CLOEXEC`, so a parent-side dup was CLOEXEC-clear — exactly what
`ExportedFd` means — and every later `exec` inherited it, so an unrelated
subprocess gained read/write access to a shell-private pipe (captured output,
SCM_RIGHTS traffic). Nothing closed the dup either: the per-call cache's drop
does not close an `ExportedFd`, so each evaluation leaked one descriptor,
unbounded toward `EMFILE` (4000 assignments drove the numbers from 4 to 4005),
and two evaluations of one word rendered different text — `a="x %rd"` then
`b="x %rd"` answered `x 4` and `x 6`. Every parent-side surface leaked:
assignments, `for`/`case` words, `set --`, heredoc bodies, here-strings,
function `local`, `eval`, `source`, word 0 and the word-list paths. The forked
paths (`builtin`-call args with a redirection, `$(…)` args) are the design and
are unchanged.

Two consequences are user-visible. A rendered number now names the fd
**variable's** descriptor, so `unset %name` invalidates a number printed
earlier — the leak used to keep it alive. And `exec`/`become` replace the
shell **without** a fork, so they hand over no descriptor: the word they carry
is the variable's own number, that descriptor is CLOEXEC, and the exec'd image
keeps nothing (the pre-fix child gained `4 -> pipe:[…]`); README
"Passing file descriptors to a subprocess" states the window rule.

Pins:
`substitute/tests.rs::the_shell_process_renders_the_fd_variable_s_own_number`,
`substitute/tests.rs::two_evaluations_of_one_percent_word_agree`,
`substitute/tests.rs::in_a_forked_child_the_name_still_names_a_dup` (both
sides of the guard — a test process is un-forked so it takes the shell-side
branch, hence that pin builds its state in the parent and asserts in the
child), `tests/run.rs::a_shell_side_percent_evaluation_opens_no_descriptor`,
`tests/pipeline.rs::a_shell_side_fd_evaluation_is_not_inherited_by_an_exec`
(compare fd-number listings, not inode numbers), and
`tests/fddup.rs::exec_hands_over_no_descriptor_for_a_shell_side_fd_number`,
and
`safe/fdshell/tests/fdcontract.rs::a_number_rendered_in_the_shell_is_only_a_number_to_the_child`
(the receiver's answer for both shapes; note that the assignment surface
renders the fork window's number, and that two variables' renders can
**coincide** — measured — so a number carries no identity, only the object it
names does).

## A listing reads the store that owns the value; a sync mirror must not resurrect a name (task #511)

`set`'s variable listing reads `state.strings` then `state.exports` — the
stores that **own** the values — and a name absent from both is not listed, as
bash lists only bound names (measured 5.3.9: `unset IFS; set` prints no `IFS=`
row). `state.ifs` is the **split-set field**, kept in sync by `set_var`
(`state/setters/vars.rs`) so field splitting keeps the default set after
`unset IFS`; it is one mechanism's state, not a store entry, and must not feed
a name-answering surface (listing, expansion, child environment) on its own.
Cross-ref LESSONS: "Scoped `NAME=value cmd` assigns must apply" and
LESSONS: "A save/restore frame must carry `strings`, `exports` and `IFS` together".

Before task #388's startup seed, `IFS` had no store entry, so
`set_list/vars.rs` had an injection: push the name when no store lists it and
print it from the field. The seed made that injection reachable **only** at
the unbound state — where it answered the other way than bash — while the
startup row stayed the accepted formatting divergence (bash `IFS=$' \t\n'`,
fdshell the raw bytes). Deleting the injection and the value special-case
gives bash's answer on both rows: while the name is bound, `set_var`, the
prefix restore and the local frame keep stores and field identical, and
`unset_var` removes the name from **every** store, so nothing is left to list.

Pins: `tests/set_cmd.rs::set_lists_ifs_exactly_once` (bound → once, unbound →
zero) with the file's exact-output rows (sorted order, exports, dedup); the
field's own meaning after `unset IFS` stays pinned by
`tests/unset.rs::unset_ifs_restores_the_default_split_set` and
`tests/ifs_startup.rs::unset_ifs_still_unbinds_the_name` — splitting still
uses the default, only the **name** is gone.

## The block-depth scan closes a `'…'` span at its closing quote (task #519)
`comment/depth_delta.rs`'s `'` arm is symmetric with its `"` arm and with
`ScanState::advance`: the closing byte toggles the span shut, the completed
quoted word splits, is scored `0` by the word gate, and leaves the place an
ordinary word leaves. The old asymmetry (a `bare` gate so the closing `'`
never matched its arm and the span kept the rest of the run) leaned on
"a run's tail is data" — which holds only **outside** a word list. Inside one,
task #273's rule keeps command position alive (the `in` row puts the rest of
the list in `Place::Pattern`, and the block's own closer scores there), so a
quoted word must stay word data and put a closer written behind it in argument
position: bash takes `case 'x' in esac` at rc 0, and fdshell reported a
missing `esac` until this task.

Pins:
`tests/case.rs::a_single_quoted_case_word_or_pattern_word_keeps_the_block_closed`
(word slot, pattern slot, empty quote pairs, and the body-carrying controls,
with bash 5.3.9's measured values); the three closing-byte rows of
`comment/tests.rs::a_quoted_run_exits_its_scope_at_the_closer_byte` (all three
quote kinds exit their scope at the first byte, `-1`); the four blast-limit
rows added to `tests/block_closers.rs::the_rc_1_family_stays_a_parse_error` (a
quoted body word keeps the closer an argument, both quote kinds — the rc-1-vs-
bash-2 family unchanged).

## The block scan's run splits its words on a space or a tab (task #520)

`comment/depth_delta.rs`'s word unit is the tokenizer's whitespace
**minus the run-boundary bytes**: a space and a tab. A `;` or a newline is
exactly where `scan_block` breaks a run, so neither can sit inside one, and
neither shared predicate can be reused at this arm: `bytes::word_break`'s
metacharacters (`; | & < > ( )`) are run *content* — the glued cond pair of
task #236, the glued closer operand of task #413, the clause `)` of tasks
#396/#421 — and `scan::advance::is_word_break`'s wider whitespace is bash's,
which refuses a `\v`/`\f`/`\r` break here. Three word-break sets, three
owners; the arm names its two bytes. The set matters because one word yields
**one** score and only `word_step` moves `place`
(LESSONS: "A run scanner's quote/backtick"), so a shape that needs two words —
`in` opening the `case` word list, then the closer scoring behind it — is
unreachable until the run splits.

Kill rows are the **single-byte** rows, one per side of the arm
(CATCHING_MUTANTS rules 3/8): a byte can be only one of the two comparisons,
so the `||`→`&&` mutant splits nothing at all and dies on both, while each
inverted comparison fails its own byte's row. The `<VT>` row is a control, not
a kill row — no mutation of this arm turns it into a word break — so it is the
row that breaks if someone "simplifies" the arm to a shared whitespace
predicate. Pins:
`comment/tests.rs::the_run_splits_its_words_on_a_space_or_a_tab` (tab row
closed, space row closed, `<VT>` row not closed; each of the three kills all
three mutants, measured by hand) and
`tests/case.rs::the_tab_spelling_of_the_empty_clause_list_is_the_space_one`
(every tab spelling of the empty clause list equals its space spelling at
bash's rc 0; the `\v`/`\f`/`\r` and closer-behind-an-argument rows stay at
their measured rc 1, and the other blocks' tab-before-closer rows stay as
their own owners pinned them).

## An operator word is a word: expand it; the outer `${…}` owns the mask (task #561)

The `word` of a colon operator (`:-`, `:=`, `:+`, `:?`) is a **word**, so it
runs the ordinary word pipeline (`substitute_arg_marked`) before the arm uses
it: tilde, `$name`, `$(…)`, `$((…))`, backticks, escape folding, quote
removal. The word's own mask governs only its own expansion, and the sub-mask
is **discarded** on the way out: the caller pads the whole `${…}` result with
the outer trigger byte's bit, exactly as it does for any other expansion. That
is why an unquoted `${u:="a b"}` splits into two fields and `${u:="*"}` globs
even though the word quoted its own content, while the fully quoted reference
keeps one field. `:=` stores the **expanded** scalar (space-joining `$@`,
first-`IFS` joining `$*`); `:?` expands its message word **unquoted** even
inside a quoted reference, and its message joins space on both spellings
whatever the `IFS` is. The absent-word test is `literal.is_empty() &&
!spans.contains(&start)`: a zero-byte quote span is a word that is present and
empty, and it is the only thing that says so — the parser strips the pair, so
no mask bit survives (the spans are rebased to the word's byte range and a
span at the word's start or end is what the tilde gate reads). Guard a word
that an unclosed `$(…)` or backtick cuts in half: the guard is the **direct-
feed** contract — since task #174 the body scanner reads nested regions whole
and reports an unclosed region itself (printing it verbatim), so only a
fragment fed straight to the pipeline reaches the guard; without it, expanding
the fragment turns an accepted literal into an `UnclosedParen` /
`UnclosedBacktick` bail (pinned in `param_op/word/truncated/tests.rs`).

Pins: `substitute/tests.rs::colon_dash_word_expands_*`,
`colon_assign_stores_the_expanded_word`,
`colon_assign_tilde_uses_the_word_mask`,
`colon_assign_folds_unquoted_backslash`,
`colon_assign_keeps_single_quoted_dollar_literal`, `colon_plus_word_is_lazy`,
`colon_question_word_expands_unquoted`,
`colon_question_message_respects_literal_emptiness`,
`colon_word_positional_joins_match_bash`,
`colon_word_truncated_paren_prints_verbatim`,
`colon_word_mask_shorter_than_word_*`, `colon_word_spans_are_rebased`;
`origin/tests.rs::append_boundaries_offsets_and_preserves_order`;
`tests/unset_expand.rs::colon_word_expansion_matches_bash` (and its sibling
tests, with bash 5.3.9's measured values), whose
`nested_paren_inside_a_brace_region_is_expanded` row is the one pin this task
moved to parity; of the residuals it lists, the reader was task #174 — built,
and its pins moved to parity with it — and the quoted zero-byte span inside a
`${…}` body was task #571's: the body scan now records the pair's
stripped-body offset (`region_scan/brace.rs::scan_brace_spans`), so the
quoted `"?""` rows print bash's empty message and the quoted `?~""` row keeps
the tilde literal.

## A `\`+newline pair is joined before tokenization (#570 word start, #573 keyword edges)

bash removes every `\<newline>` pair *before* tokenization, so a pair can
never be word bytes. fdshell keeps a pair in the word text (see
LESSONS: "POSIX #4.1 escapes") because a word's `start`/`end` index the
**raw** line and the folding surfaces (`bytes/fold/raw.rs::fold_impl`,
`bytes/fold.rs::fold_mask`, `substitute/arg/escape.rs::unquoted`) are what
drop it from the text they consume: a tokenizer-wide drop would move every raw
offset a word surface reads. So the join is gated on the **word start** — the
tokenizer's `b'\'` arm calls `parse/token/escape.rs::read_line_continuation`,
which consumes the pair only when no byte has been pushed for the current word
and no quote has started it (`cur.is_empty() && !word_quoted`) and re-anchors
`start` after the pair. Mid-word pairs stay exactly as they were.

What the join buys is the plain spelling the gap rules already accept: a `;`
token, then the body keyword. Accepted at bash's rc 0 (measured, bash 5.3.9):
`for i in 1 2 ;\` + row + `do …`, the glued `;\`, a space/tab/blank/comment
row, a body-side here-doc, and the `if`/`while`/`until`/C-style-`for` twins.
Still rejected (bash's rc-2 class, fdshell rc 1): the **no-`;`** spellings —
the join cannot rescue a head with no control operator (#559 owns that) — a
second `;`, and the `&`. A pair behind an empty quoted word (`""\` + row +
`x`) has already started a word, so it stays word text; bash's answer still
holds: the folding surface drops the pair at expansion.

The closing-keyword family was the same seed where that rule does not reach;
the fix is no third scanner: the recognition table (`keywords/kind.rs`)
reads a keyword word **without the pairs at its edges**
(`bytes.rs::continuation_free`) — `\<newline>done`, `done\<newline>`, both.
The table is the one owner (four scorers, `script/unclosed.rs`) and the fold
moves no offset: the quote gate, the lookahead rows and the stray caret keep
the raw `word_end`. A fragment-level drop desyncs `span_start`/the caret; a
tokenizer-wide drop moves every raw offset (above). Two readers feed it, each
holding a different word: the **scan** reader's is a trimmed run, so a trailing
pair's newline is gone and the word ends in the pair's `\` alone — the byte
behind it (`line[word_end]`) says the break is there; the **token** reader's
carries the pair verbatim, and a `\` ending its span is the pair's head
(`continuation_free_span`). A `\` with no line break behind it — end of input,
an escaped space, an escaped backslash — is no continuation, so bash's syntax
error stays one. Mid-word pairs, the brace-group/subshell run tails, the opener side and the
raw-span predecessor gate stay word bytes: #765's.

Pins: `parse/token/tests.rs::a_pair_at_a_word_start_is_joined` (the raw range
starts after the pair),
`parse/token/tests.rs::a_pair_after_an_empty_quoted_word_stays_in_the_word_text`
(the `word_quoted` gate),
`parse/token/tests.rs::a_word_start_pair_joins_only_before_a_newline`,
`parse/token/tests.rs::a_joined_pair_after_a_separator_keeps_the_separator_token`
next to the mid-word `escaped_newline_stays_in_the_word`; the bash-parity rows
in `tests/loops.rs`
(`a_line_continuation_join_at_the_word_for_gap_matches_bash`,
`a_line_continuation_join_at_the_c_style_for_gap_matches_bash`),
`tests/cond_blocks.rs::a_line_continuation_join_at_a_block_head_gap_matches_bash`
and `tests/backslash.rs::a_join_at_a_word_start_happens_before_the_word`.

Task #573's: `bytes/tests.rs::a_continuation_pair_is_stripped_from_the_word_edges`,
`a_line_break_after_the_word_takes_its_dangling_backslash`;
`keywords/kind/tests.rs::an_edge_continuation_pair_is_not_word_text`;
`parse/block_tail/tests.rs::a_closer_with_an_edge_continuation_pair_is_the_closer`;
`tests/block_closers.rs::a_line_continuation_pair_at_a_closing_keyword_matches_bash`
and `a_closer_pair_that_is_not_a_line_continuation_stays_rejected`;
`repl/complete/tests.rs::a_continuation_pair_before_a_closing_keyword_completes_the_block`.

## A method can only be added to a type this crate defines (task #567)

The standalone-function-to-method chore stops at a crate boundary: an inherent
`impl` on another crate's type is E0116 even when a generic argument is local
— the orphan-rule relaxation covers *trait* impls, not inherent ones: the
defining crate owns its type's inherent methods. So
`impl sys::fork_cell::ForkCell<ShellState>` in fdshell does not compile, and a
helper whose receiver is `sys`'s type stays a free function (or takes a local
extension trait, when the call syntax earns its keep).
`safe/fdshell/src/nest.rs::deeper` is such a helper; its own comment records
the rejection.

Inside the defining crate the same rule reads positively, and `sys` lives by
it: a syscall whose receiver is a *reference* to one of the crate's own fd
types is a method on that type — the fd-type files already spell it so
(`fallocate`, `flock`, `dir_batch`, `set_passcred`), and task #601 moved the
last reference-receiver fd syscalls (accept/listen/bind/connect/getsockname/
sendmsg/recvmsg, timerfd_settime, `ForkCell::fork_pidfd`) into `impl` blocks.
The reference is the criterion: the `*at` family (`execveat`, `mkdirat`,
`mkfifoat`, `renameat2`, `unlinkat`, `utimensat`, `statx`, `readlinkat`) takes
its `AtFd` **by value** — STYLE §5.10's borrowed view — so it stays a free
function. Two borders close the census: a receiver of a foreign type is E0116
(the half above), and a receiver that is a *slice* is E0390 —
`poll(&mut [PollFd], ..)` cannot become a method on one `PollFd`, because an
element cannot poll the set.

## A real signal handler relies on glibc's `sigaction` to fill the restorer (task #582)

`sys::signal::set_action` installs a flag-setting handler with `sa_flags: 0`,
an empty `sa_mask` and `sa_restorer: None` — the shape a C program hands glibc
— and it works on x86-64 because glibc's `sigaction` **wrapper** fills in the
restorer (and `SA_RESTORER`) for a real handler; the SAFETY note on
`reset_sigpipe` covers only `SIG_DFL`, which never returns. The handler is a
`no_std` `extern "C" fn` declaring only `sig` — the standard System V shape,
the kernel passes three arguments — and it is async-signal-safe because its
body is that one atomic op: no allocation, no syscall, no libc call, so the
trap body runs later in the executor (the dash `onsig` / bash `trap_handler`
pattern). `SA_RESTART` stays off on purpose: an interrupted syscall failing
with `EINTR` is what that pattern assumes, and restarting is the consumer's
decision. Per-signal bits, not one shared flag: the pending mask is an
`AtomicU64` with bit `sig - 1` for signals `1..=64`, so a poll says *which*
trap fired, and `fetch_or`/`swap` are single lock-free instructions here.

Test corollary: a disposition is **process-global**, so a row that installs,
delivers or queries one does all three inside a forked child and reports over
a pipe (the `child_reports` pattern) — the child's own copy of the mask is
what it measures, so rows cannot disturb each other. Self-`kill` delivery is
definite only across a syscall boundary, and POSIX lets the `kill` call itself
answer `EINTR` without `SA_RESTART`: assert the recorded flag, never the
call's result.

The corollary has a pin side: a **child-side** disposition is only pinnable
after the child has installed it, because the parent's `kill` can land first.
Measured on this host: a single quiet run of bash answered the mode-off async
row with 130 — the signal arrived before the fork's own `sigaction` — the same
flakiness as the paragraph above, coming from the other side and
load-dependent in both directions. So every row of that family settles
**0.5 s** between the async launch and the `kill`, and asserts the **outcome**
(the status its `wait` reports), never a duration: ignored → the job runs its
full sleep → 0; default → death → 128+signal.

Pins: `unsafe/sys/tests/sigaction.rs::flag_handler_records_the_signal` (the
handler runs, the exact bit, and it *returns* — a broken restorer crashes the
child), `unsafe/sys/tests/sigaction.rs::poll_consumes`,
`unsafe/sys/tests/sigaction.rs::per_signal_flags_distinguish`,
`unsafe/sys/tests/sigaction.rs::ignore_disposition_observed` and
`unsafe/sys/tests/sigaction.rs::default_disposition_observed` (read-back
through a `sigaction` query),
`unsafe/sys/tests/sigaction.rs::invalid_signal_errors_via_cvt`, and the
settle-before-the-kill family in `safe/fdshell/tests/async.rs`
(`::with_the_mode_off_the_async_list_inherits_the_ignored_sigint`,
`::with_the_mode_off_the_async_list_inherits_the_ignored_sigquit`,
`::with_the_mode_on_the_async_list_keeps_the_default_sigint`,
`::with_the_mode_on_the_async_list_keeps_the_default_sigquit`) and its pty
pair
`safe/fdshell/tests/job_control.rs::a_background_job_at_a_prompt_inherits_the_shells_own_actions`
and `::turning_the_mode_off_at_a_prompt_applies_the_async_rule`.

## A list form promised as re-inputtable is parsed by the parser it prints into (task #584)

A list form that must re-input as itself (POSIX's `eval "$(trap)"` round trip)
has its format, its quoting and its condition spelling as **one** contract
with the parser: the `--` end-of-options marker, the `'\''` single-quote style
and the `SIG`-prefixed name spelling each exist so the printed line parses
back. So the quoting rule has one owner —
`safe/fdshell/src/intercept/quoting.rs`, shared with the `alias` definition
printer — and the signal-name table has one owner for both directions:
`safe/fdshell/src/intercept/signalfd_cmd/signals.rs` derives the parser and
the printer from a single `[(name, sig)]` const table. A byte-identical
private duplicate of either is what drifts: a printer that quotes differently,
or a name its own parser cannot read back, breaks the round trip on inputs
nobody tests. The table answers `None` for numbers it has no row for (glibc
keeps 32 and 33 for itself on Linux), and the printer's fallback there is the
decimal spelling — which is also what bash prints.

Pins: `safe/fdshell/tests/trap.rs::the_list_form_re_inputs` (a quote inside
the action, and the line re-inputs through `eval`),
`parse_signal`/`signal_name` rows in
`safe/fdshell/src/intercept/signalfd_cmd/tests.rs`
(`every_name_spells_back_the_same_way` agrees in both directions,
`all_signal_names_resolve` keeps the parser's), the expansion rows in
`safe/fdshell/tests/trap.rs` — operands go through the shared substitution
pipeline, so a `$name` value becomes the action and a quoted `*` stays itself.

## fdshell's inherited-ignored set is not empty, so POSIX's entry rule is observable here (task #584)

POSIX XCU 2.15: signals ignored on entry to a non-interactive shell cannot be
trapped or reset, "although no error need be reported". In bash that set is
empty and the rule never fires; in fdshell Rust's own runtime ignores
`SIGPIPE`, so `trap 'x' PIPE` is refused in `-c` mode where bash traps it —
and the refusal is silent with status 0: no registration, no `sigaction`, no
diagnostic, and the reset form is refused the same way. The set is a snapshot
taken once at startup (`ShellState::ignored_on_entry`, a `u64` bitmask with
bit `sig - 1`, the same shape `sys`'s pending mask uses), not a
per-registration query: after the first `trap` the process disposition is no
longer the one the shell started with, so a live query would refuse conditions
bash would accept.

The rule has two edges and only one is shared. fdshell refuses **both** forms
— the registration and the reset — the same silent way at status 0; bash,
whose own set is empty so the rule never fires for it, *lists* the inherited
ignore (`trap -- '' SIGINT`) and honours a reset on it:
`trap - INT; kill -INT $$; echo after` under a parent that ignored `INT` dies
of `INT` (its parent sees 130) where fdshell prints `after` at 0 (bash 5.3.9,
this host). So the pinned rows are fdshell's silence at 0 and the inherited
ignore surviving the `kill`; bash's list line is a comment. The control that
decides the rule is the **parent's** `trap`: the same rows with nothing
inherited are ordinary registrations both shells agree on line for line. Put
the signal into the set the way a real caller does — a parent `sh` that sets
it and `exec`s the binary, so the disposition is inherited through the `exec`
— and the suite keeps to `sh`, which it already spawns (bash is never spawned
by the suite, so bash rows stay comments).

The snapshot is also what makes Austin Group **#751** fall out for free, and
it is the rule's other half: the ignore the async-list rule installs in a
forked child (task **#682**) is the shell's own doing, not something the child
was *entered* with, so `trap` inside the list may still set or reset that
condition — a `trap - INT` there is honoured, and the next `SIGINT` kills the
job at 130, exactly as bash measures it.

Pins:
`safe/fdshell/src/state/tests.rs::the_seed_records_the_signals_ignored_on_entry`
(the `SIGPIPE` bit set, an ordinary bit clear) with
`unsafe/sys/tests/sigpipe.rs` pinning the same fact at the `sys` layer, and
`safe/fdshell/tests/trap.rs::the_inherited_ignore_is_refused_silently` (prints
nothing, status 0, and a signal not ignored on entry still traps),
`safe/fdshell/tests/trap.rs::an_entry_ignored_condition_is_refused_and_stays_ignored`,
`safe/fdshell/tests/trap.rs::an_entry_ignored_reset_is_refused_and_stays_ignored`,
`safe/fdshell/tests/trap.rs::a_signal_not_ignored_on_entry_is_trapped_as_usual`
and
`safe/fdshell/tests/trap.rs::the_entry_rule_needs_the_parent_to_ignore_the_signal`
(the no-parent control, and the reset row there is a SIGINT death — a killed
shell never reaches an exit code, so the pin reads the signal), plus the #751
half in
`safe/fdshell/tests/async.rs::the_async_ignore_is_resettable_from_inside_the_list`.

## The deferred trap executor is the only runner; handlers flag, tables store (task #585)

The trap chain splits three ways: the `sys` handler flags (the pending-mask
static — see
LESSONS: "A real signal handler relies on glibc's `sigaction` to fill the restorer (task #582)"),
the `ShellState` table stores (task #583), the builtin registers (task #584) —
and `safe/fdshell/src/trap_exec.rs` *runs*, dash's `trap.c::dotrap` / bash's
`trap.c::run_pending_traps` shape. Only it may call the runner for a pending
trap: the handler must stay async-signal-safe (one atomic), so running happens
at command boundaries after the handler has returned. `$?` is saved before an
action and restored after — the action must not be able to change what the
shell sees (POSIX, Austin Group #1602) — and restoring the *code* is exact for
every consumer (`$?` renders `exit_code()`, and nothing matches `last_status`
on its variant). The EXIT trap is a one-shot: an `exit` inside an action must
exit with that status without re-entering the trap (bash 5.3.9, measured), and
the guard is a `static` `AtomicBool` because dispositions and the pending mask
are already process-global. One consequence of the wait block's forked arms
(task #362): an arm child forked after a flag fired inherits the pending mask
through CoW and runs the action at its own boundary too, so that pin asserts
the double run as measured. And because `sa_flags == 0` (no `SA_RESTART`), a
handled signal interrupts a pidfd `waitid` — `wait_pidfd_rusage` retries it
after the handler flags: flag-and-resume is the pattern, and an interrupted
reap must never abort the shell.

Two corollaries of the same split, measured against bash 5.3.9 on this host. A
signal **blocked** by `signalfd` never reaches the handler at all —
`sys::signalfd` blocks its signals with `sigprocmask(SIG_BLOCK)`, which is how
it receives them — and a blocked signal is not delivered to an installed
handler, so the fd owns the delivery, no action runs while the block holds,
and the order of the two registrations changes nothing; the table entry
survives and still prints, and `EXIT` is not a signal, so its own path runs it
even while another signal is blocked. Second: a pure-fork child keeps **both**
halves the executor needs — the disposition (kernel inheritance) and the table
(the CoW copy, the same route the pending mask already takes) — so the action
runs in a `$(…)` capture, a background builtin and a `wait` arm alike; POSIX
XCU 2.12 resets trapped signals in a child process and bash follows it for its
subshells, so bash runs nothing there. `exec` is the reset for exec'd images,
and only bash reaches that reset from a background job: its exec'd `sleep`
killed by `USR1` dies without acting (eight runs, `child rc=138`), while
fdshell's `$!` names its forked subshell — disposition and table intact — and
acts every time (eight runs).

Pins:
`safe/fdshell/tests/trap.rs::the_action_sees_the_pre_trap_status_and_restore_is_exact`,
`safe/fdshell/tests/trap.rs::the_exit_trap_runs_at_most_once_per_shell`,
`safe/fdshell/tests/trap.rs::the_wait_boundary_runs_the_pending_action`,
`safe/fdshell/src/trap_exec/tests.rs::the_action_runs_in_the_current_environment`,
`unsafe/sys/tests/sigaction.rs::waitid_resumes_after_the_handler_interrupted_the_wait`,
`safe/fdshell/tests/trap.rs::a_blocked_signal_goes_to_the_signalfd_not_the_trap`,
`safe/fdshell/tests/trap.rs::a_trap_crosses_into_a_forked_subshell` and
`safe/fdshell/tests/trap.rs::a_backgrounded_builtin_runs_the_parents_action`.

## A loop's own status is the body's last command, never the condition's (task #164)

POSIX #2.9.3 gives `while`/`until` (and both `for` forms) the status of the
last command their **body** ran, `0` when no iteration ran. `loop_.rs` had it
backwards: the condition test wrote `last_status`, so a `while` ending on a
false test reported the test's own 1 where bash reports 0, and an `until`
ending on a true test reported the test's 0 where bash reports the body's 7.
The mechanism is a **memory**, not a re-read: record the status right after
each body run and apply it only at the exit the condition decided — the
condition's status gates the test and is never the loop's status.

The record happens **before** the trap boundary, because a trap action does
not move `$?` (see
LESSONS: "The deferred trap executor is the only runner; handlers flag, tables store")
— pinned at
`tests/trap.rs::the_action_sees_the_pre_trap_status_and_restore_is_exact`. So
the body's last command owns the value the loop reports, and the trap boundary
changes nothing at a loop edge.

Three owners keep their own arms of the rule and must not be merged: this one,
the condition-false-on-the-first-test zeroing (`!ran_body`, whose own rows are
the ones that pin it), and the dispatch-site rule of
LESSONS: "`break`/`continue` set the exit status where the signal is raised"

`for_run/arith.rs` already had the rule — its clauses never touch
`last_status`, so the body's value survives — which is what makes the pair of
rows in `safe/fdshell/tests/loops.rs::c_style_for_status_rules_match_bash`
green.

The rule reaches further than the shell's `rc`: the status feeds a `&&`/`||`
list (`…; done && echo after` runs `after`), `set -e` (the loop's status is
what the gate sees; the condition itself stays exempt, task #491), and a
pipeline **stage** (`echo a | while read l; do …; done` — the status is
produced in the child and the fork reports it, so the `read` class no longer
owns that row). Values are bash 5.3.9's, measured.

Pins:
`safe/fdshell/tests/loops.rs::the_loop_status_is_the_bodys_last_command`,
`safe/fdshell/tests/loops.rs::the_last_command_of_the_body_is_what_the_loop_reports`
(the pair that differs only in which command ran last),
`safe/fdshell/tests/loops.rs::a_loop_that_never_runs_its_body_reports_zero`,
`safe/fdshell/tests/loops.rs::a_loop_status_of_zero_does_not_trip_errexit`,
`safe/fdshell/tests/loops.rs::a_trap_action_at_a_loop_boundary_does_not_move_the_status`,
`safe/fdshell/tests/arith.rs::arith_increment_in_loop`, and the rows that
reached parity: `tests/loops.rs::a_stage_block_reads_the_pipe_is_bash_parity`,
`tests/loops.rs::glued_arith_conditions_land_on_the_arith_command_rule`,
`tests/heredoc.rs::function_body_heredoc_of_an_incomplete_line_stream_is_a_divergence`,
`tests/block_redirect.rs::the_here_doc_tail_rows_that_keep_their_measured_values`,
`tests/getopts.rs::the_idiomatic_loop_runs_end_to_end` pins the matrix script
status at bash parity (the shape POSIX cares about, task #595).

## Only the unpinned half of a bash divergence is the bug (task #574)

`shift n` with `n > $#` is not a shift — bash documents the positional
parameters as unchanged (POSIX XCU *shift* agrees the parameters stay put).
fdshell consumed them all: silent data loss, fixed with a count guard in the
builtin (`intercept/shift.rs`), while `state.shift`'s `n.min(len)` clamp stays
as defense. The **status** half of the same divergence was already pinned as
fdshell's own accepted convention (rc 0, `tests/redirect_scope.rs`) — adopting
bash's rc 1 there would churn that pin and fix nothing about the data. The
guard's own pin must not confuse the two halves: it pins the data, not the rc.

Pins:
`safe/fdshell/src/intercept/tests.rs::run_shift_beyond_the_list_keeps_positional_args`,
`safe/fdshell/tests/positional.rs::shift_beyond_the_list_leaves_the_positionals_alone`
(function scope included — the same intercept serves it).

## The two escape decoders have different grammars, and the record keeps the boundary (task #616)

The prompt decoder requires **exactly three** octal digits: `\12`, `\7` and
`\01` stay literal (measured against bash 5.3.9), while printf's decoder takes
one to three (`child/printf/escapes.rs`). The grammars differ at purpose; a
"unify the escape decoders" refactor silently changes both.

bash's `\[`…`\]` markers are **state toggles**, and a non-toggling occurrence
is data: a `\]` that closes nothing emits `\002`, and a `\[` inside a region
emits `\001` (readline's `RL_PROMPT_{START,END}_IGNORE` bytes, measured). So
the decoder's record must keep the run boundaries, not just the payload — epic
#198's width math asks which bytes are visible, and only the split record
answers it.

The marker byte is that **drawer's** answer, not a decoder rule (task #621):
`PS1`/`PS2` are drawn through readline, which is where the two bytes come
from, while `PS4` is written raw to stderr, where bash emits **nothing** for
the same escape (measured `a\]b` → `ab`). Only the decoder knows which bytes
it inserted — an octal `\001` is data and both policies keep it — so the
policy enters at the decoder's entry as data (`Markers`, the `PromptVars`/task
#371 pattern), not as a second decoder.

Pins:
`safe/fdshell/src/repl/prompt/decode/tests.rs::octal_needs_exactly_three_digits`,
`safe/fdshell/src/repl/prompt/decode/tests.rs::three_octal_digits_are_consumed_and_the_rest_stays_literal`,
`safe/fdshell/src/repl/prompt/decode/tests.rs::a_close_marker_that_closes_nothing_is_data`,
`safe/fdshell/src/repl/prompt/decode/tests.rs::an_open_marker_inside_a_region_is_data`,
`safe/fdshell/src/repl/prompt/decode/tests.rs::the_dropped_policy_draws_nothing_for_a_marker_escape`,
`safe/fdshell/src/repl/prompt/decode/markers/tests.rs`,
`safe/fdshell/src/repl/prompt/tests.rs::ps4_a_stray_marker_emits_nothing_while_an_octal_byte_stays`.

## The value provider answers per escape, and a pty pin computes its expectation (task #617)

The provider seam (decision D3) stays lazy on purpose: `value()` is asked one
placeholder at a time, so a prompt naming no value escape pays no syscall, and
each escape has exactly **one** data source — a `sys` wrapper or a
`ShellState` read, never both. That is what keeps
LESSONS: "Never hold a ForkCell borrow across a recursive call that re-borrows"
true inside the provider: the syscall arms never borrow, the borrow arms never
syscall. Nothing is cached where bash caches (the username, the hostname,
`ttyname` per fd): the prompt path is interactive-only, so a wrapper call per
prompt is cheap and a hostname change shows on the next prompt.

A source that fails answers `None` — decision D2's "no value", drawn as the
placeholder's own text. bash answers differently in the two places where that
choice shows (measured): off a terminal, where it prints `tty` for `\l`, and
in `\s \v \V`, where it prints its own identity (`bash-5.3$ `). Both are
#623's wording; the pins record fdshell's answer, never bash's.

A pty pin for a **machine-dependent** value computes its expectation from the
same wrappers the provider calls — the test process and the child share the
uid, the hostname and the password database — and hardcodes only the rules.
Where even the wrappers cannot answer (the pts number differs per run), pin
the **shape**: a non-empty run of ASCII digits inside the prompt's brackets,
which the echoed input cannot produce. Blank lines are counted by neither `\!`
nor `\#` (measured), so the counter moves once per non-blank input the REPL
executes and the prompt draws the number the **next** command will get — `1`
for the first one.

Pins: `safe/fdshell/src/repl/prompt/value/shell/tests.rs` (the
wrapper-computed answers — `\u`, `\h`/`\H`, `\$`, the off-terminal `None`,
`\s` through its setter, `\v`/`\V`, `\j`, the two counters), and the pty rows
`safe/fdshell/tests/repl.rs::the_identity_escapes_answer_their_wrappers`,
`safe/fdshell/tests/repl.rs::the_tty_escape_draws_the_last_component_of_its_path`,
`safe/fdshell/tests/repl.rs::the_command_counter_counts_commands_and_no_blank_line`,
`safe/fdshell/tests/repl.rs::the_job_escape_counts_the_task_map`.

## The clock escapes pin fdshell's own answer because bash's is machine-dependent (task #618)

bash's five clock formats are what bash *does*, not what the PROMPTING table
says (measured against bash 5.3.9): `\d` is `%a %b %e` with no time tail (the
manual shows `+%a %b %e %H:%M:%S %Z %Y`), `\@` is `%I:%M %p` **with** the
space (the manual says `%I:%M%p`), and `\t`/`\T` swap spellings against their
manual lines — `\t` prints the 24-hour `%H:%M:%S`, `\T` the 12-hour
`%I:%M:%S`.

bash formats these through glibc `strftime` after `localtime`, so the
machine's timezone rides into every answer (on this box `TZ=UTC` bash differs
from the box's own by the local offset, and `\d` can shift a whole day near
midnight), and the locale rides in through `%p` (uppercase in `C`, lowercase
under this box's `en_GB.UTF-8`). A `no_std` shell reaches neither tzdata nor
locale tables, so fdshell formats in **UTC** at the **C locale** —
byte-identical to what bash prints under `TZ=UTC LC_ALL=C`, and fdshell's own
answer by definition. The consequence for tests is
LESSONS: "A test that measures wall-clock under load cannot pin the number",
applied to the value itself: exact bytes are pinnable only where the clock is
injected — the unit rows pin exact strings through the provider's `fn()` clock
field, and the end-to-end row pins shapes only, the posture
LESSONS: "The value provider answers per escape, and a pty pin computes its expectation"
already set for the machine's uid and hostname.

Pins: `safe/fdshell/src/repl/prompt/value/clock/tests.rs` (the
injected-instant table, UTC + C spelled),
`safe/fdshell/src/repl/prompt/value/clock/civil/tests.rs` (the weekday anchor,
the era and leap boundaries, 2038), and the pty row
`safe/fdshell/tests/repl.rs::the_clock_escapes_draw_their_shapes_on_a_terminal`.

## The prompt's directory display is provenance; the printed one is `getcwd` (task #619)

The prompt's working-directory display reads the `%CWD` fd's stored
`Trace::origin` — what `cd.rs::move_cwd` recorded — and never re-resolves a
filesystem path (epic #197's rule; epic #200's TOCTOU argument is why a
re-resolution is refused). This is the mirror of LESSONS: "The cwd's printable
path is `getcwd`, not its `Origin`": that rule covers the **printed** path
(`pwd`, the `cd -` echo); the prompt is a decorator input, and the `Origin`
**is** its source.

The consequence of D-619-2 is the visible half: an origin that names no path —
the startup `open(".")` (`Origin::Shell`, `state/setters.rs::insert_cwd`),
`Captured`, `Read`, `Stdin`, `CommandOutput`, `CliArgument`, and `EnvVar` for
any name but `HOME` — is not a printable path either, so the provider answers
`None` and decision D2 draws the escape's own text (`\w` draws `\w` on the
first prompt of a session). bash draws its logical `$PWD` there; a `getcwd`
fallback for those cases would buy parity at one syscall per prompt and is
what the rule refuses. The divergence is recorded for #623.

The display rules measured off bash 5.3.9 and pinned as fdshell's own answer:
the `~` abbreviation applies when the path **is** `$HOME` or starts with
`$HOME/`, through the shell's own `var_value` lookup (the same one `$HOME` and
`~` use, LESSONS #282). A shell with no `HOME` has no abbreviation, and there
fdshell **agrees** with bash: `unset HOME` clears the startup `environ`
snapshot as well as the string table (LESSONS: "A parse-level keyword inherits
an operand grammar"), so the lookup answers `None` and both shells draw the
plain path and basename — measured byte-identical (`[/home/damir/rust][rust]`
on both sides); a relative origin displays as typed (D-619-3); separators
collapse before anything is counted or drawn (D-619-7); and no dirstack means
the `+`/`-` prefix never appears (D-619-8). The provider makes **no** syscall
— every source is a `ShellState` read
(`fd_var`, `var_value`) — so the invariant of LESSONS: "The value provider
answers per escape, and a pty pin computes its expectation" holds trivially
for its three state reads; say so in the module doc, do not re-litigate them.

Pins: `safe/fdshell/src/repl/prompt/value/cwd/tests.rs`
(`a_path_origin_draws_the_origin_itself`,
`a_relative_origin_draws_what_was_typed`, `the_home_prefix_becomes_a_tilde`,
`an_absent_home_drops_the_abbreviation`,
`an_env_var_origin_answers_only_home`,
`an_origin_without_a_path_answers_no_value`,
`no_dirstack_means_no_plus_or_minus_prefix`) and the pty rows
`safe/fdshell/tests/repl.rs::the_working_directory_escape_draws_the_provenance`,
`safe/fdshell/tests/repl.rs::an_origin_without_a_path_draws_the_escape_text`,
`safe/fdshell/tests/repl.rs::the_home_hop_draws_a_tilde`,
`safe/fdshell/tests/repl.rs::unset_home_drops_the_abbreviation`, plus the
D2-through- `resolve` row `safe/fdshell/src/repl/prompt/tests.rs`.

## `PROMPT_DIRTRIM`'s ellipsis has two thresholds (task #619)

Measured against bash 5.3.9: the **plain** branch replaces the leading
components when `components > n` and keeps the last `n` (11-component path:
`n=1 → .../8`, `n=10 → .../opencode/pdt/1/…`, `n=11` and `n=0` draw the full
path; the one-component-drop boundary **does** trim — 2 components at `n=1 →
.../opencode`). The **`~` branch** shows the ellipsis only when the components
after `~` exceed `n + 1` — at least two components must be droppable (rest 5:
trims at `n=1..3`, not at `n=4`; rest 3: does not trim at `n=2`, does at
`n=1`). Those two boundary rows are the proof that one unified rule cannot
reproduce bash, so both branches are pinned; a "simplify to one rule" refactor
changes behaviour. `$HOME` itself and `/` are never trimmed.

The value's parse is strict ASCII decimal with an optional `+`, the whole
value (`0`/`abc`/`1e3`/`-1`/overflow → no trim; `+2` and `010` trim — bash's
`010` is decimal, so fdshell agrees *by construction*, and `parse_base0_int`
with its base detection is not the right helper here). bash tolerates
surrounding whitespace and fdshell does not: pinned divergence, fdshell
answers no trim.

Pins: `safe/fdshell/src/repl/prompt/value/cwd/tests.rs`
(`dirtrim_keeps_the_last_n_components`,
`dirtrim_after_a_tilde_needs_two_components_to_drop`,
`the_dirtrim_value_is_strictly_decimal`,
`separators_are_collapsed_before_the_ellipsis_is_counted`) and the pty row
`safe/fdshell/tests/repl.rs::dirtrim_ellipsis_replaces_the_leading_components`.

## A prompt expansion acts only on the decoder's bytes, never on a provider's answer (task #620)

Bash's PROMPTING order is **decode, then expand**, and fdshell's prompt
pipeline follows it; the half that is fdshell's own is **which bytes the
expansion stage may act on**, and it splits the bytes into two classes. A byte
the decoder produced mechanically — three-octal `\044`, the fdshell-only hex
`\x24`, the `\\` pair — is part of the literal run and **is** scanned, so
`\044v ` expands. A byte a value **provider** answered with is pasted
**verbatim and never scanned**: providers run after the decoder, their answers
are data, and scanning them would re-trigger every value escape whose answer
holds a `$` or a `~` (the pins whose answers contain them —
`the_home_hop_draws_a_tilde`, the identity rows — are the guard). The
decoder's own escape is not a trigger either: `\$v ` draws `$v `, which is
exactly the row the two classes are read from.

Because the stage is a byte loop over a run, the run has
**no quote spans and no mask bits** — quote characters are literal data and
they do not protect (`"$v" ` draws `"V" `) — so the mask the engine is entered
with is the surface's grammar, and it is **not** uniformly unquoted: `\`
before `` $ ` " ' \ `` is a quote operator (its own byte goes), before
anything else it survives (`\qX ` draws `\qX `). A name arm must never span a
backslash that is not a quote operator, because a backslash is not a name
byte. This is the second escape/expansion grammar in the tree, after
LESSONS: "The two escape decoders have different grammars, and the record keeps the boundary (task #616)";
they are not interchangeable and neither is the word grammar's.

The join mode is the surface's own data, and the measured prompt row (`IFS=,`,
two positionals, `[${*}|${@}] ` → `[a,b|a b] `) is the `` `$@`
``-space-joins-`$*`-takes-the-`IFS`-byte one — `Join::Pattern`, whose existing
rows say so; `Join::Message` (both space-join) is wrong on a non-empty `IFS`,
and an empty `IFS` separates them too (`$*` concatenates).

Pins: `safe/fdshell/src/repl/prompt/render/expand/tests.rs`
(`the_backslash_quotes_only_the_special_set`,
`quote_characters_are_data_and_do_not_protect`,
`the_positional_join_reproduces_the_measured_row`,
`no_tilde_no_globbing_no_splitting_no_separators`,
`a_nul_splits_the_run_and_is_pasted`),
`safe/fdshell/src/repl/prompt/render/tests.rs::a_provider_answer_is_data_and_never_a_trigger`,
`safe/fdshell/src/repl/prompt/tests.rs::a_decoded_dollar_is_a_live_trigger`,
`safe/fdshell/src/repl/prompt/tests.rs::the_dollars_escape_answer_is_not_a_trigger`,
and the pty rows
`safe/fdshell/tests/repl.rs::a_hex_decoded_dollar_expands_in_a_prompt`,
`safe/fdshell/tests/repl.rs::the_prompt_positional_join_is_the_measured_one`.

## printf's `\x` digit cap and its rc-0 diagnostic are bash's, not ISO C's (task #602)

ISO C's `printf(3)` leaves `\xhh` open-ended; bash 5.3.9 stops at **two**
digits (measured `\x414` → `A4`, `\x1FF` → `0x1F F`) and takes **one** when
only one is there (measured `\x4` → `0x04`, `\xd` → `0x0D`). The cap is a
decision, so it lives in a named constant and a pin — a
"follow the C standard" change moves it silently. Lowercase `\x` is the escape
and uppercase `\X` is not (measured), so the dispatch arm is lowercase-only
and pinned as a control.

A `\x` with no hex digit is no error either: bash writes
`printf: missing hex digit for \x` **once per occurrence** — a reused format
reports once per round, two `%b` arguments report twice — leaves the escape
bytes literal and stays at **rc 0**. So the report must not travel the
numeric-report path, which raises the sink's failure flag and with it the exit
status. The scanner is shared by the format string and `%b`, so both surfaces
move together (that is the point); `%s` never expands escapes, and that
control is what pins which arm answers.

Pins: `safe/fdshell/src/child/printf/tests.rs` (`hex_escape_in_format`,
`hex_escape_stops_at_two_digits`, `hex_escape_in_argument`,
`uppercase_hex_escape_is_literal`, `percent_s_does_not_expand_hex`,
`hex_escape_counts_into_precision`, `hex_escape_without_digit_reports`) and
`safe/fdshell/tests/printf.rs` (`printf_hex_escape_in_format`,
`printf_hex_escape_takes_two_digits_at_most`, `printf_b_expands_hex_escapes`,
`printf_uppercase_hex_escape_stays_literal`,
`printf_percent_s_leaves_the_hex_escape_literal`,
`printf_hex_escape_without_a_digit_reports_and_continues`).

## Builtin numeric arguments name a bash grammar; Rust's `FromStr` is a fourth, wrong one (task #600)

bash routes each builtin's numeric word through one of a few parsers —
`legal_number` (leading whitespace skipped, sign accepted, decimal), the
strict digit-run parser (`ulimit`: no whitespace, no sign), and the
fractional-seconds parser (`read -t`: no whitespace, `+` but no `-`) — and
they differ in opposite directions, so one shared `parse::<T>()` cannot serve
them. `src/parse/numarg.rs` keeps the grammars as named constants and each
call site names the one bash uses for it; range rules stay at the call site.
Cross-reference (do not merge): LESSONS: "bash `strtol`/`strtod` print the
parsed prefix on trailing junk, not 0" (that family is bash's base-0
arithmetic/printf parsers — `printf`, `getopts`, the arithmetic lexer — which
are *not* the builtin argument grammars) and LESSONS: "A parse-level keyword
inherits an operand grammar — check the grammar you inherit (task #290)".

## The last `read` variable gets the tail of the trimmed line, not a rejoin (task #604)

bash trims IFS whitespace at the **line** edges and keeps the separator text
**between** the fields that land in the last variable: `a··b⇥c` into `x y`
answers `x=a`, `y=b⇥c`, and `··a··b··` into `x` answers `a··b`. A join with a
fixed byte (`b' '`) is a different operation — it is what loses tabs and the
edge runs — and the trim runs before any field is assigned, so an
all-whitespace line yields zero fields and every target pads to empty. A
separator run before the tail's first field is one boundary and belongs to no
field, so `a···b` into `x y` answers `a` / `b`.

CR is content, not IFS whitespace, and bash does not strip it. The trim and
the split are both driven from `state.ifs` now (task #158): only IFS
whitespace trims the line's edges, and the delimiters that cut the fields
follow the whole `IFS` under the rules of `read/words/split/ifs_scan.rs`, so a
newline acts as a delimiter wherever it sits while the default `IFS` keeps
every answer above byte-identical. An empty `IFS` splits nothing and, with no
IFS whitespace, trims nothing: bash hands the first target the whole untrimmed
line (measured). The merge rule is
LESSONS: "`read` merges an IFS whitespace run with a delimiter it touches (task #158)".

Pins: `safe/fdshell/src/intercept/read/tests.rs`
(`test_split_fields_last_keeps_separator_tabs`,
`test_split_fields_last_keeps_double_spaces`,
`test_split_fields_single_target_trims_edges`,
`test_split_fields_trimmed_edges_exact_count`,
`test_split_fields_whitespace_only_line_yields_empty`,
`test_split_fields_tab_edges_trimmed`,
`test_split_fields_tab_edges_and_separator`,
`test_split_fields_newline_edges_trimmed`,
`test_split_fields_newline_inside_tail_kept`,
`test_split_fields_cr_is_content_not_ifs`,
`test_split_fields_cr_field_with_double_space_separator`,
`test_split_fields_run_before_last_field_is_consumed`) and
`safe/fdshell/tests/read.rs` (`last_variable_keeps_the_separator_text`,
`edges_are_trimmed_internal_separators_stay`,
`trim_applies_to_the_capped_text`, `newline_edges_trimmed_on_an_eof_read`).

## `read -p` gates on `isatty` of the fd it reads from, not on stdin (task #607)

bash writes the `-p` prompt only when the fd the `read` actually reads from is
a terminal — stdin, `-u <rawfd>`, or a resolved fd var — so a piped or
file-fed stdin, and a `-u 3` whose fd 3 is a file or a here-string, draw
nothing, while a `-u 3` opened on `/dev/tty` draws it. The gate sits on the
**resolved** source, so the fd var is resolved before the prompt is written
and its failure (a missing var) is the answer the user gets, with no prompt
emitted first. A fd var with no clone has no fd to test: nothing passes the
test, so the prompt stays unsaid — the same visible answer as the non-tty
branch, and consistent with `io::read_line`, which reads nothing from a
clone-less fd var.

Pins: `safe/fdshell/src/intercept/read/tests.rs`
(`run_read_prompt_stays_silent_on_a_pipe`,
`run_read_prompt_is_drawn_on_a_tty_fd_var`,
`run_read_reports_a_missing_fd_var_before_writing_the_prompt`,
`source_is_tty_a_clone_less_fd_var_is_not_a_terminal`,
`source_is_tty_a_fd_var_clone_on_a_pty_is_a_terminal`) and
`safe/fdshell/tests/read.rs` (`prompt_stays_silent_when_stdin_is_a_pipe`,
`prompt_stays_silent_when_stdin_is_a_regular_file`,
`prompt_is_drawn_when_stdin_is_a_tty`,
`prompt_stays_silent_on_a_tty_when_the_u_fd_is_a_regular_file`,
`prompt_stays_silent_on_a_tty_when_the_u_fd_is_a_here_string`,
`prompt_is_drawn_on_a_tty_when_the_u_fd_is_the_tty`). The tty rows use the
harness of
LESSONS: "Test tty-gated behavior from safe-crate integration tests via `script`";
an fd var's tty is reached in-process with `sys::pty::openpty()` instead,
which that entry allows for the fd-var case.

bash also treats the `-p` string as an **ordinary word**: the prompt-escape
decoder serves the four drawers (`PS1`, `PS2`, `PS4`, `PS0`) and nothing else,
so the operand goes through the normal word pipeline at parse time —
parameter, command substitution in both spellings, arithmetic, the escape-pair
fold, `IFS` splitting, glob — and that expansion runs
**whether or not the gate above lets anything be drawn**. fdshell expands the
operand and draws the field at its index, which is bash's answer; task #632 ran
the pipeline over the command's **whole** word list, so when the word splits the
first field is the prompt and the rest are names — `v="A B"; read -p $v x`
prompts `A` and stores the line in `B` in both shells. Pins:
`safe/fdshell/src/intercept/read/tests.rs`
(`run_read_draws_the_expanded_operand`,
`run_read_draws_the_first_field_of_a_split_operand`,
`run_read_expands_a_quoted_operand_and_keeps_its_glob_char`,
`run_read_reports_an_unbound_operand_and_runs_nothing`) and
`safe/fdshell/tests/read.rs` (`the_operand_word_expands_on_a_tty`,
`the_operand_slot_takes_the_first_field`,
`the_operand_expands_even_when_nothing_is_drawn`,
`a_nounset_operand_is_reported_and_runs_nothing`).

## A chunked reader that can stop mid-chunk needs a putback buffer, keyed by source identity (task #609)

`read` reads its source in `CHUNK`-sized `read(2)` calls and feeds every byte
to the line accumulator; when the line finishes — a newline, a `-d` delimiter
byte, or the `-n` cap — the shared loop stops, and every byte of that chunk
the line did not consume is gone. A pipe has no pushback, so those bytes
cannot be recovered: a second `read`, a `-n` cap, a `-d` split, a `-u` fd, or
a multi-line `while read` loses everything after the first line. bash keeps
them; the shell has to own the buffer too.

The mechanism: **drain the buffer before any syscall**, and
**put back what the line did not consume**. Drain-first carries both statuses
— a line completed by buffered bytes needs no syscall at all (bash answers
buffered bytes from its own buffer), while a line that is not complete still
reaches a syscall, so EOF is still learned from a `read` returning 0. The byte
that finished the line is the line's; the tail starts after it. Two
constraints shape the code: the shared loop takes two `&mut dyn FnMut`
arguments, so the pending buffer can be captured by only one closure (give it
to the reader, let the sink collect the tail into its own local, written back
after the loop), and a `-t` poll must not gate buffered bytes — they are
already in hand and bash answers them.

**Cross-invocation state needs an identity check, because descriptors get reassigned under a stable name**:
`exec <`, `exec 3<`, a heredoc `dup2`, a scope restore, `unset %f` followed by
number reuse, a close/reopen of a raw fd. Record the descriptor identity
(`fstat`'s `dev` + `ino`) when the bytes are stored and validate it on the
next read of that source — only when an entry exists, so the unbuffered path
pays no syscall — and drop the buffer on a mismatch (a failed `fstat` counts
as one: the descriptor was closed under us). Memory stays bounded by one
chunk's tail per source, so the accumulating side needs no cap. Key the buffer
by the source's identity, in two namespaces: the fd number
**as the script spelled it** (stdin is `"0"`, so `read x` and `read -u 0 x`
share one buffer the way they share bash's single fd-0 stream) and the fd
var's **name**, whose descriptor is cloned per call and can land on a
different number each time. The map rides the `ShellState` copy a forked child
inherits, matching bash. Residual, measured first: reopening the *same path*
keeps the same `dev` + `ino`, so fdshell keeps the tail where bash discards it
— not pinned.

Pins: `safe/fdshell/src/state/read_pending/tests.rs` (store/take round trip,
an empty tail stores nothing, the namespaces stay separate, validate-discard
on a mismatch and on an unanswerable identity),
`safe/fdshell/src/intercept/read/tests.rs`
(`two_reads_on_one_pipe_answer_the_buffered_tail`,
`a_capped_read_leaves_the_rest_of_the_chunk_for_the_next_one`,
`a_delimited_read_leaves_the_rest_of_the_chunk_for_the_next_one`,
`two_reads_through_an_fd_var_answer_the_buffered_tail`,
`buffered_data_answers_before_the_timeout_poll`,
`a_reassigned_source_loses_a_stale_buffer`,
`stdin_two_reads_share_the_buffer_and_the_third_reports_eof`) and
`safe/fdshell/tests/read.rs` (`three_reads_from_one_file_get_the_three_lines`,
`a_capped_read_leaves_the_rest_of_the_line_for_the_next_one`,
`a_delimited_read_leaves_the_rest_of_the_line_for_the_next_one`,
`two_reads_on_one_u_fd_get_the_two_lines`,
`while_read_iterates_every_line_of_the_source`,
`a_reassigned_stdin_loses_the_stale_buffer`).

Cross-reference (do not merge):
LESSONS: "Two near-duplicate read loops diverge silently: one lost its `eof` flag"
(the shared loop this buffer plugs into — the read-to-EOF users stay
untouched, only the line path buffers) and
LESSONS: "Capping the shared line buffer caps the whole multi-line accumulation — and a capped reader must read in chunks"
(the same chunked-reader insight one level up: a chunk can end mid-line and
the bytes after a separator belong to the next line).

## A nameless `read` fills REPLY with the raw line (task #610)

No-name `read` is bash's extension over POSIX's ≥1-name rule. The value is the
line as the reader produced it — after backslash processing, delimiter removal
and the `-n`/`-d` stop — with **no** edge trim and **no** field splitting, so
`  a  b  ` arrives whole where one named target would be trimmed to `a  b`. An
explicit `read REPLY` is an ordinary target and *is* trimmed, so "no names"
must stay a distinct signal, not a synthetic `REPLY` target.

The empty-line rule is per kind: bash assigns at EOF (name or REPLY) and
assigns nothing on a timeout; fdshell's named half is pinned the other way
(`run_read_empty_data_eof`), so the kind split lives in `run_read`, not in
`split_fields` (whose `num_targets >= 1` invariant the caller now guarantees).
REPLY is an ordinary variable — same trace origin as named targets, not
exported.

Pins: `safe/fdshell/src/intercept/read/tests.rs`
(`run_read_no_targets_assigns_the_raw_line_to_reply`,
`run_read_no_targets_at_eof_assigns_empty_reply`,
`run_read_no_targets_timeout_leaves_reply_untouched`) and
`safe/fdshell/tests/read.rs` (`no_names_assign_reply_the_raw_line`,
`no_names_at_eof_clears_reply`,
`an_explicit_reply_name_is_trimmed_like_any_target`,
`reply_stays_out_of_the_child_environment`).

## `PS0` is displayed, not executed, and its drawer answers are measured per stream (task #622)

bash's `NEWS` entry for 5.1 says `PS0` is *executed*; `man bash`
("expanded … and displayed by interactive shells after reading a command and before the command is executed"),
bash's own `eval.c` `reader_loop` (`decode_prompt_string` then
`fprintf(stderr, "%s", ps0_string)`) and the measured behavior all say
**displayed**: `PS0='echo FROMPS0'` prints the text `echo FROMPS0`, and a
`PS0='echo L >> /tmp/f'` never creates the file. `PS0` is the only one of the
four prompt variables that is not a prompt, and the exit-status pin is what
keeps `NEWS`'s wording from being read as a command — a real execution would
fail it, and the row is the required one.

Its drawer policy is three points the pipeline already had, measured per
stream against bash 5.3.9, and no new mechanism: the tty gate is `PS1`/`PS2`'s
— nothing off a terminal, and bash forced interactive over a pipe *does* show
it, so the gate is interactivity (bash additionally wants **stderr** a tty:
redirecting bash's stderr silences its prompts and `PS0` alike — not
implemented here, fdshell's whole gate is the cached `interactive` flag). The
`promptvars` shopt gates the expansion as it gates the two prompts and `PS4`.
The marker policy is `PS1`/`PS2`'s `Markers::Bytes`, and it is a policy about
the **record**, which is why it cannot cover the toggling arm: a toggling
`\[…\]` is consumed as a split, so fdshell writes the region's bytes
(`A\[B\]C` → `ABC`) where bash's raw display prints `A\001B\002C`, while a
stray marker keeps its readline byte in both (`a\]b` → `a\002b`). There is
**no default string** — unset and set-empty both answer nothing, so the
default `PS0` is a no-op — and the drawer writes to stderr with
**no trailing newline**. The display runs **before** the command counter
moves: bash's own comment in `reader_loop` says so and the measured `\#`
numbers agree — the display shows the number of the command it accompanies,
and a blank line gets neither a display nor a count.

Three orders are fdshell's own because its stages run at execution time, and
the pins record fdshell's answer: the display precedes a **parse-error**
report (bash shows no display for a line it cannot parse), and precedes the
**verbose echo** (bash echoes at read time, so its echo comes first — the rule
already in `safe/fdshell/src/verbose.rs`). And a `$( … )` inside `PS0` leaves
the *substitution's* status in `$?`: that is the expansion stage's rule,
shared with `PS1`/`PS2` — one fork per use — where bash keeps the command's
own status.

Pins: `safe/fdshell/src/repl/prompt/ps0/tests.rs`
(`a_set_value_is_used_verbatim`, `unset_and_set_empty_answer_nothing`,
`the_shopt_gates_the_expansion`, `a_stray_marker_keeps_its_readline_byte`,
`a_toggling_marker_contributes_no_bytes`, `off_a_terminal_answers_nothing`),
and the pty rows
`safe/fdshell/tests/repl.rs::ps0_shows_between_the_read_line_and_the_command`,
`safe/fdshell/tests/repl.rs::promptvars_off_shows_ps0_unexpanded`,
`safe/fdshell/tests/repl.rs::ps0_unset_and_set_empty_show_nothing`,
`safe/fdshell/tests/repl.rs::the_exit_status_survives_ps0`,
`safe/fdshell/tests/repl.rs::a_command_substitution_in_ps0_runs_per_use`,
`safe/fdshell/tests/repl.rs::ps0_shows_once_for_a_whole_construct`,
`safe/fdshell/tests/repl.rs::ps0_shows_the_number_of_the_command_it_accompanies`,
`safe/fdshell/tests/repl.rs::a_stray_marker_keeps_its_readline_byte_in_ps0`,
`safe/fdshell/tests/repl.rs::a_toggling_marker_contributes_no_bytes_in_ps0`,
`safe/fdshell/tests/repl.rs::ps0_is_displayed_on_the_stream_bash_uses`,
`safe/fdshell/tests/repl.rs::no_ps0_off_a_terminal`,
`safe/fdshell/tests/repl.rs::ps0_shows_before_what_the_command_itself_prints`,
`safe/fdshell/tests/repl.rs::ps0_shows_before_a_parse_error_is_reported`,
`safe/fdshell/tests/repl.rs::ps0_shows_before_the_verbose_echo`, and
`safe/fdshell/tests/repl.rs::an_inherited_env_value_reaches_ps0`.

Cross-reference (do not merge):
LESSONS: "The two escape decoders have different grammars, and the record keeps the boundary (task #616)"
(the marker byte is the drawer's answer — `PS0` is the drawer that shows the
record's bytes raw) and
LESSONS: "Test tty-gated behavior from safe-crate integration tests via `script`"
(the pty rows above; their counts include the display for the row's own
`exit`, and never a display for the read whose value was still empty).

## A pty's termios baseline is host state, so pins are deltas against a snapshot

`tcgetattr`/`tcsetattr` and `TIOCGWINSZ` live in `unsafe/sys` as
`tcgetattr.rs` and `tiocgwinsz.rs`, and each wrapper's tests drive their own
`sys::pty::openpty()` pair in their own test binary (citation line below).
Everything the pty answers is **this host's** cooked state (measured: `iflag
ICRNL|IXON`, `oflag OPOST|ONLCR`, `cflag 0xf00bf`, `lflag
ISIG|ICANON|ECHO|ECHOK|ECHOE|ECHOCTL|ECHOKE|IEXTEN`, `VMIN=1 VTIME=0`), so an
assertion on an absolute flag number is a tautology or a flake: snapshot
first, then pin the **delta** against the snapshot.

bash's readline cannot be the oracle for the editor's flag set: it saves the
original termios, applies its raw mode, and restores the original before
accepting each line, so `stty -g` answers the same baseline string both while
readline owns the terminal and while a command runs — its raw mode is
invisible to any command the shell runs, and the shell must define its own
set. What the measurement does give is which bits are observable on a pty at
all: clearing `ICANON` delivers one typed key with no Enter, clearing `ECHO`
stops the kernel echo, clearing `ISIG` passes Ctrl-C through as a raw byte
(cooked: the kernel answers `^C` and raises), clearing `IXON` passes Ctrl-S
and Ctrl-Q through (cooked: both are consumed and output stops), and
`VMIN`/`VTIME` are the read-amount knobs. Those four bits are the whole editor
set; every other bit must keep the value the caller saved, and each flag is
cleared on its own line so the mask has no `|` to move (citation below).

Two more measured pins: a **fresh** pty's `TIOCGWINSZ` answers `0 x 0`, so no
test may assume a non-zero size, and `TIOCGWINSZ` on a pipe fd answers
`ENOTTY` — not a named `SyscallError` variant, so the wrapper reports it
through `cvt`.

Pins: `unsafe/sys/tests/tcgetattr.rs` (`save_apply_round_trip_is_observable`,
`enter_raw_applies_exactly_the_measured_set`,
`restore_round_trip_returns_the_saved_mode`) and
`unsafe/sys/tests/tiocgwinsz.rs` (`a_set_size_comes_back_field_for_field`,
`a_fresh_pty_reports_a_zero_size`, `a_pipe_fd_answers_enotty`).

Cross-reference (do not merge):
LESSONS: "`|` on disjoint bit flags produces equivalent mutants" (and
LESSONS: "`cargo mutants` runs only the mutated package's own tests unless `--test-workspace true`")
— the first is why `enter_raw` clears bit by bit, the second why each wrapper
is tested in its own binary.

## The editor hardcodes its byte primitives because the crate has no terminfo, so bash is the layout oracle (task #642)

`no_std` means no terminfo, so the primitives are **hardcoded**: `\x08`,
`\x1b[C`, `\x1b[A`/`\x1b[B`, `\r`, `\x1b[K` — each one the byte bash emits on
this host, and each one every ANSI terminal understands, `TERM=dumb` and the
Linux console included.
**Insert-char and delete-char are deliberately absent** — the pair a dumb
terminal may lack — so there is one algorithm for every edit (move to the
first changed column, reprint the tail, erase what the tail left, move to the
cursor), and it has no cost optimizer: a single column is the same shape as a
hundred. The **clear** joined the set in task #645 — `\x1b[H\x1b[2J` is this
box's terminfo `clear` and both primitives are ANSI-standard, so a dumb
terminal understands them exactly as it understands the five — and Ctrl+`L` is
the first key the map bound on a byte value. That is why the golden rows pin
**fdshell's** stream and bash 5.3.9 on a real pty is the *layout* oracle only
— where the cursor lands and where the line wraps. Where the two streams
differ it is bash's `ESC[1@` or its `\r`-optimizer, never a disagreement about
the screen.

Two layout facts are measured, not inferred, and both are load-bearing for the
row count. The last column of a row is the **pending wrap**: at exactly the
screen width the cursor is already on the row below, which is why a movement
from there *begins* with a row move; model it as the same row and every
wrapped edit is off by one row. A terminal that answers `0` columns — a fresh
pty's `TIOCGWINSZ`,
LESSONS: "A pty's termios baseline is host state, so pins are deltas against a snapshot"
— lays out at **80**, so a zero size is never a zero-width layout.

And no primitive is a **bell**: bash's default `bell-style` is `none`
(`bind -v` on this box, with `prefer-visible-bell on`), so the no-op answer —
a completion with no candidates — adds no byte, and the editor emits none
there (task #647).

The buffer stores the decoder's **key-units**, not raw bytes, so no fourth
copy of the UTF-8 rule exists: the cursor is a unit index, and the display
width is the prompt width module's own per-unit answer, which is how the two
layers provably agree about a column (a unit holding the ESC byte is
zero-width, and a yanked codepoint comes back as one unit). The kill ring's
capacity is what this box answers — **ten** slots, where the readline manual
documents 64 and bash's own `bind -v` prints no `kill-ring-max` line — so the
row pins the cap, not the number; consecutive kills accumulate into one slot
newest-first (typing between them does not end the chain, a cursor movement
does).

Pins:
`safe/fdshell/src/repl/line/editor/tests.rs::the_move_keys_emit_only_the_movement`,
`safe/fdshell/src/repl/line/editor/tests.rs::a_changed_prompt_width_repaints_the_whole_line`,
`safe/fdshell/src/repl/line/editor/tests.rs::a_zero_size_terminal_is_the_measured_eighty_columns`,
`safe/fdshell/src/repl/line/editor/tests.rs::the_row_boundary_at_exactly_the_screen_width_is_the_pending_wrap_measured`,
`safe/fdshell/src/repl/line/editor/tests.rs::one_column_under_the_boundary_the_cursor_is_still_on_the_first_row`,
`safe/fdshell/src/repl/line/editor/tests.rs::word_rubout_on_a_three_row_line_walks_the_row_it_emptied`,
`safe/fdshell/src/repl/line/editor/tests.rs::the_erase_walks_the_row_the_old_display_filled_measured`,
`safe/fdshell/src/repl/line/editor/tests.rs::typing_after_a_move_at_the_end_of_the_line_appends`,
`safe/fdshell/src/repl/line/editor/tests.rs::the_codepoint_the_decoder_hands_over_is_the_unit_the_cursor_uses`,
`safe/fdshell/src/repl/line/editor/tests.rs::a_zero_width_esc_unit_is_the_agreement_between_the_two_layers`,
`safe/fdshell/src/repl/line/editor/tests.rs::the_ring_holds_the_measured_ten_slots_and_drops_the_oldest`,
`safe/fdshell/src/repl/line/editor/tests.rs::consecutive_kills_accumulate_newest_first_measured`,
`safe/fdshell/src/repl/line/editor/tests.rs::a_movement_between_kills_starts_a_new_slot_measured`,
`safe/fdshell/src/repl/line/editor/tests.rs::ctrl_l_clears_and_repaints_the_line`,
`safe/fdshell/src/repl/line/editor/tests.rs::ctrl_l_with_the_cursor_mid_line_repaints_and_returns_to_it`.

## A prompt session owns raw mode, the echo and the poll — every exit restores (task #643)

On a terminal the REPL's read is a **session**, and the session holds raw mode
for the length of one prompt: `VMIN=1`/`VTIME=0`, no
`ISIG`/`ICANON`/`IXON`/`ECHO`, and `OPOST`/`ONLCR`/`IEXTEN` deliberately
untouched — `Ctrl+V` stays the driver's `VLNEXT` quote (the editor's
primitives are measured bytes,
LESSONS: "The editor hardcodes its byte primitives because the crate has no terminfo, so bash is the layout oracle (task #642)").
Three consequences, each pinned:

- **The echo is the shell's.** Raw mode switches the kernel's off, so every
keystroke the
  editor acts on is what the terminal sees, and the accept's newline is the
session's own
  byte, rendered as CRLF by `ONLCR`.
- **Every exit restores before the answer is handed on** — the accept, the
EOF, the degraded
  path, the error. The mode the shell found is the mode a child sees, and it
is the mode the
  `ignoreeof` hint is printed in.
- **`Ctrl+D` is a key, not an EOF.** `ICANON` off means the kernel no longer
*generates* an
  EOF from it; the byte is ordinary data, and the map binds it for the
**empty** line alone —
  the editor decides the emptiness, the session decides the EOF. A key the map
leaves unbound
  does nothing, and a line with text on it stays the caller's.
- **A bound key can end a prompt from the `finish()` moment** (task #645): the
arms #643 left
  waiting at the poll and at the end of input now have their owner, and a key
decided at its own
  push is the one that reaches them. The interrupt's caret and newline are the
session's own bytes,
  written while raw mode still owns the screen, and the policy runs **after**
the restore.

Two harness facts follow, and both bit during this task: closing the harness's
stdin delivers a driver EOF only while the pty is canonical (a raw reader is
never woken by the close), and `script` forwards a write only when it has
bytes to forward — so a row that means EOF feeds the `Ctrl+D` byte, and every
pty harness that writes input paces the write at the first prompt it sees land
(the event, never a sleep). Pins:
`safe/fdshell/src/repl/line/session/tests.rs::raw_mode_is_entered_at_prompt_start_and_restored_on_accept`,
`safe/fdshell/src/repl/line/session/tests.rs::the_accept_newline_is_the_sessions`,
`safe/fdshell/src/repl/line/session/tests.rs::the_restore_happens_on_every_exit`,
`safe/fdshell/src/repl/line/session/tests.rs::ctrl_d_on_an_empty_line_is_the_sessions_eof`,
`safe/fdshell/src/repl/line/session/tests.rs::ctrl_d_on_a_line_with_text_is_still_a_noop`,
`safe/fdshell/src/repl/line/editor/tests.rs::ctrl_d_on_an_empty_line_is_the_callers_eof`,
`safe/fdshell/src/repl/line/session/tests.rs::ctrl_c_ends_the_prompt_when_the_policy_answers_struck`,
`safe/fdshell/src/repl/line/session/tests.rs::a_bound_key_after_a_pending_lead_ends_the_prompt`,
`safe/fdshell/tests/repl.rs::the_echo_is_the_editors_on_a_tty`,
`safe/fdshell/tests/repl.rs::termios_is_the_baseline_after_a_line_that_runs_a_child`,
`safe/fdshell/tests/repl.rs::termios_is_the_baseline_when_the_session_execs`,
`safe/fdshell/tests/repl.rs::the_snapshot_is_the_baseline_after_a_ctrl_c_strike`,
`safe/fdshell/tests/repl.rs::an_edited_line_runs_the_edited_text`,
`safe/fdshell/tests/ignoreeof.rs::eof_on_terminal_keeps_shell_alive`.

## The prompt session feeds the decoder one byte at a time, so the putback stays bytes (task #643)

The session hands the key decoder **one push per byte**, and what the decoder
has not decided at a yield point goes back to the shared buffer. That is the
join rule of task #630 (rule two) read literally: the putback is measured in
*bytes*, so it must be the decoder's own pending bytes and never a key's
payload — a key is a decision, and a decision cannot be re-input. The pending
state is therefore the only place raw bytes survive, and it is what makes a
sequence split across two reads complete
(LESSONS: "A chunked reader that can stop mid-chunk needs a putback buffer, keyed by source identity (task #609)").
Two measured consequences, both pinned: a well-formed sequence that arrives
**inside one read** is decided by that read — a named spelling as its key, an
unnamed one as its own bytes, one key per byte — and a run that reaches the
end of a feed decides nothing until the poll answers
(LESSONS: "The two escape decoders have different grammars, and the record keeps the boundary (task #616)").

What the two layers promise each other, pinned: a run the grammar completes
**inside one feed** is that feed's key; a run that reaches the end of the feed
decides nothing and stays pending until the poll says nothing more is ready —
and then only a run of nothing but the `ESC` has an answer, so `finish()`
decides the lone `ESC` and the rest goes back
(`safe/fdshell/src/repl/line/session/tests.rs::a_lone_escape_is_decided_when_the_poll_says_nothing_is_ready`);
a sequence split across feeds **completes on the next feed**, which is why the
session keeps feeding rather than answering
(`safe/fdshell/src/repl/line/session/tests.rs::an_unterminated_escape_waits_for_the_next_read`);
and a run cut short by a byte the grammar does not accept is decided as
**unknown** — its own bytes, one key per byte — which is the boundary the two
decoders agreed on
(LESSONS: "The two escape decoders have different grammars, and the record keeps the boundary (task #616)").
The editor's buffer stores the decoder's key-units, so the putback is the only
place raw bytes survive; nothing rests in the reader or the decoder at a yield
point
(`safe/fdshell/src/repl/line/session/tests.rs::nothing_rests_in_the_reader_or_the_decoder_at_a_yield_point`).

## The history list has one owner, and its readers take data (task #644)

The list lives in one `ShellState` field and only
`safe/fdshell/src/history.rs` and its `safe/fdshell/src/history/persist.rs`
touch it; every other reader reaches it through that module and takes
**data, not a borrow** — the editor walks a snapshot `Vec`, the prompt's `\!`
reads the length, and the append path's boundary is a **count** of the entries
the startup read put in, moved by the same trim that bounds the list, because
a borrow cannot outlive a record. That is the general recipe
(LESSONS: "Test tty-gated behavior from safe-crate integration tests via `script`")
applied to a new subsystem: the state is data a unit test reaches in-process,
so the policy rows need no tty and no filesystem
(`safe/fdshell/src/history/tests.rs::the_snapshot_is_data_not_a_borrow`,
`safe/fdshell/src/history/file/tests.rs::the_default_replaces_the_content`).

The same entry's pty rule bit here in a new shape: a row may not assert on
anything that lands **after** its bounded event, and a file the shell writes
at exit is exactly that when the event is an EOF byte — closing the pty's
input lets `script` leave first and the shell dies before its write. The fix
is the event itself: end such a row by the child's own exit, and keep the
pty's input open until then, so nothing external kills the shell mid-write
(`safe/fdshell/tests/history.rs::run_tty`,
`safe/fdshell/tests/history.rs::end_of_input_writes_the_list_at_the_end`).

## The map binds a key on its byte value; the trap table decides what Ctrl+C means (task #645)

bash's `bind -p` has **no** `C-c` entry at all — readline answers the
interrupt key itself — which is why fdshell's binding lives on the byte value
in the map, and why the map's answer there is only a **flag**: the editor is a
pure state machine and owns no policy. The decision is the **trap table's**,
read as data, and the table answers three ways — the ignore form is silence
(no caret, no newline for the key, and the line continues), the default and an
action are a strike (caret, newline, the action, `$?` 128+`SIGINT`), with the
buffer abandoned and a fresh empty prompt measured on this host. The caret is
the **shell's** echo because raw mode took the kernel's, the newline is the
session's own byte, and the trap runs at the prompt's safe point **after** the
restore — never a forked child inside raw mode. The self-`kill` inside the
strike is not decoration: it is the one mechanism the sigaction machinery
documents
(LESSONS: "The deferred trap executor is the only runner; handlers flag, tables store"),
and the answer under an ignore is a raise the kernel discards, which is
exactly why `$?` survives it. A **delivered** signal is where the shells part
ways: the blocked prompt read did not answer the interruption in the measured
shape (measured, with the disposition installed, and no code pretends it
does), so the handler only flags and the action waits for the next command
boundary while the typed line survives — `POSIX_COMPATIBILITY.md` owns that
wording.

Pins:
`safe/fdshell/src/interrupt/tests.rs::the_table_answers_for_int_and_the_answer_is_the_decision`,
`safe/fdshell/src/interrupt/tests.rs::the_struck_answer_sets_the_number_bash_measures`,
`safe/fdshell/src/interrupt/tests.rs::the_raise_goes_through_the_handler`,
`safe/fdshell/src/repl/line/editor/tests.rs::ctrl_c_is_the_sessions_answer_not_the_editors`,
`safe/fdshell/src/repl/line/editor/tests.rs::the_map_names_the_keys_its_owners_bind`,
`safe/fdshell/src/repl/line/session/tests.rs::ctrl_c_ends_the_prompt_when_the_policy_answers_struck`,
`safe/fdshell/src/repl/line/session/tests.rs::ctrl_c_is_silent_when_the_policy_answers_silence`,
`safe/fdshell/tests/repl.rs::ctrl_c_at_an_empty_prompt_is_the_shells_answer`,
`safe/fdshell/tests/repl.rs::ctrl_c_mid_line_abandons_the_buffer`,
`safe/fdshell/tests/repl.rs::a_delivered_signal_runs_the_action_at_a_boundary_and_leaves_the_shell_alive`,
`safe/fdshell/tests/trap.rs::a_trapped_ctrl_c_echoes_the_caret_then_runs_its_action`,
`safe/fdshell/tests/trap.rs::an_ignored_ctrl_c_adds_nothing_and_the_line_continues`.

## A pty golden row pins only what the row itself caused (task #648)

A golden pty row asserts one `contains` on a segment that starts at a prompt
its **own** settings produced. The harness paces its write at the first prompt
(LESSONS: "Test tty-gated behavior from safe-crate integration tests via `script`"),
so that prompt — and the echo of the row's own `stty rows/cols` line — sit at
the seed layout, which is host state and never a baseline. The row's own size
takes effect at the **next** prompt: the layout width is read per prompt at
the session's seam (`src/repl/line/session/tty.rs`) while the
`COLUMNS`/`LINES` cache refreshes at the command boundary (`src/winsize.rs`),
so a resize is visible from the next prompt on. The row pins the wire, not
which of the two sites answered.

Inside the segment the **counts** are the pins, because they are arithmetic
over the row's own prompt and the row's own width: the run of rights is the
prompt's display width, a row move exists only if the line wraps at that
width, and the erase walk covers every row the old display filled — the
pending-wrap position counts as a row, so a line of exactly two widths erases
three. Single-byte keys only (an escape-sequence key is safe only where the
whole input lands in one read), and the row ends with `exit`, so the exit is
the event.

bash 5.3.9 stays the layout oracle, and its agreement has a measured edge:
where a prompt's style sits **inside** a `\[…\]` region the two shells land
the cursor on the same column (measured), and where the prompt is plain text
they walk the same rows; but a prompt escape **outside** the region is where
the width rules part — bash counts the source characters of `\e[0m` (measured:
`X\e[0m` puts bash's cursor at column 5 and fdshell's at 1, a region-only
prompt puts both at 1), which is the rule fdshell's width module already pins
(LESSONS: "The editor hardcodes its byte primitives because the crate has no terminfo, so bash is the layout oracle (task #642)").
So a golden row states what bash measures for the same layout, and pins
fdshell's own counts.

Pins:
`safe/fdshell/tests/repl.rs::a_styled_prompt_an_edit_and_the_cursor_are_one_golden_stream`,
`safe/fdshell/tests/repl.rs::a_non_printing_region_costs_no_columns_in_the_drawn_stream`,
`safe/fdshell/tests/repl.rs::ctrl_l_at_a_row_set_width_repaints_the_wrapped_line`,
`safe/fdshell/tests/winsize.rs::the_line_rewraps_at_the_width_the_row_set`.

## `$RANDOM` answers a draw only while the name is registered (task #651)

The name is a **dynamic** one, and the registration is data on the state, not
a latch: the shell starts with it on, `unset RANDOM` turns it off, and
re-assigning does **not** turn it back on (measured:
`RANDOM=7; unset RANDOM; RANDOM=7; echo $RANDOM` prints `7`, and `set -u`
reports the read before that). While the flag is on, the parameter gate claims
the name and every reference is a draw, so `set -u` has nothing to report;
once it is off, the name is an ordinary variable and the store answers
instead.

`unset RANDOM` does **not** reseed *visibly*, which is the part a task text
can get wrong: bash's detach callback does reseed its generator, and nothing
observes it — the observable is the name stopping being special. A quotation
from bash's source is not a measurement; pin what the shell prints (and name
the mode when the rc is part of the row, per
"Bash's `-c` mode exits 127 on an unbound-variable expansion error; script mode exits 1").

Pins: `src/random/tests.rs::deregister_stops_the_gate_claiming_the_name`,
`src/state/tests.rs::only_a_random_unset_ends_the_registration`,
`src/substitute/resolve/param_name/tests.rs::the_gate_claims_the_name_only_while_registered`,
`tests/random.rs::unset_random_stops_being_special`,
`tests/random.rs::set_u_bails_after_unset_random_and_the_modes_keep_their_rc`.

## Only a seeded generator has pinnable numbers (task #651)

A row about a random source pins **properties** — the range, the format,
"two runs of this differ" — and never a value, because the seed is the only
state a test controls. The value pins seed first (`RANDOM=5` seeds; fdshell's
own numbers are then stable across runs and processes), and a cross-process
determinism row is the strongest form of the rule: the same seeded script, run
twice, byte for byte. A determinism row and a randomness row must not be
merged into one test: the first asserts equality and would pass for a
generator that never advances, the second asserts difference and is luck on a
single draw — pin a **tuple** of draws, so the collision odds are the product,
and leave the single-draw coincidences to properties
(LESSONS: "A mutant "caught" by a flaky test is a false kill — re-run the gate honestly after fixing the test").

Pins: `src/random/tests.rs::seeded_determinism_pins_the_sequence`,
`src/random/tests.rs::range_over_a_fixed_seed`,
`src/random/tests.rs::the_entropy_path_is_fresh_each_call`,
`tests/random.rs::a_seeded_run_is_byte_identical_across_two_runs`,
`tests/random.rs::the_range_holds_over_two_hundred_draws`.

## Every arm of a gate-claimed name answers the parameter layer (task #659)

The gate in `src/substitute/resolve/param_name.rs` answers the plain-name
reference paths — bare `$name`, `${name}`, the colon and pattern families —
because those go through the shared lookup, and since task #659 it answers
**every** arm: `resolve.rs::var_value`, the one lookup arithmetic, the `${#…}`
length arm, the indirect arm, tilde/`cd`/`HOME`, the prompt readers and `history`
meet, consults the gate first. `${#RANDOM}` measures the drawn number and
`$((RANDOM))` is the draw. The two rows the lookup cannot reach — the `set`
listing and `export NAME` — read the **record** the draw leaves behind, which is
what bash shows there (LESSONS: "A rendered value has no borrowable home, so the
record is the observable").

The divergence this entry used to record was the shape of the two lookups, not
drift: the shared one returns owned values because a rendered value has no home
to borrow from, and `var_value`'s borrow is exactly what kept the store arms
answering the store. Task #651 left those arms on the store deliberately and
pinned them; task #659 moved them, and the measurement moved them too (bash
5.3.20 on this host, 2026-12-16, four rows: `${#RANDOM}`, `$((RANDOM))`, the
listing after a read, `export RANDOM`). The shape lesson survives for the next
name added to the gate: audit **which** arms read which layer, because an arm
that reaches a name through the store still answers the store, and the pin moves
with the arm. A rendered special name (`PIPESTATUS`, task #652) is the standing
case: the store holds nothing for it, so its store-reading arms answer `0`.

Consequence for the next name added to the gate: every arm answers the draw, so
its tests pin the draw on all of them and the README says which number is whose —
bash agrees with the draw on none of the numbers, since its numbers come from its
own generator. Cross-reference the
mechanism entries:
LESSONS: "Special parameters render values, so the shared lookup returns owned `ShortCStr`s"
and
LESSONS: "The nounset rule is operator-family-dependent, the indirect rule is not".

The length arm was the one arm that answered without consulting the identifier
predicate, so a name the program would reject (`${# }`, `${#a b}`, `${#x:-y}`)
reached the store as a plain name; task #706 closed that: the arm now runs the
identifier predicate before the store, so a name that is neither a parameter name
nor an identifier bails `{name}: invalid variable name` at rc 1 (bash's rc, its
own wording) and the store row is **plain identifiers** plus `RANDOM` (which
answers the draw through `var_value`, task #659). An **array shape** still answers
before the guard (`${#a b[@]}` is `0` rc 0 where bash bails), and the wording
divergence is documented in the README's bullet. Every row of that family is
documented once (README *Parameter expansion*) and pinned twice, in integration
bytes and at helper level.

Pins:
`src/substitute/resolve/param_name/tests.rs::dollar_and_braced_reference_answer_the_seeded_draw`,
`tests/random.rs::the_length_arm_answers_the_length_of_the_draw`,
`tests/random.rs::arithmetics_bare_name_answers_the_draw`,
`tests/random.rs::the_indirect_arm_answers_the_draw`,
`tests/random.rs::the_set_listing_answers_the_recorded_draw`,
`tests/random.rs::an_explicit_export_exports_the_draw`,
`tests/unset_expand.rs::an_invalid_length_name_bails_where_bash_rejects_it`,
`tests/unset_expand.rs::an_invalid_length_name_bails_under_nounset`,
`tests/unset_expand.rs::special_parameter_lengths_answer_the_parameter`,
`src/substitute/tests.rs::the_length_arm_rejects_a_name_that_is_not_an_identifier`,
`src/substitute/tests.rs::the_length_arm_answers_the_drawn_length`.

## A rendered value has no borrowable home, so the record is the observable (task #659)

A draw is computed under a shared borrow of the state, so it cannot be written
into the `strings` map (that sits behind `&mut`) and `Cell<ShortCStr>::borrow()`
needs `Copy` (verified on the pinned toolchain). The observable is therefore a
**record**: one `RefCell<ShortCStr>` field beside the seed, written by every
reference (`RefCell::borrow_mut` takes `&self`), empty before the first draw — a
draw always renders at least one byte, so empty is the sentinel.

The record is what the readers that cannot reach a lookup show, and it is the
right value because bash updates the variable on each reference and `set` shows
that value without drawing (measured: two reads leave the last draw listed, and
a third `set` repeats it). `export NAME` is itself a reference, so it draws and
exports the draw (measured: the sequence advances past it). A forked child
inherits the record, which is bash's measured subshell row — the fork rule
reseeds the generator and leaves the record alone.

The record is **not** a second source of truth for the name: the strings row keeps
the assigned bytes, the parameter layer answers every lookup, and the record is
read only where the gate claims the name and a draw exists. Exotic store readers
that bypass all three (`state/frames.rs`'s `local` save, `run_env/apply/save.rs`,
`child/explain.rs`) keep answering the stored bytes.

Pins: `src/random/tests.rs::a_draw_records_its_value`,
`tests/random.rs::the_set_listing_answers_the_recorded_draw`,
`tests/random.rs::an_explicit_export_exports_the_draw`.

## bash regenerates `PIPESTATUS` after every command; a write is unobservable, not an error (task #652)

The array is rebuilt after **every** command, not only after a pipeline: every
status write in the shell — the pipeline reap, the single-command writers, the
`wait` arms, the async-job writers — funnels through the two doors in
`src/state/setters.rs` (`record_status` clears the prefix,
`record_pipeline_statuses` splits it and keeps the last element as
`last_status`). A write to the name is therefore invisible: `PIPESTATUS=x`,
`=(a b)`, `[0]=9`, `+=(7)` and `unset` land nowhere, **silently at rc 0**. The
store's writers drop the name; its readers answer it.

The name is *not* bash-readonly — `readonly -p` does not list it; explicitly
running `readonly PIPESTATUS` does turn a later assignment into a
`readonly variable` report (fdshell has no `readonly` builtin, so that half
stays unmeasurable). The task text called the assignment an error; the
measurement says rc 0 and silence, and the pins follow the measurement
(LESSONS: "Verify bash's real output before pinning a test, not the task text").

Pins: `tests/pipestatus.rs::writes_land_nowhere_silently_at_rc_0`,
`tests/pipestatus.rs::unset_takes_nothing_away`,
`src/state/shell_arrays/pipestatus/tests.rs::the_single_status_door_empties_the_prefix`,
`src/state/shell_arrays/pipestatus/tests.rs::the_readers_answer_the_name_and_the_writers_drop_it`.

## A special array name is answered by the store layer, so the read arms come free (task #652)

Every array read already funnels through two functions in
`src/state/shell_arrays.rs` (`elements_of`, `holds_str_array`), so a new
special name needs exactly one arm each — and the braced arms, the `${#…[@]}`,
`[idx]` and colon-family arms then agree for free, including the two join
rules
(LESSONS: "`$@` has two join rules, selected by the trigger byte's quote bit")
and `set -u`, which sees the name as always set while an unresolved `[idx]`
still bails. The rules live in the submodule
`src/state/shell_arrays/pipestatus.rs` (the `random.rs` shape), which renders
each status through `exit_code()`.

What the store cannot answer is what gets touched: the owned element
(`src/substitute/array_fields.rs::element_value` routes through `elements_of`
and `get`, never indexing) and the **bare name**, which needs an owned arm
because the shared lookup returns owned values
(LESSONS: "Special parameters render values, so the shared lookup returns owned `ShortCStr`s").
Everything else that reads the store keeps answering the store, and the store
holds nothing for a name that is only rendered — `${#PIPESTATUS}`,
`$((PIPESTATUS))`, the indirect arm, the `set` listing, `export NAME` — so
those are its divergences
(LESSONS: "Every arm of a gate-claimed name answers the parameter layer").

Pins:
`src/state/shell_arrays/pipestatus/tests.rs::a_pipeline_renders_every_stage_in_order`,
`src/state/shell_arrays/pipestatus/tests.rs::a_signal_death_renders_as_128_plus_n`,
`src/substitute/array_fields/tests.rs::the_special_name_reads_through_the_same_arms`,
`tests/pipestatus.rs::the_two_join_rules_hold_for_the_special_name`,
`tests/pipestatus.rs::the_name_is_not_exported`,
`tests/pipestatus.rs::pinned_as_measured`.

## `local` shadows a special name in bash (task #652)

Bash's special arrays are ordinary array variables with a generator attached,
so a function's `local PIPESTATUS=q` wins and
`f(){ local PIPESTATUS=q; echo "$PIPESTATUS"; }; f` prints `q`. Here the name
is answered by the store layer's array arm, which is not scope-aware — `local`
writes the scalar table, and `export NAME`/the `set` listing read that same
table — so the local changes nothing for the name. Pin the divergence rather
than teaching `local` about special names: the shadowing rule belongs to
`local`, the name belongs to the store.

Pins: `tests/pipestatus.rs::pinned_as_measured`.

## The prompt-time namespace splits: prompt strings are displayed, `PROMPT_COMMAND` is executed (task #653)

The names bash reads at prompt time fall on two sides of one line, and the
side decides what a value *does*: `PS1`/`PS2`/`PS4`/`PS0` are **displayed**
(the entry above owns that half; `PS0`'s display is never a command), while
`PROMPT_COMMAND` is a **command list the shell runs** — bash's `evalstring` at
the top of the read loop — before it expands `PS1`. That difference is the
whole mechanism: an executed value's own commands land in `$?` and
`${PIPESTATUS[*]}` before the prompt is expanded, so a decorator that needs
the previous status must save it inside the hook (`_status=$?` first, the
reference decorators' shape), and the hook's printed bytes stay on the stream
and never enter the prompt record, so they cost no columns in the width the
record decides. The hook's own text is parser input, so the echo layers reach
it too: with `set -v` on, the hook text is echoed and its printed line follows
it, both ahead of the prompt — both shells identical (measured).

The hook sits **ahead of** the byte pipeline, so decoding, markers and width
are untouched; it runs in the expansion stage, before the prompt session
enters raw mode, so no hook child inherits raw mode (measured: a hook's
`stty -g` answers the pre-session snapshot). Its gates are the drawer's, with
one execution-born exception: the tty gate applies — bash runs the hook only
in an interactive shell, and a `bash -c` run with the value in the environment
answers silence — while the `promptvars` shopt does **not** gate the hook,
because it gates expansion, not execution. Unset answers nothing; a value set
empty answers nothing and leaves `$?` alone (bash requires a non-null value),
so no fork either.

bash's array form and the scalar are one namespace (task #422): elements run
in index order, the scalar is index 0, a sparse store runs only what it has,
and an empty element runs nothing.

The divergence is what happens **after** the run: bash puts `$?` and
`${PIPESTATUS[*]}` back (measured), fdshell lets the hook keep what it
changed, so the prompt's own expansion reports what the hook left. A failing
element is reported, the shell keeps prompting (a prompt can never end a
session), and the **next** element runs. `set -e` is the existing layer's
rule, unchanged: bash ends the shell at a failing hook command where an
interactive fdshell prompts on. Pins record fdshell's answer.

Pins: `safe/fdshell/src/repl/prompt/command/tests.rs`
(`unset_answers_nothing`, `a_set_empty_value_answers_nothing`,
`the_scalar_form_is_the_plain_string`, `the_array_form_is_index_order`,
`the_scalar_is_index_zero_of_the_array`,
`a_sparse_store_answers_only_its_elements`, `an_empty_element_runs_nothing`,
`the_gate_is_the_cached_interactive_flag`,
`promptvars_does_not_gate_the_hook`), and the rows in
`safe/fdshell/tests/repl.rs`:
`the_hooks_printed_line_lands_before_the_prompt_it_precedes`,
`the_array_form_runs_its_elements_in_index_order`,
`the_hooks_printed_bytes_never_join_the_prompt_record`,
`the_hook_is_given_the_previous_command_s_status`,
`the_hook_runs_only_in_an_interactive_shell`,
`a_failing_hook_is_reported_and_the_shell_keeps_prompting`,
`promptvars_off_does_not_gate_the_hook`, `a_blank_line_gets_its_own_hook_run`,
`the_hook_does_not_run_before_the_continuation_prompt`,
`a_hook_child_answers_the_termios_snapshot_the_session_found`,
`a_failing_hook_command_under_errexit_keeps_prompting`,
`the_hook_the_ps0_display_and_the_verbose_echo_are_one_command_s_chain`,
`the_save_first_rule_answers_past_the_hook_s_own_failing_command`,
`the_hook_line_costs_no_columns_in_the_editor_layout`.

Cross-reference (do not merge):
LESSONS: "A pty's termios baseline is host state, so pins are deltas against a snapshot"
(the snapshot the hook's own child answers) and
LESSONS: "Test tty-gated behavior from safe-crate integration tests via `script`"
(the pty rows above; the counts they document include the pty's echo of the
typed line).

## The prompt layer reports what it detects; the capture counts bytes and waits for every holder (task #655)

A decorator run inside `PS1` has five ways to end and each draws something
different, so the layer that runs it states the rules. A non-zero exit and an
empty run are answers, not errors — the prompt draws exactly what the
decorator printed (empty included), nothing is reported, and the status lands
in `$?` through the existing expansion-stage rule; bash agrees on both halves.
What bash leaves silent, fdshell does not: a run that ends on the
**signal-death rendering** (`128 + n`) or on the `timeout` bound's status is
**reported** and the prompt still draws what it printed and keeps prompting.
The report lives at the prompt layer because that is the layer that detects it
— the same reason the set-`u`, unclosed and over-cap rows report there — and
it is keyed on the *rendering*, because the rendering is all this layer can
see: `exit_code()` renders `128 + n` for a killed child, so a decorator that
exits with a number in the band is reported too, and `$?` cannot tell them
apart either. A plain exit code below the band stays unreported; the boundary
of the band is its first number, so the comparison's equality case does
something.

The budget is **bytes**, the configured capture limit, not display columns:
the width math counts display and the cap counts bytes, which is why an
ANSI-heavy decorator can pass one and fail the other. Over cap keeps its rule
on both paths — the `$( … )` in `PS1` and the same shape inside
`PROMPT_COMMAND`, where the hook stops at the failing command.

Completion is an **EOF gate**: it waits for every holder of the capture pipe,
so any decorator that leaves a holder open — its own background child, a
forked probe — holds the prompt until that holder exits, and the straggler's
bytes join the answer. That is why a decorator must be bounded (`timeout`
bounds its direct child only — a grandchild holder is not bounded by it) and
why a runtime that may leave holders open must be backgrounded and bounded by
the `wait … after N` arm instead of captured synchronously: the shell must not
sit forever on a decorator that answered everything but will not close.

Inside a prompt run the quote characters are data and do not protect, so a
`$$` or `$PPID` anywhere in the run — including inside `$( … )` — is answered
by the **main shell**, not by the substitution child; a row or decorator that
addresses a pid that way can kill the shell drawing it. Address the intended
pid explicitly, and prefer shell-internal means over an external `kill` (the
nix sandbox PATH has no `/bin/kill`).

Pins: `safe/fdshell/tests/repl.rs`
(`a_decorator_that_exits_nonzero_draws_what_it_printed`,
`a_decorator_that_prints_nothing_draws_an_empty_prompt`,
`an_over_cap_capture_in_the_hook_is_reported_and_the_prompt_keeps_drawing`,
`a_decorator_killed_by_a_signal_is_reported_and_draws_what_it_printed`,
`a_decorator_that_leaves_a_holder_open_answers_after_it_exits`,
`a_hung_decorator_bounded_by_timeout_keeps_prompting`,
`the_timeout_bound_reports_the_decorator_it_killed`),
`safe/fdshell/tests/cmd_subst.rs`
(`a_signal_death_keeps_the_printed_bytes_and_the_signal_half`,
`the_timeout_bound_answers_124_through_the_capture`,
`completion_waits_for_every_holder_of_the_capture_pipe`),
`safe/fdshell/tests/wait.rs::an_answered_decorator_that_wont_close_is_answered_by_the_after_arm`,
`safe/fdshell/src/cmd_subst/tests.rs::a_killed_child_keeps_its_bytes_and_the_signal_half`,
and `safe/fdshell/src/repl/prompt/render/expand/tests.rs`
(`a_run_whose_substitution_was_killed_reports_the_variant`,
`only_the_band_and_the_bound_report`,
`a_carried_status_is_not_reported_twice`).

Cross-reference (do not merge):
LESSONS: "Test tty-gated behavior from safe-crate integration tests via `script`"
(the pty rows above; the counts they document include the pty's echo of the
typed line) and
LESSONS: "Pre-writing more than 4 KiB into a fresh pipe can deadlock under system pipe-page pressure"
(the capture pipe's own limits, which the byte budget and the EOF gate sit
on).

## `exec`'s command-omitted rule does not require redirections, and an alias is no licence to drop an operand rule (task #625)

`exec` with **no operands** — with or without redirections — is POSIX #2.9's
command-omitted rule: the redirections are applied to the shell's own
descriptors, the status is **0**, and the shell continues. Reading `exec` as
merely an alias for `become` does not license handing back `become`'s
missing-argument error: `become` is fdshell's own verb, has no POSIX
counterpart and keeps it, while `exec` had the rule already — for the row
*with* redirections. The guard that demanded a non-empty redirect list sent
the no-operand, no-redirection row down the replace path, where every report
is terminal because that path exists to replace the process image: the shell
printed `missing argument`, exited **1**, and the rest of the script never
ran. bash measures `exec; echo rc=$?` as `rc=0` with the script running, and
`POSIX_COMPATIBILITY.md` keeps the rule that a gap merely not implemented is a
bug, not a design divergence.

Pins: `safe/fdshell/tests/readme_example.rs`
(`exec_no_operands_is_a_no_op_at_status_zero`,
`exec_no_operands_sets_the_status_to_zero_after_a_failure`,
`exec_no_operands_lets_the_shell_continue`, and the `become` control
`become_no_args`), and the redirect row
`safe/fdshell/tests/redirect.rs::space_separated_redirect_after_exec`.

## A maintained exported name writes both stores (task #656)

`COLUMNS`/`LINES`, `PWD` and `SHLVL` are the same mechanism: the shell
maintains a name and exports it, so it lives in **both** stores that own
visible names — a row in the variable store and a row in the export table,
written the way the `export` builtin writes one — and the existing
child-environment path ships it through the per-name filter, with no new path
and no second table (the shape `safe/fdshell/src/winsize.rs` documents: one
fact, one owner). The **syscall stays out of the decision half**: the rule is
a function that takes the answer as data, so every row of the measured table
is pinnable in-process, and only the two call sites are allowed to run the
syscall.

The split behind `PWD` is three consumers and three sources, one writer each,
and it must stay that way: the printed path is `getcwd`
(LESSONS: "The cwd's printable path is `getcwd`, not its `Origin`"), the
prompt's `\w` is provenance
(LESSONS: "The prompt's directory display is provenance; the printed one is `getcwd`"),
and the *variable* is `getcwd` at write time — the seed at startup and the
refresh after every `cd`. They can only part on a path reached through a
symlink hop, and `cd`'s `O_NOFOLLOW` open refuses one, so fdshell never takes
such a hop and the two agree everywhere else; bash keeps the logical value it
was handed, which is the pinned divergence.

bash's measured asymmetry is the reason the refresh writes **both** rows and
not just the value: `unset PWD` takes the name and its export attribute, and
the next `cd` revalues it without re-exporting it (measured — the child row
stays gone), while a name the row never set is already bound to `getcwd` by
bash's own startup seed and ships normally. fdshell's rule has no such
asymmetry, so the `unset`-then-`cd` child row is a pinned divergence and every
other row of the table is byte-identical.

`OLDPWD` is the same mechanism at a third name (task #666): its value is the
previous cwd's **printed** path, captured by `cd` **before** the move and written
to both rows on every successful move (XCU `cd` requires the set once `PWD` is
set). It has **no startup seed** — bash measures the name unset at a clean
startup, and blanks an inherited row there (2026-12-16) — a failed move writes
nothing, the `unset`-then-`cd` child row is the same asymmetry, and `cd -` keeps
reading the `%OLDCWD` fd variable, never the name.

Pins: `safe/fdshell/src/envvars/tests.rs`
(`the_seed_writes_both_names_to_both_stores`,
`refresh_oldpwd_writes_both_rows`, `a_missing_old_path_writes_nothing`,
`the_seed_leaves_oldpwd_unset`,
`unset_pwd_then_the_refresh_writes_both_rows_again`,
`unset_oldpwd_then_the_move_writes_both_rows_again`,
`insert_cwd_seeds_both_names`), `safe/fdshell/src/cd/tests.rs`
(`a_successful_move_writes_oldpwd_to_both_stores`) and
`safe/fdshell/tests/envvars.rs`
(`unset_pwd_leaves_nothing_and_a_cd_brings_it_back`,
`oldpwd_is_the_previous_cwd_of_every_successful_move`,
`export_pwd_of_a_name_with_no_row_ships_the_seeds_answer`,
`a_provenance_only_move_writes_the_printed_path_too`,
`an_inherited_logical_path_is_a_pinned_divergence`).

## `SHLVL`'s increment is a startup rule, not a per-fork rule (task #656)

The shell parses the row it **inherited** and takes `parsed + 1`, at startup
only; nothing else ever moves the number. That is the same rule `FDSHELL_PID`
and `FDSHELL_SOCKET` express for the child: the child shell is what
increments, so a `$( … )` child — a fork that copies the state without an
`exec` — answers the parent's number unchanged (measured in both shells), and
only a nested shell process adds one.

The parse is **strict base-10 decimal over the whole value**, and
`parse_base0_int` / `parse_base0_uint` are the wrong helpers here: bash's
`010` measures **11** (decimal, not octal) while its `0x10`, `3abc` and empty
rows all answer `0 + 1`. A value bash reads and fdshell does not is a pinned
divergence rather than a bug to chase — `INT_MAX` (bash 0, fdshell
2147483648), the negative rows, and the `+` / whitespace-padded rows —
matching the `PROMPT_DIRTRIM`'s ellipsis has two thresholds precedent, which
already refuses surrounding whitespace.

The nested shell is **parity**, not a divergence: under the recipe this
entry's pty row uses — an interactive bash under a pty, a **single-quoted**
child script, `SHLVL=5` — bash answers `6`, `6`, `7`: its own number, the
`$( … )` fork's unchanged copy, and one more for the nested shell, exactly
what fdshell pins. A shell with no inherited row gives `1`, then `2` for the
shell it starts — the same in both shells, and it settles the point on its
own: if bash handed a child the row it had inherited, the nested shell would
answer `1` there. Re-measure with the recipe named here, because the shape is
what decides the answer: a double-quoted child script has its `${SHLVL}`
expanded by the *outer* shell before the child runs, and a run taken through a
capture does not behave like a direct child — both said `6 / 6 / 6` here once,
and that artifact is what had made this row look like a divergence.

Pins: `safe/fdshell/src/envvars/tests.rs`
(`the_level_is_the_parsed_number_plus_one`, `a_negative_row_answers_one`,
`whitespace_and_a_plus_sign_answer_one`,
`the_int_max_row_answers_the_next_number`) and the pty row
`safe/fdshell/tests/envvars.rs::a_nested_shell_adds_one_and_a_command_substitution_does_not`
(LESSONS: "A pty golden row pins only what the row itself caused").

## `export` expands the declaration's value through the assignment substitution pass; the name stays as written (tasks #635, #667)

`export x="$(echo OUT)"` stores `OUT`, quoted and unquoted alike, exactly like
a plain `x="$(echo OUT)"` assignment (measured against bash 5.3.20 on this
box). The mechanism is which intercepts own a substitution pass: `hash`, `cd`,
`source`, `set --` and `local` each expand their words before touching the
store, while `export` did not — `handle_export` split `cmdline.args` on the
first `=` and stored the raw word, so a ported bash init had to assign and
then export (task #635's record, and the reason the starship script shipped
the two-statement shape). Task #667 closed that by giving the
**declaration's value** the expansion a plain assignment gives it:
`intercept/exports.rs` splits each operand at the `=` and runs
`substitute_arg` on the value with **its own** mask and zero-byte spans sliced
at that `=` (`parse/envassign/value.rs` is the one place the `name.len() + 1`
offset exists), then traces it with `run_origin::assign_origin` so `explain`
names the value's own source. The expansion runs **before**
`cell.borrow_mut()` — the substitution forks and `assign_origin` reads state,
so a borrow cannot span it.

The **name** stays as written: `export "$n"` with `n=x-y` names `$n`, and a
bare `export $n` is untouched — task #166's record, and whole-word expansion
is still an open decision. The value's mask is why `export x="a\bc"` keeps its
backslash (task #217) and why `export x=~` expands while `export x="~"` does
not. The call's status is the builtin's, never the substitution's: the
substitution runs and records its status, then `run_export` overwrites it, so
`export x=$(false); echo rc=$?` is `rc=0` in both shells — which is also why
the old rc pin could not see the bug, since an unexecuted substitution leaves
`rc 0` too. `declare`/`readonly` are still not intercepts at all and fall
through to `$PATH`.

Pins:
`safe/fdshell/tests/envvars.rs::an_export_declaration_expands_its_value_like_an_assignment`
(every arm of the expansion, the child row, the in-function row, the `explain`
trace, the rejected name named with its expanded value) beside
`safe/fdshell/tests/envvars.rs::a_rejected_export_name_prints_bashs_line_and_moves_the_status`,
the rc pin
`safe/fdshell/tests/cmd_subst.rs::a_command_substitution_updates_the_exit_status`,
and the script's one-statement shape
`safe/fdshell/tests/starship_init.rs::the_session_key_comes_from_starship_session`
beside `::an_inherited_session_key_is_kept`.

## A real decorator answers through host channels, so a pty row states every one it depends on (task #636)

`safe/fdshell/tests/starship_pty.rs` is the first pty suite that drives the
**installed** decorator rather than a shaped one, and the decorator's answers
arrive through channels the harness owns. Config comes by two of them —
`$HOME` discovery and `STARSHIP_CONFIG` — and both are names the shell ships
to a child (measured, README "The names a decorator reads reach the child"),
so an ambient one silently outranks the row's scratch config: a row that wants
a controlled render states **both** names, pointing at the same scratch file.
The other channel is starship's own shell-exec (`custom`) modules: under a pty
a real starship answers them **empty** — it does not run the command even as a
child of the shell — so a controlled render drives only modules starship
answers by itself (`env_var`, `format` text, `status`). A marker fed through a
custom command would pin starship's exec path, not fdshell's behaviour.

From that, the pinning rule the file follows:
**pin facts, not whole renders.** Starship's own default strings are quoted
only where the row's point *is* the real default — `TERM=dumb`'s answer and
the built-in continuation render — and everything else runs through a
controlled config, so a starship version bump can move one row and not all
ten.

And the install gate: a row that needs a third-party tool **probes** it
(`--version`) and skips with an `eprintln!`, so a plain `cargo nextest run`
stays green on a box without it; wiring the tool into `nativeBuildInputs`
(`package.nix`, the `doTests || doCoverage` line) is what makes
`nix flake check --build-all` the enforcement point. The skip idiom is
`safe/fdshell/tests/redirect.rs` and `safe/fdshell/tests/openat2_path.rs` are
the precedent; the harness's own tool lookup goes through the inherited `PATH`
because two rows name their own.

Pins: `safe/fdshell/tests/starship_pty.rs`
(`the_drawn_prompt_carries_the_decorators_raw_ansi`,
`the_names_a_decorator_reads_reach_the_child`,
`the_status_and_pipestatus_survive_the_pre_prompt_hook`,
`a_decorator_killed_by_the_scripts_bound_draws_what_it_printed`) beside the
in-process layers it cross-references: `safe/fdshell/tests/starship_init.rs`,
`safe/fdshell/tests/envvars.rs`, `safe/fdshell/tests/repl.rs`, and
LESSONS: "Test tty-gated behavior from safe-crate integration tests via `script`",
"A pty golden row pins only what the row itself caused".

## The env form of the hand-off names the child's own dup, and a denied name means no dup (task #670)

`FDSHELL_DIRFD` is the env form of the fd hand-off (README), and like the two
injections beside it its value is the number **the receiver** holds: the `dup`
created in the after-fork, pre-`exec` window (STYLE §5.6/§5.12), never the
shell's own — the shell's `%CWD` descriptor is `CLOEXEC` and would not survive
the child's `exec()` at all. So the row rides exactly on the socket plumbing:
a call site that passes no socket passes no dirfd either, and `exec`/`become`
are that no-fork case (README "Passing file descriptors to a subprocess";
LESSONS: "An export dup is only ever created in a forked child (task #503)").
A `$( … )` child that only runs shell code is never `exec`ed, so no `envp` is
built for it and no row exists. The number's liveness is observable through
`symlinkat` — the delegated builtin that takes a *number* as `--dirfd` and
needs no socket — because the read-side `ls`/`statx` builtins take fd
variables only.

The name is on the exclusion list, so an ordinary `export FDSHELL_DIRFD=…`
cannot shadow the injection and an inherited copy is stripped, the treatment
`FDSHELL_PID`/`FDSHELL_SOCKET` already get. `unset` decides only **the user's
row**: the injections have no tombstone machinery, so the shell's own row
still ships, exactly as `unset FDSHELL_PID` does today.

The filter is per name, never per value, and this name is the one injected
name it decides: a denied name loses its row **and the hand-off**, because the
fd side of the rule lives in `safe/fdshell/src/exec.rs` (no `dup` when the
name is not allowed) while the name side lives in
`safe/fdshell/src/exec/environ.rs` (no row) — one check per file, each pinned
separately, so a mutant on either side flips an observable. `PID`/`SOCKET`
keep their unconditional append, and README's env-form paragraph carries that
one-clause amendment so the two files cannot drift.

A nested fdshell is an *exec'd program* of its parent, so the row it is exec'd
with names its own fd table and it reads that number as its own (STYLE §5.5).
The row it ships is its own dup's number, never the inherited one, and the two
cannot be equal: the inherited number is a live entry in the nested shell's fd
table — that is what stripping `CLOEXEC` is for — so its `dup` must answer a
different number.

Pins: `safe/fdshell/tests/envvars.rs`
(`the_child_gets_its_own_number_and_can_work_relative_to_it`,
`a_cd_rewrites_the_number_the_child_gets`,
`a_number_from_a_captured_fd_dir_is_the_number_too`,
`a_shell_code_child_gets_no_row_and_the_shell_gets_no_row`,
`an_inherited_row_is_stripped_and_the_shells_own_ships`,
`a_nested_shell_reports_its_own_number`,
`a_denied_name_is_not_handed_over_and_the_shell_keeps_working`,
`unset_loses_the_users_row_but_keeps_the_shells_own`,
`the_exec_builtin_hands_the_same_number_to_the_program`,
`exec_without_a_fork_hands_over_nothing`) and the rows in
`safe/fdshell/src/exec/environ/tests.rs` for the exclusion, the filter and the
number it is given, and
`safe/fdshell/tests/fdcontract.rs::the_env_form_works_under_strict` (the
receiver's side: the injected name read in the child, the number live in its
own table with the bit clear, and strict mode silent because a name is not a
path).

## A script decorator adopts a handed fd by a relative `openat2`, not by `import_fd` (task #671)

`import_fd` is the **parent-side** intake: it converts the number it is given
and *sends* the fd to the parent over the shellfd socket, so it never binds a
name in the caller. Inside a forked decorator it does not even reach the send:
the number names the fork-window `dup`, which does not carry `CLOEXEC` (STYLE
§5.12), so `ImportedFd::try_into_local()` refuses it and the builtin answers
`EINVAL` — measured rc 22, the variable stays unset. A script gets its fd
variable the way the
contract says: a `*at` open relative to the handed number, with the contract's
resolve flags — that produces a `LocalFd` and binds `%name` in the script's
own process (STYLE §5.3, §5.14), and the rows show it (`fdexplain` answers the
tag).

The same fork boundary decides the *shape* of the render: capturing a
builtin's output in a script costs a second fork per mechanism (a `$( … )`),
so the reference decorator prints one labelled line per mechanism — `ino`,
`ent`, `link`, `path`, `up` — through its own stdout, and each row pins its
own contribution. Pin the `ent` block as a **set**: `getdents64` order is
filesystem-dependent, and the label is glued to whichever name the kernel
lists first. Nothing pins `size=`/`mtime=`: both move when the directory is
unlinked.

Harness half of the rule, seen from the other side: an in-session
`export PATH=…` does not move the shell's own program lookup (`hash -r`
included), so a row that needs a tool hands it to the harness's own
environment — `Command::env` on the `script` child — and the shell ships it.

Pins: `safe/fdshell/tests/prompt_decorator_pty.rs`
(`a_directory_reached_by_cd_draws_the_expected_line`,
`a_path_that_no_longer_resolves_still_draws_the_line`,
`the_argv_word_hand_off_gives_the_same_line`,
`the_env_name_hand_off_gives_the_same_line`,
`the_same_line_under_shopt_s_strict`,
`a_directory_with_no_path_origin_answers_the_escape_text`,
`a_captured_fd_origin_names_the_tag_it_arrived_under`,
`with_no_decorator_installed_none_of_the_labels_appear`), the script
`safe/fdshell/init/prompt-decorator.fdshell`, and README
"The fd hand-off contract for prompt decorators", plus
`safe/fdshell/tests/fdcontract.rs::a_resolve_that_refuses_magiclinks_cannot_consume_the_fallback`
and
`safe/fdshell/tests/fdcontract.rs::the_fd_handle_keeps_answering_its_inode_after_the_unlink_and_the_path_form_stops_listing`
(the magic link is refused by a resolve that refuses magic links, and after
the unlink the handle keeps answering its inode while a *listing* fails
through either route).

## Answering builtins run in forked children, so their output reaches the pipe in completion order

A row that pipes `-c` output and anchors a listing to the marker line the
shell echoed before it passes by hand and fails under nextest: `ls`, `statx`,
`openat2`, `mkdirat` and friends answer from a **forked child**, while
`builtin echo` answers in process, so the two writers interleave and a block
boundary is not a fact. Assert entry **sets** and per-name **counts** over the
whole stdout, never a block delimited by markers, and let a marker line carry
only the shell's own `$?`. No sleeps: every answer here is a completed
process.

Pins: `safe/fdshell/tests/fdcontract.rs`
(`the_fd_handle_keeps_answering_its_inode_after_the_unlink_and_the_path_form_stops_listing`,
`a_resolve_that_refuses_magiclinks_cannot_consume_the_fallback`).

## Report-then-forget removal must reap — dropping a Task without reaping leaks the child

The `jobs` listing prints a job's state and, for a termination it has
reported, removes the job from the table (POSIX: it
"removes the job's pid from the list known in the current shell execution environment").
Removal hands back a `Task`, and the only exit for one of those is the reap:
dropping it closes the pidfd, the child stays a zombie of the shell, and its
CPU time never reaches `add_child_times`, so `times` loses it and a clean
exit's capture-commit never runs. So the listing removes **and** reaps,
through `task.rs`'s `reap_reported` — the widened door beside `task::reap`,
which stays private to `task.rs` because §2.2 keeps the builtin in its own
file. What gets reaped stays the listing's own business: `jobs` answers rc 0
whatever it reaps, the way the no-operand `wait` form does.

Pins: `state/jobs/list/tests.rs` — the pidfd poll probed on both sides (an
exited child stays readable after the reap; a live one answers the
zero-timeout poll as not-ready) —
`task/tests.rs::reap_reported_reaps_the_reported_child`, and
`safe/fdshell/tests/jobs.rs`, where a reported job is gone from the next
listing. The flag shapes pin themselves in the same file:
`the_pid_column_reports_and_forgets`, `the_pid_list_does_not_consume`,
`the_last_flag_of_a_cluster_picks_the_shape`,
`the_last_flag_across_words_picks_the_shape` and
`wait_drains_the_table_the_pid_list_just_printed`; the pure flag matrix is
`intercept/jobs_cmd/format/words/tests.rs`, and the column and the pid list
each get their own forked-child row in `intercept/jobs_cmd/tests.rs`.

`fg`'s granularity of the same rule (task #681): `fg` removes the job it
waited for from both tables when it **terminates** (XCU), and that removal is
the reap of an **already-reaped child** — `fg`'s own stop-aware wait consumed
the child — so the removal must not go through `reap_reported` (its
`wait_pidfd_rusage` answers `ECHILD`, and before the removal the run aborted
at rc 1 there); it performs the reap's other two halves itself: the child-time
accrual through `add_child_times`, and the capture-commit of a clean exit.
Pins: `intercept/fg_cmd/forget/tests.rs` (both tables and the commit's status
gate) and the bash-parity rows `fg_forgets_the_job_it_waited_for` and
`fg_forgets_the_job_the_operand_names` in `safe/fdshell/tests/fg.rs`.

Measured against bash 5.3.9 (`bash -c`) for the flag tasks: `-l` reports (the
state word is present) ⇒ it **also** reports-then-forgets; `-p` prints pids
only (even for terminated jobs) and **does not** forget, so the following
default `jobs` still reports and forgets. The **last** flag seen picks the
shape, inside a cluster or across words — `-pl` and `-p -l` are the report
with the column and consume, `-lp` and `-l -p` are pid lines and do not — so
consumption follows the shape and is not a property of one flag. The column
`-l` adds prints the pid, because fdshell has no process groups. A single job
carries `+`, the previous launch `-`, older rows a plain space; ascending
launch order; an empty table is silent at rc 0. `-p` then `wait`: the pid is
printed, `wait` reaps it silently, and bash's next default listing
**still reports** the termination, because its `wait` leaves the job in the
list — fdshell's is silent, because `wait` drains both tables
(LESSONS: "POSIX `wait` with no operands returns 0, whatever the reaped jobs exited with").
fdshell's state word is the epic's one-word `Running`/`Terminated` (a pidfd
poll sees "exited", not the status) where bash says
`Done`/`Exit n`/`Terminated <sig>`, the command column is the stored text
verbatim where bash appends ` &` to running rows, a failed write to stdout is
reported at rc 1 where bash is silent at rc 0, and bash answers the words
fdshell rejects: `-x` silently at rc 0, `--` and the bare `-` (with its
leading-percent warning) by listing **everything**, `foo` with a warning then
`no such job` at rc 1, and a job-spec word like `%1` by listing **that job** —
so the rejection family is fdshell's, not bash's silence. README task #677
records these.

Measured again against bash 5.3.9 (`bash -c`) for the job_id operands (task
#678), and pinned as fdshell's answers where the models part: `%%`/`%+` answer
the current job and `%-` the previous one over a two-job table (`[2]+` then
`[1]-`), a single job is **both** — `jobs %-` on one job prints its `[1]+` row
at rc 0. A job keeps its number while it is listed, and a report-forget leaves
a **gap** (`[1] [3]`, and its `%2` is `no such job` at rc 1); whose number a
**fresh** launch takes is bash's own job-table allocation, and measurement
gave both answers — a just-freed number came back for the next launch
(`[1] [2]`), and a freed one stayed gone with the fresh launch taking the next
number (`[1] [2] [4] [5]`, then `[6]+`). fdshell's number is its launch stamp
plus one, so the launch order is the whole rule and a number whose job has
been forgotten never comes back. `%0` and a run of digits past `u64` are
`no such job` at rc 1, no panic. `%str` is the unique *beginning*, `%?str` the
unique *containment*, and two matches are an error — bash says it in **two**
lines (its ambiguous line, then its no-such-job line) at rc 1 and runs the
next command at rc 0, where fdshell says one actionable line and the run
stops. `%` alone is the current job, **not** "every match", while `%?` alone
matches every row (ambiguous at two, the one job at one), so the two families
genuinely differ on the empty string. A digit run with a tail (`%1abc`) is a
prefix that matches nothing. bash's appended ` &` is print-time decoration, so
a pattern that reaches it does not match — the stored text is what the match
runs on. Operands print in argument order and a duplicate prints twice
**while nothing is reported**; the one place the models part is the duplicate
of a job this run reports: bash resolves per argument and answers its second
`%1` with `no such job`, while fdshell resolves every operand against the
snapshot taken before any removal — the rule tasks #675/#676 pinned for the
markers — and prints the row twice. Pins:
`safe/fdshell/src/state/jobs/spec/tests.rs` and the rows in
`safe/fdshell/tests/jobs.rs` (`a_job_id_operand_prints_only_that_row`,
`operands_print_in_argument_order_and_a_duplicate_prints_twice`,
`an_ambiguous_operand_is_reported_at_rc_1`,
`an_operand_that_matches_nothing_is_reported_at_rc_1`,
`a_report_through_an_operand_forgets_the_job`,
`a_duplicate_operand_of_a_reported_job_prints_twice`,
`the_pid_list_with_an_operand_prints_only_that_pid`).

## A raw-word intercept sees `%name` verbatim, so a bound fd variable cannot steal its word (task #678)

fd's fd variables own the `%name` namespace — and `%?` is the `wait` arm's
matched descriptor — so a word like `%sleep` looks like a fd reference in a
job spec. It is one only for the commands whose words go through the
substitution pipeline with the `%` arm **live**: bound to a real descriptor,
`echo [%sleep]` renders the **fd number**, and that is what such a command
receives. `jobs` is not one of them. Its words enter the pipeline through
`substitute_args_percent` with `PercentArm::Off` (task #632), so the job-spec
word arrives exactly as typed and a bound `%sleep` does not steal `jobs %sleep`:
it still matches the job whose command begins with `sleep`, exactly as it does
when nothing is bound. Quoting is therefore not needed for
`jobs` — and for the commands that *do* expand, quoting (`jobs '%sleep'`,
`echo '[%sleep]'`) is the way to keep the word.

The asymmetry is not obvious from either module alone: the resolver in
`safe/fdshell/src/state/jobs/spec.rs` is written against the word it is
handed, and nothing there says whether that word was substituted; the answer
is the per-family `%`-arm policy the dispatch table hands each pipeline entry,
which the `$_` rule already depends on
(LESSONS: "A parent-side intercept's words are a substitution surface: expand before borrowing the state").
Pins: `safe/fdshell/tests/jobs.rs`
(`a_bound_fd_variable_does_not_steal_the_job_spec_word`, with its unbound
control), and for the substitution side the `fddup.rs` rows that render a
bound name as a number.

## The pty harness hands back the whole transcript, so a pty row pins lines, not stdout (task #21)

A row that runs the shell under `script` through `run_tty` gets back
**everything the terminal carried**: prompts, the editor's echo of each typed
line, the print of each changed line, and command output, on one stream — and
a reported error arrives ANSI-wrapped, so it is not a whole line and never
matches an exact stdout. Pin plain outputs and prints by
**whole-line membership in transcript order**, styled messages by
**substring**, and keep exact-string pins for rows where the child's own
stdout is a pipe. The reproduction trick for a bash measurement: drive the pty
with the same harness, feed the seed through `HISTFILE` — the startup read
loads it — and read the file at exit, because the file is the list.

Pins: `safe/fdshell/tests/history.rs`
(`the_arms_expand_and_the_list_stores_the_expanded_text`,
`a_block_line_expands_before_the_block_runs`,
`the_print_of_a_changed_line_goes_to_stderr`),
`safe/fdshell/tests/ignoreeof.rs`.

## A forked child's expansion write must be reported back before the next command (task #153)

`${name:=word}` writes the name, but for a launched command the write is made
by the **child** that expands its words, so the parent's state — the one the
next command reads — never sees it. The fix is the `$_` mechanism's shape: arm
a recorder in the child, hand it back over the capture socket as a tagged
memfd message, and commit it in the parent. Arm it only for a **plain**
launch: bash runs pipelines, `$( )`, backticks, subshells and background jobs
in a subshell, where a write stays, so those shapes must not report. The
parent-side intercept `:` is the exception that proves the rule
(LESSONS: "A parent-side intercept's words are a substitution surface"): its
words are expanded in the parent, so its write needs no channel and lands
directly.

Two things the `$_` precedent does not give you for free. The parent's socket
reader is `do_captures` whenever the command has captures, so a report can
arrive on a stream whose loop is owned by the capture code — it has to be read
*and applied* there, never dropped, and the tag decides which loop keeps the
slot. And the recorder lives in `ShellState`, reached through the `ForkCell`
borrow the expansion already holds: put the branching in the report module
rather than in the hot file, or the hot file pays for it in mutants it cannot
kill.

Pins: `safe/fdshell/src/state/report/tests.rs`,
`safe/fdshell/src/state/report/socket/tests.rs`, `safe/fdshell/tests/test.rs`
(`an_assignment_arm_persists_to_the_next_command`,
`an_assignment_arm_does_not_persist_out_of_a_subshell_or_a_pipeline`,
`an_assignment_arm_is_visible_to_a_trap`), `safe/fdshell/tests/colon.rs`
(`the_colon_idiom_persists_its_assignment`,
`colon_sets_last_arg_from_the_expanded_word`),
`safe/fdshell/tests/unset_expand.rs::colon_assign_stores_the_expanded_scalar`.

## The `<(`/`>(` region is one unit for the tokenizer *and* for every ScanState scanner (task #19)

A process substitution is recognized at two layers and both have to agree: the
tokenizer's `parse/token_subst.rs::read_proc_subst` keeps the region as one
word, and `scan/advance.rs` consumes the trigger pair **together** — the pair
raises `paren_depth`, which is the region marker every scanner riding
`ScanState` reads (`cond/boundary*`, `scan/last_op`, `scan/heredoc/*`,
`parse/semi/semisemi`, `brace/block`, `repl/trailing`). Miss the scanner arm
and the region is one word only for the tokenizer: a `;`, `|`, `&&` or newline
inside the body splits the cond list, and the closing `)` is a word break.
This is the `$( )`-family rule restated for the angle pair: the arm is
killable only from a direct depth/`word_active` pin, and the two negatives are
part of it — a quote before the pair leaves both bytes ordinary data, and a
backslash shields the trigger byte, so `\>(` never opens a region. The
word-start operator rules read the pair too: `parse/redirect/attached.rs`'s
gate stops the attached operator when the byte after `>`/`<` is an
**unquoted** `(`, and `scan/heredoc/op.rs::operator_word` refuses such a word
as an operand — a *quoted* `(` ends the operator the normal way and the file
`(cat)` is what opens.

Pins: `safe/fdshell/src/scan/advance/tests.rs`
(`advance_read_paren_pair_advances_two`,
`advance_write_paren_pair_advances_two`,
`advance_region_depth_survives_inner_separators_and_closes`,
`advance_nested_paren_nests_the_depth`,
`advance_quoted_angle_before_paren_is_data`,
`advance_escaped_angle_is_not_the_pair`),
`safe/fdshell/src/parse/token_subst/tests.rs`,
`safe/fdshell/src/parse/redirect/attached/tests.rs`,
`safe/fdshell/src/scan/heredoc/op/tests.rs::a_process_substitution_word_is_not_an_operator_word`,
`safe/fdshell/src/substitute/surface/tests.rs::the_paren_pair_is_a_trigger_on_both_surfaces`.

## A process substitution's descriptor is owned by the process that performs it, and dies with the command (task #19)

The path the region expands to names the pipe end in the process that **ran**
the substitution, so the number follows the export-dup rule
(LESSONS: "An export dup is only ever created in a forked child"): in a forked
child the path names the `dup` that survives the `exec()`; in the shell itself
— the surfaces that expand a word without forking first — no `dup` qualifies,
so the path names the shell's own `CLOEXEC` descriptor and `state/procsub.rs`
keeps it open until the command's boundary closes it. That boundary is the one
that restores the redirect scope
(LESSONS: "The redirect scope restores in reverse apply order, on every exit path"):
the pipes are per-command resources exactly like redirections. bash's
`x=<(echo hi); cat "$x"` — the text survives, the read fails — is the proof of
the rule, and it is why `exec cat <(echo hi)` diverges in fdshell: the
`exec()` closes a `CLOEXEC` end, so the path arrives in a process that no
longer owns the descriptor.

Pins: `safe/fdshell/src/state/procsub/tests.rs`,
`safe/fdshell/src/substitute/proc_subst/tests.rs`
(`the_read_direction_expands_to_a_path_that_reads_back`,
`in_a_forked_child_the_path_names_the_export_dup`),
`safe/fdshell/tests/procsub.rs`
(`an_assignment_keeps_the_text_not_the_descriptor`,
`exec_diverges_because_the_pipe_end_is_cloexec`,
`parent_side_pipes_close_at_the_command_boundary`).

## The body's child must close the pipe end it does not use, or EOF never arrives (task #19)

The body runs in a forked child the shell never waits for — `wc -l > >(cat)`
deadlocks if it does, and `cat <(sleep 1; …)` serializes — so nothing collects
its status and the pipe is the only channel. The child wires its own end onto
its stdout (`<(`) or its stdin (`>(`) with the fork-window idiom and
**closes the other end**: while a writer is open, the reader's `read` never
returns, so a body that keeps both ends produces a command that hangs instead
of an output that ends. Both ends the parent created are therefore dropped in
the child (they are `CLOEXEC`, and closing them is what delivers EOF and the
flush), and the child's own fd list stays exactly the shell's — which is the
pin, since no fd number is pinnable.

Pins: `safe/fdshell/tests/procsub.rs`
(`the_body_child_holds_no_extra_descriptor`,
`the_body_runs_async_and_the_reader_waits_for_data`,
`the_body_status_never_reaches_the_shell`),
`safe/fdshell/src/substitute/proc_subst/tests.rs::the_read_direction_expands_to_a_path_that_reads_back`.

## A sandbox `chmod` cannot set the special bits, so bash-parity rows that depend on them are derived (task #665)

`test -u` / `-g` / `-O` / `-G` read like plain measurements on this machine —
`chmod u+s` on our own file works, our own file is ours, `/dev/null` is not —
and pinning bash's measured answer looks like pinning a fact. It is not: the
`nix flake check --build-all` sandbox has ids of its own and answers `EPERM`
to `set_permissions(0o4600)`, so the bit never lands and every such row flips.
Derive those rows from an oracle the crate does not own — procfs
`/proc/self/status` for the effective ids, `stat` from `std` or `libc` for
owner, group and mode — and attempt the `chmod` with `.ok()`. Hardcode only
what is false in every environment (a missing path, an empty operand, a mode
test on a file with no special bits), and record the measured values in the
test's doc comment so a future runner can tell which rows its own ids moved.
Unit kill-pins have to stay environment-independent for the same reason:
compare the *comparison* (own credentials vs one more), never a literal id.

Pins:
`safe/fdshell/tests/test.rs::owner_group_and_setuid_primaries_match_bash`,
`safe/fdshell/src/child/test/tests.rs::kind_and_mode_ops`,
`unsafe/sys/tests/fchmod.rs::fstat_reports_owner_fields`,
`unsafe/sys/tests/unistd.rs::getegid_matches_proc_status`.

## A digit glued to `&>` is word data in both grammars: bash's io-number needs the operator byte adjacent, fdshell never splits a word (task #314)

`cat 3&>f` does not mean "fd 3". bash's `io_number` is digits **immediately**
before a `<`/`>` byte, so a digit glued to `&>` is an ordinary word in bash's
grammar too, and the whole divergence is its **word split** at the operator
byte: bash files both streams and names the digit word, fdshell hands the
whole token to `cat` and opens nothing. The decision is documentation plus
pins, and a future agent must not "fix" fdshell into fd-N semantics: POSIX has
no `&>` at all, so `3&>` as "fd 3 *and* stdout+stderr" would run `cat` with
**no** argument — fdshell would wait on stdin where bash names `3` — and it
would need exactly the word split this project has ruled out and pinned at
`safe/fdshell/tests/redirect.rs::clobber_inside_a_word_stays_one_argument`,
`safe/fdshell/tests/redirect.rs::the_dup_word_expands_and_the_glued_operator_stays_an_argument`
and
`safe/fdshell/tests/redirect.rs::quoted_combined_operator_bytes_are_an_argument`.

Why one gate is enough: `safe/fdshell/src/parse/bg_redirect.rs` opens with
`strip_prefix(b"&>")`, so a token that does not *start* with the operator is
never claimed and the word reaches the child whole, and the quote mask
(`safe/fdshell/src/parse/redirect.rs::quoted_bytes`) ends an operator at a
quoted byte — so the quote and escape spellings ride the same gate. Every
measured spelling follows from those two gates with no special case: `&>>`,
the `&>%v` capture, the `&>&p` pidvar, the backgrounded row, and the two-word
control `cat 3&> f`, where the operand split leaves both words as arguments.
The spaced operator (`cat 3 &>f`, `echo x 3 &>f`) is the boundary where the
gate does claim the token, and those rows are bash parity. Keep that shape;
the operator's own semantics are elsewhere — do not restate them here, the
section is at its byte budget:

LESSONS: "The `&>` family is one operator, so one open, so one description shared by fd 1 and fd 2 (task #251)"

Reproduction trick: run every spelling in a **fresh** directory for both
shells — the created-set is the discriminator, not the printed text — and
re-measure before pinning, because a task's table goes stale:

LESSONS: "Verify bash's real output before pinning a test, not the task text"

This task's 2026-10 table already was, its headline row claiming fdshell
creates `f` for `cat 3&>f`. Pin the `&`-terminated spelling with `run_cwd` (a
`&` segment does not survive the `cd {dir}; ` prefix), end it with `wait`, and
assert rc plus the listing, never the output ordering:

LESSONS: "A background-job pin must pin the **job record**, never the output (task #326)"

Never close fd 2 in these pins — their answers are external `cat` reports on
the harness's own stderr:

LESSONS: "Closing fd 2 in a test silences the harness"

Pins:
`safe/fdshell/tests/redirect.rs::an_io_number_glued_to_the_combined_operator_stays_one_word`,
`safe/fdshell/src/parse/bg_redirect/tests.rs::a_digit_prefixed_operator_word_is_not_claimed`,
documented at `POSIX_COMPATIBILITY.md`
§"Operators are recognized at word starts".

## The mode is the bit, and the interactive seed seeds it on (task #684)

Job control's mode reads exactly one piece of data: the **monitor bit**
(`set -m` / `set -o monitor`, the `$-` byte `m`) — the one option-table row
every spelling reads from, the cluster parser and `$-` included. The
`interactive` flag is **not** the mode: it is the fact that seeds the bit on
at startup (the `IGNOREEOF` precedent in `safe/fdshell/src/repl/run/seed.rs`)
and the fact that owns the startup group/terminal step only. Measured on bash
5.3.20 on this host: a non-interactive `$-` has no `m` and `bash -c` with
`set -m` is reachable — a background job gets its own group while the shell's
own group stays its birth group; interactive bash answers `imBHs` (`m` on by
default), and `set +m` inside it really does turn job control back off; a
non-interactive bash with `-m` on a pty takes no group of its own. So the
group decision follows the bit, and the shell's own group and the terminal
never do. Do not make the predicate `interactive || bit`: it is wrong on both
measured rows (bash's interactive `$-` shows `m`, and `set +m` turns it off) —
the bit is the mode's single source, seeded on, never defaulted on.

Pins:
`safe/fdshell/src/options/tests.rs::monitor_is_off_by_default_and_has_a_short_flag`,
`safe/fdshell/src/state/options/tests.rs::monitor_off_by_default_on_after_a_set`,
`safe/fdshell/src/job_control/tests.rs::monitor_on_off_a_tty_turns_it_on` and
`::interactive_with_monitor_off_has_none`; the moved pty pins
`safe/fdshell/tests/ignoreeof.rs::ignoreeof_defaults_on_when_stdin_is_a_tty`
and `safe/fdshell/tests/history.rs::the_interactive_flags_show_the_option`
(moved because bash was measured, each comment says so).

## A status change said at the prompt boundary is said once, by whoever's probe consumes it (task #679)

The boundary's rows are the `jobs` snapshot's, so its table can only act on
what a probe answers — and the probes are not symmetric: the **stop** probe
**consumes** the change it reports (the kernel reports each change once —
pinned by `unsafe/sys/tests/kill.rs`), while the **termination** probe is a
zero-timeout pidfd poll that consumes nothing. "The probe says it now" is
therefore exactly "this just happened and nobody has said it yet", and that is
the once-only mechanism — no bookkeeping table: a change the `^Z` report,
`fg`'s report or an earlier `jobs` already consumed is simply not in the
snapshot. Because the probes are the state, a row is not treated uniformly: a
stop is said and its row **stays** (bash's `jobs` still lists a stopped job),
while a termination is said together with the removal and the reap the
report-then-forget rule uses (LESSONS: "Report-then-forget removal must reap")
— the reap is the only step that takes the child, so it keeps the last word:
the zero-timeout poll cannot tell a pending change from one already taken, and
a `fg`ed job, whose death the shell has already waited for, answers `ECHILD`.
bash says nothing for a death it has accounted for (measured), so a reap that
does not reap says nothing here either, and no errno but that one is reachable
from the reap of a row the poll called terminated (STYLE §4.10).

The two shells part only at *when* the line lands: bash reports the moment it
notices, so a change arriving while it sits at a `PS2` prompt is said there
(measured), while fdshell's scan sits at the top of the **primary** prompt
reader's loop — a blank line re-trips that loop, so it is a boundary too, but
a continuation read is not. A non-interactive run never enters the loop: bash
answers there on **stdout** (measured), fdshell on neither stream, because its
gate is the monitor bit plus interactivity plus the pid half the mode has
always had.

Pins: `safe/fdshell/src/job_control/notify/tests.rs` for the table's three
arms and the gate's four shapes, and in `safe/fdshell/tests/job_control.rs`
`the_prompt_boundary_says_a_stop_and_the_listing_then_reads_running`,
`a_completion_at_the_prompt_is_said_once_and_forgotten`,
`monitor_off_keeps_the_prompt_boundary_silent`,
`a_non_interactive_run_with_the_bit_says_nothing_on_stderr` and
`nothing_is_said_before_a_continuation_prompt`.


## `read` merges an IFS whitespace run with a delimiter it touches (task #158)

`read`'s field splitter follows bash's measured **read** answer (5.3.20),
which implements the POSIX merged delimiter: an IFS-whitespace run and at most
one adjacent non-whitespace delimiter, on either side, are together **one**
boundary — `IFS=' :'` answers two fields for `a : b` (`[a][b]`) — while each
other non-whitespace delimiter is its own boundary and keeps the zero-length
field between adjacent boundaries (`IFS=:` on `a::b:c` answers `[a][][b:c]`
for three targets, `:a:b` answers `[][a][b]`), and a delimiter at the very end
produces no trailing empty field. `split_word`'s pins keep bash 5.3.9's
**expansion** splitting, where a whitespace run before a delimiter does
**not** merge (`IFS=" ,"; a ,b` is three fields there); that divergence lives
on the whitespace side only, so the two implementations of the one rule are
tied by a cross-check pin on the shapes they share — no whitespace byte in
`IFS` — and the module docs of `read/words/split.rs` and `substitute/split.rs`
keep the pins mirrored without paraphrasing each other. An empty `IFS`
delimits nothing, and an `IFS` with no whitespace byte trims nothing: the
whole untrimmed line rides to the first target and the rest pad.

Pins: `safe/fdshell/src/intercept/read/tests.rs`
(`test_split_fields_colon_ifs_zero_length_field_kept`,
`test_split_fields_leading_delimiter_yields_leading_empty_field`,
`test_split_fields_no_trailing_empty_field`,
`test_split_fields_mixed_ifs_run_delimiter_run_merges`,
`test_split_fields_mixed_ifs_two_delimiters_keep_the_empty_field`,
`test_split_fields_empty_ifs_keeps_the_whole_untrimmed_line`,
`test_split_fields_default_ifs_newline_splits_multi_target`,
`test_split_fields_matches_split_word_on_pure_delimiter_ifs`) and
`safe/fdshell/tests/read.rs` (`colon_ifs_splits_the_line_for_three_targets`,
`colon_ifs_keeps_the_zero_length_field`,
`empty_ifs_keeps_the_untrimmed_line_for_the_first_target`,
`internal_newline_splits_under_the_default_ifs`).

## A designator's name run stops where the word grammar begins, and each failure names only its own layer (task #686)

Measured against bash 5.3.20 on this host, with a seeded list and
**one designator per session** — two designators in one session are not two
measurements, because the first row's expansion is in the list the second one
looks at — and with `HISTCONTROL` unset so nothing is dropped from that list.
The name run of `!string` is `[A-Za-z0-9_]` and stops at the punctuation the
word-designator and modifier grammar owns (`- : $ * % ^ # @` and
`. = , ! ? / ~ [ }`): the tail parses from there, and the event failure names
the **run alone** (`echo !seed:b` → `!seed: event not found`) while the word
failure names its designator as typed, colon included (`!1:9` →
`:9: bad word specifier`). The two messages are the two layers speaking, so
the rows that pin them are separate. An arm whose run is **empty** is the
exception that names the whole word (`echo !-x`, `echo !?%`, `echo !-` each
answer `event not found` for the whole word), which is why the empty-run arm
and the name-run arm are never one predicate. The quoting steps `:q`/`:x` are
applied to the **final** text, after every other step — `!1:1:q:t` answers
`'beta.gamma.txt'`, where a step-by-step chain leaves `beta.gamma.txt'` — and
word splitting is the tokenizer's own break set with one addition: a
non-whitespace break byte, a lone `;`, stands as a word of its own.

Coverage records the NUL arm of `as_typed` in
`safe/fdshell/src/history/expand/words.rs` as **unreachable by
construction** — no byte the tail grammar parses can put a NUL into a
designator's text — so the gap is recorded, not chased.

Pins: `safe/fdshell/src/history/expand/scan/tests.rs`
(`an_empty_run_opens_the_grammar_to_the_word_end`),
`safe/fdshell/src/history/expand/scan/tail/tests.rs`
(`the_word_designator_slot`, `the_modifier_chain`, `the_family_arms`),
`safe/fdshell/src/history/expand/designate/tests.rs`
(`the_two_failures_name_their_own_layer`, `the_family_and_the_line_arm`,
`event_then_words_then_modifiers`),
`safe/fdshell/src/history/expand/words/tests.rs` (`the_word_split`,
`a_pick_past_the_end_names_the_designator`),
`safe/fdshell/src/history/expand/words/select/tests.rs`
(`a_single_pick_is_exact`, `a_range_is_inclusive_of_both_bounds`),
`safe/fdshell/src/history/expand/modifiers/tests.rs`
(`quoting_quotes_the_final_text`, `the_substitution_steps`),
`safe/fdshell/src/history/expand/tests.rs`
(`a_byte_the_chain_does_not_know_is_copied_verbatim`),
`safe/fdshell/tests/history.rs`
(`a_bad_word_specifier_runs_nothing_and_moves_nothing`,
`the_current_line_designator_answers_the_line_so_far`,
`the_quoting_steps_reach_the_command_as_data`).

## A name rule has two layers: the parse keywords judge the word as written, the runtime builtins judge the operand (task #166)

Measured on bash 5.3.20 on this host. One rule — `[A-Za-z_][A-Za-z0-9_]*`,
ASCII-only, non-empty, never a leading digit — but **two layers**, and they
read different arguments. The parse-level keyword judges the word
**as written**, quotes and backslash included (`for "xy"`, `for x\y`), because
that is what bash names in its report. The runtime builtin judges the
**expanded** operand: `export "v"` is fine, `export "$n"` with `n=x-y` is the
error — and it judges the **name** part of a `NAME=value` word while the
message names the **whole** word. fdshell hands its builtins the word as
written, so that last row prints `$n` here where bash prints `x-y` (the
expansion divergence is older than this rule, which measures identical). The
rule sits once, in `safe/fdshell/src/ident.rs`, with the message and its
writer next to it; the surfaces' exemptions are each surface's own fact and
never this file's.

The definer's set is **wider** than the identifier set, measured and not
inferred: bash defines `x-y()`, `1abc()`, `x*y()`, `f[g]()`, `f/g()`, `f~g()`,
`.fg()`, `..()` and a backtick name, and refuses only a name carrying an
expansion (`a$b()`, `$F()`, `function $F`) or an empty one. So the definer
predicate is not the identifier predicate; merging them would move rows bash
runs. `unset` stays out — it validates nothing
(LESSONS: "A parse-level keyword inherits an operand grammar").

Each surface keeps its exemptions: `export`'s option words and `%`-fd names,
`read`'s `$name` strip (the name that would be *written* is the one judged, so
`read $MYVAR` assigns and a bare `$` does not), `local`'s empty / `%` /
leading-`-` house report (task #699 keeps `LocalBadName` for those names),
`for`'s fd-array spelling and the control-operator words of its name slot,
which are the tokenizer-shape family with an answer pinned elsewhere. One
measured fact about the builtins: bash applies every valid operand and
**stops assigning at the first rejected one** — `export zz x-y` ships `zz`,
`read v x-y` fills `v`, `read x-y v` fills nothing — and it prints one line
per rejected `export` operand but only the first for `read`; `local` follows
`export`'s apply-everything shape in both operand orders and names the
assignment form whole (task #699). Parse-level
reports are the parse-error family (house rc 1, nothing runs) where bash
prints its identifier line and keeps going; runtime lines are bash's message
with `$0` as given and no `line N:` field, and they move the status without
stopping the script.

Pins: `safe/fdshell/src/ident/tests.rs`
(`the_plain_rule_accepts_the_identifier_set`,
`the_plain_rule_rejects_the_measured_set`,
`the_definer_rule_is_wider_than_the_name_rule`,
`a_non_ascii_name_is_rejected_and_echoed_verbatim`,
`the_message_keeps_bashs_shape_without_the_line_field`,
`the_print_reaches_the_redirected_stderr`),
`safe/fdshell/src/parse/for_block/tests.rs`
(`the_name_slot_judges_the_word_as_written`),
`safe/fdshell/src/parse/function_block/tests.rs`
(`the_definer_rule_reports_only_the_expansion_byte`),
`safe/fdshell/src/intercept/read/tests.rs`
(`the_first_rejected_target_is_the_one_bash_reports`),
`safe/fdshell/tests/envvars.rs`
(`a_rejected_export_name_prints_bashs_line_and_moves_the_status`),
`safe/fdshell/tests/read.rs`
(`a_rejected_target_prints_the_line_and_stops_the_assignments`),
`safe/fdshell/tests/loops.rs`
(`the_for_variable_name_is_judged_before_the_loop_runs`),
`safe/fdshell/src/intercept/local/tests.rs`
(`an_invalid_name_is_rejected_without_a_shadow_and_moves_the_status`,
`the_rejection_and_the_valid_operand_hold_in_both_orders`,
`the_assignment_form_is_judged_as_a_whole_word`),
`safe/fdshell/tests/local.rs`
(`a_rejected_local_name_prints_bashs_line_and_moves_the_status`,
`the_consumed_words_include_the_rejected_operand`).

## The shared lookup chain takes its arm set as data; each surface keeps its own wording, status rule and divergences (task #692)

One chain answers "what would the shell run for this name"
(`safe/fdshell/src/child/type_cmd/lookup.rs`), and the **arm set is data** the
caller passes, in its own order: `type` passes the full order — alias,
function, keyword, dispatch table, fd variable, `PATH` — and `command -v`/`-V`
passes the name-lookup subset, function, keyword, dispatch table, `PATH`. The
two arms the subset drops are measured facts, not taste: bash answers no alias
for `command -v` (its `-c` run of `alias ll=echo; command -v ll` prints
nothing at rc 1, and only the interactive shell answers the alias), and an fd
variable is not a command. A second scanner for the second surface is what
drifts.

What stays with each surface is its wording, its status rule and its
divergences, so the chain answers with a class tag and the payload the full
set needs, and never prints: `-v` prints the name itself for the function,
keyword and builtin classes and the resolved path for a `PATH` name, and
prints **nothing** for a miss, while `-V` prints `type`'s lines and the house
not-found report; the status is 0 if at least one name was found, 1 if none, 0
with no operand (POSIX XCU `command`, measured). The option word is judged at
the parse layer on the word **as written** — the rule of

LESSONS: "A name rule has two layers: the parse keywords judge the word as written, the runtime builtins judge the operand"

so a quoted spelling counts and a word arriving from an expansion does not;
that divergence is README's, not the chain's. The renderer has **no arm** for
the two dropped classes — they land in the name-itself arm together — because
an arm this surface's set can never yield is an unkillable mutant: the set is
the guarantee, and the pin of the set is the pair that must stay unanswered.

Pins: `safe/fdshell/src/child/type_cmd/lookup/tests.rs`
(`the_command_set_excludes_the_alias_and_variable_arms`,
`the_command_set_answers_its_own_arms`, `an_arm_set_orders_what_it_includes`,
`the_full_set_answers_every_arm_in_order`),
`safe/fdshell/src/child/command_cmd/tests.rs`
(`the_option_words_answer_the_name_lookups`,
`the_status_rule_is_any_found_zero_none_one`,
`the_no_option_form_runs_the_name_through_the_table`,
`an_option_in_any_later_position_is_a_name`), and
`safe/fdshell/tests/command.rs` (`command_v_option_is_silent_on_not_found`,
`command_v_option_status_is_any_found_zero_none_one`,
`command_v_option_prints_verbose_lines`,
`the_option_word_is_judged_on_the_word_text`,
`command_v_option_does_not_answer_aliases`); `type`'s existing pins in
`safe/fdshell/src/child/type_cmd/tests.rs` are the extraction's behaviour
test.

## The option-word grammar is said once; the spec is data and each surface keeps its meanings, status and wording (task #694)

One grammar decides which leading words of a list are options
(`safe/fdshell/src/optparse.rs`): a word of accepted letters, a **cluster**
read letter by letter, `--` ending the options *and being consumed*, a lone
`-` that is data, and the first non-option word starting the operand list. The
spec — the letters of bash's optstring, the name in front of both message
lines, and the usage line bash renders from that same optstring — is data the
surface passes, so the table and its message cannot drift. A second parser for
the second surface is what drifts.

Four readers share the one boundary: `command`, `type`, the `getopts`
intercept (`safe/fdshell/src/intercept/getopts/scan.rs`), which already made
this word decision and now asks `word_class` at the word head instead of
saying the same lines again, and `unset`'s detector
(`safe/fdshell/src/parse/detect_keyword/unset.rs`). The **letters** layer is where the surfaces
legitimately differ — `getopts` reports an unknown option and continues (task
#590), while an answering builtin stops at it with bash's usage pair at status
2 — so the kernel returns the decision (`Rejected { letter }`, naming the
letter because bash's message for `-px` says `-x`) and each surface keeps its
meanings, its wording and its status; the kernel assembles the message from
the spec and never prints it.

The fourth reader is a **parse-level keyword**, and it is the one that tests
*where the report lives*. A rejection at the parse layer is a whole statement
and stops the script, where bash prints its pair and runs on (task #290), so
`unset`'s detector stays infallible and carries the scan's `Outcome` in the
parsed line: the run arm writes bash's pair at status 2 and the conflict line
at status 1, and removes nothing. The keyword's quoted option word is the
option like every other reader's — the tokenizer has already removed the
quotes, and bash's `internal_getopt` runs after quote removal too.

The word list is an argument because the two spelling layers hand in different
lists —

LESSONS: "A name rule has two layers: the parse keywords judge the word as written, the runtime builtins judge the operand"

— `command` judges its option at the parse layer on the word as written and
`type` on the expanded operand, so a quoted spelling counts in both and an
expansion only in the second. The same shape of rule as

LESSONS: "The shared lookup chain takes its arm set as data; each surface keeps its own wording, status rule and divergences"

Pins: `safe/fdshell/src/optparse/tests.rs`
(`word_class_names_the_three_sides`,
`the_grammar_reads_the_leading_option_words`,
`a_cluster_is_read_letter_by_letter`, `the_letter_set_belongs_to_the_surface`,
`the_terminator_is_consumed_and_the_lone_dash_is_not`,
`options_stop_at_the_first_operand`,
`the_empty_list_has_no_letters_and_no_operands`,
`the_two_layers_hand_in_their_own_lists`, `the_message_is_bashs_pair`); the
surfaces' grammar rows in `safe/fdshell/src/child/command_cmd/tests.rs`
(`the_grammar_reads_clusters_the_terminator_and_the_unknown_letter`,
`the_invalid_option_pair_reaches_the_redirected_stderr`) and
`safe/fdshell/src/child/type_cmd/tests.rs`
(`the_grammar_decides_the_status_on_both_answers`,
`an_unknown_letter_is_bashs_status_two`); and the binary rows in
`safe/fdshell/tests/command.rs` (`an_option_cluster_is_read_letter_by_letter`,
`the_terminator_ends_the_options`,
`an_invalid_option_is_bashs_pair_and_the_script_continues`) and
`safe/fdshell/tests/type_cmd.rs` (`t_option_prints_bashs_one_word_per_class`,
`a_option_answers_every_arm_of_the_set`,
`clusters_the_terminator_and_the_spelling_layer`,
`an_invalid_option_is_bashs_pair_and_the_script_continues`,
`the_letters_beyond_t_and_a_are_recognized`); the keyword reader's rows in
`safe/fdshell/src/parse/detect_keyword/unset/tests.rs`
(`the_option_words_are_scanned_before_the_targets`,
`a_rejected_letter_leaves_the_operand_list_empty`) and
`safe/fdshell/tests/unset.rs`
(`each_option_letter_reaches_its_own_namespace`,
`an_invalid_option_is_bashs_pair_and_the_script_continues`,
`the_function_and_variable_options_together_are_a_conflict`,
`the_option_scan_stops_at_the_first_operand`,
`a_quoted_option_word_is_the_option`).

## The `${…}` body scanner keeps nested regions whole (task #174)

The byte reader of a `${ … }` body (`substitute/brace/scan.rs`, the entry
`brace.rs::read_until_close` delegates to) consumes the body and lets only the
`}` that closes a nested region end it: bytes inside a quote region
**opened inside the braces** are data
(LESSONS: "A quoted region is a unit for *every* byte scanner, not just the tokenizer"),
an unquoted `\X` pair is skipped whole
(LESSONS: "POSIX #4.1 escapes: the pair must be skipped by every byte-level scanner, and folded at every word surface"),
a `$(` span — which covers `$(( … ))`, one paren depth deeper — and a backtick
span are skipped whole (the `closed_tick` rule of
`param_op/word/truncated.rs`), a nested `${ … }` opens a level, and only then
does the first remaining `}` close. Two deliberate differences from the models
it is compared to: `brace_expand/gobbler.rs` and `region_scan/brace.rs` also
count a plain `{`/`(` as a level — that is brace- *expansion*'s and the scan
layer's rule, their own owners' pins — and the mask decides only for a region
opened inside the braces: bytes marked by an *enclosing* quote span
(`"x ${a[@]} y"`) follow the raw rules, because bash expands inside double
quotes and the array-boundary pins of `substitute/array_fields/tests.rs`
demand the raw reading there. Every consumed byte lands in the body text, so
the word's mask, its quote spans and `origin` stay aligned with the text every
arm slices (LESSONS: "The pattern's quote mask is the word's mask slice").

Pins: `safe/fdshell/src/substitute/brace/scan/tests.rs` — one row per clause,
each killed from a direct call
(LESSONS: "A run scanner's quote/backtick/`$( )` arms are killable only from a direct `depth_delta` pin");
the plain-paren and plain-brace rows are the controls that kill a
"count every brace" shortcut, exactly as task #520's `<VT>` control.
End-to-end shapes live in `safe/fdshell/src/substitute/array_fields/tests.rs`,
`tests/pattern.rs`, `tests/quotes.rs` and `tests/unset_expand.rs`. The rule's
**other** half is the tokenizer's unquoted `${ … }` region — one word, the same
rule, a different layer
(LESSONS: "An unquoted `${ … }` region is one word in the tokenizer: the depth the separator arm defers to (task #707)").

## An unquoted `${ … }` region is one word in the tokenizer: the depth the separator arm defers to (task #707)

An **unquoted** `${ … }` region is one word, so the bytes that end a word outside
it are word bytes inside it: `sp="a b"; printf "[%s]" ${sp#* }` is one word whose
strip yields `b`, where the tokenizer's word-boundary rule used to split at the
space and leave `}` as a command path. The rule is expressed as one `usize`
counter (`parse/token/state.rs::brace_depth`): `${` raises a level, the `}` arm
lowers one (`saturating_sub`, so a plain `}` outside any region stays the word byte
it is today — no guard, no comparison mutant), and the tokenizer's five separator
bytes defer to it (`parse/token/step/region.rs`). A **counter, not a flag**: a
nested `${` opens a second level, so `${${a} b}` is one word — a boolean would
close at the inner `}` and split. A **plain** `{`/`(` opens nothing, which is
bash's rule and the body scanner's sibling rule
(`substitute/brace/scan.rs`), *not* `region_scan/brace.rs`'s — counting a plain
brace would collapse `${v#a{b} x}` from two words to one.

The depth is the third half of the word-boundary contract: a boundary moves
`start` **and** the word flags, so `word_reset` clears it with the flags
(LESSONS: "Token spans are the contract of the pre-parse rewrites"). Every byte keeps the mask
bit and the raw offset it gets on the unquoted path today — the region is still
tokenized byte by byte and only the **boundary** decision moves
(LESSONS: "`pos` counts raw bytes, `cur`/`mask` count token bytes"), so the
substitute layer's mask-driven body scanner sees exactly what it saw before.

**Two layers, one rule, and only one half landed.** The tokenizer's quoted path
and `scan::advance` already make a region a unit
(LESSONS: "A quoted region is a unit for *every* byte scanner, not just the
tokenizer"), and `advance_dollar` consumes `$(` and `$'` but **not** `${` — so the
byte scanners stay blind to an unquoted region and a `;`, `&` or newline inside it
is still split one layer earlier (`${v#;}` is a stray-`}` parse error,
`${v#*|x}` splits a pipeline stage), which is task #777's gap. A fix in one layer
leaves the other blind, in both directions. The `|`, `&`, `<`, `>` and `(` arms
deliberately keep their own reading: reaching them with the depth would be a *new*
divergence class against the segment layer's own reading of the same bytes.

The unterminated region is a measured divergence, not a new error class: bash bails
at rc 2 (`unexpected EOF while looking for matching '}'`), fdshell keeps the region
whole and prints it verbatim at rc 0 — and the verbatim text is expansion output,
so its unquoted space field-splits like any unquoted expansion
(`printf "[%s]" ${v#a b` → `[${v#a][b]`).

Pins: `safe/fdshell/src/parse/token/tests.rs` — one row per clause (the space,
the `)` inside and outside the region, the nested level, the one-level close, the
plain-brace control, the mask/span invariant, the `#` word start, and the quoted
and `$( … )` controls); `safe/fdshell/tests/pattern.rs`,
`safe/fdshell/tests/unset_expand.rs` and `safe/fdshell/tests/substring.rs` carry
the end-to-end parity rows and the unterminated-region divergence.

## The first `:` of a braced body is the marker; the next `:` is the offset/length separator (task #175)

In `${name:offset[:length]}` the colon arms of the positional scan own only a
colon followed by one of the four arm bytes; a colon followed by any other
byte is the substring marker, one byte wide, and everything behind it is the
body — so the **next** `:` inside the body is the offset/length separator.
That is why `var="${var::-1}"` trims the last byte (empty offset, length
`-1`), why an empty operand text answers `0` — the empty side *is* the zero
rule, not an `arith` expression, which rejects an empty body here — and why a
negative length that computes an end before the start is bash's
`substring expression < 0` (rc 1) while a computed length of exactly `0` is
not an error. The operands run before the state is borrowed — arithmetic
splices `$()`, which forks
(LESSONS: "Never hold a ForkCell borrow across a recursive call that re-borrows")
— and bash runs the body's substitutions before the name lookup, so the arm
keeps that order.

Pins: `safe/fdshell/src/substitute/param_op/substring/tests.rs` — the split
and the slice arithmetic, each row asserting the helper's own answer;
`safe/fdshell/tests/substring.rs` — one row per bash-measured form.

## A braced-body operator byte outside the scan's set is a name byte: a missing family expands empty, never errors (task #703)

The positional scan of a `${…}` body recognizes a fixed set of operator bytes —
the word-carrying bytes (`:` `-` `+` `=` `?`), the pattern bytes (`#` `%`) and
the subscript `[` — and every other byte is part of the name. The case family
(`^` `,` `~`) was not in the set, so `x=abcDEF; ${x^}` read the whole body `x^`
as an unset name and answered empty at rc 0, where bash flips the case: a
silent wrong value, not a bail. The fix adds the three case bytes to the set,
one arm flips the value's bytes' ASCII case, and the scan's index-0
name-in-front rule — the rule the word-carrying arms already follow — covers
them too, so `${^x}` keeps reading as the name `^x`. Rule: when a braced family
is missing from the scan's byte set the symptom is an empty expansion, never a
syntax error, so measure the family against bash's value before assuming it is
unsupported. The case arm's optional pattern argument reuses the pattern
family's word pipeline and matcher, and an omitted pattern is `?`, which matches
every byte, so the patternless spelling is the same code path.

Pins: `safe/fdshell/tests/case_modify.rs` — one row per bash-measured spelling,
the pattern-argument rows and the pinned divergences (array store, index 0,
bytes not characters); `safe/fdshell/src/substitute/param_op/case/tests.rs` —
the flip, the per-byte pattern gate and the scan split, each asserting the
helper's own answer.

## A background guard reads the `background` parameter, never a field on the parsed line (task #188)

`run/async_job.rs::spawn` forks the shell and its child re-enters the
dispatcher through `run_and_exit`, which calls
`run::run_parsed(parsed, text, cell, false)` with the **same** `parsed` it was
handed. The child's only discriminator against recursion is therefore that
`false`: a guard written on a field of `parsed` — `if parsed.background`, or a
`Group` arm that reads its own flag — fires **again** in the child, so the
child forks a child and the shell never reaches a prompt; the chain ends only
at the address space. The group's bare `&` (task #188) is the first flag the
parse layer sets on a *compound*, so it is the first shape that could be
written either way; the parameter guard keeps one rule for `Cmd`, `Pipeline`,
the loop-control keywords and `Group` alike.

The child taking the **unguarded** arm is what implements
"fork the group body with its redirect scope applied in the child".
`run/group_exec.rs::run_group` opens `Scope::open(&group.redirects)` in the
child, runs the body one nesting level deeper and restores the fds, so
`{ echo hi; } >f &` files `hi` through the child's own open and the parent's
fds are untouched; the child's assignments stay in the child, which is the
fork's observable proof.

**The per-arm copies of that guard are what drifted** (task #705). The guard
was written arm by arm, and the arms nobody copied — `For`, `While`, `Until`,
`Case`, `If`, `Wait`, `Time`, `Function`, `ArithCommand` and the whole
`run_simple` family (`AssignStr`, `AssignStrs`, `Unset`, `Umask`, …) — ran
foreground, so `for … done &`, `x=1 &`, `unset v &` and `f() { … } &`
recorded no job where bash forks one. Copying the guard into the remaining
arms reproduces the drift; the fix consumes the flag **above** the match
(`if background { return async_job::spawn(…) }`), so every `ParsedLine`
variant inherits it by construction. The wrap sits outside the child's
re-entry, so the rule above is unchanged — the child still takes the
unguarded arms with `false`.

The block half is the same question one layer up: a closed block's trailing
`&` must stay **outside** the block's span, or the scanner never sees it as a
boundary and nobody marks the segment. `segment/block/keyword.rs` therefore
stops the span at a trailing bare `&` (asked of `scan::bg::is_bg`, the one
owner of the byte rule) and resumes **at** it, so `segment/bg/split.rs`'s
`Split::mark` can hand `Segment::Block` its own `background` flag; the
builders pass `false` because they run before the split can mark.

Pins: `safe/fdshell/src/run.rs` — `run_one`'s surfacing of the group's flag
into the parameter, and `run/dispatch.rs`'s wrap above the match;
`safe/fdshell/src/segment/tests.rs::a_trailing_ampersand_marks_the_closed_block`
and `::the_statement_behind_a_blocks_ampersand_is_a_separate_segment`;
`safe/fdshell/src/segment/bg/split/tests.rs::mark_marks_a_flushed_closed_block`;
`safe/fdshell/src/tests/run.rs::every_statement_form_with_the_ampersand_records_a_job`;
`safe/fdshell/tests/group.rs::the_bare_ampersand_on_the_group_closer_runs_the_group_as_a_background_job`
— the parent's `v` survives the child's assignment and the tail redirect lands
in the file; `safe/fdshell/tests/async.rs` — the `Cmd`/`Pipeline` rows the
same rule already carries, the group-condition row it gained, and the
statement-form rows task #705 added.

## A stat surface carries both halves of every timestamp a primary orders (task #689)

bash orders timestamps lexicographically on `(sec, nsec)`, strictly:
`-nt`/`-ot` compare mtime against mtime (task #611) and `-N` compares mtime
against atime — true when the file was modified since it was last read. The
kernel keeps nanoseconds, so a surface carrying only the seconds half cannot
answer either family, and a comparison that carries only one half ties a
same-second pair. `unsafe/sys/src/stat.rs::FileStat` therefore carries
`atime`/`atime_nsec` beside `mtime`/`mtime_nsec`, and `to_filestat` fills all
four from one `libc::stat`: every entry point (`stat`, `lstat`, both `fstat`s)
hands the shell the same pair, so the `%fd` form rides it for free and no
per-op plumbing is needed.

The comparison lives in `safe/fdshell/src/child/test/filetest.rs::stat_test`
as `(l.mtime, l.mtime_nsec) > (r.mtime, r.mtime_nsec)` — strict, both halves
taking part. Strictness is the whole rule: an equal pair is false, so a `>=`
mutant survives unless a row pins equal timestamps on both halves.

Pins: `safe/fdshell/src/child/test/tests.rs::modified_since_read_primaries`
(both answers of each half; the equal row kills `>=`, the seconds-versus-
nanoseconds pair pins the lexicographic order) and
`modified_since_read_on_paths_and_fd_vars` (the real entry point, both
spellings, the `%fd` form);
`safe/fdshell/tests/test.rs::modified_since_read_primary_matches_bash` (the
bash-measured rows);
`unsafe/sys/tests/utimensat.rs::stat_reports_both_halves_of_the_mtime` sets
**distinct** atime and mtime so a field swap in `to_filestat` fails.

The measurement caveat is the mount's atime mode: a freshly created file's
atime/mtime relation is the filesystem's (relatime ties them at creation), so
that one integration row derives its expectation from `std`'s own `stat`
instead of pinning it —
LESSONS: "Verify bash's real output before pinning a test, not the task text".

## A clause keyword's optional terminator is the closer rule's predecessor set, gated by the keyword's place (task #711)

POSIX #2.9.1 puts a command-list terminator in front of `then`/`elif`/`else`
and `while`/`until`'s `do`, and bash makes that `;` optional
**after a compound command** — the same exception it makes in front of a
block's closing keyword
(LESSONS: "A block's closing keyword has a rule of its own"). `} else` was the
row the closer half never reached: the top-level block scan already found the
whole `if … fi` span, but `parse/semi/preceded.rs::find_preceded_by` looked
for `else`/`elif` behind a `;` or a plain `&` only, so the `then` body came
back as `{ echo a; } else …`, was re-run as a nested script, and reported a
stray `}`.

The rule is two halves read from data that already exists, never a third rule:

- **The predecessor set is task #301's.** `behind_a_compound`
  (`safe/fdshell/src/parse/semi/preceded.rs`) admits exactly
  `is_closer_predecessor` — a `;` byte, the newline token, the plain `&`, or a
  compound command's closer (`fi`, `done`, `esac`, `}`, `)`) — so `} else`,
  `} elif` and a `case`/subshell/definer body behind the clause keyword run at
  bash parity. Sharing the predicate is the point: what counts as a compound
  closer moves the clause row and the closer row together.
- **The gate is the place the clause keyword sits in**, `!Place::Data` — the
  guard `keywords/position.rs::after`'s clause rows already read (LESSONS: "One clause rule, three scorers").
  The predecessor byte alone mis-slices the
  one row that decides the design: `if :; then echo a } else echo b; fi` is bash
  rc 0 printing `} else echo b`, because there the `}` is `echo`'s *word* and the
  `else` behind it is data too. The place is not re-derived:
  `safe/fdshell/src/parse/semi/closing/walk.rs::walk_until` hands its `stop`
  predicate the place **before** the current token is applied — the place the
  token's own word sits in, exactly what `after` reads — captured at the same
  spot the loop already captures the pairing depth for task #309's gate, so
  every caller's predicate keeps its own answer and only the one that reads the
  new argument changes.

Scope limits, each measured: `Term::SemiAmp` only —
`Term::Semi`/`Term::SemiOrEmpty` keep the `;`-only rule, because a `for` word
list is not a compound list and nothing but a terminator may precede its `do`.
`} then` / `} do` stay the accepted rc-1-vs-bash-2 family (those words are not
valid continuations there), and a subshell as a condition (`if (true) then`,
`while (true) do`) is task #316's gap, so those rows are unchanged by this
rule. A body that never runs is never parsed, so
`while false; do { echo a; } do echo b; done` is rc 0 before and after; the
discriminating row is `while true`.

Pins:
`safe/fdshell/src/parse/semi/preceded/tests.rs::a_clause_keyword_behind_a_compound_closer_is_found_in_clause_position`
(the clause row at token 9 and the place-gate `None` — the `None` row is what
holds the gate, so dropping it mis-slices the body instead of failing),
`safe/fdshell/tests/block_closers.rs::a_clause_keyword_behind_a_compound_closer_is_accepted`
(the four task rows at rc 0, the `echo a } else echo b` row printing its
words, and the `} then`/`} do` rows kept as rc-1 parse errors, the loop row
under a bounded child).

## A function body is the loop boundary; the escaped signal is converted at the call (task #203)

bash counts loops **inside** a function body only, so a `break`/`continue`
written in a body never reaches the caller's loop: with no loop of its own to
act on, bash warns `only meaningful in a 'for', 'while', or 'until' loop`,
leaves status `0` and carries on, and the caller's loop runs every call. fdshell
propagated the signal out of the body instead, so the body's `break` broke the
caller's loop at the first call.

The conversion belongs at the call, not at the site. The raise in
`safe/fdshell/src/run_dispatch/loop_ctl.rs` clamps `n` to the **global**
`loop_depth`, which counts the caller's loops too, so inside a body the signal
is raised and escapes. `safe/fdshell/src/function_call.rs::call` is the
boundary: after the body runs, `Return` is dropped as before, and
`Break`/`Continue` are reported with the very `CmdError::BreakOutsideLoop` /
`ContinueOutsideLoop` the depth-0 site check bails with and then dropped, so
the caller's loop continues. The status is **not** touched — the raise already
set `$?` to `0` (LESSONS: "`break`/`continue` set the exit status where the signal is raised"), so `set -e` does not fire on the call, and the frame
and the caller's positionals stay restored on that exit path. Returning it as
an `Err` would not work: `run/failing.rs::converts` classifies only
redirect-layer reports, so the report would abort the script at rc 1 instead of
continuing at rc 0.

`source` and `{ …; }` are **not** boundaries — they run their script through
`run_script` and hand the control back unchanged, so a `break` in a sourced file
or a group still reaches the caller's loop, as in bash. An `eval` inside a body
is the body's own boundary.

What stays divergent, measured: when the **body has its own loops** the clamp
still uses the global depth, so the body's loop consumes one level and the
remainder escapes and is reported, where bash clamps to the body's depth, prints
nothing and continues the body. Resetting `loop_depth` at the boundary would be
full parity, but it leaves the depth-0 bail as the only landing — a clamp
redesign, out of this task's scope.

Pins: `safe/fdshell/tests/loops.rs::break_in_a_function_body_does_not_break_the_callers_loop`
(the `continue` twin, the depth-2 row, the counted row, the `eval` row, the
`set -e` row, `a_group_is_not_a_loop_boundary` and
`break_n_in_a_body_with_its_own_loops_is_clamped_to_the_global_depth`), and
`safe/fdshell/src/function_call/tests.rs::break_out_of_the_body_is_dropped_at_the_call_boundary`.

## bash's time report aborts the whole report on one bad format character (task #206)

bash's `print_formatted_time` builds the **whole** report text first and
prints it once at the end (`fprintf(fp, "%s\n")`), so an invalid format
character answers with the diagnostic only — no layout, no newline — and the
statement's rc is unchanged. The trailing newline is unconditional: a format
ending in a space prints `NN.NNN \n`, and one ending in a newline prints
`NN.NNN\n\n`. An empty `TIMEFORMAT` prints **nothing at all**
(`if (time_format && *time_format)`), and `-p` wins over it
(`if (posix_time) time_format = POSIX_TIMEFORMAT`).

`mkfmt` rounds half-up (`rest >= maxval/2 → frac++`) and the rounded second
does **not** carry into the seconds digit: 999_999 µs at prec 3 prints
`0.:00` — the digit slot holds 10 and `'0' + 10` is `:` (measured live).
`%P`'s fraction always renders `00`: `sum_frac = (cpu % 100) * 10` is at most
990, below `maxval / 2` = 5000, so the half-up round never fires — the operand
is dead and fdshell drops it (CATCHING_MUTANTS rule 6; the rendered shape is
unchanged). bash has no `%p` (processor) and no `%L` (max RSS) — measured, so
fdshell has neither; the specifier set is exactly bash's (`%%`, `%[p][l]R/U/S`,
`%E` as real, `%P`).

Pins: `safe/fdshell/tests/time.rs::custom_timeformat_replaces_the_layout`,
`custom_timeformat_appends_its_own_newline`,
`invalid_timeformat_character_warns_and_drops_the_report`,
`empty_timeformat_prints_nothing`, `dash_p_beats_timeformat`,
`timeformat_shell_variable_is_read`, `timeformat_percent_percent_is_literal`,
and the formatter unit rows in
`safe/fdshell/src/time_exec/report/format/timeformat/tests.rs` and
`safe/fdshell/src/time_exec/report/format/timespec/tests.rs`.

## The kernel's `RESOLVE_*` bit values are not in name order — `NO_XDEV` is bit 0 and `NO_SYMLINKS` is bit 2

`unsafe/sys/src/openat2.rs` declared `RESOLVE_NO_SYMLINKS = 1` and
`RESOLVE_NO_XDEV = 4` — a copy from memory that swapped the two. The uapi
header (`include/uapi/linux/openat2.h`, and torvalds/linux) gives
`NO_XDEV 0x01`, `NO_MAGICLINKS 0x02`, `NO_SYMLINKS 0x04`, `BENEATH 0x08`,
`IN_ROOT 0x10`, `CACHED 0x20`. Nothing caught the swap: the builtins' tests
asserted the *parsed* value of `--resolve`, so a swapped constant still
"parsed" to the same number, while every `--resolve RESOLVE_NO_SYMLINKS`
asked the kernel for `NO_XDEV` and the other way around. The rule: never
recall the bit order — read the uapi header or measure the errno — and pin a
flag's **observable** errno, not only its parsed value. The measured errno
table (task #229, Linux 7.3.7, `openat2(2)` on a real dirfd): `NO_SYMLINKS`
over a symlink component (final or middle) answers `ELOOP` and leaves `..`
alone; `NO_XDEV` over an absolute symlink target answers `EXDEV`; `BENEATH`
over `..` answers `EXDEV`. A consequence for error classification: under the
strict mode's resolve flag an `ELOOP` from a base-rooted open can only mean "a
symlink was in the path", so the strict opens classify it as their own
violation (`StrictSymlinkTarget` for a redirect target, `StrictSymlink` for a
program) instead of a generic open failure — the errno is actionable exactly
because the flag makes it unambiguous.

Pins: `unsafe/sys/tests/openat2.rs::resolve_constants_are_the_uapi_values`,
`resolve_no_symlinks_rejects_symlink_components`,
`resolve_no_xdev_rejects_absolute_symlink_targets`;
`safe/builtins/tests/parse.rs::resolve_or`, `safe/builtins/tests/mkdirat.rs::resolve_or`,
`safe/builtins/tests/mkdirat.rs::resolve_no_xdev`,
`safe/builtins/tests/mkfifoat.rs::resolve_or`,
`safe/builtins/tests/mkfifoat.rs::resolve_no_xdev`.

## `set` walks the whole word list: the operands are the words behind the option words (task #249)

fdshell's `set` used to claim its forms one word at a time — `--`, `-o`/`+o`,
`-x`/`+x`, `-F`, `--stdout-capture-limit`, then the first-word cluster — and let
every other word fall through to the external lookup. bash's `set_builtin` walks
the **whole** list, and what it walks is a shape rule, not an arm list:

- `--` ends option parsing and **skips its own word**: the words behind it are
  the operands, and a bare `set --` clears the positionals.
- A lone `-` ends option parsing **after clearing xtrace and verbose** (measured
  bash 5.3.20: `set -x; set -` → `[$-]` `[hBc]`); the words behind it are
  operands. A lone `+` is a pure no-op and parsing **continues**. Measuring "no
  flag change" on a fresh shell hides the clearing: set `x` first.
- The first **signless** word ends option parsing and **is** the first operand;
  every word behind it stays an operand (`set -e foo -x` → two operands, and the
  `-x` is not a flag).
- Inside a sign word, `o` is bash's `-o` mechanism: it consumes the **next word**
  as the option name, so `-o NAME`, `-eo NAME` and `-oe NAME` are one shape. The
  word is consumed only when it is non-empty and not sign-shaped; otherwise bash
  prints the option list and the byte loop continues consuming nothing
  (`set -o -e` lists, then applies `-e`).
- Bash validates the whole word list before applying any of it, so `set -e -z`
  applies nothing. The parse is therefore pure — it touches no state — and its
  error outranks the `builtin`-keyword error.

Two consequences are worth keeping. The operand words run the **same** pipeline
`set --` has always used (expand, IFS-split, glob), so `$_` is the last
**expanded** word on every operand form — which is what let the `set --` arm's
own `$_` store and the frame's `set --` skip retire: one rule, one site. And a
flag word is expanded **before** `set` runs in bash, so the flags of the same
command do not govern its own operands (`set -u $undef` answers rc 0 there); the
substitution therefore runs before the flags are applied.

The probe trap: `$_` is usually probed as `echo "$_"`, and `echo` eats its own
`-e` when `$_` is `-e` — `set -e; echo "$_"` prints the flag, not the word. Use
`builtin echo "[$_]"` or `printf "[%s]\n" "$_"`; every `$_` row in
`safe/fdshell/tests/last_arg.rs` is quoted for that reason.

Pins: `safe/fdshell/tests/set_opts.rs`
(`operands_after_flags_rebind_the_positional_parameters`, `bare_words_are_operands`,
`multi_word_flag_lists_apply_every_word`, `dash_o_works_inside_a_cluster`,
`lone_sign_forms_are_accepted`),
`safe/fdshell/src/intercept/set_scan/tests.rs`
(`dashdash_ends_option_parsing`, `lone_dash_clears_xtrace_and_verbose`,
`lone_plus_changes_nothing`, `signless_word_is_the_first_operand`,
`o_consumes_the_next_word_as_a_name`, `o_consumes_one_word_per_byte`,
`first_word_forms_are_claimed_only_at_word_zero`,
`unknown_byte_aborts_the_whole_walk`),
`safe/fdshell/src/intercept/set_short/tests.rs::the_o_byte_is_a_name_item`,
`safe/fdshell/src/intercept/tests.rs::try_intercept_set_handles_every_form`,
`safe/fdshell/tests/last_arg.rs::set_operand_forms_update_last_arg_expanded`,
`safe/fdshell/tests/xtrace.rs::set_dash_x_traces_commands_on_stderr`.

## The `${#…}` length arm answers the parameter, not the name (task #259)

`${#…}` was the one arm that read its body as a **name** and consulted the
store, so every special and positional length answered the length of a name the
store holds nothing for — `0` at rc 0, where bash answers its own parameter. The
fix is one helper, `ShellState::param_length` in
`src/substitute/resolve/param_name.rs`, reached from the arm **after** the array
arm: a digit run is the length of its positional's **value** (the shared
`positional_value`, so out-of-range and `set -u` keep their pinned answers), and
the other special bytes are the length of their rendered value. Keeping the
exclusivity in the lookup, not in the arm, is the same rule the value arm uses
(LESSONS: "A positional parameter is a parameter, not a variable name").

The trap is the **asymmetry**: `${#*}` and `${#@}` are the **count**, never the
join length, while `${#1}` is the value length — the shared value lookup answers
`*` with the join, so the length arm must special-case `*`/`@` to
`positional.len()`. `${##}` needs no case at all: `special_value(b'#')` renders
the count, and its `.len()` is bash's answer.

Two guards stay. The **empty name** is the count and stays rc 0 under `set -u`,
because the guard runs before the nounset bail — an `UnboundVariable` with no
name names nothing (STYLE §4.7) — and with no positionals the count is `0`, so
the old `${#}` pin stays green. `RANDOM` left the store in task #659: the length
arm reaches the name through `var_value`, which answers a gate-claimed name from
the parameter layer, so it measures the drawn number (LESSONS: "Every arm of a
gate-claimed name answers the parameter layer"). Routing the digit run through
`positional_value` also carries the pinned overflow bail (LESSONS: "A digit run
that overflows keeps the pinned `TooLarge` bail") — rc 1 where bash is rc 0, an
accepted divergence documented in the README.

Nounset stays a **parameter** of the lookup, exactly as the value families do
(LESSONS: "Special parameters render values, so the shared lookup returns owned
`ShortCStr`s"): the arm passes `state.option_on(NOUNSET)`, so a bound parameter
answers at rc 0 and an out-of-range index bails naming the index verbatim, as
bash does. Measure the rc face before pinning it: resolving the layer *removes*
bails, and a stale "bails under `set -u`" pin then freezes the wrong half.

Pins:
`src/substitute/tests.rs::the_length_arm_answers_the_parameter_layer_for_special_names`,
`src/substitute/tests.rs::the_length_arm_answers_the_count_for_the_empty_name`,
`src/substitute/tests.rs::the_length_arm_bails_on_an_out_of_range_positional_under_nounset`,
`src/substitute/tests.rs::the_length_arm_answers_the_drawn_length`,
`src/substitute/tests.rs::the_length_arm_overflow_index_keeps_the_too_large_bail`,
`tests/unset_expand.rs::special_parameter_lengths_answer_the_parameter`,
`tests/positional.rs::braced_positional_nounset_bails_and_specials_stay_bound`,
`tests/random.rs::the_length_arm_answers_the_length_of_the_draw`.

## A close hidden in a `Drop` is invisible to the cleanup module's audit — close by number and `forget` the stale owner

Task #270's audit filed the stage's own capture pair's parent end as a leak:
`close_inherited` skipped the whole own pair (the `j == i` guard), so the
parent end "leaked for the whole stage". Measured, the steady state was
already clean — `run_child`'s extraction `take()`d the pair out of
`capture_pairs`, and the dropped `_` (parent end) ran `LocalFd::drop`: a
close no audit of `safe/fdshell/src/pipeline/child/close_inherited.rs` could
see, because the module's contract says its values are "never dropped" and
the close happens in a `Drop` outside it. The fix makes the close explicit —
the parent end closes by number for every stage, the own child end stays for
`child_main` — and the extraction `mem::forget`s the already-closed parent
end, so its drop cannot close a number the redirect setup reused
(`safe/fdshell/src/redirect/open.rs` opens at the lowest free fd then re-homes
above `MIN_SHELL_FD`; `safe/fdshell/src/redirect/resolve/fd_path.rs` opens at
the lowest free — the freed parent-end number can be reused before the
extraction's drop fires). Rule: an fd close that must survive an audit
belongs in the cleanup module's numeric-close list; a value representing an
already-closed number is `mem::forget`-ed at the site that takes it out.

Pin: `safe/fdshell/tests/pipeline.rs::builtin_stage_does_not_hold_own_capture_parent_end`
— every stage of a blocked pipeline captures
(`builtin openat2 --flags O_RDWR lock %>%f; builtin openat2 --flags O_RDWR
lock %>%g | builtin flock %f %>%m | builtin openat2 --flags O_RDWR lock %>%h`),
so the guard's every inversion leaks a socket into the blocked stage; the
end-to-end capture success stays pinned by
`safe/fdshell/tests/pipeline.rs::builtin_stage_keeps_own_capture_pair`.

## A pass that reads an escape must run before the surface that folds it

Task #289's `${name/pat/rep}` replacement carries bash's `&` rule: every `&`
byte of the replacement is the matched text, and bash checks the **expanded**
STRING for it (`patsub_replacement`), so a `&` that arrived through a variable
counts too. fdshell cannot honour the escape half of that rule, and the reason
is layering, not a missing feature: the word pipeline folds `\&` to `&`
(LESSONS: "POSIX #4.1 escapes: the pair must be skipped by every byte-level
scanner, and folded at every word surface") **before** the arm sees the text,
and the mask the expansion derives carries no `QuotedStart`
(`safe/fdshell/src/mask.rs`), so neither the backslash nor an inner quote is
recoverable downstream. A rule that reads escape information therefore has to
run on a surface that has not folded it yet, or it degrades to the bare rule —
which is what `safe/fdshell/src/substitute/param_op/subst/replace.rs` does:
every `&` byte is the matched text, and `\&` / `'&'` are an **accepted
divergence** (task #745 owns the input-side quote/escape information).

The same layering decides the two sides of the body, which are deliberately
not the same word: the **separator** scan reads the raw mask through
`safe/fdshell/src/substitute/brace/scan/span.rs`'s `Quoter` (machinery sees
inside the braces, so a fully quoted `"${v/a/X}"` still finds its separator),
while the **pattern** bytes keep the byte-level rule where an enclosing quote
makes a metacharacter literal (LESSONS: "The pattern's quote mask is the
word's mask slice"). One rule per layer, both cited in the module doc of
`safe/fdshell/src/substitute/param_op/subst/scan.rs`, so the asymmetry cannot
be read as an oversight.

Pins: `safe/fdshell/tests/pattern_subst.rs::the_ampersand_is_the_matched_text`
(bare `&`, `&` from a variable, the whole expansion quoted — all at bash's
value) and `::pinned_as_measured` (the `\&` divergence, the anchored
`/#pat/rep` / `/%pat/rep` forms, the nameless `${/a/b}`, the quoted pattern
metacharacter);
`safe/fdshell/src/substitute/param_op/subst/tests.rs` and
`safe/fdshell/src/substitute/param_op/subst/scan/tests.rs` (the helper rows,
including the region-start rule's two halves);
`safe/fdshell/src/substitute/tests.rs::subst_operators_split_the_body_both_spellings`.
## A subshell's `(`/`)` pair is counted by the token walk; the byte readers keep the run rule until the operator-token migration

Task **#316** landed `( … )` as a real compound following `{ …; }` shape for shape,
but the pair's granularity differs by layer: the parse layer counts it on the
**token** walk (`parse/subshell_block/closing.rs` — `opens_with_open_paren`
words against `)` words, the `((` pair skip, the `case`-pattern place gate, the
word-boundary closer rule), while the segment/brace/cond layers keep their
**byte** readers — `segment/subshell.rs`'s three predicates (`opens_at`,
`at_run`, `closes_at`) are the one rule the brace scan (`brace/paren.rs`), the
cond counter (`cond/boundary.rs`) and the group's tail walk read. That is one
rule at two granularities (LESSONS: "A word-list rule lives at **two
granularities**"): the tokenizer keeps `(` a word byte, so the glued `(echo` and
the glued closer `( echo a)` are word data at the token level too — the
operator-token migration is task **#750**, and the subshell-as-pipeline-stage
shape is **#749**.

Three decisions the split carries: (1) the closer is a `)` at a word boundary
outside a pattern list — a `case` clause's `)`, a definer's `f()` and an array
literal's `m=(1)` are the inner construct's (the boundary rule keeps `(` out of
the predecessor set, and the byte reader additionally excludes the definer
pair); (2) a `((`-prefixed word skips its own `))` pair — the arith counter, at
both granularities; (3) the brace scan's here-doc operator-word jump has **no
paren twin**: the operand walk stops at `)` (`token_word_end`), so the bytes an
operator word covers never contain a paren and the jump cannot move the depth —
the site is deleted rather than allowlisted (CATCHING_MUTANTS rule 24, the same
fold as `segment/subshell/block.rs`'s `statement_end` start). Pins:
`brace/paren/tests.rs`, `segment/subshell/tests.rs`,
`parse/subshell_block/tests.rs`, `run/subshell/tests.rs`, `tests/subshell.rs`
and `cond/tests.rs` (the body's operators are not boundaries — the counter's
own operators die on the nested rows).

## SO_REUSEADDR frees a TIME_WAIT name, not a live one

Task #331 measured the option's split before pinning it: over a **live** TCP
listener (or a live UDP socket) `SO_REUSEADDR` still answers 98 — the option
never steals a listening port; over a connection the shell **actively** closed
it answers OK with the option and 98 without, in `FIN_WAIT` while the peer is
still open and in `TIME_WAIT` after. Two consequences: the rename pins — which
hold the port with a *live* std listener — cannot pass for the wrong reason,
and the option is safe to set on the server side only (`bind_socket`'s Inet
arm; `connect` never rebinds its own port). The e2e's ordering is
load-bearing: the shell must exit — the active close — while the test's client
is still open, or the *client* takes `TIME_WAIT` on its ephemeral port and the
rebind succeeds even without the option, a vacuous pin. Pins:
`unsafe/sys/tests/sockets.rs::test_set_reuseaddr_reads_back` (the raw
read-back — a bare `is_ok()` would not kill the wrapper's `Ok(())` mutant)
and `safe/fdshell/tests/sockets.rs::listen_rebinds_a_port_its_own_active_close_left_in_time_wait`
(rebind exits 0 post-fix, 98 pre-fix).

## An operator's operand word is classified after expansion, not on the raw token

The `>&`/`<&` operand used to be read as an fd number from the **token** at
parse time (`parse/fd_dup.rs` + `parse/redirect.rs::parse_fd`), so any operand
that needed an expansion stopped being a number and the whole token degraded to
an ordinary argument: `echo hi >&$(echo 1)` filed `1` where bash dups fd 1, and
`2>&$(echo 1)` was a parse error. The fix is not a better parse-time guess —
it is moving the decision to the pass that already resolves words: the parse
hands over `RedirectSource::DupWord` (the word, its mask, its spans, its
`quoted` flag and **whether the operator carried an io-number**, the one fact
the def cannot answer) and `redirect/open/dupword.rs::classify` answers dup /
close / file on the **resolved** name, with bash's asymmetry (a file only when
there is no io-number and the direction is `>`).

The mechanism that keeps it honest: the digit reading is **one predicate**
(`redirect/fdnum.rs::number` — a non-empty ASCII digit run that fits `i32`, no
sign, leading zeros allowed) called by both the parse fast path and the
classifier, so `2>&1` and `2>&$(echo 1)` cannot drift (LESSONS: "The redirect
target is a substitution surface"). The bare (`>& word`) spelling joins the
same family, so `>& $(echo 2)` works too. Pins:
`parse/redirect/tests.rs::the_amp_operator_operand_is_a_word_carrying_its_io_number`,
`redirect/open/tests.rs::a_dup_word_classifies_on_its_resolved_name`,
`redirect/resolve/tests.rs::a_dup_word_resolves_through_the_entry_the_open_pass_classified`,
`tests/redirect.rs::the_amp_operator_operand_expands_before_it_is_classified`,
`tests/fddup.rs::dup_operand_word_expands_to_the_fd_it_names`.

## A `kill -STOP` only queues the signal and fdshell's job state is a consumable `waitid` report, so a job-control row waits for the kernel's task state (task #725)

A row that suspends a job and then asks the shell about it cannot assume the
signal has landed. `kill -STOP` only **queues** it, and fdshell computes a job's
state at list time from a `waitid(WUNTRACED|WNOHANG)` probe on the job's pidfd
(`unsafe/sys/src/localfd/wait_pidfd.rs::poll_stop_or_exit`,
`safe/fdshell/src/state/jobs/list.rs::stopped`) that **consumes** the pending
stop, so `safe/fdshell/src/intercept/bg_cmd.rs::action` answers `Already`
whenever the state it reads is not `Stopped`: the report goes to stderr and the
row's stdout needle is simply absent. The gap between the signal and the query is
a few instructions; the stop's landing is not — 9.3 ms quiet, 23-27 ms under 40
CPU spinners — and the fixed gap the rows relied on is shorter than the landing.
The miss rate is the case: 3/20 and 5/20 of the jobspec matrix under that load,
every miss `stdout=[rc=0]`.

The fix observes the kernel's own task state instead of a wall clock: a bounded
poll of `/proc/<pid>/stat` field 3 for `T` between the signal and the query
(`tests/bg.rs::until_stopped`, and its twins in `tests/fg.rs` and
`tests/job_control.rs`). 0/20 misses in four loaded rounds, ~30 ms per script.
Two caveats travel with it. Field 3 is the state only while `comm` holds no
space, and the bound must not outlive the job: a job that exits before its stop
lands empties the table and the row then fails on `no such job`, so the
suspended job's sleep is sized past the bound — a `/proc` read is a pin with its
own conditions (LESSONS: "The parent-side `setpgid` is the racy one"). Retrying
the whole row would only mask the window, and making the probe non-consuming
would invert the divergences `tests/job_control.rs` pins on purpose.

The same measurement splits the suite's other timing rows in two, by *what the
row waits for*. A row with no budget of its own
(`safe/fdshell/tests/read.rs::run_on_a_tty` writes, closes and `wait_with_output()`s)
can only fail by crossing nextest's kill, so its lever is the kill's width —
measured 0.28-0.33 s under load, nowhere near it, so no pin moves. A row whose
event is a pty report spends a budget **per leg**, and a leg that spends the
shared settle ten times over needs its own (LESSONS: "Test tty-gated behavior
from safe-crate integration tests via `script`"). What no budget absorbs is a leg
whose event never arrives: under the same load one pty leg in three never sees
the end of input at all, so the row is waiting for an event that is not coming —
an event that never fires is not a slow event (LESSONS: "`connect` returns once
the peer is queued in the listen backlog") — and that residual is filed, not
widened away.

## A shell string array's subscript rules are four measurements, and every read goes through the store (task #532)

Task #422 left the shapes below open; each is one measured bash 5.3.20 rule,
and the reusable half is that **all four fall out of the store's own element
order** — no arm invents index arithmetic of its own.

1. **A scalar is index 0, and an element write materializes it.**
   `a=hello; a[1]=x` answers `hello x`, so the first element write copies the
   scalar into the store and retires it from `strings`
   (`state/shell_arrays/entry.rs::set_str_element`), and the bridge in
   `elements_of` then only serves names with no store entry. Reading it the
   other way round — keeping the scalar and skipping index 0 — is what made
   `a=hello; a[0]=x; unset "a[0]"` leave the name bound.
2. **A negative subscript counts elements, not the highest index.**
   `a=(1); a[3]=x` answers `${!a[@]}` = `0 3`, `${#a[@]}` = `2` and
   `${a[-1]}` = `x`, so `-n` resolves against the element **list's** length
   (`substitute/array_fields.rs::element_value`) — a sparse store still lands on
   its last element. A mere scalar has no elements to count and answers nothing
   (bash `a: bad array subscript` at rc 0).
3. **`[@]`/`[*]` slice the element list; `[idx]` slices bytes.**
   `a=(1 2 3); ${a[@]:1:1}` is `2` while `a=(b c); ${a[1]:1:1}` is empty — two
   shapes, one range rule (`substitute/array_fields/op/slice.rs::apply`, on
   `param_op/substring.rs::byte_range`).
4. **`${#name[@]}` and `${#name[idx]}` demand a real array.** bash bails for a
   mere scalar and answers `0` for an out-of-range element of a real array
   (`substitute/array_fields/length.rs::len`); the expansion arm bails for both.

The operator gate is **one** `if` in `substitute/param_op.rs::apply_param_op`
routing an array-shaped name to `substitute/array_fields/op.rs::apply`, which
returns `false` for the families it does not own — refactoring the five existing
arm families (they read the parameter layer **by name**) would have been the
largest change in the repo for a residual. The word-carrying arms reuse the
scalar arms' `arm_value` policy verbatim, so the spelling bit (`:-` vs `-`)
comes free: `a=()` answers `z` to `${a[@]-z}` and nothing to `${a[@]+z}`, while
`a=("")` answers nothing to `-z` and `z` to `+z`. `:=`/`=` is the gate's only
**writer** and takes the shape's *slot*
(`substitute/array_fields/op/assign.rs::arm`): `${a[5]:=z}` writes element 5,
and `${a[@]:=z}` on an empty list writes the whole list — where bash refuses to
write a list shape whose join is empty (`a[@]: bad array subscript`, rc 1, no
write).

Pins: `safe/fdshell/tests/arrays.rs`
(`a_negative_subscript_counts_elements`, `the_operator_arms_read_the_shape`,
`the_assign_arm_writes_the_shapes_slot`,
`a_negative_subscript_takes_the_operator_arms`,
`the_reports_name_the_whole_subscript`, `the_length_arm_demands_a_real_array`,
`the_indirect_shape_answers_the_indices`, `local_scopes_the_array_store`,
`unset_one_element_leaves_the_array`, `scalar_append_concatenates`,
`pinned_as_measured`), and at helper level
`safe/fdshell/src/parse/array_ref/tests.rs`,
`safe/fdshell/src/state/shell_arrays/entry/tests.rs`,
`safe/fdshell/src/substitute/array_fields/op/tests.rs`,
`safe/fdshell/src/substitute/array_fields/length/tests.rs`.

## An assignment updates the exported row of a carried name (task #594)

bash keeps **one** variable with the export attribute, so an assignment reaches
the child with its current value: `export FOO=one; FOO=bar; env` answers
`FOO=bar`, and an inherited row carries the attribute the same way. fdshell
splits the attribute across two stores — an `exports` entry and the inherited
`environ` row, which `state/ctor/seeds.rs` documents as the carrier of "the
parent exported this name" — so the assignment side has to push into `exports`
explicitly, and it did not: `set_var` wrote `strings` only, leaving the child's
row stale (a bare `export FOO` snapshot empty, an `export FOO=one` value frozen)
while `unset_var` already reached **every** store (task #290's pins).

The sync lives at the **door** — `state/setters/vars.rs::set_var`, where the
per-name syncs already are (LESSONS: "A maintained exported name writes both
stores"): `sync_exported_row` writes the new value into `exports` when either
carrier holds the name, so every assignment path inherits it — a plain
assignment, `read`, `for`, `:=`, `_`, the getopts name operand and `OPTARG` —
while a name that carries nothing stays out of the child environment (the #589
pins). The **env filter is not consulted**: `exec/environ.rs::export_entry`
applies it downstream to both stores, so the child-visible result is identical.
`get_environ` already prefers `exports` over `environ`, and every save/restore
structure carries the `exports` half (LESSONS: "A save/restore frame must carry"),
so **no new mirror field is needed**. The one documented bypass is getopts'
`write_counter` (`intercept/getopts/vars.rs`, whose counter write skips
`set_var` for task #590's cursor reason): it calls the helper itself with the
row it builds.

The `export` listing follows the same store: a carried name's row is its current
value (bash `declare -x FOO="bar"`, fdshell `export FOO=bar` — the row format is
the pre-existing listing divergence). `run_env/shell_local.rs::was_visible`
keeps its own filter check: its question is "was it visible to the child", not
"does it carry the attribute", so the two predicates must not merge.

Pins: `safe/fdshell/src/state/tests.rs`
(`an_assignment_updates_the_exported_row`,
`an_assignment_updates_an_inherited_row`,
`an_assignment_to_a_name_carrying_nothing_exports_no_row`,
`an_assignment_and_then_an_unset_leaves_no_store_holding_the_name`),
`safe/fdshell/src/intercept/getopts/vars/tests.rs`
(`an_exported_optind_row_follows_the_counter_into_the_exports`,
`an_unexported_optind_stays_out_of_the_exports`), `safe/fdshell/tests/envvars.rs`
(`an_assignment_to_an_exported_name_reaches_the_child`,
`an_assignment_to_an_inherited_name_reaches_the_child`,
`an_assignment_to_a_plain_name_exports_no_row`,
`the_export_listing_shows_the_assigned_value`) and the two epic rows of
`safe/fdshell/tests/getopts.rs::an_exported_getopts_name_reaches_the_child_with_the_scans_value`.

## A frame converts the call's own open, never the body's abort (task #631)

`run/parent.rs`'s error arm converts a classifying report from an intercepted
command — and, until task #631, one from a user-function call too. Making the
abort scope a `set -o posix` bit broke that equivalence: a special builtin inside
the body aborts **by its own gate**, and the frame's `is_function` arm then
converted the very report the body had decided to propagate, so
`f(){ : >adir; }; f` answered at rc 0 where bash's posix mode ends the run at
rc 1. The fix gives each layer the report it owns: a definition's redirect
belongs to the call, so `safe/fdshell/src/function_call/def_scope.rs` converts
its own open (a function is never special, so it converts in both modes), and the
frame propagates whatever escaped the body, whatever the bit says.

The rule underneath: a layer must not re-decide a decision a lower layer already
made, and a predicate that reads only a report's *shape* cannot see who made it.

Pins: `safe/fdshell/src/function_call/tests.rs::a_failed_definition_open_fails_the_call_with_the_body_unrun`
(the definition's open converts inside the call),
`safe/fdshell/tests/redirect.rs::a_posix_special_builtin_open_ends_the_run`
(the function-frame row of the posix battery).

## Every word of an intercepted command is a substitution surface; the raw-word class was an artifact, not a rule (task #632)

The intercept layer ran **two** word rules for one command shape: the forked-launch
path expanded every word, while the handlers split into expanding ones (`hash`, `cd`,
`colon`, `wait`, `let`, `local`, `set`, `trap`, `eval`, `source`) and ~17 that read
`cmdline.args` verbatim (`read`, `shopt`, `export`, `exit`, `shift`, `alias`, …). bash
has one rule — every word of a simple command is expanded before the builtin runs, and
the builtin parses its own grammar on the expanded fields. The raw class was what the
architecture left behind, not a decision anyone made, and its divergences are
user-visible and cheap: `exit $c`, `shift $n`, `read "$v"`, `shopt -s $opt`,
`alias v=$f$g` answered literally where bash expands.

Four rules landed, each with the reason that generalises:

1. **Every word expands before the handler parses; the handler parses on the fields.**
The shape is `hash_cmd.rs`'s — validate → expand → borrow → parse on the fields →
return the field list — one call per family through `intercept.rs::expanded_words`.
2. **The `%` arm's policy belongs to the family's grammar, not to the pipeline.** A
family that reads an fd-variable word (`cd`'s `%`-path, `shopt --dirfd`, `read -u`,
`send_fd`, `signalfd`, `sendmsg`, `recvmsg`, `export_fd`) *and* a family whose `%` word
is fdshell's own namespace (`jobs`/`bg`/`fg`'s job specs) enter with `Off`, so `%name`
stays verbatim for the grammar to strip; every other family keeps `Fires`. Measured:
under `Fires` `jobs %sleep` becomes the descriptor number and the job row dies, which
is what made the choice for the job families — not a preference.
3. **The assignment-shaped family expands each half with the bare-assignment path.**
`export`'s name now runs `substitute_arg` on the word's own mask prefix (`name_mask`/
`name_spans` beside `value_mask`/`value_spans`), the `local` rule extended. A
`NAME=value` word's halves are not fields, so neither half splits or globs.
4. **`$_` keeps its one rule.** A handler whose words went through the pipeline hands
its field list to the frame (`handled_fields`/`handled_words`); every other handler
keeps the raw rule. The expansion runs before any `cell.borrow_mut()`, because the
pipeline re-borrows the cell (LESSONS: "Never hold a ForkCell borrow across a
recursive call that re-borrows").

What the rule does **not** decide, and why that is the right boundary: a word count
shift can move positional parsing (`timeout $t cmd` splits the seconds word into a
count and a command in bash, and fdshell reads the first field as the count and keeps
the caller's own word 1 as the command), and `export`'s `$_` stays the raw word until
#712 lands. Both are per-family residuals, not the rule's.

Pins: `safe/fdshell/tests/read.rs` (`a_name_word_expands_to_the_name_it_names`,
`the_fold_of_a_name_word_reaches_the_name_rule`,
`an_fd_variable_source_keeps_its_percent`,
`a_word_that_expands_to_no_fields_is_not_a_name`),
`safe/fdshell/tests/shopt.rs` (`the_option_word_is_expanded_before_the_grammar_runs`,
`the_dirfd_pin_keeps_its_percent`), `safe/fdshell/tests/envvars.rs`
(`the_name_word_expands_like_the_value`,
`the_pattern_word_expands_before_the_grammar_reads_it`),
`safe/fdshell/tests/positional.rs`
(`the_shift_count_word_expands_before_the_grammar_reads_it`),
`safe/fdshell/tests/ulimit.rs`, `safe/fdshell/tests/jobs.rs`
(`the_job_spec_word_expands_before_the_resolver_reads_it`),
`safe/fdshell/tests/alias.rs`, `safe/fdshell/tests/getopts.rs`,
`safe/fdshell/tests/signalfd.rs`, `safe/fdshell/tests/backslash.rs`
(`the_alias_name_folds_like_any_other_word`) and
`safe/fdshell/src/intercept/read/tests.rs::run_read_strip_prefix_dollar` (the
literal-`$` spelling is the tokenizer's `\$name`, so the strip rule keeps its pin).

## Starship sanitises untrusted prompt text from 1.28.0, so a pty row that pins a decorator's render selects it by version (task #788)

`safe/fdshell/tests/starship_pty.rs` feeds a marker through one `env_var` module and pins
what the real decorator draws. Starship **1.28.0** (GHSA-xx2g-fvcw-25r5, `34258e4` "remove
terminal control characters from untrusted prompt text") sanitises that text: a **whole
SGR** passes through, a whole OSC 8 link with an empty or http(s) URI passes through, and
every other control byte arrives in **caret notation** (`ESC` → `^[`). Measured byte-level on
this host, `AAA<ESC>[KY` is drawn verbatim on 1.25.1 and as `AAA^[[KY` on 1.28.0, and the
prompt's display width moves with it, 10 → 14 (2026-12-15).

Two consequences for a row that pins a render. **The render is a version fact**, so the row
selects the measured one from the decorator's own `--version` (`measured_render`) instead of
pinning one box's bytes — the install gate's probe read rather than thrown away, which is
what "a version bump can move one row" looks like when it happens. **An end-to-end fact about
a non-SGR CSI exists only below 1.28.0**: there the sanitiser leaves no CSI on the wire, so
the geometry row pins the sanitised render's width and the fact is carried in process by
`safe/fdshell/src/repl/prompt/width/tests.rs::a_non_sgr_csi_is_zero` and
`safe/fdshell/tests/repl.rs::the_display_width_of_a_starship_shaped_prompt_is_measured_from_the_record`.
No other channel rescues it: a config `format` string cannot carry the byte — TOML decodes
`\u001b` to a raw `ESC` and starship's format parser answers `expected escaped_char`, a
literal `ESC` in a TOML basic string is invalid TOML — and a `custom` module is untrusted
text anyway.

Pins: `safe/fdshell/tests/starship_pty.rs` (`measured_render` and its two rows), beside
`safe/fdshell/src/repl/prompt/width/tests.rs::a_non_sgr_csi_is_zero` and
`safe/fdshell/tests/repl.rs::the_display_width_of_a_starship_shaped_prompt_is_measured_from_the_record`;
LESSONS: "A real decorator answers through host channels, so a pty row states every one it
depends on".

## A piped interactive bash is the harness for a history row (task #649)

`printf 'cmd1\ncmd2\nexit\n' | env HISTFILE=$path PS1='$ ' bash --norc -i` is the
measurement shape for anything that reads the history list: bash builds the list only
for an interactive shell, and `-i` on a piped stdin **is** one, so the list records,
`HISTFILE` is the row's own file, and the prompts land on stderr — a listing assertion
is a plain substring check with no pty involved. A pty (`script -qec bash`) is worse
for this: its bracketed-paste sequences (`^[[?2004h`) sit inside the transcript, so a
line-anchored `grep` silently drops the first entry and the comparison reads as a
divergence that is not one. fdshell's own rows keep `script -qec <bin>` because its
prompts go to stdout and the row asserts the transcript, not a diff.

The same harness measures the mutators' boundary bookkeeping, which is the mechanism
worth keeping: `history -c` resets the session's append boundary to **0** (measured:
with `histappend` on and a pre-existing file, only the entries typed after the clear
were appended), `-d` leaves it **alone** clamped to the new length (both directions
measured), `-r`/`-n`/`-s` leave it where it was the same way, and `-a` **advances** it to
the end of the list (measured: three `-a` calls to one file leave bash's file with no
duplicated line) — so the append set is decided by that one counter and nothing else.
`history -n` is a **line** count over the file, not a content comparison (measured: a file
whose lines are already in the list appends nothing, and one with an extra line appends
only the extra). The same harness answers the two rows a review sent back: an **empty edit**
answers rc 0 (fdshell answered the previous command's status), and `fc` on an **empty list**
still runs the editor.

Pins: `safe/fdshell/tests/history.rs` (`history_lists_the_list_in_the_numbers_the_arms_draw`,
`history_clear_resets_the_append_boundary`,
`history_s_appends_one_joined_entry_through_the_policy`,
`history_w_and_a_write_the_list_and_the_session`,
`history_r_reads_and_n_skips_the_read_lines`,
`fc_edits_the_newest_entry_and_records_one_entry_per_line`,
`an_empty_edit_answers_zero_and_runs_nothing`,
`fc_on_an_empty_list_still_runs_the_editor`),
`safe/fdshell/src/history/commands/tests.rs`
(`clear_clears_the_list_and_resets_the_boundary`,
`delete_removes_one_entry_and_clamps_the_boundary`,
`push_leaves_the_boundary_alone_so_the_append_set_is_the_sessions`,
`append_advances_the_boundary_so_a_repeat_appends_nothing_twice`),
`safe/fdshell/src/intercept/fc_cmd/tests.rs::an_out_of_range_specification_clamps`.

## A decorator's input is a store row written at the prompt boundary, and the pin is the argument, not the render (task #673)

A value a decorator consumes through a flag — `$CMD_DURATION`, `$KEYMAP` — is
written **once, at the prompt boundary**, before `PS1` expands and before
`PROMPT_COMMAND` runs. That ordering is the whole mechanism: it is what makes the
value readable *by* the hook, and it is why the write site is the REPL's read loop
and not the prompt pipeline, which stays a pure render. The write is the **store
row only** (the `PIPESTATUS` precedent): the consumer is the prompt layer's
expansion and an init script hands the value over as an argument, so `export -p`
lists nothing and no child inherits a row; a user assignment wins until the next
boundary and is then repopulated, and `unset` is repopulated the same way.

The line editor is **not** that state's home. A prompt session builds a new editor
per prompt, so anything that must outlive one prompt belongs to `ShellState` and
the editor only transitions it. The keymap's default is reported honestly today
because no key selects another mode; when the mode keys land (#775) the mode's
home moves to `ShellState`, while the write site and the reported vocabulary stay
where they are.

The second half is a pinning rule. A value the decorator renders **identically for
every input** has no render difference to assert: starship collapses
`STARSHIP_SHELL=fdshell` to `Shell::Unknown` and its `character` module answers
Insert for any keymap value (measured 1.28.0, 2026-12-16 — `STARSHIP_SHELL=zsh`
with `--keymap=vicmd` does draw the normal symbol, so the vocabulary is real and
only unreachable through fdshell). Pinning a render would therefore pin nothing:
the delivery is pinned as the **argument** reaching the decorator, through the
argv-echoing stub.

Pins: `safe/fdshell/src/repl/line/keymap/tests.rs`
(`the_reported_values_are_the_keymap_spellings`,
`the_write_lands_in_the_store_not_the_export`,
`a_user_assignment_is_repopulated_by_the_next_boundary`,
`unset_then_a_boundary_restores_the_row`),
`safe/fdshell/tests/starship_init.rs::the_prompt_holds_the_decorator_call`,
`safe/fdshell/tests/starship_pty.rs::the_keymap_reaches_the_decorator_as_an_argument`.

## A docs trim drops the README half of an accepted divergence while every pin stays green (task #685)

The README trim (25832511) deleted the per-section deviation lists, and six live
arithmetic rows went with them — each still pinned by a passing test, each named
by a pin comment that cited the README row. Nothing failed and nothing was
reported: the pins stayed green, and the comments' `(README)` references dangled
silently — the same mechanism that turned the `**` negative-exponent row into a
task of its own (#161) after its README line was already gone. Rule: a docs
rewrite changes an accepted divergence's **record**, not only its wording — after
a trim, walk every divergence's pin comment and restore the README row when the
pin still cites it. The walk is what task #685 performed: six rows restored, one
superseded by a newer row, one stale claim (`((x)) &` as a parse error) left out
because it is parity today.

## The launch line is the interactivity gate's, not the mode's (task #695)

POSIX 2.9.3.1's `[%d] %d` requirement — the text Austin Group #1254's accepted
resolution added — keys on **interactivity alone**: Kre's note on #1254 says the
mode is "immaterial for this whether job control is enabled or not", and bash
5.3.20 measures the same on this host (2026-12-15), printing `[1] <pid>` on
stderr under `set +m`. So the launch line's gate is interactivity plus the
**pid half** — `state.interactive && getpid() == shell_pid` — and the pid half is
what keeps a forked `$( … )` subshell and a nested child silent (measured: the
substitution's async list prints nothing). It is deliberately **not** the
boundary's gate: LESSONS: "A status change said at the prompt boundary is said
once, by whoever's probe consumes it (task #679)" adds the monitor bit, because
that family is the `set -m` notification family and this is not.

The moment is the **launch**, not the boundary: measured, the line lands while a
same-line foreground command still runs, and the boundary's completion report is
a separate later line — so the emission sits at the two launch sites
(`run/async_job.rs`'s plain `&`, `postlaunch/pidvar.rs`'s named form), not in the
prompt reader. The number is the launch stamp `%n` reads
(`state/jobs/spec/matching.rs::numbered` answers `launch_seq + 1`), so both
inserters hand the stamp back and the line is actionable.

The pty rows are the split-stream shape of LESSONS: "Test tty-gated behavior from
safe-crate integration tests via `script`" — `BIN 2>errfile`, the row's own
bounded settle, `occurrences`/`contains` pins, the row named after itself. Pins:
`safe/fdshell/src/job_control/notify/tests.rs` for the gate's three shapes, and
`safe/fdshell/tests/job_control.rs::a_background_launch_says_its_number_and_pid_on_stderr`,
`::the_launch_number_counts_launches`, `::set_plus_m_keeps_the_launch_line`,
`::a_named_jobs_launch_is_said_too` and `::a_subshells_async_list_says_nothing`.

## The letters' meanings are the surfaces'; the exclusive pair is a flag machine and the arm set is data (task #704)

The grammar decides which leading words are options and never what a letter
means (`safe/fdshell/src/optparse.rs`) —

LESSONS: "The option-word grammar is said once; the spec is data and each surface keeps its meanings, status and wording"

— so the meanings live with the surfaces that own them, and a second parser for a
second surface is what drifts. Two measurements fix the shape of those meanings.

**The exclusive letters are a flag machine and the last letter wins.** `type`'s
`t`, `p` and `P` overwrite one another while `a` and `f` add
(`safe/fdshell/src/child/type_cmd/mode.rs`), which is why `type -tP ls` answers
the path and `type -Pt ls` the word `file`, and why `type -Pt echo` answers
`file` for the *`PATH`* match: `t` clears `PATH_ONLY`, not `FORCE_PATH`. Reading
the letters as independent booleans (`letters.contains(&b't')`) answers both
clusters alike, and only the cluster rows tell them apart. `-f` is **not** "the
table arms": it drops the function arm alone (bash's `CDESC_NOFUNCS`), so the
keyword, builtin and alias still answer and `type -f f` is `type: f: not found` at
rc 1 — the general status rule, not an `-f` path. `-p` answers the path arm only
and a miss is silence, and `-P` forces the lookup.

**The arm set is data over the one chain.** `-P` selects `[Arm::Path]` alone and
`-f` drops the function arm, both selections over the same `lookup.rs` chain, so
no second scanner answers the second meaning —

LESSONS: "The shared lookup chain takes its arm set as data; each surface keeps its own wording, status rule and divergences"

The render shape belongs to the wording layer (`safe/fdshell/src/child/type_cmd/render.rs`):
the word, the path alone, the line — and the miss is silent for the first two.

**`command -p` searches `confstr(_CS_PATH)`, not `$PATH`.** bash's `CMD_STDPATH`
is that `confstr` string (`unsafe/sys/src/env.rs::cs_path`), with `/bin:/usr/bin`
the POSIX minimum standing in for a platform that reports none, and the search is
the same strict machinery with the list as data
(`safe/fdshell/src/exec/search/stdpath.rs` reusing
`safe/fdshell/src/exec/search/path.rs`'s loop). The builtins table answers first
and the miss is bash's runtime line at 127
(`safe/fdshell/src/child/command_cmd/stdpath.rs`); bash bypasses its hash table
under this mode and fdshell consults none, but bash *inserts* what it finds where
fdshell leaves the table alone — the standing divergence.
