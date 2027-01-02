# Builtins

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

Two first-word long forms are fdshell's own, claimed only at word zero.
`set --stdout-capture-limit <bytes>` sets the `$(…)` capture cap (default
`MAX_CAPTURED`, 64 MiB). `set --max-jobs <n>` sets the live background-job
cap — the job tables hold one `pidfd` per job, so an uncapped `sleep &`
loop spends fds and processes without bound — and a bare `set --max-jobs`
prints the current cap instead (default `128`). `0` forbids every
background launch; a launch at the cap reports `job limit reached` and
status 1 without forking, and `wait` (or `jobs`, on a reported termination)
frees slots. Pinned in `safe/fdshell/tests/jobs_limit.rs`.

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
`type`'s, and [Aliases](signals.md#aliases) expands only a word in command position — and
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
| `linkat [--olddirfd N] [--newdirfd N] [--flags FLAGS] oldpath newpath` | Create a hard link via `linkat`. Returns no fd. With `--flags AT_EMPTY_PATH` and an empty `oldpath`, publish the file `--olddirfd` names (an `O_TMPFILE`). |
| `unlinkat [--dirfd N] [--flags AT_REMOVEDIR] path` | Remove a file, or a directory with `AT_REMOVEDIR`, via `unlinkat`. Returns no fd. |
| `symlinkat [--dirfd N] target linkpath` | Create a symbolic link via `symlinkat`. Returns no fd. |
| `utimensat [--dirfd N] [--atime SPEC] [--mtime SPEC] [--flags AT_SYMLINK_NOFOLLOW] path` | Set a file's atime/mtime via `utimensat`. Returns no fd. |
| `eventfd [INIT] [--flags FLAGS]` | Create an eventfd counter via `eventfd`. Returns one fd. |
| `timerfd SECONDS [NANOS] [--periodic] [--flags FLAGS]` | Create a `CLOCK_MONOTONIC` timerfd via `timerfd_create` + `timerfd_settime`. Returns one fd. |
| `memfd [--name NAME] [--size BYTES] [--seal FLAG]…` | Create an in-memory memfd via `memfd_create`. Returns one fd. |
| `copy_file_range %in %out [COUNT]` | Zero-copy copy via `copy_file_range`. Prints the bytes copied; returns no fd. |
| `splice %in %out [COUNT] [--flags FLAG]…` | Zero-copy splice via `splice` (requires a pipe end). Prints the bytes moved; returns no fd. |
| `sendfile %in %out [COUNT]` | Zero-copy sendfile via `sendfile` (input must be a regular file). Prints the bytes sent; returns no fd. |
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
`openat2` with `O_CREAT` or `O_TMPFILE`; the kernel masks it with the
process umask, so under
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

`openat2` with `O_TMPFILE` opens an unlinked file in the `--dirfd`
directory: the path argument names a directory, and no directory entry is
ever created, so a half-written file is never observable. Write to the
returned fd, then publish it with `linkat --flags AT_EMPTY_PATH` and an
empty `oldpath`:

```shell
builtin openat2 --dirfd %CWD --flags O_RDWR --flags O_TMPFILE --mode 0600 . %>%t
echo hello >%t
builtin linkat --olddirfd %t --flags AT_EMPTY_PATH "" out
```

The target path appears only once the write is complete. Republishing
over an existing name fails `EEXIST`. Because `linkat` with
`AT_EMPTY_PATH` only accepts an fd opened by the calling process,
`linkat` re-opens `--olddirfd` through `/proc/self/fd` with `O_PATH`
for this form, so publishing works from a handed-over fd variable too
(the shell runs builtins in forked children).

`signalfd` is one of the **shell commands**, not a row of the table above: `help`
lists it under "Shell commands", and the `builtin`/`command` prefix is rejected on
it — `builtin signalfd %s INT` reports ``signalfd: `builtin`/`command` prefix is
not supported`` at rc 1. The prefix is no formality here: the fd is created in the
shell process and the listed signals are blocked there, so a forked child would
block them in itself and exit.

`signalfd %var <sig1> [sig2 …] [--flags F]` requires the `%` on `%var` and at
least one signal operand. The descriptor it returns is bound to `%var` as every
other fd source is; it is close-on-exec
([STYLE.md §5](../../STYLE.md#5-file-descriptor-types)) and so never crosses an `exec()`,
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

`landlock` is, like `signalfd`, a **shell command**, not a row of the table
above: `help` lists it under "Shell commands", and the `builtin`/`command`
prefix is rejected on it. The prefix is no formality here either:
`restrict_self` restricts the calling process itself, irreversibly and
inherited by every fork and exec, so a forked child would restrict only
itself and exit — a no-op that looks like a sandbox. The restriction
applies only beneath already-open `%fd` variables, and files opened before
the restriction stay unrestricted (kernel semantics).

`landlock --allow-ro %var [--allow-rw %var ...] [--restrict]` takes
repeatable `--allow-ro` / `--allow-rw` / `--allow-exec` rules, each with
exactly one `%var` operand, and a mandatory `--restrict`: without it the
built ruleset would be dropped with no effect, so the command refuses.
`--allow-ro` grants reading files and listing directories; `--allow-rw`
grants a read/write tree (reading, writing, truncating, creating and
removing files and directories, symlinks, sockets and fifos, and
reparenting); `--allow-exec` grants executing files. Any access not
granted by a rule beneath its `%var` is denied by default. A failure
before `--restrict` (unknown flag, missing value, an unbound `%var`,
an old kernel ABI for `--allow-rw`) leaves the shell unrestricted.

```shell
builtin openat2 --dirfd %CWD --flags O_RDONLY --flags O_DIRECTORY src %>%src
landlock --allow-rw %src --restrict   # the shell may now touch only src/
```

`eventfd`, `timerfd` and `memfd` are rows of the table above, and each returns
one fd bound to `%var` like every other fd source
([File descriptor variables](file-descriptors.md#file-descriptor-variables)): a tagged capture
names the builtin's own tag (`%eventfd>%var`, `%timerfd>%var`, `%memfd>%var`),
an untagged `%>%var` accepts any of them, with the CLOEXEC and unbind rules of
every other source ([STYLE.md §5](../../STYLE.md#5-file-descriptor-types)).
Consumption is the event-case `wait` ([Event-case `wait`](jobs.md#event-case-wait)).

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
that many bytes — a short source fails with `%out` restored. `splice` and
`sendfile` likewise print the bytes moved: an omitted COUNT runs to EOF and
an explicit one is an upper bound (up to COUNT), using and advancing each
fd's current position. `splice` requires a pipe at one end; `sendfile`'s
input must be a regular file — otherwise the syscall's errno is reported.
`fchmod` has two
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
