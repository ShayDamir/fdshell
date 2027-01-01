# Control flow status and errors

## `error-stack` 0.7 uses `current_context()`, not `as_context()`
Use `.current_context()` to extract the context from `Report<T>`.

## `Display` on `ShortCStr` is correct for user-facing error messages; forbidden for data paths
Non-UTF-8 bytes use `from_utf8_lossy` — correct for errors. For data paths,
use `as_bytes()`/`as_c_str()` (lossless). `report_*` functions that know the
position must attach the input line alongside `ParsePosition`.

## `.change_context()` with same-message variants causes duplicate Display output
Outer variant should describe *what* failed, inner describes *why*. Avoid
"Y → because Y" chains.

Accepted instance of the "Y → because Y" chain, adjudicated as decided (task
#526): the `timeout` family. Splitting the flat `CmdError` was the only §2.6
move for its file, §4.3 forbids nesting, and `error_stack` 0.7 has no
`From<Report<A>> for Report<B>`, so `?` cannot bridge two error types — the
split enum has to be bridged by the one `.change_context()` at the intercept
dispatch boundary, and a bridge frame heads the print. So `timeout abc true`
answers the dispatch boundary's `builtin failed` frame (`CmdError::BuiltinFailed`,
task #809) with the actionable `TimeoutError` message as its source, and
under a `builtin`/`command` prefix that message prints twice. Pins pin the
printed shape (headline + actionable message; the count), so collapsing the
chain fails them:
`tests/timeout.rs::timeout_bad_seconds_errors`,
`tests/timeout.rs::timeout_missing_command_errors`,
`tests/timeout.rs::timeout_missing_seconds_errors`,
`tests/timeout.rs::builtin_prefix_on_timeout_prints_the_message_twice`,
`tests/timeout.rs::timeout_bad_option_converts_and_continues`,
`tests/history.rs::history_bad_option_converts_and_continues`,
`tests/history.rs::fc_bad_option_converts_and_continues`,
`tests/sendmsg.rs::sendmsg_bad_socket_converts_and_continues`.

## `dispatch_builtin` exit codes belong in `Ok`, not `Err`
Exit codes (0/1/errno) are shell convention, not errors. `Ok(code)`, only
`Err(BuiltinError::Unknown)` on failure.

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
them all (every executor and `run_script` would have to forward it), so the
gate rides `ShellState::errexit_gated`: `cond/errexit.rs::gated` sets it
around the **non-final** part's `run_part` — and, since task #491, around a
whole `if`/`elif`/`while`/`until` condition's run, wrapped by the condition
callers — and `should_exit` reads it as one extra conjunct; the final part of
a list reached ungated is unwrapped, so a compound that is the command
following the final operator keeps exiting. Three shape decisions carry the
mechanism:

- a `FnOnce` wrapper in the `loop_control::in_loop` pairing idiom — a
  `Return`/`Exit` control and an `Err` raised inside the part escape it, and
  an inline set/restore pair would leak the gate past them; - the restore
  writes the **saved** value, never `false`: a gated part nested in a gated
  part goes back to gated; - `drop(state)` before running the closure — the
  borrow never spans the recursive body.

One mechanism now — the gate (task #491): the condition's old `exempt`
parameter is gone, and the condition callers wrap the condition's **whole**
run in `gated`, so condition failure is data through the same flag. The flag
is state, so it rides the fork copy into a pipeline stage and a background
job, as bash's execution context does. Pins: the unit pins
`errexit_gate_reaches_a_group_body`, `errexit_gate_reaches_a_loop_body`,
`errexit_gate_reaches_a_function_frame`,
`errexit_gate_is_restored_after_the_list`,
`errexit_gate_is_restored_after_a_condition_runs`,
`errexit_gate_is_restored_on_a_returned_control`,
`errexit_gate_is_restored_on_an_error`,
`ungated_compound_as_final_list_element_exits` and
`ungated_compound_body_exits`; the whole bash-measured table (#491's rows
included) is `safe/fdshell/tests/errexit.rs`.

Reproduction trick for any new errexit row: run it with `set -e` **removed**.
If the shell still stops there, the row is not about errexit. That is how
`set -e; for x in 1; do true; done > nodir/x && echo after` proved to be a
failing redirect-open (task #179: fdshell aborted the script with and without
`-e`; the open failure now fails only the command, so the row is a plain
gate-exempt row pinned at bash's value) and how
`set -e; for x in 1; do false; done | cat` stayed a real errexit row: task
#490's non-final-stage exemption, whose mechanism is the stage's own **fork**
— the flag rides the state copy, nothing is gated, pinned at bash parity.

## Bash's `-c` mode exits 127 on an unbound-variable expansion error; script mode exits 1
`bash -c 'set -u; echo $x'` exits **127** on bash 5.3 (the `-c` path reports
the never-executed command as not-found), while the same two lines in a script
file exit **1**. fdshell's `-c` mode reports the child's substitution failure
and exits **1** (the script-mode status) — the plan pinned 1 after probing; do
not "fix" the integration tests toward 127 to match the `-c` quirk.

## A nounset or `${v:?}` expansion failure is fatal in script mode; the REPL absorbs the same error
Task #798 completes the 127-quirk lesson above: bash ends a non-interactive
run at a `set -u` unbound read or a `:?`/`?` report (status 1 in script
mode), while fdshell's per-command conversion continued. The fatal family
is exactly the `ResolveError::UnboundVariable` / `ParamNullOrNotSet` leaves
(`run/failing/fatal.rs` reads the leaf with `downcast_ref`, so a
`change_context(CmdError::Resolve)` on the way up does not bury it); every
other leaf still converts. A fatal landing prints the report once, sets
status 1, and returns the silent `CmdError::FatalExpansion` frame — the
REPL's loop absorbs that `Err` and prompts again, `main_cli` exits 1
without re-printing, and the `Err` unwinds through `cond`/`if`/`loop`/
`group`/`function_call` untouched. A forked launch child cannot tell its
parent with an exit code — `sys::exit` is `_exit`, truncated to 0..=255,
all legitimate statuses — so the child sends a `fatal` tag over the
capture socket (`src/fatal.rs`) instead of `$_`; pipeline stages, subshells
and `$(…)` need no tag because the fatal `Err` dies with the forked child
and the parent continues. Pins:
`tests/set_opts.rs::nounset_failure_is_fatal`,
`tests/repl.rs::nounset_in_a_command_reports_and_keeps_the_shell`.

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

## POSIX `wait` with no operands returns 0, whatever the reaped jobs exited with
POSIX 2.14 (`wait` with no arguments) is not "the last job's status":
`false & wait; echo $?` is `0` in bash 5.3.9 and in POSIX. fdshell's
`reap::wait_all` returns `Exited(0)` for the same reason the pid form keeps
the child's status: the no-operand form's contract is
"reap everything, succeed". `wait <pid>` keeps reporting that child's exit
code (`false & wait $!; echo $?` → `1`, pinned in `tests/wait.rs` and
`tests/async.rs`). Do not "fix" the no-operand form to propagate a child's
failure — it is parity, not a gap.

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
and the units dispatcher invents no error paths. And the plain-`&` flag is the
parse layer's, handed to the entry as an argument (a condition slice carries
no `&` byte, task #356) — and since task **#716** the entry's wrap makes the
**whole** list one job: `spawn_list` forks the entry's text and the child
re-enters `run_units` with every unit foreground, so the per-unit ride (task
#326) is retired and the `run*` signatures shrank. A text that yields one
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
the whole-list job at the flag (task #716), the immediate control exit) and
`tests/cond_blocks.rs::the_condition_runs_every_command_and_gates_on_the_last`
(this task's table and the flipped #498 family, at bash's measured values; the
file shape that mixes the sources is pinned at fdshell's value and names
bash's, because the parse layer hands the condition only the first logical
line's region — that half is the parse layer's rule, not the split's).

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

## The abort channel's membership is a named frame list; the posix gate is name-based, so the mode split is free (task #771)

The abort channel — the reports that end the run — is decided by one negative
predicate: every frame except the parse layer's (`CmdError::Parse`) and the
invariant's (`CmdError::Never`) is a runtime report and converts — printed,
status 1, the shell continues — because bash's default mode continues on all of
them (measured). `run/failing.rs::classifies` names the membership in one
place, so a future frame joins the fatal list by adding one arm there.

The mode split is free because the gate is name-based, not frame-based:
`keeps_abort` is `is_special(name) && posix` — a special builtin keeps the
abort under `set -o posix` (POSIX #2.14) and converts in the default mode, for
every frame the widened predicate covers. One widening produces both halves of
bash's answer.

A converted failure reaches errexit through the existing status channel: the
conversion sets `last_status` and returns `Ok`, so the gate, errexit and trap
machinery run on it as they do on any status, and there is no second check at
`run_one`. The `&&`-list case is the existing short-circuit plus the `ran`
guard (LESSONS: "Errexit fires on the final part's status, so a skipped `&&`
tail must be excluded with a `ran` guard").

The #809 residual is closed: `fc`, `history`, `timeout` and `sendmsg` no
longer re-context to `CmdError::Parse` at the dispatch boundary — their
bridges (`intercept/dispatch/bridge.rs`) frame every non-`Never` report as
`CmdError::BuiltinFailed`, so the negative predicate converts them in both
modes, and a `Never` still aborts. Pins:
`safe/fdshell/src/run/failing/tests.rs` (the negative predicate's rows
and the composition's two gate arms),
`safe/fdshell/tests/redirect.rs::the_decision_halves_convert_in_default_and_abort_under_posix`,
`safe/fdshell/tests/loops.rs::break_2_outside_loop_reports_and_continues`,
`safe/fdshell/tests/history.rs::history_bad_option_converts_and_continues`,
`safe/fdshell/tests/history.rs::fc_bad_option_converts_and_continues`,
`safe/fdshell/tests/timeout.rs::timeout_bad_option_converts_and_continues`,
`safe/fdshell/tests/sendmsg.rs::sendmsg_bad_socket_converts_and_continues`.

## Negating a status corrupts PIPESTATUS unless the raw status is snapshotted (task #96)

`PIPESTATUS` is not stored: `state/shell_arrays/pipestatus.rs::elements`
renders `pipe_status_prefix` plus `last_status` (no status has two
owners, task #652). Inverting `last_status` in place for a `!` prefix
therefore rewrites the array's last element, and going through
`record_status` is worse — it clears the prefix. The negation needs its
own door (`ShellState::negate_last_status`): save the raw status in a
`pipe_status_last` snapshot the render prefers, invert `last_status`,
and clear the snapshot in both status doors (`record_status`,
`record_pipeline_statuses`). The same "marker must outlive the return"
rule applies to errexit: `should_exit` consults state *after* the
statement returns, so negation also sets a `status_negated` flag the
doors clear. Pins: `state/tests.rs::negate_last_status_leaves_the_pipestatus_raw`,
`state/tests.rs::status_negated_marks_only_the_just_negated_status`,
`tests/pipestatus.rs::a_negated_pipeline_keeps_pipestatus_raw`. A
statement prefix is also a segment-scanner concern: `keywords::statement_prefix_len`
strips `!` runs (in either order with `time [-p]`) wherever
`time_prefix_len` made a block/group/subshell one segment, so
`! { …; }` and `! ( … )` keep their `;` inside the span.
