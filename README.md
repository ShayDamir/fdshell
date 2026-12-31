# FD Shell — small, security-oriented shell with file descriptor passing

FD shell aims to reduce the number of security vulnerabilities in common shell
scripts by allowing file descriptors to be passed between subprocesses in a
controlled, safe way.

A file descriptor is the small integer a Unix process uses to name an open
file, pipe, socket or directory. A shell normally manages only fd 0 (stdin),
1 (stdout) and 2 (stderr); fdshell lets a script create, keep, pass and
receive any number of descriptors.

That matters because a path is not a stable handle. An attacker can replace a
path component between the moment a script checks the path and the moment a
program opens it (a time-of-check-to-time-of-use race). An already-open
descriptor cannot be replaced: it is a handle to the file itself.

Example:

```shell
# creates a directory and saves the fd in %foo
builtin mkdirat --dirfd %CWD --mode 0755 foo %>%foo
# creates another directory and saves the fd in %bar
builtin mkdirat --dirfd %CWD --mode 0755 bar %>%bar
# creates a new file in %foo
builtin openat2 --dirfd %foo --flags O_CREAT --flags O_EXCL --flags O_RDWR --mode 0644 baz %>%baz
# renames foo/baz into bar/qux
builtin renameat2 --olddirfd %foo --newdirfd %bar baz qux
# spawns an external command that writes to the same fd as foo/baz
echo "test" >%baz
```

By passing file descriptors directly instead of using paths to resolve them,
scripts written in fdshell can avoid TOCTOU vulnerabilities when parts of
paths are changed in parallel to script invocation.

Currently no external program can return file descriptors by itself, so shell
scripts use the builtin implementations of the common file descriptor
operations.

## File descriptor variables

- `%name` is an **fd variable**: it holds a file descriptor, and expands to
  its number. `unset %name` closes the descriptor.
- `cmd %>%name` runs `cmd` and stores the descriptor `cmd` sent back under
  `%name`. A capture on a foreground command waits for it.
- `cmd %>%arr[N]` stores received descriptors in an fd array of at most `N`
  entries (a tagged capture `%tag>%name` only accepts descriptors sent with
  that tag), and `for %x in %arr; do …` iterates the array.
- `%CWD` is the directory the shell started in, kept open; `cd` re-opens it.
  Once a directory is an fd, operations can be pinned to it (`--dirfd %foo`),
  so renaming an ancestor does not redirect them.
- `%?` is the descriptor that became ready, inside a `wait` arm.
- A `%name` that is not bound stays literal text (`%nosuchfd` is
  `%nosuchfd`). A literal percent sign is written `\%`.
- Quoting is the escape at **both** layers (task #252): a quoted `%` is an
  ordinary byte, so `> "%name"` (and `'%name'`, `>| "%name"`, `>> "%name"`,
  `&> "%name"`) opens the **file** named `%name`, as bash does, and at the
  **word** layer a bound `%name` inside quotes stays literal too —
  `echo "%name"` prints `%name`, `printf "%s\n" hi` prints `hi` even with fd
  `s` bound. Only the unquoted spelling expands, and `\%` is the escape
  outside quotes
  ([POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md#is-a-file-descriptor-namespace)).

### Passing file descriptors to a subprocess

A descriptor can be handed to a child in the usual ways:

- as a standard descriptor: `<%var`, `>%var`, `2>%var`, `5<%var`;
- as a command-line argument: `prog --fd=%var`. The `%var` word becomes the
  number of a descriptor dup'ed for the child (if `dup()` returned `63`, the
  child sees `--fd=63`).

Redirections are applied with `dup2()` between `fork()` and `exec()`;
arguments are substituted with the number returned by `dup()` in the same
window.

Both the `dup()` and the `dup2()` run in the **forked child**, and that window is
their whole purpose: the descriptor they create is not close-on-exec, so it
survives the child's `exec()` and the child owns it. Where no `fork()` precedes
the expansion there is nothing to hand over, so in the shell process itself —
assignments, `for`/`case` words, `set --`, heredocs, here-strings, `local`, and
`exec`/`become`, which `exec()`s without a `fork()` — `%name` expands to the fd
variable's **own** number and no descriptor is created: two evaluations of one
word render the same text, the shell's fd table does not grow, and a command that
is handed such a number as an argument receives the number only — the fd
variable's own descriptor is close-on-exec and does not cross an `exec()`. What
a decorator does with the number it is handed is the contract below.

### The fd hand-off contract for prompt decorators

A prompt decorator is what a `$( … )` inside `PS1`, or the pre-prompt hook,
runs, and the directory it renders is the shell's pinned `%CWD` descriptor. A
pinned descriptor is the stable handle and a path is not, so a form that hands
back a *path* makes the decorator resolve it again and reopens the
check-to-use window this project exists to close; the hand-off form is a
security decision, not a convenience one ([Security](#security)). The display
path is provenance for the same reason, never a lookup
(LESSONS: "The prompt's directory display is provenance"). Four forms, each
with its status today.

**Fd as an argv word** — `prog --dirfd=%CWD`: the `%var` word becomes the number of
the descriptor dup'ed for the child, so the number the child reads is its own, never
the shell's (LESSONS: "An export dup is only ever created in a forked child").
**Works today**, and it is the canonical form for a decorator that can read argv — in
practice, a decorator written in fdshell syntax.

**Fd via the environment** — `FDSHELL_DIRFD=<n>`, beside the `FDSHELL_PID` and
`FDSHELL_SOCKET` injections in `exec/environ.rs`. The value is **the number the
child sees**: the fork-window export number, because the environment is already
built in the forked child, so the descriptor it names is the child's own. The fd
types and the CLOEXEC rule this form runs under are
[STYLE.md §5](STYLE.md#5-file-descriptor-types) — task #669's pointer, not a
paraphrase of it. **Lands with #670**, which implements what is decided here: the
name is injected on a fork that *execs* a program, and a `$( … )` child that runs
shell code has no dup to name, so the name is absent there — the no-fork rule
above. It is ambient like the existing two, not opt-in, and `exec/environ.rs`
treats it per name exactly as it treats them: an inherited copy is stripped and
the shell's own value ships — and, unlike the other two, the name is decided per
name by `envfilter`, so a denied name ships no row and hands over no fd
(`FDSHELL_PID` and `FDSHELL_SOCKET` stay unconditional; see
LESSONS: "The env form of the hand-off names the child's own dup, and a denied name means no dup (task #670)").
A decorator must not assume the name is present unless the shell put it there.

**Fd over the shellfd socket**, with the `dirfd` tag. What exists today is the
`send_fd`/`recv_fd` pair, and what is received is `CLOEXEC`
(LESSONS: "A received `SCM_RIGHTS` fd is always `CLOEXEC`"); tags are per-builtin
constants, and `dirfd` is `mkdirat`'s constant (`safe/builtins/src/mkdirat.rs`), so
a decorator convention must not silently reuse it. Every production sender today
runs in the *child*; the shell-side direction is a test path, so a push *to* a
decorator is protocol work: the spec and its versioning are #32's, the structured
payload #53, the readiness convention #35, `fdsend` #33, the broker #60 —
referenced, not settled. The one socket shape a script can use today is
`sendmsg --fd %var` and `recvmsg` over a socket the script owns
([Sockets](#sockets)): a peer that is another fdshell script.

**The path fallback** `%var:path → /proc/self/fd/N`. The word form is #58 and does
not exist yet; the magic path itself is already accepted as a redirect target and is
**opened** as the redirection runs ([Redirection](#redirection)), pinned by
`safe/fdshell/tests/fdpath.rs`. The caveat on it, in full — this section owns the
statement, #638's [starship prose](#starship-integration) summarises it: the guidance this project follows is to
*pass the descriptor directly, or use an API designed to consume descriptors*, and that
*if a tool requires a pathname, the security boundary has changed*. The fallback names
the pinned directory only at the moment of the hand-off; every lookup the decorator
makes afterwards re-resolves it, so the window is open again (task #70).
`/proc/self/fd/N` is a **magic link**, which is the concrete proof that the caveat is
not rhetoric: a decorator resolving with `RESOLVE_NO_MAGICLINKS` cannot consume the
fallback at all.

Once it has the descriptor, a decorator works **relative to the fd**: `fchdir(fd)`,
`openat2(dirfd, name, RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS)`, `getdents64`,
`fstat`/`statx`, `readlinkat`, and `..` walked as relative opens — openat2(2) answers
`EAGAIN` on a racing `..` and `EXDEV` on an escape. It **never re-resolves a path
string taken from `/proc/self/fd/N`**. What fdshell puts in front of a script decorator
today is the builtins `openat2 --resolve`, `statx`, `ls`, `readlink`, `fdexplain` and
`import_fd`; `fchdir` and `getdents64` are `unsafe/sys` wrappers, used by `cd` and `ls`.

Under `shopt -s strict` the contract is expressible, because the mode wants a dirfd
plus relative names and three of the four forms supply exactly that: the argv and env
forms carry a **number** and the socket form an **fd**. Only the fallback carries an
absolute path, and strict bans absolute paths in the positions it polices — redirect
targets, program words, `hash` pins, `PATH` entries ([Strict mode](#strict-mode)) — on
the **expanded** word, so a fallback path that only the expansion makes absolute is
refused as well
([Word splitting and pathname expansion](#word-splitting-and-pathname-expansion));
an argument word is not policed, and neither is `cd`'s operand. Decided here, for #672
to pin: the ban stands, with no exception for the magic path, so a strict-mode script
uses the fallback in the argument slot of the program that consumes it, which is where
it is needed anyway, and a script that must put it in a policed position turns the mode
off around that one call (`shopt -u strict`).

The display path for `\w` and `\W` — and for starship's `directory` module — is the
fd's **provenance**, never a filesystem lookup: `cd.rs` stores `Origin::File(path)`,
`fdexplain %CWD` prints it, and #61 extends provenance to env vars.
[Prompt-time expansion](#prompt-time-expansion) already pins the escapes answering the
recorded provenance and drawing their own text when it names no path
(LESSONS: "The prompt's directory display is provenance"). The origins that name no
path, and what the prompt draws for each: the startup `open(".")` of `.`
(`Origin::Shell`, `state/setters.rs::insert_cwd`) — the escape text; `cd %dir` from a
captured fd (`Origin::Captured`, which names the tag the fd arrived under) — the escape
text; and env-var provenance (`EnvVar(name)`), which answers a value today only for
`HOME` and the escape text for every other name, until #61 lands.

**The decisions**, recorded here because the epic left them open. For a decorator written
as an fdshell script the canonical form is the **argv word**: it works today and needs no
protocol. For a third-party decorator it is the **env form** `FDSHELL_DIRFD` — starship
reads `STARSHIP_*` names and is path-based end to end, so the name is the surface it can
consume — with the path fallback kept as its compatibility path and the caveat attached.
For a resident daemon it is the **socket form**, the only one without a fork per prompt,
whose costs are the measured ones in [Prompt-time expansion](#prompt-time-expansion); its
protocol is #32's and is not settled here. The reference decorator (#671) demos the
**argv** form, delivered as a repo script in fdshell syntax — the starship init script of
#635 is the precedent — because it must demonstrate the contract through public surface
only. A third-party decorator (starship's `--dirfd=N`, epic #201 / task #637) is expected
to consume the **env** form; the upstream-facing proposal itself belongs to #201 and the
starship-facing [prose](#starship-integration) to #638, so both take the caveat above as given and link here.

Referenced, not settled here: #32, #53, #35, #33, #60, #58, #61, #70, #201. This task
adds no tests: the facts it states are pinned by #672, and the ones already true are
pinned by `safe/fdshell/tests/fdpath.rs`, `tests/strict.rs`, `tests/repl.rs` and
`src/repl/prompt/value/cwd/tests.rs` for `\w`/`\W`.

### Receiving file descriptors from a subprocess

fdshell creates an anonymous UNIX socket for each child, passed through the
`FDSHELL_SOCKET` environment variable. A child that knows the protocol can
send its own descriptors over that socket with `SCM_RIGHTS`, each with a tag
string; fdshell matches the tag against the capture word and stores the
descriptor. Received descriptors not assigned to a variable are closed
immediately.

```shell
# creates anonymous pipe file descriptors
builtin pipe %rd>%server %wr>%client
# sends request to the pipe
echo "request" >%client
unset %client # closes the client fd
# receives request from the pipe
REQUEST=$(cat <%server) # REQUEST="request"
```

### Background tasks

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

### The jobs listing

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

### Event-case `wait`

`wait` also runs one poll round over the shell's fd variables. Every ready
descriptor runs its arm in a forked child; the arm's exit status decides the
descriptor's fate — exit `0` keeps it open for the next round, any other
status closes it. The ready descriptor is bound to `%?`. `after N` arms fire
when nothing is ready within `N` milliseconds. A `finished` arm also fires on
the nameless plain-`&` jobs: the firing arm reaps the job and preloads `$?`
with its status (the first `finished` arm to run claims a nameless job). A
signal that is both `signalfd`ed and `trap`ped goes to the fd and not to the
trap — see "Signals and traps" under "The shell language".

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

### Job control: the terminal, the groups, `fg` and `bg`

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

## Builtins

Builtins live in the shell process, not on `PATH`: invoke them as
`builtin openat2 …`. (`shopt -s builtin_first` makes a bare name resolve to
its builtin before searching `PATH`.) `help` lists every builtin, the shell
commands and the socket family. The table below is the fd family only; `trap` is
one of the shell commands and its manual is "Signals and traps", under "The shell
language".

`umask`, `unset` and the loop-control words `break`/`continue`/`return` are
**parse-level shell commands, not builtins**: the `builtin`/`command` prefix does
not reach them (`builtin umask` → `"umask" is not a shell builtin`,
`command umask` → `"umask" not found`, rc 1), and a quoted spelling is
transparent — `'umask' 022`, `'unset' %f`, `'break'` behave exactly like the
unquoted words. The rule is the same for the whole class: the prefix is a
**lookup-layer** rule, so it reaches the names in the builtin tables and no
parse-level word — it is accepted on the in-process commands whose semantics it can
carry, and reported as `prefix is not supported` on the ones whose shell state it
cannot honor. See `POSIX_COMPATIBILITY.md`, "Quoted keywords are command words,
quoted control keywords are not". `umask` takes `[-p] [-S] [mode]`: the bare
report ends with a newline, and `-p` gives that report its reusable `umask MODE`
form — only for the no-operand report, since an octal mode prints nothing (bash's
rule, POSIX's too). A mode whose first byte is a digit is octal, and the `0o`
prefix is accepted as an fdshell extension (bash answers `octal number out of
range`); any other mode is the chmod-style symbolic mode POSIX allows — clauses
`[ugoa]*[+-=][rwxXstugo]*` separated by `,`, applied to the complement of the
current mask, so `umask u=rwx` allows every bit for the owner and leaves the rest
of the mask as it is. `-S` reports the mask as `u=…,g=…,o=…`, and after a mode it
prints the symbolic form of what it wrote — the one place fdshell follows bash,
because POSIX wants no output for a mask operand. `-p` and `-S` cluster and repeat
(`-pS`, `-SS`), `--` ends the options and a lone `-` is an operand. A second
operand is reported (`umask takes at most one argument`) where bash ignores it.

`set` walks its words the way bash's `set` builtin does (POSIX 2.15): every word
is an option word until `--` ends option parsing, a signless word ends it and
**is** the first operand, and the words behind that become the positional
parameters. So `set -eu foo bar` sets both flags and leaves `foo` and `bar` as
`$1` and `$2`, `set -e foo -x` makes **two** operands (a sign-shaped word behind
an operand is not a flag), and `set -- a` rebinds `$1..` while `$0` survives. A
flag list may span words (`set -eu -f` applies all three), a lone `-` ends option
parsing after clearing xtrace and verbosity, and a lone `+` changes nothing. `-o
NAME` is valid inside a cluster (`set -eo pipefail` sets errexit and the named
option), and a sign-shaped or empty word behind `-o` is not a name: the option
list prints and the walk continues, so `set -o -e` lists and then applies `-e`.
Every form is intercepted and ends at status 0, so no `set` form reaches the
external lookup. Pinned in `safe/fdshell/tests/set_opts.rs`
(`operands_after_flags_rebind_the_positional_parameters`,
`multi_word_flag_lists_apply_every_word`, `dash_o_works_inside_a_cluster`,
`lone_sign_forms_are_accepted`).

`command` recognizes a single `-v` or `-V` word **directly after** it (POSIX XCU
`command`, task #692) and answers every word behind it through the **name
lookups** — the chain `type` walks, in its order, minus the two arms that are
`type`'s alone, the alias arm and the fd-variable arm. So `command -v echo`
prints `echo`, `command -v if` prints `if`, `f(){ :; }; command -v f` prints `f`
and `command -v cat` prints the resolved path, `hash cat` before it changing
nothing; the in-process commands have no arm in the chain, so `command -v cd` is
not found where bash answers its builtin. `-v` prints the **name itself** for the
function, keyword and builtin classes and the **resolved path** for a `PATH`
name, and prints **nothing** for a name no arm answers; `-V` prints `type`'s
lines — `X is a shell builtin`, `X is a shell keyword`, `X is a path`,
`X is a shell function` — and reports the same miss as `command: X: not found`
at rc 1. One line per name; the status is 0 when at least one name was found, 1
when none was, 0 with no operand. An option word anywhere else is a name, so
`command echo -v` runs `echo`. The option is judged on the word **as written**,
the house rule for options, so a quoted spelling still counts — `command "-v"
echo`, as in bash — while a word whose text arrives from an expansion does not:
`v=-v; command $v echo` judges `-v` the name (bash parses options after
expansion and answers `echo` there). Two divergences the mechanism leaves: a
defined alias is not answered here, so `alias ll=echo; command -v ll` is not
found where bash answers the alias in its interactive shell — the alias arm is
`type`'s, and [Aliases](#aliases) expands only a word in command position — and
the function answer is the single line, without bash's definition body. The rest
of `command`'s option mechanism is the shared option-word grammar
(`src/optparse.rs`): letters **cluster** (`-pv`, `-vp`, `-pVv`) and are read one
by one, `--` ends the options and is consumed, and a lone `-` is a name. `-p` runs
the operand through the **system default path** — `confstr(_CS_PATH)`, POSIX's
`CS_PATH`, with `/bin:/usr/bin` standing in for a platform that reports none: the
builtins table still answers first, a name no entry holds is
`NAME: command not found` at rc 127, and a word carrying `/` is the program itself.
Two divergences the mode keeps: bash bypasses its hash table under `_CS_PATH` and
so does fdshell's search, but bash *inserts* what it finds and fdshell leaves the
table alone (`hash -p /bin/sh x; command -p x` is a miss in both), and a failed
exec answers rc 1 where bash answers 126. Strict bans the default path's absolute
entries like every other program search (rc 1). A letter outside `pVv` is bash's pair of lines
— `command: -x: invalid option`, then `command: usage: command [-pVv] command
[arg ...]` — at rc 2; the message names the letter, not the cluster, and the
script runs on. The option-less shape reached by `builtin command NAME` runs the
name through the builtin tables as the prefix has always done.

`type` reads its option words through that same grammar, on the words as they
arrive **after** expansion — the runtime layer of the house two-layer name rule —
and accepts bash's `afptP` with each letter's own meaning: `-t` answers bash's
**one word per class** (`alias`, `function`, `keyword`, `builtin`, `file`) and says
nothing for a name no arm answers; `-a` answers **every** arm that answers, so
`type -a echo` is two lines; `-f` skips the **function arm alone** (bash's
`CDESC_NOFUNCS` — keyword, builtin and alias still answer, and `type -f f` is
`type: f: not found` at rc 1); `-p` answers the **path arm only**, the table arms
saying nothing and a miss silent at rc 1; and `-P` **forces** the `PATH` + hash
lookup, every table arm skipped, so `type -P echo` is its path and `type -P f` is
silence at rc 1. `t`, `p` and `P` overwrite one another, so the **last** exclusive
letter of a cluster decides: `type -tP sh` is the path, `type -Pt sh` the word
`file`, and `type -Pt echo` answers `file` for the `PATH` match, because `t` keeps
`P`'s forced lookup. One status rule covers every shape: 0 when every name was
found, 1 when any name was not — `type -t echo nosuch` and `type -a echo nosuch`
are both rc 1 in bash. Clusters (`-at`, `-ta`), separate option words, `--` and the
lone `-` behave as they do for `command`, and the options stop at the first
operand. The standing divergences: `-a` on a name the `PATH` arm answers lists
**every** match bash finds (`type -a sh` prints two lines where fdshell prints the
chain's one), the alias arm is answered where bash's non-interactive `type` is
silent, and the function answer stays the single line. A letter outside `afptP` is
bash's pair of lines at rc 2 with the script running on; the house usage error
stays where there are no options and no name at all, and `type --` — options, no
name — keeps it at rc 1 where bash answers silence at rc 0.

`read` walks its option words **getopt-style** on the expanded fields (task
#719), on bash's optstring `Eersa:d:i:n:p:t:u:N:`: the letters **cluster**
(`-rp P` is `-r` plus `-p P`), each value letter takes the **rest of its word**
when that holds bytes and the whole next word otherwise (`-n1`, `-u3`, `-d:`,
`-t1`, `-prP`), and a bare flag consumes only itself (`-rn1` is `-r` plus `-n 1`).
`E`, `e` and `s` are bash's readline letters and `-i`'s seeded text, which are
accepted **no-ops** here — fdshell has no readline to drive — while `-N` is `-n`'s
count under the same grammar. The optstring's `:` markers are not letters, so
`read -e:` rejects `:`. `--` ends the options and is consumed, a lone `-` is a
name, and the options stop at the first operand, so `read a -x` keeps `-x` as a
name. The word boundary is the shared option-word grammar
(`src/optparse.rs`); the letter loop is `read`'s own, because `optparse::scan`
judges every byte behind `-` as a letter and would reject `-n1`'s `1`.

Two complaints are **run-time** reports at status 2 with the script running on,
never an error report. A letter outside the set is bash's pair —
`read: -x: invalid option`, then `read: usage: read [-Eers] [-a array] [-d delim]
[-i text] [-n nchars] [-N nchars] [-p prompt] [-t timeout] [-u fd] [name ...]` —
naming the **letter** and not the cluster (`read -rx` says `-x`), and a value
letter with no operand left is `read: -p: option requires an argument` plus the
same usage line. The value grammars report on the converted channel:
`read -n abc` reports `read: abc: invalid number` at rc 1 and the run continues
(task #771's decision).

A whole `--help` word at a word start prints bash's long documentation to
stdout at status 2, best-effort, and the script runs on — for `read`, `command`,
`type` and `getopts` (task #779); `getopts` checks its first field only, and a
rejected letter, a value letter's consumed operand, `--` or a data word before
it keeps `--help` from being a help word. The first line is the spec's own name
and usage line, so it cannot drift from the pair's.

`-a array` fills the array with **all** the line's fields — IFS-split, replacing
the store from index 0, so there is no pad and no head-and-tail — and the names
are **never assigned**, because bash's array branch returns before its name loop.
The `-a` operand itself is identifier-checked at the assign position — bash's
`assign_vars` lookup — so `read -a a-b` answers
`` `a-b': not a valid identifier `` at rc 1 and nothing is assigned. Only the
**first** name is therefore judged: `read -a arr v x-y` answers the array at rc 0
and says nothing, while `read -a arr v-w` reports
`` `v-w': not a valid identifier `` at rc 1 — and the invalid first name does not
stop the assignment, so the array still takes the line's fields where bash leaves
it untouched. An empty line clears the array at rc 0 and so does EOF
(`arr=()` exists at rc 1); a timeout leaves it untouched, so the name rule's
empty-line bail does not apply to `-a`. The operand goes through the **same
`$name` rule as the names**, so `read -a '$x'` is accepted like `read '$x'` (the
builtin's own older rule, below). The array write goes through the **readonly
gate**: `declare -r arr; read -a arr` answers `` `arr: readonly variable `` at rc
1 and leaves the array alone, like every other write door. `-a` rides the #422
scalar/array bridge, so `a=5; read -a a <<< "x"` answers `x` for both `${a[@]}`
and `$a`.

Accepted divergences, each measured: the `-p` operand's **glued** value is raw —
`read -p$v` draws the literal `$v` where bash draws the expanded first field
(the expansion-policy task owns operand expansion) — `-N` shares `-n`'s
`max_bytes` without bash's `ignore_delim`, `read -a arr
-t 0` with data ready assigns the array where bash's readiness probe assigns
nothing, and under `-a` an invalid first name is reported after the line is
consumed where bash's early check precedes the read — and the array is written
there where bash leaves it untouched.

Pinned in `safe/fdshell/tests/read.rs`
(`glued_short_options_are_parsed`, `clusters_split_into_their_letters`,
`an_unknown_option_letter_is_bashs_pair_and_the_script_runs_on`,
`a_missing_operand_is_bashs_pair_and_the_script_runs_on`,
`the_a_option_fills_an_array_and_ignores_the_names`,
`the_a_option_operand_is_identifier_checked`,
`the_a_option_operand_is_checked_on_the_timeout_path`,
`the_a_option_refuses_a_readonly_array`,
`the_a_option_clears_the_array_at_eof_and_on_an_empty_line`,
`the_a_option_honours_a_cap_and_leaves_the_name_alone`,
`the_readline_letters_are_accepted_no_ops`,
`help_prints_bashs_long_documentation`,
`the_word_boundary_rows_end_in_the_name_rule`,
`the_a_option_reaches_a_scalar_named_variable_through_the_bridge`) and in
`safe/fdshell/src/intercept/read/tests.rs` and
`safe/fdshell/src/optparse/tests.rs`.

`printf` reads its option words getopt-style (task #721), on bash's one
option `-v var`: the operand is the **expanded** next field, and the rendered
bytes are assigned to the variable **raw** — the format's trailing newline stays
in the value — truncated at the first NUL, because a shell variable value is a
C string. The option's cluster takes the rest of its word (`-vx` is `-v x`,
`-vv` consumes its word), `--` ends the options, and the last `-v` wins. The
write goes through the door a plain assignment uses — element 0 of an array
name (`a=(p q); printf -v a x` → `${a[@]}` = `x q`), the scalar store otherwise
— and a readonly name is refused with bash's line at rc 1, the value kept. The
command runs in a forked child, so the write rides the `:=` report channel
(task #153) to the parent; a stage or a substitution keeps its write in the
subshell, as bash does. The complaints are run-time reports at status 2 with
the script running on: an unknown letter or a value letter with no operand is
bash's pair of lines, a missing format is the usage line alone, and a name that
is not a valid identifier is bash's line at rc 2. The `%`-namespace rules are
unchanged: an unbound `%s` stays the literal operand (invalid identifier), and
a bound `%s` expands to its descriptor number, which is no identifier either.
One divergence: a malformed format specifier (`%z`) stops with the error report
where bash assigns the partial bytes at rc 1. Pinned in `safe/fdshell/tests/printf.rs`
(`printf_v_assigns_and_overwrites`, `printf_v_complaints_carry_bash_statuses`,
`printf_v_refuses_a_readonly_target`, `printf_v_writes_element_zero_of_an_array_name`)
and `safe/fdshell/src/child/printf/tests.rs`.

Numeric arguments follow bash's parsers, and each builtin names the one it
uses (Rust's `FromStr` is a fourth grammar that belongs to no builtin):
`shift`, `read -n` and `exit` use bash's `legal_number` — surrounding
whitespace is skipped and a sign accepted, decimal, so `" 1"`, `+1`, `010`
(= 10) and `-0` parse; `ulimit`'s value word is a strict digit run — no
whitespace, no sign — and `soft` and `hard` are words resolving, at apply
time, to the current limit of the scope they name; `read -t` accepts
fractional seconds — a leading `+` but no `-`, `0.5`, `.5` and `1.` parse.
The per-builtin range rules stay at the call site. One accepted divergence:
bash's seconds parser overflows non-monotonically — `4294967296` returns
immediately (measured) — where fdshell's saturation blocks it, pinned at
`tests/read.rs::timeout_past_u32_blocks_for_a_late_writer`.

| Command | Description |
|---|---|
| `openat2 [--dirfd N] [--mode MODE] [--resolve FLAGS] [--flags FLAGS] [--path] path` | Open or create a file via `openat2`. Returns one fd. |
| `mkdirat [--dirfd N] [--mode MODE] [--resolve FLAGS] path` | Create a directory via `mkdirat` + `openat2`. Returns one fd. |
| `mkfifoat [--dirfd N] [--mode MODE] [--resolve FLAGS] path` | Create a fifo via `mkfifoat` + `openat2 O_RDWR`. Returns one fd tagged `fifo`. |
| `pipe [--flags FLAGS]` | Create an anonymous pipe via `pipe2`. Returns two fds tagged `rd` and `wr`. |
| `renameat2 [--olddirfd N] [--newdirfd N] [--flags FLAGS] oldpath newpath` | Rename or exchange files via `renameat2`. Returns no fd. |
| `unlinkat [--dirfd N] [--flags AT_REMOVEDIR] path` | Remove a file, or a directory with `AT_REMOVEDIR`, via `unlinkat`. Returns no fd. |
| `symlinkat [--dirfd N] target linkpath` | Create a symbolic link via `symlinkat`. Returns no fd. |
| `utimensat [--dirfd N] [--atime SPEC] [--mtime SPEC] [--flags AT_SYMLINK_NOFOLLOW] path` | Set a file's atime/mtime via `utimensat`. Returns no fd. |
| `eventfd [INIT] [--flags FLAGS]` | Create an eventfd counter via `eventfd`. Returns one fd. |
| `timerfd SECONDS [NANOS] [--periodic] [--flags FLAGS]` | Create a `CLOCK_MONOTONIC` timerfd via `timerfd_create` + `timerfd_settime`. Returns one fd. |
| `memfd [--name NAME] [--size BYTES] [--seal FLAG]…` | Create an in-memory memfd via `memfd_create`. Returns one fd. |
| `copy_file_range %in %out [COUNT]` | Zero-copy copy via `copy_file_range`. Prints the bytes copied; returns no fd. |
| `fchmod MODE fd…` | Change file mode via `fchmod`. Returns no fd. |
| `fallocate %fd OFFSET LEN` | Reserve disk space via `fallocate`. Returns no fd. |
| `ftruncate %fd [LENGTH]` | Truncate a file via `ftruncate`. Returns no fd. |
| `fsync %fd` | Flush an fd to storage via `fsync`. Returns no fd. |
| `lseek %fd OFFSET [WHENCE]` | Move the offset of an fd via `lseek`. Prints the new offset; returns no fd. |
| `verity %fd [--digest HEX] [--enable [--algo sha256\|sha512]] [--dump TYPE [--offset N] [--length N]]` | Query, check, enable or dump fs-verity via `FS_VERITY_*` ioctls. Returns no fd. |
| `flock %var [--shared] [--wait] [--nowait] [--unlock]` | Advisory lock via `flock`. Returns no fd. |
| `exec_at %var pathname args…` | Exec a program resolved relative to the fd's directory via `execveat`. Returns no fd. |
| `exec_fd %var args…` | Exec the program the fd names via `execveat` `AT_EMPTY_PATH`. Returns no fd. |

Flags are named constants (`O_CREAT`, `O_NONBLOCK`, `RENAME_NOREPLACE`, etc.)
or `0x`-prefixed hex values; repeat `--flags` to combine several.

`--mode` defaults to `0777` for `mkdirat` and to `0666` for `mkfifoat` and
`openat2` with `O_CREAT`; the kernel masks it with the process umask, so under
`umask 022` a mode-less `mkdirat` yields a `0755` directory. An explicit
`--mode` overrides the default.

`unlinkat --dirfd N` and `symlinkat --dirfd N` pin the *parent* directory to
the fd, but the kernel still resolves the final path component: keep the
trailing name short when it matters. `openat2 --path` opens an `O_PATH`
handle — no read/write permission on the file itself — which can be combined
with `statx %fd` to inspect files the user cannot open. `openat2 --same-as
%fd` checks the opened file against the `%fd` reference at open time, so on a
mismatch the capture is never committed:

```shell
builtin openat2 --flags O_RDONLY file %>%ref
builtin openat2 --same-as %ref --flags O_RDONLY file %>%f   # fails if file changed
```

`signalfd` is one of the **shell commands**, not a row of the table above: `help`
lists it under "Shell commands", and the `builtin`/`command` prefix is rejected on
it — `builtin signalfd %s INT` reports ``signalfd: `builtin`/`command` prefix is
not supported`` at rc 1. The prefix is no formality here: the fd is created in the
shell process and the listed signals are blocked there, so a forked child would
block them in itself and exit.

`signalfd %var <sig1> [sig2 …] [--flags F]` requires the `%` on `%var` and at
least one signal operand. The descriptor it returns is bound to `%var` as every
other fd source is; it is close-on-exec
([STYLE.md §5](STYLE.md#5-file-descriptor-types)) and so never crosses an `exec()`,
rebinding replaces the old fd, and `unset %var` closes it. A signal operand is a
decimal number or a name from the shared signal table
(`safe/fdshell/src/intercept/signalfd_cmd/signals.rs`) — the POSIX XCU spelling
without the `SIG` prefix: `HUP INT QUIT ILL TRAP ABRT BUS FPE SEGV PIPE ALRM TERM
CHLD CONT STOP TSTP TTIN TTOU URG XCPU XFSZ VTALRM PROF WINCH IO PWR SYS USR1
USR2`. Case is not folded and, unlike `trap`, the `SIG` prefix is not accepted
here. There is no `KILL` row — `signalfd` cannot watch `SIGKILL`, and the `trap`
layer names that one itself — and the same table feeds `trap`'s condition parser,
so the two never disagree about a name. The kernel silently ignores `KILL` and
`STOP` in a signalfd mask (man 2 signalfd), so the `STOP` row is accepted at rc 0
while the signal never arrives via the fd; a number is taken as written and the
kernel answers for it, rejecting `0` and `999`. `--flags` follows the flags rule
above: `SFD_NONBLOCK` is the one named flag, and `SFD_CLOEXEC` is always set by
the wrapper, so it is not accepted as a flag value. Every report is at rc 1 and
stops the script at the failing statement — `signalfd: missing %var argument
(usage: signalfd %var <sig1> [sig2 ...])` for no argument, a var without `%` or a
var with no signals, `signalfd: '<w>' is not a signal (name or number)`,
`signalfd: '<w>' is not a valid flag` for any `-` word that is not `--flags`
(`-5` included) and for a bad hex value, and `signalfd: failed to create the
signalfd` for the kernel's `EINVAL`.

The side effect is the mask. Before creating the fd the sys wrapper
(`unsafe/sys/src/signalfd.rs`) blocks the listed signals in the **shell** with
`sigprocmask(SIG_BLOCK)` — that is how the fd receives them at all, and a blocked
signal reaches neither its default disposition nor a `trap` action ("The
`signalfd` overlap", under "Signals and traps"). `fork` and `exec` carry the
mask, so every forked child — pipeline stage, launched command, `$( … )` body,
`wait` arm — and every program behind `exec`/`become` inherits the blocked
signals, and nothing else clears them: `signalfd %s INT; sh -c 'grep -i sigblk
/proc/self/status'` prints `SigBlk: 0000000000000002` in the child, and the same
through `exec cat`. `SIGPIPE` is the one exception — both hand-off boundaries
restore its default disposition and unblock it ("Security") — so a stage still
dies of a broken pipe. In a pipeline stage the command runs in the stage's fork,
so the fd var and the mask die with the stage
(`safe/fdshell/tests/pipeline.rs::an_intercepted_stages_state_changes_die_with_the_fork`).

```shell
signalfd %s USR1          # block SIGUSR1; the fd becomes readable on delivery
kill -USR1 $$             # deliver the signal to the shell itself
wait
    readable %s) echo got ;;
done
```

`eventfd`, `timerfd` and `memfd` are rows of the table above, and each returns
one fd bound to `%var` like every other fd source
([File descriptor variables](#file-descriptor-variables)): a tagged capture
names the builtin's own tag (`%eventfd>%var`, `%timerfd>%var`, `%memfd>%var`),
an untagged `%>%var` accepts any of them, with the CLOEXEC and unbind rules of
every other source ([STYLE.md §5](STYLE.md#5-file-descriptor-types)).
Consumption is the event-case `wait` ([Event-case `wait`](#event-case-wait)).

`eventfd [INIT] [--flags FLAGS]` creates an eventfd counter — the fd becomes
readable when the counter is non-zero. `INIT` is the initial counter (decimal,
default 0), and the counter is incremented by an **8-byte write**: a zero
counter arms on `printf "\x01\x00\x00\x00\x00\x00\x00\x00" >%ev`, and a short
text write (`echo hi >%ev`) fails with EINVAL. Flags follow the flags rule
above: `EFD_NONBLOCK`, `EFD_SEMAPHORE` or hex; `EFD_CLOEXEC` is always set by
the wrapper and is not accepted as a flag value.

`timerfd SECONDS [NANOS] [--periodic] [--flags FLAGS]` creates a
`CLOCK_MONOTONIC` timerfd — readable when the timer expires. `SECONDS`/`NANOS`
arm the initial expiry; `--periodic` repeats at the same period. Flags:
`TFD_NONBLOCK` or hex; `TFD_CLOEXEC` is always set and not accepted.

`memfd [--name NAME] [--size BYTES] [--seal FLAG]…` creates an anonymous
in-memory file: no filesystem entry, no path to re-resolve, gone when its last
fd closes — the temp-file-less pattern. `MFD_CLOEXEC` and `MFD_ALLOW_SEALING`
are always set; `--size` grows the file with `ftruncate` **before** sealing,
and `--seal` (repeatable) applies one `F_SEAL_*` mask per occurrence:
`SHRINK` blocks shrinking, `GROW` blocks growth (a `ftruncate` past the size
and a write past EOF both fail with EPERM), `WRITE` and `FUTURE_WRITE` block
writes — `FUTURE_WRITE` keeps the writes of mappings made before the seal —
`SEAL` blocks further seals, and `EXEC` locks the exec bits and, because the
memfd is executable, also implies `SHRINK`/`GROW`/`WRITE`/`FUTURE_WRITE`, so
writes and size changes fail with EPERM. The seal names are `--seal` operands,
not `--flags` values: memfd has no `--flags` argument.

```shell
builtin eventfd 1 %>%ev            # counter starts non-zero: readable at once
builtin timerfd 0 100000000 %>%tf  # fires after 100 ms
wait
    readable %ev) echo armed ;;
done
wait
    readable %tf) echo fired ;;
done
```

Seven of the ten rows (`copy_file_range`, `fallocate`, `ftruncate`, `fsync`,
`lseek`, `verity`, `flock`) take a bound `%var` as their first operand: an
unbound one reports `no fd variable with that name is set` at rc 1, and a
syscall failure exits with the errno. `exec_fd`/`exec_at` report `invalid
argument var` for an unbound one, and `fchmod`'s first operand is the MODE,
not an fd. `lseek`'s WHENCE is numeric (`0`/`1`/`2` — SEEK_SET/CUR/END,
default 0; names are rejected) and it prints the new offset; `ftruncate`
without LENGTH truncates at the current offset;
`fallocate` requires OFFSET ≥ 0 and LEN > 0; `copy_file_range` without COUNT
copies to EOF (the input must be seekable), and with COUNT it wants exactly
that many bytes — a short source fails with `%out` restored. `fchmod` has two
forms, positional `fchmod MODE fd…` and `--fd N --mode MODE` (repeatable), and
its fd operands are fd **numbers**: a bound `%var` arrives as the dup number
the shell substituted for the child, an unbound one stays literal and is
rejected. `flock` defaults to exclusive blocking; `--shared`/`--nowait`/
`--unlock` select the operation, and the lock lives on the open file
description — it outlives the builtin's child and is held by the shell until
`--unlock` or the var closes. `verity` (Linux ≥ 6.13) queries (`enabled=yes
algo=… digest=…` or `enabled=no`), checks (`--digest HEX`: rc 0 iff the digest
matches, case-insensitive, else 1 — fail-closed), enables (`--enable [--algo
sha256|sha512]`: permanent for the file's life, needs an `O_RDONLY` fd of an
inode the caller can write) and dumps (`--dump descriptor|tree|signature
[--offset N] [--length N]`); `--enable` and `--digest` are mutually exclusive,
and `--dump` excludes both. `exec_fd`/`exec_at` exec the program an fd names /
a dirfd-relative pathname (the dirfd's CLOEXEC is stripped for the `*at`
call); the args are the program's argv, the exec runs in the builtin's child
and the shell continues with the next statement.

## Redirection

A redirection sends one of a command's descriptors somewhere else:

| Operator | Meaning |
|---|---|
| `>` | write stdout (fd 1) |
| `>>` | append stdout |
| `<` | read stdin (fd 0) |
| `<>` | open a file for both reading and writing |
| `>|` | write, even when `noclobber` is on |
| `&>` | write stdout **and** stderr (fd 1 and fd 2), opening the file once and sharing it |
| `&>>` | append stdout and stderr (one open, shared by fd 1 and fd 2) |

A number before the operator selects the descriptor: `2> err` sends stderr
to `err`; without a prefix, `>`/`>>`/`>|`/`&>`/`&>>` mean fd 1 and `<`/`<>`
mean fd 0.

```shell
echo hello > out.txt          # write a file
echo more >> out.txt          # append to it
cat < out.txt                 # read it back
sort out.txt 2> errors.txt    # stderr to a file
cmd &> log.txt                # both output streams to one file
```

`&>` / `&>>` open their operand **once** and put the same open file description
on fd 1 and fd 2, as bash's `> f 2>&1` does, so the two streams append to each
other (`echo hi; echo e >&2` writes `hi\ne\n`). Writing the same file with two
operators — `cmd > f 2> f` — is two separate opens, and the second one
truncates at offset 0.

A command's redirections apply **in the order they are written**, and each one
sees the descriptors the earlier ones left: `cmd > f 2>&1` puts fd 2 into `f`
(the `2>&1` copies the fd 1 the earlier redirection installed), while
`cmd 2>&1 > f` leaves fd 2 on the terminal. The target opens follow the same
order and stop at the first failure, so the side effects of the earlier opens
survive a later failure (`cmd > f 2> missing/dir/x` creates the empty `f`,
`cmd 2> missing/dir/x > f` creates nothing) — as bash applies them. A failing
open — an errno, a noclobber refusal, an ambiguous operand — fails **only the
command**: the report goes to stderr, its status is 1, and the shell continues
with the next statement, as bash does; special builtins and `exec` keep the
POSIX abort scope **only under `set -o posix`** (the report ends the run —
bash's default mode continues, and its posix mode aborts, task #631). The same
name gate covers every runtime report, not only the redirect's (task #771). A pipeline
stage's own pipe ends are part of that state before the stage's redirections
run, so `cat missing 2>&1 | cat > g` puts the message into the pipe, and
`cat missing > f 2>&1 | cat > g` puts it in `f`.

The fds fdshell allocates for a command — the saved copies of the redirected
descriptors and the clones of the sources — start at fd **10**, above the range a
script can name, as bash keeps its own bookkeeping. So a script cannot close one
of the shell's own fds with `exec N>&-`: the redirections are always undone when
the command ends.

Closing a descriptor that is **not open** does nothing and succeeds (rc 0), and
the run continues — bash's behaviour, and the reason there is nothing for
`set -e` or a special builtin to abort on: the abort scope needs an error, and
this is not one. The `N>&-` arm and the scope's restore agree on it, so
`exec 4>&-`, `exec 4<&-` and a second close of the same fd are all silent; a
close of a descriptor that **is** open really closes it, and the consequence of
losing it (a failed read from the fd, a lost saved copy) is what gets reported.

The target of `>` can also be `%var` (an fd variable), `/dev/fd/N` (the file
that open fd `N` points at — the magic path is **opened** with the operator's
flags as the redirection runs, so `> /dev/fd/1` truncates the file stdout is on
and `cat < /dev/fd/0` reads it from byte 0; only the canonical spelling counts,
`/dev/fd/01` is an ordinary path), `>&1` (a copy of fd 1), `2>&%f` (a copy of
the fd `%f` refers to) or `2>&-` (close fd 2):

```shell
builtin openat2 --dirfd %CWD --flags O_CREAT --flags O_WRONLY --mode 0644 log %>%log
echo "written through the variable" >%log
```

The dup word is a **number**, and only a number — but a word that is not one or
more digits is a **file** when the operator has no io-number, and an
`ambiguous redirect` (rc 1, nothing opened) when it has one, and for every
`<&word` spelling. The classification runs **after** the word expands, on the
name it resolved to, so an operand that needs a substitution is classified like
any other target word:

```shell
echo a >&x        # creates the file `x` with `a` (bash does the same)
echo b >&"x"      # quoting the word is not an escape: the file `x`
echo c >&1x       # a digit run plus text is not a number: the file `1x`
echo d 2>&x       # `x: ambiguous redirect`, rc 1
cat <&x           # `x: ambiguous redirect`, rc 1
echo e >&%v       # fdshell's fd lookup: `%` is its descriptor namespace
echo f >&$(echo 1)  # the operand expands to a number: a dup of fd 1
echo g >& $(echo 2) # the spaced spelling: `g` lands on fd 2
echo h >&$(echo 9)  # `9` is not open: fdshell's `fd 9 is not open`, rc 1
```

The word rides the target surface below (fold, glob, expand), glued and spaced
alike. The `%` arm sits in front of the file-word rule, so `>&%v` stays
fdshell's fd lookup where bash creates the file `%v`
([POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md#-is-a-file-descriptor-namespace)).

An operand that begins with `<`, `>`, `&` or `%` is a file name when that
byte is quoted — `echo hi > "&f"` opens `&f`, as bash does — and a syntax
error when it is not (`> &f`); the spaced `%var` operand stays a syntax
error, the fd-variable targets being the attached `>%var` / `&>%var` forms
([POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md#operators-are-recognized-at-word-starts)).
The **empty** operand stays a syntax error as well (`> ""`, `> ''`, `&> ""`):
bash parses it and fails at the open (`bash: : No such file`, rc 1), and
fdshell's rc 1 is the parse — the rc agrees, the message differs. A quoted
empty pair is a delimiter only for the here-document family
([Here-documents](#here-documents)).
The attached fd-variable target obeys the same quoting rule on its **own `%`
byte**: the `%` names a descriptor only while unquoted, so `> "%log"`,
`> '%log'`, `>| "%log"`, `>> "%log"` and `&> "%log"` create/append the
**file** `%log` as bash does. The dup `>&%var` is the deliberate asymmetry
where an io-number is present (`2>&%var`): bash answers
`ambiguous redirect` quoted and unquoted alike, so fdshell's fd lookup runs in
both spellings — and the `%` arm answers first for the io-number-less `>&%var`
too, where bash would create the file `%var`
([POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md#-is-a-file-descriptor-namespace)).

The target of a `>`-family operator is a **word**: `$( … )`, `` ` … ` ``,
`$(( … ))`, `$name`, `${name…}`, `$@`/`$*` and a leading `~` expand in it, the
result is split on `IFS`, and each field is expanded against the filesystem,
relative to the last `cd`.

```shell
echo hi > $(echo f)      # writes the file `f`
echo hi > "$(echo f)"    # the same: `"` never suppresses `$( … )`
echo hi > '$(echo f)'    # the file named `$(echo f)`: `'` does suppress
d=sub; echo hi > $d/x    # opens `sub/x`
echo hi > a1*            # the one match of `a1*`
```

The target must expand to **exactly one word**. A target that expands to
nothing (`> $(true)`, `> $@` with no positionals) or to several
(`n="a b"; echo hi > $n`, a glob with two matches) is an `ambiguous redirect`
(rc 1) and the command does not run. The glob options apply to the target's
fields exactly as they apply to argument words, at the target's own base:
`shopt -s nullglob` deletes a field with no match (0 fields left is the
`ambiguous redirect` above), `shopt -s failglob` makes it a `no match: <field>`
error, and a pattern under neither option keeps its literal word — `> zzz*`
creates the file `zzz*`, which is also what `set -f` gives. A quoted byte
never splits and never globs, and never suppresses a substitution region:
only `'` does.

The fd target forms are decided at parse time — the attached `>%var` and the
`>&N` duplicate word — so a `%` byte inside a target word is file-name data:
`> a%b` creates `a%b`, and the `%` arm stays off for that word even when
another trigger puts the whole word through the pipeline — `> a%log$(echo x)`
writes the literal `a%logx` (task #371; task #252 keeps a quoted `%` literal
everywhere else). A `/dev/fd/N` target is an ordinary word at parse time;
the magic reading runs at open time on the **final expanded name** (task #337,
task #479) — a word that merely *expands* to the magic form (`2> $p`,
`2> /dev/fd/$((1))`, escape-folded or globbed) is opened as the magic path
exactly like the literal one. The `&`-operator's operand word is decided the
same way — at open time, on the **expanded** name (task #370): a plain digit
run keeps its parse-time fast path, and every other operand expands first, so
`>&$(echo 1)` dups fd 1 and `>&$(echo x)` files `x`, exactly as bash does.
In strict mode the ban on
an absolute target is checked on the **expanded** word, so a target expanding
to `/etc/x` is refused before anything is opened.

On the operator side, a redirection is made of **unquoted** bytes: the
descriptor digits and every operator byte. A quote byte inside them ends the
operator, so the word is an ordinary argument: `echo '&>f'` and `echo 2'>'g`
print their literal and open nothing, and `cmd '&>&name'` is an argument, not
a background task. A quoted byte *after* the first operator byte ends the
operator there, so `echo a > "&"f` opens the file `&f`. Quoted digits are not
a descriptor number, so `'2'>f` sends **stdout** to `f` (`>`'s default fd) —
with the digits not an argument: fdshell never splits a word at an operator
byte ([POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md#operators-are-recognized-at-word-starts)).

`set -o noclobber` (`set -C`) refuses a `>` that would overwrite an existing
regular file (every other existing target — a pipe, a character device —
opens); `>|` is the explicit override. Several redirections may be written on
one command; they are applied in order, so the last one on a given descriptor
wins.

`set -m` (`set -o monitor`) is the same one table's monitor row, and its byte
`m` joins `$-` like the other short flags; what the bit turns on is
["Job control"](#job-control-the-terminal-the-groups-fg-and-bg).

`set -o posix` is that table's `posix` row: off by default in both modes and
carrying **no `$-` byte** (bash's own `$-` is unchanged by it), and the one bit
it turns on is the special-builtin abort scope — of a failing redirection
(["Redirection"](#redirection) above) and of every other runtime report (task
#771) — intercepted-builtin runtime/usage reports, including `fc`/`history`/
`timeout`/`sendmsg`, convert in the default mode and are not special-builtin
aborts — and
[POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md#set--o-posix-is-fdshells-option-table-too-posix-mode-task-631)
for what stays out of scope.

A redirection belongs to the command it is written on and is undone when the
command finishes — the shell's own descriptors come back. `exec >file` has no
command to run, so its redirection stays for the rest of the script.

A statement of **redirections only** — `>f`, `>>f`, `2>f`, `<f`, `>&2`, `>&-`,
`&>f`, `<<<x`, `>f 2>&1`, `>$(echo f)` — **is** a command (POSIX #2.9): the
redirections are applied, the shell's descriptors come back, and the status is
**0**. It runs in the current shell, so no process is launched and a
`NAME=value` prefix **persists** (`VAR=x >f` leaves `VAR=x` set, as bash does) —
there is no command for the prefix to scope to. The persistence is the shell's
own store only: with the command name omitted, POSIX #2.9.1 adjusts "the shell
variables but not the execution environment", so the assignment never *adds* the
export attribute — `VAR=x >f; printenv VAR` prints nothing — while a name
**already** visible to a child keeps its new value, whether the shell exported it
(`export VAR=y; VAR=x >f; printenv VAR` prints `x`) or the inherited environment
carries it (`HOME=y >f; printenv HOME` prints `y`). One side effect of that
in-process run stays an accepted divergence: a `set -x` trace prints nothing for
the statement (bash prints a line for the command it traces). A word behind the
redirections is the command word — `>f g` runs `g` with the redirection — and a
quoted operator word (`'>f'`, `"&>f"`) is a command name, never a redirection.
A **here-document operator** is a redirection too, so a statement that *begins*
with one is in this family: `<<EOF` + body, `3<<EOF` + body, `cat | <<EOF` + body
feed the body to the empty command's stdin, print nothing and exit **0** (see
*Here-documents*).

`exec` with **no operands** is that same command-omitted rule, with or
without redirections: the redirections apply and stay (as `exec >file` above),
the status is **0**, and the shell continues — bash measures
`exec; echo rc=$?` as `rc=0` and runs the rest of the script. `become` with no
operands is fdshell's own verb with no POSIX counterpart, and keeps its
`missing argument` error, as does `exec builtin` with no builtin name.

A word 0 that **expands to no word at all** is the same command (POSIX #2.9.1,
task #426): `$(true) >f`, `` `false` >f ``, `$unset >f` and `"$@" >f` with no
positionals leave the shell with an omitted command name, so the redirections
apply, nothing launches, and the status is **the last command substitution's** —
`$(false) >f` exits **1**, `` `false` `` exits 1, and the status a substitution
recorded for an *earlier* command never answers for this one (`$(false) >f;
$(true) >g` exits **0**). Nothing runs, so the status is **0** when no
substitution ran (`$unset >f`, `set --; "$@" >f`), and an async spelling keeps its
fork — a `&` job is a fork in bash too — with the arm running inside the job.
`$_` becomes empty, and everything else the paragraph
above says — the persisted `NAME=value` prefix and its shell-only store, the
silent `set -x` line, the pipeline stage that keeps its fork — is that same rule.
Only a *quoted* empty expansion stays a word, hence a lookup: `"" >f` and `"$(true)" >f`
are bash's `: command not found` at **127** against fdshell's shell-wide **1**
(an accepted divergence; the unquoted spellings are not words at all).

A **keyword block** takes a redirection written after its closing keyword and
applies it to the whole block: `while :; do echo a; break; done > f` files the
loop's output in `f`, and so does `until … done > f`, `if … fi > f`,
`for … done > f`, `for ((…)); do …; done > f` and `case … esac > f` — the glued
spelling `done>f`, `fi>f`, `esac>f` included, and a glued closer takes a **quoted**
operand too (`done>"f"`, task #413) — as does a closer glued behind a `case`
pattern word's `)` (`case x in a) echo hi;;b)esac>f` files nothing, task #421). The
scope opens **before** the block's own word list or condition runs, so a target
that fails to open stops
the block before its first command expands anything (`for x in $(touch m; echo
a); do :; done > /nope/x` leaves no `m`; the block fails at status 1 and the
shell continues, as bash does — task #179), and it
is undone at the block's end, so an `exec > z` inside the body dies with the
block. The tail follows the simple-command rules: several redirections apply in
order and the last one on a descriptor wins (`done > f > g` leaves `f` empty and
`g` the output), a word glued to an operator is one word — `done>f>g` opens the
file `f>g`, fdshell never splitting a word at an operator byte, as above. A plain
**word** behind the closer is a parse error, the way `group: unexpected word after
'}'` is one for `{ …; }`: bash demands a separator after a closing keyword, so
`done x`, `fi x#y` and `esac "c"` report it at fdshell's rc 1 (bash: rc 2) and
nothing of the block runs. The tail reads its operators **in source order** — path,
here-doc, here-string and the `&>` family — so `done <<T` feeds the body stream to the whole block
and `done <<<hi` feeds it its word, exactly as bash does (the `read`/`cat` commands
in the body are the ones that read it), and the io-number forms `done 3<<T` /
`done 3<<<hi` land on that descriptor. The `&>` family is read there too (task
#409): `done &> f`, `done &>> f` and their glued spellings land on the whole block
as one combined open shared by fd 1 and fd 2, so a body that writes to both streams
files them in one target, in bash's order. Two of the family's arms keep their own
answers at this position: the `%var` target stays the fd-variable reading documented
in POSIX_COMPATIBILITY (">%var and `&>%var` redirect to the descriptor"), where bash
reads the file name `%v`; and the pidvar spelling — `done &>&job`, `done &>|&job` —
is a **simple-command** position, so at a closer it is a parse error (bash: rc 2,
fdshell: rc 1). A `<<` **glued inside** the
closer's word (`done<<T`) stays word data, as above: the byte scan counts no
operator there, so nothing is claimed and the body lines run as commands — bash
feeds them to the block, and that row keeps its measured value.

The three statement forms of the simple command — a `NAME=value` prefix with no
command word, `unset`, and `umask` — are simple commands too, so their
redirections run through the same scope: `x=1 > f`, `x=1 > f y=2`, `unset x > f`,
`unset > f`, `umask 022 > f`, `umask > f`, `umask -p > f`, `umask -S > f` and
`umask 2> f` each create `f` for the statement's duration and hand the shell's
descriptors back to the next statement (bash 5.3.20 measures every row at rc 0).
The report forms write *into* the file — `umask > f` puts `0022` in it, `umask -p`
the reusable line, `umask -S` the symbolic one — and a descriptor prefix moves
only its own stream, so `umask 2> f` leaves the report on the terminal and `f`
empty, and `umask <> f` the report and `f` untouched. The operand scan stops at
the first unquoted operator byte, and the walk reads the operators in source
order, so the path family, the here-string and the `&>` family all answer here
(`umask 022 <<< hi`, `unset x &> f`); the quoted-operator rows above stay data,
so `umask 022 '>f'` is the second-operand error and `unset '>x'` a name to forget.
The three in-process control statements — `break`, `continue` and `return` — join
the same family (task #708): `break 1 > f`, `continue 1 > f`, `return 3 > f` and
the bare `break > f` / `return > f` forms create `f` for the statement's duration
and hand the descriptors back to the next statement (bash 5.3.20 measures every
row at rc 0), the redirect word is no longer one of the statement's arguments, and
every arm the owners answer applies here — `break &> f`, `break 2>&1`,
`break <<< hi`, `break 1 > f 2> g`. The count and status grammar is untouched, so
`break 1 2`, `break ">f"`, `break abc > f` and `break &>&job` keep their measured
parse errors and none of those rows creates `f`. A failing open on `break` or
`return` follows the mode (task #771): the default mode reports and continues —
`break > /nope/f; echo after` answers the report plus `after` at rc 0 — and
inside a function the statement's own gate lands the report the same way; under
`set -o posix` the special builtin keeps the abort and the run ends at rc 1 with
nothing after it (`bash --posix` measures both halves; the pins are
`tests/redirect_scope.rs::a_failing_open_on_a_control_statement_follows_the_mode`
and its in-function twin).
The four `%`-namespace assignment forms join the same family (task #709):
`%v=%x > f`, `%v=%arr[0] > f`, `%v=[] > f` and `%v+=%x > f` open `f` for the
statement's duration and hand the descriptors back. Their open comes **first**,
so `x=1; %v=%x > f` creates `f` empty even though the copy reports
`fd variable not set` and the report converts (task #771), and — the forms
being no special builtin — a failing open reports and continues in both modes.
bash reads the word as a job spec (`%v=%x` → `fg: no job control`, rc 1, no
file), so only the redirection is measured against it, and the message stays
the `%`-namespace design's own.
A failing open on these statements follows the scope's rule quoted above: the
report ends the run under `set -o posix` for `unset` and for `umask`, while the
default mode reports and continues for both (bash 5.3.20 measures both at rc 0;
`umask` is on the list as fdshell's UNIX extension, where bash continues in its
posix mode too — accepted divergence, task #631). The assignment form is no
special builtin, so it reports and continues exactly as bash does in both modes. A **here-document** operator on these statements stays
fdshell's parse error — `umask 022 <<EOF` reports the second operand, `umask <<EOF`
the unknown operator `<`, `break <<EOF` and `return <<EOF` the invalid count and
status, all at rc 1 — where bash feeds the body to the builtin
and answers at rc 0: the statement's own operand grammar sees the operator byte
first, and no here-document collector runs on that path. bash opens `f` before it
validates the count, so `break abc > f` leaves `f` created at bash's rc 2 where
fdshell's parse error leaves it untouched.

### Here-documents

A here-document feeds a command's stdin from the lines that follow it, up to
a delimiter line:

```shell
cat <<EOF
line one
line two
EOF
```

A here-document **needs no command word**: when the operator is the statement's
first word, the statement is the redirections-only command above — the body feeds
the *empty* command's stdin, nothing prints, and the status is **0**, as bash:

```shell
<<EOF
the body is this empty command's stdin
EOF

cat | 3<<EOF
the body is fd 3's input in this stage
EOF
```

Every spelling joins it — `<<'EOF'`, `<<-EOF`, the io-number `3<<EOF` / `0<<EOF`
(its descriptor is the one opened), a statement that starts on a later line
(`true &&` + newline + `<<EOF`), a block arm (`if`, `for`, `while`, `case`,
`{ … }`), a pipeline stage (`cat | <<EOF`, `<<EOF | cat`), a background job
(`<<EOF >f &` creates the empty `f`), and a redirection written behind the
operator (`<<EOF >f` files nothing). A word behind the operator is the command
word — `<<EOF g` runs `g` with the body as its stdin — and a `NAME=value` prefix
**persists** through the statement (`VAR=x <<EOF` leaves `VAR` set, as bash).
Two shapes keep their own owners: `<<EOF` with **no body line at all** reports
the missing delimiter (rc 1, where bash reads to end-of-file with a warning), and
a `<<` **glued inside a word** (`x<<EOF`) stays word data
([POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md#operators-are-recognized-at-word-starts)).

An unquoted delimiter expands `$`/`$(…)`/backticks in the body. A **quoted**
delimiter makes the body literal, and any quote operator in the delimiter word
quotes it — `<<'EOF'`, `<<"EOF"`, `<<E\OF`, `<<EO\F`, `<<\E\O\F`, `<<\$HOME`
(POSIX XCU 2.3 counts `\` a quote operator, so the escape-only word `<<E\OF`
quotes the body exactly like `<<"EOF"`). The word is folded for matching, so
`<<E\OF` delimits `EOF`, and a quoted body is verbatim: nothing expands in it
and no `\<newline>` continuation is stripped from it. Every escape pair is a
byte **of the word**, so the whitespace or separator behind a `\` is delimiter
content: `<<a\ b` delimits `a b`, `<<a\<TAB>b` delimits `a<TAB>b`, `<<\;`
delimits `;` and `<<a\)` delimits `a)` (rc 0, as bash), and the pair quotes the
body — `X=v; cat <<a\ b` + `$X` + `a b` prints `$X`. A `\` at the **end** of the
word is the open member of that family: bash joins the word with the next line
(`<<E\` + `zzz` delimits `Ezzz`), which fdshell does not do yet. `<<-EOF` strips
leading tabs from the body and the delimiter. A here-document is usually
attached to `cat`, `read` or another command that reads stdin. A bare delimiter
word


that begins with `<`, `>`, `&` or `%` is a delimiter when that byte is
quoted (`cat << "<x"` + body + `<x` prints the body, as bash); unquoted it
is a syntax error. An **empty quoted** delimiter is a delimiter too — the
quote-removed word is the **empty** one, so the body ends at the **empty
line**: attached `<<""` / `<<''` and the bare `<< ""`, `<< ''`, `<<- ""`,
`3<< ""` all take the following lines as a literal body, and `cat << ""` +
`body` + a blank line prints `body` (rc 0, as bash). In the `<<-` form a
tabs-only line is such an empty line, so it terminates the body.

A body line is **data**, at every here-document site: quoting, word
splitting, globbing, brace expansion, block keywords and every other pre-parse
rewrite pass over it untouched, and only `$`/`$(…)`/backquotes expand in it (an
unquoted delimiter). So `cat <<T` with the body line `{a,b}` prints `{a,b}`, and
so does the same here-document inside a single-line keyword block's arm —
`if true; then cat <<T; fi` + `{a,b}` + `T` prints `{a,b}`.

The **delimiter line** is heredoc structure, not a command line: its
metacharacters, quotes and expansion bytes are inert, so a delimiter word may
contain them and its own terminator line is matched literally —
`cat <<'a <<b'` + `body` + `a <<b`, `cat <<'a|b'` + `body` + `a|b` and
`cat <<a\"b` + `body` + `a"b` all print `body` (rc 0, as bash). Its words stay,
so a block keeps the delimiter line inside its own text and the statement
written behind a terminator (`cat <<'a <<b' && echo after` + body + terminator)
is a separate statement. The word's own `$( … )` region is part of the word — the
byte walk consumes it whole, exactly as it consumes a quoted region — so
`cat <<$(x)` + `body` + `$(x)` + `echo after` prints `body` and `after` (rc 0, as
bash), and a block arm whose terminator line is such a word keeps the whole
terminator line inside its own text.

A delimiter word that is **brace-shaped** is structure too, so it is not brace
syntax: `f() { cat <<}` + `x` + `}` + `}` + `f` prints `x` (rc 0, as bash), and
so does the bare spelling `f() { cat << }` — a `}` operand does not close the
definition and a `{` operand does not open it, in the `{ …; }` group alike; the
def matrix `a_brace_shaped_delimiter_word_of_a_function_body_is_structure` and
the group matrix `a_brace_shaped_delimiter_word_of_a_group_body_is_structure`
pin it. Such a word stays a token, and it scores as nothing at the brace rules —
the byte scan takes an operator word and its operand as one unit, the shared
closer walk never scores it, and a brace-shaped word in an ordinary **argument**
position still counts as brace syntax.

A physical line owns **one** body stream, and its regions are handed out in
operator order to the operators written on that line: the pre-block statements
first, then the block's own operators, then the trailing statements. A
multi-line `name() { … }` definition claims none — its body's here-docs feed the
statements inside it: `cat <<X; f() { echo hi; }; f; cat <<B` + `bodyX`/`X`/
`bodyB`/`B` prints `bodyX`, `hi`, `bodyB`. A `;`-terminated operator written in
a single-line **block**, definer or `{ …; }` group body claims its own region of
that stream and the body text carries it: `f() { cat <<T; }; f` + `body` + `T`
and `{ cat <<T; }` + `body` + `T` both print `body`, and the region lines are
data, never commands. A **block opened mid-run**
(`true && while :; do cat <<T; … ; done` + body + delimiter) travels with the
run, so the part that owns the `<<` gets its body and prints it, as bash; what
stays a measured divergence is the multi-line construct whose region swallows
its own closer (`true && while :; do` + newline + `cat <<T; break` + `done` +
body + delimiter): rc 1 with the construct's unterminated-shape message, where
bash is rc 2.

The cond-list operator written in a here-doc body region is a split point only
where the `<<` sits in a **block's clause** (`if cat <<X; then` + `body && x` +
`X` + `fi`: rc 1 `missing 'fi'`, where bash reports a syntax error at rc 2 — the
accepted rc-1-vs-2 shape); a region claimed by a word of the block's
**body** is the body's own data — `if :; then cat <<Q` + `z && y` + `Q` + `fi`
prints `z && y` at rc 0, as bash, in every block shape: `then`/`else` arms,
`for`/`while`/`until`, `case` arms, nested blocks, a `{ …; }` group
(`tests/heredoc.rs::and_in_a_body_position_heredoc_region_is_body_data`,
`a_body_position_heredoc_region_in_every_block_shape_prints_its_body`, and
`a_clause_position_region_still_splits_the_block_text` for the clause rows).

The `)` row of that rule is **gated on the kind of the open block** (task #430):
a `)`-ending word ends the clause only in a block whose clause *ends* with an arm
`)` — a `case` arm and the event-`wait` block — so in an `if` clause such a word
moves nothing and the region behind it stays scanned: `if (cat) && cat <<X; then`
+ `z && y` + `X` + `fi` is rc 1 `missing 'fi'`, bash rc 2
(`tests/heredoc.rs::a_word_ending_in_close_paren_in_an_if_clause_splits_the_region_again`,
unit pins in `cond/boundary/block/clause/tests.rs` and
`keywords/position/tests.rs::the_clause_keyword_set_is_one_set_with_after`). Two
rows of that family stay divergent **by rule**, both because their body answer
arrives one word later, through `keywords/position`'s `)` row — which stays
ungated, since it answers command position: `if :; then echo a); cat <<X` +
`z && y` + `X` + `fi` prints both lines at rc 0 where bash is rc 2, and
`if (echo a); then cat <<X; then` + `z && y` + `X` + `fi` runs the subshell (task
#750 made `(echo a)` the compound), prints its `a` and the body, then answers
`"then" not found` at rc 1 — bash is rc 2 at both
(same pin).

The stream is read **greedily, one body per operator**, as bash reads it: each
operator's body starts where the previous operator's delimiter line ended, and
an operator whose delimiter line never arrives — **the first one included** —
takes what is left of the stream as its body (empty when nothing is left) and
runs at rc 0, printing the end-of-file warning
`warning: here-doc delimited by end-of-file (wanted 'E')` (fdshell's wording,
no line numbers; bash also warns for operators in branches that never run,
where fdshell stays silent — pinned in `tests/heredoc.rs`). The operators
behind it get an empty body, and the body lines never run as commands. So
`cat <<T; cat <<E` + `bodyT`/`T`/`extra` prints `bodyT` and `extra` (rc 0), and
`if true; then cat <<T; elif cat <<E; then echo b; fi` + `bodyT`/`T` prints
`bodyT` (rc 0); `cat <<E` + `body` alone prints `body` with the warning.

A number in front of the operator puts the body on that descriptor instead of
stdin: `cat 3<<EOF` makes the body fd 3's input and leaves stdin alone, and
`exec 3<<EOF` keeps it there for the rest of the script. The descriptor it opens
is **read-only**, as bash's here-document source is: `exec 3<<EOF` + body +
`echo hi >&3` reports `echo: write error: Bad file descriptor` and leaves the
body intact (`cat <&3` still prints it). The number must be its own unquoted
digit word, as in `3>file` — `cat "3"<<EOF` and `cat \3<<EOF` are
the single argument `3<<EOF`, its quotes taken as ordinary word quoting and
its `<<` as plain word text, not a here-document
([POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md#here-document-and-here-string-descriptor-numbers)).
`N` is a raw descriptor number, not an fd variable: it has no `%fd`
counterpart — nothing is bound under a name, `unset %name` closes nothing —
and the descriptor is reachable only as a number in the same command's
redirections (`3<<EOF <&3`, `exec 4>&3`).

A here-string feeds one expanded word plus a newline:

```shell
read -u 0 LINE <<<"hello $name"
```

A quoted word that begins with `<`, `>`, `&` or `%` is that word:
`cat <<< "<x"` prints `<x`, as bash; an unquoted one is a syntax error.

A number in front of the operator puts the word on that descriptor instead of
stdin, under the here-doc's raw-byte number rule: `cat 3<<<text` makes `text\n`
fd 3's input and leaves stdin alone, and `exec 3<<<text` keeps it there for the
rest of the script (`exec 3<<<text; cat <&3` prints `text`). The descriptor it
opens is **read-only**, as the here-document's is: `echo hi >&3` after it
reports `echo: write error: Bad file descriptor` and the body survives. The
number must be its own unquoted digit word, as in `3>file` — `cat "3"<<<x`,
`cat 3"<<<"x` and `cat \3<<<x` are the single argument `3<<<x`, its quotes
taken as ordinary word
quoting and its `<<<` as plain word text, not a here-string
([POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md#here-document-and-here-string-descriptor-numbers)).
`N` is a raw descriptor number, not an fd variable: it has no `%fd` counterpart
and is reachable only as a number in the same command's redirections, or from
the shell's own table after an `exec`.

## The shell language

fdshell follows the POSIX shell language, with the extensions listed above
and in [POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md).

### Words and quoting

A command is a sequence of words separated by spaces (and tabs). `'…'` is a
fully literal single-quoted span, `"…"` is a double-quoted span in which `$`,
backticks and `\` keep working, and `\x` outside quotes removes the special
meaning of `x`. Quoting a byte never suppresses a substitution **region**
(`"$(echo f)"` expands); it does gate the `%` fd namespace (task #252) —
a quoted `%` is an ordinary byte, `echo "%s"` prints `%s` even with `s` bound:

```shell
echo 'a   b'      # a   b        (spaces are data)
echo "hi $name"   # expands the variable
echo a\ b         # a b          (one word)
echo ~            # $HOME        (a quoted `~` is a literal byte: `echo "~"`)
echo ~/x          # $HOME/x
echo ~"/*"        # ~/*          (a quoted character in the tilde-prefix —
                                 # the bytes up to the first `/`, the `/`
                                 # included — suppresses tilde expansion)
echo ~""          # ~            (a quote pair counts as a quoted character
                                 # even when it contributes no bytes: `~""`,
                                 # `~''`, `~""/x` and `""~/x` all stay literal,
                                 # while `~/""` expands — the pair sits after
                                 # the prefix's end)
echo ~user/x      # ~user/x      (no password database: `~user` stays literal)
```

bash's `$'…'` quoting **decodes** escapes inside the span (task #156):
`\a \b \f \n \r \t \v \\ \' \" \e \E \?`, octal `\1`–`\777` (1–3 digits),
hex `\x41` (1–2), `\u0041` and `\U00000041` as UTF-8; a pair it does not know
stays literal (`\q` is backslash-plus-`q`). Nothing else inside the span expands
— `$'a$b'` is the literal `a$b` — and the span is one word like any other quote
region. A decoded NUL is fdshell's parse error where bash's C strings drop the
byte silently and exit 0: the shell's word buffer is a C string.

`~` and `~/x` read `HOME` through the **shell variable** — the same lookup
`$HOME` uses: the shell's own variables first, then the environment fdshell
was started with. A `HOME=/tmp/H` assignment therefore moves `~` exactly as it
moves `$HOME` (`echo ~/x` → `/tmp/H/x`), and an empty `HOME` leaves the rest of
the word (`HOME=; echo ~/x` → `/x`). When `HOME` is set in neither table `~`
contributes nothing, where bash falls back to a login directory from the
password database — an accepted divergence, like `~user` above.

A **quoted word is never a keyword** (POSIX §2.9.1): the block keywords are
recognized only on a word whose own span carries no quote byte, so every
spelling of a keyword with quotes is a command name — `'if'`, `"if"`, `i"f"`,
`""if`, `''if` and `"i"f` all look up the command `if`, and the same holds for
`while`, `until`, `for`, `case`, `{`, `function`, `then`/`else`/`elif`/`do`/`in`
and the `name(` definer of a function definition:

```shell
'if' x        # command `if`: not found (fdshell exits 1; bash 127)
f'oo'() { :; } # not a definition — and its lone `}` closes no group, so the
               # stray-closer preflight (task #467) reports at rc 1; the name
               # report lives at its own layer
```

A `\`-escaped word (`\if`) was never a keyword here: its text is `\if`, so it
is looked up in `PATH` in both shells. The command-not-found exit code is
fdshell's shell-wide **1**, not bash's 127. The same word-unit rule covers a
`$( … )` region: the region is one word, so its `(` is never the definer
opener's `(`. A region word the definer production does **not** match
(`$( echo true ) { :; }`, `x=$( echo a ) { echo b; }`) keeps its brace as word
data — and the `}` then closes no open group, so the stray-`}`-at-command-
position rule answers (task #467 implemented it; task #499 had filed the
family): bash refuses the line at rc 2 and fdshell reports the stray at its
house rc 1, both with nothing run. A region word the production **does** match —
the word ends with its own `(` and the `)` word follows, or `function` is
followed by the name word — is a name slot, and fdshell reports it:
`'$( echo f )(' is not a valid function name (a command substitution is not part
of a definer word)`, rc 1 with nothing run — on a one-line line whose body is a
`{ …; }` group the preflight names the stray closer instead, and bash reports its own
`` `$(echo f)': not a valid identifier `` and keeps going. An unclosed block
names the keyword it wants —
`'if' is missing its closing 'fi'` — and fails with that same parse-error rc 1.

An **intercepted** command — a builtin that runs in the shell process
(`read`, `shopt`, `export`, `exit`, `jobs`, `alias`, `getopts`, …) — expands
every word through this same pipeline **before** its handler parses its grammar,
as bash expands every word of a simple command before the builtin runs:
parameter expansion, command substitution in both spellings, arithmetic, the
escape-pair fold, `IFS` splitting and pathname expansion. The handler parses on
the **expanded fields**, so `exit $c`, `shift $n`, `ulimit -n $u`, `shopt -s $opt`,
`alias v=$f$g`, `getopts $opts name`, `jobs %$n` and `read "$v"` answer what the
variables name, and `$_` is the last **expanded** field (LESSONS: "`$_` is the
last expanded field: expanding intercepts hand their list to one frame").
Two exceptions, each a per-surface decision of the kind the redirect target
already makes:

- **The `%` arm is off for a family that reads an fd-variable word** — `cd`'s
  `%`-path, `shopt --dirfd`, `read -u`, `send_fd`, `signalfd`, `sendmsg`,
  `recvmsg`, `export_fd`, and the job-spec words of `jobs`/`bg`/`fg` — so
  `%name` stays verbatim for that family's own grammar to strip (`cd %dir` is
  the fd, `jobs %sleep` is the job, `read -u %p` is the descriptor). Every
  other family keeps the arm firing, so its `%name` words are fd numbers.
- **The assignment-shaped family expands each half separately**: `export`
  (and `local`, unchanged) runs the bare-assignment path — no splitting, no
  globbing — on the name and on the value, because `NAME=value` is one word
  whose halves are not fields.

An intercept's `xtrace` line prints the field list the handler actually
consumed, traced by the handler after its expansion and before its body —
`read -p "P[$v]"` traces `+ read -p P[V] x` and `exit $c` traces `+ exit 7`,
where bash 5.3.20 agrees on the expansion (its `P[V]` is quoted, fdshell's
`format_trace` still joins words unquoted). Raw words are printed only for
`become`/`exec`/`times`, the `cd %name` path, and pre-expansion bails (a bad
option, a validation failure); an expansion failure traces nothing. The one
remaining divergence in this shape is the array declaration: `declare -a
m=(1 2)` traces the single consumed-word line `+ declare -a m`, dropping
bash's `+ m=('1' '2')` assignment line. Pinned per family in
`safe/fdshell/tests/` (`read.rs::a_name_word_expands_to_the_name_it_names`,
`shopt.rs::the_option_word_is_expanded_before_the_grammar_runs`,
`envvars.rs::the_name_word_expands_like_the_value`,
`positional.rs::the_shift_count_word_expands_before_the_grammar_reads_it`,
`ulimit.rs::the_limit_value_word_expands_before_the_grammar_reads_it`,
`jobs.rs::the_job_spec_word_expands_before_the_resolver_reads_it`,
`alias.rs::the_definition_word_expands_before_the_grammar_reads_it`,
`getopts.rs::the_optstring_word_expands_before_the_scan_reads_it`,
`signalfd.rs::the_signal_name_expands_before_the_grammar_reads_it`) and for the
trace shape itself in `safe/fdshell/tests/xtrace.rs`
(`intercept_traces_the_expanded_fields`,
`declare_array_traces_one_consumed_word_line`,
`expansion_failure_traces_nothing_but_grammar_failure_traces`).

### Variables

`name=value` sets a shell variable; `$name` or `${name}` reads it:

```shell
greeting=hello
echo "$greeting, world"
export greeting        # visible to child processes
unset greeting         # remove
```

An unset variable expands to the empty string; `set -u` makes that an error
instead, and the error is **fatal** in `-c` and script-file mode (task #798):
the report prints, the run ends at the failing statement with status 1, and
no later statement runs — a failure inside a pipeline stage, subshell,
`$(…)` or background job dies with that child and the parent continues. In
the interactive REPL a failed command is reported, `$?` is 1, and the prompt
continues. The same fatality applies to a `${name:?word}` / `${name?word}`
report. `local name=value` (inside a function) scopes a variable to the
current call. `read name` reads a line from stdin into a variable.

`export NAME=value` expands its **value** exactly like the assignment does:
parameter expansion, command substitution in both spellings, arithmetic
`$(( … ))` and the tilde arm all fire, each under the word's own quoting mask —
`export x="a\bc"` keeps its backslash and `export x="~"` is data where
`export x=~` expands. The value is stored **whole**: no field splitting and no
pathname expansion, and bash does not split or glob an `export` operand either
(measured against bash 5.3.20 with files present: `export E=*` stores `*` in
both shells, `export E=$(echo a b)` stores `a b` whole in both). The **name** expands too, through the same assignment substitution
pass on its own mask prefix (task #632 R3): `export "$n"` names what
`$n` expands to — `n=x` exports `x`, and `n=x-y` is judged and named
as `x-y`. The identifier rule below judges the expanded name. Pinned in
`tests/envvars.rs` (`an_export_declaration_expands_its_value_like_an_assignment`,
`the_name_word_expands_like_the_value`,
`a_rejected_export_name_prints_bashs_line_and_moves_the_status`) beside LESSONS:
"`export` expands the declaration's value through the assignment substitution
pass".

A bare `export NAME` on an unset name marks the attribute only, keeping bash's
**exported, unset** vs **exported, empty** distinction: the child sees no row
(`export FOO; env | grep "^FOO="` answers nothing where `export EMPTY=""` ships
`EMPTY=`) and the `export` listing prints `export NAME` with no `=`. Pinned in
`tests/envvars.rs` (`a_bare_export_of_an_unset_name_ships_no_child_row`).

With no operands, `export` lists **every** exported variable, sorted by name —
the inherited environment rows included, because an environment-initialized
variable is marked for export immediately (XCU 2.5.3), and an assignment to
such a name lists its current value. The row is `export NAME=value` (or
`export NAME` for an attribute-only name), XCU 2.14's `-p` format — deliberately
not bash's `declare -x NAME="value"`, which lives on `declare -p` instead.
Pinned in `tests/envvars.rs` (`the_export_listing_shows_an_inherited_name`,
`the_export_listing_shows_the_assigned_inherited_value`,
`the_export_listing_drops_an_unset_inherited_name`,
`the_export_listing_is_sorted`).

`declare`, `readonly` and `typeset` are three names for one builtin (task
#732): they declare variables and give them attributes, and each operand's
**value** expands exactly like an `export` operand above. `-r` marks a name
readonly, `-x` exports it, `-a` marks the name an array (the store keeps its
elements), `-p` displays; the other letters of bash's optstring are recognized
and carry **no** semantics (no integer, associative or nameref store). The
readonly attribute is the
semantic core: a later write and `unset` fail with bash's line and the name
keeps its value —

```shell
readonly x=1        # declares x, read-only
x=2                 # sh: x: readonly variable   (rc 1, x keeps 1)
unset x             # sh: unset: x: cannot unset: readonly variable
declare -r ro=1     # the same mark under `declare`
declare -x y=1      # exported to the child environment
declare -a a=(1 2); declare -p a       # declare -a a=([0]="1" [1]="2")
```

With no operands the call lists: `declare` prints `NAME=value` for every
variable, `declare -p` (and `readonly`, which is prefixed whatever it is given)
prints `declare <attrs> NAME="value"`, and the option letters filter the list
(`-a` the arrays, `-x` the exports, `-r` the readonly names). Names inherited
from the environment are variables marked for export immediately (POSIX XCU
2.5.3), so they list on all of these surfaces and on `set` too — with the `x`
attribute on the `declare` surfaces — read from the inherited rows, not
seeded into the export table. `set`'s listing prints the array shape
**without** the prefix — bash's two surfaces differ and both are mirrored. A
call with a rejected operand answers 1, an invalid option answers 2 with bash's
usage pair, and the script keeps running. Pinned in `tests/declare.rs` and
`tests/envvars.rs`.

A glued `NAME=(w1 w2 …)` operand is **one** operand of the surface (task #800):
the words behind the `=` stop leaking to the builtin as identifiers, the region
implies the array with or without `-a`, and its elements run the statement's own
per-word pipeline. `export` claims it too, and an exported array ships **no**
child environment row — the attribute-only row of task #768.

Divergences, each measured and pinned: the letters `-i`, `-l`, `-u`, `-A`, `-n`,
`-g`, `-t` and `-F` carry no semantics (`declare -i xi=abc` stores `abc` where
bash answers `0`); `declare +r x=2` is a rejected name where bash answers the
readonly line; `local -a` keeps `local`'s own rejection; a region with **no**
closing `)` word is not claimed (bash refuses the shape at parse time, rc 2,
where these surfaces run after parsing succeeded); the array door's refusal
reports and keeps running where bash kills the line remainder (#771's family);
and a value's `$'…'` rendering is fdshell's verbatim `"` form.

The **name** a variable write takes is `[A-Za-z_][A-Za-z0-9_]*` — ASCII letters, digits
and underscore, never a leading digit, never empty — the set bash measures, and one rule in
`src/ident.rs` states it for `export`, `read`, `local`, `declare`, `readonly`,
`typeset`, the `for` variable and the `getopts` variable names. A rejected name prints bash's line (sh: export: `'x-y'`: not a valid identifier,
`$0` as given, no `line N:` field) and moves the status to 1, and every valid operand of the same
call is still written: `export` and `local` print one line per rejected operand and apply every
valid one — `local` names the assignment form whole, with its expanded value (task #699) — while
`read` prints the first and stops assigning there. The `for` variable is judged by the parse layer
on the word **as written** (`for "xy"` and `for x\y` keep their quotes and backslash in the
message), so its report is the parse-error shape — house rc 1, nothing runs. The function
definer's word is the **wider** rule: bash defines `x-y()`, `1abc()` and `f[g]()`, and reports
only a name carrying an expansion (`a$b()`). Left to their own older rules: `unset`, which
validates nothing; `export`'s option words `-p`, `-n` and `--` (task #578); the `%` fd namespace
("File descriptor variables"); `read`'s `$name` targets; `local`'s empty, `%` and leading-`-`
names, which keep the house report (`local: '%x' is not a valid variable name`, rc 1, the
report converts, task #771); and the byte-level definer scan (task #368).

`$RANDOM` is the one name this layer answers with a pseudo-random number: bash's
measured range `0..=32767`, decimal, no leading zeros, one fresh number per
reference — `"$RANDOM $RANDOM"` is two numbers. The generator is fdshell's own, so
its numbers are its own; what is comparable with bash is **determinism**: an
assignment seeds it from the value's numeric value, so `RANDOM=5` answers the same
sequence every run. Every write path seeds — `let`, `((RANDOM=…))`,
`export RANDOM=…` — while an array-element write and an inherited environment row
do not, which bash agrees with. `unset RANDOM` ends the name's specialness: it
reads as an ordinary variable from then on (empty, and `set -u` reports it), and
re-assigning does not restore it. Every fork that keeps running shell code —
`$( … )`, a pipeline stage, a `&` job, a `wait` arm — reseeds its child as bash
reseeds each of its subshells, and the parent's sequence continues unaffected. Every
arm answers the parameter layer (task #659): `${#RANDOM}` measures the drawn
number, `$((RANDOM))` is the draw, the `set` listing shows the **recorded** draw
(the listing never draws — bash's rows measured), and `export RANDOM` is itself a
reference, so it draws and exports the draw. The assignment form
`export RANDOM=…` is an assignment **and** a read: it seeds from the operand,
then draws, so the exported and listed value is the draw, not the operand
(task #790). bash's numbers on those rows come from
its own generator, so only the seeded rows are comparable. The indirect arm
`${!n}` resolves its target through the parameter layer (task #260), so
`n=RANDOM; ${!n}` answers the draw too. Pinned in `tests/random.rs`
(`a_seeded_run_is_byte_identical_across_two_runs`,
`the_range_holds_over_two_hundred_draws`,
`two_references_in_one_word_are_two_draws`,
`the_command_substitution_child_gets_its_own_seed`,
`an_array_element_write_does_not_seed`,
`set_u_bails_after_unset_random_and_the_modes_keep_their_rc`,
`the_length_arm_answers_the_length_of_the_draw`,
`arithmetics_bare_name_answers_the_draw`,
`an_explicit_export_exports_the_draw`,
`the_set_listing_answers_the_recorded_draw`,
`the_indirect_arm_answers_the_draw`), in `src/random/tests.rs`, and in
`src/state/tests.rs`.

A `read` with **no variable name** fills `REPLY` with the line (a bash
extension; POSIX requires at least one name). The value is the line as the
reader produced it, raw — the edge trim and field splitting are named-target
rules, so `  a  b  ` arrives whole where one named target would answer `a  b`,
and an explicit `read REPLY` is an ordinary name that *is* trimmed. REPLY is an
ordinary shell variable — same trace origin as named targets — not exported by
default. Pinned in `tests/read.rs` (`no_names_assign_reply_the_raw_line`,
`a_flags_only_read_fills_reply`, `an_explicit_reply_name_is_trimmed_like_any_target`,
`reply_stays_out_of_the_child_environment`).

For `read -p WORD`, bash applies **no prompt-escape decoding** to `WORD` — the decoder
serves the four prompt drawers only — and treats it as an **ordinary word**: the normal
pipeline expands it at parse time (parameter, command substitution in both spellings,
arithmetic, the escape-pair fold, `IFS` splitting, glob), and that expansion runs
whether or not anything is drawn, so a `read -p` off a terminal still pays for it (and
for a `$( … )` in it, one fork). fdshell runs the pipeline over the command's **whole
word list** (task #632) and draws the field at the operand's index, which is what bash
draws: when the word splits, the first field is the prompt and the rest of the split
are names, so `v="A B"; read -p $v x` prompts `A` and stores the line in `B` in both
shells. Pinned in `tests/read.rs`
(`the_operand_word_expands_on_a_tty`, `the_operand_slot_takes_the_first_field`,
`the_operand_folds_its_escape_pairs_and_decodes_nothing`,
`the_operand_expands_even_when_nothing_is_drawn`,
`a_nounset_operand_is_reported_and_runs_nothing`,
`a_name_word_expands_to_the_name_it_names`,
`the_fold_of_a_name_word_reaches_the_name_rule`,
`an_fd_variable_source_keeps_its_percent`,
`a_word_that_expands_to_no_fields_is_not_a_name`) and in
`src/intercept/read/tests.rs` (`run_read_draws_the_expanded_operand`,
`run_read_draws_the_first_field_of_a_split_operand`).

`unset [-f] [-v] [-n] [name …]` removes each named shell variable — its value, its
export attribute and the inherited environment row it came from, all three, so the
name leaves `$name`, `${name:-word}` and the child environment together (after
`unset HOME` the bare `cd` reports `HOME not set`). The `%` spelling stays
fdshell's fd form: `unset %name` closes the fd variable (descriptor, fd array,
named task) and `unset %arr[%src]` removes one array entry. An unbound name is
a silent no-op with exit status 0, a bare `unset` does nothing, and
`unset IFS` restores the default split set (space, tab, newline) while the name
itself becomes unbound — it reads empty, and `set -u` reports it (bash). No
operand is validated: `unset 1abc` names a variable no expansion can reach and
exits 0, which is what bash does too.

With **no option letter** the name namespaces follow bash's no-option rule:
**variable first, function second**. A name that is also a function keeps its
function — the variable is what this reaches first — and a name that is not a
variable removes a function of that name, so `f(){ :; }; unset f; f` runs
nothing. A name counts as a variable **while a store holds it**: `IFS` does,
because the shell seeds it at startup, so the first `unset IFS` leaves a function
named `IFS` alone and a second one removes it — bash too. An unbound name stays
the same silent no-op. The rule is pinned in
`tests/unset.rs::a_bare_unset_names_a_variable_first_and_a_function_second`.

The option letters select the namespace and nothing else (task #510): `-f` the
function store, `-v` the variable stores, and `-n` **nothing** — fdshell has no
nameref store, so `-n` is accepted and removes nothing. The precedence is bash's
measured `-f` > `-n` > `-v`. The word boundary is the shared option-word grammar
(`src/optparse.rs`): letters cluster (`-fv`), `--` ends the options and is
consumed, a lone `-` is a name, and the scan stops at the first operand, so
`unset a -f` keeps `-f` as a name. A quoted option word **is** the option —
`unset "-f" x` — because the tokenizer has already removed the quotes, as bash's
`internal_getopt` runs after quote removal; the one residual is the escape pair,
which stays in the word text (`unset \-f x` is a name here, an option in bash —
the tokenizer's escape-fold rule, #632).

Both error paths are **run-time** reports, so the script runs on: a letter
outside `fvn` is bash's pair — `unset: -x: invalid option`, then `unset: usage:
unset [-f] [-v] [-n] [name ...]` — at rc 2, naming the **letter** and not the
cluster (`unset -fx` says `-x`); `-f` with `-v` is `unset: cannot simultaneously
unset a function and a variable` at rc 1. Neither removes anything. Pinned in
`tests/unset.rs` (`each_option_letter_reaches_its_own_namespace`,
`an_invalid_option_is_bashs_pair_and_the_script_continues`,
`the_function_and_variable_options_together_are_a_conflict`,
`the_option_scan_stops_at_the_first_operand`, `a_quoted_option_word_is_the_option`,
`the_fd_arms_are_orthogonal_to_the_option_letters`) and in
`src/parse/detect_keyword/unset/tests.rs`.

`name=(words)` is a **string array** assignment (task #422): each word inside the
parentheses is one element, on its own through the ordinary word pipeline
(substitution, `IFS` splitting, glob), so `a=($(echo 1 2))` has two elements and
`a=("*")` has one. `name+=(words)` appends, `name[idx]=value` writes one element,
`unset name[idx]` takes one element and `unset name` the whole store entry. One
name is one namespace: a plain write to a name the store holds replaces element
0, a scalar answers index 0 (`a=hello; echo "${a[0]}"` is `hello`) and the
**first element write materializes it** there (`a=hello; a[1]=x` is `hello x`), so
the two writers cannot drift. `local name` scopes the store with the string and
the call's return puts the caller's array back. A scalar's
`name+=value` appends (`a=hello; a+=x` is `hellox`) while `a+=(words)` appends
elements. The declaration surfaces `local` and `export` take the scalar
append too (task #776): `export a+=x` appends to the current value, and a
first-touch `local a+=x` starts from nothing, appending onto the frame's
value on a repeat touch and to element 0 when the frame holds an array.
`declare`/`typeset`/`readonly` still reject the append form. The `%`
namespace stays fdshell's fd form (`echo "[%a]"` prints `%a`,
never the array). A redirect word **inside** the parentheses is a parse
error at rc 1 (`a=(1 >f 2)`), where the trailing `a=(1) >f` is the
statement's own redirection and a quoted `'>f'` stays an element; on the
declaration surfaces (`declare -a m=(1 2 >f)`) the redirect stays the
command's and the file is opened instead (task #778). Pinned in
`tests/arrays.rs`.

`getopts` keeps two of these names as ordinary variables (epic #148): `OPTIND`
is seeded to **1** at invocation, reads and writes like any other name (`set`
lists `OPTIND=1`), and `OPTIND=1` restarts the scan for a new parameter set —
the counter and the visible row move together. `OPTARG` is set **only** when an
option-argument was found and is **unbound** otherwise, not empty:
`getopts "ab:c" o` on `set -- -a` answers empty for `${OPTARG+set}` (and
`set -u` reports the read). **Neither name is exported**; an explicit
`export OPTIND` is the only exporter. **Functions share `OPTIND`** with the
calling shell — a plain assignment inside a function leaks out, so save/restore
is the caller's problem, exactly as POSIX says (the `local OPTIND` frame scopes
it). Pinned in `tests/getopts.rs` (`the_startup_optind_is_visible_in_shell`,
`optind_and_optarg_stay_out_of_the_child_environment`,
`optargs_are_set_only_when_an_option_argument_was_found`,
`a_function_shares_optind_with_the_calling_shell`, and
`local_optind_is_restored_when_the_call_returns` for the `local` half).

Three names are **maintained by the shell itself**, because a decorator's init script
exports them: `PWD`, `OLDPWD` and `SHLVL`. All three live in the stores that already own
visible names — one row in the variable store, one in the export table — so an ordinary
assignment reaches them and `envfilter` decides per name what a child gets, exactly as
the `COLUMNS`/`LINES` pair does. The seed runs **once at startup**, before the mode
split, and `cd` refreshes the names after every move. `PWD`'s value is the printed
path — `getcwd`, the same source `pwd` uses — never the cwd's recorded provenance,
which stays the prompt's `\w` source (task #619); the two agree on every path `cd` can
reach, because `cd` never follows a symlink. `OLDPWD`'s value is the **previous** cwd's
printed path, captured before the move: every **successful** `cd` sets it in both rows
(XCU `cd` requires the set once `PWD` is set), a failed one leaves it alone, and it has
**no startup seed** — bash measures the name unset at a clean startup (2026-12-16), so
only a move gives it a value. `SHLVL`'s rule is the startup rule: the
shell parses the row it inherited as a strict base-10 decimal — bash's `010` is 11,
measured — and takes `parsed + 1`, and nothing else ever moves it, so a `$( … )` child
answers the same number and a nested shell process adds one. `unset NAME` takes both
rows at once, so the name reads empty and the child row is gone; after a `cd`, `PWD`
comes back into both stores here, where bash revalues the name without re-exporting it
(measured, pinned divergence — `OLDPWD` measures the same asymmetry). An inherited
`OLDPWD` row is the other divergence: bash blanks the name at startup, fdshell keeps the
row. Pinned in `tests/envvars.rs`
(`the_startup_seed_answers_getcwd_and_one`, `a_cd_rewrites_the_printed_path_and_the_child_row`,
`oldpwd_is_the_previous_cwd_of_every_successful_move`,
`a_provenance_only_move_writes_the_printed_path_too`,
`unset_pwd_leaves_nothing_and_a_cd_brings_it_back`,
`export_pwd_of_a_name_with_no_row_ships_the_seeds_answer`,
`a_nested_shell_adds_one_and_a_command_substitution_does_not`) and
`src/envvars/tests.rs`.

Four more names are **maintained by the shell** and are **not exported** —
`SHELLOPTS`, `BASHOPTS`, `BASH_VERSINFO` and `BASH_VERSION` (tasks #772 and
#810), bash's shell-state names. The two derived ones carry the enabled option
names of fdshell's own table, `:`-joined in the table's order, so `set -o posix`
appends `posix` and `shopt -s nullglob` inserts `nullglob`; the refresh hangs off
the **one door that writes an option bit** (`ShellState::set_option`), which is
every toggle site, so no site can leave a stale copy. `BASH_VERSINFO` is an
array of fdshell's own version split on `.`, and `BASH_VERSION` is the bare
version alone (`0.1.0`), seeded once and never refreshed. The first three are
**readonly** (`SHELLOPTS=x` reports `readonly variable`, `unset SHELLOPTS`
reports `cannot unset: readonly variable`, both at rc 1); `BASH_VERSION` is
**writable**, like bash's — an assignment sticks and `unset` takes the name
away. None is exported by default — a child environment carries nothing, and an
explicit `export SHELLOPTS` (or `export BASH_VERSION`) is the exporter, carrying
the current value with later toggles updating that row; an inherited
`BASH_VERSION` row keeps its export-ness but its value is overwritten by the
seed. Three divergences from bash, all pinned in `POSIX_COMPATIBILITY.md`:
fdshell's **one** option table answers **both** derived names (bash splits it
into a `set` family and a `shopt` family), the array carries **three** fields,
not six, and `BASH_VERSION` is bare, not bash's `(1)-release` string. Pinned in
`tests/shellnames.rs` (`the_startup_rows_carry_the_default_options`,
`set_o_posix_appends_to_shell_opts`, `shopt_nullglob_reaches_both_names`,
`the_set_short_flag_refreshes_the_names`, `shell_opts_is_readonly`,
`the_names_are_not_exported`, `bash_versinfo_is_an_array`,
`bash_version_carries_the_bare_version`,
`bash_version_is_writable_and_unsettable`,
`an_explicit_export_of_bash_version_carries_the_current_value`,
`an_inherited_bash_version_is_overwritten_by_the_seed`,
`a_subshells_toggle_does_not_reach_the_parent`,
`set_lists_the_four_names`) and `src/shellnames/tests.rs`.

The names a decorator reads reach the child through the existing per-name filter:
with no rules `PWD`, `TERM`, `HOME` and the decorator's own namespace
(`STARSHIP_SHELL`, `STARSHIP_SESSION_KEY`) all ship, a `--deny` of one name drops that
row alone, and an allowlist of `STARSHIP_*` keeps only that namespace. The filter is
per **name**, never per value — which is what keeps `TERM=dumb` the **decorator's**
rule rather than the shell's: starship's `get_prompt` checks `TERM == "dumb"`, logs,
prints `Starship disabled due to TERM=dumb > ` and skips rendering (upstream issue
#1588 / PR #1594), so the shell's only part in it is to deliver the value untouched.
Pinned in `tests/envvars.rs` (`every_decorator_name_reaches_the_child`,
`a_denied_name_is_the_only_one_that_goes`,
`an_allowlist_keeps_only_the_namespace_it_names`,
`the_filter_is_per_name_so_term_dumb_arrives_untouched`) beside the name-per-name
precedent `tests/winsize.rs::a_denied_name_stays_out_of_the_child_env`.

### Parameter expansion

| Form | Result |
|---|---|
| `${name}` | the value (empty when unset) |
| `${name:-word}` | `word` when `name` is unset or empty |
| `${name:=word}` | assign `word` to `name` and print it |
| `${name:+word}` | `word` when `name` is set and non-empty |
| `${name:?word}` | fail with `word` as the message |
| `${name-word}` | `word` when `name` is unset; an empty value is a value |
| `${name=word}` | assign `word` to `name` and print it, when `name` is unset |
| `${name+word}` | `word` when `name` is set, empty included |
| `${name?word}` | fail with `word` as the message, when `name` is unset |
| `${name#pat}` / `${name##pat}` | remove the shortest/longest matching prefix |
| `${name%pat}` / `${name%%pat}` | remove the shortest/longest matching suffix |
| `${name/pat/rep}` | replace the first match of `pat` in the value with `rep` |
| `${name//pat/rep}` | replace every match |
| `${name/#pat/rep}` | replace the first match **anchored at the value's start** (bash 5.2+) |
| `${name/%pat/rep}` | replace the first match **anchored at the value's end**; an empty pattern inserts |
| `${name^}` / `${name^^}` | upper-case the first byte's / every byte's ASCII case |
| `${name,}` / `${name,,}` | lower-case the first byte's / every byte's ASCII case |
| `${name~}` / `${name~~}` | toggle the first byte's / every byte's ASCII case |
| `${name@U}` / `${name@u}` / `${name@L}` | upper every byte's / upper the first byte's / lower every byte's case — the case family's aliases |
| `${name@Q}` / `${name@K}` / `${name@k}` | the value quoted for reuse: `'…'`, `$'…'` for control and non-printable high bytes |
| `${name@E}` | the value's backslash escapes expanded (the `printf %b` family, plus `\u`/`\U` UTF-8 and `\cX`) |
| `${name@a}` | the attribute flags: `a` array, `x` exported or inherited, `i` the registered `RANDOM` |
| `${name@A}` | the assignment form: `name=value`, `declare -flags name=value`, the array's element 0 |
| `${name:offset}` / `${name:offset:length}` | slice the value's bytes; each operand is an arithmetic expression |
| `${#name}` | length of the value; a positional or special name answers its parameter |
| `${!name}` | the value of the parameter `name`'s value names — both through the parameter layer |
| `${name[idx]}` | the element of a string array (a mere scalar answers index 0) |
| `${name[-idx]}` | the element `idx` from the end; a mere scalar answers nothing |
| `${name[@]}` / `${name[*]}` | the elements as separate words / joined with the first `IFS` byte |
| `${name[@]:o}` / `${name[@]:o:l}` | the **element list** sliced; `${name[idx]:o:l}` slices that element's **bytes** |
| `${name[@]:=word}` / `${name[idx]:=word}` | assign `word` to the **whole list** / that one **element** when the shape has no value |
| `${#name[@]}` / `${#name[idx]}` | the element count / the length of one element |
| `${!name[@]}` / `${!name[*]}` | the array's indices, in the order the elements are answered |
| `PIPESTATUS` | the last pipeline's statuses, one per stage — its rules are in "Pipelines and lists" below |

The array reads obey the same two join rules as the positional ones (LESSONS:
"$@ has two join rules, selected by the trigger byte's quote bit") — a fully
quoted `[@]` keeps every element a field of its own, a fully quoted `[*]` joins
them into one, and an embedded arm agrees with the whole-word one; the empty
array keeps the positional contract of task #219 (`"${a[@]}"` yields no field at
all, `"${a[*]}"` one empty field). `[@]`/`[*]` never bail under `set -u` (an
unset name gives nothing), an unresolved `[idx]` does. An **operator** on an
array-shaped name goes through `src/substitute/array_fields/op.rs`, which reads
the shape: `[@]`/`[*]` slice the element list, `[idx]` slices that element's
bytes, and the word-carrying arms take the element list as their value — so
`${a[1]-z}` is `2`, `${a[5]-z}` is `z` and `${a[@]:1:1}` is the second element.
`:=`/`=` is the family's only **writer**, and it takes the shape's *slot*:
`${a[5]:=z}` writes element 5, and `${a[@]:=z}` on an empty list writes the whole
list. Three cells of that arm diverge, all pinned: bash refuses to **write** a
**list** shape whose join is empty (`a=(); ${a[@]:=z}` is `a[@]: bad array
subscript` at rc 1, no field, no write), refuses an **out-of-range-negative**
subscript outright (`a=(1 2); ${a[-3]:=z}` is `a[-3]: bad array subscript` at rc
1, no write), and an array `:=` made inside a plain-launch child's own expansion
does not reach the parent, because task #153's report channel replays a write
through `set_var`, a **scalar** store.

The writer also refuses a **parameter name** — the scalar writer's own rule, on
the shape's name for both shapes: `${?[@]:=x}` is `?: cannot assign in this way`
at rc 1 where bash says `bad substitution` at the same rc 1 (an rc-identical
wording divergence of the #706/#172 class), and the bail leaves no element
behind (task #764). A registered `RANDOM` is excluded — bash's identifier rule
accepts `${RANDOM[@]}`, its draw answers the read and wins the write's value
check at rc 0 — and the **read** faces of these names keep the store answer, the
`${#name}`/`${:1}`/`${^x}` keep-and-pin family, where bash refuses every
subscripted special or digit name on both faces; the non-identifier name
(`${a b[@]}`) likewise answers and stores where bash says `bad substitution`
(the #706 edge's write-face sibling). The pattern, case and substitution
families stay on the parameter lookup, which does not consult the store, so
`${a[@]#1}` answers nothing (bash ` 2`). Pinned in `tests/arrays.rs`
(`the_assign_arm_writes_the_shapes_slot`,
`the_special_names_keep_the_store_answer_and_refuse_the_slot`,
`pinned_as_measured`).

The **`${#name}`** arm resolves a **positional** and the **special parameters**
through the parameter layer (task #259, bash parity) and an **array shape**
through the element list (task #532); every other name reaches the store only if
it is an **identifier** (task #706):

- `${#1}`, `${#01}`, `${#2}` are the length of the positional's **value**, while
  `${#*}`, `${#@}` and `${#}` are the positional **count** (`$#`) — bash measures
  the star forms as `$#`, never as the join length. `${#0}`, `${#-}`, `${#?}`,
  `${#$}` and `${##}` are the length of the rendered special value: the program
  name, the option flags, the last status, the pid and the count. `${#!}`
  measures the last background pid and answers `0` with no job — under `set -u`
  too (task #742, the length arm is nounset-exempt for `!`). Under `set -u`
  a bound parameter answers at rc 0 and an **out-of-range** index bails naming
  the index, as bash does. A parameter name is answered by the parameter alone,
  so an inherited environment variable named `1` cannot leak in (LESSONS: "A
  positional parameter is a parameter, not a variable name"). `${#$}` measures a
  pid, so its pin is a property: the number is the byte length of `${$}`.
- A closed name that is **neither a parameter name nor an identifier** bails
  `{name}: invalid variable name` at rc 1 (task #706): `${# }`, `${#a b}`,
  `${#x:-y}`, `${#v#a}` and `${#v$(printf x)}` are bodies the scanner reads whole,
  and bash rejects each of them at rc 1 (`bad substitution`) — the rc matches, the
  wording is the remaining divergence. Under `set -u` the same rows bail at rc 1
  with the same message: the guard outranks the nounset bail, so every row names
  its bytes and the nameless ` : unbound variable` exception is gone. One edge
  stays open: an **array shape** over an invalid base name (`${#a b[@]}`,
  `${#a b[*]}`) answers `0` at rc 0 because the array arm runs before the guard,
  where bash bails at rc 1.
- `${#RANDOM}` measures the **drawn** number (task #659): a name the parameter
  gate claims answers the parameter layer on every arm, and the length of a draw
  is a number of its own digits.
- A digit run too large for `usize` (`${#99999999999999999999}`) keeps the
  shared `TooLarge` bail — rc 1 where bash is rc 0 — the **accepted divergence**
  the value arm already carries, chosen over a per-path parse so one index map
  stays honest.
- On an **array-shaped** name the arm demands a real array (task #532): a mere
  scalar bails under `set -u` — `${#q[@]}` names `q`, `${#a[0]}` names the whole
  subscript — while a real array answers `0` for an out-of-range element, where
  the expansion arm of the same subscript bails.

`${#}` — the empty name — is the count, and it stays rc 0 under `set -u`: the
guard runs before the nounset bail, so an `UnboundVariable` with no name never
appears (STYLE §4.7); with no positionals that count is `0`.

Pinned in `tests/unset_expand.rs`
(`special_parameter_lengths_answer_the_parameter`,
`an_invalid_length_name_bails_where_bash_rejects_it`,
`an_invalid_length_name_bails_under_nounset`,
`empty_length_name_is_zero_under_nounset`) and in `tests/positional.rs`
(`braced_positional_nounset_bails_and_specials_stay_bound`), with `tests/random.rs`
(`the_length_arm_answers_the_stored_value`) holding the store row, and at helper
level in `src/substitute/tests.rs`
(`the_length_arm_answers_the_parameter_layer_for_special_names`,
`the_length_arm_answers_the_count_for_the_empty_name`,
`the_length_arm_bails_on_an_out_of_range_positional_under_nounset`,
`the_length_arm_keeps_random_on_the_store`,
`the_length_arm_overflow_index_keeps_the_too_large_bail`,
`the_length_arm_rejects_a_name_that_is_not_an_identifier`).

The eight word-carrying forms — the four colon forms and their bare spellings
`-` `+` `=` `?` — are one set of arms, and the spelling decides a single thing:
whether an empty value counts as unset (the colon forms say yes, the bare forms
say no — `v=; echo "${v+x}"` prints `x`, `"${v:+x}"` prints nothing) and with it
the arm's default message, `parameter not set` for `${name?}` against `parameter
null or not set` for `${name:?}`. The `word` of these forms is a **word**: it goes through the ordinary
word pipeline before the arm uses it — tilde, `$name`, `$(…)`, `$((…))`,
backticks, escape folding, quote removal — so `"${u:=$(echo hi)}"` prints `hi`,
`"${u:=$v}"` prints the value, and `${u:=a\ b}` folds the escape. The word's own
quote bits govern its own expansion, and the whole `${…}` result then follows the
outer reference's quote bit for field splitting and globbing: an unquoted
`${u:="a b"}` splits into two fields and `${u:="*"}` globs, while the quoted
reference keeps one word. `:=` stores the expanded scalar (space-joining `$@`,
first-`IFS` joining `$*`); `:?` expands its message word **unquoted** even inside
a quoted reference, so `"${u:?~}"` reports `$HOME` and `"${u:?a\ b}"` reports
`a b`, and its message space-joins whatever the `IFS` is. A word written as an
empty quote pair is a word that is present and empty, so the unquoted `${u:?""}`
reports the empty message. The body scanner (task #174) keeps nested `${…}`,
`$( … )` and backtick spans, escape pairs and mask-quoted bytes whole, and the
tokenizer keeps an unquoted `${ … }` region whole too (task #707), so an
unquoted space inside the braces is word content and `${v:1 :2}` slices. The
byte scanner keeps an unquoted `${ … }` region whole too (task #777), so a
`;`, `&`, `|` or newline written inside it does not split the statement one
layer before the tokenizer runs. One gap stays: an unterminated region prints
verbatim at rc 0 where bash bails at rc 2. The **quoted** `"${u:?""}"` keeps the default message, because the parser
strips the empty pair without recording the span (task #571) that would tell it
apart from `${u:?}`; the same loss affects a quoted message written `~""`, while
every other spelling matches bash. An operator byte at **index 0** opens
nothing, so `${:-y}` reads as the degenerate name `:` with the **bare** arm and
the word (`[y]` at rc 0, `${:+y}` empty, `${:=y}` writing the name `:`) while
`${:?y}` bails at rc 1 on fdshell's wording, where bash rejects all four (`bad
substitution`, rc 1) — an **accepted divergence** of the same shape as `${^x}`
and `${:1}`. Pinned in `tests/unset_expand.rs` and `tests/colon.rs`
(`the_colon_at_index_zero_opens_no_arm`), and at helper level in
`src/substitute/tests.rs` (`pattern_operator_scan_is_positional`).

The four **pattern operators** (`#`/`##`/`%`/`%%`, task #174) route their word
through the same word pipeline when it carries an expansion trigger, and the
matcher then reads the **pipeline's output mask**: an expansion's `*` stays a
metacharacter (`p='a*'; ${v#$p}` strips, `"${v#"$p"}"` does not), the `$`-arms
fire (parameter, command — both spellings — and arithmetic), and the pipeline
runs with the pattern surface's policy: `~` stays literal, `%fd` stays off,
escape pairs survive the pipeline for the matcher to consume (`[a\]]` matches an
`a`), and `$@`/`$*` keep the ordinary arg join (`set -- a b; v='a b'; ${v#$@}`
strips the whole value; bash joins `$@` on spaces whatever `IFS` is while
fdshell joins it on `IFS` — a named divergence). A word **without** a trigger
byte takes the no-trigger identity path, so its own mask slice decides quoting
and the byte-level quote rule stays an accepted divergence (bash removes the
enclosing quotes before matching). No field splitting, no pathname expansion, no
`FNM_PERIOD` dot rule; `set -f` does not affect the match. The name part before
the operator is **not** expanded — bash rejects a name carrying an expansion
(`bad substitution`, rc 1) while fdshell answers the store at rc 0, pinned as a
measured divergence. Pinned in `tests/pattern.rs`
(`pattern_word_expansion_matrix`, `the_matcher_sees_the_output_mask`,
`pattern_word_policies`, `pattern_family_join_rows`,
`name_arms_with_nested_regions_are_measured_divergences`).

An **indirect** reference `${!name}` goes through the same shared lookup, so it
follows its operator family's `set -u` policy unchanged and its nounset message
names the whole body (`!v: unbound variable`) — LESSONS: "The nounset rule is
operator-family-dependent, the indirect rule is not". **Both sides resolve
through the parameter layer** (task #260, measured against bash 5.3.20 on this
host, 2026-12-11): the name may be a parameter and the target is whatever its
value names, so `set -- a b c; ${!#}` is the argc indirection (`[c]`), `${!?}` is
`$?`'s target (`[sh]`), `set -- a b c; v=1; ${!v}` is positional 1 (`[a]`), and
`n=RANDOM; ${!n}` answers the draw.

- A **name** that is a parameter resolves as one: `${!#}` is `$#`'s value used as
  an index (`set -- a b c` → `[c]`, and with no positional the target is `$0`,
  `[sh]`), and `${!?}` is `$?`'s target. An out-of-range positional name is an
  **unset parameter**: empty at rc 0, and under `set -u` the bail names the whole
  body (`!1: unbound variable`), as bash does. A name bound to the empty string
  names no target at all — `: invalid variable name`, rc 1, in both shells.
- A **target** is validated on every face: it must be claimed by the parameter
  gate (a digit run, `#?$@*-`, a registered `RANDOM`) or be a valid variable
  name, and anything else bails bash's `{target}: invalid variable name` at rc
  1. `p="a b"` therefore reports on the read face (`${!p}`, `${!p:-z}`) and on
  the write face (`r=${!p:=q}`, and its bare spelling `=`), and no variable
  named `a b` is ever made. `p="-"` resolves through `$-`, so the expansion is
  fdshell's own flag string — empty by default (divergence D2) — where bash
  prints `[hBc]`; `p="@"` and `p="-"` keep rc 1 on the write face with
  fdshell's wording, where bash answers `[hBc]` and `@: invalid variable name`.
  `v=@; "${!v}"` answers **one joined word** where bash field-splits the target
  `@` into three fields — the join edge, kept. A target that is a valid variable
  name but unset expands to empty, as before.
- `${!}` is the **last background pid**, empty with none, at rc 0 — bash parity
  (task #260), the same value `$!` reports; the pinned literal retires. Under
  `set -u` with no job it bails `!: unbound variable` at rc 1 (bash rc 127 in
  `-c`, 1 in script mode), as does the bare `$!`; with a job both answer the
  pid (task #784). `${}` keeps its literal (LESSONS: "A new bail must not steal
  an accepted literal divergence"). Pinned in `tests/unset_expand.rs`
  (`empty_indirect_name_is_the_last_bg_pid`, `nounset_bang_spellings_bail_without_a_job`).
- The degenerate name `!` with an operator is the **parameter `$!`** itself
  (task #742, bash parity): with a background job `${!:-z}`, `${!-q}`,
  `${!=z}` and `${!:=z}` answer the pid (the value wins, no write),
  `${!+z}`/`${!:+z}` answer their word and `${#!}` measures the pid; without
  one `!` is unset — `${!:-z}` takes the word, `${!+z}` prints nothing, and
  the assign spellings bail bash's `$!: cannot assign in this way` at rc 1
  instead of storing a variable named `!`. The pattern and case families bail
  `!: unbound variable` under `set -u` (bash's wording; the rc-1-vs-127 `-c`
  class is the established #172 family), and the suffix family now includes
  `${!%a}`/`${!%%a}` (the pid with a job, empty without, the same nounset
  bail) alongside the case family (task #784). Pinned in `tests/unset_expand.rs`
  (`degenerate_name_is_the_parameter_with_a_background_job`,
  `empty_indirect_name_with_a_pattern_operator_rows`) and
  `src/substitute/tests.rs` (`degenerate_name_is_the_parameter_itself`).
- A `#` or `?` at index 1 **behind a leading `!`** is the indirect name's own
  byte, not an operator (task #260): bash reads `${!#}` as the argc
  indirection, `${!?}` as `$?`'s target and `${!##a}` as `${!#}` plus the **short**
  `#` arm (`set -- p q; ${!##a}` → `[q]`, `set -- ax ay` → `[y]`, and with no
  positional the target is `$0`). The word-carrying bytes (`:` `-` `+` `=`) at
  index 1 keep opening with the name `!`, which resolves as the parameter `$!`
  (task #742) — and so does `%`, the suffix arm on the parameter `!` itself
  (task #784).
- **Accepted divergence, kept as measured** (bash 5.3.20, 2026-12-11):
  `${!#a}` bails at rc 1 with a message naming the swallowed body (`#a: …`) —
  under `set -u` too — where bash rejects it as `bad substitution` at rc 1
  (the rc agrees; the wording is the #172 class). The `%`/`%%` spellings are
  parity now, as are the doubled spellings, and task #173 owns `${#!v}`.
  Pinned in `tests/unset_expand.rs`
  (`empty_indirect_name_with_a_pattern_operator_rows`).
- `${!!}` bails at rc 1 with `!: invalid indirect expansion`, on the bare,
  colon, assign and attribute faces, with or without a background job — bash
  rejects it as `bad substitution` at rc 1, so the rc agrees and the wording
  is the #172 class (task #784). Pinned in `tests/unset_expand.rs`
  (`double_bang_indirect_bails`).
- A target bound to the empty string is a **value**, not unset: `set -u; x=;
  v=x; "${!v#q}"` prints `[]` at rc 0 in both shells, as does the plain
  `"${!v}"` arm, and the control `x=ab; v=x; "${!v#q}"` prints `[ab]`. The
  nounset bail fires only on an **unbound** target (`set -u; v=x; "${!v#q}"`
  → `!v: unbound variable` at rc 1 here, where bash `-c` exits 127 and its
  script mode exits 1 — LESSONS: "Bash's `-c` mode exits 127 on an
  unbound-variable expansion error; script mode exits 1"). The bare `+` corner
  is parity too:
  `x=; v=x; "${!v+q}"` prints `[q]` with and without `set -u`, `"${!v:+q}"`
  prints nothing, and a non-empty target prints `[q]` for both spellings — the
  spelling rule (`op.null_counts_as_unset()`) acts on the indirect **value**, so
  the empty target's `Some("")` counts as set for the bare form exactly as bash
  does. Pinned in `tests/pattern.rs`
  (`empty_indirect_target_value_is_a_value_under_nounset`),
  `tests/unset_expand.rs` (`indirect_bare_plus_counts_an_empty_target_as_set`)
  and at helper level in `src/substitute/tests.rs`
  (`nounset_indirect_empty_target_value_is_a_value`).
- **Accepted divergence, kept as measured** (bash 5.3.20, 2026-12-11): `${!$}`.
  `$` renders the pid, so the target is an out-of-range positional and the
  expansion is empty at rc 0, where bash rejects the form (`bad substitution`,
  rc 1). Pinned in `tests/unset_expand.rs`
  (`indirect_name_and_target_resolve_through_the_parameter_layer`).

The indirect pins live in `tests/unset_expand.rs`
(`indirect_name_and_target_resolve_through_the_parameter_layer`,
`indirect_target_naming_a_parameter_resolves`,
`indirect_target_that_is_not_a_name_errors`,
`indirect_target_that_is_the_dash_name_is_empty`,
`indirect_target_that_is_not_a_name_with_a_word`,
`indirect_target_that_is_not_a_name_on_the_write_face`,
`indirect_colon_unresolvable_reference_errors`,
`indirect_name_bound_to_empty_errors`) and at helper level in
`src/substitute/tests.rs`
(`indirect_name_and_target_resolve_through_the_parameter_layer`,
`colon_assign_writes_a_target_that_is_not_a_name`,
`colon_arms_bail_on_an_unresolvable_indirect_reference`,
`scan_keeps_the_indirect_name_bytes_behind_a_bang`).

The six **case-modification operators** (`^` `^^` `,` `,,` `~` `~~`, bash 4.0;
task #703) flip the value's **bytes**' ASCII case — `^`/`^^` upper, `,`/`,,`
lower, `~`/`~~` toggle — the single spelling acting on one byte and the doubled
one on every byte; every non-letter byte passes through unchanged, so the flip is
bytes not characters (`x=aBé; ${x^^}` answers `ABé`, where bash flips the
character to `ABÉ`, the substring arm's accepted precedent). Each carries the
optional bash 5.2 **pattern argument**: a present pattern is matched against each
candidate byte with the pattern family's matcher and only the matching bytes are
converted, while an omitted pattern is `?`, which matches every byte — so the
patternless spelling is the same code path. The pattern word runs the word
pipeline with the pattern surface's policy and the matcher reads its output mask,
so the byte-level quote rule is the pattern family's: an enclosing quote makes a
metacharacter argument literal. The name goes through the shared nounset-checked
lookup, so positionals work by name (`set -- Ab; ${1^}` answers `Ab`) and an unset
name answers empty at rc 0, bailing under `set -u` like the pattern family. A
name with an operator on it does not consult the array store, so the array rows
(`a=(Ab Cd); ${a[0]^}`, `${a[@]^}`) answer empty where bash has the element, the
same shape as the pinned `${a[1]-z}`; and an operator byte at index 0 opens
nothing, so `${^x}` reads as the name `^x` (empty at rc 0) where bash rejects it
(`bad substitution`, rc 1). `@`/`*` reach the arm as one joined scalar: the
doubled spellings match bash and the single ones flip only the joined value's
first byte where bash flips each element's. Pinned in `tests/case_modify.rs` and
at helper level in `src/substitute/param_op/case/tests.rs`.

The **transform family** (`@Q` `@K` `@k` `@E` `@a` `@A`, bash 5.3; task #718)
rewrites the value itself: `@U`/`@u`/`@L` are the case family's aliases (measured
equal to `^^`/`^`/`,,`, including on non-letters), so they take the case arm's own
code; `@Q`/`@K`/`@k` always quote the value — `'…'` when every byte is printable,
`$'…'` with the measured escape set (`\a\b\t\n\v\f\r\E`, `\\`, `\'`, else 3-digit
octal) when a control byte or a non-printable high byte is present, and a valid
printable UTF-8 sequence passes through literal (the host's `iswprint` rule,
measured; the unassigned gaps stay literal here, a pinned divergence); `@E`
expands the value's backslash escapes — the `printf %b` family plus `\cX`, `\u`
and `\U` UTF-8, an escape answering NUL truncating the rest, unknown escapes kept;
`@a`/`@A` read the stores, not the value lookup — `a` for the array store, `x`
for the export attribute or the inherited `environ`, `i` for the registered
`RANDOM`, flags joined alphabetically, `@A` answering `name=value` with the value
quoted and an array's element 0 as its value. The name goes through the shared
nounset-checked lookup for the value rows, so positionals work by name and an
unbound name bails `nope: unbound variable` at rc 1 under `set -u` — the message
names the parameter, not the whole body (before the fix it named `nope@Q`). The
attribute rows' boundness is the store test: parameter names are bound and
attribute-less (empty), an unbound name bails under `set -u`, and `!name`
resolves its target first. Pinned in `tests/transform.rs` and at helper level in
`src/substitute/param_op/transform/tests.rs`.

Kept divergences, bash 5.3.20 (2026-12-16): `@P` prompt-expands in bash (`\n`→NL,
`\t`→time, `\d`→date, `\H`→host, `\w`→cwd) where fdshell answers empty at rc 0 —
the `repl/prompt` seam (tasks #617-#619); `${name@}`, `${name@<unknown byte>}`
and `${@Q}` are bash's `bad substitution` at rc 1 where fdshell answers empty at
rc 0 (the #706 convention — a byte outside the table keeps its name reading);
a trailing byte after the operator is the family's ignored word (`${x@QQ}`
answers `'abc'`) where bash rejects the spelling; the array subscript shapes
(`${a[idx]@T}`, `${a[@]@T}`, `${a[*]@T}`) answer empty where bash transforms
element 0, the joined list (`AB CD`) and enumerates (`0 "ab" 1 "cd"`, `a a`) —
the pattern and case family's residual; `SECONDS` is an integer variable in bash
(`i` / `declare -i SECONDS='0'`) where fdshell has no `SECONDS`; `declare -i`
for plain names is #732's documented seam — the letter is recognized and carries
no semantics.

The two **substitution forms** `${name/pat/rep}` / `${name//pat/rep}` (XCU 2.6.2,
task #289) replace the first — or, for the doubled spelling, every — match of a
glob pattern in the value. The match rule is bash's: **leftmost start, then the
longest match**, so `${v/a*/X}` on `abc` answers `X` and `${v/*b/X}` answers
`Xc`; the matcher is the pattern family's, with the same `dotglob` (no `FNM_PERIOD`
rule, `set -f` does not affect it). A body with no second `/` deletes the match,
and an empty pattern matches nothing, so `${v/}` leaves the value whole. The two
sides are **words**, and not the same word: the pattern side takes the pattern
family's surface (`~` and `%fd` off, escape pairs kept), the replacement side the
value surface (every arm fires, escapes fold), so `${v/a/~}` expands `$HOME`
while `${v/~hbc/X}` keeps the value. The separator between them is found by the
body scanner's region rules — a `/` inside a `$(`…`)`, a backtick span, a nested
`${`…`}` or an escape pair is data — while the pattern bytes keep the byte-level
quote rule, so an enclosing quote makes a metacharacter literal (the pattern
family's pinned divergence). In the **expanded** replacement every unquoted
`&` byte is the matched text (bash's `patsub_replacement`), and a `&` that came
from an unquoted variable counts too; an escaped `\&` or a quote region opened
inside the braces makes its `&` literal — the replacement side carries the
**effective** mask (the region-start rule applied to the raw mask), so an
enclosing quote does not inhibit while an inner `'&'`/`"&"` region does
(task #745). The replacement's
own bytes carry the expansion's provenance, so `IFS=,; printf "[%s]" x${v//q/a,b}y`
answers `[xa][by]` and the quoted reference `[xa,by]`. The anchored forms
`/#pat/rep` and `/%pat/rep` (bash 5.2+, task #746) replace the first match
**anchored at the value's start** (`#`) or **end** (`%`) — `v=abc; ${v/#a/X}`
answers `Xbc` and `${v/%c/X}` answers `abX` — and an **empty** pattern inserts at
the anchor (`${v/#/X}` → `Xabc`, `${v/%/X}` → `abcX`, with `&` splicing as the
empty match), a rule the unanchored family does not have. The anchor byte is
syntax behind a **single** `/` and only where it is unquoted: `//` never anchors
(`${v//%c/X}` keeps `%c` as pattern bytes), the anchor is one byte
(`${v/##a/X}` has pattern `#a`), and a quote region that opened inside the braces
keeps it word data (`${v/'#a'/X}`, `${v/\#a/X}` → `abc`) while an enclosing
`"${…}"` reads unquoted. `${@/p/P}` still reaches the arm as one joined scalar,
a pinned divergence. Pinned in `tests/pattern_subst.rs` and at helper level in
`src/substitute/param_op/subst/tests.rs` and
`src/substitute/param_op/subst/anchor/tests.rs`; LESSONS: "A pass that reads an
escape must run before the surface that folds it".

The **substring forms** `${name:offset}` / `${name:offset:length}` (POSIX XCU
2.6.2, task #175) slice the value's **bytes**, and each operand is an arithmetic
expression with bash's model: `$()`, `$(( ))`, `${}` and variable references
fire inside it, and a non-integer variable value answers `0`. The scan's colon
arms own only a colon followed by one of the four arm bytes; a colon followed by
anything else is the substring marker, one byte wide, and the **next** `:` in
the body is the offset/length separator — which is why `var="${var::-1}"` trims
the last byte (empty offset, length `-1`). An empty operand text answers `0` —
the empty side *is* the zero rule — while a present-but-empty length slices
nothing and no second colon means the whole tail. A negative offset counts from
the end and a negative length trims the end; a computed end before the start
bails at rc 1 (bash's `substring expression < 0`, fdshell's own wording), while
a computed length of exactly `0` is not an error and a start off either end of
the value answers the empty result at rc 0. Kept divergences, bash 5.3.20
(2026-12-08): bytes not characters (`é` is two bytes); a quote byte is
arithmetic syntax in bash but is stripped by the tokenizer before the arm sees
it; backticks do not splice into arithmetic here; the name's slice is the
lookup's answer, and that lookup ignores the array store (element slices are
bash-only) and reaches positionals only by plain name; a marker with nothing
behind it (`${v:}`) and an operator at index 0 (`${:1}`) read as names, where
bash rejects both (`bad substitution`, rc 1). Unquoted whitespace inside the
braces is word content (task #707), so `${v:1 :2}` slices as `[bc]`. Pinned in
`tests/substring.rs` and at
helper level in `src/substitute/param_op/substring/tests.rs`; LESSONS: "The
first `:` of a braced body is the marker; the next `:` is the offset/length
separator (task #175)".

The two assignment arms **write**, and for a launched command the write is made by the
forked child that expands its words — so it is reported back to the parent over the
last-argument (`$_`) channel and committed there before the next command runs (task
#153, LESSONS: "A forked child's expansion write must be reported back before the next
command"). Hence `printf "%s" "${x:=d}"; printf "[%s]" "$x"` prints `d[d]`, and the `:`
idiom — `:` is a parent-side intercept, so its words are expanded in the parent and its
write needs no channel — answers `[d]` for `: "${x:=d}"; printf "[%s]" "$x"`. Expansion
stays left-to-right, so a word before the arm still sees the old value
(`echo "[${x-unset}]" "${x:=d}"` is `[unset] d`). A write made inside a subshell stays
inside it, exactly as bash keeps it: pipelines, `$( … )`, backticks and background jobs
are the guard rows. Pinned in `tests/test.rs`
(`an_assignment_arm_persists_to_the_next_command`,
`an_assignment_arm_does_not_persist_out_of_a_subshell_or_a_pipeline`,
`an_assignment_arm_is_visible_to_a_trap`) and `tests/colon.rs`
(`the_colon_idiom_persists_its_assignment`, `a_word_before_the_colon_assignment_sees_the_old_value`,
`colon_sets_last_arg_from_the_expanded_word`).

The positional and special parameters are also available: `$1`, `$2`, … are
the arguments, `$#` the argument count, `$0` the program name, `$?` the last
status, `$$` the shell pid, `$!` the last background pid, and `$RANDOM` the next
pseudo-random number — the first multi-byte name the parameter layer claims, so the
braced and bare arms agree and `set -u` never reports it (its rules are in
*Variables*). Every arm that reaches the parameter layer sees the draw
(`${RANDOM:-word}`, `${RANDOM:+word}`, `${RANDOM#pat}`, `${!n}` with `n=RANDOM` —
task #260, and `${#RANDOM}` and `$((RANDOM))` — task #659, which routes the shared
lookup through that layer).
`"$@"` expands to
the arguments as separate words; `"$*"` joins them with the first `IFS` byte.

An **unbraced** positional is **one digit**: POSIX and bash read `$1`..`$9` and
nothing else, so `$10` is `${1}0` and `$01` is `${0}1`, and the bytes after the
first digit are literals — the same way `$1a` is `$1` plus `a`. With
`set -- a b c d e f g h i j k` both shells answer `[a0]` for `"$10"` (task #762
closed this divergence: fdshell used to answer `[j]`), and `"$01"` is the
program name plus `1` in both (`[sh1]` here, `[bash1]` there — the `$0`
divergence). Bash's way to the tenth is the braced form, and there the two
shells have always agreed: `${10}` is `[j]` in both, `${01}` the first parameter.
An index past `$#` reads as an unset parameter, so under `set -u` an unset one
bails naming the **single** digit — `set -- a b c; echo "[$10]"` is `[a0]` at rc
0 in both, where `set --; echo "[$10]"` reports `1: unbound variable` at rc 1
(bash's message carries a `$` prefix and its `-c` mode exits 127: the two
long-standing report divergences). Pinned in
`src/substitute/tests.rs` (`dollar_multi_digit_is_one_digit_plus_a_literal`,
`dollar_multi_digit_in_text_is_one_digit_plus_literals`,
`braced_digit_name_is_the_positional`) and `tests/positional.rs`
(`unbraced_multi_digit_is_one_digit_plus_literals`,
`braced_positionals_and_specials_are_parameters`,
`nounset_out_of_range_positional_bails`,
`braced_positional_nounset_bails_and_specials_stay_bound`,
`positional_digit_run_ends_at_a_name_byte`).

A **bare** name — `$v`, `$1`, `%fd` — ends at the closing quote of the quote
region that holds the trigger byte, as it does in bash: `"$v"bc` is `v` plus the
literal `bc`, `"$v""b"` is `v` plus `b` (the second `"` opens a new region),
`"$1""2"` is `$1` plus `2`, and `"$v"'x'y` is the value of `v` plus `x` plus `y`.
Inside one region the name stays greedy (`"x$vbc"` is the value of `vbc`); the
`$1` in the list above is the **one-digit** positional of the rule before this
one, not a name run. A braced reference written **inside** one region is
unaffected — `${name}` ends at its `}`; a region that ends at the `$` leaves no
braced reference either, so `"$"{v}` prints `${v}` (bash parity).

The cap covers **every** `$` arm, special parameters included: a `$` whose own
region ends at the `$` starts no reference, so the `$` is a literal byte —
`"$"?` prints `$?`, `"$"#` prints `$#`, `"$"@` prints `$@`, `"$"!` prints `$!`,
`"$"$` prints `$$`, `"$"-$` prints `$-$`, and `x"$""$"` prints `x$$`; bash
prints each of them the same way
(`tests/quotes.rs::special_parameter_arms_obey_the_region_cap`).

The digit arm obeys the **same** cap — there it only decides whether the arm
fires, since the arm takes one digit anyway — so a region that ends right after
the `$` leaves no digit: the arm consumes nothing, the `$` is a literal byte,
and the text after it is literal text. That is the reading of the `$"…"`
spelling, an **accepted divergence** from bash, which treats it as a locale
translation and expands inside the span (the other spelling, `$'…'`, decodes —
bash's ANSI-C quoting, task #156):

```shell
printf "%s" $'v'     # v      (bash parity)
printf "%s" $"v"     # $v     (bash v)
printf "%s" $"1"     # $1     (bash 1, positional 1)
printf "%s" $"12"    # $12    (bash 12)
printf "%s" "$"12    # $12    (bash prints $12 too: parity)
```

Because nothing there is a parameter reference, `set -u` has nothing to report
and the status stays 0.

### Command substitution

`$(cmd)` and `` `cmd` `` run `cmd` and substitute its output:

```shell
files=$(ls)
echo "there are $(echo "$files" | wc -l) entries"
```

A `$( … )` region is **one word**, at every level of the scanner, so whitespace
inside it is body text and never breaks the word: a body that starts with a
space is an ordinary command word and an ordinary assignment value.

```shell
$( echo true )       # runs `true` (word 0), not a parse error
$( echo echo ) hi    # hi
x=$( echo a )$( echo b )   # x is `ab`
```

Word 0 is where an expansion can **vanish**: `$(true)`, `` `false` ``, `$unset` and
`"$@"` with no positionals produce no word at all, so bash's command name is
*omitted* — nothing runs, a redirection written on the same command still applies,
and the status is the last substitution's (`$(false) >f` exits **1**, `$(true) >f`
exits 0). A *quoted* expansion that comes out empty (`"$(true)"`) is a word, so it
is the empty name and a lookup. The whole rule is under
[Redirection](#redirection) (POSIX #2.9.1, task #426).

A word that carries a substitution region is never the `name(` definer of a
function definition — the shapes bash writes as definitions carry no region. An
unterminated region (`$( echo true`) is reported as `unexpected end of input`
with the caret, rc 1.

The region expands in every word position the shell expands: a command name
(word 0) — see [The command word (word 0)](#the-command-word-word-0) — an
argument, an assignment value, a `for` list (see [For-list
words](#for-list-words)), a here-string word, a **redirection target**
(`echo hi > $(echo f)` writes the file `f`, see
[Redirection](#redirection)), and `cd`'s operand (`d=sub; cd $d` moves the
base, see [Word splitting and pathname
expansion](#word-splitting-and-pathname-expansion)). The here-document
**delimiter** word is the exception — it is quote-removal only, so
`cat <<$(echo EOF)` delimits on the literal `$(echo EOF)`.

A completed substitution also **updates `$?`**, the moment it completes, left to
right inside the word and in both spellings — and POSIX #2.9.1 finishes the rule for
a statement that runs no command of its own: it completes with the status of the
**last substitution performed**, and with **0** when none ran (task #533).

```shell
x=$(false); echo rc=$?             # rc=1; with $(true) it is rc=0
echo "inner $(false) then $?"      # inner  then 1
echo "$? $(false)"                 # 0  — the read happened before the region
x=1; echo rc=$?                    # rc=0 — no region ran
if x=$(false); then :; fi          # the status is 1: `&&`, `||` and `set -e` see it
```

A statement whose own command (or builtin) runs takes *that* command's status
instead: `f(){ local x=$(false); }; f` leaves 0, as bash does.

### The command word (word 0)

Word 0 is an expansion surface like any other word: the shared pipeline runs
it **in the parent** before dispatch, so a plain command, a pipeline stage,
an `if`/`for`/`case` body, a function call, `command`/`builtin`, `exec`,
`become` and `timeout`'s target word all dispatch on **one** name.

- **Triggers**, whole-word and mid-word: `$( … )`, `` ` … ` ``, `$(( … ))`,
  `$name`/`${name}`, `%fd`/`%CWD` and a leading `~` — `$(echo echo) hi`,
  `$(echo "ec")ho hi` and `cmd=echo; $cmd hi` run `echo hi`; `$((1+1))` looks
  up the command `2`; `~/bin/x` is `$HOME/bin/x`.
- **Quoting**: `"` never suppresses (`"$(echo echo)" hi` runs `echo hi`), `'`
  does (`'$(echo echo)'` is the literal name); escape pairs fold (`e\cho hi`
  runs `echo`) and stay literal inside `"` (`"e\cho"` is the name `e\cho`).
- **Splitting and globbing** produce fields: field 0 is the command and the
  rest **lead the arguments** — `$(echo echo hi) x` runs `echo hi x`, and
  `./e* zz` with `ea`/`eb`/`ed` present runs `./ea` with `./eb ./ed zz`. A
  leading field is an ordinary argv word afterwards, so it takes the argv
  `%var` rule under the usual mask (task #252): a bound `%s` is the fd
  *number* unquoted, the text `%s` when quoted.
- **Vanishing**: an unquoted word 0 whose expansion yields no field is not a
  word, so the next field becomes the command; a quoted empty expansion is
  the empty name. The full rule: [Command
  substitution](#command-substitution) and [Redirection](#redirection)
  (POSIX #2.9.1, task #426).

An empty command name is fdshell's missing-command error at rc 1 where bash
prints `: command not found` at rc 127. A scoped `NAME=value` prefix applies
**around** the expansion, so `IFS=: $(printf "echo:hi") zz` splits on the
*scoped* `IFS` and runs `echo hi zz`, where bash splits with the shell's
`IFS` and reports `echo:hi` (pin:
`tests/cmd_subst.rs::word0_scoped_ifs_divergence`, which also pins the
`IFS=:; …` form). Pins: the `word0_*` family in
`safe/fdshell/tests/cmd_subst.rs` and `safe/fdshell/src/command_word/tests.rs`.

### Process substitution

`<(cmd)` and `>(cmd)` run `cmd` **asynchronously** in a forked child and replace
the region with the **path** of one end of an anonymous pipe, in bash's spelling
`/dev/fd/<n>`:

```shell
cat <(echo hi)          # hi — the body's output arrives through a pipe
cat <(echo a) <(echo b) # a, b — the region is one word per argument
cat <(echo hi) > >(cat) # hi — both directions on one command
echo a<(echo hi)b       # one word: `a/dev/fd/<n>b`
```

The region is **one word**, at every level, exactly as [`$( … )`](#command-substitution)
is: the tokenizer keeps it whole and so does every byte scanner that rides the
scan state, so a `;`, `|`, `&&`, newline or `)` inside the region is body text.
The pair is two adjacent **unquoted** bytes, at a word start *or* glued inside a
word, and it wins over the operator rules: `cat <(echo hi)` is `cat` plus one
word, and `echo hi 2>(cat)` is a word, not a redirect to fd 2 — both as bash
renders them. A quote or an escape inside the pair ends the operator the way every
quoted byte does, so `> "(cat)"` writes the file `(cat)` and `echo '<(x)'` prints
the word ([POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md) "Operators are
recognized at word starts"). The *other* two-byte operators — `>>`, `<>`, `>|`,
`>&`, `<&`, `&>`, `&>>` — are syntax errors in bash when an unquoted `(` follows
them, glued or spaced, with or without an io-number prefix (5.3.20: rc 2), and
fdshell rejects them as `invalid redirect` parse errors at rc 1 (the
rc-1-vs-2 family, task #687); a quoted `(` after any of them stays the ordinary
file word. A pair word is **not** a redirect, so the guard that refuses a brace
group as an operand stays silent for it: `echo x >(cat{a,b})` is two regions at
rc 0, as bash answers, where the guard used to report `ambiguous redirect`
(task #687) — the two-byte operators keep theirs.

The shell **never waits** for the body — that is the whole point:
`cat <(sleep 0.3; echo hi)` reads as soon as the data lands, and
`wc -l > >(cat)` would deadlock if the shell waited. The body's status is
discarded (`cat <(exit 7); echo status=$?` is `status=0`, as bash's is) and the
body is not a job. A body forked in the shell itself is reaped non-blockingly
at the command boundary, so finished bodies do not linger as zombies. The
body's child closes the pipe end it does **not** use, so
the reader sees EOF, and sees only its own stdios plus the fd the pipe became.

The descriptor lives as long as the command that used the path and dies with it,
so the text survives and the read fails:
`x=<(echo hi); echo "x=$x"; cat "$x"` prints the path and reports
`No such file or directory` — bash's answers, in shape. In a forked child the
path names the export `dup` that survives the `exec()`; in the shell itself — the
surfaces that expand a word without forking first (`:`, `cd`, `eval`, `source`,
`read`, `set`, an assignment, `case`) — it names the shell's own `CLOEXEC`
descriptor, kept until the command's boundary closes it. Four measured
consequences, the first three divergences from bash 5.3.9:

- `exec cat <(echo hi)` fails: the `exec()` closed the pipe end, since fdshell
  hands fds over to an `exec`ed command through the socket. bash answers `hi`.
- bash sets `$!` to the body's pid; fdshell leaves `$!` untouched and lists no
  body in `jobs` (a jobs-table entry would change `wait`).
- the fd the path names is in the **low, script-nameable range** (bash's start at
  63), so a redirection of the *same* command can name the same number — and
  fdshell's own bookkeeping owns fd 5 (the last-argument report channel,
  clobberable long before this feature: `echo hi 5>z` already fails), where
  `cat <(echo hi) 5>z` fails and bash answers `hi`.
- the number itself is not stable enough to pin: `cat <(ls /proc/self/fd)` lists
  fdshell's own internal descriptors next to 0, 1, 2, so the *shape*
  `/dev/fd/<digits>` and the data read through it are the testable facts.

### Word splitting and pathname expansion

The result of an expansion is split into words on the `IFS` bytes (space, tab
and newline by default), and then each word containing `*`, `?` or `[...]` is
expanded against the filesystem:

```shell
IFS=:; parts=$PATH        # split PATH into a : separated list
for f in *.txt; do …; done
```

The shell **sets `IFS` to that default at startup**, even when the parent
exported it (POSIX XCU 2.5.1, bash): an inherited `IFS` contributes only its
**export attribute**, so `IFS=, fdshell -c 'builtin echo "[$IFS]"'` prints the
default split set, and a child's `env` shows `IFS=` with the default value as
well. Only an assignment inside the shell changes the value; with no inherited
row, `env` shows no `IFS=` line at all.

A quoted byte never splits and never globs. `set -f` disables pathname
expansion; `shopt -s dotglob` lets patterns match a leading dot;
`shopt -s nullglob` deletes a pattern with no match; `shopt -s failglob`
makes it an error. A redirect target's fields obey that same option policy at
the target's own base ([Redirection](#redirection)). `[!…]` and `[^…]` negate
a bracket expression (bash accepts both markers; POSIX defines only `!`).

A `case` **pattern** gets neither treatment: it is one word, never split on the
`IFS` and never globbed, and only its **first expanded word** is the pattern —
so a quoted `"$@"` in a pattern is the **first positional** (bash keeps
`es->word->word`), an unquoted `$@` space-joins, and `"$*"` joins with the
first `IFS` byte (concatenating when the `IFS` is empty). The braced spellings
`${@}` / `${*}` obey that same matrix — on this surface bash's braced spelling
equals the unbraced one. One measured divergence is pinned: with an empty `IFS`
and an empty positional (`IFS=; set -- a ""`) bash's pattern text carries its
quoted-null byte (0x7f) and matches nothing, where fdshell space-joins. What the
pattern **is** matched with is the full word-pattern grammar — `*`, `?`,
`[...]` with ranges, classes and negation, escape pairs, quoting decided by the
pattern's own mask (pins in `tests/case.rs`, from
`case_pattern_globs_like_a_bash_pattern` on).

`cd`'s operand is an ordinary word, so every rule above applies to it: the
target is the **expansion**, not the text the user typed.

```shell
V=sub; cd $V             # sub
cd "$(echo sub)"         # sub      (`"` never suppresses a substitution)
cd '$(echo sub)'         # the literal name, which fails
cd ~                     # $HOME    (a quoted `~` is a literal byte)
cd $((1+1))              # the directory named `2`
set -- sub; cd "$@"      # sub
cd a b; cd sub extra     # cd: too many arguments
cd "a b"                 # one path with a space in it
cd s*                    # the one match of `s*`
cd *                     # cd: too many arguments (several matches)
```

Two fdshell rules sit on top of the expansion. The `%name` form is read on the
**raw** word, before any expansion, and quoting does not exempt it: `cd %dir`
is the stored fd ([POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md#is-a-file-descriptor-namespace)),
while the pipeline's `%` arm yields the fd *number* — expanding the word would
turn `cd %dir` into `cd 7` and lose the fd's origin. `cd \%d` folds the escape
pair, so it is the literal name `%d`, as in bash. And an operand whose
expansion produces **no field at all** — `cd "$@"` with no positionals,
`cd $unset`, `cd $(true)`, `shopt -s nullglob; cd zzz*` — is the bare `cd`:
`$HOME`. The `-` form is read on the expanded field, so `D=-; cd "$D"` returns
to the previous directory even where a directory named `-` exists; that
directory is reached by any other path, `cd ./-`. The `-` form resolves
against the shell's `%OLDCWD` **fd variable**, not against `$OLDPWD`: the name
is a maintained, exported variable whose value every successful `cd` writes
(above), and editing it does not redirect `-` — bash reads the variable there,
POSIX leaves that unspecified once an application edits it.

A `-` operand also prints: after a **successful** move, `cd -` writes the new
directory to standard output, as POSIX XCU 4.57 requires (bash does the same).
fdshell writes the value its own `pwd` writes — `getcwd` is the shell's only
source for the cwd's path — where bash writes its new `PWD` value; the two agree
byte for byte on every path reached without a symlink hop, and `cd`'s
`O_NOFOLLOW` open means fdshell never takes one. A failed move prints nothing,
and its report converts — printed, status 1, the script continues (task #771,
bash's default mode).

`$_` reports the last **expanded** field the command consumed: `V=sub; cd $V`
leaves `$_` at `sub`, and the quoted twin `cd '$V'` leaves it at the literal
`$V`, because a quoted word is not expanded. An option word is a field too, so
`cd --` leaves `$_` at `--` and `cd -- sub` at `sub`. A fully quoted word that expands
to nothing counts as an (empty) field, and the command word is the `$_` only when
there were no operand words at all. Bash sets `$_` the same way for every command
it runs, and every surface that reports it — the intercepts that expand their
words (`hash`, `cd`, `eval`, `source`, `local`, `export`, `let`, `wait`) through the frame,
`set --` over its whole consumed list (the `--` word itself included, so a bare
`set --` leaves `--`), `unset` over its operand names, the forked-command report,
and a function call — runs through that one rule (`src/last_arg.rs`), each
supplying only its own list. A function call stamps its own value **after** its
body returns, on every path: bash's asymmetry is that the `eval`/`source` frames
suppress inner updates, while function calls and loops let the body's updates
stand inside it and the call's value lands when it returns.

The bare `cd` reads `HOME` through the **same lookup `$HOME` and `~` use**: the
shell's own variables first, then the environment fdshell was started with. A
`HOME=/tmp/H` assignment therefore moves the bare `cd` exactly as it moves
`$HOME` and `~`, and a `local HOME=/tmp/H` shadow moves it inside the function;
the scoped `HOME=/tmp/H cd` prefix moves it too and is undone after the
command, as in bash. Set in neither table the report is `$HOME not set` at
rc 1 — bash's `cd` answers `cd: HOME not set` at the same rc, so here the two
agree: bash's password-database login directory is `~`'s fallback, not `cd`'s.

The accepted divergences of the same shape: two or more fields is
`cd: too many arguments` at fdshell's rc 1 and the script continues (bash
returns 2 — the rc value is the conversion rule's, task #179; both continue,
task #771); `cd ""` is the open failure on the empty path, where bash says
`cd: null directory` — the wording is the divergence, both continue; the
empty-`HOME` form `HOME=; cd` is that same open failure, where bash leaves the
directory alone and says nothing; a scoped `IFS=` prefix splits the
expansion on the *scoped* `IFS` (`v=a:b; IFS=: cd $v`
is two fields here, one name in bash — the
`tests/cmd_subst.rs::word0_scoped_ifs_divergence` family).

`cd`'s option words are parsed on the **expanded fields**, from the head of the
list, exactly as `hash` parses its own: `--`, `-L`, `-P` and `-e` are accepted —
quoting is no gate — and the last three are no-ops, because the move is a pinned
`O_DIRECTORY + O_NOFOLLOW` fd and the logical/physical distinction bash measures
on a symlinked directory has nothing to decide here (the `-L -P` conflict bash
accepts is accepted too). `--` is consumed and **ends** the parsing, so every
word after it is an operand, and a lone `-` is not an option: it is the `OLDPWD`
form. The first other word stops the parsing, so the words after it are counted
by the rule above.

```shell
cd --                     # $HOME    (`--` ends the options)
cd -- sub                 # sub      (the operand after the terminator)
V=-L; W=sub; cd "$V" "$W" # sub      (options are parsed after expansion)
cd -- -L                  # the open failure: `-L` is a name after `--`
cd sub -L                 # cd: too many arguments
```

Pinned divergences of this surface: bash accepts a clustered short (`-LP sub`
cds) where fdshell matches the four words whole, and bash's message names the
first bad character (`---` is reported as `--`) where fdshell names the whole
word; bash's invalid option is a usage line at rc 2 and the script continues,
where fdshell prints no usage line and reports at rc 1 — the family above. bash's
help line `[-@]` is the getopt magic-`@` marker, not an option, so `cd -@` is the
invalid option in both shells. A failed `cd` still sets bash's `$_` to its last
word (`cd -x`), and fdshell's converted report lets the run reach it end to end
(task #771). The `%name` gate stays a **word 0** rule, so in `cd -L %dir` the `%`
word goes through the pipeline like any other argument.

### For-list words

Every word of a `for … in` list is an argument word: it runs through the
argument substitution pipeline — tilde, parameter, command substitution in
both spellings, `$(( … ))` **wherever it sits in the word**, `%fd` and `$@`
— then splits on `IFS` under the word's own quote mask, and every field is
pathname-expanded. Each resulting field is one iteration.

```shell
x="a b"; for w in $x          # [a] [b] — IFS-split, each field globbed
for w in 1$((1+2))            # 13 — arithmetic expands mid-word
for w in $(echo a*)           # the files matching `a*`
for w in ~                    # $HOME
```

A word's provenance is kept for `explain NAME`: a leading `~` reports the
environment variable `HOME`, a word carrying a substitution reports command
output, a literal word reports the shell default (LESSONS: "A word list
that must keep per-word provenance expands"). The list is not a fold surface
of its own — its words fold inside the pipeline (LESSONS: "POSIX #4.1
escapes"). Pins: the `for_list_*` family in
`safe/fdshell/tests/loops.rs`,
`safe/fdshell/tests/arith.rs::for_list_mid_word_arith_expands` and the
`word_origin_*` family in `safe/fdshell/src/expand/tests.rs`.

### Command lookup table (`hash`)

`hash` is the table of resolved program paths: a successful `PATH` search
records its result there, and a later run of the same name skips the scan.
A pin produced by a real search holds the validated `O_PATH` fd, so the
exec runs the pinned inode even if the name is unlinked or replaced,
until an explicit `hash -r` / re-pin; display (`hash`, `hash -t`, `type`)
keeps reporting the stored name. The explicit pin forms (`hash NAME PATH`,
`hash -p PATHNAME NAME…`) store the name only, until a real search
validates them.

```shell
hash                         # list the table, one `name<TAB>path` line per entry
hash ls                      # look `ls` up, print the path, cache it
hash mytool /opt/bin/mytool  # pin the name to a path (fdshell extension)
hash -l                      # list in re-input form: `builtin hash -p <path> <name>`
hash -r                      # clear the table
hash -r mytool               # drop one entry (fdshell extension)
hash -d ls                   # drop one entry (bash's `-d`)
hash -t ls                   # print the remembered path (no PATH search)
hash -p /opt/bin/mytool mytool  # pin (bash's `-p`; the name list follows)
```

Options are the **leading** words that start with `-`, combinable in one word
(`-lr`), parsed on the **expanded** fields; `--` terminates the option run
(`hash -- -r` hashes the name `-r`), and an option word after a name is a
name (`hash ls -r` is the pin pair below). The name shapes are: **1 word**
prints the entry (PATH-searching and caching on a miss), **exactly 2 words**
pin (fdshell's extension), **3+ words** run bash's per-name loop — each name
is resolved, a miss reports `hash: NAME: not found`, rc 1 if any missed. An
empty table prints `hash: hash table empty` for the bare listing (rc 0);
`-l` stays silent there.

Every word `hash` consumes is an ordinary word: `$name`, `$( … )`, backticks,
`$(( … ))`, `~`, `%fd`, `IFS` splitting and pathname expansion all apply to
the name words and to the pin path, with the usual quoting rule (`"` never
suppresses an expansion, `'` does) and the usual glob policy (`set -f`,
`shopt -s nullglob`/`failglob`/`dotglob`).

```shell
hash $(echo ls)              # the name `ls`
hash '$(echo ls)'            # the literal name `$(echo ls)`
hash *                       # one name per match in the current directory
set -f; hash *               # with `noglob`, the pattern itself
```

The option word is read **after** the expansion, so `hash $(echo -r)` clears
the table. An expansion-free name folds its escape pairs as every word does,
so `hash a\*` looks up the name `a*` (and its `*` is protected, so it never
globs). The table is keyed by the **expanded** name — the shape the shell
stores when it runs a command, so the two keys meet. 0 fields is the bare
listing: `hash $(true)` and `hash $@` with no positionals print the table
instead of looking up an empty name.

fdshell's accepted divergences from bash (the `hash -l` name/path quoting
follows bash's measured rule for ASCII — non-printable bytes `$'…'`-escaped,
shell metacharacters single-quoted, everything else verbatim — and treats a
byte ≥ 0x80 as text): the listing stays `name<TAB>path` with no `hits` header
or counter column (bash prints a `hits`/`command` table and walks its hash
buckets; fdshell's order is unspecified and has no counter), `hash NAME PATH`
pins (bash hashes each name), `hash -r NAME…` removes those entries (bash
clears the table and re-hashes each name), `hash NAME` prints the resolved
path (bash prints nothing), a name with a `/` reports `hash: NAME: not found`
in every name form (bash accepts it silently and stores nothing), `-p` stores
slash names as given (bash's insert loop skips them) and has no directory
check, usage errors are `hash: bad usage …` at rc 1 and the run continues
(bash's diagnostics exit 2 — the rc value is the conversion rule's, task #771),
the attached `-pVALUE` form is a usage error (bash
accepts it), `-l` with names keeps fdshell's name shapes (bash re-hashes each
name silently), and a byte ≥ 0x80 that is not valid UTF-8 prints verbatim in
a `-l` line where bash octal-escapes it (valid UTF-8 such as `aéb` lists
verbatim in both), and a validated pin execs the pinned inode even if
the name is unlinked or replaced (bash re-resolves and runs the new
file). `hash -d NAME` on a name with no entry reports
`hash: NAME: not found` and exits 1, as bash does.

### Brace expansion

`{a,b,c}` produces one word per alternative, and `{1..5}` a range:

```shell
echo {foo,bar}.txt        # foo.txt bar.txt
echo img{01..03}.png      # img01.png img02.png img03.png
```

Quoted braces are literal.

A redirection **operand** is the one word bash counts (POSIX XCU 2.7 `worddef`):
a brace group there that expands to more than one word — or to none — is
`ambiguous redirect` (rc 1); the command runs nothing and opens nothing, as
bash. The count is of **non-empty** words and the operand's own quotes are
kept, so `> {a,b}`, `>>{a,b}`, `<{a,b}`, `> x{a,b}`, `>{1..3}`, `&>{a,b}`,
`2> {a,b}`, `<&{3,4}`, `>%{a,b}` and the zero-word `>{,}` all bail, while
`>{a}`, `>{a..a}`, `>{ 1 , 2 }` and `>'{a,b}'` open their one word.

The residuals of the pre-parse rewrite stay (see "Operators are recognized at
word starts" in [POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md)): braces in an
io-number **prefix** still produce several redirect words, so `{3,4}>f` runs one
`cat` with fds 3 and 4 on `f` where bash runs `cat 3` and `cat 4`; a redirect
that **precedes** the ambiguous one is left unopened, where bash opens it
(`echo x >out >{a,b}` creates no `out`); the attached one-non-empty-word form
`>{,zz}` is a parse error where bash opens `zz`; and the async form
`echo x >{a,b} &` is refused in the parent (rc 1), where bash prints the
diagnostic in the child and its own status is 0. A failed redirection now fails
only the command at bash's parity (task #179).

### Arithmetic

`$((expr))` evaluates a C-style integer expression and substitutes the
result; `((expr))` evaluates it and sets the exit status; `let` evaluates its
arguments:

```shell
echo $((2 + 3 * 4))       # 14
i=0
while ((i < 10)); do i=$((i + 1)); done
let x=3+4
```

`$(( … ))` is a **word expansion**, so the command name expands it too —
`$((1+1))` looks up the command `2` (see [The command word
(word 0)](#the-command-word-word-0)) — and a redirect target expands it as
well (`echo hi >f$((1))` writes the file `f1`).

The language has the usual precedence, `&&`/`||`, comparisons, the ternary
`?:`, `++`/`--`, assignments and the comma operator, plus decimal, hex
(`0xff`), octal (`010`) and `base#number` literals. A negative exponent is `0`
here: `echo $((2**-1))` prints `0` at rc 0, where bash 5.3.9 reports
`exponent less than 0` and its report ends the run at rc 1
(`safe/fdshell/src/arith/tests.rs::arith_pow_negative_exponent_is_zero`).

A `0x`/`0X` with no digits after it is fdshell's syntax error on every surface
at once: `echo $((0x))`, `echo $((0X))` and `echo $((1 + 0x))` each report
`arithmetic expression has a syntax error` — the `$((…))` failure happens in
the forked child, so its command takes rc 1 and the shell runs on, while the
`((expr))` command, `let` and the assignment form report it in the shell as a
resolution error and the run carries on at status 1 — every surface converts
(task #771): `((0x)); echo after` answers the report plus `after` at rc 0. bash
reads the empty digit run as the value `0`: those prints give `0`, `0` and `1`
at rc 0, and `((0x))`/`let 0x` are silent with status 1 and run on. Pin:
`safe/fdshell/src/arith/tests.rs::arith_bare_x_is_error`.

Under `set -u` a variable read in arithmetic bails like the parameter
substitutions do: `set -u; echo $((unsetv+1))` reports
`unsetv: unbound variable` — the failure is the forked child's, so `echo`
prints nothing and the fatal tag ends the run at rc 1, where bash 5.3.20
prints the same report and its `-c` exits 127 (the accepted `-c` quirk). The rule covers
compound-assignment targets, `++`/`--` operands and names reached through a
value re-evaluated as an expression; a pure assignment does not read its
target and is exempt (`set -u; (( q = 5 ))` is rc 0, like bash). An empty
value is a value, not unbound (`v=""; echo $((v+1))` prints `1` at rc 0), and
bracket subscripts stay fdshell's syntax error (bash resolves them: an unbound
index reports, an unset element is 0). Pins:
`safe/fdshell/tests/set_opts.rs::nounset_arith_read_bails` and
`safe/fdshell/tests/arith.rs::arith_nounset_*`.

`$name`, `$$`, `$!`, `$(…)`, nested `$((…))`, `${…}` regions and the unbraced
positional/special parameters (`$0`..`$9`, `$*`, `$@`, `$#`, `$?`, `$-`) expand
inside an expression before it is parsed (bash's model: expand first, then
evaluate the resulting string) — on every surface at once: `$((…))`, the
`((expr))` command, `let` and the arithmetic `for`'s clauses. A braced region
goes through the word expansion path, so its param-ops (`${n:-2}`, `${n#a}`,
`${#n}`) and braced positionals (`${1}` is `3` with `set -- 3 4`, as in bash)
work as bash does; the unbraced spellings take the same entry as a two-byte
word, which is why `$10` reads `$1` plus a literal `0` (`30` with `set -- 3 4`,
as in bash — POSIX and bash both allow only `$1`..`$9` unbraced) and `$*` joins
with the first `IFS` byte before the body is re-parsed (`IFS=,; set -- 3 4;
echo $(( $* ))` is `4`, the comma operator). An unset name or region inside
an expression splices to empty, and a body that lexes to zero tokens is
bash's empty-expression rule: `0` with no report (task #785). That covers an
unset positional (`set --; echo $(( $1 ))` prints `0`), an unset `${x}` and
an empty `$-`, which is empty here by default while bash's carries `hBc` —
both answer `0`. A complete expression followed by trailing tokens likewise
evaluates the prefix — its side effects stand — before the syntax error is
reported (`let "x = 1 2"` leaves `x=1` at rc 1). Pins:
`safe/fdshell/tests/arith.rs::arith_unbraced_specials_*` and
`safe/fdshell/tests/arith.rs::arith_trailing_tokens_evaluate_the_prefix`.

A NUL byte in a `$( … )` capture inside the body answers `NUL byte in
command-substitution output` at rc 1 — the producer's bytes are named the way the
word path names them (task #527/#763) — where bash 5.3.20 warns
`command substitution: ignored null byte in input` and evaluates the rest at rc 0.
Pin: `safe/fdshell/tests/arith.rs::a_nul_in_a_capture_inside_an_arith_body_names_the_substitution`.

`++`/`--` on an operand that is not a variable is accepted: the chain is
evaluated and only the inner variable's write is stored, so `x=3; echo
$((++x++))` prints `4` at rc 0 while `x` stays `3` in the parent (the write dies
in the forked child — the side-effect row below), and the in-process
`((++x++))`/`let "++x++"` forms leave `x` at `4`. bash 5.3.20 reports
`++x++: ++: assignment requires lvalue (error token is "++")` and its `-c` ends
at rc 1. Pin:
`safe/fdshell/src/arith/tests.rs::arith_inc_of_inc_is_accepted_without_outer_write`.

A `$name` in front of a postfix operator is a variable node, not a textual
expansion: `x=3; echo "$(( $x++ ))"` prints `3` at rc 0 and increments `x` (the
in-process `(( $x++ ))` form leaves `x` at `4`), where bash expands `$x` to `3`
first and reports `3++ : arithmetic syntax error: operand expected (error token
is "+ ")` at rc 1. Pin:
`safe/fdshell/src/arith/tests.rs::arith_dollar_name_post_inc`.

A `$((…))` side effect stops at the forked child: `x=3; echo $((x++)); echo $x`
prints `3` then `3` here, `3` then `4` in bash. The same command sees the write
(`echo $((x++)) $x` → `3 4` in both), and the `((x++))` and `let x++` forms run
in-process, so their write persists in both. Pins:
`safe/fdshell/tests/arith.rs::arith_increment_side_effect_stays_in_the_command`,
`safe/fdshell/tests/arith.rs::arith_post_increment_expansion`,
`safe/fdshell/tests/arith.rs::arith_increment_in_arith_command`.

`((expr))` takes no redirections: `((x)) >f` is a parse error —
`arithmetic command must be ((expr)) with no trailing words`, rc 1, and the
rest of the line never runs — where bash 5.3.20 runs the command, creates `f`
and exits with the value's status (1 for an unset `x`, 0 for `((1)) >f`). A
pipeline position is parity (task #823): `((1)) | cat` runs as a pipeline
whose first stage is the arithmetic command, and the background form
`((1+1)) &` forks like every other statement
([POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md#-names-background-tasks)).
Pins: `safe/fdshell/src/parse/tests.rs::arith_command_redirect_is_malformed`,
`safe/fdshell/src/parse/tests.rs::arith_command_trailing_words_is_malformed`,
`safe/fdshell/src/parse/tests.rs::arith_command_pipe_is_a_pipeline_first_stage`,
`safe/fdshell/tests/arith.rs::arith_command_pipe_first_stage_status`.

The `$((…))` body is scanned by paren depth and closes at the first `)` that
brings the depth back to 2, so an inner `(` stays inside the body:
`echo $((1,2)+3)` prints `5` here, `echo $((1,2)*3)` → `6`,
`echo $((1,2,3)+1)` → `4` and `echo $((1+2)*3)` → `9`, where bash reports a
command-substitution syntax error and `echo` runs on the empty substitution at
rc 0. The `((…))` keyword form stays strict — `((1,2)+3)` is the trailing-words
parse error above, rc 1 here, rc 2 in bash — and `let "1,2,3)+1"` is a syntax
error at rc 1 in both. Pins:
`safe/fdshell/tests/arith.rs::arith_inner_paren_body_is_accepted_by_paren_scan`,
`safe/fdshell/tests/arith.rs::arith_paren_leniency_leaves_strict_forms`.

A statement that *starts* with `((` is the arithmetic keyword on every surface,
so `((x)=1` is the keyword form with a trailing word rather than an assignment:
fdshell reports the trailing-words parse error at rc 1, bash's `-c` a syntax
error at rc 2. Pin:
`safe/fdshell/src/parse/tests.rs::arith_command_keyword_wins_over_assignment`.

### Conditionals and loops

```shell
if test -f "$file"; then
    echo "found"
elif [ "$file" = "-" ]; then
    echo "stdin"
else
    echo "missing"
fi

for name in a b c; do echo "$name"; done
for name; do echo "$name"; done
for ((i = 0; i < 3; i++)); do :; done
while read line; do echo "$line"; done
until [ -e ready ]; do sleep 1; done

case "$1" in
    start) echo starting ;;
    stop|halt) echo stopping ;;
    *) echo "unknown" ;;
esac
```

A redirection written after a block's closing keyword belongs to the **whole**
block: `for x in a b; do echo $x; done > f` files the loop's output in `f`, the
glued `done>f` included, and the block's own fd changes are undone when it ends
(see "Redirection" above). The `&>` family is part of that tail (task #409):
`done &> f` and `done &>> f` write the block's **two** streams through the one open
the operator stands for, and its pidvar spelling (`done &>&job`) is a parse error at
a closer — the pidvar is a simple-command position (POSIX_COMPATIBILITY "`&` names
background tasks").

A block's **condition** must be a non-empty list: `if ; then echo x; fi`,
`elif ; then`, `while ; do :; done`, `until ; do :; done` and their `&` and
newline spellings (`if` newline `then`, `if & then`, `while & do`) are parse
errors — bash stops with rc 2, fdshell with rc 1 and its own message
(`missing condition` for `if`/`elif`, `expected condition` for the loops). An
empty condition is *true* at run time, so `while ; do echo x; done` would never
end. The rule covers conditions only: a `for` **word list** may be empty
(`for i in; do echo x; done` iterates zero times, bash rc 0), and an empty
`for ((…))` arithmetic condition is true, as in bash. The `case` **word** is not
a condition but has its own rule: POSIX #2.9.1 requires a `word` between `case`
and `in`, so `case; in esac`, `case ; in esac`, `case in esac`, `case` + newline
`in esac` and a comment-only word are parse errors (bash rc 2, here rc 1 with
`case: empty word`) — while a quoted empty pair and a quoted `";"` **are** words,
and those spellings run at rc 0 as bash does. Task **#470** decides the operators
of this position too: a word-opening `(`, a bare `)` and the rest of the operator
set bash rejects at `case WORD in` (`case (abc) in (a*) echo m;; esac`,
`case a ) b in …`, `case a & b in …` — bash rc 2) are parse errors here at rc 1
with `case: '(' and ')' are control operators here (quote them)`; the slot's own
owned `;` (`case x; in esac`) and the quoted, escaped and mid-word spellings stay
words.

A condition that lists **several** commands is a compound list, as bash reads
it: every command runs, in order, and the **last** one's status gates the test
— `if true; false; then echo y; fi` prints nothing and `if false; true; then
echo y; fi` prints `y` (bash parity, task **#557**; the splitter is the one
shared scanner, so quotes, comments, regions and blocks keep their owners'
rules, and a trailing plain `&` makes the whole list one job, task **#716**).
A newline **behind**
an operator is not such a separator — it belongs to the operator (POSIX #2.9's
AND-IF/OR-IF terminator), so the list continues onto the next line there as
one command (task **#492**, "Pipelines and lists").

A `\`+newline pair **at the start of a word** is bash's line-continuation join,
which bash performs before tokenization, so the tokenizer drops both bytes and
the head is the plain spelling its gap rule already accepts: `for i in 1 2 ;\` +
newline + `do …`, `while false ;\` + newline + `do …` and `if true ;\` + newline
+ `then …` run at rc 0 as bash does (task **#570**). The pair stays word bytes
**inside** a word — the folding surfaces drop it there.

A pair at a **closing** keyword is the scan layer's, not the tokenizer's: the
recognition table reads a keyword word **without the pairs at its edges**
(`\<newline>done`, `done\<newline>`, both), so `for i in 1 2; do echo a; \` +
newline + `done` and `… done\` + newline + `; echo b` run at rc 0 as bash does
(task **#573**). What that fold does not reach stays a word: a **mid-word** pair
(`d\<newline>one`), the brace-group and subshell run tails and the opener side
(`\<newline>if`) are task **#765**'s. A `\` with no line break behind it — at
end of input, an escaped space, an escaped backslash — is no continuation at
all, so bash's syntax error stays one.

A `for` **word list** is read as **words**: no keyword scores inside it, so
`for i in done`, `for i in esac`, `for i in { 1 2` and `for i in }` are ordinary
words and the block runs from its own `do` to its own `done` —
`for i in done; do echo "$i"; done` prints `done`, at rc 0 as in bash. A `case`
**pattern list** is the opposite place: `esac` **terminates** it, so
`case x in esac` is a complete `case`, while a closer-shaped **pattern** is a
word — `case done in done) echo p;; esac` prints `p`, at rc 0 as in bash. The
word between `case` and `in` — the **match word** — is a word too: bash
recognizes no reserved word there, so `case esac in *) echo p;; esac` prints
`p` and `case if in *) :;; esac` opens no block of its own, both at rc 0
(task #310). The one shape that stays a parse error is an `esac` a pattern `)`
follows (`case x in esac) echo p;; esac`, bash rc 2), because that `esac` is
the clause's pattern. A list word glued to an operator is word
data here, so `for x in done>f; do echo A; done>f2` files `A` in `f2` and
`for i in x& ; do echo "$i"; done` prints `x&` — both at rc 0 where bash
stops at rc 2 (accepted divergences). The **standalone** operator words are the
ones the list rejects, by one predicate shared with the `case` pattern list (task
#524): `&` (task #360), `&&`, `||`, the pipeline `|` and a `;` that is not the
list's own terminator before `do` — bash's list ends at an operator and its parser
fails the `do` expectation there, so `for i in 1 & ; do :; done`,
`for i in 1 && ; do :; done`, `for i in 1 | ; do :; done` and
`for i in ; 1; do :; done` are parse errors (rc 1 here, rc 2 in bash), while
`"&"`, `'&'`, `"&&"` and `\&` stay words; the glued family above is the surviving
divergence (owner #496). Task **#470** decided the parens at both word slots: a
word-opening `(` and the bare `)` join the rejects (`for x in (a); do` and
`case (abc) in …` are parse errors, bash rc 2), while a quoted `"(a)"`, an
escaped `\(` and a `(` **inside** a word stay words — the first two are bash
parity, the last the surviving divergence (pinned as measured). A missing `in` stays fdshell's own rc 1:
`for i 1 2` is `expected 'in'`, bash rc 2.

The `in word-list` of a `for` clause is **optional** (POSIX #2.9.1), and a clause
without it — `for name; do …`, `for name` + newline `do`, or the same clause with
the `newline_list` slot left **empty**, `for name do …` — iterates the
**positional parameters**: one word per parameter, verbatim (no IFS
split, no pathname expansion), exactly the words `"$@"` expands to, and no word
at all when none are set. The glued spelling is the only clause keyword that
needs no terminator: `if`, `while` and `until` still need theirs in front of
`then`/`do` (bash rc 2), and a **word** in that slot — `for name "do" …` — stays
fdshell's parse error (bash rc 2). The empty list right beside it is a **different** row —
`for name in; do` iterates zero times — so the parse keeps the two apart as a
field of the block. A keyword written in the name slot is the name, and bash
iterates the parameters there too (`for in; do`, `for fi; do`, `for then; do`) —
the block's **own** closer included (task **#522**): `for done; do`,
`for done do`, `for done in a; do` all run at bash parity, the name is `done`
and the word list keeps its words.

A block's **closing keyword** needs a command-list terminator in front of it —
POSIX #2.9's `;` (a newline is one) or the plain `&` — with the one exception
bash makes: the terminator after a **compound command** is optional, so a body
whose last statement is an `if`, a loop, a `case`, a group, a subshell or a
function definition closes straight at its own keyword. `while false; do if :;
then :; fi done`, `for i in a; do if :; then echo f; fi done`,
`if true; then { echo a; } fi`, `if true; then f() { :; } fi` and
`while false; do ( : ) done` (a subshell's `)` is a closer too; a subshell that
**runs** is task #316's gap), mid-run (`true && if …; fi`) and as a pipeline
stage (`echo a | while …; done`) alike, all run at rc 0. The rule reaches a
function definition's **own** `}` too (task **#424**): `f() { echo a }` reports
`function definition is missing a closing brace` — the `}` is a **keyword**, so
the place rule of task #189 leaves it as word data behind the argument and the
body never sees a closer — at rc 1 where bash stops at rc 2, and nothing of the
statement runs (`f() { echo a } ; f` prints nothing, `f() { echo a } >f` opens no
file), while the compound-command exception applies at the def site as
everywhere else, so `f() { if :; then :; fi }` and `f() { { :; } }` run at rc 0;
the glued spellings the tokenizer never reads as a def (`f() {}`, `f() {:;}`) and
the comment-line predecessor — the group arm's half of the set, which task #189
brought to parity — are pinned as measured in
`safe/fdshell/tests/block_bodies.rs`. A block keyword written as an
**argument** is word data and never swallows the closer, so
`if true; then echo a else fi` and `while false; do echo a else done` are parse
errors (bash rc 2, fdshell rc 1 with its own
 `'if' is missing its closing 'fi'`). The same optional terminator reaches the
**clause** keywords: bash makes the `;` in front of `then`/`elif`/`else`/`do`
optional behind a **compound command** too (task **#711**), so
`if :; then { echo a; } else { echo b; } fi`, its `;`-terminated twin,
`if :; then { echo a; } else echo b; fi` and the `} elif` spelling all run at
rc 0 as bash does. The gate is the clause keyword's **place**, not the
predecessor byte alone — a `}` written as a command's word keeps the keyword
behind it a word, so `if :; then echo a } else echo b; fi` is one `echo`
printing `} else echo b` — and a `for` word list keeps the `;`-only rule, its
`do` taking no compound exception. `} then` and `} do` stay the accepted
rc-1-vs-bash-2 family: those words are not valid continuations there. Pinned by
`safe/fdshell/tests/block_closers.rs::a_clause_keyword_behind_a_compound_closer_is_accepted`.
A closer glued straight behind a clause
keyword reports the missing `;` first — `if true; then fi` is
`expected ';' before 'fi'`, `while true; do done` is
`expected ';' before 'done'` (the message `for` pinned first) — while a real
`;`/newline in front of the closer keeps the empty-body message
(`if true; then; fi`). The rest of the family stays fdshell's own rc-1 parse
error where bash stops at rc 2: `while :; do : done`, `if true; then b fi`,
`for i in a; do echo done`, `if true; then echo a >f fi`, and a closer glued to
a redirection (`while false; do { :; }>f done`). The closing keyword is the one
place the glue is read the way bash reads it: the operand behind it
(`done>f`, `fi>f`, `esac>f`, task #413) **and** the byte in front of it — a `case`
pattern word's `)` (`case x in a)esac`, task **#421**) — so those shapes run at
rc 0. A `;;` written in a `then` body is the stray-`;;` rule below, not this
one's: `if true; then echo a ;; echo b; fi` reports (rc 1, nothing prints, bash
rc 2). Its **one** exception is this rule's: a pair written immediately in front
of the closer, where the token in front of it is claimed as POSIX's `;` and the
body the guard then reads holds a single `;` and no pair —
`if true; then echo a ;; fi` prints `a` at rc 0, and so does its spaced twin
`if true; then echo a ; ; fi`; what the claim leaves behind still parses, so
`if true; then b ;; fi` ends at its runtime miss `"b" not found`. All three are
pinned as measured
(`safe/fdshell/tests/block_closers.rs::a_double_semi_body_is_the_separator_rule_not_this_one`,
the spaced twin in `safe/fdshell/tests/semi_semi.rs`), bash rejecting each at rc 2.

This rule answers only the closer's **predecessor** question, so a body that
ends in a **dangling `&&`/`||`** behind a legal terminator reaches its own
condition list — and that list reports (task #367, rc 1 where bash stops at rc
2): `if true; then echo a ||; fi`, `if true; then echo a ||` + newline + `fi`,
`for i in 1; do echo a ||` + newline + `done`, `{ echo a ||; }`,
`f() { echo a || }; f` — the function body's missing terminator before `}` of
#424, whose row reports through this rule now — and `case x in x) echo a || ;;
esac`, the same for the `;;` rule of #423. A body whose list *runs* stays
bash-parity: `while false; do echo a ||` + newline + `done` never reaches the
operator. The `|` twin reports the same way: a pipeline stage must begin, so
`if true; then echo a |; fi` is
`expected command after pipe` (rc 1, bash rc 2). A plain `&` behind the body is
a terminator, not an operator, and is bash parity (`if true; then echo a & fi`
runs `a` in the background).

A closing keyword closes **its own kind of block**: `fi` an `if`, `done` a
`while`/`until`/`for`, `esac` a `case`, `}` a group. A closing keyword word that
stands in **command position** with no block of its kind open closes nothing, and
bash's grammar has no command that is a lone `fi`/`done`/`esac`: it refuses the
whole line at rc 2 before running anything, and fdshell answers the same way at
its house rc 1 — `stray 'fi' — it closes no open block` with a suggestion naming
the block that closer serves, the caret on the word, and **nothing run** (the
preflight of `script.rs`, the same shape as the async-`&` and stray-`;;` arms; a
line carrying both answers with the earlier arm's message).
`while :; do echo if; fi; echo x; break; done; echo after` is such a line: the
`if` is `echo`'s argument, so the `fi` behind the `;` is in command position and
reports, where bash prints nothing either (the command position is the rule, and
the rows it covers are the *sample* pinned by
`safe/fdshell/tests/cond_blocks.rs::a_stray_closer_in_command_position_reports`,
not its extent). A closer-shaped **argument** word stays word data — bash runs
those lines at rc 0 — so `while :; do echo a; esac; …` and a `done` of a `case`
**pattern** list keep their bodies:
`while :; do case x in done) echo p;; esac; break; done; echo after` runs at
rc 0, as bash does. Task #467 brought the **brace** closer into the decision:
bash's grammar has a rule for a lone `}` — it refuses the line at rc 2 and runs
nothing — so the decision answers it like the other closers at the house rc 1
(`tests/group.rs::a_lone_brace_closer_reports_like_the_other_closers`); the
`comment` walk's recorder keeps not recording braces (its pairing counts exact
brace words, so a glued definer's `{` keeps no depth), while the run path's mark
(`segment/marks.rs`) asks the decision directly. Argument-position and claimed-span
rows keep their old answers. A `time [-p]`
prefix written in front of the closer is transparent: the report names the closer
behind it. When no closer of the block's **own** kind is left, the line is the
"unclosed mid-run construct" report of "Errors":
`while :; do echo a; fi; echo after` is
`'while' is missing its closing 'done'` (rc 1, bash rc 2). A body whose **own**
closer ends it above the `break` runs **forever**, and bash hangs on those
shapes too (`while :; do echo while; done; echo after`); where such a line keeps
a second closer of the block's kind, bash escapes at rc 2 — and so does fdshell,
at rc 1, since the stray report covers it (the bash-parity hangs are pinned
separately in `safe/fdshell/tests/cond_blocks.rs`).

A brace word is gated by the **same place rule** as every other keyword (task
#189, POSIX #1.2): `{`/`}` score only where the grammar allows a clause start,
so a literal brace written as an argument inside a block body is word data —
`if true; then echo { x; fi` prints `{ x`, `if true; then echo }; fi` prints
`}`, `while :; do echo }; break; done` prints `}`, and `case x in x) echo {;;
esac` prints `{`, all at rc 0 as bash does. A comment-terminated body line keeps
the separator its newline earned, so `{ echo a # c` + `}` runs at rc 0 too. The
one carve-out is a **definition's body brace**: `function f { … }` writes its
`{` in argument position and the definer head claims it
(`keywords/position/score.rs::definer_body_brace`), so `function f { echo a; };
f` runs and a nested `function f { function g { echo in; }; g; }; f` nests; the
POSIX `f() { … }` spelling needs no carve-out, its `)` already ending the word
in command position. The byte-level brace counter is gated by the **same** rule (task #193): the group
scanner's walk (`brace/block.rs::scan_brace_block`) and the cond-list walk
(`cond/boundary.rs`, `cond/boundary/gate.rs`) count a brace only in command
position, read through the one predicate `segment/group/depth.rs` shares with the
run rule — an empty run, a cond operator, a pipeline stage, an arith-`for` head,
a definer head, a clause keyword, or (for a `}`) a compound command's closer. So
`{ { echo a; } && { echo b; }; }` runs at rc 0 as bash does, `f() { { echo a; }
&& echo b; }; f` too, and an argument brace inside a group or definer body
(`{ echo x{; }`, `{ echo }; echo b; }`, `f() { echo {; }; f`) is word data. The
carve-out stays: a definition's body brace is still claimed by the definer head.
Pinned by
`keywords/position/tests.rs::brace_words_follow_the_clause_rule`,
`tests/group.rs::literal_brace_argument_in_a_block_body` and
`tests/group.rs::nested_group_at_the_body_start_keeps_the_depth`.

A `case` **arm may be empty**: bash reads an arm body as a command list, and an
empty list is a list, so an arm closed straight at `esac` is a complete clause —
`case x in a) esac` runs at rc 0, and so does an empty **last** clause
(`case x in a) echo one;; b) esac`). This is the opposite of the `then`/`do`
bodies above, which bash requires non-empty. Clauses are separated by `;;`, and
a clause written without it is a parse error: the next clause's pattern paren is
a token the arm's command list cannot take, so `case x in a) b) ;; esac`,
`case x in a) *) esac` and `case x in a) echo hi; b) ;; esac` run **nothing** at
rc 1 with `case: missing ';;' between clauses` (bash stops at rc 2). A `)` that
closes nothing the arm opened is judged (task **#419**): only a word-list place
passes, and a depth-0 paren behind an argument (`a) echo hi) ;;`,
`a) echo a[b) ;;`, `a) echo (b) ;;`), behind an operator token
(`a) echo hi; ) ;;`) or with no word before it at all (`a) ) ;;`) is a paren the
command list cannot take — rc 1, bash rc 2. What stays arm text, as it always
was — measured to parse at rc 0: a quoted `")"` and
an escaped `\)` are word text, `a) ((1)) ;;` and an arithmetic
`for ((i=0;i<2;i++)); do …; done` clause are arithmetic data (the `((` word owns
**two** closers), and the paren of a
group **the arm itself opened** closes that group: a function definition
(`case x in x) f() { echo y; }; f ;; esac` prints `y` in bash and here, rc 0,
and the same holds for a definition behind a `;` or inside the arm's
`if`/`while`/`for`/`{ …; }` bodies) and a subshell the arm wrote (`a) (cat) ;;`,
`a) echo hi | (cat) ;;`, `a) g() ( : ) ;;`). An **array-literal assignment**
carries its group's `(` **mid-word** — the tokenizer's word for `m=(1)` is `m=(1`
— so `case x in a) m=(1) ;; esac`, `a) x=(1) y=2 ;;` and `a) arr=("$@") ;;` parse
at rc 0 as bash does; the parse is the gate here, and since task #422 assembles
the literal at the token level the run is an assignment too —
`case x in x) m=(1); echo done ;; esac` prints `done` at rc 0 with clean stderr
(bash). The paren test reads a word's
bytes **with its quote mask** and asks the counter only in **command position**,
so a quoted `(` (`a) echo "x(" b) ;;`) and an
escaped one (`a) echo x\() ;;`, where the mask marks the pair unquoted and only
the backslash says it is escaped) open no group, and the `)` written behind them
is then the arm's stray paren — rc 1. Shapes that stay open: a subshell arm that
**runs** (task #316). A closer glued behind a pattern's `)` is the block's closing
keyword and is read the way bash reads it (the closing-keyword rule, the glued
`esac>f` included): `case x in a)esac`, `case x in a) echo hi;;b)esac` and the
last clause closed straight at `esac` all run at rc 0, and the block-redirect tail
`case x in a) echo hi;;b)esac>f` files nothing in `f` at rc 0 too (task **#421**).
A closer-shaped **pattern** word stays word data (`case x in done) echo p;; esac`
matches the word `done`, task #306), and `case x in esac)esac` keeps its measured
answer — fdshell rc 0 where bash stops at rc 2. Pinned in
`safe/fdshell/tests/case.rs`.

bash's extended clause terminators are not open any more (task **#420**): `;;` stops,
`;&` runs the next clause's body, `;;&` tests the next clause's patterns against the
same word. The tokenizer emits a token for `;` alone and `&` is a word byte, so `;&` and
`;;&` arrive as two and three tokens and only a **glued** pair is the terminator — `; &`,
`; ;&` and `;; &` stay body data, and a plain `&` written in front of a glued terminator
stays the job marker of tasks #354/#355. A `;&`-forced clause never tests — so never
expands — its patterns; a `;;&` retest does. `exit`, `set -e` and loop control raised in
any body of the chain propagate whole, and the status of the last run body owns the
result. The pattern-list rows stay parse errors of their own position (task #524):
`case a in a;& b) echo B;;` and `case x in 1 ;& ) echo hit;;` answer
`case: empty pattern` (rc 1, bash rc 2). Two rows stay divergent by rule, pinned as
measured: `;&esac` (a non-keyword word keeps its whole word, so the block never closes)
and bash's `;;` + newline + `&` — the newline is the list separator, and a
terminator's head is a real `;` byte. Pinned in `safe/fdshell/tests/case.rs` and
`safe/fdshell/src/parse/case_clause/terminator/tests.rs`.

The `;;` is the clause separator **and only that**: POSIX #2.10 puts it inside a
clause and nowhere else, so a `;;` written in any other command list is a parse
error — bash names the token and stops at rc 2, fdshell answers
`stray ';;' — it only separates 'case' clauses` at its house rc 1 and prints
nothing. The rule is **one predicate read at two granularities** (LESSONS, the
task **#355** entry), because the two halves of a command list are seen by
different layers. The **byte** reader owns everything the statement split shows the
scanner — the top-level list, a pipeline, a `&&`/`||` chain: `echo a ;; echo b`,
the glued `echo a;;echo b`, the spaced `echo a ; ; echo b`, a pair opening a
statement (`;; echo b`, `echo a; ;; echo b`) or closing one (`echo a ;;`). A `;;`
*is* a separator there, so the report is a **preflight** over the whole scan and
nothing on the line runs — `echo z; echo a ;; echo b` prints nothing, which is
bash's answer too; a statement run from an **earlier line** of a multi-line input
stays run in bash (`echo z` + newline + `echo a ;; echo b` prints `z`) and stays
unrun here, exactly as the invalid `&`-split preflight of tasks #354/#355 behaves.

The **token** reader owns the lists the scanner never re-splits: a block body, a
group or a function body, and an opener's condition slot — `{ : ;; }`,
`f() { : ;; }; f`, `for i in a; do : ;; done`, `while false; do echo a ;; echo b;
done`, `if : ;; then :; fi`. A body that never **runs** is guarded all the same
(bash calls that row a parse error too); what stays lazy is an inner construct
*inside* an unrun body, the pinned family of
`tests/block_closers.rs::a_never_run_body_is_never_parsed`. The guard answers
**after** the non-empty ensures and only outside a slice's **leading** separator
run, so those spellings keep their own messages — `'then' body is empty`
(`if true; then ;; fi`, and the same pair written as two lines), `group is empty`
(`{ ;; }`), `function definition body is empty` (`f() { ;; }`),
`missing condition` (`if ;; then :; fi`), `malformed if block` (`elif ;; then`),
`expected condition` (`while ;; do :; done`) — while a leading pair with content
behind it runs at rc 0 (`if true; then ;; echo a; fi` prints `a`, `{ ;; :; }` and
`bar() { ;; :; }; bar` print nothing; bash rc 2 on all three). Its **one**
exception is the pair written immediately before a closing keyword, where the
closer-claim above has already claimed the token in front of it:
`if true; then echo a ;; fi` and its spaced twin `if true; then echo a ; ; fi`
print `a` at rc 0, and the body that survives the claim still parses
(`if true; then b ;; fi` ends at its runtime miss `"b" not found`) — pinned as
measured, bash rejecting each at rc 2. What the rule does **not** reach stays as
measured too: a quoted `";;"`/`";"` and an escaped `\;\;` are word data (tasks
#247/#336); a here-doc body, a `$( … )` substitution and an arithmetic
`for (( … ))` region stay opaque; a `;\n;` pair is task **#487**'s — decided:
the line-leading `;` reports at a scan unit's head (single-line rows), while a
newline gap stays no pair, the gap between the two `;` being spaces and tabs
only, at both granularities; `;&`/`;;&`
written **outside** a clause keep the split's own message
(`unexpected character in this context`, bash names the token and stops at rc 2),
and so does a line carrying both shapes, since the preflight order is pinned; and
the `case` clause's own terminator — all three kinds of it, single- and
multi-line, in a body and in an arm — stays legal. Pinned in
`safe/fdshell/tests/semi_semi.rs`, `safe/fdshell/tests/case.rs` and
`safe/fdshell/src/parse/semi/semisemi/tests.rs`.

A `;;` written inside a block **nested in an arm** belongs to that block: the
clause walk's `;;` search accepts a window only at the arm's **own level** — the
same walk the closing-keyword search runs (the block's seed, the `case` word-list
rule, LESSONS "One clause rule, three scorers"), stopped by a different predicate
— so `case a in a) case b in b) echo y;; esac;; esac` and
`case a in a) case b in b) echo y;; esac;; c) echo outer;; esac` print `y` at
rc 0 as bash does, and so does the nested `case` reached through a `while`
(`case a in a) while :; do case b in b) echo y;; esac; break; done ;; esac`) and
the heredoc-carrying nested arm — there the pair **is** a clause's own separator,
which the rule above leaves legal. A `;;` written in the nested block's **body** is
not, so that rule's token reader answers: the nested group
(`case a in a) { echo y;; } ;; esac`), the nested definer
(`case a in a) f() { echo y;; }; f ;; esac`) and a nested `for`/`while` body all
report at rc 1 and print nothing, bash rc 2. The nested `if` row
(`case a in a) if true; then echo y;; fi ;; esac`) still prints `y` at rc 0, and
only through the closer-claim exception above. The pairing counts keyword openers
and exact brace words only, so a `;;` inside a **subshell** in an arm is still the
arm's (`case a in a) (echo y;; ) ;; esac` keeps its verdict), and the nested
`case`'s first pattern `)` stays word-list data behind `in`. One row stays
divergent by rule, pinned: a nested clause list with a **second** clause
(`case a in a) case b in x) echo n;; *) echo inner;; esac;; esac`) — the
stray-`)` rule above reads the nested clause's pattern paren and answers at rc 1,
bash rc 0. Pinned in
`safe/fdshell/tests/case.rs::a_nested_block_in_an_arm_keeps_its_semi_semi` (the
walk's rows) and `…::a_semi_inside_a_nested_arm_block_stays_as_measured` (the two
bodies that now report, the `if` row that does not).

An **empty clause list** is legal only in the spellings bash allows: its slot is
POSIX #2.9.1's `newline_list`, so `case x in esac`, `case x in` + newline `esac`
and the blank-line spelling run at rc 0 in both shells, while a real `;` **byte**
in that slot — `case x in; esac`, `case x in ; esac`, `case x in;; esac`,
`case x in ;;; esac`, and the same `;` written as a newline — is a syntax error
there (bash rc 2, here rc 1 with `case: ';' before an empty clause list`). The
test is on the token's **byte**, so the newline the tokenizer spells as a `;`
token stays legal (task #355's rule); and the guard covers only the **empty**
slot, so the walk's own verdicts (`case: empty pattern`, `case: missing ')'`) and
the leading-`;`-before-a-clause leniency of task #300 stay as they are. The gap
in front of the `esac` is whitespace, and the block scan splits a run's words on
spaces **and tabs** — the two bytes of the "Words and quoting" section above —
so `case x in` + tab + `esac` is the same parse as the spaced spelling, at rc 0
in both shells (task **#520**). `\v`, `\f` and `\r` break no word there, and bash
refuses those rows (rc 2, here rc 1). Pinned in `safe/fdshell/tests/case.rs`.

`for ((init; cond; step))` is bash's arithmetic loop: the three clauses are
evaluated exactly like an `((expr))` command — in the current shell, so the
assignments they make survive the loop and `$i` expands in the body (and after
it). The init runs once, the condition before every body, the step after it; a
clause written empty is a no-op and an **empty condition is true**, so
`for ((;;))` runs until its body `break`s out. The loop's status is the body's
last command, and `0` when the body never ran. `do` is required: the region is
followed by at most one real `;`, then any run of newlines, then the keyword
`do` (`)) do`, `)) ; do`, `))`+ newline, `))`+ two newlines, `)) ;`+ newline,
and the glued `))do`), and the body is the usual `do … done` block — a
here-doc inside it is re-read once per iteration. The region is read as raw
bytes, so `;`, `|`, `<<`, a quote and a newline inside it are data:
`for ((i=0;i<$(echo 3);i++))` has three clauses, and the `<<` of `1<<2` claims no
here-doc; a closed `${…}` region in a clause is expanded before the clauses are
cut, as on every arithmetic surface (task #397, see "Arithmetic" above). A word
whose bytes are exactly a keyword word **ends** at an unquoted
metacharacter — one byte set, one reserved list, read at both granularities —
so the glued `for((i=0;i<3;i++))` runs the loop as bash does (task #396).
Behind the region stands `do` — or the `{` of a **group body** (task #394:
bash's `for_action` ends with a compound list), so
`for ((i=0;i<2;i++)) { echo $i; }` runs the group as the loop's body. The group's own
rules are then the body's: its `;`-before-`}` terminator, its emptiness rule, its
trailing redirections, and the gap the tail rule allows before the opener — one
real `;`, then any run of newlines (`)) ; { …; }` and `)); { …; }` both run, and
so do `)) ;`+ newline + `{ …; }` and `))`+ two newlines + `{ …; }`). Shapes that stay open: a
word that is **not** a keyword word keeps its whole word — bash's
general break, the open work of tasks #316/#470/#422/#499. A step spaced as `i ++` is **parity**, not an open shape (task
#395): whitespace never separates an operand from its `++`/`--`, so
`for ((i = 0 ; i < 2 ; i ++)) { echo $i; }` ends like bash's, pinned in
`tests/loops.rs::c_style_for_a_spaced_step_matches_bash`. A clause count that is
not three (`for ((i=0))`, `for ((i=0;i<2;i++;))`) and any word between `))` and
`do` (`))x`, `)) 2>/dev/null`, `)) ;;`) are parse errors, as they are in bash (rc
2 there, rc 1 here) — so is a gap that breaks the rule: a second `;` (`; ;`), a
`;` written **after** a newline, and the `&` family (`&`, `;&`). A pipe behind
the body, the loop behind a pipe and a here-doc in the body stay pinned divergences
for the brace body: bash runs them, fdshell reports an error at rc 1 (#188/#192 for
the here-doc). A trailing `&` backgrounds the whole brace loop as one job since
task #705 (owner #352): the loop's body runs in the forked child and the parent
records the job — task #716 moved the wrap that produces it to the cond-list
entry's whole-list wrap. The plain group's own readings of the
two pipeline positions are parity now — a group runs as a pipeline stage since #186
(see "Functions and groups") — so what the brace body keeps from that layer is the
group **tail**'s refusal of a pipe behind `}` and task #467's stray closer, not a
pipeline split.

`break` and `continue` accept an optional loop count (`break 2`), and are builtins
whose own status is `0`: right after a loop that ends through one of them, `$?` is
`0`, not the status of the last command that ran. The status of a command is `0`
for success and non-zero for failure, so `&&` runs the next command only on success
and `||` only on failure:

```shell
make && echo built || echo "build failed"
for x in 1 2 3; do false; break; done; echo $?   # 0
```

A **function body is a loop boundary**, as in bash: a `break`/`continue` written
in one refers only to loops inside that body. With no loop of its own to act on it
is an outside-loop keyword, and the caller's loop runs every call —
`f() { echo in-f; break; }; for a in 1 2 3; do f; done` prints `in-f` three times
and finishes the loop at rc 0, reporting `'break' is not inside a loop` where bash
warns `only meaningful in a 'for', 'while', or 'until' loop` (the wording is the
accepted divergence; the rc is `0` in both shells, because the keyword's own run
succeeded). `set -e` does not fire on the call, for the same reason. An `eval`
inside the body hits the same boundary. `source` and `{ …; }` are **not**
boundaries — they share the caller's loop depth, so a `break` in a sourced file or
a group reaches the caller's loop as it does in bash. A counted signal in a body
that has loops of its own stays clamped to the **global** depth, so its remainder
escapes the boundary and is reported where bash clamps to the body's depth and
says nothing. Pinned in `tests/loops.rs`
(`break_in_a_function_body_does_not_break_the_callers_loop` and its twins,
`a_group_is_not_a_loop_boundary`, `source_break_2_exits_both_loops`).

Every loop's own status — `while`, `until` and both `for` forms — is the status of
the **last command its body ran**, and `0` when the body never ran (POSIX #2.9.3).
`i=0; while ((i++ < 3)); do echo $i; done; echo $?` answers `0` after the three
lines, and `i=0; while ((i++ < 3)); do sh -c 'exit 7'; done; echo $?` answers `7`,
because the loop reports what its body left, never the condition's own status: the
condition decides the test and nothing else. A loop whose **first** test fails
printed no body and reports `0` (`while false; do :; done; echo $?`), and a trap
action at the loop boundary does not move `$?` either ("Signals and traps"). Pinned
in `tests/loops.rs::the_loop_status_is_the_bodys_last_command`.

`set -e` treats these lists as exemptions: which failing command ends the shell
is spelled out in "Pipelines and lists" below.

### The `[[ … ]]` conditional command

```shell
[[ -f "$file" && "$name" == [a-z]* ]] && echo matched
[[ ! $v == a* ]] || echo other
```

`[[ … ]]` is a compound command recognized on the **raw statement bytes**, like
`((expr))`: its body is opaque to the statement splitters and to the tokenizer, so
`&&`, `||`, `(`, `)`, `;`, `|` and `*` inside it are data of the expression, never
separators — `[[ a == a && b == b ]] && echo both` is one conditional with its
connective inside and one outside. Its grammar is bash's: `! EXPR`, `( EXPR )`,
`EXPR && EXPR`, `EXPR || EXPR`, the `test` primaries — read from the **same**
registry `[`/`test` uses, so a primary cannot exist on one surface only — and the
pattern operators `==`, `!=` and `=`, which match with the `case` matcher:
`[^…]`/`[!…]` negation, POSIX classes and ranges, and a **quoted** pattern byte is
literal (`[[ ab == a["^"c] ]]` does not match). A word pattern has no FNM_PERIOD
rule, so `[[ .b == [^x]b ]]` matches.

Neither side is split or globs: `v="a b"; [[ $v == a* ]]` holds and `[[ f == * ]]`
leaves `f` unexpanded. The pattern side is the `case` **pattern** word (PATTERN
expansion, boundary cut, take-first), so `$@` in a pattern is the first
positional. The status is `0` when the expression holds and `1` when it does not.
A `[[ … ]]` may open a pipeline: `[[ a ]] | cat` runs as a pipeline whose first
stage is the conditional (task #823); a trailing redirect stays a parse error.

The six integer comparisons `-eq`/`-ne`/`-lt`/`-le`/`-gt`/`-ge` are registry rows
for the grammar but **not** for their operands: bash evaluates both sides
arithmetically inside `[[ ]]`, and so does fdshell, so `[[ 0x3 -eq 3 ]]` holds,
`[[ x -eq y ]]` is `0 -eq 0`, `[[ 2#11 -eq 3 ]]` holds and `x=0; [[ x++ -eq 0 ]]`
compares the pre-increment value and writes `x` back. `[`/`test` keeps the strict
decimal reading, where bash agrees with it. An operand whose arithmetic fails
reports here (`[[ 1 -eq 0/0 ]]`), as it does in `((expr))` and `let`.

`=~` matches an **extended regular expression** and fills `BASH_REMATCH`. The
right-hand side is one word read by the conditional-mode tokenizer: `|`, `{`,
`}`, `,`, `*`, `+`, `?`, `[`, `]` and `#` mid-word are word bytes, an unquoted
`(` opens a matched pair whose bytes are word bytes wholesale
(`[[ "a;b" =~ (a;b) ]]` holds), and a `)`, `&`, `<` or `>` at pair depth 0 ends
the word. A **quoted** right-hand side is the literal pattern (`[[ ab =~ "a|b" ]]`
does not match) and an unquoted `$var` is an ERE (`p="(a|b)"; [[ ab =~ $p ]]`
does). The engine is a from-scratch Thompson NFA with a priority thread
simulation, so it answers POSIX **leftmost-longest** — `[[ ab =~ (a|ab) ]]`
captures `ab`, not `a` — with `BASH_REMATCH` holding the whole match and every
group's span, a loop group keeping the last iteration's and a group that did not
participate answering the empty string. The array is cleared when the expression
does not match, is unset until the first match, shadows under `local` and refuses
a `readonly` write while the match itself still succeeds.

`-a`/`-o`, the rc of a malformed expression and an arithmetic failure inside
an integer comparison are the deliberate divergences listed in
[POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md) ("`[[ … ]]` is a bash extension").

### Functions and groups

```shell
greet() {
    local who=$1
    echo "hello, $who"
}
greet world

{ echo a; echo b; } > both.txt     # `{ list; }` groups commands in the current shell
```

A function sees its arguments as `$1..`; a group shares the surrounding
shell, so its assignments and `cd` survive it.

A function is a definition, and `unset NAME` reaches it only when no variable of
that name exists (the priority is spelled out in "Variables" above). Definitions
are global, so a name removed by an `unset` inside a function stays gone after the
call returns; a `local NAME` in that same frame is a variable, so the function
survives that one.

A group's closing `}` obeys the closer rule of "Conditionals and loops": a
statement the group opened must be terminated before it — `{ echo a }` is the
parse error `group is missing a closing brace`, `{ echo a; }` runs. The message
is the unclosed-group one because the `}` is a **keyword**, so the place rule
gates it like every other keyword (task #189, below): written behind an argument
it is word data, and the group never sees a closer. A **bare `&`** behind the
closer ends the statement the group opened: the group's span stops at it, the
scanner marks the group as one background job (the same carrier every other
block rides, task #705), and a word written behind the `&` is a statement of its
own — `{ echo g; } & echo y` runs both, as bash does. A **second** bare `&`, a
`&&`, a `|` and the `&>`/pidvar family keep their own readings.

A **subshell** `( list; )` is the same compound in a forked child (task #316):
the body runs in a copy of the shell, so its assignments and `cd` stay in the
child — the group's opposite — and `exit`/`break` inside it stop the child, never
the script (`( exit 3 )` ends the child at rc 3 while the script continues). The
closer needs **no** terminator in front of it: `( echo a )` is the accepted
spelling, and a redirection written behind the `)` is the subshell's own. A
**bare `&`** behind the closer is the same background carrier every block rides
(task #705): `( echo g; ) & echo y` runs both, as bash does. The subshell is also
a **pipeline stage** (task #749): `( echo a ) | cat` runs the body in the
stage's fork, as the `{ …; }` group's stage fold does — a pipe *inside* the
parens is the stage's own, and a redirection behind the `)` is claimed before the
pipe splits. The empty body
`( )` and the missing closer are parse errors at rc 1 (`subshell is empty`,
`'(' is missing its closing ')'`), where bash is rc 2 — the rc-1-vs-2 family.
A `(` at a **word start** is the control operator (task #750), so the **glued**
`(echo hi)` and the half-glued `( echo a)` are the compound too — the `(` ends
the word and emits its own separator token, the `)` twin — while a `(` glued
**inside** a word stays a word byte, which is what keeps `f()`, `m=(1 2)` and
`(( … ))` their own shapes. A stray `)` behind a word stays word data
(`echo a)`), where bash is rc 2.

A function's body obeys the block-body rule, the same one the arms and the
group follow: it must be a non-empty list, so `f() { }`, `f() {; }`,
`f() { ;; }`, the comment-only `f() { # c` + `}` and the multi-line `f() {` +
`}` are parse errors — `function definition body is empty`, rc 1 where bash is
rc 2 — and the definition is never made, so `f() { }; f` and `f() { }; echo
tail` run nothing; the `function f { … }` spelling follows the same rule. A
body of only the plain `&` is **not** an empty body, and a definition's body
**text** is judged when the function runs, so `f() { & }` defines at rc 0 and
its call is the parse error (bash rejects the definition outright, rc 2 — the
statement-by-statement parse rule,
[POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md#quoted-keywords-are-command-words-quoted-control-keywords-are-not)).

A definer's body may also be spelled `( … )` (task #802): bash accepts a
compound command behind the name, so `f() ( echo x ); f` runs the subshell body
at rc 0, and the body **forks** — its assignments stay in the child, where the
`{ …; }` body runs in the current shell (`f() ( v=leak; echo $v ); v=outer; f;
echo $v` prints `leak` then `outer`; the brace twin prints `leak` twice). The
body opener is the first `{` or non-filler `(` past the definer words, so the
`( )` parameter-list filler is not one (`function f ( ) { … }` keeps its
reading), a `((` arithmetic body stays out of the shape, and a definer with no
body at all keeps its `'f()' is missing its closing '}'` report. The placement
rules follow the brace form: the body's own `&&`/`||` are body data, a
mid-run definer (`true && f() ( echo x )`) claims its span, and a redirection
behind the `)` is the definition's.

A definition ends at its `}`, and a **word** written behind it is fdshell's accepted
define-and-call idiom: `function f { echo hi; } f` runs the body at rc 0
and `f() { echo hi; } $( echo x )` runs the trailing word at rc 1, where POSIX and
bash want `;`, a newline or the end of input and reject both with a syntax error at
rc 2. The `;`-twin control `f() { :; }; echo ok` runs in both shells at rc 0; the
family is pinned in
`tests/function_keyword.rs::a_definition_behind_a_trailing_word_runs_it` (task
#368). A **redirection** word behind the `}` is the one exception to "a word": it is
claimed by the definition (task #180, POSIX #2.4), stored with it, and applied at every
call — `f(){ echo f; } > a; f` files `f`, the definition itself writes nothing, and a
target naming a variable or `"$1"` is expanded when the call runs. The boundary is
pinned in `tests/redirect_scope.rs` and `keywords/function/tail/tests.rs`.

POSIX and bash put the `{` right behind the definer words, so a **redirection**
written between them is a syntax error (bash rc 2, naming the token it trips on), and
fdshell reports it at rc 1: `f() <<E { :; }`, `f() > /dev/null { :; }`,
`f() >/dev/null { :; }`, `f() <<<x { :; }`, `f() 2>&1 { :; }`, `f() &>f { :; }` and
the io-number `f() 3<<T { :; }`, each in both definer spellings, are one report each
— `'<word>' cannot be written between the function definer and its '{'` — with no
definition made and nothing else in the script run. The **trailing** form
`f(){ …; } > a` stays the accepted spelling, and it is the behaviour as well (task
#180, POSIX #2.4): the redirection written behind the closing `}` belongs to the
definition, so the definition runs as if it had none and **every call** performs it —
`f(){ echo f; } > a; f` files `f`. The claim covers redirect words only, so a quoted
operator word stays word data (task #247), a plain filler word in front of the `{`
stays the documented leniency (`function f x { …; }`), and a plain word behind the `}`
is the define-and-call idiom above. The report family is pinned in
`tests/function_keyword.rs::a_redirection_before_the_opening_brace_is_a_parse_error`
(task #433), the trailing rule in `tests/redirect_scope.rs`.

### Pipelines and lists

`cmd1 | cmd2` connects cmd1's stdout to cmd2's stdin. `;` separates
statements, `&&`/`||` gate them, and a trailing `&` turns the statement before
it into a background job (fdshell also offers the named form `cmd &>&name`,
above). `! cmd` negates cmd's exit status — zero becomes one, anything else
becomes zero — and composes with `&&`/`||`; `PIPESTATUS` keeps the
un-negated stage statuses. `time cmd` reports how long cmd
took; `timeout seconds cmd` stops it after a deadline. A list takes **one** `;`:
the doubled `;;` is the `case` clause separator and nothing else, so a stray one
anywhere in a list is a parse error — `echo a ;; echo b`, its glued
`echo a;;echo b` and its spaced `echo a ; ; echo b` are one report each, not two
statements (bash rc 2, fdshell rc 1, and nothing on the line runs — the preflight's
shape; the full rule, its two readers and its boundaries are in "Conditionals and
loops" above).

The `time` report honors `TIMEFORMAT` (bash's variable): the value is
rendered with bash's specifier set — `%%` (a literal `%`), `%[p][l]R/U/S`
(real/user/sys at an optional one-digit precision, default 3, clamped at 6;
`l` is the minutes form `MMmSS.FFs`), `%E` as real, and `%P` (the CPU
 percent, whose fraction always renders `00`). `-p` wins over `TIMEFORMAT`
(bash's order), an unset value keeps the default layout, an empty value
prints nothing, and a trailing newline is always appended. The default and
`-p` layouts round half-up like bash's `mkfmt` (task #727), including the
no-carry edge `0m0.:00s` (bash 5.3 bug #68745, fixed only in bash devel;
pinned in `format/tests.rs` and `format/timespec/tests.rs`). The `times`
builtin follows bash's `times` layout instead: two bare, space-separated
minutes-form lines — the shell's user then system time, then the reaped
children's — rendered by bash's different `print_timeval`/`timeval_to_secs`
renderer, half-up to milliseconds *with carry* (so `0m0.999s` at 999.5 ms
prints `0m1.000s`, unlike the `time` report's no-carry `mkfmt` quirk).
An invalid format
character prints a `time: TIMEFORMAT: …: invalid format character` diagnostic
and **no report at all** (bash's `internal_error` + `return`), rc unchanged.
The specifier set is exactly bash's: bash has no `%p` (processor) and no
`%L` (max RSS), so neither does fdshell (measured).

`set -e` (`set -o errexit`) ends the shell at a failing command, with that
command's own status. Three positions are exempt, as in bash: a command run in an
`if`/`elif`/`while`/`until` **condition**, any command that is part of a
`&&`/`||` list except the command following the final operator, and every
**pipeline stage but the last**. The list
exemption reaches **everything a compound in that position executes** — a
`for`/`while`/`until` body, a `{ …; }` group, an `if` then/elif/else body, a
`case` arm, a function frame, a `source`d file — so
`set -e; { false; } && echo after; echo rc=$?` prints `rc=1` and ends 0, and
`set -e; for x in 1; do false; done && echo after` runs on. The condition exemption **is**
the same execution-context flag, so it reaches everything a compound written in the
condition executes — `set -e; if { false; }; then echo yes; fi; echo rc=$?` prints `rc=0`
and ends 0 (task #491). The exemption
suppresses the exit, never the status: the list ends with the failing status,
and it ends with the list, so the next statement's failure is fatal again. A
compound that **is** the command following the final operator keeps exiting —
`set -e; true && { false; }; echo rc=$?` exits 1. The pipeline exemption is the
**fork**: every stage runs in its own subshell and errexit stays live inside it,
so a failing command in a non-final stage ends *that stage* — its own loop stops
there — while the shell sees only the last stage's status and runs on:
`set -e; for x in 1; do false; done | cat; echo rc=$?` prints `rc=0` at rc 0, and
a keyword block written *before* the pipe is read as the pipeline's first stage
(task #490). A redirection whose target cannot be
opened fails only the command, and the gate decides from that status — with
`set -e` written the shell exits, without it it runs on — at bash's parity
(task #179).

A `&&`/`||` with **no command behind it** reports, at statement level too:
`echo a &&`, `echo a && #c` and `echo a && ; echo b` print nothing at fdshell's
rc 1 where bash stops at rc 2 (task #367). The report fires **before** any part
of the list runs. Bash parses its whole input before running any of it, while
fdshell's report reaches one scan pass, so a statement that already ran stays
run: `echo z; echo a &&` prints `z` and stops at rc 1. The interactive shell
keeps buffering such a line, as "Interactive shell" below says, because the
construct is not complete; at the end of input it runs the buffer, and the
report fires there. A `&&`/`||` at the end of a physical line **does** continue
the list onto the next line, as
POSIX #2.9's AND-IF/OR-IF terminator says: the short circuit, the gate and the
list's status all span the joined lines, so `false &&` + newline + `echo b` runs
nothing and ends 1, and `true ||` + newline + `echo b` runs nothing and ends 0.
Glued (`false&&`), trailing-blank (` &&`) and leading-blank (` echo b`) spellings
join the same way; a quoted `"&&"` or an escaped `\&&` stays a word, so nothing
joins there (task #496), and `;` or the end of input ends the list (task #367). A `#`
comment tail is not part of the predicate's text, so `false && #c` + newline + `echo b`
joins too and reaches bash's answer; a comment written on one of the **middle** lines of a
joined chain keeps its own newline (the parse layer reads comment text only up to it), so the
chain splits there and `cat <<B &&` + `body` + `B` + `echo c1 && #c` + `echo c2 &&` +
`echo last` prints `body`, `c1` and `c2 && echo last` where bash prints `body`, `c1`, `c2`
and `last`. The
`set -e` exemption of the paragraph above spans the joined lines too, so
`set -e; false &&` + newline + `echo b` + newline + `echo tail` prints `tail` and
ends 0.

The rule reads **both** sides of the operator, so one that **opens** a physical line
reports: in `echo a` + newline + `&& echo y` nothing sits in front of the `&&`, and bash
rejects the line at rc 2 while fdshell reports `expected command before '&&'` / `'||'` at
the house rc 1. The report fires **before** any part of the list runs and what already ran
stays run, so that row prints `a` and ends 1 — the same shape written as the first line of a
block body, a loop body, a `case` arm, a function body or a `{ …; }` group, and through the
interactive shell, where the session reads on to its own end-of-input answer. The walk covers
a text that **begins at a physical-line start**, so an operator opening a part inside such a
text reports too (`echo a && && echo b`, `echo a &&` + newline + `&& echo b`, `false || &&
builtin true`). What stays outside is a text that begins **mid-line** — the tail of a line
whose head another mechanism claimed: a definition's body (`f() { echo hi; } && echo done`
runs in both shells at rc 0) or a here-doc region — and a text that is **only** an operator,
where both sides are blank and each rule declines it. A `#` comment on the line above does
not shield the operator either: the parse layer reads comment text only up to its newline, so
`if :; then` + `#c` + `&& echo y` + `fi` reports too (task #406).

A stage is a **command**, so the word behind a `|` starts a command and a keyword
block can be a stage: `echo a | while read l; do echo "$l"; done` runs the loop in
the stage's own fork with the upstream stage's output on its stdin, and
`echo a | if :; then echo y; fi` the `if`. The block ends at its own closing
keyword, and what is written behind it (`; echo tail`, `&& echo y`) is the next
statement; a redirection written there belongs to the block, so
`echo a | while :; do echo b; break; done > f` files the stage's output (see
"Redirection" above). A `name() { … }` definition in a stage dies with the fork:
`f() { echo f; } > a | cat` defines `f` in the stage's subshell, so the definition's
own redirection never runs in the parent and no file is created — and the call after
the pipeline answers `command not found` (bash rc 127). fdshell agrees on the file
and diverges on the answer: the definer's span claim stops at the `|`, so the
redirection is the definition's and the stage tail is a parse error (`unexpected
pipe`, rc 1) where bash forks the stage and reports the missing function. Pinned in
`tests/redirect_scope.rs::definition_tail_in_a_pipeline_stage_creates_no_file`.
One shape deviates: `time` behind the `|` is the stage's command name, not a
prefix of the block's keyword (bash rejects that line outright, rc 2). A
`{ …; }` written as a stage is parity since task #186 — the byte rule claims its
brace behind the tokenizer's pipe, the parse splitter keeps the stage one unit (a
pipe *inside* the braces is the body's own), and the group runs in the stage's fork:
`echo a | { echo b; }` prints `b` at rc 0, as bash does (see "Functions and groups"
above). Two group shapes stay pinned as they were: **two groups in one pipeline**
(`{ …; } | { …; }`), where the group builder's own tail rule answers the pipe (bash
prints `b` at rc 0), and the multi-line spelling `echo a |` + newline + `{ …; }`
(bash prints `b` at rc 0; fdshell's report is the rule below). A `|`
at the end of a line stays a hard parse error: a stage must begin on the line
that opens the pipe, so `echo a |` + `while :; do :; done` is rejected where
bash runs the loop.

A stage's **name** resolves through the same order a plain command uses: a user
function first, then the builtin tables, then `PATH`. So `f(){ echo hi; }; f | cat`
prints `hi` at rc 0, and `f(){ echo a; }; g(){ cat; }; f | g` runs a function in
each of the two forks. The stage's fork is a **subshell**, so what a function
changes there dies with it: a `cd`, an assignment or an `exit` written in the body
leaves the parent's working directory, variables and life alone — bash's stage
subshell behaves the same, and `f(){ exit 3; }; cat | f; echo rc=$?` prints `rc=3`
in both. The `builtin`/`command` prefixes bypass functions (POSIX #2.4), and so do
the handlers a plain command runs in the parent before forking — `cd`, `read`,
`set --`, `wait`, `eval`, `alias`, `export`, `local`, `exit`, … — which a stage runs
in its own fork (task #381): what they change dies with the fork there too, so
`cd sub | cat; pwd` prints the directory the stage started in,
`export E=1; echo a | export E=2; echo "$E"` prints `1`, and a stage's `exit 3` is
the pipeline's code only when the stage is its last one. What stays outside a stage
is what has no builtin at all — the parse-level commands of "Builtins" above — and
the forked table answers `builtin` first, so `echo a | builtin cd sub` reports
`"cd" is not a shell builtin` at rc 1.

`PIPESTATUS` is the array of the last pipeline's statuses, one element per stage,
in stage order — and a single command counts as a pipeline of one, so the array is
**never** empty. It is set after **every** command, not only after a pipeline, so
the read on the line below prints the status of whatever ran last:
`true | false` then `printf "[%s]" "${PIPESTATUS[@]}"` prints `[0][1]`, `false`
alone prints `[1]`, and a `:`, a `for` body, a `{ …; }` group, an `if`, an
assignment or a command substitution give the one element of their own status. A
signal death is `128 + signal`, so `true | bash -c 'kill -INT $$' | true` prints
`[0][130][0]`. `$?` stays the **last** element, which is the reference decorator's
shape: `--status=$? --pipestatus=${PIPESTATUS[*]}` prints
`--status=1 --pipestatus=0 1` after `true | false`.

The name is answered by the array store, so every read of "Parameter expansion"
applies to it: `[idx]`, `[@]`/`[*]` with the **two join rules**
(`"x${PIPESTATUS[*]}y"` is `[x0 1y]` with a space `IFS`, `[x0,1y]` with `IFS=,`
and `[x01y]` with `IFS=`, while `"x${PIPESTATUS[@]}y"` is `[x0][1y]`), and
`${#PIPESTATUS[@]}` counts the stages. It is **not** bash-readonly — `readonly -p`
does not list the name — writes simply land nowhere, silently at rc 0
(`PIPESTATUS=x`, `=(a b)`, `[0]=9`, `+=(7)`): the array is regenerated after the
write command, and that is what makes a write unobservable. `unset` takes nothing
away, `export` puts no `PIPESTATUS=` row in a child's environment, and `set -u`
treats the name as always set — an unresolved `[idx]` still bails, naming the whole
`PIPESTATUS[9]`. Four things diverge from bash: `local PIPESTATUS=q` wins inside a
bash function; bash's `set` and its bare `export` list the name while fdshell's
print the stores only (`export -p` agrees at nothing); and the arms that read the
store rather than the parameter layer — the bare `${#PIPESTATUS}`,
`$((PIPESTATUS))` and the indirect `${!PIPESTATUS}` — answer the store, which
holds nothing for the name (the rule task #651 states for `RANDOM`).
The word-carrying forms answer through the shared lookup, both spellings, so the
name is set for them and they print element 0 (or their word) at parity. Pinned in
`tests/pipestatus.rs`.

A `#` at the start of a word comments out the rest of its **physical** line, so
no `&&`/`||` written inside it splits a list: the rule reaches a keyword block's
closing keyword (`while :; do echo a; break; done # c && echo y` prints `a`
alone, and the mid-run block `true && while :; do :; break; done # c && echo y`
prints nothing), and the gate of a short-circuited `||` ends at the comment's
newline — `true || if :; then :; fi # c ; echo tail` never resumes inside the
comment and runs nothing. The rule reaches a here-doc operator on a
comment-terminated line too: `cat <<Q # c` + `body` + `Q` prints `body`, because
the comment's newline is where the body starts and the line keeps its own region.
A `#` inside a word (`echo a#b`) is data.

### Signals and traps

`trap [action [condition …]]` keeps the shell's action table, and four forms are the
whole grammar: an action with one or more conditions registers it for each condition
(the action is a command string and the shell runs it itself, so `eval`'s rules apply
to it); an action, or a bare `-`, with **no** condition is a usage report at status 2;
`''` as the action is the ignore **disposition**; and no action at all prints the
table. Conditions are processed one at a time, so a bad one is reported at status 1
and the conditions before it stay registered; no report aborts the shell.

```shell
trap 'echo bye' EXIT    # runs at every exit path, at most once per shell
trap 'echo hit' USR1    # runs at the next command boundary after the signal
trap '' INT             # the ignore disposition: the signal is consumed
trap - USR1             # back to the kernel's own action
trap                    # the list form
```

`EXIT` and `0` are **one** slot — POSIX's two spellings of the same condition — and its
action runs before the process ends on every exit path, `exit n`, a natural end, a
script's EOF, the REPL's EOF, with the status the shell asked for winning. A signal
action is never run by the handler: the handler records the signal and the action runs
later, at a command boundary, which is what keeps the handler async-signal-safe (the
dash/bash pattern). `$?` is saved before an action and restored after it, so an action
cannot change what the shell sees (POSIX, Austin Group #1602); inside itself it sees the
status the shell held when it was invoked, and its own commands change that live. Loop
control and `exit` raised inside an action propagate like anywhere else.

The list form is the inverse of the parser, so `eval "$(trap)"` re-inputs exactly what
was printed: the `--` marker, the `'\''` quoting and the `SIG`-prefixed name spelling
all exist for that round trip, the quoting shared with the `alias` printer and the
signal-name table with the parser. Conditions print in ascending signal number, which
puts `EXIT` first; POSIX's null action prints as its own line (`trap -- '' SIGINT`) and
a reset condition prints no line.

`SIGKILL` and `SIGSTOP` are the pair whose results POSIX leaves undefined: bash accepts
them silently, fdshell rejects them — for both spellings of each — at status 1.

**The entry rule.** POSIX XCU 2.15: in a non-interactive shell, a signal ignored on
entry cannot be trapped or reset, "although no error need be reported". fdshell refuses
silently at status 0 — no registration, no `sigaction`, no diagnostic, and the condition
stays ignored. Its inherited set is **not** empty the way bash's is, because Rust's own
runtime ignores `SIGPIPE`, so `trap 'x' PIPE` is refused here where bash traps it, and
the set is a snapshot taken once at startup, since after the first `trap` the process
disposition is no longer the one the shell started with. bash *lists* the inherited
ignore and honours a reset on it, so the list line and the reset are measured
divergences and fdshell's silence at status 0 is what is pinned.

**The `signalfd` overlap.** A signal that is both `signalfd`ed and `trap`ped belongs to
the fd. `signalfd` blocks its signals in the process mask (`sigprocmask(SIG_BLOCK)`,
which is how it receives them at all), and a blocked signal is never delivered to an
installed handler: the fd becomes readable and the trap action cannot run while the
block holds, whichever of the two was registered first. The table entry survives and is
still printed — the mask decides delivery, not registration. `EXIT` is not a signal, so
its trap runs on the exit path even while another signal is blocked.

**What a caught signal does to a blocked read.** The handler is installed without
`SA_RESTART`, so a signal caught while the shell is blocked in a read answers `EINTR`,
and every read site must answer that on its own: the chunked loop is shared
(`safe/fdshell/src/fd_read.rs`) and the *policy* is the parameter, not the loop body. The
`$( … )` capture read and the `read` builtin **resume** — the capture keeps the bytes it
already has, and `read` takes the line that arrives after the action ran (bash's rule,
measured 2026-11-17: `a_signal_during_the_capture_read_keeps_the_bytes`,
`a_signal_during_a_blocking_read_restarts_it`). The `read -t` poll resumes as well, with
the time that is left, so a peer that stalls past the deadline still times out — and the
timeout's status stays each shell's own rule (fdshell 1, bash 128+SIGALRM;
`a_signal_during_the_read_poll_restarts_it`). `source`'s file read and the `$_` handoff
socket **report** the errno and stop, as they have always done.

**What crosses into a subshell.** POSIX XCU 2.12 resets *trapped* signals in a child
process, and bash follows that for its subshells. fdshell's pure-fork children — a `$(…)`
capture, a background job, a `wait` arm — keep both the disposition (kernel inheritance)
and the table (the copy-on-write copy of the shell state), so a trap **does** cross into
them and the action runs there. An **exec'd** child starts fresh — `exec` resets
handlers and ignored signals stay ignored — which is where both shells agree.

`ERR` and `DEBUG` are out of scope: ksh extensions, not POSIX conditions, so fdshell
answers its invalid-condition report at status 1 where bash registers them and runs
them. `errexit` itself is `set -e`, under "Pipelines and lists" above.

Pinned in `safe/fdshell/tests/trap.rs`: the entry rules
(`an_entry_ignored_condition_is_refused_and_stays_ignored`,
`an_entry_ignored_reset_is_refused_and_stays_ignored`,
`the_inherited_ignore_is_refused_silently`), the `signalfd` overlap
(`a_blocked_signal_goes_to_the_signalfd_not_the_trap` and its four neighbours), the
crossing (`a_trap_crosses_into_a_forked_subshell` and
`a_backgrounded_builtin_reads_dev_null_before_the_signal`), and the bash-verified matrix that
runs registration, delivery, the `$?` rule and the `EXIT` path in one script.

### Aliases

```shell
alias ll='ls -l'
unalias ll
```

Expansion is **not** gated to the interactive shell: fdshell expands aliases
in **every** input mode — the REPL, `-c`, a script file — so `alias e=echo; e
hi` prints `hi` at rc 0 where bash answers `e: command not found` at rc 127
(POSIX XCU `alias`/Alias Expansion substitutes in the interactive shell, and
bash gates the non-interactive case behind `shopt -s expand_aliases`; its `-c`
string is parsed up front, so `shopt -s expand_aliases; alias e=echo; e hi`
stays unexpanded there too). The `expand_aliases` option is on by default and
is the user's control: `shopt -u expand_aliases` opts out, and since fdshell
runs each statement as it reads it, a mid-script `shopt` toggle applies from
the next statement on. Pins:
`tests/alias.rs::expansion_is_not_gated_to_interactive_accepted_divergences`,
`tests/alias.rs::a_mid_script_shopt_enable_takes_effect_on_later_statements`.

A **quoted** command word is never aliased, and fdshell's command-not-found
code is 1, not bash's 127 — a shell-wide convention documented at
`tests/quotes.rs::alias_body_round_trips_a_span`. So `alias ls=x; ls` reports
the resolve layer's error naming `x` at rc 1, where bash runs the real `ls`
(task #471).

### Interactive shell

Run with no arguments, fdshell prompts with `fdshell> ` and reads one logical
input at a time; a construct that is not complete — an open block, an
unbalanced quote, a dangling `&&`/`||`, or a here-document whose body has not
arrived — continues under the `> ` prompt until it closes. A here-document's
body lines are read as continuation lines, **including inside a closed
single-line keyword block**: `for x in a; do cat <<T; done` + `{a,b}` + `T`
buffers the two body lines and prints `{a,b}`, like bash. A group body's
here-document (`{ cat <<T; }`) buffers its body lines the same way and the
buffer runs with the body attached, printing `{a,b}` — the prompt trail and the
output are byte-ident to the keyword-block rows.

A construct opened **mid-run** — `true && { …`, `true && while :; do …`,
`echo a | while :; do …`, `true && f() {` — is incomplete the same way and
buffers under `> ` until its closer arrives: the scan skips such a span inside
its run, so it is the scan's record of the missing closer, never an open block,
that keeps the prompt reading. `true && while :; do` + `echo hi` + `break` +
`done` buffers the three continuation lines and runs as **one** statement,
printing `hi`. A run-start group whose **own** brace closed but whose tail group
did not buffers too — `{ echo a; } && { echo b` (task #401) — because what the
prompt reads is the **statement's** closedness, not the construct's own. The
divergence is what happens at end of input: fdshell executes the buffer it has,
so `echo a; true && { echo g` and `{ echo a; } && { echo b` print `a` and report
`group is missing a closing brace` (rc 1 in a script), where bash parses the
whole line first, runs nothing, and exits 2 — the REPL's rc-1-vs-2 family. A
brace at the very end of input **in command position** joins this family since
task #402 — the byte rule counts the missing byte as an opener boundary, so the
run-start `{`, the mid-run `true && {` and the arithmetic `for`'s
`for ((…)) {` buffer, and the EOF answer is the family's own report (the scan
level's missing-closer for the run-start shapes, the parse layer's for the
 mid-run one, bash naming `{` at rc 2). What stays answered at once is the
 glued/brace-expansion set (`{echo`, `{;`, `{a,b}`, `{}`) and an
 **argument-position** brace (`echo {` prints `{`) — the callers'
 command-position rule keeps those words, in bash and here. A final line with
 **no terminating newline** joins the family too (task #807):
 `printf 'echo x' | fdshell` runs `x`, because bash's readline hands the
 EOF-terminated line to the parser, and only an EOF over an **empty** buffer
 ends the shell — so an incomplete tail (`printf 'if true; then' | fdshell`)
 reports its parse error at rc 0 like every other EOF buffer.

End of input is the `ignoreeof` policy (`set -o ignoreeof`, `set -i`, on by
default when stdin is a terminal): on a **terminal** an EOF prints
``use `exit' to leave`` and the shell keeps reading, so a stray Ctrl+D is
harmless; on a **pipe or file** — script input — the same EOF prints the hint
once per read and the shell exits 0, because a pipe's EOF repeats and
ignoring it would print the hint forever. bash exits 0 silently on that same
pipe (its non-interactive `set -i` is a `set: -i: invalid option` error, so a
bash script never reaches the policy); fdshell keeps the hint, the only
observable that shows the option took effect.

Tab is the completion key (task #647): the editor asks a **provider** — an object-safe
seam whose signature is exactly the buffer, the cursor and the word under the cursor —
and runs the policy on its answer. The three answers are measured against bash 5.3.9 on a
real pty (2026-11-24): **one** candidate is inserted verbatim over the word region, the
trailing space bash adds being the *provider's* append character; **several** add nothing
on the first Tab and print as a list on the **repeat** Tab on the same word, each entry
padded to the longest + 2 columns; **none** adds no byte at all, because bash's default
`bell-style` is `none` — the bell is not a byte the editor emits. The word is the run
**ending at the cursor**, broken by readline's default break set kept whole, so `f a=b` +
Tab completes `b` and the line becomes `f a=beta ` (measured). The engine — matching a word
against a source, the longest common prefix, `menu-complete`, epics #199/#200's daemon
answer — plugs in as another provider under `src/completion/`, **without touching the
editor**; `src/repl/complete.rs` is the input-**completeness** check (is the construct
closed?), a different feature the two never merge with. The rows
(`src/repl/line/editor/tests.rs::one_candidate_replaces_the_word_region`,
`several_candidates_list_on_the_repeat_tab`, `no_candidate_adds_no_byte_at_all`,
`a_word_after_a_break_byte_is_the_word_measured`,
`the_word_ends_at_the_cursor_and_the_tail_stays_measured`) pin fdshell's stream; the seam's
own shape is pinned by `src/completion/tests.rs`. On a **prompt** pty a typed Tab *is* the
completion key (task #643 put the session on the read path): the provider is consulted, and
the null one answers no candidates with bash's measured no-op — no byte, no bell — so
`echo a<tab>b` runs as `echo ab`
(`tests/repl.rs::a_typed_tab_on_a_prompt_pty_is_the_completion_key`), exactly as bash's
readline runs the same typing. The canonical shape — the kernel expanding the Tab so the
printed line reads `a b` — is what the path looks like with no editor on it at all, off a
terminal.

### Prompt-time expansion

A prompt is expanded **after** its escape decoding — bash's PROMPTING order — by
**parameter expansion**, **command substitution**, **arithmetic expansion** and
**quote removal**, and the whole stage is gated by the `promptvars` shell option,
which is **on** by default:

```shell
v=V
PS1='[$v|${v}|$(echo hi)|`echo bt`|$((1+1))] '
shopt -s promptvars   # default — draws [V|V|hi|bt|2]
shopt -u promptvars   # draws [$v|${v}|$(echo hi)|`echo bt`|$((1+1))]
```

`PS1` and `PS2` both go through it. Only the run's own bytes are scanned, and
only the **decoder's** products among them: a `\044` or an fdshell-only `\x24`
decodes to a live `$` and expands, while a value provider's answer — `\a`'s bell,
`\d`'s date, `\u`'s username — is pasted verbatim and never re-scanned, and the
decoder's own escape `\$` is not a trigger (`\$v ` draws `$v `). `\` before
`` $ ` " ' \ `` is a quote operator and loses its own byte; before anything else
it keeps it.

`PS4` — the xtrace prefix — goes through the same pipeline **at every trace line**
(bash re-expands it per use), and the `promptvars` shopt gates it exactly as it
gates `PS1`/`PS2`. Two rules are `PS4`'s own, both measured against bash 5.3.9: the
off-terminal rule belongs to `PS1`/`PS2`, so `PS4` expands and draws in `bash -c`;
and a non-toggling `\[…\]` marker escape contributes **nothing** to `PS4`, where
the two prompts draw readline's `\001`/`\002` byte (`a\]b` draws `ab`, while
`a\001b` keeps its byte in both).

Two `PS4` answers differ from bash, deliberately. `${BASH_SOURCE}`,
`${BASH_LINENO}` and `${BASH_COMMAND}` are bash-maintained per trace line there and
ordinary variables here, so an unset one expands empty — `PS4='[${BASH_COMMAND}] '`
traces `[] echo hi` where bash traces `[echo hi] echo hi`
(`tests/xtrace.rs::bash_command_in_ps4_expands_empty_here`). And a `$( … )` inside
`PS4` runs in a forked child that traces its own command, so such a `PS4` prints a
line per nested level where bash prints one
(`tests/xtrace.rs::a_command_substitution_in_ps4_runs_per_line`).

`PS0` (bash ≥ 5.1) is the third variable through the same pipeline and the only one of
the four that is not a prompt: after reading a complete input line and before its
command runs, its value is **expanded** — through this stage, under the same
`promptvars` shopt — and **displayed**, not executed. bash's `NEWS` entry says
"executed"; `man bash`, bash's `eval.c` and the measured behavior all say displayed, and
the difference is observable: `PS0='echo FROMPS0'` prints the text `echo FROMPS0`, and
`$?` survives the display (`tests/repl.rs::the_exit_status_survives_ps0`). It goes to
**stderr** as bash writes it, with **no trailing newline**, and there is **no default
string** — unset and set-empty both answer nothing, so the default `PS0` is a no-op. Its
display runs **before** the command counter moves, so its `\#` shows the number of the
command it accompanies
(`tests/repl.rs::ps0_shows_the_number_of_the_command_it_accompanies`), and blank lines
are not commands: they get neither a display nor a count. The interactive-only gate is
`PS1`/`PS2`'s — nothing off a terminal — and so is the marker policy: a stray `\[…\]`
keeps its readline byte exactly as bash's display does, while a **toggling** pair is
consumed as a record split here, where bash's raw display prints its two bytes
(`tests/repl.rs::a_toggling_marker_contributes_no_bytes_in_ps0`).

Three `PS0` answers differ from bash, and the pins record fdshell's: a **parse error**
is reported **after** the display (bash shows no display for a line it cannot parse —
`tests/repl.rs::ps0_shows_before_a_parse_error_is_reported`), the verbose echo follows the
display because fdshell echoes at execution time (bash echoes at read time, so its echo
comes first — `tests/repl.rs::ps0_shows_before_the_verbose_echo`), and `$?` after a
`$( … )` inside `PS0` is the substitution's status — the expansion stage's rule, shared
with `PS1`/`PS2`, where bash keeps the command's own status
(`tests/repl.rs::a_command_substitution_in_ps0_runs_per_use`).

Nothing else expands here: **no tilde expansion**, **no pathname expansion**, **no
field splitting** — `~ `, `* `, `a  b `, `a;b `, `a|b ` draw verbatim — and quote
characters are **data**: they survive and they do not protect, so `"$v" ` draws
`"V" `. `$*` joins with the first `IFS` byte and `$@` **space**-joins (`IFS=,`, two
positionals, `[${*}|${@}] ` draws `[a,b|a b] `), and fdshell's own `%name` fires
here too: `[a%CWD] ` draws the fd variable's number, where bash draws `%CWD`.

A **failing** expansion — `set -u` and an unbound `[a$nope] `, an unclosed `$( `
or `$(( ` — is reported on stderr, the prompt is drawn as its **unexpanded** text,
and the shell keeps reading: a prompt can never end a session. The capture limit
applies to a prompt's `$( … )` exactly as it does anywhere else (`MAX_CAPTURED`,
`set --stdout-capture-limit`); in the prompt path an over-cap substitution follows
the same rule, report and keep prompting.

The cost is one **fork per prompt drawn** for every `$( … )` or backtick in a
prompt — arithmetic and parameters stay in-process — so a prompt with a command
substitution forks each time it is drawn. Measured on this host 2026-11-27 (32
cores, load 8–18 during the session): an in-process expansion — a parameter plus
arithmetic — is **on the floor**, a prompt that forks costs **≈0.85 ms per
prompt** and **≈1.8 ms** once a run is long enough for the harness to stop
dominating it (1000–2000 prompts), and that is the fork **with the capture
path**; execing a real program on top of the fork adds nothing measurable. A
pre-prompt hook that runs a **builtin** is on the floor, the same hook running an
external command — a fork and an exec with no capture — costs **≈0.3 ms** at 201
prompts (**≈1.2 ms** at 2000), and the duration name's two clock reads are on the
floor, exactly as its section says. Only the delta between two harness runs is
pinnable — medians over 13 runs of 201 prompts through a pty harness, spreads in
task #657's attachments, and the harness's own fixed cost is ~99% of a 201-prompt
absolute; see LESSONS: "A test that measures wall-clock under load cannot pin the number"
Keeping those resident is epic #199's question; epic #198's width math reads the
**expanded** record, since the bytes drawn are the expanded ones.

That question is answered **defer**, on criteria fixed before measuring: implement
now only if the fork dominates what a real decorator pays per prompt, and it does
not. A decorator that reads its config and scans the path on every call costs
**≈22 ms per prompt** on this host, of which the fork-and-capture number above
(~1.8 ms) is ~8% and its per-call config read ~3% — the sensitivity of the
single-call floor to a default-sized config — so the resident shape saves the
small part and pays only for a decorator that **caches state**, a different claim,
one epic #200's fd contract would have to carry. The protocol itself is cheap: one
`sendmsg` + `recvmsg` round trip measured **≈55 µs**, ~30× under the fork, and the
`SCM_RIGHTS` fd attached to it is free within the spread. What the numbers add is
the caveat: the readiness convention runs every ready arm in a **forked child**
(≈330 µs per round trip, 6× the syscall pair), so only a server that blocks in
`recvmsg` keeps the win. A daemon's costs are not per-prompt ones — lifecycle (a
dead daemon answers *nothing*, where a killed fork keeps the bytes it printed), a
protocol spec that does not exist yet while the primitives do, and the
EOF-completion rule below, since a resident server is by definition a holder that
never closes and prompt completion then leans on the task that owns making that
stall cheap. The init script (epic #201 / #635) runs either way, and what would
flip this record is a decorator that caches.

fdshell's accepted divergences from bash for this layer, all owned by task #623,
each pinned by the row named after it: the identity escapes `\s`, `\v`, `\V` and the
default `PS1` draw **fdshell's own program name and version** (`fdshell-0.1.0$ `
where bash draws `bash-5.3$ ` — `tests/repl.rs::default_prompt_is_drawn_on_a_terminal`,
`src/repl/prompt/value/shell/tests.rs::s_follows_the_program_name_and_its_setter`,
`src/repl/prompt/value/shell/tests.rs::v_and_full_version_draw_the_crates_own_version`);
off a terminal `\l` draws its **escape text** where bash prints `tty`
(`src/repl/prompt/value/shell/tests.rs::a_pipe_stdin_has_no_tty_name_so_the_escape_stays_literal`);
`\!` counts the **history list** plus one and `\#` counts the commands this session ran,
so the two answer the same number only while the list is empty — which is what the row
pins, since it sets no `HISTFILE`; once the list is not empty they split, exactly as bash's
numbers do (`tests/repl.rs::the_command_counter_counts_commands_and_no_blank_line`,
`tests/history.rs::the_two_counters_split_once_the_list_is_not_empty`); `\xHH` is
**fdshell's extension**, bash measuring `\x41` literal (task #616's decision D1,
`tests/repl.rs::a_hex_escape_in_the_prompt_is_drawn_as_its_byte`); `\D{…}` is
**unrecognised** here, so its escape text is drawn where bash renders its strftime
value (`tests/repl.rs::an_unrecognised_brace_escape_is_drawn_as_its_text`); `\w` and
`\W` answer the **provenance `cd` recorded** and draw their escape text when it names
no path, where bash draws its logical `$PWD`
(`tests/repl.rs::an_origin_without_a_path_draws_the_escape_text`,
`src/repl/prompt/value/cwd/tests.rs::the_home_prefix_becomes_a_tilde`); a **decoded NUL
reaches the prompt**, where bash's prompt writer drops the byte
(`tests/repl.rs::a_decoded_nul_is_drawn_as_a_nul`,
`src/repl/prompt/render/expand/tests.rs::a_nul_splits_the_run_and_is_pasted`); and a
failing expansion is reported in **fdshell's report style** — the shape above is
bash's, the words are not (`tests/repl.rs::nounset_in_a_prompt_reports_and_keeps_the_shell`).
Nothing here decodes escapes for a prompt it did not draw: the decoder serves the four
drawers `PS1`, `PS2`, `PS4`, `PS0`, and `PS3` is read by the `select` loop
instead (task #870: bash's `select` reads `PS3` and defaults it to its `#? `
menu prompt, printed verbatim on stderr, fresh each iteration).

The **display width** of a prompt adds its own accepted divergences, owned by task
#640 (epic #198), each pinned by the row named after it: an escape sequence inside a
counted run contributes **0 columns** where bash counts its bytes — the starship
#7435 defect class (`src/repl/prompt/width/tests.rs::an_sgr_sequence_is_zero`,
`src/repl/prompt/width/tests.rs::a_non_sgr_csi_is_zero`,
`src/repl/prompt/width/tests.rs::an_incomplete_csi_cut_short_by_an_esc_is_measured_first`,
measured against bash 5.3.9 on 2026-11-23); the width tables are exactly the ranges
the boundary rows pin (ASCII/Latin-1 one column, combining marks zero, East Asian
Wide/Fullwidth two, invalid bytes one per byte), and codepoints off the lists — the
whole supplementary plane — answer one column where bash answers two
(`src/repl/prompt/width/tests.rs::a_supplementary_codepoint_counts_as_one`); there is
no UAX #29 grapheme clustering and no new dependency; and a decoded NUL inside a
counted run counts **one** column
(`src/repl/prompt/width/tests.rs::a_decoded_nul_in_a_visible_run_is_one`). Byte values
the width math owns; the cursor unit and the redraw are #642's.

The input side of epic #198 decodes the bytes a terminal sends, and a well-formed
UTF-8 sequence is **one** key — the same unit the width math counts, so the two
layers never disagree about where a character ends — while a byte that is not part
of one is **its own** key, the byte-fallback rule above. The C0 band and DEL are
reported **by byte value**: Tab is `Ctrl+I`, Enter is `Ctrl+M`, Backspace is `DEL`
on most terminals and `Ctrl+H` on others, and `ESC` is `Ctrl+[`, so the bytes cannot
tell which key was pressed and the policy layer binds byte values, exactly as
readline builds its keymap
(`src/repl/line/keys/tests.rs::tab_and_carriage_return_keep_their_byte_values`,
`src/repl/line/keys/tests.rs::del_is_byte_named_and_the_byte_below_it_is_not`,
`src/repl/line/keys/tests.rs::a_decoded_surrogate_is_not_a_character`). Named keys
are only the exact spellings the decoder lists — the four arrows, `ESC [ H` and
`ESC [ 1~` for Home, `ESC [ F` and `ESC [ 4~` for End, `ESC [ 3~`, `ESC [ 5~`,
`ESC [ 6~`, and a lone `ESC`, decided when the source says nothing more is coming
(`src/repl/line/keys/tests.rs::the_four_arrows_are_named`,
`src/repl/line/keys/tests.rs::a_lone_escape_is_decided_at_the_end`,
`src/repl/line/keys/tests.rs::an_escape_split_across_two_reads_completes_the_key`).
**Everything else the escape grammar recognizes is unknown** and passes through as
literal bytes, one key per byte — readline's documented default, since
`skip-csi-sequence` is unbound by default and an unbound CSI inserts its stray
characters into the editing buffer. Measured against bash 5.3.9 on 2026-11-24,
bash *drops* an unknown `\e[E` because its own keymap binds the CSI prefix, inserts
a mouse report's payload characters (`echo a\e[MABb` runs as `echo aABb`), and
consumes a bracketed-paste marker to draw the paste in reverse video — those are
bash's *bindings*, not its decoder's answer, and fdshell binds nothing yet, so
`ESC [ 1;5D`, `ESC [ 2~`, `ESC [ 200~` and a mouse report each answer their own
bytes (`src/repl/line/keys/tests.rs::a_modified_csi_is_unknown_to_the_named_table`,
`src/repl/line/keys/tests.rs::a_bracketed_paste_marker_is_an_unknown_sequence`,
`src/repl/line/keys/tests.rs::a_mouse_report_ends_at_the_final_byte`). Bracketed
paste, mouse reporting and the string sequences (OSC/DCS/SOS/PM/APC) stay out of
v1 for one reason: they need a payload or terminator state the v1 grammar does not
have, and the pass-through rule already gives them an honest answer. A second `ESC`
always starts a new sequence, so an incomplete run answers its own bytes first
(`src/repl/line/keys/tests.rs::a_second_escape_starts_a_new_sequence`), and the
decoder keeps nothing to itself across a read: the bytes it did not take go back to
the stdin buffer the line reader and the `read` builtin share
(`src/repl/line/keys/tests.rs::the_shared_buffer_answers_before_any_syscall`,
`src/repl/line/keys/tests.rs::what_the_decoder_did_not_take_goes_back_to_the_buffer`,
`src/repl/line/keys/tests.rs::nothing_rests_in_the_decoder_at_a_yield_point`).

The prompt session (task #643) is what the REPL's read path is on a terminal. It enters raw
mode at the **start of one prompt** — `VMIN=1`/`VTIME=0`, no `ISIG`/`ICANON`/`IXON`,
no `ECHO`, `OPOST`/`ONLCR`/`IEXTEN` left alone (`IEXTEN` keeps Ctrl+`V` working as the
driver's `VLNEXT` quote) — and restores the terminal **before the line is handed
on**, on every exit: the accept, the end of input, a degraded termios read, a failed restore,
and the `exec` line that replaces the shell
(`tests/repl.rs::termios_is_the_baseline_after_a_line_that_runs_a_child`,
`tests/repl.rs::termios_is_the_baseline_when_the_session_execs`,
`src/repl/line/session/tests.rs::the_restore_happens_on_every_exit`). Everything the prompt
layer forks — a command substitution in `PS1`, and `PROMPT_COMMAND` at the seam this
section's last part binds — run before raw mode is entered, so no forked child inherits it;
if a hook ever moves inside the session it must restore first. From the first key the
**editor owns the echo** — the kernel's is off — and the accept's newline is the session's own
byte, rendered as CRLF by the terminal's `ONLCR`
(`src/repl/line/session/tests.rs::the_accept_newline_is_the_sessions`,
`tests/repl.rs::the_echo_is_the_editors_on_a_tty`). Bytes are fed to the decoder **one at a
time** so the putback stays bytes; the poll is asked only when the decoder still holds
undecided ones, and what it answers decides whether the feed continues or `finish()` speaks
(`src/repl/line/session/tests.rs::a_lone_escape_is_decided_when_the_poll_says_nothing_is_ready`,
`src/repl/line/session/tests.rs::an_unterminated_escape_waits_for_the_next_read`). The signal
and flow-control keys are ordinary keys now that the driver no longer consumes them, and three
of them are bound on their byte value, because bash binds them there too — its `bind -p` does not
list `C-c` at all, readline answers that key itself. Ctrl+`D` is `delete-char-or-eof`: the
**empty** line's EOF half came with #643 and has not moved (the editor decides the emptiness, the
session decides the EOF), and the other half deletes the unit under the cursor — while at the end
of a line with text there is nothing under it, so the key is silent, the editor's bell being off,
and the line runs
(`src/repl/line/editor/tests.rs::ctrl_d_on_an_empty_line_is_the_callers_eof`,
`src/repl/line/session/tests.rs::ctrl_d_on_a_line_with_text_is_still_a_noop`,
`src/repl/line/editor/tests.rs::ctrl_d_deletes_the_unit_under_the_cursor`,
`tests/repl.rs::ctrl_d_deletes_the_unit_under_the_cursor_and_nothing_at_the_end`). Ctrl+`L` clears
with this box's terminfo `clear` — `\E[H\E[2J`, both ANSI-standard, so members of the hardcoded
set — and repaints the prompt, the buffer and the cursor
(`src/repl/line/editor/tests.rs::ctrl_l_clears_and_repaints_the_line`,
`src/repl/line/editor/tests.rs::ctrl_l_with_the_cursor_mid_line_repaints_and_returns_to_it`,
`tests/repl.rs::ctrl_l_clears_and_repaints_the_prompt_and_buffer`). Ctrl+`C` is the one key whose
answer the editor does not own: it answers a **flag**
(`src/repl/line/editor/tests.rs::ctrl_c_is_the_sessions_answer_not_the_editors`) and the **trap
table** decides — the ignore form is silence and the line continues, the default and an action are
the caret, the newline, the action and `$?` 130, with the buffer abandoned — measured against bash
5.3.9 on this host 2026-11-25. The decision is pinned in-process
(`src/interrupt/tests.rs::the_table_answers_for_int_and_the_answer_is_the_decision`,
`src/interrupt/tests.rs::the_struck_answer_sets_the_number_bash_measures`,
`src/interrupt/tests.rs::the_raise_goes_through_the_handler`), the order at the session
(`src/repl/line/session/tests.rs::ctrl_c_ends_the_prompt_when_the_policy_answers_struck`,
`src/repl/line/session/tests.rs::ctrl_c_is_silent_when_the_policy_answers_silence`,
`src/repl/line/session/tests.rs::ctrl_l_bytes_reach_the_wire_through_the_write_seam`), and the
whole shape on a real pty
(`tests/repl.rs::ctrl_c_at_an_empty_prompt_is_the_shells_answer`,
`tests/trap.rs::a_trapped_ctrl_c_echoes_the_caret_then_runs_its_action`,
`tests/trap.rs::an_ignored_ctrl_c_adds_nothing_and_the_line_continues`). The caret and the newline
are the session's own bytes, written while raw mode still owns the screen, and the trap runs
**after** the restore: no forked child may inherit raw mode. Ctrl+`S` and Ctrl+`Q` stay at the
map's insert default — flow control is off in raw mode, so those two bytes are only ever keys —
and the binding table is pinned as a set
(`src/repl/line/editor/tests.rs::the_map_names_the_keys_its_owners_bind`).

What this layer does is keep the terminal: it hands the terminal to the job it puts in
the foreground and takes it back when the job stops or finishes, and it gives every job its
own process group — task #18, "Job control: the terminal, the groups, `fg` and `bg`" above —
so a Ctrl+`C` during a foreground job's run is the kernel's to route: it goes to the job's
group, and the shell sees its own `SIGINT` only when it holds the terminal itself. Off job
control a child stays in the shell's group, which is what bash does there too, and the
prompt session's rules above are the whole story. A `SIGINT` **delivered** while the shell
waits at the prompt is where fdshell
and bash part ways: the blocked read is not interrupted (measured 2026-11-25), the handler only
flags, and the action runs at the next command boundary while the typed line survives — recorded in
`POSIX_COMPATIBILITY.md`, and no row here asserts child-side signal delivery.

No session runs at a `read -p` prompt — nothing there takes raw mode — so the terminal `read -p`
hands back is the terminal it found (`tests/read.rs::a_read_p_prompt_leaves_the_tty_cooked`).

The editor core (task #642) is a **pure state machine — keys in, bytes out**: the
buffer is the decoder's own key-units and the cursor is a **unit index**, so a
movement never re-derives the UTF-8 rule and the geometry and the prompt width ask
the width module the same question per unit — a wide codepoint moves the cursor two
columns (`src/repl/line/editor/tests.rs::a_wide_char_moves_the_cursor_two_columns`),
a byte-fallback byte one (`src/repl/line/editor/tests.rs::a_byte_fallback_unit_counts_one_column`).
The primitives it emits are **hardcoded** — `\x08`, `\x1b[C`, `\x1b[A`/`\x1b[B`,
`\r`, `\x1b[K` — because the crate is `no_std` and has no terminfo: those five are
what bash emits on this host and every ANSI terminal understands them, `TERM=dumb`
and the Linux console included. **Insert-char and delete-char are not** among them,
being the pair a dumb terminal may lack, so every edit is one algorithm: move to the
first changed column, reprint the tail, erase what the tail left, move to the cursor.
bash's byte stream is therefore the *layout* oracle — where the cursor lands, where
the line wraps — and never the byte oracle: where the streams differ it is bash's
insert-char or its own cost optimizer. Two layout facts are measured, not inferred:
a terminal that answers `0` columns lays out at **80**
(`src/repl/line/editor/tests.rs::a_zero_size_terminal_is_the_measured_eighty_columns`),
and the last column of a row is the **pending wrap** — the cursor is already on the
next row
(`src/repl/line/editor/tests.rs::the_row_boundary_at_exactly_the_screen_width_is_the_pending_wrap_measured`).
The kill ring holds **ten** slots, measured on this box on 2026-11-24
(`src/repl/line/editor/tests.rs::the_ring_holds_the_measured_ten_slots_and_drops_the_oldest`);
consecutive kills accumulate into one slot, newest text first, and typing between
kills does not end that — a cursor movement does
(`src/repl/line/editor/tests.rs::consecutive_kills_accumulate_newest_first_measured`).
Raw mode, the read loop and the poll policy are the session's (task #643); Tab is bound
here, to the completion seam (task #647, the paragraph above); Ctrl+D, Ctrl+C, Ctrl+L and
the history are their owners' bindings, and a key nothing is bound to here does nothing
(`src/repl/line/editor/tests.rs::a_key_the_owner_binds_does_nothing_here`).

The size the shell **reports** is data as well: one `TIOCGWINSZ` answer, cached in
the shell state as bash's own last-answer pair (`src/winsize.rs`), and written into
the stores that already own visible names so the existing child-environment path
ships it — `COLUMNS` and `LINES` are **exported**, which bash does not do
(`POSIX_COMPATIBILITY.md`). The cache is invalidated at exactly two points: the
session's seed, where the shell already asks whether stdin is a terminal, and the
command boundary the trap table uses, and only while `checkwinsize` is on — on by
default in both modes, measured on this box on 2026-11-24
(`src/options/tests.rs::checkwinsize_is_on_by_default_and_has_no_short_flag`).
A `0 x 0` answer never overwrites a real size: the layout default is a seed-time
rule
(`src/winsize/tests.rs::a_zero_answer_after_a_real_size_keeps_the_previous_numbers`),
and a user's own assignment survives a boundary that saw no change
(`src/winsize/tests.rs::an_answer_that_matches_the_cache_leaves_a_user_assignment_alone`).
No draw runs a syscall: the editor's width arrives as data, a width that moved
repaints through the redraw path
(`src/repl/line/editor/tests.rs::a_narrower_screen_repaints_the_whole_line`), and a
width that did not move is the pair that keeps it quiet
(`src/repl/line/editor/tests.rs::a_screen_width_that_does_not_change_adds_nothing`).
SIGWINCH is **recorded**, not handled — the handler only flags, and the same consumed
mask serves a `trap … WINCH` action and the shell's own re-read
(`tests/winsize.rs::a_trap_on_sigwinch_and_the_shell_both_get_the_mask`).

The **history list** (task #644) is the structure epic #198's prompt escape already
reads. Every submitted logical input becomes **one entry**, kept as it ran —
verbatim, except a line that history expansion changed, which is stored **expanded**
(measured; that layer is the section below) — in submission order, oldest first,
bounded by `HISTSIZE` — unset answers the
compiled **500**, `0` records nothing at all, and a negative or unparseable value bounds
nothing (`src/history/tests.rs::the_default_bound_keeps_the_newest_end`,
`src/history/tests.rs::zero_records_nothing_and_a_bad_number_bounds_nothing`); an
assignment made mid-session trims the list that is already there, keeping the newest end
(`src/history/tests.rs::an_assignment_trims_the_list_that_is_already_there`). A blank
input is recorded in neither the list nor the command counter, and a run whose stdin is
not a terminal records nothing, as bash's does
(`src/history/tests.rs::a_non_interactive_run_records_nothing`). `HISTCONTROL` is read
live from the variable and its words are separated by **colons** only, unknown words
inert: duplicates are recorded by default, `ignoredups` skips a line equal to the one
**before** it, `ignorespace` skips a line starting with a space, and `ignoreboth` is the
two together (`src/history/policy/tests.rs::duplicates_are_recorded_by_default`,
`src/history/policy/tests.rs::the_table_reads_words_separated_by_colons_and_ignores_the_rest`,
`src/history/policy/tests.rs::ignorespace_skips_a_line_that_starts_with_a_space`).
`ignorespace` cannot fire on a single-line input here, because the REPL trims what it
reads — the only accepted divergence the policy layer owns.

`↑` is the newest entry and `↓` walks back down one entry per key, back to the **bottom
slot**: the line that was there before the first movement, an empty one included, and
Enter runs whatever the buffer holds then (both measured). The cursor lands at the end of
a recalled line, so Enter submits the whole thing; at either edge the key does nothing
(`src/history/policy/tests.rs::up_from_the_bottom_is_the_newest_entry`,
`src/history/policy/tests.rs::down_walks_back_to_the_bottom_slot_and_past_it_does_nothing`,
`tests/history.rs::recall_walks_the_list_and_the_run_is_recorded`).

`HISTFILE` is read **once, at startup**, and written **once, at exit** — after the `EXIT`
trap, whose own output saw the old file (measured) — and never per command. With
`histappend` off, which is bash's default in both the interactive and the `bash -c` shape
measured, the file is rewritten **from the list**, the startup read's own lines included;
with it on the file keeps its content and gains only the entries added during the session
(`src/history/file/tests.rs::the_default_replaces_the_content`,
`src/history/file/tests.rs::histappend_appends_only_this_sessions_entries`). A file whose
name was not `HISTFILE` at startup is left alone by the default and written by
`histappend` (`src/history/file/tests.rs::a_file_it_did_not_know_at_startup_stays_and_nothing_to_write_stays_untouched`).
`HISTFILESIZE` unset means no cap, `0` answers an empty file, and a number keeps its
newest lines; the four names are never seeded, so `set` prints none of them until they are
set — bash's bare startup `set` does print `HISTSIZE=500` (measured on bash 5.3.9 on this
host 2026-11-25, and the divergence) — while the values themselves answer as measured
(`src/history/vars/tests.rs::the_four_names_are_not_seeded`,
`src/history/vars/tests.rs::histsize_answers_the_default_when_unset_and_the_number_otherwise`).
A file fdshell creates gets mode `0600`, an existing file keeps its own mode, every entry
line ends with a newline, and the cap counts **entries** where bash counts file **lines** —
the two differ only for an entry holding a newline, since a multi-line input is stored
**verbatim** where bash rewrites its newlines to `"; "` (measured; the other accepted
divergence of this layer) — pinned by
`src/history/file/tests.rs::every_entry_line_ends_with_a_newline_and_the_cap_keeps_the_newest`
and `tests/history.rs::the_file_cap_keeps_the_newest_lines`. Bash is silent about every
file failure — an unwritable file, a directory, a missing path — so fdshell is too: the
write is best-effort and reports nothing
(`src/history/file/tests.rs::the_policy_answers_through_the_file_layer_too`,
`tests/history.rs::end_of_input_writes_the_list_at_the_end`).

Two things epic #198 decided to leave out of this layer: `Ctrl+R` incremental search
(decision 4) and the `history` builtin and `fc`, which consume the list and are task
#649's — the next section.

### The list's commands: `history` and `fc` (task #649)

`history` reads the list in **its own numbering** — one line per entry, the number
right-aligned in five columns, two spaces, then the entry's bytes, oldest first
(`src/intercept/history_cmd/display.rs`,
`tests/history.rs::history_lists_the_list_in_the_numbers_the_arms_draw`), and
`history n` prints the **last** `n` entries with their own numbers
(`…::history_with_a_count_prints_the_newest_end`). The mutators are the list's own, and
none of them restates the entry policy — recording, `HISTSIZE` and `HISTCONTROL` stay in
`src/history/`, and `-s` and both read paths append through the same door the REPL uses
(`src/history/commands.rs`):

* `history -c` clears the list **and resets the session's append boundary to 0**, so a
  write after it carries only what comes later
  (`src/history/commands/tests.rs::clear_clears_the_list_and_resets_the_boundary`,
  `tests/history.rs::history_clear_resets_the_append_boundary`);
* `history -d N` removes the entry with that displayed number and renumbers the rest,
  leaving the boundary alone and clamped to the new length; `-d N-M` is a range and
  `-d -N` counts back from the end
  (`…::delete_removes_one_entry_and_clamps_the_boundary`,
  `tests/history.rs::history_d_deletes_one_entry_and_renumbers`);
* `history -s WORDS` drops the command's own entry and appends the operands joined with
  one space, through `HISTCONTROL`, and leaves the boundary where it was (measured: an
  append after it never re-appends a startup line); with **no operands** it leaves the list
  alone, which is bash's own answer
  (`…::push_replaces_the_command_entry_with_the_joined_operands`,
  `…::push_leaves_the_boundary_alone_so_the_append_set_is_the_sessions`,
  `…::push_without_operands_leaves_the_list_alone`,
  `tests/history.rs::history_s_appends_one_joined_entry_through_the_policy`);
* `history -w`/`-a` write the whole list / append the entries from the boundary on — and
  `-a` **advances** the boundary, so a repeat appends nothing twice, while `-w` over an
  empty list still truncates the file to 0 bytes and `-a` with nothing to append creates
  nothing, both as bash does
  (`…::write_to_writes_the_list_and_append_writes_the_session`,
  `…::append_advances_the_boundary_so_a_repeat_appends_nothing_twice`,
  `…::write_over_an_empty_list_truncates_and_append_creates_nothing`);
* `-r`/`-n` read the file in as new entries, `-n` skipping the lines the startup read
  already brought — bash skips the file's first `history_read` **lines**, so an entry
  holding a newline diverges from it the way the exit write's own count does
  (`…::read_from_reads_the_file_and_n_skips_the_read_lines`,
  `tests/history.rs::history_w_and_a_write_the_list_and_the_session`,
  `tests/history.rs::history_r_reads_and_n_skips_the_read_lines`). A failed write or read
  is the command's (rc 1, where bash is silent), and an unset or empty `HISTFILE` answers
  `history: HISTFILE: parameter null or not set`
  (`…::read_from_reports_a_missing_file`,
  `…::histfile_name_reads_the_name_and_answers_none_for_an_empty_one`).

`fc` is the edit-then-run loop: it takes the entries the operands name (the newest one
other than its own by default), writes them to a `$TMPDIR` file at mode 0600, runs the
editor as a **foreground child**, and runs what the editor left — each line echoed to
**stderr** as it is read, then history-expanded, recorded as **one entry per line** and
run, with the last one's status as the command's (`src/intercept/fc_cmd.rs` and its
submodules; `tests/history.rs::fc_edits_the_newest_entry_and_records_one_entry_per_line`
pins the file byte-for-byte against bash). An editor that exits nonzero leaves `fc` at rc 1
and runs nothing, and with `FCEDIT` and `EDITOR` both unset the editor is `vi`
(`…::fc_answers_the_editor_rows`). An **empty edit** answers rc 0 and an **empty list**
still gets an editor and an empty file, both as bash answers
(`tests/history.rs::an_empty_edit_answers_zero_and_runs_nothing`,
`tests/history.rs::fc_on_an_empty_list_still_runs_the_editor`,
`src/intercept/fc_cmd/tests.rs::an_empty_edit_runs_no_line_and_answers_false`). Out-of-range
operands **clamp** the way bash clamps them (POSIX: a first operand past the end becomes the
oldest entry, a last one the newest), and a specification that finds nothing answers
`fc: no command found` (`src/intercept/fc_cmd/tests.rs::an_out_of_range_specification_clamps`,
`the_defaults_take_the_newest_end`, `a_reversed_pair_walks_from_the_newest_end`); an edited
line whose designator finds nothing prints its message and the loop goes on
(`…::a_line_whose_designator_finds_nothing_reports_and_the_loop_goes_on`). The edit file
is named with a random suffix (not a pid and counter) and, after the editor runs, the
re-read is fd-validated — the re-opened file must be the created file itself or a regular
file owned by the effective uid, opened without following symlinks — with the content read
from that fd (`src/intercept/fc_cmd/edit/validate.rs`,
`tests/history.rs::fc_symlink_swap_refuses_and_runs_nothing`).

The accepted divergences, all of them subsets: `history -p` (expansion print) is #21's
surface and `--help` is the invalid-option row; a count word after a flag word is bash's
`too many arguments` while a count after `-c` is ignored, and the mixed rows
(`history -s foo -c`) follow fdshell's precedence (a file flag, then `-s`, then `-c`,
then `-d`) rather than bash's own order; `fc` reads **numbers only** — no `-s`, no
`old=new`, no string specification — and answers `no command found` for anything else;
`fc -l` numbers entries `1...len` where bash carries a `history_base` that grows with the
trimmed entries (the list's own numbering is #644's); `fc`'s re-read refuses a swapped-in
symlink, directory, or foreign-owned file at rc 1 and runs nothing where bash follows the
name and runs whatever it finds (`tests/history.rs::fc_symlink_swap_refuses_and_runs_nothing`,
`src/intercept/fc_cmd/edit/validate/tests.rs::a_foreign_owned_regular_file_is_refused`); and bash's `history` listing prints
the `history` command's own entry too, which fdshell does as well because its record point
is the same one bash's is. The **status** of the usage class differs too: bash answers rc
**2** for `history -x` and `history abc` (and rc 1 for `-an` and `-d 9`, which fdshell
matches), while fdshell answers **1** for both through the same `parse error` frame the
`sendmsg`/`timeout` intercepts use (`src/intercept/dispatch.rs`) — the frame's headline is
part of that precedent, and matching bash's 2 would need a variant per command.

### History expansion on the interactive line (task #21)

`!!`, `!n`, `!-n`, `!string`, `!?string[?]`, `!#`, `!$`, `!^`, `!*` and `^old^new` expand on the
interactive path (`src/history/expand.rs` and its submodules), each carrying the word designators
`:n`, `:$`, `:^`, `:*`, `n-m`, `n-$` and the modifier chain `:h`, `:t`, `:r`, `:e`, `:q`, `:x`, `:s`,
`:gs`; every rule in the layer is one measurement of bash 5.3.9 on this host (2026-11-30) and of bash
5.3.20 (2026-12-05, a seeded list and one designator per session for everything the word grammar
owns), from the event numbers the startup read brings
(`src/history/expand/tests.rs`) through the masks — single quotes, escape pairs, a word-start `#`, a
`!` before whitespace, `=` or `(` — to the quick substitution's own rules
(`src/history/expand/quick/tests.rs`). The two grammars meet once: a name run stops at the
punctuation they own (`- : $ * % ^ # @` and `. = , ! ? / ~ [ }`) and the tail parses from there
(`src/history/expand/scan/tail/tests.rs`). Words are whitespace runs with their source bytes kept —
a quoted span, an escape pair, a `""` span, a backtick run or a `$( … )` stays one word — and the
break set is the tokenizer's, so a lone `;` is a word of its own (`src/history/expand/words/tests.rs`);
a pick that lands past the end, a reversed range or one running past the end names the designator as
typed, colon included (`src/history/expand/words/select/tests.rs`). The chain runs left to right on
the **whole selection as one string**, with one exception: the quoting steps quote the final text, so
only the last quoting shape in the chain survives (`src/history/expand/modifiers/tests.rs`,
`src/history/expand/modifiers/geometry/tests.rs`), and a substitution takes any single-byte
delimiter, whose last one may be left off — then its new part runs to the end of the line. `!#` is
the arm that names no entry: the line being typed, as far as the designator has reached, its bytes
kept as typed (`src/history/expand/designate/tests.rs`,
`tests/history.rs::the_current_line_designator_answers_the_line_so_far`). An arm whose run is empty
opens the grammar to the end of the word and names no event, so bash's answer stands: `echo !-x`,
`echo !?%` and `echo !-` each answer `event not found`, the message naming the whole word
(`src/history/expand/scan/tests.rs::an_empty_run_opens_the_grammar_to_the_word_end`), and an empty
`old` — bash's `^^` form, or an empty `:s//x/` — answers `no previous substitution`
(`src/history/expand/quick/tests.rs::the_two_answers_when_nothing_matches`,
`src/history/expand/modifiers/tests.rs::the_substitution_steps`). The gate is the `histexpand` option
(`set -H`, `set +H`, `set -o histexpand`), seeded **on a terminal only** like `ignoreeof`, so a pipe
and a `-c` run stay inert (`src/options/tests.rs`,
`tests/history.rs::the_piped_and_c_runs_are_inert`). A designator that finds nothing runs nothing,
records nothing and leaves `$?` alone
(`tests/history.rs::a_failed_designator_runs_nothing_and_moves_nothing`), and a **bad word
specifier** is the same nothing at the word layer
(`tests/history.rs::a_bad_word_specifier_runs_nothing_and_moves_nothing`); a changed line is printed
before it runs, and the list stores the expanded text
(`tests/history.rs::the_arms_expand_and_the_list_stores_the_expanded_text`).

Five measured divergences are accepted. A **multi-line** input — a block, a here-doc — is read whole,
so the print of a changed line lands after the read, where bash prints each line as it reads it
(`tests/history.rs::a_block_line_expands_before_the_block_runs`); the storage side of the same fact,
bash's `"; "` rewrite, is the divergence above. A heredoc's **delimiter line** is not body data here —
the region the scan hands over ends at its start — so a designator on it expands, and `cat
<<!FOUNDSTART` with `!FOUNDSTART` under it prints and stores both lines rewritten, where bash prints
and stores only the command line and keeps its delimiter line verbatim
(`src/history/expand/tests.rs::the_line_at_a_regions_end_is_the_delimiter_line`); the run's effect is
the same on both shells, since the rewritten delimiter no longer matches the word and both report the
unclosed here-doc. A **failing middle line** drops the whole input here: bash reads a line whose
designator finds nothing, reports it and runs the rest of the construct without it, while fdshell runs
nothing and records nothing — but a line it had already changed keeps its print, and that print lands
before the message (`tests/history.rs::a_failing_line_keeps_the_print_of_the_line_before`). A **byte
the modifier chain does not know** stops the designator here, and its bytes are copied verbatim:
`echo !1:1:2` answers word 1 with the `:2` kept and runs it, where bash reports its own
`2: unrecognized history modifier` and runs nothing
(`src/history/expand/tests.rs::a_byte_the_chain_does_not_know_is_copied_verbatim`), and
`echo !1:gx/a/x/` answers the event whole with the rest kept, where bash reads a lone `g` as a
modifier of its own and applies the `x` that follows
(`src/history/expand/scan/tail/tests.rs::a_letter_the_chain_does_not_know_stops_it`).
`HISTSIZE=0` bounds what
the list *records*, so the list expansion reaches still holds the previous row and `!!` answers it,
where bash empties the list and answers `event not found`
(`tests/history.rs::histsize_zero_answers_the_previous_event`). And the names stay names: the option
table has no `no`-prefix rule and `histexpand` is not a `shopt` name, so both answers are the options
layer's existing messages, worded as fdshell words them (`tests/history.rs::the_names_stay_names`).

### The pre-prompt hook: `PROMPT_COMMAND`

bash ≥ 5.1 runs the value of `PROMPT_COMMAND` as a **command list** just before it draws the
primary prompt, and fdshell runs it the same way — the only name in the prompt-time namespace
that is *executed*; `PS0` and the prompts are displayed (`PS0` is expanded and printed, never
run, and LESSONS: "`PS0` is displayed, not executed, and its drawer answers are measured per
stream"). The runner is the one a typed line uses, once per value, in bash's order: the array
form's elements by numeric index, and the scalar as element 0 of the same variable
(task #422's one namespace) — `PROMPT_COMMAND='echo scalar0'` then
`PROMPT_COMMAND[1]='echo e1'` prints `scalar0` first
(`tests/repl.rs::the_array_form_runs_its_elements_in_index_order`). A sparse store runs only
the elements it has, and an empty element runs nothing
(`src/repl/prompt/command/tests.rs::a_sparse_store_answers_only_its_elements`,
`src/repl/prompt/command/tests.rs::an_empty_element_runs_nothing`). Unset answers nothing, and
a value set to the empty string answers nothing and leaves `$?` alone — bash requires a
non-null value — so no fork happens for it either
(`src/repl/prompt/command/tests.rs::unset_answers_nothing`,
`src/repl/prompt/command/tests.rs::a_set_empty_value_answers_nothing`).

The gate is the prompt layer's own: the hook runs **only in an interactive shell**, in both
shapes — off a terminal nothing runs, and an inherited value in a `bash -c` run answers
silence on either stream, measured on both sides
(`tests/repl.rs::the_hook_runs_only_in_an_interactive_shell`,
`src/repl/prompt/command/tests.rs::the_gate_is_the_cached_interactive_flag`). The
`promptvars` shopt gates the *expansion*, not the hook: with it off the hook still runs while
`PS1` draws its stored text (`tests/repl.rs::promptvars_off_does_not_gate_the_hook`,
`src/repl/prompt/command/tests.rs::promptvars_does_not_gate_the_hook`).

The hook sits **ahead of** the byte pipeline, so nothing about the record changes. Everything
the hook prints is on the stream, on a line of its own, after the previous command's output
and immediately before the prompt it precedes — bash's layout measured identical — and those
bytes are never counted in the prompt's width, while a `$( … )` inside `PS1` is
(`tests/repl.rs::the_hooks_printed_line_lands_before_the_prompt_it_precedes`,
`tests/repl.rs::the_hooks_printed_bytes_never_join_the_prompt_record`). A blank line is
skipped and the shell prompts again, and that prompt runs the hook too; nothing runs before
`PS2` (`tests/repl.rs::a_blank_line_gets_its_own_hook_run`,
`tests/repl.rs::the_hook_does_not_run_before_the_continuation_prompt`). The hook runs in the
expansion stage, before the prompt session enters raw mode, so no forked child inherits it: a
hook that prints `stty -g` answers the termios snapshot the prompt draws
(`tests/repl.rs::a_hook_child_answers_the_termios_snapshot_the_session_found`).

What the hook is given is the previous command's status: at its first line `$?` and
`${PIPESTATUS[*]}` answer the command and the pipeline that came before it — the save-first
idiom the reference decorators use (`_status=$?` as the hook's first line) works on both
shells (measured 2026-11-26; `tests/repl.rs::the_hook_is_given_the_previous_command_s_status`).
Where the two part is what happens **after** the run: bash puts both values back, so its
prompt's own expansion still reports the previous command, while fdshell lets the hook keep
what it changed and `PS1`'s `$?` answers the hook's last command — the divergence, and the
reason a decorator that needs the status must save it inside the hook instead of relying on
the prompt.

A failing element is reported and the shell keeps prompting — a prompt can never end a
session — and the next element still runs; a failing command is reported by the runner and a
failed parse by the hook's own report-and-continue, and bash tells the same story in its own
words (it names the token and echoes the failing text) and runs on too
(`tests/repl.rs::a_failing_hook_is_reported_and_the_shell_keeps_prompting`,
`tests/repl.rs::a_failing_hook_command_under_errexit_keeps_prompting`). The hook is a run, so
an `exit` inside it ends the shell, on both sides.

`set -e` decides through the existing layer and this adds nothing to it: bash ends the shell at
a failing hook command, while an interactive fdshell prompts on, exactly as it prompts on after
a failing typed line (`tests/repl.rs::a_failing_hook_command_under_errexit_keeps_prompting`).

### The decorator's bounds: failure modes, the capture budget, the bound

A prompt decorator — what a `$( … )` inside `PS1` runs — has five ways to end, and fdshell states
what each one draws. The rules are the prompt layer's because the prompt layer is the layer that
detects them; the pty rows in `tests/repl.rs` are the end-to-end pins and the layer-level facts they
rest on are in `src/cmd_subst/tests.rs` and `src/repl/prompt/render/expand/tests.rs`.

**A decorator that exits non-zero draws exactly what it printed**, empty output included, with no
fallback to the default prompt and no keeping of the previous prompt, and nothing is reported: an
exit code is the shell's convention, not an error (`dispatch_builtin`'s rule). The status lands in
`$?` through the existing expansion-stage rule — `tests/repl.rs::a_decorator_that_exits_nonzero_draws_what_it_printed`
pins the drawing and the silence, and the `$?`/`PIPESTATUS` ordering belongs to the hook section
above (task #653). **An empty prompt is legal**: a decorator that prints nothing draws no bytes at
all and the shell keeps prompting
(`tests/repl.rs::a_decorator_that_prints_nothing_draws_an_empty_prompt`). bash agrees on both.

**The budget is bytes** — the configured capture limit (`set --stdout-capture-limit`, default
`MAX_CAPTURED` = 64 MiB) — not display columns: an ANSI-heavy decorator is long in bytes and short
on screen, because the width math counts display while the cap counts bytes
(`src/cmd_subst/tests.rs::max_captured_is_64_mib`). A decorator must stay inside the configured
limit, and the over-cap rule stands as the prompt-time-expansion section states it — report, draw
the prompt as the unexpanded text, keep prompting — on the `$( … )` in `PS1`
(`tests/repl.rs::an_over_cap_command_substitution_keeps_the_shell`); on the same shape inside
`PROMPT_COMMAND` the report converts instead (task #771): the hook runs on past the failing
command and the element completes on its last command
(`tests/repl.rs::an_over_cap_capture_in_the_hook_is_reported_and_the_prompt_keeps_drawing`).

**A decorator killed by a signal keeps the bytes it printed before it died, and its status carries
the signal half** — `128 + n`, the rendering `$?` shows too
(`src/state/shell_arrays/pipestatus/tests.rs::a_signal_death_renders_as_128_plus_n`). Here fdshell
parts from bash, which is silent: the prompt layer **reports** the killed run, draws what the
decorator printed and keeps prompting, because the detecting layer owns the message — the same shape
as the set-`u`, unclosed and over-cap rows, and the report rides one error variant
(`tests/repl.rs::a_decorator_killed_by_a_signal_is_reported_and_draws_what_it_printed`,
`src/repl/prompt/render/expand/tests.rs::a_run_whose_substitution_was_killed_reports_the_variant`).
The report is keyed on the *rendering*, so a decorator that exits with a number in the band is
reported too — the layer cannot tell them apart and neither can `$?`
(`src/repl/prompt/render/expand/tests.rs::only_the_band_and_the_bound_report`).

**Completion waits for EOF from every holder of the capture pipe.** A decorator that leaves a holder
open — its own background child, a forked probe — holds the prompt until that holder exits, and the
straggler's own bytes join the answer: the order pins the gate, no wall clock
(`tests/cmd_subst.rs::completion_waits_for_every_holder_of_the_capture_pipe`,
`tests/repl.rs::a_decorator_that_leaves_a_holder_open_answers_after_it_exits`). So: **bound the
decorator call.** `timeout` bounds the decorator *process*, and it kills only its direct child — a
grandchild holder is not bounded by it — so a runtime that may leave holders open must not be
captured synchronously: background it (`cmd &>&x;`) and bound the rounds with the `wait … after N`
arm, the shape the event-case recipe above already prescribes
(`tests/wait.rs::an_answered_decorator_that_wont_close_is_answered_by_the_after_arm`, with the arms
in `src/wait/tests.rs::after_arm_fires_when_nothing_ready` and
`src/wait/tests.rs::ready_fd_arm_suppresses_after`). The shell must not sit forever on a decorator
that answered everything but will not close; task #28 owns making that stall cheap.

**The bound itself:** a hung decorator bounded by `timeout` returns at the deadline and the shell
keeps prompting (`tests/repl.rs::a_hung_decorator_bounded_by_timeout_keeps_prompting`), and a
timeout-killed decorator is **reported**, like the signal death — the `timeout` builtin keeps
coreutils silence (its contract; `tests/timeout.rs` pins rc only), so the report is the prompt
layer's and covers the signal half and the bound's status together
(`tests/repl.rs::the_timeout_bound_reports_the_decorator_it_killed`). Plain, non-prompt runs stay
bash-silent on every one of these shapes, and the split is pinned by the `-c` rows
`tests/cmd_subst.rs::a_signal_death_keeps_the_printed_bytes_and_the_signal_half` and
`tests/cmd_subst.rs::the_timeout_bound_answers_124_through_the_capture`.

One grammar trap shared by rows and decorators: inside a prompt `$( … )` quote characters are data
and do not protect, so `$$` and `$PPID` there answer the **main shell's** values, not the
substitution child's — a decorator that addresses a pid that way can kill the shell that is drawing
it (`src/repl/prompt/render/expand.rs`'s module doc, the #620 grammar).

### Command duration: `$CMD_DURATION`

fdshell records, in-process, the span of the input the REPL just ran: a start stamp
taken when the run begins (after `PS0`'s display, where bash's `DEBUG` stamp lands too)
and an end stamp when it finishes, whatever the run returned. That span is the number
the decorator protocol consumes as `--cmd-duration=<ms>`, and it is answered as
`$CMD_DURATION` — whole milliseconds, plain decimal, no sign. bash gets the same number
from a `DEBUG` trap — or `PS0` plus `starship time` on ≥ 4.4 — because neither half can
compute a span inside the shell, so the reference shape pays **two forks per prompt**
plus an epoch start stamp in the environment (`STARSHIP_START_TIME`). fdshell pays two
`clock_gettime` reads, and the init script that consumes this reads a variable.

The name is fdshell's own — it spells the protocol flag, and fish already has this exact
semantic — so no bash-compat claim is made for it. Both stamps come from the **monotonic**
clock, which never runs backwards: a wall-clock jump cannot distort the number, and
bash's realtime epoch-stamp shape has no second name here (the consumer reads a duration,
not a stamp). The value reaches the prompt layer through the stores, so the existing
expansion pipeline answers `$CMD_DURATION` in `PS1`/`PS2`/`PS4`/`PS0` for free, exactly
as `COLUMNS`/`LINES` reach prompts.

Where the mechanism parts with the trap shape is measured, not argued (2026-11-26):
a **multi-command line is one span** (`sleep 0.1; sleep 0.1` answers the sum; bash's
per-command trap re-stamps, so its number is the last command alone); **a blank line
runs nothing**, so nothing is written and the name keeps the value the last real command
left (bash's number grows by the idle time — its stamp is still the last command's
start); and **the value is complete before `PROMPT_COMMAND` runs** — that is what makes
it readable *by* the hook — while bash's number at hook time is time since the hook's
own first command, because its `DEBUG` trap fires per command including the hook's.

The empty cases, pinned: the **first prompt of a session** has nothing to show, so the
name is unset and expands empty; under `nounset` the name is reported when a run
references it as unset (the existing prompt rule — and once any run has happened, the
window closes before the next prompt, so prompts draw the number that run left). A user
assignment lands in the store like any other assignment and stays visible until the
next run overwrites it; `unset CMD_DURATION` takes it away and the next run repopulates.
The write is the store row only: `export -p` lists nothing for it and a child's
environment has no row (the `PIPESTATUS` precedent — a consumer script passes the value
as an argument). Non-interactive runs (`-c`, script files) never write it.

The duration is the span **the shell waited**, and nothing about how the run ended moves
it: a Ctrl+`C` during a command answers the window from stamp to the moment the shell
noticed, exactly like a clean exit (bash reports `130` for the death; fdshell's status
bookkeeping on that path is its own and the number does not care). A `&` job is the same
rule at the other end: the shell did not wait, so the number is the fork, not the
child's runtime. No row here asserts an exact millisecond — sub-millisecond runs answer
`0` — and every window row blocks in a syscall, never a CPU burn.

Pins: `src/cmd_duration/tests.rs` (`both_stamps_or_nothing`, `the_span_is_end_minus_start`,
`the_answer_is_a_plain_decimal`, `the_write_lands_in_the_store_not_the_export`,
`the_answer_does_not_care_how_the_run_ended`) and `tests/cmd_duration.rs`
(`the_first_prompt_of_a_session_has_no_number`,
`the_prompt_draws_the_number_the_last_command_left`,
`a_blocked_syscall_lands_in_the_window`, `a_multi_command_line_is_one_span`,
`a_blank_line_writes_nothing`, `the_hook_reads_the_span_of_the_command_before_it`,
`a_signal_death_is_the_span_the_shell_waited`,
`a_backgrounded_command_is_the_time_the_shell_waited`,
`a_piped_repl_run_writes_and_a_c_run_never_does`,
`nounset_reports_the_unset_name_and_the_prompt_keeps_drawing`). The init script that
consumes the number is a separate story; this section is the mechanism.

### Keymap: `$KEYMAP`

The editing mode the decorator's `--keymap` flag reports (task #673) is the line layer's
state, written at the prompt boundary as the store row `$KEYMAP` and handed to
`starship prompt` as `--keymap=$KEYMAP` (`safe/fdshell/init/starship.fdshell:50`). The
mechanism is the [`$CMD_DURATION`](#command-duration-cmd_duration) one exactly — a
per-boundary write that is complete before `PS1` expands and before `PROMPT_COMMAND`
runs, the store row only (no `export -p` row, no child row), a user assignment winning
until the next boundary and `unset` repopulated the same way — and unlike
`$CMD_DURATION` there is **no first-prompt gap**: the write precedes the first
expansion, so `set -u` never sees the name unset. Non-interactive runs (`-c`, script
files) never enter the read loop and never write it.

The vocabulary is bash's and zsh's `$KEYMAP` spelling — `viins` for the insert mode,
`vicmd` for the normal one — because that is the pair starship's `character` module
matches. **The value is invisible in today's render**, measured on this host 2026-12-16
against starship 1.28.0: upstream collapses `STARSHIP_SHELL=fdshell` to `Shell::Unknown`,
so every keymap value draws the insert symbol, and only `STARSHIP_SHELL=zsh` with
`--keymap=vicmd` draws the normal one. The supplier is therefore honest and becomes
render-visible only when upstream adds `Shell::Fdshell`
([STARSHIP_UPSTREAM.md](STARSHIP_UPSTREAM.md) §2.1); the proof of delivery is the
**argument** reaching the decorator, not a difference on the wire.

The mode is live (#775): a lone `ESC` selects the normal mode and the insert-entry
keys `i`/`a`/`A`/`I` select insert (with `a`/`A`/`I`'s cursor placement), so the
write reports the **current** mode — `vicmd` when normal. The mode persists across
prompts (bash's `set -o vi` rule): its home is the shell state, read into each
prompt's editor and written back on every transition, while the write site and the
reported vocabulary stay where they were. The mode keys are live unconditionally —
there is no `set -o vi` gate. In normal mode other printable keys insert nothing;
the full vi command set is a follow-up.

Pins: `src/repl/line/keymap/tests.rs` (`the_reported_values_are_the_keymap_spellings`,
`the_write_lands_in_the_store_not_the_export`,
`a_user_assignment_is_repopulated_by_the_next_boundary`,
`unset_then_a_boundary_restores_the_row`, `the_write_reports_the_current_mode`),
`src/repl/line/editor/tests.rs` (the mode-key rows: `escape_switches_to_normal…`,
`i_enters_insert_at_the_cursor…`, `a_enters_insert_past_the_unit…`,
`capital_a_enters_insert_at_the_end…`, `capital_i_enters_insert_at_the_start…`),
`src/repl/line/session/tests.rs` (`a_lone_escape_is_decided…`,
`a_prompt_started_in_normal_keeps_letters_noop_until_i`,
`escape_in_normal_writes_no_second_mode`), `tests/starship_init.rs`
(`the_prompt_holds_the_decorator_call`) and `tests/starship_pty.rs`
(`the_keymap_reaches_the_decorator_as_an_argument`, and — the paced row, whose `ESC`
is its own read — `a_lone_escape_reaches_the_decorator_as_vicmd`).

### Jobs: `$JOBS`

The background-job count the decorator's `--jobs` flag reports (task #774)
is the number of jobs the shell still **records**, written at the prompt
boundary as the store row `$JOBS` and handed to `starship prompt` as
`--jobs=$JOBS` (`safe/fdshell/init/starship.fdshell:50`). The mechanism is
the [`$KEYMAP`](#keymap-keymap) one exactly — a per-boundary write that is
complete before `PS1` expands and before `PROMPT_COMMAND` runs, the store
row only (no `export -p` row, no child row), a user assignment winning
until the next boundary and `unset` repopulated the same way — and unlike
`$CMD_DURATION` there is **no first-prompt gap**: the write precedes the
first expansion, so `set -u` never sees the name unset. Non-interactive
runs (`-c`, script files) never enter the read loop and never write it.
The value is a plain decimal count — no sign, no unit.

The count is the number of jobs **recorded** in the two tables, named plus
anonymous (`named_len() + anon_len()`): a pure length computation, no
syscall and no pidfd probe. The write sits after the prompt-boundary
job-status reap, so in monitor mode — the interactive default — a prompt
counts live jobs, stopped jobs included. With `set +m` the reap does not
happen, so a finished-but-unreported job still counts until `jobs` or
`wait` reports it — exactly what the `jobs` listing shows, so the supplier
is consistent with the shell's own model of "recorded". Bash has no
`$JOBS`; fish's `STARSHIP_JOBS` is hook-local, computed by the init script,
because neither shell maintains the count — fdshell does, so this is a
shell-maintained supplier like `$CMD_DURATION` and `$KEYMAP`.

Pins: `src/job_count/tests.rs` (`an_empty_shell_writes_zero_in_the_store_only`,
`both_tables_count_and_a_removal_moves_the_next_boundary`,
`a_user_assignment_is_repopulated_by_the_next_boundary`,
`unset_then_a_boundary_restores_the_row`), `tests/starship_init.rs`
(`the_prompt_holds_the_decorator_call`) and `tests/starship_pty.rs`
(`the_jobs_count_reaches_the_decorator_as_an_argument`).

## Starship integration

Path 1, as delivered: a hand-written init script in fdshell syntax,
`safe/fdshell/init/starship.fdshell` (task #635) — because `starship init
fdshell` refuses today, "fdshell is not yet supported by starship" (task
#634's measurement, re-confirmed 2026-11-29 by
[STARSHIP_UPSTREAM.md](STARSHIP_UPSTREAM.md) §6). That file holds the upstream
ask — `Shell::Fdshell`, the embedded `src/init/starship.fdshell`, the
width-wrapping rule, `--dirfd=N`, the two documented shell lists — and it is a
change list in starship's tree, not work in this repo. This section is the
index and the user-facing summary: every mechanism claim has an owning
paragraph, linked below, and every measurement is task #634's record, consumed
rather than re-run.

### Loading the init script

`source safe/fdshell/init/starship.fdshell` from the startup file the user
already runs — fdshell reads no rc file of its own, so that script is the
loader. `eval` is the framed builtin beside `source`, and it is the shape
starship's own init stub prints,
`eval "$(starship init fdshell --print-full-init)"`
([STARSHIP_UPSTREAM.md](STARSHIP_UPSTREAM.md) §2.2): today `source` the file,
and that line is what the `eval` bootstrap prints once the upstream arm lands.

With no `starship` to resolve, sourcing changes nothing
(`tests/starship_init.rs::the_guard_leaves_the_shell_alone_without_starship`);
sourcing twice installs the hook once
(`::sourcing_twice_installs_the_hook_once`); a pre-existing `PROMPT_COMMAND`
is preserved, moved to `STARSHIP_PROMPT_COMMAND`
(`::a_pre_existing_hook_is_preserved`). The session key arrives in the one
statement upstream uses — `export STARSHIP_SESSION_KEY="$(starship session)"` —
because an `export NAME="$( … )"` declaration runs the substitution and stores
its output, exactly like a plain assignment (task #667;
`tests/starship_init.rs::the_session_key_comes_from_starship_session`;
LESSONS: "`export` expands the declaration's value through the assignment
substitution pass").

The starship version and config assumptions the user is buying, from task
#634's record on 1.25.1: `starship.toml` is read on **every** `prompt` call,
and `scan_timeout` and `command_timeout` bound starship's own directory scans
and its external-command path; `add_newline` is pure config, with no shell
input. Config reaches starship by `$HOME` discovery or `STARSHIP_CONFIG`, both
names the shell ships to a child — a real decorator answers through host
channels, so every pty row states the ones it depends on (LESSONS: "A real
decorator answers through host channels, so a pty row states every one it
depends on"). The cost, stated once: **one fork per prompt draw**, plus the
per-call config read — measured median 16 ms / p95 18 ms on the measuring host
— which is why the answer to the resident-daemon question is "per-prompt fork
first". The script's own bound is `timeout 2` on both prompt lines: policy,
~100× the measured p95
(pins `tests/starship_pty.rs::a_decorator_killed_by_the_scripts_bound_draws_what_it_printed`
and `::a_silent_decorator_draws_nothing_and_the_shell_keeps_prompting`).

### The environment fdshell exports

`STARSHIP_SHELL=fdshell` — exported so the decorator knows whose answer it is
rendering, and the script's value overrides an inherited one
(`tests/starship_init.rs::the_shell_name_reaches_the_child_as_fdshell`).
Upstream still collapses the name to `Shell::Unknown`, and the only behaviour
fdshell needs the variant for is the delimiter rule
([STARSHIP_UPSTREAM.md](STARSHIP_UPSTREAM.md) §2.1).

`STARSHIP_SESSION_KEY` — from `starship session`, set once per session, and
only when unset, so nested shells keep sharing one key
(`tests/starship_init.rs::the_session_key_comes_from_starship_session`,
`::an_inherited_session_key_is_kept`).

`PWD` — kept current by the shell, and the value is the printed path from
`getcwd`; the prompt's `\w` stays the fd's provenance, never a lookup, and the
two agree on every path `cd` can reach. [Variables](#variables) owns the whole
seed rule, and the delivery through a real decorator is pinned by
`tests/starship_pty.rs::the_printed_path_reaches_the_child`.

`SHLVL` — the startup rule owns it: the inherited value parsed as a strict
base-10 decimal, plus one, and nothing else moves it, so a `$( … )` child
answers the same number and a nested shell adds one
([Variables](#variables); `tests/envvars.rs::the_startup_seed_answers_getcwd_and_one`).

The `envfilter` rule — with no rules, `PWD`, `TERM`, `HOME`,
`STARSHIP_SHELL` and `STARSHIP_SESSION_KEY` reach the decorator; the filter is
per **name**, never per value, which is exactly what keeps `TERM=dumb` the
decorator's own rule ([Variables](#variables)).

`TERM=dumb` does **not** silence the prompt, as measured: starship prints its
own placeholder `Starship disabled due to TERM=dumb > ` at exit 0, and the
check is case-sensitive — `TERM=DUMB` renders full ANSI (task #634's record,
corrected by [STARSHIP_UPSTREAM.md](STARSHIP_UPSTREAM.md) §6). Pinned by
`tests/starship_pty.rs::term_dumb_leaves_the_decorators_own_answer` beside the
delivery pins `tests/envvars.rs::the_filter_is_per_name_so_term_dumb_arrives_untouched`
and `tests/starship_pty.rs::the_names_a_decorator_reads_reach_the_child` /
`::the_printed_path_reaches_the_child`.

### Supported features

The measured mapping (task #634's), written as it stands today; each row names
its owner rather than re-arguing.

| starship feature | status | owner / pin |
|---|---|---|
| `directory` | works through the documented path chain (`$PWD` beats the real cwd, then canonicalize); the fd form is the upstream `--dirfd=N` ask, the `/proc/self/fd/N` form is the fallback **with the caveat** | [The fd hand-off contract for prompt decorators](#the-fd-hand-off-contract-for-prompt-decorators) (#200), [STARSHIP_UPSTREAM.md](STARSHIP_UPSTREAM.md) §2.4 |
| `git_branch` / `git_status` | works, path-based end to end (`command_timeout` bounds the external command) | [STARSHIP_UPSTREAM.md](STARSHIP_UPSTREAM.md) §2.4, #200 |
| `cmd_duration` | works — fdshell computes the span in-process and the script passes `--cmd-duration` through `$CMD_DURATION`; the divergences belong to the owning subsection | [Command duration: `$CMD_DURATION`](#command-duration-cmd_duration) (#199) |
| `status` / pipestatus | works — the hook saves `$?` and `${PIPESTATUS[*}]` first, because fdshell lets the hook keep what it changed | `tests/starship_pty.rs::the_status_and_pipestatus_survive_the_pre_prompt_hook`, [The pre-prompt hook: `PROMPT_COMMAND`](#the-pre-prompt-hook-prompt_command) |
| `jobs` | works — fdshell reports its recorded background-job count as `$JOBS` and the script passes `--jobs=$JOBS`; the count is the recorded tables, so with `set +m` a finished-but-unreported job still counts until reported | [Jobs: `$JOBS`](#jobs-jobs) (#774) |
| `shell` | **divergent** — the name is exported, upstream collapses it to `Shell::Unknown`, and the module renders nothing | [STARSHIP_UPSTREAM.md](STARSHIP_UPSTREAM.md) §2.1, #634 |
| `character` | works (`--status` green/red) | #199, #634 |
| `shlvl` | works (module disabled by default; `SHLVL` maintained by the startup rule) | [Variables](#variables), #199 |
| `fill` (needs `--terminal-width`) | works, and fdshell's own width math zeroes **every** CSI — the #7435 class | [Prompt-time expansion](#prompt-time-expansion), #640; `tests/starship_pty.rs::the_drawn_prompt_carries_the_decorators_raw_ansi` and `::a_non_sgr_csi_in_the_drawn_prompt_costs_no_width` |
| `add_newline` | works (pure config) | — |
| right prompt | **partial / not targeted today** — the flag works standalone, the redraw exists (#642), the init script installs no `RPROMPT`; the documented shell list is a sign-off item | [STARSHIP_UPSTREAM.md](STARSHIP_UPSTREAM.md) §2.5, task #634's decision item 3 |
| continuation prompt | **works** — `PS2` from `starship prompt --continuation` | `tests/starship_pty.rs::the_continuation_prompt_renders_for_a_wrapped_line`, #197, #635 |
| `--keymap` | works — fdshell reports its editing mode as `$KEYMAP` (`viins` insert, `vicmd` normal; a lone `ESC` selects normal, `i`/`a`/`A`/`I` select insert) and the script passes `--keymap=$KEYMAP`; the value is invisible in today's render (upstream collapses the shell name to `Shell::Unknown`) | [Keymap: `$KEYMAP`](#keymap-keymap) (#673, #775), [STARSHIP_UPSTREAM.md](STARSHIP_UPSTREAM.md) §2.5 |

The module breadth behind the table — the ~104-106 callable modules, both
counts, that [STARSHIP_UPSTREAM.md](STARSHIP_UPSTREAM.md) §3 quotes — is the
reason the fork option is not the recommendation.

### Accepted divergences from bash

Only the divergences this integration inherits, each pointing at its owner.

- The right prompt and the continuation prompt are documented upstream for a
  **fixed shell list** — seven shells for the right prompt plus the
  ble.sh/Flyline note, four for the continuation, as
  [STARSHIP_UPSTREAM.md](STARSHIP_UPSTREAM.md) §2.5 re-read them — and bash's
  own right prompt needs ble.sh.
- `Shell::Unknown` gives raw ANSI, so **fdshell owns the width math**: every
  CSI zero, per-codepoint tables, recorded `\[…\]` regions — starship issue
  **#7435** is the same defect class upstream. [Prompt-time
  expansion](#prompt-time-expansion) owns the rule;
  [STARSHIP_UPSTREAM.md](STARSHIP_UPSTREAM.md) §2.3 owns the argument.
- The **per-prompt fork plus config read** — the cost stated in
  [Loading the init script](#loading-the-init-script).

Language-level bash divergences this section merely leans on — `COLUMNS`/`LINES`
reaching a child, `PS0` displayed-not-executed, quoted keywords — stay where
they are, in [POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md) and the LESSONS
headings, linked and not copied; that is why this section edits no
compatibility document.

### The recorded decision

Summarised, not re-decided, and the source is named: task #634's `decision.md`,
whose recommendations were answered at its review round and built through epics
#197-#200. **Path 1** — the hand-written init script — was chosen; the script
doubles as Path 2's `src/init/starship.fdshell` content. **Fork or patch:**
ship the **path hand-off** (it works today) with the security caveat attached,
pursue upstream **`--dirfd=N`** as the way to regain the guarantee, and **do
not fork**. **Per-prompt fork first**, resident daemon as the upgrade path
(protocol home #199/#200). The **non-printing delimiter** recommendation is
bash's `\[…\]`, carried by task #634's decision and
[STARSHIP_UPSTREAM.md](STARSHIP_UPSTREAM.md) §2.3 — the sign-off list belongs
to the user, and fdshell is served by all three shapes it can be handed: raw,
SGR-wrapped, all-CSI-wrapped.

The caveat in one sentence, with its owner: a hand-off through a **pathname**
gives up the guarantee — *if a tool requires a pathname, understand that the
security boundary has changed* (the guidance is this project's, not the
`openat2(2)` manual page's; [The fd hand-off contract for prompt
decorators](#the-fd-hand-off-contract-for-prompt-decorators) owns the full
statement) — and the magic-link proof stands: a decorator resolving with
`RESOLVE_NO_MAGICLINKS` cannot consume the `/proc/self/fd/N` fallback at all.

## Strict mode

The `strict` shell option (off by default) turns fdshell into a capability
shell in the Capsicum spirit: the `*at` file builtins ban absolute path
resolution and require every operation to be relative to an **explicit
`--dirfd`**:

```shell
shopt -s strict
builtin mkdirat --dirfd %CWD --mode 0755 sub %>%sub
builtin openat2 --dirfd %sub --flags O_CREAT --flags O_EXCL --flags O_RDWR --mode 0644 f %>%f
shopt -u strict
```

While `strict` is on, `openat2`, `mkdirat`, `mkfifoat`, `renameat2`,
`unlinkat`, `symlinkat` and `utimensat` reject an omitted `--dirfd` (or
`--dirfd AT_FDCWD`) and an absolute path. The three create builtins go
further: `mkdirat`, `mkfifoat` and `openat2 --flags O_CREAT` reject an
implicit permission — an omitted `--mode` — so strict bans implicit
permissions as well as implicit path resolution, and a strict create must
name its mode (the example above does: `--mode 0755`, `--mode 0644`).
Redirect targets and program words
have no per-command `--dirfd`, so strict resolves them through the shell's
resolution base — the pinned `%CWD` descriptor by default, or a user pin
(below) — and bans filesystem-root paths: a redirect target, a
program word containing `/`, a `hash` pin, and every absolute `PATH` entry
must stay relative — the check runs on the **expanded** word, so a target
expanding to `/etc/x` is refused as well, and so is a `hash` pin whose path
only the expansion makes absolute (`hash fdprobe $PWD/target`). `exec`/`become` inherit the
ban. `cd ..` remains the user's own escape hatch: the base follows the shell,
exactly as a relative path does. `cd`'s operand is not covered by the ban, on
the raw word or on the expanded value (`shopt -s strict; d=/tmp; cd $d` moves
the base): the ban list names redirects, program words and `hash` pins, and
moving the base is what `cd` is for.

The resolution base can also be pinned explicitly:

```shell
shopt -s strict --dirfd %X
```

looks `%X` up in the fd table and stores a frozen clone of its directory fd,
so relative redirect targets and `PATH`-relative programs resolve against the
directory `%X` names regardless of `cd` — the clone refers to the directory
inode, so `cd`, a later re-bind of `%X` and `unset X` cannot move it. The
base is decided by the command that turns strict **on**: `shopt -s strict`
without `--dirfd` resets the base to `%CWD`, and `shopt -s strict --dirfd %X`
pins `%X`; `shopt -u strict` leaves the stored pin alone. The `*at` builtins
are unaffected — they still take the user's explicit `--dirfd`, never the
pin. Two residuals: argument-word and command-name globs stay CWD-rooted (the
pin does not follow them), and a child's working directory is the shell's cwd
(`cd`'s `fchdir`), not the pin.

Every `openat2` the shell performs through the strict base — a redirect
target, the program/`PATH` search and the base-rooted glob walk — carries
`RESOLVE_NO_SYMLINKS`, so a symlink component is rejected instead of followed
across the base: a redirect target that resolves through a symlink is refused
as a strict violation, a symlinked program is reported rather than silently
skipped, and the glob walk drops a symlinked branch silently (bash's shape).
`RESOLVE_BENEATH` is deliberately **not** applied, so `..` stays CWD semantics
and `cd ..` remains the escape hatch above. The `*at` builtins keep their own
`--resolve` flag; strict mode adds no resolve flags to them.

`strict` is inherited by the forked command-substitution child, so the program
word and `PATH` bans apply inside `$( … )` and `` ` … ` `` as well: with an
ambient absolute `PATH`, fdshell's own builtins (`builtin …`) are the only
programs a substitution can run, and an external program runs only through a
**relative** `PATH` entry resolved at the pinned `%CWD` base. A program the
child cannot run is reported by the **child**, on stderr — its stdout *is* the
capture pipe — and contributes no bytes, so the expansion is empty: an argument
word then carries no field (the command runs without it, rc 0 — bash's shape),
and a redirect target lands on 0 fields, which is bash's `ambiguous redirect`:
the message names the word, not the cause, because the parent can only see
empty output. Pinned by
`tests/strict.rs::strict_substitution_needs_a_relative_path_for_an_external_program`
and `tests/cmd_subst.rs::strict_external_in_a_substitution_yields_an_empty_field`.

## Sockets

`bind`, `listen`, `accept` and `connect` give a script both the server and
the client side of an AF_UNIX or AF_INET v4 socket. `accept` blocks until a
connection arrives, then returns it as an fd variable:

```shell
builtin listen @srv %>%l
builtin accept %l %>%conns[8]     # up to 8 connections
```

`@name` is the abstract socket namespace (no filesystem object); a path is a
filesystem socket the script must `unlinkat` after use; `--addr ADDR --port N`
is AF_INET v4, and `--port 0` asks the kernel for a free ephemeral port.
AF_INET sockets are bound with `SO_REUSEADDR`, so a server may rebind a port
its own closed connection left in `TIME_WAIT`; the option does not free a port
a live listener holds. Backgrounding an `accept` (`builtin accept %l %>%c
&>&t; waitpid &t`) or using it in a `wait readable` arm keeps the script
responsive.

`sendmsg` and `recvmsg` move a byte payload together with any number of fd
variables in one SCM_RIGHTS message and are the primitive for custom AF_UNIX
protocols:

```shell
sendmsg %sock [--msg TEXT | --msgfd %var COUNT] [--fd %var]... [--passcred]
recvmsg [--cred VAR] %sock VAR [%fdvar ...]
```

With `--passcred` (sender) and `--cred CRED` (receiver), `recvmsg` also
reports the peer's identity as `PID:UID:GID`. On EOF (the peer closed),
`recvmsg` leaves `VAR` empty and exits 1.

## Randomness

The `sys` layer's entropy source is the `getrandom(2)` system call: it fills a
buffer the caller supplies and creates no file descriptor. The flag argument is
passed to the kernel as it is — flag `0` draws from the urandom source and may
block until the entropy pool has been initialised, `GRND_NONBLOCK` answers
`EAGAIN` instead of blocking, and an unknown flag answers `EINVAL`. A read of
256 bytes or less from an initialised source always comes back full and is never
interrupted by a signal, which is what the 16-character session key (the
prompt-decorator runtime's starship `session` key) relies on; bigger reads can
come back short, so the wrapper returns the number of bytes the kernel wrote.

`$RANDOM` is the first shell surface that consumes it: the generator is seeded
through this wrapper at startup, on `unset RANDOM`, and in every fork that keeps
running shell code. There the shell asks for `GRND_NONBLOCK` — bash's own startup
seed is time+pid and never blocks, and a shell must not stop on an uninitialised
pool — so a pool that is not ready answers `EAGAIN` and the seed falls back to the
pid. Eight bytes from an initialised pool always come back full, which is what a
seed needs; the per-shell numbers are fdshell's own and only their determinism under
a given seed is comparable with bash (`tests/random.rs`).

## Security

Descriptors received from subprocesses are accepted with the
`MSG_CMSG_CLOEXEC` flag, which atomically sets the close-on-exec bit, so a
child cannot reach into the shell's descriptors. When fdshell passes a
descriptor to a child, `dup`/`dup2` run between `fork` and `exec` and strip
that bit only for the descriptors the child is meant to have. The shell's
capture socket is reserved close-on-exec at startup, and nested shells
re-apply the flag to the inherited socket, so it never leaks past an `exec`.

Every forked child (pipeline stages, launched commands, `$(…)` bodies, `wait`
arms) runs with `SIGPIPE` at its default disposition, so a pipeline stage
dies silently when its reader goes away (`seq 1000000 | echo got` prints
`got` and nothing else), while the interactive shell itself survives a closed
stdout.

The `:=`/`$_` report channel is a dedicated socketpair per launch that the
shell's own expansion machinery alone can reach: it is never exported (no
`FDSHELL_SOCKET` name, no `dup` into an `exec`), so an exec'd program —
including a prompt decorator — cannot inject a variable assignment or a
last-argument report into the parent shell. The capture socket
(`FDSHELL_SOCKET`) carries only fd hand-offs. The fatal-expansion tag
travels on the dedicated report socket.

* Data-driven recursion — the arithmetic evaluator/parser, `test` expressions
  and brace expansion — is capped at 1 000 levels of nesting. bash computes
  deeper input; fdshell reports a clean error instead of aborting on a stack
  overflow.

## Implementation

The fdshell binary is a dynamically linked Linux x86_64 binary with no
dependencies beyond the kernel APIs it calls directly via syscalls. Currently
only Linux x86_64 is supported.

The project is a workspace with three crates:

* `safe/fdshell` — main shell logic, spawning and receiving file descriptors
* `safe/builtins` — builtin commands (no_std, `forbid(unsafe)`)
* `unsafe/sys` — syscall wrappers (no_std, unsafe allowed)

The safe crates cannot call libc directly; all raw file descriptors live in
`unsafe/sys`, behind `LocalFd`/`ImportedFd`/`ExportedFd` types that encode
ownership and close-on-exec rules.

## Compatibility

fdshell implements the POSIX shell language and the POSIX utilities it
provides; see [POSIX_COMPATIBILITY.md](POSIX_COMPATIBILITY.md) for the few
deliberate, permanent deviations.
