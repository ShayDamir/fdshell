## Background tasks

A subprocess can be launched in the background and tracked under a name:

```shell
# launches server as a named background task
run_server params &>&server
# waits until server is finished and receives its captures
waitpid &server
```

The shell stores the task (a pidfd plus its capture context) in the task
variable `&server`; `&>|&server` overwrites an existing task. Because a pidfd
stays valid and unique for the lifetime of the child, this avoids the
PID-reuse races of the traditional `$!` / `kill` pattern. Quoting the whole
word quotes the operator: `run_server '&>&server'` is a plain argument and
launches no task, as bash does.

The plain POSIX `&` operator backgrounds a statement with no name at all. The
job is the shell forked: the child runs the statement through the identical
foreground path (functions, builtins, `cd`, a pipeline as one job) and exits
with its status, while the parent records the child as a **nameless job** that
`$!` reports and `wait` reaps, and continues immediately with status 0:

```shell
sleep 3 &              # background job, the shell keeps going
echo hi & echo fg      # both run; the parent never waits for the job
sleep 3 &
wait                   # reap every nameless job
```

A nameless job's state changes die with the child, so `cd /tmp &`, `exit &`
and `break &` leave the parent untouched: the loop-control keywords (`break`,
`continue`, `return`) are jobs too — the child runs the keyword in its own copy
of the shell and the signal dies with it, so the parent's loop, function frame
or script runs on with status 0 (`for i in 1; do break & echo x; done` prints
`x`, as bash does). Bash parity there is stdout and status only: bash warns for
a top-level `break`/`continue`/`return`, fdshell prints its own report from the
child and nothing for a `return` that escaped. **Every** statement form is a
job: the `&` is consumed by one wrap above the dispatch, so a top-level
compound (`for … done &`, `time cmd &`), an assignment-only statement (`x=1 &`),
`unset`, `umask`, an array literal (`x=(1 2) &`), an arithmetic command
(`((1+1)) &`) and a definition (`f() { echo d; } &` — the parent loses the
function, as bash does) all fork, and their state changes die with the child.
`&` is only the operator at a word's start: `a&b` stays one word, `"&"` is data,
`&&`, `&>file`, `N>&N` and `|&` keep their meanings, and a `>` before it owns
the byte (`cat > &f` is a redirect). A `&` must terminate a command —
`& echo b`, `echo a ; & b`, `echo a & ; echo b` and `echo a & | cat` are parse
errors that run **nothing**, as in bash.

A **here-doc** belongs to the statement the `&` terminates: the body lines under
that line are its body, not statements of the shell. A second here-doc written
**behind** the `&` on the same line is a statement of its own, and each operator
takes the body it owns — the line's body regions are handed out in operator
order:

```shell
cat <<A & cat <<B    # the job runs `cat <<A`; `cat <<B` runs in the foreground
x                    # the background statement's body
A                    # its delimiter line
y                    # the foreground statement's body
B
wait                 # reap the job; a `wait` with lines below it opens the
                     # event-`wait` block, so write `wait;` or keep it last
```

A `&` written **inside a block's text** separates statements inside the block;
it does not end the block. The closer may sit right behind it on the same line,
and the statement in front of the `&` becomes a background job of the body, so
`$!` and `wait` see it:

```shell
for i in 1 2; do echo hi & done    # one job per iteration, `done` closes the loop
{ echo hi & }                      # the group's body statement runs as a job
case x in x) echo a & ;; esac      # `;;` ends the arm, `esac` ends the block
if true & then echo x; fi          # a `&`-terminated condition runs as a job
f(){ echo hi & }                   # the function body keeps its `&`
```

`for`'s word list stays strict: a **standalone** operator word anywhere in it is
the operator, not a word — the `&` (task #360), `&&`, `||`, the pipeline `|` and a
`;` that is not the list's own terminator before `do` (task #524), and a
word-opening `(` or the bare `)` (task #470, the tokenizer keeps `(` a word
byte, so a word that *opens* with it is that operator) — so
`for i in 1 & do :; done`, `for i in 1 & ; do :; done`, `for i in 1 && ; do :;
done`, `for i in 1 | ; do :; done` (`&;`, `;&` and `; & ;` spell the same list)
and the newline spelling
(`for i in 1 &` newline `do :; done`) are parse errors — bash stops at rc 2,
fdshell at rc 1 with `expected 'do'`. A quoted `"&"` / `'&'` / `"&&"` / `"(a)"`,
an escaped `\&` / `\(` and a glued `x&` stay word data (bash parity), while a
`(` **inside** a word stays word data where bash stops at rc 2 (accepted
divergence, task #470). A `&` behind a `&`, or a `;;` behind a `&`
outside a block (`echo a & ;;
echo b`), is the parse error that runs nothing. A `&`-terminated **condition**
is a background job too, one per condition run, so a loop records one per
iteration (`while : & do …; break; done`): the arm it gates sees the async
status 0 (`if true & then echo x; fi` prints `x`, and so does
`if false & then echo x; else echo y; fi`), the condition's side effects stay
in the discarded child (`if cd /tmp & then :; fi` leaves the cwd alone), and the
`&`-newline form is the same shape (`if true &` newline `then echo x; fi`). A
trailing `&` makes the **whole** AND-OR list one job (task #716, bash's shape):
`echo a && echo b &` is one job whose `$!` is the list's pid, with the identical
output set. A condition whose last part is short-circuited away
(`if false && true & then echo x; fi`) prints `x` like bash — the list is one
job, the arm gates on the async status 0, and the short-circuit itself dies in
the child. A **group** condition (`{ … } &`) has been a background job since
task #188 and is at the same parity since task #716: fdshell backgrounds the
whole list and the recorded `cmd` text is the list's, as bash's is. Every
compound condition is a job too (`if for i in 1; do echo
y; done & then echo x; fi` records one, task #705). The fully **empty** condition of this
family (`if & then`, `while & do`) is a parse error since task #299 — there is
no condition to background (see "Conditionals and loops").

The POSIX `wait [pid…]` builtin reaps background tasks by pid (or every task
when given no argument) and sets `$?` to the last reaped status; `$!` holds
the last background pid:

```shell
builtin false &>&j
wait $!            # reap by pid; $? is the child's exit status
wait               # reap every background task (POSIX: status 0)
echo hi &
wait $!            # reap a nameless job by pid; $? is its exit status
```

## The jobs listing

`jobs` lists every background job of the current shell execution environment —
**both** tables, the named `&>&name` tasks and the plain-`&` nameless jobs — in
ascending launch order, one line per job, `[<job>] <marker> <state> <command>`:

```shell
sleep 3 &                # nameless job: the slot holds its pid
sleep 2 &>&db            # named job: the slot holds its task name
true &>&report           # finished before the listing runs
sleep 1                  # let it finish
jobs                     # [24913]   Running sleep 3
                         # [db] - Running sleep 2 &>&db
                         # [report] + Terminated true &>&report
jobs                     # [24913] - Running sleep 3
                         # [db] + Running sleep 2 &>&db   (the reported row is gone)
jobs %2                  # [db] + Running sleep 2 &>&db   (a job ID prints only its row)
wait                     # both tables drained, nothing left to list
```

The listing is single-spaced where bash pads its columns, and its command column
is the text the launch stored, verbatim — bash appends ` &` to a running row.
Pins: `safe/fdshell/tests/jobs.rs::markers_and_forgetting_cover_both_tables` and
`::a_running_job_is_listed_twice_and_kept`, with the order stamped by
`safe/fdshell/src/state/jobs/list/tests.rs::list_sorts_both_tables_by_launch_order`.

The report-then-forget rule is the prompt boundary's too (see "Job control: the terminal,
the groups, `fg` and `bg`" below): a termination the boundary has said is gone from both
tables, and a stop the boundary has said reads `Running` here afterwards, because the probe
that reported it consumed the change. Pins:
`safe/fdshell/tests/job_control.rs::a_completion_at_the_prompt_is_said_once_and_forgotten`
and `::the_prompt_boundary_says_a_stop_and_the_listing_then_reads_running`.

- **The numeric job model.** bash's `[%d]` slot is a job number; fdshell has no
  job numbers, so the slot carries the **task name** of a named job and the **pid**
  of a nameless one — the launch order, the markers and the removal rules are
  bash's, and the job-spec operands below are resolved by their own rules. What
  stays rejected is the rest of bash's option vocabulary: `jobs` takes `-p` and
  `-l`, whole or inside a cluster, and `builtin jobs`. bash answers the words
  fdshell reports (measured, task #678): `-x` silently at rc 0; `--` and the bare
  `-` — both with bash's leading-percent warning — by listing **everything**;
  `foo` with a warning then `no such job` at rc 1. Pins:
  `safe/fdshell/src/intercept/jobs_cmd/tests.rs::every_argument_is_rejected`,
  `::builtin_prefix_is_accepted` and
   `safe/fdshell/src/intercept/jobs_cmd/format/words/tests.rs::every_word_that_is_not_one_of_the_two_flags_is_rejected`.
- **Job-spec operands** (task #678), XCU's `jobs [-l] [job_id …]` with fdshell's
  `-p`: no operands is the whole listing, and each operand prints **only its own
  row**, in **argument order**. `%%` and `%+` answer the current job — the one this
  shell launched most recently, running or stopped — `%-` the launch before it, and a
  single job is **both**; `%n` is fdshell's launch stamp read from 1, so a number whose job a
  report has forgotten is gone for good (bash agrees it is gone; whose number a *fresh*
  launch takes is bash's own allocation — the LESSONS measurement of task #677's block);
  `%str` is the unique job whose command *begins*
  with `str` and `%?str` the unique one whose command *contains* it, both read on
  the stored text; the bare `%` is the current job, while `%?` alone matches every
  row. Each printed row keeps the marker the whole snapshot gives it, and the
  consumption rules are the flag shapes' own — a report format reports-then-forgets
  through an operand too, `-p` consumes nothing. Pins:
  `safe/fdshell/src/state/jobs/spec/tests.rs` for the grammar and the match, and in
  `safe/fdshell/tests/jobs.rs`
  `::a_job_id_operand_prints_only_that_row`,
  `::operands_print_in_argument_order_and_a_duplicate_prints_twice`,
  `::a_report_through_an_operand_forgets_the_job`,
  `::the_pid_list_with_an_operand_prints_only_that_pid` and
  `::the_marker_and_string_forms_answer_the_jobs_they_mean`.
- **The two job-spec errors, one line each.** Nothing matched, or more than one did
  (`ambiguous`): fdshell says one actionable line at bash's rc — `jobs: '%sleep':
  ambiguous job specification`, `jobs: '%9': no such job` — and the report converts
  (task #771), so the run carries on with the next command; bash splits the
  ambiguity into two lines and carries on at rc 0 too. Pins:
  `safe/fdshell/tests/jobs.rs::an_ambiguous_operand_is_reported_at_rc_1` and
  `::an_operand_that_matches_nothing_is_reported_at_rc_1`, and through the two
  builtins `safe/fdshell/tests/fg.rs::an_ambiguous_match_through_fg_is_one_line_at_bashs_rc`
  and `safe/fdshell/tests/bg.rs::an_ambiguous_match_through_bg_is_one_line_at_bashs_rc`.
- **Every operand resolves against the snapshot** taken before any removal — the
  rule the markers already follow — so a **duplicate** operand for a job this run
  reports prints its row **twice**; bash, resolving per argument, prints it once and
  answers its second `%1` with `no such job`. Where nothing is reported, both print
  twice. Pin: `safe/fdshell/tests/jobs.rs`
  `::a_duplicate_operand_of_a_reported_job_prints_twice`.
- **A bound fd variable does not steal a job-spec word.** fd's fd variables own the
  `%name` namespace (and `%?` is the `wait` arm's matched descriptor), and the
  job-spec families (`jobs`, `bg`, `fg`) enter the word pipeline with the `%` arm
  **off** (task #632), so `jobs %sleep` is a job spec even when `%sleep` is bound to
  a live descriptor — for the families whose `%` arm fires the same word is the fd
  number. Quoting is not needed here (it is, for those commands). Pins:
  `safe/fdshell/tests/jobs.rs::a_bound_fd_variable_does_not_steal_the_job_spec_word`.
- **The markers.** `+` on the most recent launch, `-` on the launch before it, a
  plain space on every older row — counted over the whole snapshot **before** any
  removal this run performs, so markers move as launches and removals move (bash
  measures the same movement, its padded columns aside). Pins:
  `safe/fdshell/src/state/jobs/spec/tests.rs::the_last_two_launches_carry_the_markers`,
  `safe/fdshell/tests/jobs.rs::markers_and_forgetting_cover_both_tables` and
  `::markers_move_across_a_removal_over_both_tables`.
- **The state words are computed at list time** by the zero-timeout pidfd poll,
  never a stored bit — `Running` and `Terminated` are fdshell's two words; the poll
  sees "exited", not an exit status, so **one** word covers every termination where
  bash splits `Done` / `Exit n` / `Terminated <sig>`. `Stopped …` arrived with task
  **#18**'s job control, answered by a non-blocking `waitid` probe next to the poll —
  and that probe **consumes** the stop change it reports (nothing else listens for it
  today), so a stop is said **once**: the listing that sees it prints `Stopped`, and
  the next one reads `Running`, while bash re-reads the state every time and says
  `Stopped` again. Pins:
  `safe/fdshell/src/state/jobs/list/tests.rs::an_exited_child_lists_as_terminated`
  and `::a_live_child_lists_as_running`, and in
  `safe/fdshell/tests/job_control.rs`
  `::a_job_that_reads_the_terminal_is_stopped_and_the_listing_says_so`.
- **Report-then-forget.** The two report formats — the default line and `-l` —
  remove the terminations they report from the table, through `wait`'s own removal
  and the reap, so `wait`, `waitpid` and the accumulated child times keep seeing
  one table (LESSONS: "Report-then-forget removal must reap"); `jobs` answers rc 0
  whatever it reaps. `-p` prints one pid per line for every job of both tables,
  running and terminated alike, and consumes nothing: it prints no state word, so it
  reports nothing. **Consumption follows the format, and the last flag seen picks
  it**, inside a cluster or across words: `-pl` and `-p -l` are reports and consume,
  `-lp` and `-l -p` are pid lines and do not. Pins:
  `safe/fdshell/tests/jobs.rs::a_reported_termination_is_the_last_thing_said_about_a_job`,
  `::the_pid_column_reports_and_forgets`, `::the_pid_list_does_not_consume`,
  `::the_last_flag_of_a_cluster_picks_the_shape`,
  `::the_last_flag_across_words_picks_the_shape`, and the pid-list row of
  `safe/fdshell/src/intercept/jobs_cmd/tests.rs::the_pid_list_reports_nothing_and_keeps_the_job`.
- **`-l`'s process-group column prints the job's group**, named by the process that
   leads it — the job's first process (task #18), so for a one-member job the number is
   the pid the slot already shows, and for a pipeline every stage answers the first
   stage's number. The documented mappings are pinned by
   `safe/fdshell/src/intercept/jobs_cmd/format/tests.rs::the_pid_column_prints_the_pid_and_keeps_the_name_in_the_slot`
   and `safe/fdshell/tests/jobs.rs::the_pid_column_reports_and_forgets`, the groups
   themselves by `safe/fdshell/tests/job_control.rs::a_single_command_owns_its_group`
   and `::pipeline_stages_share_the_first_stages_group`.
- **One table for `jobs`, `wait` and `waitpid`.** Once a report format has
  reported-and-forgotten a job, `wait <pid>` and `waitpid &name` answer their
  not-found rules for it — rc 1 and the variant's own text — even though `$!` still
  holds the pid of the job the listing just reported. That is fdshell's rule. bash
  agrees the job has left the *listing*, and its wait then answers from its own pid
  list (measured against bash 5.3.9: `wait $!` → the child's status, `wait %1` →
  `no such job` at 127). Pins:
  `safe/fdshell/tests/jobs.rs::wait_can_no_longer_see_the_job_jobs_forgave`
  and `::waitpid_answers_not_found_for_a_job_jobs_forgave`. And because `wait` drains
  both tables, a listing after a `wait` is silent — bash's `wait` leaves the job in
  the list, so its next `jobs` still reports (pinned by
  `safe/fdshell/tests/jobs.rs::wait_drains_the_table_the_pid_list_just_printed`).
- **A failing write to stdout is a domain error the user can act on** (the `hash`
  precedent, "Command lookup table (`hash`)"), so `jobs` reports it and its report
  converts at rc 1 — where bash is silent at rc 0. Pins:
  `safe/fdshell/tests/jobs.rs::a_failing_write_is_reported` and
  `::a_failing_write_on_the_pid_list_is_reported`.
- **An empty table is silent at rc 0**, for the bare `jobs` and for both flags —
  as bash is (`safe/fdshell/tests/jobs.rs::an_empty_table_prints_nothing`,
  `::an_empty_table_stays_silent_for_both_flags`).

## Event-case `wait`

`wait` also runs one poll round over the shell's fd variables. Every ready
descriptor runs its arm in a forked child; the arm's exit status decides the
descriptor's fate — exit `0` keeps it open for the next round, any other
status closes it. The ready descriptor is bound to `%?`. `after N` arms fire
when nothing is ready within `N` milliseconds. A `finished` arm also fires on
the nameless plain-`&` jobs: the firing arm reaps the job and preloads `$?`
with its status (the first `finished` arm to run claims a nameless job). A
signal that is both `signalfd`ed and `trap`ped goes to the fd and not to the
trap — see "Signals and traps" under "The shell language".

An arm child outlives the round that fired it: the round returns as soon as
the child is forked, and the child's pidfd joins the *next* round's poll
set, which finalizes it — draining its captures and applying the
keep/release rule — when the pidfd is ready. A round's `$?` is therefore
the last arm *finalized* in that round (0 when none was), not the status
of an arm dispatched in it. While an arm child is live its descriptor
stays out of the poll set (the child owns consumption of `%?`, and the
kernel buffers unread data), so a later round may be answered by an
`after` arm while the arm is still running; a round with no `after` arm
blocks on the arm's pidfd. If the shell exits before a later round polls,
the arm child is orphaned and its captures are lost.

```shell
# wait for data on the pipe's read end, or for a background job to finish
builtin pipe %>%rd %>%wr
echo "ping" >%wr
echo hi &>&job
wait
    readable %rd)
        read -u %? LINE
        echo "got $LINE" ;;
    finished %&job)
        echo "job $?" ;;
    after 1000)
        echo "no data" ;;
done
echo "wait exited $?"
```

Wrap the block in a loop (`while true; do wait … done`) to re-poll each round.
A `break` or `continue` in an arm body exits or continues the enclosing loop,
taking effect when the arm is finalized in a later round, not in the round
that dispatched it.

## Job control: the terminal, the groups, `fg` and `bg`

Job control is a **mode**, and the mode is decided once, from data: the **monitor bit**
(`set -m` / `set -o monitor`, the `$-` byte `m` — the option table's task **#684** row),
read by the predicate in `safe/fdshell/src/job_control.rs`. The interactive path runs on
that bit because the interactive seed seeds it on (bash's interactive `$-` shows `m`), and
in a non-interactive shell `set -m` reaches the same machinery — `set +m` turns it back
off, interactive included (both measured). What the bit does **not** move is the shell's
own startup group and the terminal: the startup step stays behind the interactive seed, as
bash's leaves a non-interactive shell's group alone (both measured).

- **One job, one process group**, its leader the job's first process. The arrangement is
  **two halves** (task **#781**), and bash runs both: the job's first process takes the
  group for itself **before** it execs — the half that cannot lose, since a freshly forked
  child is never a session or group leader — and the parent's `setpgid` after the fork is a
  best-effort **backstop**, because the kernel refuses it once the child has exec'd
  (`EACCES`). A parent-only shape leaves a job whose first process execs inside the fork's
  window with **no group at all**, and `fg`/`bg` then signal a group that was never created
  (`task management failed`, `unknown (errno 3)`). A pipeline is **one** job, so all its
  stages land in the first stage's group; a stage whose join lands before the leader's group
  exists keeps the group it was born into — best-effort, and bash's own residual. A
  single-command job is a one-member group. A **backgrounded** job is a subshell plus the
  command it runs, and the subshell is the leader. Pins:
  `safe/fdshell/tests/job_control.rs::a_single_command_owns_its_group`,
  `::pipeline_stages_share_the_first_stages_group`, `::a_background_job_owns_its_group`,
  and in-process
  `safe/fdshell/src/job_control/tests.rs::the_first_process_of_a_job_takes_its_own_group`,
  `::a_later_stage_joins_the_leaders_group`.
- **A command substitution gets its own group**, which bash does not give it: bash leaves a
  substitution's processes in the shell's group (measured), because fdshell runs a
  substitution's command through its ordinary launch path. Pin:
  `safe/fdshell/tests/job_control.rs::a_command_substitution_owns_its_group` (and
  `::a_pipeline_inside_a_substitution_owns_its_group` for the group a nested pipeline
  shares).
- **An asynchronous list inherits the shell's signal actions, except with the mode off.** Austin
  Group interpretation **#750** (and its companion **#751**): with job control **disabled**, the
  commands of an asynchronous list inherit from the shell a signal action of **ignored** for
  `SIGINT` and `SIGQUIT`; in every other case they inherit the shell's own actions. The decision is
  the mode predicate's, and the install runs in the forked child before it runs the list, so it
  reaches every command of the list and survives an `exec`; it is not "ignored on entry" — the entry
  set is a startup snapshot (task **#584**) — so `trap` inside the list still sets and resets it.
  The same mode-off install redirects the list's stdin from `/dev/null` (task **#919**), unless
  the job itself redirects stdin, which opens after it — a bare pipeline is the exception, its
  first stage keeping the shell's stdin as bash's does; every other shape, including a pipeline
  inside a group or a cond list, reads EOF.
  Where the shell's own action is a handler, the row is the crossing already recorded under "Signals
  and traps": at a prompt a delivered `SIGINT` runs fdshell's handler and the job survives, where
  bash's default kills it (both measured on this host, 2026-12-02, bash 5.3.20). Pins:
  `safe/fdshell/tests/async.rs` (`::with_the_mode_off_the_async_list_inherits_the_ignored_sigint`,
  `::with_the_mode_off_the_async_list_inherits_the_ignored_sigquit`,
  `::with_the_mode_on_the_async_list_keeps_the_default_sigint`,
  `::with_the_mode_on_the_async_list_keeps_the_default_sigquit`,
  `::the_inherited_ignore_reaches_every_command_of_an_async_pipeline`,
  `::the_inherited_ignore_survives_an_exec_inside_the_list`,
  `::the_async_ignore_is_resettable_from_inside_the_list`,
  `::with_the_mode_off_no_action_runs_for_the_async_list`,
   `::with_the_mode_off_an_async_cat_reads_dev_null`,
   `::with_the_mode_off_an_async_read_gets_eof`,
   `::with_the_mode_on_an_async_read_inherits_the_shells_stdin`,
   `::a_bare_async_pipeline_inherits_the_shells_stdin`,
   `::background_select_reads_dev_null_eof` in `tests/select.rs`), the decision in
  `safe/fdshell/src/job_control/tests.rs`, and the two pty rows
  `safe/fdshell/tests/job_control.rs::a_background_job_at_a_prompt_inherits_the_shells_own_actions`
  and `::turning_the_mode_off_at_a_prompt_applies_the_async_rule`.
- **The terminal is handed to the foreground job and taken back** when that job stops or
  finishes, with the job seeing the terminal in its saved (cooked) mode — the session's raw
  mode is never inherited by a child. The reclaim runs from a group that no longer holds the
  terminal, and that is legal only because the shell started by taking bash's `SIGTTOU`
  disposition: from a background group the call answers `0` when the signal is ignored or
  blocked and stops the caller otherwise (measured with a probe of the exact harness shape,
  LESSONS: "The harness's child is not a session leader, and an interactive shell ignores
  `SIGTTOU`"). bash comes to the same place through three ignored signals — `SIGTSTP`,
  `SIGTTIN` and `SIGTTOU`; fdshell takes the one its reclaim needs. Pins:
  `safe/fdshell/tests/job_control.rs::the_shell_starts_by_ignoring_sigttou`.
- **A stop is reported once, and the job stays in the table.** `^Z` during a foreground job
  stops it; the shell reports the stop at the prompt, in the listing's shape with the state
  word its wait answered, and the terminal comes back in time to serve the next line. The
  state words are computed at list time (see "The jobs listing" above) and the stop probe
  **consumes** the change it reports, so the report is once-only — bash reports the change at
  its prompt and re-reads the state every time. Pins:
  `safe/fdshell/tests/job_control.rs::a_stop_at_the_prompt_is_reported_and_the_terminal_comes_back`,
  `::a_job_that_reads_the_terminal_is_stopped_and_the_listing_says_so`, and
  `safe/fdshell/src/state/jobs/list/tests.rs` for the probe. The round trip through both
  commands is pinned in one row,
  `::a_stop_then_bg_then_fg_round_trips_the_job_and_the_terminal`, and the standalone
  "the job is still listed after `bg`" pin is
  `safe/fdshell/tests/bg.rs::the_job_stays_in_the_list_after_bg`.
- **The prompt boundary says a job's status change before the prompt**, on **stderr** — POSIX
  2.11's report, and the channel bash uses for it (measured). The prompt reader asks for the scan
  (`safe/fdshell/src/job_control/notify.rs`) at the top of its loop, before the **primary** prompt
  is drawn; its rows are the listing's own snapshot, and the decision table there answers each
  state: a stop is said and stays listed, a termination is said with the removal and reap the
  report-then-forget rule uses, a live job is nothing to report. A change somebody else already
  consumed — the `^Z` report above, `fg`'s own report, a `jobs` that listed it — is not seen here,
  which is what keeps each change **once-only**; a termination whose reap finds no child (a `fg`ed
  job, whose status the shell already has) is not told either, as bash measures. Two divergences:
  bash reports the moment it notices, so a change that lands while it sits at a `PS2` prompt is
  said *there*, and a non-interactive bash reports on **stdout**; fdshell's boundary is the primary
  prompt only, and nothing is said off its interactive gate. Pins:
  `safe/fdshell/tests/job_control.rs::the_prompt_boundary_says_a_stop_and_the_listing_then_reads_running`,
  `::a_completion_at_the_prompt_is_said_once_and_forgotten`,
  `::monitor_off_keeps_the_prompt_boundary_silent`,
  `::a_non_interactive_run_with_the_bit_says_nothing_on_stderr`,
  `::the_status_message_is_stderr_and_the_listing_is_stdout`,
  `::nothing_is_said_before_a_continuation_prompt`, and
  `safe/fdshell/src/job_control/notify/tests.rs` for the table and the gate.
- **The prompt reader treats `EINTR` and `EIO` as "my turn has not come yet"** and asks the
  read again — the two answers a policed terminal gives a shell that has handed the terminal
  to a job's group. Every other errno stays the caller's own report (the per-site rule of task
  #585), so the retry is not a blanket "any error, ask again": a closed or full input would
  spin forever. Pins: `safe/fdshell/src/repl/line/reader/policy/tests.rs`, and
  `safe/fdshell/tests/repl.rs::a_repoint_of_stdin_to_a_directory_is_the_read_errors_own_report`
  for the errno that must stay a report.
- **fdshell is silent where bash reports aloud — between lines.** It prints the `[1] 12345`
  launch line at the background launch itself, on **stderr**, the shape and moment bash measures
  (POSIX 2.9.3.1, the text Austin Group #1254's resolution added; task #695), and its gate is
  interactivity plus the shell's own pid — the monitor bit is **not** part of it, so `set +m`
  keeps the line, as bash does. What it never does is report **between** lines: every other report
  waits for the prompt boundary above, where bash prints the moment it notices. What the boundary
  says — a stop, a termination — it says, and the user still learns the rest by asking — through
  `jobs`, `fg` or `bg`. Pins:
  `safe/fdshell/tests/job_control.rs::a_background_launch_says_its_number_and_pid_on_stderr`,
  `::the_launch_number_counts_launches`, `::set_plus_m_keeps_the_launch_line`,
  `::a_named_jobs_launch_is_said_too`, `::a_subshells_async_list_says_nothing`, and
  `safe/fdshell/src/job_control/notify/tests.rs` for the gate's three shapes.

`fg` and `bg` are the two commands of this story, and they belong to the shell that has job
control: off job control bash answers `no job control` at rc 1 (measured) and fdshell answers
its own line at the same rc. At a prompt the mode is genuinely off after `set +m`, and both
shells then **print and carry on** — the interactive-error rule — pinned by
`safe/fdshell/tests/job_control.rs::with_the_mode_off_at_a_prompt_both_commands_answer_the_error_and_carry_on`
(bash measured with its own words, 2026-12-03).

- **The operands are the resolver's** (`safe/fdshell/src/state/jobs/spec.rs`), the one
  `jobs` uses: `%n` is the launch order read from 1, `%%`/`%+`/`%-` are the marker rule's
  three answers, `%str`/`%?str` the two string matches, and no operand is the default job —
  the current one, which is what the no-match error names: `fg: 'current': no such job`
  (bash's line is `fg: current: no such job`, rc 1 — fdshell prints its own and carries on at
  a prompt, the interactive-error rule). To those fdshell adds **its own two handles**, the
  ones its tables actually own: `&name` (the named table's identity, the `waitpid` precedent)
  and a bare pid (the slot of a nameless job, the `wait $!` precedent) — bash insists on the
  `%` for both and warns about a bare pid (measured). A word that is none of these is the
  resolver's rejection, one line at bash's rc. Pins:
  `safe/fdshell/src/state/jobs/spec/tests.rs::the_operand_grammar_adds_fdshells_own_two_handles`
  and `::the_two_handles_answer_the_jobs_they_name`, off job control
  `safe/fdshell/tests/fg.rs` and `safe/fdshell/tests/bg.rs`, and on the default operand,
  through both builtins and at a prompt,
  `safe/fdshell/tests/fg.rs::the_default_operand_answers_the_newest_launch_bash_measures_too`,
  `safe/fdshell/tests/bg.rs::the_default_operand_names_the_word_as_typed_where_bash_names_a_number`
  and
  `safe/fdshell/tests/job_control.rs::the_default_operand_at_a_prompt_answers_the_newest_launch_where_bash_resumes_the_stopped_job`;
  at the prompt an ambiguous word is fdshell's own line and the shell carries on
  (`::an_ambiguous_jobspec_at_a_prompt_is_one_line_and_the_shell_carries_on`).
- **One operand, one report line, in argument order** (measured: bash prints one line per
  operand and takes the first when `fg` gets several). The line is bash's shape in fdshell's
  single-spaced, verbatim-command style — `[<slot>] <marker> <command> &` for a job `bg`
  resumed — with the slot and marker rules of the listing; a job `fg` brings forward is
  announced by its **command line** and then runs **with the terminal**, which is the whole
  point of the command. Pins:
  `safe/fdshell/src/intercept/bg_cmd/tests.rs`,
  `safe/fdshell/src/intercept/fg_cmd/tests.rs`, and in
  `safe/fdshell/tests/job_control.rs`
  `::bg_resumes_a_stopped_job_and_reports_it` and `::fg_runs_a_stopped_job_with_the_terminal`;
  the whole matrix through the two builtins, one sub-run per form, is
  `safe/fdshell/tests/fg.rs::every_jobspec_form_brought_forward_is_announced_by_its_command_line`
  and
  `safe/fdshell/tests/bg.rs::every_jobspec_form_that_resumes_a_stopped_job_prints_its_report_line`.
- **On a termination `fg` removes the job from the list known in the shell** (task **#681**) —
  XCU's own sentence for `fg`, and the glibc sample shell's `put_job_in_foreground` pattern.
  The removal is the reap of an already-reaped child (the mechanism of LESSONS: "Report-then-forget removal must reap"),
  so it is removal plus the reap's other two halves — the child-time accrual and a clean
  exit's capture-commit — never a second reap. Nothing is re-said at the boundary (a death the
  shell has already waited for is silence) and the status reaches the user as `$?` only. Pins:
  `safe/fdshell/tests/fg.rs::fg_forgets_the_job_it_waited_for`,
  `::fg_forgets_the_job_the_operand_names`, and
  `safe/fdshell/src/intercept/fg_cmd/forget/tests.rs`. A termios change made **during** a run
  `fg` brought forward persists (both shells measured on this host, 2026-12-02, the second
  against the row's first snapshot): fdshell's session restores only the baseline its own
  prompt saved, and the next prompt saves the change; bash, whose line editor carries the
  pre-change baseline across the run, answers the snapshot. Pin:
  `safe/fdshell/tests/job_control.rs::the_run_fg_brought_forward_changes_the_tty_and_the_change_persists`.
- **A job already in the background gets a report at rc 0**, not the rc-1 error family
  (measured); bash names it by the job number it has, fdshell by the word as typed — `&name`,
  a pid, or `current`. A termination is nothing to resume or bring forward: on the same
  line it died on both shells still list it and answer `job has terminated` at rc 1
  (measured; task **#850**), and only after a prompt boundary, when the report has
  forgotten the job, does the resolver's `no such job` answer. Pins:
  `safe/fdshell/tests/fg.rs::fg_on_a_job_that_terminated_on_the_same_line_answers_job_has_terminated`
  and
  `safe/fdshell/tests/bg.rs::bg_on_a_job_that_terminated_on_the_same_line_answers_job_has_terminated`,
  and `safe/fdshell/tests/job_control.rs::bg_on_an_already_backgrounded_job_is_a_report_at_rc_0`
  and `::with_no_jobs_both_answer_the_current_job`.
- **`bg` signals the group, not the leader.** A background job is a subshell plus the command
  it runs, and the leader alone is not the job: the resume is `SIGCONT` to the process group
  (a negative pid), the way bash resumes a job. `fg`'s wait is the job's own pidfd, the only
  handle the tables own.
- **The markers stay with the launch order** (see "The markers" above), so a stop does not
  move them; bash gives `+` to the job it has to tell about, which is the stopper (measured).
  Pin: `safe/fdshell/tests/job_control.rs::the_markers_stay_with_the_launch_order_across_a_stop`.
