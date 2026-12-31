# Redirection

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
([POSIX_COMPATIBILITY.md](../../POSIX_COMPATIBILITY.md#-is-a-file-descriptor-namespace)).

An operand that begins with `<`, `>`, `&` or `%` is a file name when that
byte is quoted — `echo hi > "&f"` opens `&f`, as bash does — and a syntax
error when it is not (`> &f`); the spaced `%var` operand stays a syntax
error, the fd-variable targets being the attached `>%var` / `&>%var` forms
([POSIX_COMPATIBILITY.md](../../POSIX_COMPATIBILITY.md#operators-are-recognized-at-word-starts)).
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
([POSIX_COMPATIBILITY.md](../../POSIX_COMPATIBILITY.md#-is-a-file-descriptor-namespace)).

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
byte ([POSIX_COMPATIBILITY.md](../../POSIX_COMPATIBILITY.md#operators-are-recognized-at-word-starts)).

`set -o noclobber` (`set -C`) refuses a `>` that would overwrite an existing
regular file (every other existing target — a pipe, a character device —
opens); `>|` is the explicit override. Several redirections may be written on
one command; they are applied in order, so the last one on a given descriptor
wins.

`set -m` (`set -o monitor`) is the same one table's monitor row, and its byte
`m` joins `$-` like the other short flags; what the bit turns on is
["Job control"](jobs.md#job-control-the-terminal-the-groups-fg-and-bg).

`set -o posix` is that table's `posix` row: off by default in both modes and
carrying **no `$-` byte** (bash's own `$-` is unchanged by it), and the one bit
it turns on is the special-builtin abort scope — of a failing redirection
(["Redirection"](#redirection) above) and of every other runtime report (task
#771) — intercepted-builtin runtime/usage reports, including `fc`/`history`/
`timeout`/`sendmsg`, convert in the default mode and are not special-builtin
aborts — and
[POSIX_COMPATIBILITY.md](../../POSIX_COMPATIBILITY.md#set--o-posix-is-fdshells-option-table-too-posix-mode-task-631)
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

## Here-documents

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
([POSIX_COMPATIBILITY.md](../../POSIX_COMPATIBILITY.md#operators-are-recognized-at-word-starts)).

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
([POSIX_COMPATIBILITY.md](../../POSIX_COMPATIBILITY.md#here-document-and-here-string-descriptor-numbers)).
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
([POSIX_COMPATIBILITY.md](../../POSIX_COMPATIBILITY.md#here-document-and-here-string-descriptor-numbers)).
`N` is a raw descriptor number, not an fd variable: it has no `%fd` counterpart
and is reachable only as a number in the same command's redirections, or from
the shell's own table after an `exec`.
