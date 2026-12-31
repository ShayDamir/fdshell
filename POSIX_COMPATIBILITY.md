# POSIX compatibility

fdshell implements the POSIX shell language: word splitting, quoting,
parameter expansion, command substitution, globbing, arithmetic, control
flow and functions behave as POSIX describes them, and the builtin utilities
follow their POSIX interfaces.

This page lists the **deliberate, permanent incompatibilities** — the places
where fdshell will never match POSIX because matching it would remove one of
the shell's core features. Gaps that are merely not implemented yet are bugs,
not design, and are not documented here.

## `%` is a file descriptor namespace

POSIX gives `%` no special meaning in a word. fdshell binds file descriptors
to names and expands them in words, arguments and redirection targets:

- `%name` expands to the number of the descriptor bound to `name`; an unbound
  `%name` stays literal text.
- A literal `%` immediately before the name of a bound descriptor is written
  `\%` (outside quotes) or inside quotes (task #252). `%%` is **not** an
  escape: both bytes reach the command, so `printf '%%'` still prints `%`.
- A capture word `cmd %>%var` is not passed to `cmd` as an argument: it
  stores the descriptor `cmd` returns in `%var`. `%tag>%var` and
  `%>%arr[N]` are the tagged and array forms.
- `>|%var` and `&>%var` redirect to the descriptor, where POSIX would treat
  `%var` as a file name.
- The fd-variable arm — target and word alike — fires only while the `%` is
  **unquoted**: quoting the `%` makes the byte an ordinary byte, exactly as
  bash, so `> "%v"`, `> '%v'`, `>| "%v"`, `>> "%v"` and `&> "%v"` create/open
  the file `%v` (task #329), `echo "%name"` prints `%name` and
  `printf "%s\n" hi` prints `hi` even with fd `s` bound (task #252). The
  **redirect target** goes one step further: the `%` arm is off for the whole
  surface (task #371), so a `%` byte in a target word is file-name data even
  beside another trigger — `> a%log$(echo x)` writes the file `a%logx`, as
  bash does. The parse-time attached forms `>%var` and `&>%var` keep their
  own rule (see "Operators are recognized at word starts").
- The dup word `2>&%var` is deliberately **mask-blind**: bash answers
  `ambiguous redirect` rc 1 for `2>&%v` and `2>&"%v"` alike — with an
  io-number a `>&word` operand is never a file name — so no quoting rule
  applies to it and fdshell keeps the fd lookup in both spellings. Without an
  io-number bash's file-word rule does reach the dup: `>&%v` creates the file
  `%v` at rc 0 (measured 2026-11-07), and the `%` arm sits in front of that
  rule too, so fdshell still answers its fd lookup (task #461).
- `%CWD` and `%?` are special names of the same namespace.
- `cd -` resolves against `%OLDCWD`, the descriptor the previous move left, not
  against `$OLDPWD`. POSIX leaves the `-` behavior unspecified once an application
  edits `OLDPWD`, so the fd variable is fdshell's rule and the name is only a
  maintained, exported variable (README); the XCU requirement — `OLDPWD` set to the
  old working directory on every `cd` — is satisfied by the name itself.

A portable script is affected only while an fd variable is bound, but then a
plain word such as `printf %s` is rewritten to a descriptor number if `%s`
is bound.

## `&` names background tasks

POSIX uses `&` as the background control operator and never as part of a
word. fdshell additionally reads `&name` as a task variable:

- `cmd &>&name` starts `cmd` in the background and stores the task (a pidfd
  plus its capture context) under `&name`; `&>|&name` overwrites an existing
  task. This is a **simple-command** position: written behind a keyword block's
  closing keyword or a `{ …; }` brace (`done &>&job`, `} &>&job`), bash rejects the
  line (rc 2) and fdshell reports its rc-1 parse error, so no task is recorded and
  nothing runs (task #409).
- Quoting the whole word quotes the operator: `cmd '&>&name'` is a plain
  argument in both shells (`echo hi '&>&name'` prints `hi &>&name` and launches
  no task, rc 0). The **unquoted** form is fdshell's extension — bash rejects
  `echo hi &>&name` with rc 2 (`syntax error near unexpected token '&'`),
  fdshell records the task and prints `hi`.
- `waitpid &name` waits for that task.
- `&>` and `&>>` redirect stdout and stderr together (a bash extension). Like
  bash they open the operand **once** and share that open file description
  between fd 1 and fd 2 (bash's `> f 2>&1`), so the streams append to each
  other; `cmd > f 2> f` stays two opens. In POSIX, `cmd &> file` is a
  background command followed by a truncating redirection.
- Redirection **order** follows POSIX #2.5: a command's redirections are
  applied one by one in the order they are written, and each sees the
  descriptors the earlier ones left; the target opens run in that order too and
  stop at the first failure. So `cmd > f 2>&1` sends fd 2 into `f`, `cmd 2>&1
  > f` leaves fd 2 on the terminal, `cmd 2>&- &> f` reopens fd 2 onto `f`, and
  `cmd 2> missing/dir/x > f` creates no `f` — all measured against bash 5.3.9
  and pinned in `safe/fdshell/tests/redirect.rs`.

POSIX also uses a trailing `&` as the async control operator (POSIX
#3.9.4.1: `echo hi &` runs `echo hi` asynchronously). fdshell supports it:
the statement before the `&` runs as a **nameless background job** — the shell
forks itself, the child runs the statement through the identical foreground
path and exits with its status, the parent records the child as a job `$!`
reports and `wait` / `wait <pid>` reap, and continues with status 0.
`safe/fdshell/tests/async.rs` pins the family.

- The `&` is the operator only at a word's start: `a&b` stays one word (the
  word rule above), `"&"` and `\&` are data, `&&`'s second byte, `N>&N`,
  `|&`, `<&N` and `(&`/`)&` keep their meanings, and a `>`/`<` written before
  it across spaces owns the byte — bash tokenizes `>&` as one operator, so
  `cat > &f` is a redirect (fdshell's "invalid redirect"), never a split.
- bash's preflight property is kept: an invalid split — nothing to terminate
  (`& echo b`), a `;`-terminated target (`echo a ; & b`), or a `;`/`|`/`&`
  peeked behind the `&` (`echo a & ; echo b`, `echo a & | cat`,
  `echo a & & b`) — is a parse error (rc 1) that runs **nothing**.
- `wait` with no operands returns 0 whatever the reaped jobs' statuses were
  (POSIX 2.14; `false & wait; echo $?` → `0`, bash 5.3.9 measured identical).
- Every statement form is a job: the plain `&` is consumed by one wrap above
  the dispatch match, so a top-level **compound** (`if :; then echo x; fi &`,
  `for … done &`, `time cmd &`), an **assignment-only** statement (`x=1 &`),
  `unset`, `umask`, an array literal (`x=(1 2) &`), an arithmetic command
  (`((1+1)) &`) and a **definition** (`f() { echo d; } &`) all fork — bash
  backgrounds the whole statement as one job, and the child's state changes die
  with it (task #705 closed owners #352 and #353; a backgrounded definition
  leaves the parent without the function, as bash does). `echo a && echo b &`
  is one job in both shells since task #716: the cond list backgrounds its
  **whole list** — `$!` is the list's pid, the output set and rc identical.
  A `%>%name` capture on a
  backgrounded command commits in the discarded child, so the parent never sees
  the fd variable — the named capture form for background stays `cmd &>&name`.
  `$!` for a backgrounded pipeline is the job's shell pid, not the last stage's.
  A group with a tail behind its `&` (`{ echo g; } & echo y`) is a job plus a
  parent statement since task #705: the group's span stops at the `&`, so the
  tail is no longer the parse layer's `group: unexpected word after '}'`.
  `echo a &` followed by a `;` line
  (`echo a &\n; echo b`) streams: line 1 executes and the `;` line is fdshell's
  accepted empty statement, where bash stops with rc 2 (the same-line `& ;` form
  matches bash). Task #487 decided the family and kept this multi-line
  divergence: its mark fires at a scan unit's head, and `-c` delivers multi-line
  shapes as one ScriptText.
- The **status-change report** (POSIX 2.11, Austin Group #1254) is fdshell's prompt
  boundary's: **stderr**, before the **primary** prompt, once per change, and only while the
  monitor bit and interactivity both hold (README's job-control section owns the mechanism).
  Where bash differs, both measured on this host (2026-12-02): bash reports the moment it
  notices, so a change that lands while it sits at a `PS2` continuation prompt is said *there*;
  and a **non-interactive** bash reports on **stdout**, where fdshell's gate keeps the run
  silent on stderr and leaves only its `jobs` listing on stdout. Pins:
  `safe/fdshell/tests/job_control.rs::nothing_is_said_before_a_continuation_prompt`,
  `::the_status_message_is_stderr_and_the_listing_is_stdout` and
  `::a_non_interactive_run_with_the_bit_says_nothing_on_stderr`.
- The **launch line** (POSIX 2.9.3.1, the text Austin Group #1254's resolution added) is
  implemented since task **#695**: an interactive shell writes `"[%d] %d\n"` — the job number
  and the pid — to **stderr** when an asynchronous list becomes a background job, at the launch
  itself and not at the boundary, with the number being the launch stamp `%n` reads. Its gate is
  interactivity plus the shell's own pid, and **not** the monitor bit: bash prints the line under
  `set +m` too (measured 2026-12-15), and a substitution's subshell says nothing. Pins:
  `safe/fdshell/tests/job_control.rs::a_background_launch_says_its_number_and_pid_on_stderr`,
  `::the_launch_number_counts_launches`, `::set_plus_m_keeps_the_launch_line`,
  `::a_named_jobs_launch_is_said_too` and `::a_subshells_async_list_says_nothing`.
- A plain `&` written **inside a block's text** is a separator inside the span
  (`for i in 1; do echo hi & done`, `{ echo hi & }`, `f(){ echo hi & }`,
  `case x in x) echo a & ;; esac`, `if true & then echo x; fi`): the block stays
  one segment, its closer may sit right behind the `&` on the same line, and the
  statement in front of the `&` runs as a background job **in the body** (the
  body's job list is the shell's, `$!` and `wait` see it). At the parse layer the
  word-start `&` is a command-list terminator, so each closer glued after it
  (`& done`, `& }`, `& fi`, `& ;;`, `& esac`) is found, and the body slice
  **keeps** the `&` — the body's own scan is what marks the flag. A `;` glued
  right behind the `&` is **kept in the body too** (`for i in 1; do echo a & ;
  done`): the body's own scan then reports the split bash calls a syntax
  error — rc 1, nothing runs (bash rc 2) — in every body, arm, condition and
  function-def position; the multi-line `&` newline `;` form streams as bash
  runs line 1 (the `;` line is fdshell's accepted divergence — #487 decided the
  family at the scan unit's head and kept this), and an
  **untaken** arm's body is parsed, never scanned (`if true; then :; else
   echo a & ; fi` runs nothing at rc 0). `for`'s word list is not statement
   text, so the plain `&` there is the async operator and no word at all:
   `for i in 1 & do :; done`, `for i in 1 & ; do :; done` (the `&;`, `;&` and
   `; & ;` spellings of the same list) and the newline spelling are parse
   errors (bash rc 2, fdshell rc 1), while a quoted `"&"` / `'&'`, an escaped
   `\&` and a glued `x&` stay words. A `&`-terminated **condition**
  (`if true & then echo x; fi`, `while : & do …; break; done`, the `elif` twin)
  is a background job of its own: **one nameless job per condition run**, so a
  loop records one per iteration, `$!` reports it and `wait` reaps it. The
  condition slice **cuts** that `&` (the cut feeds the here-doc body indexing
  and the `& ;` scan, and the parse layer rejects a bare `&`), so the fact
  travels as the parsed block's `cond_background` flag into the conditional
  list's background argument. The arm/loop it gates sees the **async status 0**
  — `if false & then echo x; else echo y; fi` prints `x`,
  `while false & do echo x; break; done` prints `x`,
  `until false & do echo x; break; done` prints nothing — and the condition's
  side effects die with the child (`if cd /tmp & then :; fi` leaves the cwd
  alone, `if exit &` leaves the script running). The `&` **newline** form is
  the same shape (`if true &` newline `then echo x; fi` is a job), and
  `if true && false & then echo x; fi` prints `x` like bash. A loop-control
  **keyword** written with the `&` is a job too: `while break & do echo x;
  break; done` prints `x` and `tail` like bash, because the child runs the
  keyword in its own copy of the shell and its signal dies with the child, so
  the parent's loop runs on (task **#362**; the same rule holds in a body and at
  the top level, README "`&`"). Parity there is stdout and status only: bash
  **warns** for a top-level `break`/`continue`/`return`, fdshell prints its own
  report from the child and nothing for a `return` that escaped.
   A trailing `&` makes the **whole** cond list one job (task **#716**, bash's
   shape): `echo a && echo b &` is one job whose `$!` is the list's pid; a
   short-circuited last part is parity (`if false && true & then echo x; fi`
   prints `x`, the short-circuit dying in the child); a **group** condition
   (`{ … } &`) backgrounds the whole list with the list's text as the record's
   `cmd` (owner #352, closed). Every **compound** condition is a job since task
   **#705** (`for … done &` written as a condition records one, like the
   **group** condition has since task **#188**); a `&` on its **own
   line** behind the condition is the deferral family, owner **#313**; an
   **empty** condition (`if & then`, `while & do`) is a parse error since task
   **#299** (bash rc 2, rc 1 here), so it has no job to record; a
   **malformed** backgrounded list reports from the **child** — the wrap forks
   before the parts parse, so the job is recorded and the parent continues
   where bash stops with rc 2.
  `{ cat <<T & }` plus body prints the body at rc 0 and
   `{ echo <<T & }` plus body prints nothing at rc 0 — the `&` job of a
   single-line group body rides the region the group claims, at parity since
   task **#315** closed the group body's gap (the `cat` row pinned in
   `tests/async.rs::a_heredoc_behind_an_ampersand_inside_a_single_line_group_body`;
   `echo`'s empty line lands in the job's stdout, so it is measured, not pinned).
   The rule does not loosen the statement-level guard:

  `echo a & ;; echo b` **outside** a block is bash's syntax error, rc 1. Pinned
  in `safe/fdshell/tests/async.rs`, `loops.rs`, `group.rs`, `case.rs`,
  `cond_blocks.rs`, `block_bodies.rs`, `block_conditions.rs`, `repl.rs` and the
  `segment`/`parse` unit tests.
- A **here-doc** travels with the statement its `&` terminates, and a second
  here-doc written **behind** the `&` on the same line is a separate statement
  with its own body: `cat <<A & cat <<B` plus the four body lines prints both
  bodies with rc 0 in both shells (fdshell printed `x` and then ran `y`/`B` as
  commands). The line's body regions are one stream, allocated in operator
  order, so the prefix takes region 0 and the suffix region 1. The shape
  composes with the io-number form (`cat 3<<B` behind the `&`), `<<'B'`, `<<-B`,
  a pipeline suffix (`cat <<B | wc -l`), several `&` on one line, and every
  block/arm position (`if … fi`, `{ … }`, `f(){ … }`, `for … done`,
  `case … esac`). Measured divergences, all pinned:
  a **redirect-only** suffix behind the `&` (`cat <<A & <<B`, `echo hi <<T & <<U`)
  runs the bare here-doc redirection: the suffix's body is the empty command's
  stdin, the prefix's body prints and the suffix's is consumed, rc 0 — bash
  parity, owner **#345** closed it (it had
  `<<B` running as a command word; the plain redirect-only statement of #303
  never reached it, since a here-doc body region is what gated the parse); the glued
  `cat <<A& cat <<B` keeps the tokenizer's
  word rule (`&` is an ordinary word byte, so the byte-level delimiter is `A&`)
   and reports the missing terminator; a `#` comment behind the `&` ends the
   physical line, and a `#`-terminated line keeps the newline's whole
   end-of-line bookkeeping (task **#333** closed the body-less member of that
   family), so the suffix is flushed on its own line and claims the region its
   own operator owns: `cat <<A & cat <<B # note` plus the four body lines prints
   both bodies at rc 0 in both shells. A **bodyless** bare `<<` behind the `&`
   (`echo x & <<EOF`, `cat <<A & <<B` with no body lines) is the

  missing-delimiter parse error rc 1, where bash warns
  `here-document … delimited by end-of-file` at rc 0 (owner **#275**); a body that never arrives
  empties the **whole line's** region list (owner **#275**); a **block opened
  behind the `&`** (`cat <<A & if true; then cat <<B … fi`) prints the prefix's
   body lines twice, since the block's span has to cover them — the one-job async
   list family (tasks **#352**/**#316**, closed; the whole cond list is one job
   since **#716**). Async output has no order, so the pins give each
  writer its own file. Pinned in `safe/fdshell/tests/async.rs`, `heredoc.rs`,
  `repl.rs` and the `segment` unit tests.
- **Line deferral** (the accepted divergence behind those multi-line shapes):
  a line whose first non-blank byte is `&` (indentation counts: `echo a\n & echo b`
  is the same shape) claims the statement buffered above
  it, so `echo a\n& echo b` is `echo a` as **one background job** plus
  `echo b` in the foreground (both print, rc 0), and `echo a &\n& echo b`
  marks the same statement background twice over — where bash rejects the
  line-opening `&` with rc 2. fdshell scans each line as its own statement
  text, so the flush of a line is deferred exactly to give that `&` a target;
  the deferral is also what lets `echo a &\necho b` run both statements
  bash-like. Task **#468** narrowed the deferral to lines that claim **no**
  body region: when the line above claims one, the `&` line below it is region
  data, the deferral is suppressed and the line ends with its region attached,
  so those rows are parity. Pinned in `safe/fdshell/tests/async.rs` and in
  `safe/fdshell/src/segment/bg/tests.rs`.

## Operators are recognized at word starts

In POSIX, a redirection operator is recognized wherever it appears outside
quotes, even glued to a word. fdshell never splits a word at an operator
byte, so:

```shell
echo hi>file        # fdshell: the argument `hi>file`; POSIX: write `hi` to `file`
echo hi >file       # both: write `hi` to `file`
```

Write a space (or a quote) between a word and an operator that follows it.

Inside an array literal's parentheses, a **spaced** redirect word is the one
exception: it is a parse error at rc 1, not an element — `a=(1 >f 2)` is
`redirection inside an array assignment`, matching bash's rejection, while a
quoted `'>f'` stays an element and a glued `1>f` stays word data by the
word-start rule above. A redirect word on a declaration surface
(`declare -a m=(1 2 >f)`) still stays the command's, because its position
inside the region is stripped before the operand walk sees it (task #778).

The **process substitution's pair** is the one byte pair that never becomes an
operator: an unquoted `<`/`>` immediately followed by an unquoted `(` opens a
region, and the region is one ordinary word — the substitution pass renders its
`/dev/fd/<n>` path (README "Process substitution"). So `cat <(echo hi)` is `cat`
plus one word (bash prints `hi`), and `echo hi 2>(cat)` stays a word: the pair
wins over the fd-number reading of `2>` (bash agrees). A quote or an escape inside
the pair ends the operator the way every quoted byte does, so `> "(cat)"` writes
the file `(cat)`. The *other* two-byte operators are syntax errors in bash when an
unquoted `(` follows them — `>>(`, `>&(`, `<&(`, `<>(`, glued or spaced, with or
without an io-number prefix (5.3.20: rc 2) — and fdshell rejects them as
`invalid redirect` parse errors at rc 1 (the rc-1-vs-2 family, task #687); a
quoted `(` after any of them stays the ordinary file word.

The **subshell** `( list; )` is a real compound at the command position (task
**#316**): a `(` at a word start opens it, its body runs in a forked child —
assignments and `cd` stay in the child, `( exit 3 )` ends the child at rc 3 —
and a bare `&` behind the `)` makes it one background job. A `(` at a word start
is the **operator** token (task **#750**): it ends the word and emits `(` as a
separator token, the `)` twin, so the glued `(echo hi)` and the half-glued
`( echo a)` are the compound at bash's answer. A `(` glued **inside** a word
stays a word byte — that is what keeps the definer's `f()`, the array literal's
`m=(1 2)` and the arithmetic `(( … ))` their own shapes — so an argument-position
`(` written glued into a word (`echo a(1)`) is still word data where bash is
rc 2. A `(` joined to a word only by a folded `\<newline>` pair is the
exception (task **#871**): bash removed the pair before tokenizing, so the
`(` sits at a metacharacter position there and `echo $+\<newline>(1+2)` is
a parse error at rc 1 — except the definer (`f\<newline>()`) and
array-literal (`m=\<newline>(…)`) shapes, whose folded `(` keeps the direct
spelling's word-data reading. The pipeline stage `( … ) | cat`
is the compound (task **#749**): the `(` opens a block stage whose forked child
re-enters the interpreter on the subshell's text, as the `{ …; }` group's stage
does. A stray `)` behind a word (`echo a )`) is word data too, and the empty
body `( )` and the missing closer are parse errors at rc 1 (`subshell is empty`,
`'(' is missing its closing ')'`) where bash is rc 2 — the rc-1-vs-2 family.

The **`$` escaped in front of a `(( … ))`** is a consequence of that word-model
half — a `(` glued inside a word — not of the escape pair (task **#731**): bash
folds `\$` to a literal `$` and
still rejects `echo x\$((1+1))` at rc 2, because `(` is a metacharacter in
argument position there — `echo x((1+1))`, `echo a(b)`, `echo a) b`,
`echo x\$(echo hi)` and `echo ((1+1))` all error too, so the fold is incidental
and every escaped spelling of the pair is already at parity. fdshell folds the
pair (`bytes/fold.rs`) and keeps the paren bytes as word data, so the line runs:
`echo x\$((1+1))` prints `x$((1+1 ) )` at rc 0, `echo \$((1+1))` prints
`$((1+1 ) )`, `\$((1+1))` at word 0 is a command-not-found at rc 1 naming
`"$((1+1"` (the folded `$` is not an arith trigger), and `echo hi > x\$((1+1))`
creates the file `x$((1+1` (the target is a substitution surface, task #278, so
the pair folds there like it folds everywhere). Task **#750** made a `(` at a
**word start** the operator token, which closes the *spaced* argument-position
half (`echo (a)` splits, where bash is rc 2); a `(` glued **inside** a word
stays a word byte, so `echo a(1)`, `echo a(b)` and the `(( … ))` spellings above
keep today's leniency. The fold side stays as it is.

A **keyword block's closing keyword** is the one place the glue is read the way
bash reads it: a closer glued to a redirection operator is recognized as the
closer, and the operator redirects the whole block — `while :; do :; done>f`,
`if :; then :; fi>f`, `case x in x) :;; esac>f` all file the block's output in
`f`, as bash does, **quoted operand included** (`done>"f"`, `fi>"f"`,
`done>>"f"`: the quotes belong to the operand, never to the keyword, task #413).
The keyword side of a word start is a boundary check, not a
word split, so nothing is split off; the *operand* side keeps the no-split rule,
so `done>f>g` opens the single file `f>g` where bash opens `f` and then `g`.

A group's `}` keeps the no-split rule on **both** sides, so a closer glued to the
operator still counts no operator and the group's tail reports its trailing word
(`{ echo a; }<<T`, rc 1; bash prints `a` at rc 0). A **spaced** operator after `}`
is the group's own redirect, at parity since task **#187** gave the group's tail the
two here-family arms the keyword blocks already had: `{ cat; } <<T` + body + `T` and
`{ cat; } <<<hi` run the group, the body the operator claimed is its stdin, and the
scope is undone at the group's end (pinned in
`tests/group.rs::a_here_doc_or_here_string_after_the_group_closer_runs_the_group`).

A **closing keyword closes its own kind of block** (task #309): `fi` an `if`,
`done` a `while`/`until`/`for`, `esac` a `case`, `}` a group. POSIX #2.9.1's
grammar keeps those words reserved, so a `fi` written inside a `while` body is a
syntax error there (rc 2). fdshell reads a **mismatched** closer as an ordinary
**command word**, so the body keeps the statement written behind it and runs:
`while :; do echo if; fi; echo x; break; done; echo after` prints `if`, `x` and
`after` and exits 0, reporting the stray closer as
`failed to resolve command path: "fi"` (rc 127 inside the body). Where the
mismatch consumes the block's only closer the line is fdshell's own parse error
— `while :; do echo a; fi; echo after` is
`'while' is missing its closing 'done'` (rc 1, POSIX rc 2). Write the closer
that matches the block; never put a foreign closing keyword in a body.

The rule reads the grammar's **slots**: POSIX #2.9.1 puts a **name** behind
`for`, and the name slot is never a closer — even when it is spelled as the
block's own closer (task **#522**): `for done in a; do echo "$done"; done` and
the wordless clause print `[a]` at bash parity, `done` bound as the name. The
`case` **match word** — the word between `case` and `in` — is a slot of the same
kind: POSIX #2.9.1 spells it a `word`, and bash recognizes no reserved word
there, so `case esac in *) echo p;; esac` prints `p` and `case if in *) :;; esac`
opens no block of its own, both at rc 0 (task **#310**). Pins:
`parse/semi/closing/tests.rs` (parse level),
`tests/loops.rs::for_clause_without_in_iterates_the_positional_parameters`.

A brace word is gated by the **same** rule (task **#189**, POSIX #1.2): `{` and
`}` are reserved words, so they score only where the grammar allows a clause
start — command position for an opener, command position or a `case` pattern
list for a closer. A literal brace written as an **argument** inside a block
body is therefore word data and the enclosing block keeps its own closer:
`if true; then echo { x; fi` prints `{ x`, `if true; then echo }; fi` prints `}`
and `for i in a; do echo }; done` prints `}`, all at rc 0 as bash does. A
comment-terminated body line keeps the separator its newline earned, so
`{ echo a # c` + `}` runs at rc 0. The one carve-out is a **definition's body
brace**: `function f { … }` writes the `{` in argument position and the definer
head claims it, so `function f { echo a; }; f` runs and a nested
`function f { function g { echo in; }; g; }; f` nests; the POSIX `f() { … }`
spelling needs no carve-out, its `)` already ending the word in command
position. The byte-level brace counter is gated by the **same** rule too (task **#193**):
the group scanner's walk (`brace/block.rs::scan_brace_block`) and the cond-list
walk (`cond/boundary.rs`, `cond/boundary/gate.rs`) count a bare brace byte only
in command position, read through the one predicate `segment/group/depth.rs`
shares with the run rule, so `{ { echo a; } && { echo b; }; }` and
`f() { { echo a; } && echo b; }; f` run at rc 0 as bash does, and an argument
brace inside a group or definer body (`{ echo x{; }`, `{ echo }; echo b; }`,
`f() { echo {; }; f`) is word data.

A **fully quoted** operator word is never an operator — the gate every fdshell
redirect parser opens with, the `&>` family included: `echo '&>f'` prints `&>f`
and opens nothing, `echo hi '&>' f` prints `hi &> f` and opens nothing, and
`cmd '&>&name'` is an argument that starts no background task. POSIX #4.1
removes quotes after tokenization, so bash does the same.

The same rule extends **into** the operator (POSIX XCU 2.9.1, task #264): a
redirection is built from unquoted io-number digits and unquoted operator
bytes, so a quote byte ends the operator there. fdshell gates its redirect
parsers on the token's quote mask, and these forms are bash parity:
`2'>'g`, `1">"f`, `1">|"f`, `'<'f`, `'>'f`, `'>>'f`, `'>|'f`, `'&>'f`,
`'&>>'f`, `'&>'%v`, `2'>&1'`, `2>"&"1` and `>"&"f` (the quoted `&` ends the
operator, so the *file* `&1` / `&f` opens), `1'>'` (an argument, not a parse
error), and a quoted io-number `'2'>f` — the operator keeps its default
descriptor (fd 1), the digit is no fd.
The surviving divergence is the **argument list**: bash *splits* a word at an
unquoted operator byte, fdshell never does, so bash's `echo x '1'>g` writes
`x 1` into `g` (the quoted `1` is an argument) where fdshell writes `x`, and
the same split keeps bash's `echo x "&">y` writing `y` = `x &`, `echo a
2\>>f`, `echo a \1>f`, `echo a 2&>f` and `cat '3'<<EOF` behaving as their word
rules dictate. The **dup** operator is the same family: `echo a >&>f` and
`echo a >&|f` are syntax errors (rc 2) in bash because it splits the word at
the operator byte, where fdshell reads one word — and since task #461 the first
of them is no longer an argument either: `>&` with no io-number takes its
non-numeric word as the file, so fdshell writes `a` into the file `f`. The
no-split rule still decides the word, and that is where the two shells part
(`>&-5` files `-5` here, while bash closes stdout and files nothing).

The **`&>` family's digit prefix** is that split again, with the digit on the
same side: bash's `io_number` is digits *immediately* before a `<`/`>` byte, so
a digit glued to `&>` is word data in bash's grammar too — it reads `cat 3&>f`
as the word `3`, the plain combined operator `&>` and the operand `f`, splits
the word at the `&`, and files both streams in `f`. fdshell keeps the whole
token, because it claims only a word that *starts* with the operator, so
`3&>f` is `cat`'s one argument (`cat: '3&>f': No such file or directory`, rc 1)
and nothing is opened; `echo x 3&>f` prints `x 3&>f` where bash files `x 3`, and
the `&>>` twin, the `3&>%v` capture, the quote/escape spellings
(`echo a "3"&>f`, `echo a 3&>"f"`, `echo a \3&>f`) and the backgrounded
`cat 3&>f &` all answer the same one gate — as do the quote-mask and pidvar
arms above, which a leading digit never reaches. A space in front of the operand
splits the words but not the rule: `cat 3&> f` hands `cat` the two words `3&>`
and `f` and opens nothing, where bash files both streams in `f`. A space in
front of the operator is the boundary, and there both shells agree
(byte-for-byte: `cat 3 &>f`, `echo x 3 &>f`) — bash's io-number needs the digits
adjacent to the operator byte, so its `3` is an ordinary argument too. No
fdshell-only `N&>` meaning is invented here; the operator means what it means at
a word start. Pins:
`tests/redirect.rs::an_io_number_glued_to_the_combined_operator_stays_one_word`,
`parse/bg_redirect/tests.rs::a_digit_prefixed_operator_word_is_not_claimed`.

The dup rule is asymmetric and fdshell implements it as bash measures it: only
`>&` **without** an io-number files a non-numeric word (quoted, globbed,
expanded — `>&x` and `>&"x"` both name `x`, `>&1x` names `1x`, `n=x; >&$n`
names `x`, and a no-match glob keeps its literal word: `>&x*` names `x*`); with
an io-number, and on every `<&word` spelling, bash answers
`ambiguous redirect` rc 1 naming the word and opens nothing (`2>&x`, `<&x`,
`3<&x`). The classification runs at the **open** site on the expanded name
(task #370), so `>&$(echo 1)` dups fd 1 and `>&$(echo x)` files `x`, both as
bash does; a plain digit run keeps its parse-time fast path. Digits, `-` and the
fd-variable name keep their own arms, and the `%` namespace is decided at the
parse site on the literal word.
Pins: `tests/redirect.rs::the_dup_word_files_only_without_an_io_number`,
`tests/redirect.rs::the_amp_operator_operand_expands_before_it_is_classified`.


The same raw-byte rule decides the operand side: an operand of a bare `<<`,
`<<<`, `>`, `>>`, `<`, `<>`, `>|`, `&>` or `&>>` is an operator (and a syntax
error) only when its leading `<`, `>`, `&` or `%` byte is **unquoted**.
POSIX removes quotes after tokenization (#4.1), so a quoted byte is ordinary
word text and bash opens the word as a file — fdshell matches it:
`> "&f"` opens `&f`, `cat <<< "<x"` is the word `<x`, while `> &"f"` keeps
its `&` unquoted and stays a syntax error in both shells. The one
intentional exception is the `%`-namespace arm: the *spaced* fd-variable
form is never a plain file operand (`> %v` is fdshell's syntax error where
POSIX creates a file named `%v`) — the fd-variable targets are the attached
`>%var` and `&>%var` forms of the section above. The attached forms follow
the same rule on the **operand's own first byte**: a quoted `%` is ordinary
file-name data (`> "%v"`, `>| "%v"`, `>> "%v"`, `&> "%v"` open the file
`%v`, bash parity, task #329), only the unquoted `%` is the fd lookup, and
the `>&%var` dup word is the mask-blind arm above.

The operand word's **brace expansion** follows POSIX XCU 2.7 `worddef` and is
bash parity (task #324): an operand expanding to a number of **non-empty**
words other than one is `ambiguous redirect` (rc 1), the command runs nothing
and opens nothing. fdshell brace-expands before the parse, and the guard runs
on the operand region of the pre-parse text, so the whole command is refused
before any target is opened — `>{a,b} 2>z` creates no `z`, as bash, and a
redirect that **precedes** the ambiguous one is left unopened too:
`echo x >out >{a,b}` creates no `out`, where bash opens it before failing on
`{a,b}` (rc 1 in both shells). The matrix is `>{a,b}`, `> {a,b}`, `>>{a,b}`,
`<{a,b}`, `<> {a,b}`, `>|{a,b}`, `2>{a,b}`, `exec 3<{a,b}`, `>{a,b}x`,
`>x{a,b}`, `>{a,b}c{d,e}`, `>{1..3}`, `>{a,b*}`, `&>{a,b}`, `&>>{a,b}`,
`>%{a,b}`, `>&%{a,b}`, `<&{3,4}`, `<&{3..5}` and the zero-word `>{,}` /
`>{,,}`; `>{a}`, `>x{a}y`, `>{a..a}`, `>'{a,b}'` and `>{ 1 , 2 }` keep their
one word. Three measured residuals, each pinned: the *attached*
one-non-empty-word form `>{,zz}` is fdshell's `invalid redirect syntax`, where
bash counts the non-empty word and opens `zz` (fdshell's textual rewrite yields
`> >zz`), braces in an io-number **prefix** produce several redirect words
(`cat {3,4}>f` runs one `cat` with fds 3 and 4 on `f`, rc 0, bash runs `cat 3`
and `cat 4`, rc 1), the word rule above, and the async form `echo x >{a,b} &`
is refused in the parent (rc 1) where bash prints the diagnostic in the child
and its own status is 0 — the task #179 family. A **quoted** io-number prefix
is no longer a residual (task #458): the token-text offset is mapped into the
raw span by the tokenizer's own stripped-quote record, so
`cat "2">{a,b}`, `cat '2'>{a,b}` and the dup arm `echo x "2">&{a,b}` are
rc 1, name `{a,b}` and open nothing, as bash does.

A redirection operator written as a statement's **first word** is a redirection
of a **redirections-only** statement — POSIX XCU 2.1
`simple_command = [NAME=value …] REDIRECT… [word…]` requires no command word
(task #303 for the `>` family, task **#345** for the here-doc member, where both
shells agree on every row): `<<EOF` + body applies the body to the *empty*
command's stdin and exits **0** silently, and so do `<<'EOF'`, `<<-EOF`, `3<<EOF`
/ `0<<EOF`, the same statement after a newline (`true &&` + newline + `<<EOF`),
in a cond part, in a block arm (`if`, `for`, `while`, `case`, `{ … }`), as a
pipeline stage (`cat | <<EOF`, `<<EOF | cat`), behind a `&` (`<<EOF >f &` creates
the empty `f`), and with a redirection written behind the operator (`<<EOF >f`
files nothing). A word behind the operator is the command word (`<<EOF g` looks
`g` up, its stdin the body — fdshell's shell-wide **1** against bash's 127), and a
`NAME=value` prefix **persists** through the statement (`VAR=x <<EOF` leaves `VAR`
set, as bash). Three owners stay measured: `<<EOF` with **no body line at all** is
the incomplete-stream report rc 1 (owner **#275**, where bash reads to EOF with a
warning), a `<<` **glued inside a word** (`x<<EOF`) is word data (the no-split rule
above), and `> <<EOF` / `>| <<EOF` keep rc 1 — a **bare** operator has no operand,
so the collection loop's own parse error answers, the report the `cat >| <<EOF`
shape already gives (owner **#185**; bash rc 2).

An operator word that **carries its operand** is part of the same rule (task
**#488**, decided and pinned): `>f <<EOF`, `>x <<EOF`, `>>x <<EOF` and
`>| x <<EOF` are rc 0, silent, and create the operand file, as bash measures —
writing `>f` alone is already this family, so a here-doc body behind the word
changes nothing (`tests/redirect.rs::a_heredoc_only_statement_is_a_redirect_only_statement`,
`tests/heredoc.rs::heredoc_clobber_operator_with_word_consumes_its_body`). The three
shapes whose here-doc word sits in **another owner's** position keep that owner's
reading, pinned as measured by
`tests/heredoc.rs::a_heredoc_word_in_another_owner_family_keeps_its_reading`: the
`for` **word list** (`for x in <<EOF` + body + `EOF` + `do … done`) stays the
word-list family's parse error rc 1 (owner **#306**; bash rc 2), the `case`
**pattern** (`case x in <<EOF) echo hit;; esac`) stays rc 0 with the arm unmatched
(owners **#280** and **#334**; bash rc 2), and `( <<EOF` + body + `EOF` + `)` is a
**subshell** since task **#316** — the operator sits in the body's word-0
position, a command with no name and a here-doc redirect — silent at rc 0, bash
agreement (it was the missing-subshell lookup of `(` and `)`, rc 1, before that
task). An assignment arm inside the `for` word list or `case` pattern reports its
write to the parent (task #153); the subshell was the family's write side until
#316 made it real: `unset x; ( true "${x:=d}" ); echo "[${x-unset}]"` answers
`[unset]` in both shells now, the write staying in the child as bash's does
(measured 2026-12-12).

The **post-expansion** member of that family (task **#426**, POSIX #2.9.1) is a
word 0 that expands to **no word at all**: `$(true) >f`, `` `false` >f ``,
`$unset >f`, `set --; "$@" >f`. The field machinery already separates it from a
*quoted* empty expansion — `"" >f` and `"$(true)" >f` produce one empty field, so
they stay a lookup (fdshell's shell-wide **1**, bash 127, the pinned divergence) —
while a word that produces **no** field leaves the command name omitted: the
redirections apply, nothing launches, no fork happens for a simple command, and the
status is **the last command substitution performed**, or **0** when none ran
(`$(false) >f` and `` `false` `` exit **1**, `$(false) >f; $(true) >g` exits **0**,
and a status recorded by an earlier command never answers for the next one). `$_`
becomes empty and a `NAME=value` prefix persists, as above. Pipeline stages keep
their forks and answer with their own stage's status — `cat | $(false) >f` gives
**1**, `$(false) >f | cat` gives **0**, both bash's numbers — with fdshell's lookup
message left on the stage that is not the last one: the per-command scratch is reset
by the next stage's expansion before the children are forked, so only the last
stage's word still knows it vanished.

The **general** form of the same clause (task **#533**) is bash's rule at every site
a statement performs a command substitution and runs no command of its own: `$?` is
updated the moment a substitution completes — left to right inside a word, both
spellings — and the statement completes with the status of the last substitution
performed, and with **0** when none ran. So `x=$(false); echo rc=$?` prints `rc=1`
and `` x=`false`; echo rc=$? `` prints `rc=1`, while `x=$(true); echo rc=$?` prints
`rc=0`, and `echo a $(false); x=1; echo rc=$?` prints `rc=0` because *this* statement
performed none. `if`, `&&`, `||` and `set -e` test the same status. A statement whose
own command — or builtin — runs takes that command's status, which is why bash's
`f(){ local x=$(false); }; f` and `export x=$(false); echo rc=$?` both leave 0. No
documented divergence closes here; the backgrounded-assignment rows are the
parity rows above (#705's job shape; the `%>%name` capture stays the child's).

## Here-document and here-string descriptor numbers

`[N]<<word` delivers the body to descriptor `N` (`cat 3<<EOF` writes the body
to fd 3 and leaves stdin untouched) and `[N]<<<word` delivers the expanded word
plus a newline the same way (`cat 3<<<text`). fdshell reads `N` with the same
rule as `N>file`, on raw bytes, and that gives three differences from bash:

- The digits must begin the operator's word unescaped: a quoted prefix, a
  quoted operator, an escaped digit, or digits glued to a longer word are word
  data — fdshell passes the whole token to the command (`cat "3"<<EOF` gets
  the argument `3<<EOF`, its quotes taken as ordinary word quoting and its
  `<<` as plain word text). bash never reads a descriptor number from these
  shapes either, but it splits the word at the operator (`cat "3"<<EOF` gets
  the argument `3`) and then reads the body lines as the here-document;
  fdshell never splits (the word rule above) and the body lines are commands.
  The `<<<` form has the same word rule: `cat "3"<<<x`, `cat 3"<<<"x`,
  `cat \3<<<x` and `cat x3<<<y` are one argument each.
- The number is validated as a descriptor, so a run that does not fit is a
  parse error naming it: `cat 99999999999999999999999<<EOF` reports `is not a
  valid descriptor number` where bash passes `999…` as an argument. Same for
  `cat 99999999999999999999999<<<x`, which reports `here-string: '999…' is not
  a valid descriptor number`.
- A number-prefixed operator at the start of a run is a **redirection** of a
  redirections-only statement in both shells: `3<<EOF` + body and `3<<<x` alone
  open the descriptor, put it back, print nothing and exit **0** (bash 5.3.9 rc 0
  on both; the here-doc half is task **#345**, which dropped fdshell's rc-1
  command-word reading of `3<<EOF`, the here-string half being #303's).

The descriptor these operators open is **read-only**, as bash's
here-document/here-string source is: a `N>file`-style write to it is refused
`EBADF` and the body survives, so `exec 3<<<x; echo hi >&3; cat <&3` prints `x`
and reports `echo: write error: Bad file descriptor` (rc 0, and the failed
command's own status is 1). fdshell's report has no `bash: line 1: ` prefix —
that prefix is bash's, on every shell-reported write error. The machinery stays
divergent where it shows through: bash 5.3.9 backs the body with a **pipe**
opened read-only (so it is not seekable), fdshell with a memfd re-opened
`O_RDONLY` through `/proc/self/fd/N` (offset 0, seekable). **Decided (#459):**
fdshell keeps opening the magic path with the operator's flags (task #337 —
bash's own rule), so a `> /dev/fd/N` write onto such a descriptor **lands**, rc
0, in both shells, and only the **body** diverges because the kernel decides it
per backing: on a regular inode (fdshell's memfd) the open hits the same inode,
`O_TRUNC` lands and the write is at offset 0; on a pipe (bash's body on this
host) the open yields a fresh writable description of the same stream, ignores
`O_TRUNC` and appends. `exec 3<<<x; echo hi > /dev/fd/3; echo rc=$?; cat <&3`
prints `rc=0`, `x`, `hi` in bash and `rc=0`, `hi` in fdshell, and the
non-truncating `>>` spelling is byte-for-byte parity — that parity row is the
proof the open rule is intact and only the truncating open differs (measured
2026-11-07 on this host). Only a pipe-backed body could match bash's `>` rows;
the project declined that for #325's reasons. Pins:
`tests/redirect.rs::dev_fd_target_on_a_here_body_fd_writes_through_its_backing`
(with its `>>` parity row) and its regular-file parity control
`dev_fd_target_on_a_regular_file_backing_reaches_parity` — on a file-backed fd
the two agree: `exec 3< f; echo hi > /dev/fd/3` leaves `f` = `hi\n` in both
shells (the pre-#337 dup refused the write).

The `<<<` form's remaining differences from bash:

- `cat 3<<<<<x` is the here-string `<<x` on fd 3 (the pinned `cat <<<<<x`
  shape, fd-ified); bash rejects it as a syntax error (rc 2).
- A bare `3<<<` at end of input takes the empty word, printing a lone newline
  to fd 3; bash rejects it as a syntax error (rc 2).
- An expansion failure in the word is an error (`cat 3<<<$99999999999999999999`
  reports `index or value too large`); bash expands it to the empty word and
  prints a newline.

## A `/dev/fd/N` target is opened, not duplicated

The **generated** spelling is the same rule: a process substitution renders exactly
this canonical `/dev/fd/<digits>` text, so a target written as a region —
`cat < <(echo hi)`, `printf '[%s]\n' < <(echo hi)` — is opened, never duplicated,
and the descriptor the path names belongs to the command that produced it, so the
next command's read of the same text fails (README "Process substitution",
task #19).

`> /dev/fd/3` (and `/proc/self/fd/3`) opens the file descriptor 3 points at,
with the operator's flags, **as the redirection runs** — so it sees the fd state
the command's earlier redirections left, a pipeline stage's pipe ends included,
and the open is a fresh one: `>` truncates, `<` starts at byte 0. The **success**
of that open follows the same fd state since task #482: the def's `open()` runs
at the resolver's own point in the walk, and the pre-open pass runs the
expansion pipeline and the noclobber gate on the expanded word, flags the magic
word, and opens nothing itself. bash behaves the same way and fdshell matches it
byte-for-byte on the direct spellings
(`tests/redirect.rs::dev_fd_target_is_a_fresh_open_of_the_file_that_fd_points_at`
and its neighbours, task #337) and on words that reach the magic form only
through an **expansion** — variable, arithmetic, quoted, escape-folded or
globbed — because the magic reading runs on the final expanded name (task #479,
`tests/redirect.rs::dev_fd_target_expands_to_the_magic_form`):
`f(){ echo hi; echo e >&2; }; p=/dev/fd/1; f > z 2> $p` leaves `z` = `e\n\n`
and prints nothing, in both shells. A target naming an fd that an **earlier def
of the same command** opens succeeds there too, in both shells — bash 5.3.9
measured 2026-11-11 with fd 3 closed in the invoking shell, stdout and stderr
piped, a fresh scratch dir per row: `echo e 3>&1 2> /dev/fd/3` prints `e` at
rc 0; `echo e 3> z 2> /dev/fd/3` prints `e` and leaves `z` empty, because fd 2
is `z`; `f 3>&1 > z 2> /dev/fd/3` (`f(){ echo hi; echo e >&2; }`) leaves
`z` = `hi\n` and prints `e`; `echo hi 3<<<x 2> /dev/fd/3` prints `hi` and
`rc=0`, the here-def leaving the table entry. Pins:
`tests/redirect.rs::dev_fd_target_names_an_fd_an_earlier_def_opens`,
`dev_fd_target_names_an_fd_a_here_string_def_opened`. Two measured divergences
remain (the #459 rows below are not a third — they are this section's own rules
made observable by the backing, where bash's pipe hides them), plus one row that
reached parity with task #480:

- A magic def's open runs at apply time, so a **failing** magic def no longer
  stops the pre-open pass from opening the defs **after** it — the source-order
  rule (LESSONS: "POSIX redirect order is observable at the filesystem") holds
  within each pass, not across their boundary:
  `echo e > z 2> /dev/fd/3 > w` (fd 3 closed) — bash prints `rc=1` and creates
  only the empty `z`, the failing def stopping it before `w`; fdshell creates
  `z` **and** `w` empty and stops at rc 1. `echo e 1>&- 2> /dev/fd/1 > w` —
  bash prints `rc=1` and creates nothing; fdshell creates the empty `w` and
  stops at rc 1.   `set -C; echo e 3> z 2> /dev/fd/3` — bash refuses (its
  apply-time stat lands on the regular `z`) and leaves `z` empty; fdshell
  agrees since task #846: the resolver's `fstat` classification on the
  preceding def's fd refuses and the command fails at rc 1. Pins:
  `tests/redirect.rs::a_failing_magic_open_no_longer_stops_a_later_target`
  (bash's columns in the doc comment, fdshell's side pinned).
- With noclobber on, the magic word's classification now rides the opened fd
  (task #846): `set -C; f() { echo hi; echo e >&2; }; p=/dev/fd/1; f > z 2> $p`
  — bash applies `> z` first and its stat lands on the regular file — refusal,
  rc 1, `z` created empty — and fdshell's resolver `fstat` refuses the same
  way (measured 2026-11-10 against bash 5.3.9;
  `tests/redirect.rs::set_c_on_an_expanded_magic_target_refuses_the_regular_file`).
- `set -C` on a magic target whose descriptor is a **pipe** is parity since
  task #480 (`set -C; echo e > /dev/fd/1` → both shells rc 0, stdout `e`,
  measured 2026-11-10): bash's `noclobber_open` **stats** the target and refuses
  only a **regular** file; the kernel is not lenient — it answers `EEXIST` to
  `O_CREAT|O_EXCL` for a pipe, a character device, a FIFO, a socket and a
  directory alike — so fdshell classifies the target itself
  (`redirect/open/noclobber.rs`), since task #846 on the opened fd. On a
  regular-file target both shells refuse, which is the pinned shape. Pins:
  `tests/redirect.rs::set_c_on_a_pipe_backed_magic_target_writes_through`,
  `set_c_on_a_character_device_target_opens_it`,
  `set_c_on_a_directory_target_reports_the_errno` (rc 1 both shells, bash's
  `Is a directory` echoed by fdshell's chain),
  `set_c_on_a_symlink_to_a_regular_file_refuses` (the second attempt
  **follows** the link); a **FIFO** row stays documented only — its open blocks
  without a reader (measured with a background reader: bash delivers `e` at
  rc 0).

On a descriptor a here-document/here-string opened, this section's rules are
**decided** (#459): the fresh open truncates and `<` starts at byte 0 for both
shells, and they agree byte-for-byte on the **non-truncating** spelling
(`>>`) and on a **regular-file** backing — the parity rows are the proof the
open rule is intact. `>` diverges because the kernel decides it per backing:
fdshell's body is a memfd (a regular inode, so `O_TRUNC` lands and the write is
at offset 0), bash's is a pipe on this host (fresh writable description of the
same stream, `O_TRUNC` ignored, appended), and per-description offsets show on
the memfd where a pipe's per-stream offset hides them. Measured 2026-11-07 on
this host; a different host could hide the parity rows. Pins:
`tests/redirect.rs::dev_fd_target_on_a_here_body_fd_writes_through_its_backing`
and `dev_fd_target_on_a_regular_file_backing_reaches_parity`; the write side is
in `Here-document and here-string descriptor numbers`.

## `wait` is also a block keyword

POSIX `wait` waits for background jobs. fdshell opens an event block when
`wait` is followed by a pattern arm, including on a following line:

```shell
wait
    readable %rd) …
done
```

A bare `wait` at the end of a line inside a multi-line script therefore
starts a block where POSIX would run the builtin with no arguments; then the
lines after it are parsed as arms. Writing `wait;` (or `wait $!`) keeps the
POSIX meaning.

## Quoted keywords are command words, quoted control keywords are not

POSIX §2.9.1 recognizes a reserved word only when none of its characters is
quoted, and fdshell follows it at every layer of the parse: a word whose raw
span carries a quote byte is data, so `'if' x`, `"while" x`, `i"f" x`, `""case
x`, `if true; ''then echo a; fi` and `f'oo'() { :; }` are command words and
syntax errors exactly as bash makes them.

The one accepted divergence is the family of five keywords fdshell implements
with **no builtin of that name**: bash runs `'break' 1`, `'continue' 1`,
`'return' 3`, `'umask' 022` and `'unset' zz` as its **builtins** (the quoted word
is looked up, the builtin answers), where fdshell keeps the keyword. Those five
words stay quoted-blind **permanently**, and the quoted spelling is fully
transparent — it reaches the same keyword as the unquoted row and answers with
the same report at the same rc. Measured against bash 5.3.9 and pinned in
`safe/fdshell/tests/quotes.rs`: `'break' 1`, `"break" 1`, `b"reak" 1`, `''break
1` all report `'break' is not inside a loop` at rc 1, byte for byte the `break 1`
row (bash warns and exits 0 — that rc and message are the keyword's own accepted
outside-loop semantics, the family
`safe/fdshell/tests/loops.rs::break_2_outside_loop_reports_and_continues` pins,
not a quoting effect);
`for i in 1 2; do 'break'; echo after; done` prints **nothing** at rc 0 *because*
the quoted word is the keyword; `'umask' 022` sets the mask, `'unset' zz` removes
the variable, `'return' 3` returns from a function. The word's **text** is the
keyword, so a spelling whose text is not the name is a plain command word in
both shells (`br"ek"` is `brek`).

A builtin cannot take this work over, and that is why the sites stay ungated. A
command **argument** is an expansion surface, so a builtin's argv receives an
`%name` operand as the fd's *number* (with `%f` bound, `echo %f` prints `8`;
see "`%` is a file descriptor namespace") — `unset %name`, a documented feature,
would close nothing, while the keyword reads the raw token word and that is
precisely why it is a keyword. `break`/`continue`/`return` are in-process control
signals (`safe/fdshell/src/loop_control.rs`), and a pipeline stage runs in a
forked child, so a builtin raising one ends the child silently and controls
nothing. A quoted-only gate would leave **two implementations of one rule**, so
the quoted and unquoted spellings of one command answer differently — `'break' 1`
rc 0 from the builtin, `break 1` rc 1 from the keyword — and quoting must not
change what a command means.

The rule behind all of it — stated once here for the whole class, owning task
**#473** — is that the `command`/`builtin` prefix is a **lookup-layer** rule: word
0 after the `NAME=value` prefix is `builtin`/`command`, and the word behind it goes
to the **name lookups** — the `safe/builtins/` table,
`safe/fdshell/src/parse/builtin.rs::is_builtin` (`true false pwd help explain
fdexplain printf test type [`), and the in-process intercept table
(`intercept/dispatch.rs`). `command NAME` falls through to the `PATH` search for a
name no table has; `builtin NAME` reports `"NAME" is not a shell builtin`. The
prefix is **accepted** on the in-process commands whose semantics it can carry —
`wait`, `local`, `times`, `export_fd` and `let`, which call
`safe/fdshell/src/intercept/validation.rs::validate_intercept_no_builtin` (the
capture check only), plus `shift`, `become`, `exec` and `colon`, which carry no
prefix check at all (measured: `command shift`, `builtin times`, `builtin let 1`
and `command echo hi` all run, rc 0) — and **reported** as `prefix is not
supported` on the in-process commands whose shell state the prefix cannot honor
(`check_builtin_not_supported` via `validate_intercept`: `cd`, `eval`, `source`,
`set`, `alias`, `unalias`, `export`, `hash`, `shopt`, `read`, `ulimit`, `signalfd`,
`waitpid`, `envfilter`, `exit`, `timeout`, `send_fd`, `sendmsg`, `recvmsg`). The
split is load-bearing, as `validate_intercept_no_builtin`'s own doc comment says,
and it is pinned by `tests/command.rs::command_prefix_rejected_on_intercepts`,
`tests/set_opts.rs::cluster_error_reports_before_the_builtin_keyword_check`,
`tests/timeout.rs::builtin_prefix_on_timeout_prints_the_message_twice` and the
`echo a | command cd sub` row in `tests/pipeline.rs`. bash reaches **every**
builtin; that is the divergence, and this one rule is what makes the three
behaviors — reaches, reports, falls through — one rule instead of three accidents.

The cost of the decision is accepted and pinned at both locations — the prefix
layer in `tests/command.rs::prefix_reaches_name_lookups_not_parse_keywords` (plus
its cost rows `a_prefix_row_loses_the_state_change` and
`a_prefix_row_raises_no_loop_control`) and the quoting side in
`tests/quotes.rs::the_five_names_have_no_builtins_pinned`: the five words are in no
name table, so the prefix cannot reach a parse-level shell command. `command umask`
is `"umask" not found` and `builtin break` is `"break" is not a shell builtin`, rc
1, where bash runs its builtin — `umask` prints `0022` and `command unset x`
clears the variable at rc 0, `break` and `continue` warn at rc 0, and `return`
warns at **rc 2** (measured against bash 5.3.9 on 2026-11-10). What the rows cost:
a prefix-qualified `umask 022` leaves the mask pinned before it, a prefix-qualified
`unset x` leaves `x` set, a prefix-qualified `break` runs the whole loop and a
prefix-qualified `return 3` ends the function at rc 1 — every report on stderr in
both shells, so only the rc and the lost state change are visible on stdout
(owning task **#473**); a second operand to `umask` is reported here where bash accepts it silently —
task **#472** kept that single-operand rejection by design (POSIX defines one
`mode` operand, so extras are undefined) after `-p` and the report's trailing
newline became parity, both pinned byte-exact in `safe/fdshell/tests/umask.rs`,
and left the `0o` octal prefix as an fdshell extension (bash 5.3.9 answers
`octal number out of range`); `echo a | 'break'` is rc 1 where bash warns at rc 0 (**#381**,
which now runs the whole intercepted table in a stage's own fork — these five names
have no builtins, so the row stays).

The rest of `umask`'s operand surface is parity (task **#554**): XCU 2.95 takes the
`mask` operand "in the same way as the `mode` operand … for `chmod`", and that is
what fdshell does — a word whose first byte is a digit is octal, any other word is
the symbolic mode, applied to the complement of the current mask, and `-S` reports
`u=…,g=…,o=…`. `-p` and `-S` cluster and repeat and a lone `--` ends them, as
bash's `internal_getopt` does, and a lone `-` is an operand. The one deliberate
divergence is `-S` **with** a mode operand: XCU 2.95 says "If a mask operand is
specified, there shall be no output written to standard output", bash 5.3.9 prints
the symbolic form of the mask it just wrote, and fdshell follows bash. What stays
open from the paragraph above is unchanged: the `0o` octal extension, the
single-operand rejection, and an unknown option — bash reports it as a usage error
at rc 2, fdshell reports it as a parse error at rc 1 (the rc-1-vs-2 family). Every
row is pinned byte-exact in `safe/fdshell/tests/umask.rs`.

A second divergence is mechanical: fdshell parses a script **statement by
statement**, where bash parses the whole input before running any of it, so a
quoted opener runs as a command and the rest of the input keeps executing:
`'while' :; do echo a; break; done` runs its statements one at a time
(`"while" not found`, `"do" not found`, `'break' is not inside a loop`) and
prints nothing, rc 1, where bash parses the whole input first and aborts with
rc 2. The same rule decides a **multi-line** quoted definer: when the body of
`function 'f' { … }` (or `f'oo'() { … }`) is spread over several lines, the
brace becomes a group statement and its body runs — fdshell prints `hi` with
rc 1, while bash reports `'f'`: not a valid identifier and prints nothing.
Written on one line the body never runs, so those forms agree on stdout.
The same rule decides a **nested** definition: a definition's own body **slice**
is judged when the statement is parsed, while a definition written *inside*
another body is only text, judged when that function runs — so
`f() { & }` and `f() { f() { }; }` define at rc 0, and only their calls report
the parse error (`function definition body is empty` for the second), where bash
rejects the definition itself with rc 2 and prints nothing.

## Quoted separators are word data

POSIX §2.9.1 recognizes a separator (`;`, `&&`, `||`, `|`, `&`, `(`, `)`) as
syntax, and §2.3 removes quotes only **after** tokenization: a word whose raw
span carries a quote byte is a **word**, so `echo a ";" b` prints `a ; b` and the
quoted `;` splits nothing. fdshell applies that at every separator site of the
parse — the statement split, a block's body slice, the terminator in front of a
clause keyword, the closing-keyword walk, the pipeline's `|`, the background `&`,
the `case` clause's `|` / `)` / `;;`, a `wait` arm's pattern head, a definer's
`)`, the scoped-assignment prefix bound, and the here-document's delimiter word. Task
**#530** closed the last three recognition rules that read a word's **text** without
the gate — the cond-pair glue row (`parse/semi/closing/word.rs::glue_at`, now the span
gate on both neighbours), the pair and pipeline-`|` payload rows
(`keywords::pair_payload`, `keywords/position/payload.rs`, fed the word's own mask), and
the shared bare-operand guard's separator arms (`scan/heredoc::op::invalid_delimiter`,
fed the operand's mask) — so `a"&&"if` is one word, `x"|"` is one stage, and
`echo x > ";"` writes the file `;` at rc 0 exactly as bash does.

The one separator rule that reads a **newline** is the terminator one: an unquoted
`&&`/`||` at the end of a physical line is POSIX #2.9's AND-IF/OR-IF terminator and
continues the list onto the next line (task #492), so the quoted spellings above are
the only ones that do not join (the escaped `\&&` word is owner #496). Its mirror reads
the same newline from the other side: the grammar is `command (TERMINATOR command) …`, so
an operator that **opens** a physical line has no command in front of it — bash rejects the
line at rc 2, and fdshell reports its own message at the house rc 1 before running any part
of the list (task #406). The walk covers a text that begins at a physical-line start, so an
operator opening a *part* inside such a text reports too (`echo a && && echo b`); a text that
begins **mid-line** — the tail of a line whose head a definition's body or a here-doc region
claimed — and a text that is only an operator, blank on both sides, keep their measured
answers.

The **condition** granularity inherits the join verbatim: the cond layer's walk
splits on operators only, so a short circuit spans the newline exactly as bash's
does and the task's table is parity. Inside a condition a real separator (`;` or
a plain newline) **splits**: the units dispatcher (`cond/units.rs`, task #557)
runs every command of the list, in order, through the one shared scanner's
granularity, and the **last** one's status gates the branch, as bash's
`compound_list` does; the scan's marks keep their owners' answers (pinned per row
in `safe/fdshell/tests/cond_blocks.rs::the_condition_runs_every_command_and_gates_on_the_last`).

The gate is the token's **raw span**, one owner:
`safe/fdshell/src/parse/token_word.rs::Token::span_word` (text **and** span). Not the
per-byte mask — `"";` is an empty word token **plus** a real `;`, and a zero-byte
quoted region has no mask bit to say so — and not `keywords::quoted::quoted_word`,
whose scan-back for the word's start breaks on the separator byte itself, so it is
sound only for a keyword word, which ends in a letter (LESSONS: "A separator-shaped
word needs the span gate"). The span form is also the only gate the sites that own
no `line` can compute. **Escape spellings need no gate at all**: `\;`, `\|`, `\)`
keep the pair in the token's *text* (`parse/token/escape.rs`), so no separator text
exists there to gate, and both shells read them as the literal byte.

The two scanners stay in lockstep, each in its own representation: the byte-level
scans read the **raw** bytes, where a quoted word's text is `";"` / `"|"` and no
separator row can fire (`parse::redirect::clobber::pipe::pipe_token_span` is this
rule for the `|`), and the token-level place machine reads the same fact through
the token's own gate `Token::separator_data` (`parse/token_word.rs`), the twin of
`separator_shape` in `keywords/position/separators.rs`. That file also keeps
`word_place`, the place an ordinary word — a quote-protected separator among them
— leaves: an argument, and a `for` word list that **stays** a list
(`for i in ";" do …` is one iteration over `;`).

The two `case` slots of task **#415** read this rule from both sides. The **word**
slot: a quoted empty pair (`case "" in esac`) and a quoted `";"` (`case ";" in
esac`) are words, so the slot is not empty and both run at rc 0 as bash does —
while a slot that trims to nothing carries no word and is a parse error (bash rc
2, here rc 1). The slot after `in` is POSIX's `newline_list`, so an empty one is
legal when it is spelled with newlines (`case x in` + newline `esac`, rc 0 in
both shells) and a real `;` byte in it (`case x in; esac`) is the grammar
violation. The tokenizer's `;` token covers the byte **and** the newline, so the
two spellings are told apart by the byte, and the quoting half stays the span
gate's.

The pinned divergences are the owners' own, not this rule's: the definer word
that **carries a region** (task **#368**) — the production needs the word's own
last byte, so a word whose region supplies one is not a definer, and a region word
that lands in the production's name slot (`$( echo f )() { :; }`) is reported as a
name at fdshell's rc 1 where bash's rc 1 names the region without the glued `(`;
and the command-not-found **status** of a quoted separator run as a command (`X=1 ";"`) is
fdshell's rc 1 where bash answers 127, the shell-wide convention of STYLE §4 — the
name on stderr is the fact. The `>` family's quoted-operand answers are the gate's,
except the **empty** word: the mask cannot express a zero-byte quoted region, so that
arm alone reads the raw-span flag, which the path families pass as `false`
(`tests/redirect.rs::quoted_empty_target_stays_a_parse_error`, task **#330**); `> %v`
stays fdshell's `%` file-descriptor namespace.

## `-c` mode keeps its own `$0`

POSIX: `sh -c 'echo $0' name` prints `name`. fdshell sets `$0` to the
invocation name and keeps the operands as `$1..`, so
`sh -c 'echo $0 $1' a b` prints `sh a`, not `a b`. A script file still sees
its own path in `$0` as POSIX requires.

## `getopts` follows bash's argument-presentation rules

POSIX specifies `getopts` as a utility, and its presentation-error text reads
like the other utilities' do. The shell measures differently, and fdshell
follows the measurement (bash 5.3.9 on this host, 2026-11-16), in three places:

- **The presentation rows**, the `?`/`:` split as implemented: verbose mode
  answers `?` and writes `illegal option -- <letter>` / `option requires an
  argument -- <letter>` to stderr, with `OPTARG` left **unbound** (the first
  message is bash's `illegal` spelling, where POSIX's standard message says
  `invalid option`; the second is the same in both); silent mode — the
  optstring's leading `:` — prints nothing and answers in the variables
  instead: the unknown option in `?` with the offender in `OPTARG`, the
  missing option-argument in `:` — the one row whose name is not `?` — with
  the option letter in `OPTARG`.
- **Report and keep going.** POSIX gives a utility-argument error the standard
  treatment: a diagnostic and a status above zero (a 2 for the colon row), the
  utility stopping at the error. bash reports the row, sets the variables,
  answers **0** for the reporting call and continues to the next word, and
  fdshell measures the same.
- **The `<prog>` spelling.** POSIX prefixes diagnostics with the utility name;
  bash prefixes them with `$0` **as given** — and fdshell's `-c` mode keeps its
  own `$0` (the section above), so the two documented layers stack: `-c` rows
  read `sh: …` where bash writes `bash: …`, script-file rows read `<path>: …`.
  The utility-name spelling survives exactly on the usage row
  (`getopts: usage: getopts optstring name [arg ...]`, status 2, nothing
  written), at full parity. And bash's `line N:` field on its internal-error
  lines — the identifier row — is dropped here: fdshell's builtin diagnostics
  carry no script-line prefix.

Pinned in `safe/fdshell/tests/getopts.rs`: `silent_mode_answers_without_a_diagnostic`
(rows and the single-call status of the colon row),
`diagnostics_carry_the_shells_own_dollar_zero`,
`a_script_file_names_itself_in_the_diagnostics` and
`the_usage_line_has_no_shell_prefix_and_exits_two` — plus the unit pins of task
#591: `intercept/getopts/tests.rs::the_error_walk_on_one_word_reports_per_character`,
`intercept/getopts/tests.rs::processing_continues_after_a_presentation_error`,
`intercept/getopts/tests.rs::a_missing_option_argument_reports_and_continues_to_the_end`,
and `intercept/getopts/diagnostic/tests.rs::the_usage_line_has_no_shell_prefix`
and `::the_identifier_message_keeps_bashs_shape_without_the_line_field`.

## `command` and `type` follow bash's option-word grammar (tasks #694, #704)

POSIX XCU 2.9 gives `command` the options `-p`, `-v` and `-V` and treats a
presentation error as a utility error — a diagnostic, a status above zero, the
utility stopping there; XCU 2.95 gives `type` no options at all (the board tracks
bash-extension surfaces per mechanism, cf. "`unset` validates no operand; its option
surface is bash's" for `unset`). fdshell follows the
measurement (bash 5.3.20 on this host, 2026-12-07 and 2026-12-15) in four places:

- **The grammar.** Options are the words in front, a cluster is read letter by
  letter (`-pv`, `-at`), `--` ends the options and is consumed, and a lone `-` is
  data. The grammar is said once, in
  `safe/fdshell/src/optparse.rs`; the accepted letters, the name in front of the
  message and the usage line are each surface's data — bash renders its usage line
  from that same optstring, so a surface's table and its message cannot drift.
- **Report the letter and keep going.** bash names the *letter* (its message for
  `-px` says `-x`), prints its usage pair, sets rc 2 and runs the next command; the
  report carries `$0` as given and no `line N:` field. That is the treatment
  `getopts follows bash's argument-presentation rules` gives its own presentation
  rows, for the same reason.
- **`-p` searches the default path.** XCU 2.9's `-p` is the `_CS_PATH` list, not
  `$PATH`, and fdshell now measures the same: `confstr(_CS_PATH)` is the search
  list (with `/bin:/usr/bin`, the POSIX minimum, standing in for a platform that
  reports none), builtins still answer first, and a miss is `NAME: command not
  found` at rc 127. bash inserts what its search finds into the hash table and
  bypasses the table on the next `-p`; fdshell's search consults no entry and fills
  none, so `hash -p /bin/sh x; command -p x` misses in both and the divergence is
  that fdshell's table stays untouched (README's `command` paragraph).
- **A validated `hash` pin holds the fd.** POSIX gives `hash` no capability
  semantics, and bash hashes the path and re-resolves it at `execve`; fdshell's
  search-produced pins hold the validated `O_PATH` fd, so a replaced or unlinked
  name still execs the pinned inode until `hash -r` / a re-pin (README's `hash`
  paragraph). The explicit pin forms store the name only, until a real search
  validates them.
- **`type`'s letters are bash extensions.** XCU 2.95 gives `type` no options, so
  `afptP` and their meanings are measured against bash: `-f` drops the function arm
  alone, `-p` answers the path arm only, `-P` forces the `PATH` + hash lookup, and
  `t`/`p`/`P` overwrite one another so a cluster's last exclusive letter decides
  (README's `type` paragraph).

The two-layer spelling rule applies to both surfaces: `command`'s option is judged
at the parse layer on the word as written, `type`'s at the runtime layer on the
expanded operand. Pinned in `safe/fdshell/src/optparse/tests.rs`
(`the_two_layers_hand_in_their_own_lists`, `the_message_is_bashs_pair`) and in the
surface rows README's `command` and `type` paragraphs describe.

## Signals ignored on entry stay ignored

POSIX XCU 2.15 gives a non-interactive shell one entry rule: a signal **ignored on
entry** cannot be trapped or reset, "although no error need be reported". In bash the
inherited set is empty and the rule never fires; here it fires, and the silence POSIX
allows is exactly what the shell does: no registration, no `sigaction`, no diagnostic,
status 0, and the condition **stays** ignored, so the signal keeps doing what it did on
entry.

The set is not empty here for a reason that is fdshell's own: Rust's runtime ignores
`SIGPIPE`, so `trap 'x' PIPE` and `trap - PIPE` are refused in `-c` mode where bash
traps and resets it. Put another signal into the set the way a real caller would —
`sh -c 'trap "" INT; exec fdshell -c …'`, so the ignore is inherited through the `exec`
— and both halves of the rule are measurable, measured against bash 5.3.9 on this host
2026-11-16: the registration is refused and the signal stays ignored, and so is the
reset, where bash *lists* the inherited ignore (`trap -- '' SIGINT`) and honours its
own reset — its `trap - INT; kill -INT $$; echo after` prints nothing and ends 130,
fdshell's prints `after` and ends 0. The set is a snapshot taken once at startup; a live
query would refuse conditions bash accepts, because after the first `trap` the process
disposition is no longer the one the shell started with.

The glibc-reserved numbers are the same family: the name table has no row for 32 or 33,
the printer falls back to the decimal spelling bash uses, and `trap 'x' 32` is a real
`sigaction` argument here, so it answers `EINVAL` — bash answers 0 there, fdshell
reports the syscall and answers 1, the errno kept in the chain.

Pinned in `safe/fdshell/tests/trap.rs`: `the_inherited_ignore_is_refused_silently` (the
SIGPIPE row), `an_entry_ignored_condition_is_refused_and_stays_ignored`,
`an_entry_ignored_reset_is_refused_and_stays_ignored`,
`a_signal_not_ignored_on_entry_is_trapped_as_usual` and
`the_entry_rule_needs_the_parent_to_ignore_the_signal` — the control, where nothing is
inherited and every row is an ordinary registration both shells agree on — plus
`a_signal_glibc_reserves_reports_the_syscall`; the snapshot itself in
`safe/fdshell/src/state/tests.rs::the_seed_records_the_signals_ignored_on_entry`.

## Traps cross into fdshell's own forked subshells

POSIX XCU 2.12 resets *trapped* signals in a child process, and bash follows that for its
subshells, so an action the parent registered does not run inside a bash subshell.
fdshell's pure-fork children — a `$(…)` capture, a background job, a `wait` arm — keep
both halves: the disposition through the kernel and the table through the copy-on-write
copy of the shell state. So the action runs there. Measured on this host 2026-11-16, one
script in both shells (`trap 'echo hit' USR1`, then a
`$( sh -c 'kill -USR1 $PPID; echo alive' )` capture): bash prints `hit` from itself and
`captured=[alive]`; fdshell's capture holds both lines — the `hit` was printed by the
forked child that ran the parent's action — and both then print `after`. The control is
the same shape with no trap: the forked child dies of `USR1` and the parent carries on at
rc 0, while bash's whole top shell dies there at 138.

An **exec'd** image is where POSIX's reset actually bites, and there the two shells
part ways: `exec` resets handlers, and ignored signals stay ignored, so a backgrounded
`sleep` killed by `USR1` dies without acting in bash (measured 2026-11-16, eight runs:
`child rc=138`, no action). fdshell never reaches that reset on this shape — its `$!`
names the forked subshell, the same pure-fork child as above, so it runs the parent's
action every time (eight runs: `hit`, then `child rc=0`).

Pinned in `safe/fdshell/tests/trap.rs`: `a_trap_crosses_into_a_forked_subshell`,
`a_backgrounded_builtin_runs_the_parents_action` (the forked builtin's own `read` is
interrupted by the signal — no `SA_RESTART`, so it answers `EINTR` — and the read then
resumes and ends at the closed stdin, task #581), and the `wait` arm that runs the action
twice, `the_wait_boundary_runs_the_pending_action`.

## An interactive interrupt answers the key it is given

An interactive shell installs its own `SIGINT` handler, and so does fdshell — on the interactive
path only, because a `-c` shell keeps the kernel's own action (the `-c` rows in `tests/trap.rs` are
that half, and the startup `seeded_ignored_on_entry` read still happens before any of this). The rule
is the existing one — the handler flags, the table decides, the deferred executor is the only runner —
and what the table decides is what the shell does with the **typed** Ctrl+`C`: the ignore form is
silence, no caret and no newline for the key and the line continues, and the default or an action is
the caret, a newline, the action and `$?` 130, with the buffer abandoned and the prompt redrawn empty.
Measured against bash 5.3.9 on this host 2026-11-25, and for the key the two shells answer the same
shape.

The **delivered** signal is where they part ways. Bash answers a `kill -INT` that lands while it waits
at the prompt with a caret, a newline, the trap action, the job's `Done` notice and the prompt back,
and it survives. fdshell's blocked prompt read did not answer the interruption — measured on this host
2026-11-25 with a probe at the read site, no `EINTR` arrived — so the handler only flags and the
action runs at the next **command boundary**, while the typed line survives and the shell survives with it.
Survival is the half POSIX actually asks about, and it holds; the missing half is the immediate answer
at the prompt, and it stays open because the process-group work (story #18) is the layer that would
put a child's signal where the prompt could act on it.

Pinned in `safe/fdshell/tests/repl.rs`: `ctrl_c_at_an_empty_prompt_is_the_shells_answer`,
`ctrl_c_mid_line_abandons_the_buffer` and
`a_delivered_signal_runs_the_action_at_a_boundary_and_leaves_the_shell_alive`; in
`safe/fdshell/tests/trap.rs`: `a_trapped_ctrl_c_echoes_the_caret_then_runs_its_action` and
`an_ignored_ctrl_c_adds_nothing_and_the_line_continues`; and the decision as data in
`safe/fdshell/src/interrupt/tests.rs`.

## `COLUMNS` and `LINES` reach a child's environment

POSIX gives the two names no rule at all, and bash 5.3.9 on this box (measured
2026-11-24) keeps them to itself: an interactive shell on a pty reports
`COLUMNS=80`/`LINES=24` to its own `set` list, and the child's `env` carries no
row for either. fdshell **exports** the pair, so a child's `env` does carry them
and `envfilter` decides them per name like every other exported name. That is the
point of the extension — a child that sizes itself from the environment finally
gets the shell's answer (`starship`'s bash init reads `$COLUMNS` for
`--terminal-width`) — and it is a divergence: a script that counts on the names
being absent from a child's environment counts on fdshell's difference from bash.

The option list's shape follows from fdshell's one option table: `set -o` lists
`checkwinsize` while bash's `set -o` does not (measured: `set -o | grep
checkwinsize` prints nothing), because bash spells the option only in `shopt`.
The gate itself is bash's: `shopt -u checkwinsize` stops the refresh completely,
and turning the option back on does not retroactively apply the change that passed
while it was off (measured, both rows).

Pinned in `safe/fdshell/tests/winsize.rs`:
`a_resize_lands_before_the_next_command` (the refresh point and the child's rows),
`the_option_off_keeps_the_numbers_the_row_set`,
`a_fresh_pty_seed_is_the_measured_default`,
`a_trap_on_sigwinch_and_the_shell_both_get_the_mask` and
`a_denied_name_stays_out_of_the_child_env`; the rule table itself in
`safe/fdshell/src/winsize/tests.rs`.

## `set -m` is fdshell's option table too (monitor mode, task #684)

`set -m` / `set -o monitor` is bash's option (job control in a non-interactive
shell) and fdshell implements it, as the one table's row with the `$-` byte `m`.
Three measured facts shape the divergence, all from bash 5.3.20 on this host
(2026-12-02):

- `shopt monitor` answers here (`invalid shell option name`, rc 1, in bash) —
  the `checkwinsize` mirror read from the other side: fdshell's single table
  answers where bash has the name only in one of the two commands. The pins
  (`tests/shopt.rs::monitor_answers_through_the_one_table`,
  `tests/set_opts.rs::monitor_is_the_same_option_as_dash_o_monitor`) keep the
  two spellings one design, not two exceptions.
- `$-` prints **fdshell's table order** (pinned single-flag rows); bash prints
  its own fixed order — `set -m -e -u -x -C -f -v` then `$-` is `efhmuvxBCc`,
  not insertion order and not this table's order.
- bash's interactive shells have `m` **on by default** (`bash -i` on a pty
  answers `imBHs`), and `set +m` there turns job control back off (measured).
  fdshell seeds the bit the same way — the interactive seed
  (`safe/fdshell/src/repl/run/seed.rs`) turns it on, the default is off — so
  the bit, not the interactive flag, is the mode; README's job-control section
  owns what the mode does.

## `set -o posix` is fdshell's option table too (posix mode, task #631)

`set -o posix` / `set +o posix` is bash's option and fdshell implements it, as
the one table's row with **no `$-` byte** (measured on bash 5.3.20 on this host,
2026-12-14: `set -o posix; echo $-` still answers `hBc`, and the option is off in
both modes). What the bit turns on is one rule, and README's redirection section
owns it: a failing report on a POSIX special builtin converts in the default mode
and ends the run under `set -o posix` — the rule's family is task #771's, below.
The pins are
`tests/redirect.rs::a_posix_special_builtin_open_ends_the_run` (the posix aborts,
the two never-opened-close control rows and the subshell row),
`tests/redirect.rs::failing_open_fails_the_command_and_continues` (the default
mode's conversion of the same names), and
`tests/redirect_scope.rs::a_special_statement_open_converts_or_aborts_on_the_posix_bit`
(`unset`/`umask`).

Three parts of the surface stay out, each a measured decision, not an omission:

- **The abort channel's shape is bash's default mode, decided by task #771**
  (measured on bash 5.3.20 on this host, 2026-12-18): every runtime report —
  usage, expansion, chdir, parse, the `read` grammars — converts in the default
  mode (printed, status 1, the shell continues; `cd ""; echo after` → `after`,
  rc 0), and under `set -o posix` a special builtin's runtime report keeps the
  abort (`set -o posix; set -Z; echo after` → no tail, rc 1; `. /nope/f` keeps
  the abort too — `.` is on `SPECIAL`). The one widening produces both halves
  because the gate is name-based (`is_special(name) && posix`), not
  frame-based.   The pins moved with the flip: `tests/hash.rs`,
  `tests/cd_expand.rs` and `tests/ulimit.rs` carry the converted shape, and
  `tests/redirect.rs::the_decision_halves_convert_in_default_and_abort_under_posix`
  pins one row per half. Task #809 closed the last four holdouts the same
  way — `fc`, `history`, `timeout` and `sendmsg` now ride the runtime
  channel under `CmdError::BuiltinFailed` (their dispatch bridges in
  `intercept/dispatch/bridge.rs`): `tests/history.rs::history_bad_option_converts_and_continues`,
  `tests/history.rs::fc_bad_option_converts_and_continues`,
  `tests/timeout.rs::timeout_bad_option_converts_and_continues` and
  `tests/sendmsg.rs::sendmsg_bad_socket_converts_and_continues`. The
  residuals are measured, not omitted:
  - the rc of a converted usage error is 1 where bash's are 2 (the conversion
    rule of task #179 owns the value);
  - `export -Z` is silent in fdshell — the report is missing, not aborting
    (a different gap, recorded in the task's summary);
  - bash's posix mode aborts on `source /nope/f`, a `readonly` violation and
    `trap BADSIG`, while fdshell's `SPECIAL` carries only `.` and those three
    report through run-arm writes no frame gate sees — three named divergences;
  - bash truncates the line remainder on a readonly violation
    (`readonly x=1; x=2; echo b` prints no `b`); fdshell continues the whole
    line. A nounset / `${v:?}` failure is fatal in `-c` and script-file mode
    (task #798: the run ends at the failing statement with status 1, the
    REPL continues), except that a forked external command's redirect-target
    expansion dies with the child as bash's does; the `-c` rc stays 1, not
    bash's 127;
  - `LaunchError`'s non-redirect frames still abort (`run/cmd.rs`'s
    `classifies_launch` gate); no measured row exercises them;
  - the EXIT trap does not run on a genuine abort — the residual shapes are the
    parse error and a posix special builtin's abort (attachment 2232's row,
    closed for the default-mode family by the flip);
  - under posix, `return` converts in fdshell where bash's special-builtin rule
    aborts (`set -o posix; return; echo after` → bash rc 2, no tail; fdshell
    rc 0 with the tail): all three raises land namelessly, so the name-based
    gate never fires for them — the nameless raise was justified with the
    `break` row alone (bash's posix mode continues on a bare `break` too), so
    this row is an unnamed divergence of that choice;
  - a `return` inside a **sourced** script now prints `ReturnOutsideFunction`
    and continues the sourced script, where bash returns from the source
    silently (both shells end rc 0, but the report and the status differ, and
    the rest of the sourced script runs here — the raise's `in_frame()` check,
    recorded with no pin).
- **`umask` aborts under posix mode in fdshell and not in bash.** bash's posix
  mode continues for `umask` because it is not a POSIX special builtin; fdshell's
  `SPECIAL` list carries it as the documented UNIX extension, so the bit gates it
  too (README's accepted divergence, now visible on both sides of the bit).
- **`--posix` is not a CLI flag.** fdshell's CLI parses `--dirfd`, `--fd` and
  positionals only; the option is set from inside the script.

The one-table mirror is a divergence in fdshell's favour, as it is for `monitor`
and `checkwinsize`: `shopt -s posix` answers here at rc 0 where bash rejects the
name (`shopt: posix: invalid shell option name`, rc 1). Pinned as
`tests/set_opts.rs::posix_answers_through_the_one_table`, not fixed.

## `SHELLOPTS`, `BASHOPTS` and `BASH_VERSINFO` are carried, with two divergences (task #772)

bash carries three shell-state names in every shell, and fdshell carries all
three — as shell-maintained rows written at the startup seed and refreshed at the
one door that writes an option bit (`ShellState::set_option`), so a mid-script
`set -o posix` shows up in `$SHELLOPTS` the way bash's does. Measured on bash
5.3.20 on this host (2026-12-14), and matched here: `set -o posix` appends
`posix` to `$SHELLOPTS`, `set +o posix` takes it back off, and **none of the three
is exported** — `env | grep -E '^(SHELLOPTS|BASHOPTS|BASH_VERSINFO)'` answers
nothing at rc 1 in a `bash -c` and in an interactive pty shell alike, and an
explicit `export SHELLOPTS` is the only exporter, carrying the current value and
updated by later toggles. All three are readonly: `SHELLOPTS=x` answers
`readonly variable` at rc 1 and `unset SHELLOPTS` answers
`cannot unset: readonly variable` at rc 1. Pinned in
`tests/shellnames.rs` (`the_startup_rows_carry_the_default_options`,
`set_o_posix_appends_to_shell_opts`, `shell_opts_is_readonly`,
`the_names_are_not_exported`,
`an_explicit_export_carries_the_value_and_a_toggle_updates_it`,
`a_subshells_toggle_does_not_reach_the_parent`, `set_lists_the_three_names`) and in
`src/shellnames/tests.rs`.

Two divergences, both pinned rather than fixed:

- **Both derived names carry the same list.** bash splits its option table into a
  `set` family and a `shopt` family; fdshell has **one** table that `set -o` and
  `shopt` both read, so `$SHELLOPTS` and `$BASHOPTS` render the same enabled names
  in the table's own order. Splitting the two lists would need a per-row family
  fact for two names whose only difference would be a filter, and would leave
  `builtin_first` and `strict` (fdshell's own, owned by neither family) in neither
  list — the one-table mirror as it already is for `monitor` and `checkwinsize`.
  Pinned by `tests/shellnames.rs::shopt_nullglob_reaches_both_names`.
- **`BASH_VERSINFO` has three fields, not six.** fdshell's array is its own
  version split on `.` (`0 1 0`); bash's carries `5 3 20 1 release
  x86_64-pc-linux-gnu`. bash's fifth field is a *build* triple, not `uname`'s
  `machine`, so a wrapper in `unsafe/sys` would not buy parity either. Pinned by
  `tests/shellnames.rs::bash_versinfo_is_an_array`.

## `BASH_VERSION` is carried, bare and writable (task #810)

bash reports its own version string in `BASH_VERSION` (`5.3.20(1)-release` on
bash 5.3.20, measured on this host 2026-12-18 and re-verified 2026-12-24) and
it is **writable**: `BASH_VERSION=x` answers rc 0 and the value sticks, and
`unset BASH_VERSION` answers rc 0 and then `[]` — unlike the three names above,
which are readonly. fdshell carries the name as a shell-maintained startup
seed beside them, with three divergences, all pinned rather than fixed:

- **Bare, not a release string.** The value is `CARGO_PKG_VERSION` alone
  (`0.1.0`); fdshell has no patchlevel or release-status concept behind bash's
  `(1)-release` suffix. Pinned by `tests/shellnames.rs::bash_version_carries_the_bare_version`
  (`declare -p` shows `declare -- BASH_VERSION="0.1.0"` — no `-r`, no `-x`).
- **Writable and unsettable.** The seed adds no readonly mark and the
  option-bit refresh never rewrites the name, so an assignment survives a
  toggle and `local` shadows it inside a function with the outer value
  preserved. Pinned by `tests/shellnames.rs::bash_version_is_writable_and_unsettable`
  and `src/shellnames/tests.rs::a_toggle_does_not_clobber_a_bash_version_assignment`.
- **Not exported by default, inherited value overwritten.** A clean startup
  ships no row, and an explicit `export BASH_VERSION` ships the current value.
  An inherited row keeps its export-ness but its value is overwritten by the
  seed — the `IFS` precedent — so `env BASH_VERSION=zzz fdshell -c …` answers
  `0.1.0` in-shell and in the child. Pinned by
  `tests/shellnames.rs::an_explicit_export_of_bash_version_carries_the_current_value`,
  `tests/shellnames.rs::an_inherited_bash_version_is_overwritten_by_the_seed`
  and `src/shellnames/tests.rs::an_inherited_bash_version_row_is_rewritten_not_kept`.

## The `fg`/`bg` jobspec surface (audit #6.9, task #683)

`fg` and `bg` take the job-spec words XBD 3.182 lists — `%%`, `%+`, `%-`, `%n`,
`%str`, `%?str` — through fdshell's one resolver (`safe/fdshell/src/state/jobs/spec.rs`),
the one `jobs` uses, and every form answers the job bash's equivalent form
answers: the whole matrix is pinned end-to-end through both builtins, one
sub-run per form, measured against bash 5.3.20 on this host (2026-12-03).
README's job-control section owns the mechanism and the pins; this section
records only where the surface parts from POSIX.

- **The default operand is the launch stamp** — the resolver's current/previous
  rule, whose listing face the README records — so where XBD 3.121/3.286 make a
  suspended job the current job, the shells part. Measured: under `-c` with
  `set -m` bash answers the newest launch too, its status display stale until a
  prompt notices (`tests/fg.rs::the_default_operand_answers_the_newest_launch_bash_measures_too`
  and `tests/bg.rs::the_default_operand_names_the_word_as_typed_where_bash_names_a_number`
  — the second is also the naming divergence: fdshell names the word as typed,
  bash the job number it has); where a prompt has noticed a stop, bash's current
  job is the suspended one and its `bg` resumes it while fdshell still answers
  the newest launch
  (`tests/job_control.rs::the_default_operand_at_a_prompt_answers_the_newest_launch_where_bash_resumes_the_stopped_job`).
- **fdshell's own two handles**, `&name` and a bare pid, sit on top of XBD 3.182's
  `%`-forms list; bash insists on the `%` there (measured, recorded in README).
  Pins through both builtins: `tests/fg.rs::every_jobspec_form_brought_forward_is_announced_by_its_command_line`
  and `tests/bg.rs::every_jobspec_form_that_resumes_a_stopped_job_prints_its_report_line`
  (their `&job` sub-runs; bash cannot parse `&>&job` as a launch at all, measured).
- **One actionable line and the report converts** is fdshell's error shape off a
  prompt, at bash's rc: the ambiguity is reported at status 1, the report
  converts (task #771) and the run carries on, its builtin's status landing in
  the next command's `$?` — bash answers an ambiguous `%str` through `fg`/`bg`
  with its own one line and carries on the same way, so both shells carry on
  (measured; `jobs`' two-line split stays the README's own recorded shape).
  Pins: `tests/fg.rs::an_ambiguous_match_through_fg_is_one_line_at_bashs_rc`,
  `tests/bg.rs::an_ambiguous_match_through_bg_is_one_line_at_bashs_rc` — rc 0
  with the tail, each shell's own wording. **At a prompt both shells
  print-and-carry-on** — the prompt's shape is new:
  `tests/job_control.rs::an_ambiguous_jobspec_at_a_prompt_is_one_line_and_the_shell_carries_on`,
  `::with_the_mode_off_at_a_prompt_both_commands_answer_the_error_and_carry_on`
  (the `set +m` gate, bash measured answering the same rule with its own words).
- **The report line stays fdshell's** — single-spaced, verbatim command, the
  shape README pins and open decision 6 keeps — so a resumed job's line
  `[<slot>] <marker> <command> &` is pinned as it is on master, at the jobs the
  forms mean: `tests/jobs.rs::the_marker_and_string_forms_answer_the_jobs_they_mean`
  and the two matrix rows above.
- **A stop is said once**, and what a builtins acts on is the snapshot after the
  boundary has spoken — the consumption rule README's round trip records; the
  end-to-end `^Z` → `bg` → `fg` shape is now pinned on a pty at its own counts
  (`tests/job_control.rs::a_stop_then_bg_then_fg_round_trips_the_job_and_the_terminal`,
  bash measured in the same shape first: one stop each, the typed line back twice,
  the next line served; only `bg`'s answer parts, and that divergence is the
  recorded one), with the standalone after-`bg` listing pin
  `tests/bg.rs::the_job_stays_in_the_list_after_bg`.

## The name rule of `for`, `export`, `read` and the function definer (task #166)

POSIX leaves the shape of these names to the implementation: XCU 2.14 (`export`) and 2.14.1
(`read`) call their operands names without a grammar, and the shell grammar's `FOR_CLAUSE` never
constrains the loop variable. bash's rule, measured on bash 5.3.20 on this host (2026-12-06), is
`[A-Za-z_][A-Za-z0-9_]*` — ASCII, non-empty, never a leading digit — and fdshell states it once,
in `safe/fdshell/src/ident.rs`, with the message and its writer next to it. Every row of the
measurement is parity: `export x-y`, `export 1abc`, `export ""`, `export x-y=1`, `export éx`,
`read x-y`, `read v x-y`, `read x-y v`, `for x-y`, `for 1abc`, `for "xy"`, `for 'xy'`, `for x\y`,
`for ""` and `for $v` each print bash's line — `$0` as given, no `line N:` field (the shape
`intercept/getopts/diagnostic.rs` states) — move the status to 1, and let the script continue.
`export` prints one line per rejected operand and still applies the valid ones; `read` prints the
first and stops assigning there.

Two layers, because bash has two. The parse-level surfaces (`for`'s name slot, the function
definer) judge the word **as written**, quotes and backslash included — `for "xy"` reports the
word with its quotes — while the runtime builtins judge the **expanded** operand: `export "v"` is
fine and `export "$n"` with `n=x-y` is the error, named `x-y` — the name word runs
the same assignment pass as the value's (task #632), so the row measures identical. The definer's
set is **wider** than the name rule and stays so: bash defines `x-y()`, `1abc()`, `x*y()`,
`f[g]()`, `f/g()`, `f~g()`, `.fg()`, `..()` and a backtick name, and reports only a name carrying
an expansion (`a$b()`, `$F()`, `function $F`) or an empty one.

Retained divergences, each with its own owner:

- The parse-level report is fdshell's parse-error shape — house rc 1, nothing runs — where bash
  prints its identifier line and keeps going (the statement-by-statement parse, "Quoted keywords
  are command words, quoted control keywords are not" above).
- `unset` validates nothing (measured, task #387; LESSONS "A parse-level keyword inherits an
  operand grammar"), so it gains no check (see "`unset` validates no operand; its option
  surface is bash's" below).
- `local` runs the same rule on its own surface (task #699, landed): one line per rejected
  operand, every valid operand applied in order, status 1, the script continues, and the
  assignment form is named whole with its expanded value. Its empty / `%` / leading-`-` names
  keep the house report (`LocalBadName`, rc 1, the report converts, task #771). The `+=` append form
  appends to the frame's current value (task #776: a first touch starts from nothing), as
  `export`'s does. `declare`/`typeset`/`readonly` land as intercepts on task #732 (one
  handler, three surfaces, this rule's operand shape); `printf -v` lands on task #721 with the
  same operand shape — the runtime layer judges the **expanded** operand, the rejection is
  bash's line at rc 2 and the script continues. `select` is not a builtin to
  fix here: it is the numbered-menu keyword loop (task #870), parsed and run
  like `for`.
- A glued `NAME=(w1 w2 …)` operand on the declaration surfaces is **one** operand
  (task #800), and a region whose name the rule rejects reports its bare **name**
  where a scalar word reports the whole `NAME=value`: bash has no row for the
  shape — it refuses `declare -a 1abc=(1 2)` at parse time — so the word is
  fdshell's own.
- `read $name` keeps fdshell's acceptance — bash rejects `read '$MYVAR'` (measured), pinned in
  `intercept/read/tests.rs` — and `read %x`, `export %x` and the `for %x` fd-array spelling keep
  the `%` namespace's rules ("`%` is a file descriptor namespace" above). `export`'s option words
  (`-p`, `-n` and `--`) stay names (task #578), and the control-operator words of `for`'s name slot
  stay with the answer pinned for them, where bash's tokenizer refuses the row at rc 2.

Pinned in `safe/fdshell/src/ident/tests.rs`, `safe/fdshell/src/parse/for_block/tests.rs`,
`safe/fdshell/src/parse/function_block/tests.rs`, `safe/fdshell/src/intercept/read/tests.rs`,
`safe/fdshell/src/intercept/local/tests.rs`, `safe/fdshell/tests/envvars.rs`,
`safe/fdshell/tests/read.rs`, `safe/fdshell/tests/local.rs` and `safe/fdshell/tests/loops.rs`;
the pin names are listed in the LESSONS entry for this rule.

## `unset` validates no operand; its option surface is bash's (tasks #387, #510)

POSIX puts `unset` in XCU's **Special Built-In Utilities** — the section the page above
cites as XCU 2.14 for `export` — and two sentences of its DESCRIPTION carry the whole
row. *"Unsetting a variable or function that was not previously set shall not be
considered an error and does not cause the shell to abort"*: the leniency is therefore
**POSIX-required**, not merely bash parity. *"If neither `-f` nor `-v` is specified,
name refers to a variable; if a variable by that name does not exist, it is unspecified
whether a function by that name, if any, shall be unset"*: the variable-first,
function-second rule (task #386) resolves that unspecified case, so that row is a
decision, not a gap.

**The leniency half is the design and stays.** `unset`'s detector is **infallible**
(task #290), every operand is a name, and a name no store holds is a run-time no-op at
status 0. Measured on bash 5.3.20 on this host (2026-12-13), every shape below is a
silent rc 0 in both shells — `1abc`, `a-b`, `""`, `1`, `*`, `$#`, `-` and `x*` —
`unset 1` never touches `$1`, and `unset 'a b'` names one variable whose name carries a
space. No identifier check is added (#166/#387 own that).

**The option surface is task #510's, and it is bash's.** `unset [-f] [-v] [-n] [name …]`
reads its leading words through the shared option-word grammar (`safe/fdshell/src/optparse.rs`):
letters cluster, `--` ends the options and is consumed, a lone `-` is a name, and the scan
stops at the first operand, so `unset a -f` keeps `-f` as a name. Each letter reaches its
own namespace — `-f` the function store, `-v` the variable stores — and the precedence is
bash's measured `-f` > `-n` > `-v`. A quoted option word **is** the option (`unset "-f" x`),
because quote removal precedes `internal_getopt` in bash and the tokenizer in fdshell.

The two error paths are **run-time** reports, not parse errors, and the script runs on:
a letter outside `fvn` is bash's pair — `unset: -x: invalid option`, then
`unset: usage: unset [-f] [-v] [-n] [name ...]` — at status 2, naming the **letter** and
not the cluster; `-f` with `-v` is `unset: cannot simultaneously unset a function and a
variable` at status 1. Neither removes anything. A parse-level rejection would lose the
whole statement *and* stop the script where bash runs on (LESSONS, task #290), so the
detector stays infallible and carries the scan's answer to the run arm.

Three rows are recorded rather than closed:

- **`-n` removes nothing.** fdshell has no nameref store, so `-n` is accepted (it is not
  an invalid option) and removes nothing. That matches every bash row fdshell can express
  except `declare -n r=w; unset -n r`, which fdshell cannot express. If a nameref task
  ever lands, `ShellState::unset_in` is where it hooks in.
- **`unset \-f x` is a name here, an option in bash** (`[U]` vs `[1]`): the tokenizer keeps
  an escape pair in the word text, so the word does not start with `-`. That is the
  tokenizer's escape-fold rule (#632), pre-existing and unchanged by #510.
- **`$_` after an option word.** bash's `$_` is the last **word**, fdshell's is the last
  **operand** with the command word as fallback (task #290), so `unset -f` answers
  `[unset]` where bash answers `[-f]`. #290's rule is pinned and documented and the
  statement is a no-op either way, so it stays.

The `line N:` field bash prefixes its internal-error lines with is dropped here, as the
`getopts` section records.

Pinned in `safe/fdshell/tests/unset.rs`:
`every_operand_shape_bash_accepts_is_a_plain_name` (the leniency rows),
`each_option_letter_reaches_its_own_namespace`,
`an_invalid_option_is_bashs_pair_and_the_script_continues`,
`the_function_and_variable_options_together_are_a_conflict`,
`the_option_scan_stops_at_the_first_operand` and `a_quoted_option_word_is_the_option`
(the two recorded divergences are its last rows). Code owners:
`safe/fdshell/src/parse/detect_keyword/unset.rs` (the infallible detector and the scan),
`safe/fdshell/src/run_dispatch/unset.rs` (the namespace rule and the two reports) and
`safe/fdshell/src/state/functions.rs` (`unset_in`); measurement owners: the LESSONS entry
for task #290 and task #510.

## `[[ … ]]` is a bash extension (task #457)

POSIX has no `[[ … ]]`: the standard's conditional is the `test` special
builtin and its `[` spelling, and everything `[[ ]]` adds — the opaque body,
the pattern operators, `&&`/`||` inside the brackets — is a bash (and ksh)
extension. fdshell implements it, so the rows below are the extension's own
edges, measured on bash 5.3.20 (2026-12-13) and pinned in
`safe/fdshell/src/tests/bracket.rs`:

- **A malformed ERE pattern is rc 1, not bash's rc 2** (task #756). `=~`
  matches an extended regular expression and fills `BASH_REMATCH`, and the
  engine is fdshell's own (the workspace is `#![no_std]` with no regex
  dependency), so the malformed rows are the engine's report and join the
  shell-wide rc-1 family above: `[[ a =~ [ ]]`, `[[ a =~ a{2,1} ]]`,
  `[[ a =~ [z-a] ]]`, `[[ a =~ [[:bogus:]] ]]` and `[[ a =~ * ]]` answer
  ``[[ ]]: malformed ERE pattern`` at rc 1 where bash's `regcomp` answers rc 2
  with the libc's own wording. The right-hand side's word-boundary errors
  (`[[ ab =~ a)b ]]`, `a&b`, `a;b`, `a<b`) are the same family — bash's
  syntax errors.
- **A quoted `^` as the first byte of a bracket expression is a member, not the
  negation marker** (task #756). fdshell's rule is one rule — a quoted byte is
  data, the `==` side's own — so `["^"x]` is the member set `{^, x}` and
  `[[ a =~ ["^"x] ]]` is false. bash's `=~` right-hand side unquotes
  differently inside a bracket: it strips the quotes there, so the same pattern
  reaches `regcomp` as `[^x]` and negates (`[[ a =~ ["^"x] ]]` holds, `[[ x =~
  ["^"x] ]]` does not). Everywhere else the two agree — a quoted `|`, `*` or
  `^` outside a bracket is a literal byte in both.
- **An unquoted `\]` inside a bracket expression is read as a class member
  here; bash folds the escape away first, so its `]` closes the class** (task
  #756). The quoted-`^` row's one rule, reached differently: bash strips `\X`
  escapes on the `=~` right-hand side **before** `regcomp`, so a lone
  backslash can never escape a `]` there — the folded `]` is just a closer —
  while fdshell folds the pair but keeps the folded `]` quoted, so its class
  scan reads it as a member and the class never closes or swallows the closer.
  Measured (bash 5.3.20, LHS `a`): `[[ a =~ [a\] ]]` is rc 0 / `a` in bash, rc
  1 malformed here; `[[ a =~ [a\]] ]]` and `[[ a =~ [a\]b] ]]` are rc 1 in
  bash but match `a` here (false-match direction); `[[ a =~ []\] ]]` is a
  silent rc 1 in bash, a malformed report here. Parity needs a mask that tells
  an escaped byte from a source-quoted one — out of this task's scope.
- **The ERE semantics follow the host's libc `regcomp`** (task #756), measured
  on glibc rather than on POSIX: `{,m}` and `{,}` mean `{0,m}`, an empty
  alternative is accepted (`[[ b =~ a||b ]]` matches), `\w`/`\b` are literal
  bytes and `\2` is a literal digit (no backreferences), `[!abc]` does **not**
  negate — only `[^…]` does, where the glob matcher's `[!…]` does — `$` anchors
  only at the end of the expression while `^` anchors wherever it is written,
  and an interval count past the engine's cap is a malformed pattern where the
  libc says `Regular expression too big`.
- **A malformed expression is rc 1, not bash's rc 2 — and it converts.** bash
  reports a syntax error at parse time and aborts; fdshell's expression is
  parsed when the statement runs, and its report joins the shell-wide rc-1
  family every other parse error is in (`if`, `((expr))`, `let`) — but the
  report converts (task #771): `[[ a =~ ]]; echo after` answers the report plus
  `after` at rc 0, where bash's parse-time abort leaves no tail. The converted
  shape is the divergence; the status does not match either.
- **`-a` and `-o` are not connectives.** Inside `[[ ]]` bash refuses them
  (`[[ a -a b ]]` is a syntax error, rc 2), and fdshell's grammar does too —
  the two words reach the malformed-expression report — while `[[ -a file ]]`
  is a *unary* test in bash (rc 0 for an existing file) and a malformed
  expression here.
- **The integer comparisons evaluate their operands arithmetically** (task
  #757). `-eq`, `-ne`, `-lt`, `-le`, `-gt` and `-ge` are registry rows for the
  grammar, but their **operands** are not the registry's: bash evaluates both
  sides arithmetically inside `[[ ]]`, and so does fdshell — `[[ 0x3 -eq 3 ]]`
  holds, `[[ " 3 " -eq 3 ]]` holds, `[[ x -eq y ]]` is true (0 -eq 0),
  `[[ 2#11 -eq 3 ]]` holds, and `x=0; [[ x++ -eq 0 ]]` compares the
  pre-increment value and writes `x` back. `[`/`test` keeps the **strict**
  decimal reading, where bash agrees with it (`[ x -eq y ]` is `integer
  expression expected`, rc 2; here `test: operand is not an integer`, rc 2), so
  the leniency lives on the `[[ ]]` surface alone (`bracket/eval/intcmp.rs`).
  One divergence remains, and it is the failure path: bash **warns**
  (`value too great for base`, `division by 0`), reads the conditional as false
  and continues, while fdshell reports through the `Resolve` frame and ends the
  run — `((expr))` and `let` already report the same way, and bash's own
  `$((…))` aborts on an arithmetic error too (measured: `echo a; x=$((1/0));
  echo b` prints `a` and exits 1). So `[[ 1 -eq 0/0 ]]` and `[[ 5#5 -eq 5 ]]`
  report here.
  Pinned in `safe/fdshell/src/tests/bracket.rs`
  (`integer_comparisons_evaluate_arithmetically`,
  `every_integer_arm_is_pinned_both_ways`,
  `an_integer_operand_carries_its_side_effect`,
  `an_arithmetic_failure_reports_with_its_own_frame`) and, for the strict side
  the fix must not relax, in
  `safe/fdshell/tests/test.rs::bracket_test_integer_comparison_stays_strict`.
- **A trailing redirect is a parse error**, exactly as for `((expr))`:
  `[[ a ]] > f` reports here where bash runs it. A trailing pipeline is
  parity (task #823): `[[ a ]] | cat` runs as a pipeline whose first stage
  is the conditional, and `&` backgrounds like any other statement. Pinned
  in `safe/fdshell/src/parse/tests.rs::bracket_command_pipe_is_a_pipeline_first_stage`,
  `safe/fdshell/tests/pipeline.rs::bracket_command_pipe_first_stage` and
  `safe/fdshell/tests/pipestatus.rs::keyword_command_first_stage_reports_its_status`.
- **`-fdsize±N` is a `test`-only extension.** It stays outside the shared
  registry (a prefix family, not a row), so it is no primary of `[[ ]]`.
- **A positional on the pattern side takes the `case` rule.** `[[ a == "$@" ]]`
  with `set -- a b` matches the **first** positional here, because the pattern
  side is `case`'s pattern word (take-first); bash's `[[ ]]` expands `"$@"` to
  the whole list, so `[[ "a b" == "$@" ]]` holds there and not here.

## Strict mode

`shopt -s strict` is an opt-in FDSHELL extension: it bans absolute paths and
implicit-CWD resolution for the `*at` builtins, redirect targets and program
words, requiring every operation to be pinned to an explicit descriptor. A
portable script that relies on absolute paths must not enable it. Without
`strict`, path handling follows POSIX.

## The `PATH` search reads the shell's variable table (task #738)

POSIX leaves where a shell's `PATH` search takes its list to the implementation, and
fdshell takes bash's answer: the **shell variable**, not the process environment. The
read is the one `ShellState::var_value` lookup `$PATH` expands through, so an in-script
assignment, the append form (`PATH="$PATH:<dir>"`), the scoped-prefix form
(`PATH=<dir> prog`) and `export PATH=<dir>` all reach the search, and the child
environment agrees with it — one fact, one lookup, the `HOME` rule of task #282. A
startup `PATH` keeps working through the inherited-environment fallback the lookup
already has.

An **empty** `PATH` value is one `.` entry: POSIX leaves it implementation-defined,
bash searches the working directory, and fdshell measures the same in both modes —
`PATH=; prog` runs a `prog` beside the shell, and under `strict` the relative `.`
entry resolves against the pinned base. The unset-name fallback
(`/usr/local/bin:/usr/bin:/bin`) is unchanged. Pinned in
`safe/fdshell/tests/path_search.rs` and `safe/fdshell/src/exec/search/tests.rs`.
