# Testing harness

## `cargo fmt` reformatting can change test formatting

Run `cargo fmt` before `nix flake check`.

## Cap test memory with a nextest wrapper script, not shell `ulimit`

Shell `ulimit -v` also caps cargo/rustc. A nextest wrapper script
(`.config/nextest.toml`, `experimental = ["wrapper-scripts"]`,
`prlimit --as=134217728 --`) caps only test binaries, so an allocation blow-up
aborts one test instead of waking the OOM killer. Nix builds need `util-linux`
in `nativeBuildInputs`.

## Test fork-children must `sys::exit`, not `std::process::exit`

`std::process::exit` flushes stdio under a mutex another thread may hold at
fork, deadlocking the child (random timeouts). Use `sys::exit`. With
`--test-threads>1`, env and cwd still race; nextest avoids it.

## A forked test child swallows its own panics unless you `catch_unwind` them

The child's libtest harness catches the panic and exits 0. Wrap the child body
in `catch_unwind(AssertUnwindSafe(f))`, `sys::exit` a sentinel, and re-panic in
the parent on nonzero.

## Test `argv[0]`-keyed behavior (busybox mode) by re-execing `/proc/self/exe`

`builtin openat2 --flags O_RDONLY /proc/self/exe %>%exe; builtin exec_fd %exe <name>`,
or use a symlink, which also exercises the basename split.

## Pre-writing more than 4 KiB into a fresh pipe can deadlock under system pipe-page pressure

Pre-fills must fit 4096 B; otherwise write from a forked child while the parent
reads.

## Non-raw string literals in escape-handling tests pre-interpret the escapes under test

Use raw strings (`r"\n"`) for literal backslash input.

## Test tty-gated behavior from safe-crate integration tests via `script`

Safe crates cannot open a pty: use `script -qec <bin> /dev/null` with piped
stdin. Cache syscall answers in `ShellState` (`interactive`) so branches are
unit-testable.

- **Events, not sleeps:** wait for the event (`try_wait`, `poll`; 5 s bound),
  kill, drain. Never loop on a blocking read. Output has `\r\n` and echo, so
  assert `contains`/counts.
- Prompt counts are deterministic only before the event: end with `exit`; EOF
  rows pin `contains`.
- **Pace writes** at the first prompt. EOF count is host state: write `\x04`
  with the input, re-send only if the event is absent, and pin the hint as a
  lower bound. A post-event draw must itself be the `Seen` needle.
- Set `PS1` after the shell (`env PS1=… <bin>`). `script` runs CMD through
  `$SHELL`; pass awkward values via `Command::env`.
- Pin only sizes the row sets (`stty rows N cols M`). Run in-process option
  rows first (`DEFAULTS` shifts).
- At a prompt the pty is raw: Tab completes.
- The row's program is not session leader (`TIOCSCTTY` is `EPERM`);
  `job_control.rs::take_the_group` ignores `SIGTTOU`.
- Streams merge: redirect one (`2>errfile`, named per row).
- Echo race: wait the boundary line before typing a token. Job stops: wait for
  `/proc/<pid>/stat` state `T` before asking the shell.

Pins (`safe/fdshell/tests/`): `ignoreeof.rs::run_tty`,
`::eof_on_terminal_keeps_shell_alive`, `repl.rs::run_tty`, `::tally`,
`::assert_buffered_until_eof`,
`::termios_is_the_baseline_after_an_eof_with_ignoreeof`,
`::an_inherited_env_value_reaches_the_prompt`,
`::a_typed_tab_on_a_prompt_pty_is_the_completion_key`, `common/mod.rs`,
`winsize.rs`, `starship_pty.rs`, `job_control.rs`
(`the_status_message_is_stderr_and_the_listing_is_stdout`, `Step::Until`,
`run_tty_steps`, `a_completion_at_the_prompt_is_said_once_and_forgotten`,
`a_named_jobs_completion_is_said_with_its_name_in_the_slot`,
`the_default_operand_at_a_prompt_answers_the_newest_launch_where_bash_resumes_the_stopped_job`),
`promptvars_is_on_by_default_and_shopt_turns_it_off`.

## `cargo clippy` (no `--all-targets`) skips the lib test target; CI lints it

Run `cargo clippy --all-targets -- -D warnings`. Pass `cstr(&p)` to
`open`/`openat2` by value.

## A harness jobserver's pipes are inherited by test processes: exclude own pipe targets in /proc fd-table assertions

Snapshot own `pipe:[…]` and `socket:` targets before spawning and exclude them.
Poll until the full assertion holds.

## `git checkout <file>` on an intent-to-add file wipes the file

`git add -N` records an empty blob. Rewrite or back up instead; unstaged files
are also invisible to nix builds.

## The nix build sandbox's `/tmp` and `/build` are the host btrfs here, so fs-verity e2e tests run (with skip discipline) under `nix flake check`

Skip only on `ENOTTY` (25) and `EOPNOTSUPP` (95)
(`safe/fdshell/tests/verity.rs`); a memfd tests the error path
(`safe/fdshell/src/child/verity/tests.rs`).

## Coverage data is flushed at two choke points — `execveat` and `sys::exit`

`flush_coverage()` (`unsafe/sys/src/exit.rs`, `execveat.rs`) runs before `_exit`
and exec; signal-killed processes flush nothing. It must be limit-proof: skip
below 8 MiB `RLIMIT_FSIZE`, ignore `SIGXFSZ`, narrow umask, never change exit
status. Pin new output both in integration and unit tests
(`envfilter/tests.rs::list_prints_rules`,
`cap/tests.rs::one_byte_over_limit_fails_and_leaves_buf_unchanged`,
`tests/repl.rs::oversize_single_line_is_capped`).

## A mask-alignment test must bind the variable it probes

An empty expansion asserts nothing: bind it (`v=W`) and pin bytes and mask
(`var_name_consumption_keeps_mask_alignment`).

## Grep for literal-printing tests is not enough: state-asserting unit tests hide the same dependency

After changing a value rule run the whole suite with `--no-fail-fast`
(`src/tests/run.rs::string_assign_unknown_var_is_empty`).

## Verify bash's real output before pinning a test, not the task text

- Measure every claimed example with `bash -c`; task tables are claims.
- Record each row's **shape** (terminated vs EOF-starved changes outcomes); name
  the owner of gaps instead of asserting parity.
- Re-measure fdshell's `master` too. Bisect with
  `git worktree add` plus a separate `CARGO_TARGET_DIR`.
- A bug that no longer reproduces gets pins and doc corrections, not a fix; do
  not fix neighbours.
- Quoting layers distort measurements (an assignment expands its right side):
  pass scripts verbatim.

Pins: `tests/heredoc.rs` (`heredoc_in_a_single_line_group_body_prints_its_region`,
`heredoc_in_function_body`,
`heredoc_of_a_terminated_function_body_line_prints_on_every_call`,
`numbered_heredoc_in_a_function_body_feeds_the_descriptor`,
`mid_run_heredoc_parity_family`, `midrun_block_body_heredoc_is_region_scanned`,
`prefixed_here_string_sibling_dup_sees_the_descriptor`),
`segment/line/tests.rs::flush_line_a_multi_line_run_claims_its_line_stream`,
`tests/cond_blocks.rs::multi_line_mid_run_constructs_with_a_body_heredoc_stay_measured`,
`safe/fdshell/tests/xtrace.rs::ps4_follows_the_promptvars_shopt`,
`safe/fdshell/src/repl/prompt/tests.rs::ps4_follows_the_promptvars_shopt`.

## POSIX redirect order is observable at the filesystem: pin the created-empty-file fact

Redirects apply in written order and stop at the first failure, across fds too,
so keep a plain appended list and test the losers' side effects. Exception
(#482): `/dev/fd/N` opens in the resolver pass, so a failing one no longer stops
later opens.

Pins: `tests/redirect.rs` (`duplicate_write_redirect_last_wins_and_first_is_created`,
`noclobber_duplicate_write_first_target_blocks`,
`an_earlier_failed_open_creates_no_later_target`,
`a_redirect_only_statement_with_an_unopenable_target_fails`,
`a_failing_magic_open_no_longer_stops_a_later_target`),
`redirect/open/tests.rs::opens_run_in_source_order_and_stop_at_the_first_failure`,
`test_targets_stay_in_written_order`,
`test_stderr_dup_and_write_redirect_keep_written_order`.

## A test that hand-copies the implementation pins the copy, not the code

Assert through the real entry point (`Scope::restore`), observably at fd level;
mutate by hand to prove ordering pins. Never commit `dbg` prints.

## Closing fd 2 in a test silences the harness

Reopen fd 2 (`/dev/null`) before further assertions.

## A CPU-burn timing test measures nothing in a release build

Release folds loops: time against `nanosleep`; keep a burn's accumulator under
`black_box` inside the loop (`burn_cpu()`, `unsafe/sys/tests/getrusage.rs`).

- Assert `utime + stime`; the split is the kernel's. `> 0` means non-degenerate.
- `times` truncates fields separately; size burns to the 200 µs print floor (500
  iterations).
- Size burns to kill time under load. Widen `slow-timeout` per test only
  (`[[profile.default.overrides]]`), never globally, and verify the override
  fires.
- `user == 0.00` only for fork-free statements.
- Re-run checks with `--rebuild`; `coverage --rebuild` fails on timestamps.

Pins: `safe/fdshell/tests/times.rs::times_children_total_time_increases_after_wait`,
`safe/fdshell/tests/cmd_subst.rs::word0_deep_nesting_is_bounded`,
`safe/fdshell/src/tests/nest.rs`, `safe/fdshell/tests/loops.rs::run_bounded`,
`unsafe/sys/tests/getrusage.rs::self_usage_succeeds`.

## A pid-derived test port is a shared name; "passes on re-run" is pid luck, not timing

Pid-derived ports collide across binaries, with the ephemeral range and
`TIME_WAIT`.

- In-process: bind port 0 and read back with `LocalFd::getsockname`; connect to
  it (kills byte-order swaps).
- E2E: unique port per call site below the ephemeral range, retry only 98/99,
  with `set -e` so the errno is the status. No sleeps, no `let _ =`.
- Spawned-server rows: assert peer outcomes after the loop; use connected UDP or
  status. Pin collisions by holding the name in the same family.
- Size load loops to the observed failure rate.
- `net/getsockname.rs`'s `Never` arms are unreachable; keep them (STYLE §4.10).
  `SO_REUSEADDR`: #331.

Pins: `safe/fdshell/tests/sockets.rs` (`inet_port`, `run_inet`,
`listen_accept_inet_roundtrip_renames_a_port_held_by_another_process`,
`bind_inet_loopback_renames_a_port_held_by_another_process`),
`unsafe/sys/tests/sockets.rs`,
`listen_handler_addr_alias_sends_listening_socket`.

## Measure every spelling of a command you put in a classification list

`time_exec`'s `TERMINATING` listed `.`, which is `source` and returns. Measure
each command and alias in a behavior list.

## e2e tests that assert `rc == errno` must *retry* the load-dependent errnos, never skip them

Syscall errnos arrive as exit codes. Retry transients in the shared helper
(`tests/verity.rs`: `TRANSIENT`, `run`, 9 attempts); skip only
`ENOTTY`/`EOPNOTSUPP`; keep pinned rcs (`EEXIST`) out of the set. Absorb spawn
errors. One step per `run()` (`;` hides a failed `--enable`). Print the errno.
Verify by fault injection (step-level), not load.

## Disclose a divergence family by rule, pin a sample — never a list as the extent (task #236)

State the rule, pin samples, and say they are not the extent. Rows that may
reach 124 run bounded (`run_capped` if expected, `run_bounded` if a failure).
A closer in command position with empty pairing is reported
(`Pairing::decision`/`observe`; braces excluded).

Pins: `tests/cond_blocks.rs::a_loop_body_that_never_returns_is_bash_parity`,
`::a_stray_closer_in_command_position_reports`,
`tests/block_closers.rs::a_stray_closer_reports_at_preflight`,
`keywords/pairing/tests.rs::the_decision_reads_the_same_stack`,
`comment/tests.rs::the_scan_records_a_top_level_closer`.

## An interactive-shell probe measures the shell that actually starts (task #236)

Here `~/.bashrc` execs fish. Use `bash --norc --noprofile -i`, check the output
names the shell, and quote the exact command.

## A pin that asserts "the parent's fd N is closed" must close it in the child's start state (task #276)

Harnesses leak fds ≥3: spawn via `sh -c 'exec 3>&-; exec "$BIN" -c "$1"'`
(`run_fd3_closed`). For fd-allocation rows close **every** fd above 2 (a loop
over `/proc/self/fd/*`, #740).

## A background-job pin must pin the **job record**, never the output (task #326)

Foreground and background print the same. Pin `jobs.anon_len()` and `$!`, and
end with `wait`. In blocks, the count pins per-iteration jobs. Redirect targets
do not expand `$i`: append to one file.

Pins: `tests/run.rs::async_pipeline_records_one_nameless_job`,
`tests/async.rs::pipeline_is_one_async_job`.

## A test that measures wall-clock under load cannot pin the number (task #484)

Bound clock deltas; pin exactly only CPU deltas around null statements,
counters and structure. Whole-ms values need a window well above the floor
(`sleep 0.2`: 100–2000 ms). Performance records are **deltas** between harness
runs, with machine, date and size (`README.md`, #657).

Pins: `safe/fdshell/tests/time.rs::bare_time_reports_zeros`,
`tests/time.rs::quiet_statement_after_child_cpu_reports_zero_cpu`,
`safe/fdshell/src/cmd_duration/tests.rs::the_answer_is_a_plain_decimal`,
`safe/fdshell/tests/cmd_duration.rs`.

## Only the unpinned half of a bash divergence is the bug (task #574)

`shift n > $#` must keep the positionals (`intercept/shift.rs`); the pinned rc 0
stays. Pins:
`safe/fdshell/src/intercept/tests.rs::run_shift_beyond_the_list_keeps_positional_args`,
`safe/fdshell/tests/positional.rs::shift_beyond_the_list_leaves_the_positionals_alone`.

## A pty's termios baseline is host state, so pins are deltas against a snapshot

Snapshot, then pin deltas. The editor clears only `ICANON`, `ECHO`, `ISIG`,
`IXON` (one per line) plus `VMIN`/`VTIME`; readline is no oracle. A fresh pty is
`0x0`; `TIOCGWINSZ` on a pipe is `ENOTTY`.

Pins: `unsafe/sys/tests/tcgetattr.rs` (`save_apply_round_trip_is_observable`,
`enter_raw_applies_exactly_the_measured_set`,
`restore_round_trip_returns_the_saved_mode`), `unsafe/sys/tests/tiocgwinsz.rs`
(`a_set_size_comes_back_field_for_field`,
`a_fresh_pty_reports_a_zero_size`, `a_pipe_fd_answers_enotty`).

## A pty golden row pins only what the row itself caused (task #648)

Sizes apply from the **next** prompt (`repl/line/session/tty.rs`,
`winsize.rs`). Pin counts from the row's own width; pending wrap is a row;
single-byte keys; end with `exit`. Escapes outside `\[…\]` diverge from bash.

Pins: `safe/fdshell/tests/repl.rs`
(`a_styled_prompt_an_edit_and_the_cursor_are_one_golden_stream`,
`a_non_printing_region_costs_no_columns_in_the_drawn_stream`,
`ctrl_l_at_a_row_set_width_repaints_the_wrapped_line`),
`safe/fdshell/tests/winsize.rs::the_line_rewraps_at_the_width_the_row_set`.

## A real decorator answers through host channels, so a pty row states every one it depends on (task #636)

Set both `HOME` discovery and `STARSHIP_CONFIG` to the scratch file; use only
modules starship answers itself (not `custom`). Pin facts, not renders. Probe
`--version` and skip; add the tool to `package.nix` `nativeBuildInputs`.

Pins: `safe/fdshell/tests/starship_pty.rs`
(`the_drawn_prompt_carries_the_decorators_raw_ansi`,
`the_names_a_decorator_reads_reach_the_child`,
`the_status_and_pipestatus_survive_the_pre_prompt_hook`,
`a_decorator_killed_by_the_scripts_bound_draws_what_it_printed`),
`safe/fdshell/tests/starship_init.rs`, `envvars.rs`,
`safe/fdshell/tests/redirect.rs`, `safe/fdshell/tests/openat2_path.rs`.

## The pty harness hands back the whole transcript, so a pty row pins lines, not stdout (task #21)

Pin plain lines by whole-line order, styled errors by substring, exact strings
only for piped stdout. Seed bash history via `HISTFILE`.

Pins: `safe/fdshell/tests/history.rs`
(`the_arms_expand_and_the_list_stores_the_expanded_text`,
`a_block_line_expands_before_the_block_runs`,
`the_print_of_a_changed_line_goes_to_stderr`), `tests/ignoreeof.rs`.

## A sandbox `chmod` cannot set the special bits, so bash-parity rows that depend on them are derived (task #665)

Derive from `/proc/self/status` and `stat`; `chmod` with `.ok()`; compare
credentials, not literal ids.

Pins: `safe/fdshell/tests/test.rs::owner_group_and_setuid_primaries_match_bash`,
`safe/fdshell/src/child/test/tests.rs::kind_and_mode_ops`,
`unsafe/sys/tests/fchmod.rs::fstat_reports_owner_fields`,
`unsafe/sys/tests/unistd.rs::getegid_matches_proc_status`.

## A `kill -STOP` only queues the signal and fdshell's job state is a consumable `waitid` report, so a job-control row waits for the kernel's task state (task #725)

Before querying, poll `/proc/<pid>/stat` field 3 for `T`
(`tests/bg.rs::until_stopped`, twins in `fg.rs`, `job_control.rs`), with the
job's sleep longer than the bound. The probe
(`localfd/wait_pidfd.rs::poll_stop_or_exit`, `state/jobs/list.rs::stopped`)
consumes the stop. An event that never fires is not slow (#761).
Related: `safe/fdshell/tests/read.rs::run_on_a_tty`.

## Starship sanitises untrusted prompt text from 1.28.0, so a pty row that pins a decorator's render selects it by version (task #788)

1.28.0 passes whole SGR and safe OSC 8, and shows other controls as `^[`.
Select the expected render from `--version` (`measured_render`).

Pins: `safe/fdshell/tests/starship_pty.rs`,
`safe/fdshell/src/repl/prompt/width/tests.rs::a_non_sgr_csi_is_zero`,
`safe/fdshell/tests/repl.rs::the_display_width_of_a_starship_shaped_prompt_is_measured_from_the_record`.

## A piped interactive bash is the harness for a history row (task #649)

`printf … | env HISTFILE=$path PS1='$ ' bash --norc -i` (a pty adds
bracketed-paste noise). Measured boundary: `-c` resets it to 0; `-d` clamps;
`-r`/`-n`/`-s` keep it; `-a` advances; `-n` counts lines.

Pins: `safe/fdshell/tests/history.rs`
(`history_lists_the_list_in_the_numbers_the_arms_draw`,
`history_clear_resets_the_append_boundary`,
`history_s_appends_one_joined_entry_through_the_policy`,
`history_w_and_a_write_the_list_and_the_session`,
`history_r_reads_and_n_skips_the_read_lines`,
`fc_edits_the_newest_entry_and_records_one_entry_per_line`,
`an_empty_edit_answers_zero_and_runs_nothing`,
`fc_on_an_empty_list_still_runs_the_editor`),
`history/commands/tests.rs`
(`clear_clears_the_list_and_resets_the_boundary`,
`delete_removes_one_entry_and_clamps_the_boundary`,
`push_leaves_the_boundary_alone_so_the_append_set_is_the_sessions`,
`append_advances_the_boundary_so_a_repeat_appends_nothing_twice`),
`intercept/fc_cmd/tests.rs::an_out_of_range_specification_clamps`.

## A split-stream row waits on the stderr file, and a `Settle` before a consuming look is a race (task #812)

Wait on the file (`Step::UntilErrLaunch`, `wait_for_launch`,
`has_launch_line`), and use `until_stopped` before a consuming
`jobs`/`bg`/`fg`.

Pins: `safe/fdshell/tests/job_control.rs`
(`the_status_message_is_stderr_and_the_listing_is_stdout`,
`the_launch_number_counts_launches`,
`a_background_launch_says_its_number_and_pid_on_stderr`,
`the_prompt_boundary_says_a_stop_and_the_listing_then_reads_running`).

## A bg job is a forked shell holding the harness's pipes — a timing row ends with a group kill (task #752)

`.output()` waits for every job. Redirects do not release the pipes. End with
`kill -KILL -$pid …; true` (external `kill`).

Pins: `safe/fdshell/tests/bg.rs` (jobspec matrix), `.config/nextest.toml`,
`tests/common/mod.rs::kill_tree`.

## The harness environment's `_` rides into `exports` through the sync, so an exact-count unit row scrubs it (task #793)

Exact `exports` rows must scrub inherited `_`
(`safe/fdshell/src/tests/run.rs::make_cell`); bash never lists it. Run mutants
as `env -u _` while red.

Pins: `export_multiple_vars`, `export_list_writes_entries`,
`export_name_only_lists_the_attribute_form`,
`exports/store/tests.rs`, `safe/fdshell/tests/pipestatus.rs::run` (#857; #769).

## A best-effort kill's status pin races the producer's natural exit (task #794)

If the child exits first, status is 0, not 137. Keep the producer alive
(`echo toolongword; sleep 1`) or unable to die itself
(`sh -c 'kill -HUP $PPID'`); never accept either status. Prompt expansions do
not set `$?` in bash; measure in command position.

Pins: `safe/fdshell/tests/repl.rs::an_over_cap_command_substitution_keeps_the_shell`,
`::an_over_cap_capture_in_the_hook_is_reported_and_the_prompt_keeps_drawing`,
`safe/fdshell/src/cmd_subst/tests.rs::a_killed_child_keeps_its_bytes_and_the_signal_half`,
`::the_reap_records_the_substitution_status`.

## The procsub zombie-reap rows' loaded wall time is CPU ÷ share (task #908)

Keep round counts; widen only the per-test kill (120 s, over 2x the loaded max)
in `.config/nextest.toml`. Do not replace or widen the zombie poll without a
measured drain.

Pins: `safe/fdshell/tests/procsub.rs`
(`in_shell_bodies_do_not_accumulate_as_zombies`,
`assignment_and_prefix_bodies_do_not_accumulate_as_zombies`).
