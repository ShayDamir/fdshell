# The shell language

fdshell follows the POSIX shell language, with the extensions listed above
and in [POSIX_COMPATIBILITY.md](../../POSIX_COMPATIBILITY.md).

## Words and quoting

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

## Variables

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
named task) and `unset %arr[%src]` removes one array entry. Inside a block
(task #46) the close is scoped like a binding: the name is unset for the
rest of the block and the outer binding returns at the block's end. An unbound name is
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

## Parameter expansion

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

## Command substitution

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
[Redirection](redirection.md#redirection) (POSIX #2.9.1, task #426).

A word that carries a substitution region is never the `name(` definer of a
function definition — the shapes bash writes as definitions carry no region. An
unterminated region (`$( echo true`) is reported as `unexpected end of input`
with the caret, rc 1.

The region expands in every word position the shell expands: a command name
(word 0) — see [The command word (word 0)](#the-command-word-word-0) — an
argument, an assignment value, a `for` list (see [For-list
words](#for-list-words)), a here-string word, a **redirection target**
(`echo hi > $(echo f)` writes the file `f`, see
[Redirection](redirection.md#redirection)), and `cd`'s operand (`d=sub; cd $d` moves the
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

## The command word (word 0)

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
  substitution](#command-substitution) and [Redirection](redirection.md#redirection)
  (POSIX #2.9.1, task #426).

An empty command name is fdshell's missing-command error at rc 1 where bash
prints `: command not found` at rc 127. A scoped `NAME=value` prefix applies
**around** the expansion, so `IFS=: $(printf "echo:hi") zz` splits on the
*scoped* `IFS` and runs `echo hi zz`, where bash splits with the shell's
`IFS` and reports `echo:hi` (pin:
`tests/cmd_subst.rs::word0_scoped_ifs_divergence`, which also pins the
`IFS=:; …` form). Pins: the `word0_*` family in
`safe/fdshell/tests/cmd_subst.rs` and `safe/fdshell/src/command_word/tests.rs`.

## Process substitution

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
the word ([POSIX_COMPATIBILITY.md](../../POSIX_COMPATIBILITY.md) "Operators are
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

## Word splitting and pathname expansion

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
the target's own base ([Redirection](redirection.md#redirection)). `[!…]` and `[^…]` negate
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
is the stored fd ([POSIX_COMPATIBILITY.md](../../POSIX_COMPATIBILITY.md#-is-a-file-descriptor-namespace)),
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

## For-list words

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

## Command lookup table (`hash`)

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

## Brace expansion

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
word starts" in [POSIX_COMPATIBILITY.md](../../POSIX_COMPATIBILITY.md)): braces in an
io-number **prefix** still produce several redirect words, so `{3,4}>f` runs one
`cat` with fds 3 and 4 on `f` where bash runs `cat 3` and `cat 4`; a redirect
that **precedes** the ambiguous one is left unopened, where bash opens it
(`echo x >out >{a,b}` creates no `out`); the attached one-non-empty-word form
`>{,zz}` is a parse error where bash opens `zz`; and the async form
`echo x >{a,b} &` is refused in the parent (rc 1), where bash prints the
diagnostic in the child and its own status is 0. A failed redirection now fails
only the command at bash's parity (task #179).

## Arithmetic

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
([POSIX_COMPATIBILITY.md](../../POSIX_COMPATIBILITY.md#-names-background-tasks)).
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
