# Testing harness

## `cargo fmt` reformatting can change test formatting
Run `cargo fmt` before `nix flake check`.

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

## Non-raw string literals in escape-handling tests pre-interpret the escapes under test
Testing `printf` backslash escapes with `"a\nb"` fed the test *real* control
bytes — rustc interpreted the escapes — so only the unknown-escape path
(literal backslash-d) ever executed and seven `match` arms in `emit_escape`
had zero coverage (mutants unkillable). Use raw strings (`r"\n"`) when the
input must contain literal backslash sequences.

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
so EOF-driven tty arms are pinnable this way; structure them *wait for the
row's bounded event (`try_wait` for the exit, `poll`-readiness for the hint) →
`kill` → drain* (`wait_with_output`), **never** a stdout read loop — after the
hint a pty with closed stdin delivers nothing, so a blocking `read` hangs
until nextest's 10 s slow-timeout ends the test; reads are issued only when
`poll` reports readiness and stop at the hint, and the event window is bounded
(5 s, under the slow-timeout) because a wall-clock sleep is load-flaky — see
LESSONS: "A mutant "caught" by a flaky test is a false kill — re-run the gate
honestly after fixing the test" (a spin regression is still caught by the
hint-count assertion); and pty output carries `\r\n` plus the echoed input, so
assert with `contains` / `matches(..).count()`, never exact stdout equality.
`safe/fdshell/tests/ignoreeof.rs::run_tty` is the converted shape (task #444);
its sibling `safe/fdshell/tests/repl.rs::run_tty` is task #538's. The general
testability rule behind it: caching a syscall's answer in `ShellState`
(`interactive`, seeded once where the syscall already ran) moves the branch
from *syscall time* into **data** a unit test reaches in-process, and stops
repeating the syscall — fd 0 can be re-pointed by `exec 0<file`, so the answer
is not even stable.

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
event (first output drawn), never a sleep. The consequence: how many EOFs the
harness's close of the pty's stdin delivers to a reader the session has put in
raw mode is **host state** — one pty answers the close, another only the
Ctrl+`D` byte written first, and a byte that lands in the startup mode is
eaten by the cooked line discipline and generates an EOF of its own — so a pty
row whose event is the `ignoreeof` hint pins the hint as a **lower bound**
plus the alive flag, never an exact count
(`safe/fdshell/tests/ignoreeof.rs::eof_on_terminal_keeps_shell_alive`). The
close is worse than host state under load (task #761, measured 2026-12-18
here, 40 spinners at loadavg 50): 5 of 20 legs whose input ends with a newline
lost the end of input **entirely** — the stream ended `fdshell-0.1.0$ \x00`
and polling changed nothing — while the same 20 legs with the EOF **key**
(`\x04`) written with the input answered 20/20. The delivery is a byte, not a
close, so `safe/fdshell/tests/common/mod.rs` writes the key with the row's
input and re-sends it only when the event is absent: so exact-count pins stay
put. The same harness owns the other half — the bytes a shell writes **after**
its needle (the prompt that follows an ignored EOF) belong to the row too, so
the event ends the wait and not the stream, and one more poll-guarded read
runs after it (without that read
`safe/fdshell/tests/repl.rs::termios_is_the_baseline_after_an_eof_with_ignoreeof`
counted the post-hint prompt and failed 5 of 10 under load). That read is not
a general post-event guarantee: a row pinning a *post-event draw* must make
the draw itself the `Seen` needle (task #814: fixed grace failed at loadavg >
100). A non-interactive shell drops `PS1` from its child's environment, so a
row that pins an **inherited** variable sets it after the shell:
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

**The harness's child is not a session leader, and an interactive shell
ignores `SIGTTOU`** (task #18): that `$SHELL` is the session leader and the
pty's leading group, so the row's program starts *inside another session* —
`TIOCSCTTY` answers `EPERM`, and it can hold the terminal as its foreground
group but can never own it. That is enough for both `tcsetpgrp` calls of a
hand-over **and** its reclaim: the reclaim is policed with `SIGTTOU`, and from
a group that no longer holds the terminal the call answers `0` when that
signal is **ignored or blocked** and stops the caller when the disposition is
default (measured with a C probe). bash's `SigIgn` carries `SIGTSTP`,
`SIGTTIN` and `SIGTTOU` (read from `/proc/<bash>/status` while a foreground
job runs), so it needs no handler: the disposition is what makes the reclaim
legal. fdshell takes the same disposition in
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

A typed burst can straddle the raw/canonical seam **between** prompt sessions
(task #720): the editor holds the pty in raw mode only while the shell sits at
a prompt, so bytes `script` forwards while it dispatches, waits a foreground
job or draws the next prompt land in the canonical window, and the kernel
echoes them **on receipt** — ahead of anything the shell says asynchronously
at its boundary. A row that orders the boundary's line against a typed token
then races the echo, not the shell: `stream.find` matches the echo's position,
and the row fails while the notification itself is already in place. The fix
is the row's own event — wait the boundary's line before typing the token, so
every later echo of that word lands after it; a bounded settle would need the
job's whole life in wall-clock, which the event rule above refuses. Pins:
`safe/fdshell/tests/job_control.rs::Step::Until` (the harness's event step),
`safe/fdshell/tests/job_control.rs::run_tty_steps` and the two completion rows
`safe/fdshell/tests/job_control.rs::a_completion_at_the_prompt_is_said_once_and_forgotten`,
`safe/fdshell/tests/job_control.rs::a_named_jobs_completion_is_said_with_its_name_in_the_slot`
— under coverage instrumentation the zero-settle shape failed about half the
runs. The same receipt rule bites a `script`-fed `read -p` row whose pin is a
*contiguous* prompt-plus-output needle (`P[V]du=x`): the echo lands ahead of
the prompt when the input is delivered early and between the prompt and the
output when it is delivered late, so contiguity is delivery timing, not the
pin — assert the prompt and the output apart. Pins:
`safe/fdshell/tests/read.rs::the_read_hands_its_field_list_to_the_frame` (1/10
loaded runs before the split, 0/20 after, `stress-ng --cpu 40`).

The other half of the same family is a job's **state change**, not its echo
(task #729): `kill -STOP` only queues the signal, the prompt boundary's scan
runs before the stop lands, and a `kill -CONT` typed a settle later cancels it
before any scan sees it — so the row's report never happens at all, which no
budget absorbs. The wait is the kernel's own task state (`/proc/<pid>/stat`
field 3 `T`, bounded by `WAIT_STOPPED_TRIES`) and it must run **before** the
line that asks the shell about the job, because the list-time probe consumes
the stop it reports. Measured: 7/20 failures at loadavg 66-80 and 4/20 at 44
before the wait, 0/20 after —
`safe/fdshell/tests/job_control.rs::the_default_operand_at_a_prompt_answers_the_newest_launch_where_bash_resumes_the_stopped_job`.
The fragment is the `-c` rows' `until_stopped` typed at a prompt like any
other line, and the same probe serves the kernel's SIGTTIN stop of a `cat &`
(measured: it breaks on try 0). The poll's own cost bounds the job's
lifetime: each try forks `cut` and `sleep`, so under full-suite load the
100-try bound measured ~6 s — longer than the 0.8–1 s sleeps the `bg` rows
once carried, so the job exited before `T` was seen and the answer became
`no such job` (task #914, rc 1 in a full-suite run). Size the stopped job's
sleep past the poll's worst loaded duration and release the pipes with the
trailing group kill, so the wall cost stays the poll's, not the sleep's.
Pins: `safe/fdshell/tests/bg.rs::every_jobspec_form_that_resumes_a_stopped_job_prints_its_report_line`,
`safe/fdshell/tests/bg.rs::the_default_operand_names_the_word_as_typed_where_bash_names_a_number`.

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

## A harness jobserver's pipes are inherited by test processes: exclude own pipe targets in /proc fd-table assertions
cargo-mutants (and any jobserver-driven harness) passes its jobserver pipe
into every spawned test process as an inherited fd. Pipeline stages and other
forked children inherit that fd for their whole lifetime, so a
`/proc/<pid>/fd` assertion that counts "exactly N pipes" passes under nextest
alone but never holds under the harness. Rule: a test that inspects a child's
fd table must first snapshot its own `pipe:[…]` targets from `/proc/self/fd`
and count only pipes it did *not* open — the same snapshot-and-filter applies
to `socket:` targets (the `nix develop` fd-4 socket measured on task #896),
with the snapshot taken before the child is spawned so no child-created
socket can be filtered away. Second half of the same lesson:
`/proc`-based checks need a stable steady state to inspect, so identify the
state by the full assertion itself (poll until some child satisfies it) rather
than by process position or a sleep — transient states (pre-exec, mid-cleanup)
are not inspectable and must simply be re-polled.

## `git checkout <file>` on an intent-to-add file wipes the file
`git add -N` (intent-to-add) records an *empty* blob for the path.
`git checkout <file>` restores the worktree from the index, so it replaces the
file with empty content — this bit twice in one session. For a file that is
only intent-to-add (never committed), git holds no committed copy to restore
from; to revert a change, rewrite the known-clean content (or keep a backup
copy). Same root as the nix `cleanSource` trap: until the path is actually
staged, the file is invisible to nix builds, and a half-staged (intent-to-add)
file is the worst state — present in git status, empty in the index.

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

## Coverage data is flushed at two choke points — `execveat` and `sys::exit`
`nix build .#coverage` counts a process's hits only if that process writes
its LLVM profile data before it dies, and the repo has exactly two flushes,
both calling the one shared `#[cfg(coverage)]` helper `flush_coverage()`
(crate-internal, in `unsafe/sys/src/exit.rs`): one in `unsafe/sys/src/execveat.rs`
(forked child, just before exec) and one in `unsafe/sys/src/exit.rs` before
`_exit`. The second is the one that matters for the binary: `sys::exit`
calls `_exit`, which deliberately skips every runtime cleanup, and every
top-level exit converges on it (`main`, `-c`/script modes, the `exit`
builtin, REPL EOF), so one flush there covers all of them. Only a process
killed by a signal flushes nothing, so lines executed *only* by a killed
child keep reading 0. Measured on task #139: the flush moved the report
from 1382 to 408 zero-hit lines (965 gained, none dropped) and put 3 hits
on the REPL line-cap bail (`repl/line/reader/cap.rs:25`), which the
integration test `tests/repl.rs::oversize_single_line_is_capped` exercises
but previously never counted.
A flush runs inside the limits the test suite itself sets, so
`flush_coverage` has to defuse them: `ulimit -f 10` (5 KiB `RLIMIT_FSIZE`)
makes the profile write deliver `SIGXFSZ`, whose default action kills the
process — the flush is skipped below an 8 MiB `RLIMIT_FSIZE` and ignores
`SIGXFSZ` otherwise. A test's `umask 0777` would create the profile file
with no permission bits, which `llvm-profdata merge` cannot read — so the
mask is narrowed for the write and restored right after. Rule: a coverage
flush must be best-effort *and* limit-proof; it may never change the exit
status nor leave an unreadable file behind.
The rule this entry used to justify stays, for cheapness and mutation
killing rather than for coverage: when a new builtin prints, pin the bytes
in `safe/fdshell/tests/<name>.rs` *and* exercise the print path from a unit
test in `<module>/tests.rs` (`envfilter/tests.rs::list_prints_rules` is the
precedent). The same pair applies to a cap/bail reachable from the binary:
`repl/line/reader/cap.rs::append_capped` has an in-process test
(`cap/tests.rs::one_byte_over_limit_fails_and_leaves_buf_unchanged`) next
to the end-to-end `tests/repl.rs::oversize_single_line_is_capped`.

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

## Closing fd 2 in a test silences the harness
A test that closes fd 2 (e.g. to leave a low fd hole for a scope test) loses
its panic messages: libtest reports FAILED with an empty failure block, and
later `eprintln!`/`println!` diagnostics vanish. Reopen fd 2 (`/dev/null`)
before the remaining assertions.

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

## e2e tests that assert `rc == errno` must *retry* the load-dependent errnos, never skip them

The shape that reveals the class: the **unmutated baseline** of
`cargo mutants -j4` aborts on a `rc == errno` pin
(`verity::double_enable_is_eexist`), and the immediate re-run is green. The
mechanism is the exit-code channel itself: `handle_builtin_error` returns
`Ok(e.errno())` for a syscall failure, so a kernel/fd transient reaches the
test *as the exit code*, and the suite pins exit codes (`17` EEXIST, `61`
ENODATA, `1`, `42`). Under `cargo mutants -j4` (hundreds of concurrent test
processes), the work `FS_IOC_ENABLE_VERITY` does is exactly the work that
fails transiently: Merkle-tree build + fs transaction (kernel allocations,
btrfs metadata reservations → `ENOMEM`/`ENOSPC`/`EIO`/`EBUSY`), `openat2`
racing the system-wide fd table (`ENFILE`), fork/exec of the tiny child under
memory pressure (`EAGAIN`), a concurrently rebuilt target binary (`ETXTBSY`).

Rules:

- Classify the transient set **in the shared helper** and retry it with a
  bounded budget (`tests/verity.rs`: `TRANSIENT` + `run`'s 9 attempts, 8 × 10
  ms sleeps), never *skip* it. A skip that swallows transient errnos hides the
  pressure, and it corrupts the gate's accounting: a mutant "caught" by a test
  that retries past its failure is a false kill (the flaky-test entry). - Keep
  the graceful-skip set exact: only `ENOTTY`/`EOPNOTSUPP` (fs lacks fs-verity)
  skip. A transient is retried, a non-transient rc is a hard failure. No
  pinned rc is in the transient set, so no pin can be masked. - Absorb spawn
  failures as well: `Command::output()` reports fork `EAGAIN`/`ETXTBSY` as an
  `io::Error`, never as an rc, so a `.output().unwrap()` in a helper is itself
  a flake. - Retrying a *failed* enable is safe for exactly this set: the
  kernel sets the verity flag only in its final success step, so a transient
  failure leaves the file non-verity and the repeat re-runs the identical
  first-enable path — which is why `EEXIST` must stay out of the set (a
  half-enabled file must stay visible). - Give `--enable` a script **of its
  own**, never a composite `--enable; <query>`: `;` is a sequence, not a stop
  (the script's rc is the *last* command's rc), so a composite hides a
  step-level transient — a transient at the enable step leaves the file
  non-verity, the query step prints `enabled=no`, the composite reports rc 0,
  and `run`'s retry then re-runs the whole script against an inode the first
  attempt already enabled (`--enable` → `EEXIST`, and `;` swallows that too),
  so the hard failure names no errno at all (`stage 1 stdout="enabled=no"`).
  One step per `run()`: enable-only, then query-only. - Name the errno in the
  helper's output (`transient rc …, retrying`, `enable failed: rc=… stderr=…`)
  and hand the last output back to the assertion when the budget is exhausted:
  a real gate failure then identifies the errno, and the set grows by one
  constant. - **Verify with fault injection, not with load.** A wrapper at the
  suite's `CARGO_BIN_EXE_fdshell` path that fails 1-of-N invocations with a
  chosen rc (and an interpreter symlink deleted/recreated for the
  spawn-failure class) reproduces the whole class deterministically: injected
  `EAGAIN`/`ENFILE`/`ENOSPC` → suite green with visible retries; injected
  `EINVAL` (22) → suite fails hard; injected `ENOTTY` on the
  **enable-bearing** invocations → graceful skip. An *invocation-level*
  injector cannot show that skip as "suite green": forced on every invocation
  it also breaks the tests that never enable (`query_non_verity`,
  `error_paths`, `dump_non_verity`, `dump_error_paths`), which legitimately
  fail — a verity-less host is a *step*-level fault (the ioctl), not
  invocation-level. A step-level injector (run the real enable, then exit with
  a transient rc) is the only way to prove the composite-script rule. A load
  loop alone rarely exposes it.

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

Generalization (task #740): the single `exec 3>&-` above suffices only for a row
asserting that *one* named fd's state. A row that pins fdshell's **own** low-fd
allocation (the procsub clobber row: a same-command `5>z` must land on the fd-5
report channel) is shifted by *any* leaked fd, not just fd N — cargo-mutants'
jobserver pipe and its fd 5-8 output files both move the socketpair, and the
clobber misses. The harness-safe wrapper is the unbounded loop:
`sh -c 'for f in /proc/self/fd/*; do n=${f##*/}; [ "$n" -gt 2 ] && eval "exec
$n>&-"; done; exec "$0" -c "$1"'` closes every inherited fd above 2 whatever the
harness held, restoring the allocation to fd 3 under any harness shape (verified:
green under held fds 5-8, unchanged in the clean case).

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
whose event never arrives: under the same load one pty leg in three never saw
the end of input at all — the loss task #761 filed, closed by the harness
writing the end-of-input key with the input — so the row waits for an event
that is not coming — an event that never fires is not a slow event (LESSONS:
"`connect` returns once the peer is queued in the listen backlog") — and that
residual is filed, not widened away.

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

## A split-stream row waits on the stderr file, and a `Settle` before a consuming look is a race (task #812)

The split-stream pty harness (`BIN 2>errfile`, task #695's shape) reads the
stderr file **once**, at the end, after `exit` — so a launch line written
only after the shell processes `exit` is lost to the assertion even though
the launch itself happened. The fix is an event on the file, not a wider
settle: `safe/fdshell/tests/job_control.rs::Step::UntilErrLaunch` polls
`std::fs::read_to_string` for [`has_launch_line`] (`::wait_for_launch`) and
types the next line only once the line has landed, turning a silent
end-state loss into a bounded panic that names the number, the file and
the pty stream. Likewise a `Settle(ms)` before a first look that
**consumes** a stop (`jobs`/`bg`/`fg`, via the `waitid(WUNTRACED|WNOHANG)`
probe) is a consumption race a wider settle only lowers the probability
of: wait for the kernel's `T` state with `::until_stopped` first, so the
boundary following the fragment is guaranteed to be the first look.
Pins: `safe/fdshell/tests/job_control.rs::the_status_message_is_stderr_and_the_listing_is_stdout`,
`::the_launch_number_counts_launches`, `::a_background_launch_says_its_number_and_pid_on_stderr`
and `::the_prompt_boundary_says_a_stop_and_the_listing_then_reads_running`.

## A bg job is a forked shell holding the harness's pipes — a timing row ends with a group kill (task #752)

A `sleep 0.8 &` job is not one process: it is a forked shell copy
(`run/async_job.rs::spawn`) that inherits the harness's stdout/stderr pipes, runs
its statement through the foreground path, and holds both pipes for the job's
whole lifetime. A row that captures with `.output()` therefore waits for EOF on the
pipes — for every job's sleep to end — so a timing row's wall cost is the sum of
its jobs' sleeps, not the script's work: the bg jobspec matrix (seven scripts,
each leaving jobs alive at `echo rc=$?`) cost 6.3-6.8 s quiet, ~99% of it the pipe
hold, and crossed its kill only under a concurrent harness. In-script redirects do
not release the pipes: the redirect applies to the grandchild, the job process
keeps fd 1/2 (measured: `>&-`, `2>&-`, `>/dev/null 2>/dev/null` each hold the pipe
the sleep's full length).

The release is the **process-group kill**: `kill -KILL -$pid` (a negative pid names
the group; each job is its own group leader via `job_control.rs::give_the_group`)
ends the whole group at once and releases the pipes (measured 0.112 s, vs a 3.01 s
tail for the pid form on a `sleep 3` job). Two details make it safe as a row's last
words: a job the shell already reaped makes the kill answer rc 1 (`No such process`
on stderr) while a live group still dies, and the trailing `true` keeps the
script's rc deterministic — the rc pin stays "the script ran to the end", the
answer `echo` always gave. `kill` is the external util-linux binary (fdshell has
no `kill` builtin), and the test environment carries it.

This is the flaky-row mechanism behind
LESSONS: "A mutant "caught" by a flaky test is a false kill — re-run the gate honestly after fixing the test": a row whose cost is orphaned sleeps is a false-kill source for every mutant run that includes it, and the harness shapes that build beside the suite (the coverage build, the raw `cargo mutants` baseline) are where the tail bites first. The same rule is harness-side in `tests/common/mod.rs::kill_tree`: a bound that kills only the child leaves the grandchildren holding the pipes.

Pins: `safe/fdshell/tests/bg.rs` (the jobspec matrix row — every script ends
`echo rc=$?; kill -KILL -$a -$b; true`), `.config/nextest.toml` (the row's
override).

## The harness environment's `_` rides into `exports` through the sync, so an exact-count unit row scrubs it (task #793)

Bash sets `_` — the previous command's last argument — in the environment of
every command it spawns, so the harness process carries it and
`ShellState::new()` snapshots it (`state/ctor/build.rs` →
`sys::env::environ_snapshot()`). `$_` bookkeeping then assigns `_`
(`intercept/last_arg_frame.rs` → `state/setters/vars.rs::set_last_arg` →
`set_var` → `sync_exported_row`), and the sync gives **any** name present in
`environ` the export attribute (task #594) — so the inherited `_` enters
`exports` carrying the last argument, and every unit row that pins an exact
`exports` count or the whole `export` listing shifts with whoever runs the
harness. The nix sandbox carries no `_`: the same tree is green under
`nix flake check` and red under `cargo nextest run` from an agent shell — a red
that only the host's environment produces.

Parity decides the fix: bash never lists the `_` variable, inherited or not
(measured — `bash -c 'export FOO=bar; export'` with an anchored
`grep -cE '^declare -x _='` → 0 with `_` and under `env -u _` alike). An
earlier carried-over row read "bash lists `_` too" from an **unanchored**
`grep _`, which matched 70 rows whose underscores sit inside other names and
values. So the `_`-pristine world is the parity-relevant shape, and pinning
there pins bash's shape; dropping the exact pins to membership assertions
lands below it.

Rule: a unit row that pins an exact `exports` count or the `export` listing
must not depend on the harness environment. Scrub the inherited surface in the
harness — `safe/fdshell/src/tests/run.rs::make_cell` keeps only `_` out of
`environ`, the minimal scrub that closes the class, so every future exact row
of the `tests::run` world inherits a `_`-pristine state — or build the state
directly (`exports/store/tests.rs`). A row that genuinely needs an inherited
name pushes it back (`state.environ.push(..)`); it does not re-weaken the pin.

Pins: `safe/fdshell/src/tests/run.rs::make_cell` (the scrub),
`export_multiple_vars` and `export_list_writes_entries` (the two exact rows),
and `export_name_only_lists_the_attribute_form`, which stays a membership pin
for its own row-format reason (task #768). Two consequences to remember: the
integration twin — the `tests/pipestatus.rs` `grep -c` rows, where an
unanchored count sees the `export _=<last argument>` row — is scrubbed at the
harness level in `safe/fdshell/tests/pipestatus.rs::run` (task #857), while
the `export` listing's inherited-name parity itself remains task #769's;
and while a group holds a red row its mutants baseline is dishonest, so run
that gate `env -u _`.

## A best-effort kill's status pin races the producer's natural exit (task #794)

A pin that records a child's **signal** death through a best-effort kill is a
race — and it is a race between the parent's reaction and the child's *own*
exit, not between the kill and anything the shell does afterwards. The
over-cap arm says so in its own comment (`cmd_subst.rs`: abandon the pipe,
`SIGKILL`, "both are best-effort"), and the shell's status is then whatever
the reap recorded: 137 (128 + 9) if the signal met a live child, **0 if the
child had already exited naturally**, because the `SIGKILL` then lands on a
zombie and is a no-op. Under CPU oversubscription the parent's wake → read →
decide → kill path is the slow one, so the pin answers 0.

The observable that gives the mechanism away is that **only the status
moves**: the report count, the unexpanded-draw count and the report's shape
are all unchanged, so a failing run reads as "the shell's exit path changed"
or as a lost report and sends you to the wrong layer. The rate is low enough
to hide — measured on one 32-core host the row flipped 1 run in 20 at 80
spinners and stayed green in every quiet and 40-spinner batch, so a clean
20-run band is no evidence the pin is sound.

The fix is to **shape the producer so the kill cannot lose**, not to widen
the pin: put a bounded statement after the over-cap write
(`echo toolongword; sleep 1`) so the producer is still alive when the parent
reacts. The control measurement is the same row in the blocked shape — 20/20
at both bands, including the 80-spinner band where the `echo`-only shape
flipped — and that is what proves the kill is not lost, only late. The sleep
is a *producer shape*, not a timing assumption: the row still asserts the
status and never the time, and the cost is bounded both ways (the kill lands
within ms of the write, so the duration is unchanged; a kill that were ever
lost exits after the sleep and fails on the status rather than hanging). The
weaker alternative — pinning `Some(0) || Some(137)` — keeps the flake and
drops the only pty-level evidence that the kill happens at all.

Bash supplies the rendering but not the rule, and the two must be kept apart
(bash 5.3.20 through `script -qec "bash --norc --noprofile" /dev/null`,
2026-12-21): a command-position `v=$(kill -9 $BASHPID)` leaves `$?` at 137,
`$(false)` and `$(true)` at 1 and 0 — but a **prompt**-time expansion writes
`$?` not at all, all three leaving the next command's `$?` at 0. A prompt
path that records its substitution's reap status is therefore fdshell's own
rule, and a bash reference for it has to be measured in the command position.

The reusable trick is the shape the deterministic unit rows already use: when
a pin depends on a signal landing, make the target **unable to die on its own
first** — a suicide producer (`sh -c 'kill -HUP $PPID'`) cannot exit
naturally, so the signal half always lands.

Pins: `safe/fdshell/tests/repl.rs::an_over_cap_command_substitution_keeps_the_shell`
(the reshaped row),
`safe/fdshell/tests/repl.rs::an_over_cap_capture_in_the_hook_is_reported_and_the_prompt_keeps_drawing`
(the sibling path, deterministic for a different reason — the converted report
and the hook's own command each overwrite the racy reap status before anything
observes it),
`safe/fdshell/src/cmd_subst/tests.rs::a_killed_child_keeps_its_bytes_and_the_signal_half`
and
`safe/fdshell/src/cmd_subst/tests.rs::the_reap_records_the_substitution_status`.

## The procsub zombie-reap rows' loaded wall time is CPU ÷ share (task #908)

The two accumulation rows in `safe/fdshell/tests/procsub.rs`
(`in_shell_bodies_do_not_accumulate_as_zombies` at 300 rounds,
`assignment_and_prefix_bodies_do_not_accumulate_as_zombies` at 100
rounds × three surfaces) spend real product CPU per round — a fork,
a pipe, a reap — so their round counts cannot be shrunk: accumulation
across many rounds is the pin. Quiet they run 1.78 s and 2.57 s, but
in 8 concurrent full-suite runs (the `cargo mutants -j8` profile,
loadavg to ~177) both were killed at the plain 10 s period in 8 of 8
runs, and with the kill widened they ran 19.78-28.15 s and
9.60-19.05 s across 16 runs. **Rule:** widen only the kill
(`[[profile.default.overrides]]` in `.config/nextest.toml`, period
stays 10 s) and size it from the measured loaded max with ≥2x margin
— 40 s leaves 1.4x over the 300-round row's max, so the kill is 120 s
(4.3x / 6.3x). The reap itself is not the flake: task #912's waited
`sh -c 'sleep 1'` launches already order it, and instrumentation
showed the zombie count already 0 at the first check after the
`done` marker in 16 of 16 loaded runs, the `sleep 30` event arriving
~1 s later. Do not replace that poll with an ordering event, and do
not widen it, until a measurement shows the count still draining
after a proved next-boundary sweep — that shape, if it ever appears,
is a product reap bug, not a bound.
