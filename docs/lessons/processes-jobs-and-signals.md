# Processes jobs and signals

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

The race has a **production** face, and it is the one that costs (task #781):
when the parent's call loses, the job's group was not merely left un-moved — it
was **never created**, because no member ever joined one. `fg`'s group
`kill(-row.pid, SIGCONT)` and `bg`'s resume then answer **ESRCH**:
`task management failed` / `unknown (errno 3)`. Measured 1/60 at loadavg 67 on
this host, and causally — `strace -e inject=setpgid:error=EACCES` reproduces it
**deterministically at zero load**. The announcement `fg` prints lands before
the kill, so a row keyed on the announcement passes over the wrong answer.

The fix is bash's shape, **both halves** (bash 5.3.20, `strace -f -e
trace=setpgid` over a pipeline under `set -m`: a parent *and* a child call per
stage, the child's before its `execve`). The child's half is the race-free one —
a freshly forked child is never a session or group leader, so its own `setpgid`
into the group it owns has no failure path — and the parent's stays as a
best-effort backstop, harmless when the child won (it answers `0` once the child
is in the target group). One residual survives, and it is bash's own: a stage
whose join lands before the leader's group exists answers `EPERM` and keeps the
group it was born into. Both halves stay silent: with the child's half in place
the parent's `EACCES` is the *expected* answer of a won race on every loaded
launch, so reporting it would put a line on stderr for every successful job.

The pins move with it: the decision is data (`job_control.rs::job_controlled`),
and the effect is measured where a process-global fact can be — a forked child
runs `take_the_job_group` and reports its own `getpgrp()` over a pipe
(`job_control/tests.rs`), the `child_reports` shape LESSONS: "A real signal
handler relies on glibc's `sigaction` to fill the restorer" owns. That row is
what kills `replace take_the_job_group with ()` on a quiet host; the pty rows
cannot, because the backstop wins there and hides a no-op'd child half. Their
bounded retries stay, now a safety net rather than the carrier.

## EOF does not mean a process-substitution body has exited — a reap poll must be bounded and retried at the next boundary

A body forked for `<(…)` is reaped **non-blockingly, once**, at the command
boundary (`safe/fdshell/src/state/procsub.rs::reap_bodies`, via
`safe/fdshell/src/redirect/scope.rs::restore`'s drain and
`safe/fdshell/src/run/dispatch.rs::run_parsed`'s sweep): a body still
running at that poll is retained for the next boundary, by design — the
shell never waits for a body. So a test that reads the rendered path to
EOF and then asserts on a single `restore`, or reads the `done` marker
and counts zombies once, races the body: under load the poll lands
before the exit (measured: the first retry 20 ms after `restore`
reaped it), and the marker itself flushes before its own statement's
boundary reap runs. **Rule:** after EOF, poll the reap at fresh
boundaries, boundedly (40 × 50 ms, as `state/procsub/tests.rs` does),
and in a shell script put a *waited* launch (`sh -c 'sleep 1'`) after
the last body and another after the marker before counting — the
waited launch is the ordering guarantee a single drain is not
(task #912: `safe/fdshell/tests/procsub.rs::assert_no_zombies` and
`safe/fdshell/src/redirect/scope/tests.rs::restore_reaps_a_procsub_body_and_accrues_its_times`
were load-flaky at 6/10 and 4/6 loaded runs).

The same test failed in the nix sandbox with `utime=0 stime=0` (task #907).
Measured on the host, that signature is not rusage quantization: rusage
is microsecond-resolution and even a 10-iteration body accrues
~24,000 µs, mostly fork/startup. The 500-iteration body took ~1.1 s
in debug (0.73 s in release) and, under `taskset -c 0`, needed two
retries to reap; under load the reap can land past the 40 × 50 ms
budget, leaving the times at zero before any reap happened. Lowering
the bound to 100 cuts the body to ~0.1–0.3 s while still accruing at
least 31,375 µs (release, `taskset -c 0`) and ~100,000 µs in debug —
three orders of magnitude above the `> 0` floor. **Rule:** size a
rusage-accrual body for wall time, not for the rusage tick: the
floor is microseconds, so a short burn is safe, and a long one
spends the reap-retry budget.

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
runs in a `$(…)` capture and a `wait` arm alike (a backgrounded `read` no
longer blocks long enough to be interrupted, since its stdin is `/dev/null`,
task #919); POSIX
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
`safe/fdshell/tests/trap.rs::a_backgrounded_builtin_reads_dev_null_before_the_signal`.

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
on both paths — the `$( … )` in `PS1` (report, unexpanded draw, keep
prompting) and the same shape inside `PROMPT_COMMAND`, where the converted
report lets the hook run on and the element completes on its last command
(task #771; pinned by
`an_over_cap_capture_in_the_hook_is_reported_and_the_prompt_keeps_drawing`).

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

## A forked body whose pidfd is dropped is a zombie — reap it non-blockingly at the boundary (task #841)

The shell never waits for a process-substitution body, but a body forked
**in the shell itself** is the shell's own child, so dropping its pidfd
leaves it a zombie forever — 300 `defunct` children after a 300-round
`: <(true)` loop. The fix keeps the pidfd in `state/procsub.rs` beside
the kept pipe ends and polls it with `waitid(WEXITED + WNOHANG)`
(`unsafe/sys/src/localfd/wait_pidfd/wait_nowait.rs::poll_exit`) at the command
boundary: `run_parsed` sweeps every statement, and `Scope::restore`'s
drain sweeps the parent-side handlers first. Two asymmetries carry the
rule. A still-running body is **retained** — unlike the pipe ends, which
the drain always closes — so the next boundary can still reap it; a
reaped body drops and its `CpuTimes` accrue through `add_child_times`
(LESSONS: "Report-then-forget removal must reap"), while its status is
discarded. And the poll is exit-only: no `WUNTRACED`, so it never
consumes a stop report, and no blocking wait, so `wc -l > >(cat)` still
cannot deadlock. Only the in-shell expansion keeps the pidfd — a forked
child's body re-parents to init on its `exec()`, and a forked copy of
the state must never poll the parent's bodies.

Pins: `safe/fdshell/src/state/procsub/tests.rs`
(`an_exited_body_is_reaped_by_the_drain`,
`a_live_body_survives_the_drain_until_it_exits`,
`an_already_reaped_body_drops_on_echild`),
`safe/fdshell/src/substitute/proc_subst/tests.rs::an_in_shell_expansion_keeps_a_pidfd_the_drain_reaps`,
`unsafe/sys/tests/kill.rs` (`poll_exit_answers_none_while_live_then_reaps_the_exit`,
`poll_exit_ignores_a_stop_and_leaves_the_report`),
`safe/fdshell/tests/procsub.rs`
(`in_shell_bodies_do_not_accumulate_as_zombies`,
`assignment_and_prefix_bodies_do_not_accumulate_as_zombies`).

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

## A decorator's job count is the recorded tables, not a live probe (task #774)

`$JOBS` — the `--jobs` supplier, written at the prompt boundary by
`safe/fdshell/src/job_count.rs::write` — is `named_len() + anon_len()` on
`safe/fdshell/src/state/jobs.rs`: the jobs still **recorded** in the two
tables, a pure length computation with no syscall. The write sits after
`safe/fdshell/src/job_control/notify.rs::before_prompt`, which in monitor
mode reaps terminated jobs first, so a default interactive prompt counts
live jobs, stopped jobs included. Filtering `Jobs::list()` by state would
be a live probe instead, and its stop probe consumes changes — a second
probe at the same boundary would duplicate the reap and risk
double-consumption. The pinned divergence is the monitor-off case: with
`set +m` the reap does not happen, so a finished-but-unreported job still
counts until `jobs` or `wait` reports it, exactly what the `jobs` listing
shows. The supplier is therefore consistent with the shell's own model of
"recorded", not with liveness.

Pins: `safe/fdshell/src/job_count/tests.rs::both_tables_count_and_a_removal_moves_the_next_boundary`,
`safe/fdshell/src/job_count/tests.rs::an_empty_shell_writes_zero_in_the_store_only`,
`safe/fdshell/tests/starship_pty.rs::the_jobs_count_reaches_the_decorator_as_an_argument`.

## A dispatch-layer builtin's state write dies with the fork unless it rides the report channel (task #721)

`printf -v` is the first state-writing builtin in the **dispatch layer** — every
other one (`read`, `declare`, `export`, `getopts`, …) is an intercept, and an
intercept runs in the parent, so its write lands straight in the store. A
dispatch-layer command is launched as a forked child: its `set_var` lands in the
child's copy of the state and dies there at exit, so the assignment is invisible
to the next command. The fix is task #153's shape, widened to the command itself:
the handler writes through the door (the readonly gate is the child's answer) and
**records** the write on the `:=` channel (`state/report.rs`), `child/run.rs`
re-arms the recorder after the expansion's flush and flushes again once the
command returns, and the parent commits each report through the door a plain
assignment uses — element 0 of an array name, the scalar store otherwise. The
recorder arms for a **plain launch only**, so a stage or a substitution keeps its
write in the subshell, which is bash's rule; an unarmed `record_report` is the
no-op that makes that free.

The door choice is the parity half: the parent's commit goes through
`holds_str_array` → `set_str_element(_, 0, _)`, because bash measures
`a=(p q); printf -v a x` → `${a[@]}` = `x q` — a scalar-only commit leaves the
array's element 0 untouched and the write invisible (`var_value` reads the array
first). The value is the rendered bytes raw, truncated at the first NUL: a shell
variable value is a C string, and bash measures `printf -v v '%c'` → `${#v}` = 0.

Pins: `safe/fdshell/tests/printf.rs` (`printf_v_assigns_and_overwrites`,
`printf_v_writes_element_zero_of_an_array_name`,
`printf_v_value_stops_at_the_first_nul`,
`printf_v_refuses_a_readonly_target`),
`safe/fdshell/src/child/printf/tests.rs`
(`the_write_door_takes_element_zero_of_an_array_name`,
`the_value_is_raw_and_stops_at_the_first_nul`).

## A diagnostic line forked children can write concurrently is assembled in memory and written once (task #892)

A trace line written fragment by fragment — prefix, name, then a space and
argument per argument — interleaves when pipeline stages fork and run
concurrently on the shared stderr: `+ + echoecho  ba`. The race lives in the
emitter, not the tests. `safe/fdshell/src/verbose.rs::trace` already built
its whole line in a `Vec` and made one `write_all`; `safe/fdshell/src/xtrace.rs::emit`
did not, and the pipeline-stage flakes were the price. A diagnostic line
built from several fragments that forked children can write concurrently
must therefore be assembled in memory and emitted with a single `write_all`
(a short line is then one atomic `write(2)` on a pipe, up to `PIPE_BUF`;
`write_all` still loops on a genuinely short write). Pins:
`safe/fdshell/tests/xtrace.rs::xtrace_covers_pipeline_stages`,
`safe/fdshell/tests/pipeline.rs::an_intercepted_stage_prints_one_trace_line`.

## A child-to-parent report channel must never be exported (task #842)

The `:=`/`$_` report channel once rode the capture socket, whose `dup`
into an `exec` (`safe/fdshell/src/exec.rs::prepare_envp` via
`safe/fdshell/src/exec/environ.rs`, rendered as `FDSHELL_SOCKET`) survives
the `execve` and hands any exec'd program — including a `PROMPT_COMMAND`
decorator — a live descriptor on the parent's report channel: the pid
check passes (the injector *is* the direct child), so a `:=` message
became an arbitrary variable assignment in the parent, `PATH` included.
A secret cannot fix this — anything the forked child can read, the
exec'd program can read too — so the channel moved to a dedicated
`socketpair_with_passcred` per launch (`safe/fdshell/src/launch.rs`),
created before the capture pair so its child end keeps fd 5 (the
last-argument report channel `tests/procsub.rs` pins), and never
stored in `state.shell_sock`, passed to `exec_*`, or named in an env
entry. A `SOCK_CLOEXEC` end that is never `dup`ped is unspoofable by
construction; gating the drain site cannot tell a pre-exec sender from a
post-exec one. Pins: `safe/fdshell/tests/report_channel.rs`,
`safe/fdshell/src/state/report/tests.rs`.

## An unbounded `EIO` retry is a spin on a closed pty master, and a one-level `kill_tree` is not a tree kill (task #862)

`repl/line/reader.rs::fill` retried both `EINTR` and `EIO` forever, on the
assumption that a terminal handed to a job's group answers `EIO` and comes
back. When the pty's *master* is gone the kernel answers `EIO` forever too,
so the shell looped in the kernel (`stime >> utime`, ~99% CPU) instead of
exiting — the orphan tail a `cargo mutants` run of the job-control group
left behind. The fix splits the policy in `reader/policy.rs`: `EINTR`
retries unconditionally (handlers flag, they do not act), `EIO` retries
only while `tcsetpgrp.rs::tcgetpgrp` on stdin answers a group other than
`ProcessGroup::of_self()`; a failed probe (non-terminal stdin, closed fd,
closed master) propagates as `AppError::Read`. Pins:
`reader/policy/tests.rs::eio_retries_only_while_another_group_holds_the_terminal`
and `::eio_not_mine_yet_needs_an_eio_and_a_live_probe`.

The harness half is the same shape at process granularity:
`tests/common/mod.rs::kill_tree` killed only the direct children of the
`script` child, so the `fdshell` grandchild survived every bound — and the
pty cleanup paths never called it at all. Descendants are now walked
breadth-first (`descendants` over `children_of`) and collected *before*
any signal, so a parent's death cannot reparent a grandchild out from
under the walk; `GuardedChild` in `common` arms every `script -qec`
spawn in `tests/job_control.rs` so a `wait_for` panic or a nextest
`terminate-after` kill reaps the whole chain on drop. Pins: the
`job_control` suite leaves no spinning stray (a job-waiting shell from
the `fg` rows exits within the job's own duration, pre-existing on
`master`).

## A shell-side cap must be gated before the fork, not at record time (task #950)

The background-job table holds one `pidfd` per job, so a `sleep &` loop
spent fds and processes without bound (200 jobs: 206 fds in the shell,
no shell-side error). The cap (`set --max-jobs`, default 128) therefore
gates at the launch sites — `run/async_job/child.rs::fork_and_run` for
both `&` forms and `run/cmd.rs` for the pidvar form, whose
`cmdline.pidvar` is knowable pre-fork — never at `record_job` /
`postlaunch/pidvar.rs::run`, which run after the fork and would leak a
spawned child. The tables' insert functions stay infallible: the
stop-recording path records an *already-launched* child, and capping it
would orphan it. A finished job still counts until `wait` (or `jobs`,
on a reported termination) removes it — there is no proactive reaping.
Replacing a pidvar job under its own name evicts, so it is not growth
and stays exempt. Pins: `safe/fdshell/tests/jobs_limit.rs`,
`run/async_job/tests.rs::spawn_at_the_job_cap_is_refused_before_forking`.

## A dispatched `wait` arm is reaped by the next round's poll, not by its own (task #49)

Dispatch used to block the parent in `wait_pidfd_rusage` before the round
returned, so an arm child never outlived its round and a decorator that
answered and stayed alive still forced the shell to sit on the child. The
parent now records a `PendingArm` (`wait/pending.rs`: pidfd, capture
socket, captures, `ReleaseKey`, `finished`, matched raw) and returns; the
next round's `build` appends one `POLLIN` reap entry per pending pidfd,
and `run_round` finalizes a ready one with non-blocking `poll_exit()`
instead of dispatching. The keep/release rule (`exit 0 && !finished`)
and capture commit are deferred to that finalization, so a round's `$?`
is the last arm *finalized*, 0 when none was. Three guards ride on the
record itself: `resolve` drops any fire entry whose raw matches a live
arm's raw (the child owns `%?`; the kernel buffers unread data, so no
readiness is lost), the first-ready-per-raw pass in `run_round` prevents
double dispatch within a round, and finalization is gated on
`shell_pid == getpid()` because a forked arm child inherits the table —
its pidfds are not its children. `poll_exit` `Ok(None)` retains the
record, `ECHILD` drops it (a forked child consumed it), any other error
retains and propagates. An arm whose shell never polls again is orphaned
on exit and its captures are lost; there is no script-exit sweep yet.
Pins: `wait/tests.rs::live_arm_excludes_its_fd_and_after_fires_while_it_runs`,
`::pending_only_round_blocks_for_the_arm`,
`wait/round/tests.rs::pending_arm_joins_the_poll_set_and_excludes_its_fd`,
`wait/arm/finalize/tests.rs` (keep/release, `None`/`ECHILD`/error
retention, `shell_pid` gate) and
`tests/wait.rs::an_answered_decorator_that_wont_close_is_answered_by_the_after_arm`.

## A `wait` arm's `break`/`continue` rides a dedicated control pipe, not the exit status (task #50)

A `wait` arm runs in a forked child, so a `break`/`continue` in its body
died with that child: `wait/arm/reap.rs::child_main` discarded
`run_script`'s `LoopControl` and the parent's round returned `Ok(None)`,
re-polling forever. Each dispatch now gets a one-way pipe
(`wait/arm/control.rs`: one kind byte, `1`/`2`, plus a `u32` LE count;
empty, short or unknown-kind frames decode as no control). The child
writes the frame best-effort before exiting with the arm's status; the
parent drops its write end after the fork and the child drops its read
end, so `finalize_pending`'s post-reap read sees the frame or EOF.
Neither existing channel can carry it: the exit code already feeds
`$?` and the keep/release rule (`exit 0 && !finished`), and every
0–255 value is a legitimate status, so no sentinel exists; the capture
socket is drained only when captures are present and its messages carry
fds. The finalizing round collects the *last* finalized arm's control
and merges it trap-wins, after finalizing every ready entry, so pending
arms and captures are never stranded. The count was clamped at dispatch
(LESSONS: "Clamp a `break`/`continue` count at the call site"), but the
finalizing round may run at a shallower depth, so `run_round` re-clamps
to the current `loop_depth` (dropping it at 0); the arm's exit status
stays 0, per LESSONS: "`break`/`continue` set the exit status where the signal is raised".
Because control only becomes visible at finalization, a breaking arm
takes effect one round after dispatch; `exit` and `return` in an arm
still die with the child. Pins:
`wait/arm/control/tests.rs`, `wait/arm/finalize/tests.rs::finalize_returns_the_child_control_and_keeps_a_zero_exit`,
`wait/tests.rs::break_in_an_arm_exits_the_enclosing_loop`,
`::continue_in_an_arm_advances_the_enclosing_loop`,
`::break_finalized_outside_a_loop_is_dropped`,
`::break_2_in_an_arm_exits_both_enclosing_loops` and
`tests/wait.rs::break_in_a_wait_arm_exits_the_enclosing_loop`.
