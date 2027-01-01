# Expansion and quoting

## Positional parameters: the deque is `$1..$N`, and `$0` is a separate parameter

`state.positional` holds **only** `$1..$N` (0-based storage, so `get(idx - 1)`
is `$idx`), and `$0` lives in `state.program_name`, which `set --`, function
calls, `source` and `shift` never touch. The entanglement that earned this
entry: the deque used to be the `$1..` store *and* the pseudo-`$0` slot, so
`set -- a b c` made `$1` = `b`, and a function call that pushed its name at
index 0 leaked it into `$0`, `$#`, `$@` and `$*`. The old index map was
bash-correct *only* in CLI mode, where a pseudo-`$0` sat at index 0 — so
fixing the index map without dropping the function-name push breaks function
`$1`, and fixing the push alone turns functions into the off-by-one case; the
two must land in one task.

Measured bash facts that fix the seeds (do not "fix" them toward a 0-based
deque): in **every** CLI mode bash's `$0` is argv[0] and
`set --`/functions/`source` never rebind it, so fdshell's existing 1-based
parameter numbering *is* bash's argv semantics — the CLI seeds must not be
re-based. `-c` mode is the sharp edge: `bash -c 'echo $0' a b` prints `a`, the
**first extra argument** (argv[1]), because bash re-bases the extras to
`$0..`; fdshell keeps them as `$1..` and pins `$0` to the invocation name
(accepted divergence, README), which is what keeps the `CliArgument(i)` traces
and `explain`'s `argv[i]` phrasing stable. Script mode seeds `$0` by popping
the path off the deque in `main.rs`, and the pop is keyed on `Origin::File`,
so `--fd N` (no path word) must not pop.

**Superseded claims, stated so they cannot contradict the code:**
"keep `set --` and `source` consistent by having both replace the whole deque"
is dead — the consistency rule is "both rebind `$1..` and leave `$0` alone". A
superseded lesson is rewritten in place (task #134), never left beside the
code it no longer describes.

## The splice word's length **is** the word path's name-run cap

To reuse the word expansion path for a construct whose own syntax already says
where the reference ends, hand it a word of exactly that length and an
all-`Unquoted` mask: `substitute/arg/arms.rs` caps a name arm at
`region_len(mask, idx) - 1`, so the cap is the word, not a parameter you pass.
The arithmetic pre-expansion pass's unbraced `$1` is the case that earned the
entry (task #517): the body byte after `$1` is often another digit, and a word
built from the whole digit run would carry it into the reference where bash
reads `${1}` then a literal `0`. A **two-byte** `$` + trigger word makes the
cap 1, which is what produces bash's `30` and keeps `$0..$9` the only unbraced
positionals; task #762 gave the word path's digit arm the same one-digit rule,
so that row no longer rests on the cap alone. The same move is what makes
`${…}` regions, `$*`/`$@` and the `set -u` report free: they are the word
path's, so no arithmetic code re-states the join or the nounset rule.

Pins:
`safe/fdshell/src/arith/tests.rs::arith_unbraced_specials_splice_like_the_word_path`,
`safe/fdshell/tests/arith.rs::arith_unbraced_specials_match_bash_on_every_surface`.

## A POSIX `[[:class:]]` inside a bracket carries its own `]`, so the class must be recognized before the span is closed
A bracket expression's content is delimited by the *first* unquoted `]` (after
the special leading-`]`-as-member rule). A POSIX class such as `[[:alpha:]]`
contains a `]` *inside* the class, so a naive span finder stops at the class's
inner `]` and treats the rest (`alpha:]]`) as trailing members — the class is
silently mis-parsed and `[[:alpha:]]a` no longer matches `a`. The span walker
(`glob/match/bracket/span.rs`) must detect the `[:name:]` sequence (an
unquoted `:` opening a class, closed by `:]`) and skip past its inner `]`, so
the bracket's real closing `]` is the one *after* the class. The membership
side (`bracket/class.rs::class_contains`) then maps the class name to a byte
predicate. Keep the two in lockstep: a class the span walker recognizes but
`class_contains` does not (or vice versa) re-opens the divergence. Unknown
class names fall through to literal members (bash treats an unrecognized
`[:…:]` as the literal bytes), so `class_contains` returns `Option<bool>` —
`None` means "not a class, treat as literal" — not `bool`, which would force a
guess.

## Word 0 is a substitution surface: expand it once, in the parent, and gate on raw text
Task #268 made the command-name position expand like an argument:
`$(echo echo) hi` runs `echo hi`, and the same for backticks, `$(( … ))`,
`$name`, `%fd`/`%CWD` and a leading `~`. The design rules, each one a trap:

1. **Expand at the earliest point that covers every dispatch path, not at each lookup surface.**
`run/cmd.rs::run_cmd` expands word 0 before the function lookup, `intercept`
dispatch, the builtin keywords and the `PATH` lookup, so all of them see one
answer. Expanding in `child/external.rs` (the old word-0 glob site) left
`command`/`builtin`/`exec`/`become`/`timeout` and every pipeline stage a
literal name, and each surface had to re-implement the split.
`command_word::expand` returns `Cow<CommandLine>`, and a word with no trigger,
no escape pair and no unquoted pattern is returned **borrowed**, so the common
command line pays nothing for the pass.
2. **The gate is a raw-text test, never a mask test.** bash's double quotes
never suppress command substitution, so `"$(echo echo)" hi` runs `echo hi` —
and that word's mask is `true` on every byte, `$(` included. A mask-gated gate
(`trigger byte && !mask`) keeps the bash-parity case literal.
`fields::has_trigger` reads bytes only; the fast path
(`fields::passes_through`) is
"no trigger byte, no `\`, no *unquoted* pattern byte".
3. **Never fold the word before the substitution pass.** A `'…'` span reaches
word 0 in the single-quote encoding (`\$`, `` \` ``, `\\`), and the
substitution pass is what decodes it; folding first turns `'\$HOME'` into
`$HOME` and the pass then expands a variable the user quoted away (the same
reason the heredoc delimiter folds in the quote-removal pass, above). Word 0's
fold is now the fold inside `substitute_args` — the "fold at every surface"
rule keeps holding, the surface list only moved.
4. **Glob exactly once, inside the expansion.** The child globbed word 0
itself and split it (the word-0 path in `child/external.rs`, since deleted);
with the parent doing it, the child must not, or `$(echo ./e)*` globs twice
and the second pass globs the already-expanded `./ea`. The child's word-0 glob
and split are gone: it resolves the field the parent produced.
5. **The empty-expansion rule needs the quoted *span* flag, not the mask.**
"An unquoted empty expansion is not a word, so the next field becomes the command"
is a property of the *word*, and `command_mask` cannot say it — `"$(true)"`
has every bit set and is a word whose name is empty.
`CommandLine::command_quoted` (from `word_quoted::word_quoted`) is the flag;
with it set the field list gets exactly one (empty) field, the quoted-empty
rule shared with "For-list words".
6. **Fields 1.. of a multi-field expansion must reach the child unexpanded.**
They are re-injected as argument words, and a `$`/`` ` `` byte in the child's
argv is *its* trigger, so they arrive in the single-quote encoding with every
mask bit `true` (`command_word/args.rs::quote_encode`): `$(echo '$HOME') x`
looks up the literal name `$HOME`. Without the encoding the child expands it.
7. **Measure against `bash -c` before pinning, and pin the report, not only the rc.**
The empty command name and an unmatched literal pattern are fdshell's
missing-command error at rc 1 where bash prints `: command not found` at rc
127; a pin that only asserts `rc != 0` passes for the wrong reason when the
lookup is skipped entirely (an empty name, a name consumed from the next
field, a fold that produced the wrong text). The quoted word-0 name `""` is
asserted with `err.contains("\"\"")` for that reason.
8. A scoped `NAME=value` prefix is applied **around** the word-0 expansion
(the command name sees `E=echo; $(echo $E)`) and restored before the launch,
because the child applies the prefix itself after substituting its args. The
visible corner: `IFS=: $(printf "echo:hi") zz` splits word 0 on the scoped
`IFS` (fdshell runs `echo hi zz`), where bash splits with the shell's `IFS`
and reports the name `echo:hi`. Documented in README "The command word
(word 0)", pinned by name in
`safe/fdshell/tests/cmd_subst.rs::word0_scoped_ifs_divergence` (which also
pins the bash-parity form `IFS=:; $(printf "echo:hi") zz` — the same split
when `IFS` is set as its own statement), not by accident.
9. **The rule holds at dispatch granularity too (task #481): the stage child keeps ONE decision point, `child_main`.**
A name written as a pipeline stage is a full command, so it resolves the plain
path's way — user function first, then **both** builtin tables, then `PATH` —
and the function arm belongs at `child_main`'s existing decision, where the
capture socket, the stage's redirects, arg substitution, the scoped prefix and
the trace have already run; putting it in `pipeline/child.rs` would
re-implement all of them. The arm is reached only through the caller that owns
the **stage's own text** (the plain launch passes `None`): the parse layer
carries each stage's slice — the block stage already carried one for
`run_parsed`, and `parse/cmdline/stage.rs` now carries one per command stage —
because `function_call::call` needs the text for the positional/frame traces,
and an arm that synthesised one would lose the stage's position. The plain
path's functions stay in `run/parent.rs` (they already run there), and
fdshell's own forked keywords must not gain the arm: `timeout 1 f` resolves as
an external command, as bash's coreutils `timeout` does.
**Task #381 was the same rule, not an exception to it — the trap this entry set:**
the intercepted table gains its own arm at the same decision, and the
**whole** table moves, because the stage's fork is the child's own copy of the
state, so every handler's mutation (cwd, options, positionals, exports,
aliases, frames) dies with the fork — bash's stage-subshell rule, arrived at
by the design instead of special-cased per builtin. The arm re-enters
`intercept::try_intercept` with the stage's text so the owners stay put:
`child_main` decides which arm runs, `try_intercept` keeps the intercepts'
trace (raw arguments; `set` traces itself) and the `$_` set, and the generic
trace is gated on the answer so one line is printed per command on both paths.
A handler's own report maps to `ChildProcessError::StageFailed` because the
parent cannot tell a stage's failure from a forked builtin's, while the `Ok`
arm reports the child's own last status — which is why a middle stage's
`exit 3` is invisible and only the last stage's is the pipeline's code. Pins:
`safe/fdshell/tests/pipeline.rs::a_function_stage_runs_the_function` and the
redirect/status/subshell/trace/prefix tests beside it, plus
`parse/pipeline/stage/tests.rs::a_command_stage_carries_its_own_text_slice`,
and task #381's family in `safe/fdshell/tests/pipeline.rs` (its headline pin
`an_intercepted_stage_runs_the_intercept_table`); the fork is a subshell, so a
`cd`, an assignment, `exit` and a loop control raised by the body die with the
child. Neighbours that must not move: task **#490**, closed at parity (bash
exempts every stage but the last from `set -e`), task **#186**, closed at
parity by the fold this file's task #292 entry asks for (a `{ … }` written as
a stage runs the group: `tests/group.rs::the_group_runs_as_a_pipeline_stage`),
and its twin **#190**, the same scope, which moves with it, and task **#433**
(the def-prefix redirection), closed at parity, the member that completed
`safe/fdshell/tests/heredoc.rs::function_body_heredoc_shapes_that_stay_divergent`;
the third member, a function stage with a here-doc in its body, is closed here
and now pins bash parity.

## A parent-side intercept's words are a substitution surface: expand before borrowing the state
`hash`'s words expand (task #279): `hash $(echo ls)` hashes the name `ls`, not
the literal `$(echo ls)`, `hash -d $(echo ls)` deletes it, `hash *` names the
matches. The surface is `intercept/hash_cmd.rs::run_hash` →
`substitute::substitute_args` (the argument pipeline: the same call `source`
and `set --` make, and the one-word shape of `command_word::fields`), and the
option word is then parsed on the **expanded** fields. Each rule is a bash
5.3.9 measurement:

1. **Expand before `cell.borrow_mut()`, never inside it.** `substitute_args`
re-borrows the `ForkCell` (IFS, `dotglob`, `%fd`, and a `$( … )` forks), while
`hash`'s whole body used to open with `let mut state = cell.borrow_mut()` on
the line right after the trace. Holding that borrow across the expansion is
the "Never hold a ForkCell borrow across a recursive call that re-borrows"
panic, and the conflict would surface as whatever domain error the borrow's
fallback carries. The shape is `source`'s and `set --`'s: expand, then borrow,
then dispatch on the fields.
2. **The table key must be the same text `prehash` stores for word 0.** The
table is keyed by what word 0's expansion produced (`launch.rs::prehash`
stores the *expanded* command word since task #268), so `hash`'s name words
must go through the same pipeline — fold, substitute, split, glob — or the two
key shapes drift. `hash a\*` with a `PATH` file `a*` is the pin (key `a*`, and
the folded `*` is mask-protected so no glob runs, pinned in a directory full
of `aa`/`ab` matches): the fold did not stop being a rule, it moved surfaces
into `substitute/arg.rs`.
3. **Options are parsed on the expanded fields.** `hash $(echo -r)` clears the
table and `hash $(echo -d) ls` is the delete form, because bash parses options
after expansion. The flag test is `eq_bytes` on the **field**
(`words.first()`), never on `cmdline.args`, and `-d`/`-r` take the *rest* of
the fields as their (expanded) name list.
4. **bash's `hash` is not fdshell's `hash`: pin the extensions, do not "align" them by accident.**
Measured: `hash -r NAME…` **ignores** the names (and `-r nosuch` reports
`not found` while clearing the table), `hash NAME PATH` hashes **each name**
(`hash a b c` reports `a` and `c`, hashes `b`), `hash NAME` on a resolved name
prints **nothing**, the listing is a `hits`/`command` table with `hash -l` as
the re-input form and an empty table prints `hash: hash table empty`, a name
with a `/` (`hash ~/bin`) is accepted silently and stores nothing, and
`-l`/`-t`/`-p`/`--`/unknown-option are a whole option surface. fdshell's
`hash NAME PATH` pin, `hash -r NAME…` removal, printed resolved path,
`name<TAB>path` listing, `not found` for a slash name and `hash: bad usage …`
for 3+ fields (and for a bare `hash -d`, where bash has a getopt diagnostic)
are extensions — every one is pinned and owned by task #375, which owns that
option/list surface. `-d` is the plain delete (present → removed rc 0, missing
→ `hash: NAME: not found` rc 1).
5. **0 fields is the bare listing, not an empty name.** `hash $(true)`,
`hash $@` with no positionals, an unset `$zz` and
`shopt -s nullglob; hash zzz*` all expand to zero words and therefore list the
table, rc 0. A 3+ field line is fdshell's usage error, and both the usage
error and a `failglob` miss **abort the run** where bash skips only the
command (the accepted task #179 family) — pin the rc and the missing
`echo after`.
6. **A unit pin of a substitution surface must pass real masks.** An empty
`args_mask` entry reads as *fully quoted*, so `hash a\*` and `hash *` both
stay literal, `hash $n` never splits, and the row passes for the wrong reason
(LESSONS "No substitution surface takes an empty mask"). Build
`vec![false; w.len()]` per word and, for the quoted rows,
`vec![true; w.len()]`. The pair that legitimately keeps empty masks is the pin
that proves an empty mask **is** a quoted word.
7. **Integrate the glob rows in a scratch CWD.** `hash *` is a real filesystem
query; the row's fixture is this file's `Scratch` guard (pid + counter,
removed on drop, LESSONS #255/#342) with `run_in(bin_dir, cwd, script)`, never
the checkout's directory — otherwise the suite's result depends on the
repository's file names.

## An intercept's operand is a substitution surface, and the raw word decides the fdshell-only forms (task #284)
Task #284 made `cd`'s operand expand: `cd $V`, `cd "$@"`, `cd ~`,
`cd "$(echo sub)"`, `cd $((1+1))` and `cd s*` move the base to the directory
the **expansion** names, where master opened the literal text of every one of
them. The surface is `intercept/cd.rs::run_cd` →
`substitute::substitute_args`, and the decision is handed to `crate::cd::cd`
as a `CdTarget`, which keeps no word rule of its own. Each rule below is a
bash 5.3.9 measurement in a scratch directory holding `sub/`, `aa`, `ab`,
`a b/`, `2/` and a directory literally named `-`:

1. **Expand before `cell.borrow_mut()` — this file borrowed first.** `run_cd`
opened with `let mut state = cell.borrow_mut()` on the line right after
validation, exactly the shape #279 item 1 names. The expansion re-borrows the
`ForkCell` (IFS, `dotglob`, `%fd`), and a `$( … )` in the operand forks a
**grandchild** when `cd` runs in a pipeline stage (the shape #278 item 7 has
for a redirect target). The borrow discipline is the whole requirement, and it
is why the target decision sits between the expansion and the borrow.
2. **The decision is the caller's, so `cd()` takes a `CdTarget`.** Letting
`cd()` match on the words forces it to apply the `-`/`%` rules to the expanded
fields (breaking the fd form) and needs `CmdError` for the usage error — a
cross-domain chain out of the `CdError` module (STYLE §4.3). Four arms
(`Home`/`OldCwd`/`Var`/`Path`) state the rule once. The fd table is keyed by
the **bare** name (`substitute/percent.rs` looks the same key up), so the
caller strips the `%` and it is never added back: the obvious-looking
`ShortCStr::concat(&[&"%", name])` inside the lookup fails every `%` row, and
`cd_to_self` (`Var(c"CWD")` opens `%CWD`) is the pin that dies on it.
3. **The `%name` gate runs on the raw word and skips the pipeline entirely.**
Stronger than "the gate is a raw-text test" (#268 item 2): the pipeline must
not *run* on this word, for two reasons — its `%` arm expands `%dir` to the fd
*number*, so `cd %dir` through it becomes `cd 7`, and a missing name fails
**inside** the pipeline, reporting a `Resolve` error where the fd form's
answer is `fd variable not set` under `CmdError::Cd`. Quoting is no gate
(`cd "%d"` is the fd form; bash has no `%` rule, so parity is free and the
stored fd's `Origin`/trace survives). `cd \%d` starts with `\`, so it takes
the pipeline, folds the pair and reports ENOENT on the literal `%d`, as bash
does. A word carrying another trigger too (`cd %d$(echo x)`) is still the fd
form with the name `d$(echo x)`; master behaves the same, and the
per-substitution owner is task #371.
4. **The `-` form fires on the *expanded* field, not on the literal word.**
The task's hypothesis — that `cd -` is a literal-word rule, because bash cds
into a directory named `-` — is falsified by measuring
**in a directory that contains one**: `cd sub; D=-; cd "$D"` and
`cd sub; set -- -; cd "$@"` both return to `OLDPWD`. `cd ./-` is how that
directory is reached, and the pair is the pin: a `Path("-")` target on such a
directory opens it (`cd/tests.rs::cd_path_dash_opens_the_literal_dir`, which
proves the caller owns the rule because `cd` has none).
5. **The field count is the target rule, and 0 fields is the bare `cd`.** No
word at all and a 0-field expansion (`cd $(true)`, `cd $zz`,
`set --; cd "$@"`, `shopt -s nullglob; cd zzz*`) reach the decision
identically and mean `$HOME` — that is the `set --; cd "$@"` probe shape that
surfaced the bug in #219. One field is the directory (the `-` of rule 4
included); two or more are `cd: too many arguments` and open nothing
(`cd a b`, `cd sub extra`, `cd *` in a busy directory,
`cd $(echo a; echo b)`), which replaces master's
"open the first word, ignore the rest". Pin the rc (fdshell's 1, bash's 2) and
the missing `echo after`: the failure aborts the script (the accepted #179
family).
6. **Keep the pipeline's own policies; write none of them here.** `"` never
suppresses an expansion and `'` does, `set -f`/`nullglob`/`failglob`/`dotglob`
apply exactly as they do for arguments (so `cd zzz*` keeps the literal pattern
and fails, while `nullglob` gives the 0-field form), a fully quoted word is
one field even when empty (`cd ""` is the open failure on the empty path where
bash says `cd: null directory`), and escape pairs fold inside the word
(`cd su\b` is `sub`; `cd s\*` is mask-protected, so it never globs). A
**literal** word never splits — `IFS=:; cd a:b` is one name in both shells,
because field splitting cuts *expansion* bytes only — while a scoped prefix
does split the expansion (`v=a:b; IFS=: cd $v` is two fields here, one name in
bash): the `tests/cmd_subst.rs::word0_scoped_ifs_divergence` family, named in
the pin.
7. **Strict mode: measure the ban list, do not extend it by accident.** `cd`
is absent from README's ban list and `cd ..` is the list's own escape hatch,
so `cd`'s operand stays unbanned **on the expanded value too**
(`shopt -s strict; d=/tmp; cd $d` moves the base); the pin makes the flip a
visible edit, and adding the ban is a user decision, not part of a
substitution fix. Never probe strict with a `$( … )`: the ban covers every
absolute `PATH` entry, so `cd $(echo sub)` under strict expands to nothing and
the row silently measures rule 5. The substitution shape itself is owned by
LESSONS: "The redirect target is a substitution surface" rule 10, whose pins
use the helper binaries and a `builtin …` row so the program ban cannot shadow
them.
8. **The two surfaces the fix did not reach are now closed.**
`V=sub; cd $V; echo $_` printing `$V` where bash prints `sub` was the `$_`
half — task #376 closed it, and the row is now the bash-parity pin
`tests/cd_expand.rs::cd_last_arg_is_the_expanded_field` plus its `'…'` twin,
with the unit pair in `intercept/cd/tests.rs`; the rule itself is in the entry
titled LESSONS: "`$_` is the last expanded field". The option half is task
#380: the accepted words are parsed on the **expanded** fields from the head
of the list (`intercept/cd/options.rs::operands`), `--` is consumed and
**ends** the parsing, a lone `-` stays the `OLDPWD` operand, and the first
other word starts the operand list — so every field-count rule above is
untouched, and `$_` keeps the **whole** list because bash sets it from the
last word it read, option words included. Pins:
`intercept/cd/tests.rs::target_consumes_the_accepted_option_words`,
`tests/cd_expand.rs::cd_parses_the_accepted_option_words`, and the `cd --`
rows of the `$_` pin.
9. **A mask pair for an expanding intercept is `false`-mask vs the `'…'` encoding, never an all-`true` mask.**
`run_cd`'s expansion row passes `vec![false; w.len()]`; its literal twin is
the single-quote encoding (`\$V` with every bit set), because a fully
**double**-quoted `$V` expands in bash and in fdshell alike — an all-`true`
"quoted" twin asserts a word bash expands (the pair that legitimately keeps
empty masks is the existing "an empty mask **is** a quoted word" set, #279
item 6). `cd` fchdir's the **process**, so every unit row that moves the base
runs in the `child_test` fork, like `cd/tests.rs`.
10. **A help line's `[-@]` is the getopt magic-`@` marker, not an option** —
accept
    exactly what getopt accepts. `cd: usage: cd [-L|[-P [-e]]] [-@] [dir]`
reads as
    five options, yet `cd -@` measures `invalid option` (rc 2); the real
surface is
    `--`, `-L`, `-P`, `-e`, and the last three are no-ops for a shell whose
move is
    a pinned `O_DIRECTORY + O_NOFOLLOW` fd. Two whole-word pins carry the
divergence
    from bash: a cluster (`-LP`) is not split — a getopt character walker for
a
    no-op option set is unkillable-mutant ground — and the message names the
**whole**
    word (`---` is reported as `---`, where bash names the first bad char,
`--`).
    Pins: `intercept/cd/tests.rs::target_reports_an_unaccepted_option_word`,
    `tests/cd_expand.rs::cd_parses_the_accepted_option_words`.

## Word patterns have no `FNM_PERIOD` rule
`${d#*c}` on `d=.abc` strips the whole value, while the pathname glob with
`dotglob` off refuses the leading dot. A word pattern is not a pathname: pass
`dotglob = true` into `match_component` from `substitute/param_op/pattern.rs`
and pin the leading-dot case, or the shared matcher's glob rule leaks into the
expansion.

## The nounset rule is operator-family-dependent, the indirect rule is not
`set -u` bails `${undef#q}` (rc 1, `undef: unbound variable`) but prints `x`
for `${undef:-x}`: the colon family carries its own word, so it never needs
the parameter, and the pattern family has no fallback. Only that **bail** is
family policy — pass it *into* the shared lookup (`resolve/param_value.rs`) as
a flag: `param_value` checks `set -u`, `colon_value`/`colon_target` are
exempt, and the `!name` resolution (strip the `!`, the target validation, the
nounset message naming the **whole body** `!p`) lives in exactly one place
(`indirect_target`/`indirect_value`). Duplicating the `strip_prefix` per arm is
the drift source. Three consequences, measured on bash 5.3.9 (task #176): the
exemption is about a **value**, not about the reference —
`set -u; v=undef_target; ${!v:-z}` prints `z` at rc 0, while an unresolvable
reference is rc 1 in every family (`${!undef:-z}` →
`undef: invalid indirect expansion`; `p=""; ${!p:-z}` →
`: invalid variable name`), word or no word; `:=` resolves its
**write target** through the same rule, so `${!v:=q}` assigns the parameter
`v` points at (`x` when `v=x`), never a variable literally named `!v`, and
bails before writing when the reference is unresolvable; and the degenerate
empty indirect name is the parameter `$!` itself (task #742, bash 5.3.20):
unset only with no job (`${!:-z}` → `z` rc 0, `${!+z}` → nothing), the pid
through every operator with one, and `:=`/`=` retires its rc-0 store to bash's
`cannot assign` rc 1 — the rc and the pin move together to bash's, per
LESSONS: "A new bail must not steal an accepted literal divergence". Task #256 measured the pattern side
(bash 5.3.20, 2026-12-11) and **kept** it; task #260 (bash 5.3.20,
2026-12-11) moved the **scan**, which is what made the `##` rows reachable: a
`#` or `?` at index 1 behind a leading `!` is the indirect name's own byte,
not an operator, so `${!#a}` reaches the `!` dispatch and bails rc 1 naming
the swallowed body (`#a: …`), `set -u` or not, while `${!##a}` is `${!#}`
plus the **short** `#` arm and answers at bash parity
(`set -- p q` → `[q]`, `set -- ax ay` → `[y]`, no positional → `$0`). Task
#784 moved `%` out of that name-byte rule — `${!%a}`/`${!%%a}` open the
suffix arm on the parameter `!` itself, pid with a job and
`!: unbound variable` under `set -u` without one — and routed the bare
`${!}`/`$!` faces through the same `bang_value` owner, so the nounset bail
reaches them too; it also guards the degenerate target `!` in
`indirect_target` itself (`${!!}` is `bad substitution` rc 1 on every face,
job or not), rather than patching each face. Task #173 owns `${#!v}`; pins
`tests/unset_expand.rs::empty_indirect_name_with_a_pattern_operator_rows`.
The exemption follows from the arm **carrying a word**, not from the spelling:
the bare family is exempt exactly like the colon family (`set -u; ${undef-x}`
prints `x`, `${undef+x}` prints nothing, `${undef=q}` assigns — all at rc 0),
and its `?` arm bails only on an unset name, with bash's `parameter not set`
as its default message where the colon arm says `parameter null or not set`.
Verify every one of these against bash before pinning it; the rows live in
`safe/fdshell/tests/colon.rs`.
The rule is per **arm**, so a target value that is not a valid name is a
divergence of every arm that resolves it, and each face needs its own pin and
its own README bullet (task #258, measured bash 5.3.20, 2026-12-11):
`indirect_target` (`safe/fdshell/src/substitute/resolve/param_value/lookup.rs`)
bailed only on an unbound or an empty target, so `p="a b"` made the read face
take the family's word (`${!p:-z}` → `[z]` rc 0) while the write face of
`param_op/colon.rs::assign` created a variable literally named `a b` —
`r=${!p:=q}` and the bare `r=${!p=q}` both printed `[q]` at rc 0 — where bash
reported `a b: invalid variable name` at rc 1 on both faces. Recording a
divergence on one face only leaves the other face undocumented and unpinned.
Task #260 **closed** that divergence by validating the target itself: it must be
claimed by the parameter gate or be a valid variable name, and the read, colon
and write faces all bail `ResolveError::InvalidVariableName` (`{target}: invalid
variable name`) at rc 1 — one rule, three faces, one pin each.

## The pattern's quote mask is the word's mask slice
The tokenizer strips `"` bytes from the word text, so a pattern byte is a
*masked* byte, never a `"` byte, and the mask index is
`content_start + name.len() + op.word_offset()` (`word_offset` is 1 for
`#`/`%`, 2 for `##`/`%%`). Two consequences to pin: a fully quoted word makes
every pattern byte literal (`"${v#a*c}"` does not strip), and — since task
#217 — the assignment path expands a value with the value word's **own** mask,
so a quoted pattern byte stored in a variable stays literal there (`x="a[b"`
with `${x#"["a]}` strips nothing, pinned in
`tests/pattern.rs::quoted_pattern_byte_in_an_assignment_value_stays_literal`;
the empty mask that used to make the quoted `[` strip was the bug of
"A value substituted with an empty mask folds quoted escape pairs as
unquoted"). A mask-alignment test must bind the variable it probes — an
expansion of an unset name prints empty and asserts nothing (existing rule).
Since task #174 the slice is what the matcher reads only on the no-trigger
identity path — a word that **carries** a trigger byte runs the pipeline and
the matcher gets the pipeline's **output** mask, whose expansion bytes come
back unquoted: an expansion's `*` stays a metacharacter while a quoted
reference's result stays literal (the pinned pair in
`tests/pattern.rs::the_matcher_sees_the_output_mask`; the pattern surface's
policy — escape pairs kept, tilde and `%fd` off — is the module doc of
`substitute/param_op/pattern.rs`).

## `printf` emits no trailing newline and `echo` drops empty unquoted words
Pinning an expansion that can be empty needs the assignment form:
`r0=${v##a*}; printf "[%s]" "$r0"` keeps the empty result visible as `[]`,
while `echo ${v##a*}` drops the word and `printf "[%s]" ${v##a*}` collapses
the fields. Write pattern/expansion tests as
`defs; rN=<expr>; printf "[%s]" "$rN" ...` and expect no trailing newline.

## A word list that must keep per-word provenance expands **word by word**
`substitute/words.rs::substitute_args` returns a flat `Vec<ShortCStr>`: after
a whole-list call the word→fields mapping is gone, and with it the per-word
quote mask, the per-word `words_quoted` flag, and the per-word provenance. A
`for … in` list needs all three, so `expand.rs::expand_for_words` delegates to
`substitute_args` on `slice::from_ref(word)` — one call per word — and
classifies the provenance from the **source** bytes in that loop:
`Origin::CommandOutput` is decided by `run_origin::has_cmd_subst` on the word
as written, and a whole-list call would classify the *expanded* text, which no
longer contains `$(` or `` ` `` (`explain` then reports a literal for a `$(…)`
/ backtick word). Cost: a fresh `%fd` export cache per word — nothing
cross-word depends on it. The per-word loop must not hold a `RefCell` borrow
across the call (LESSONS.md #56/#119): `substitute_args` forks inside a `$(…)`
and reborrows for `nullglob`.

## Command-substitution output takes its split protection from the word's quote mask
`for w in "`echo a b`"` iterated twice. The whole-word backtick arm of the for
list split its output with its own `split_whitespace`, hardcoded to space,
tab, CR and LF, which was wrong twice over: it split **quoted** output (bash
keeps a quoted substitution whole, spaces *and* newlines), and it ignored
`IFS` entirely — `IFS=:; for w in \`printf %s
"a:b"\`` gave one word where bash gives two, `IFS=; for w in \`echo a b\``
gave two where bash gives one, and CR split where bash keeps it. Task #216
deleted that arm and moved the form into `substitute/arg.rs`, so the whole
argument pipeline now shares the one rule — the arm is gone precisely because
a per-surface splitter is a second copy of the mask rule (see
"A command-substitution form belongs in the argument pipeline").

Rule: the **word's** quote mask decides, never the output's bytes — command
output carries no quote protection of its own, so an unquoted substitution
goes through the pipeline's own splitter with an empty mask (`split_word(&out,
&[], &ifs)`: nothing protected, all `IFS` bytes delimiting) and a fully quoted
one (`fully_quoted(mask)`) is one field with no split at all. Do not key the
rule on the per-word `quoted` flag: it means "the raw span contained quotes",
so it cannot express partial quoting (it would split `"\`echo a b\`"x`) and it
exists only for the quoted-empty rule.

Test design for `IFS` pins: quote the value inside the substitution body
(`IFS=:` + `` `printf %s "a:b"` ``, never `` `printf a:b` `` — a literal word
is never split, task #133); single quotes are unavailable; a real TAB needs
`printf %b` (`%s` keeps `\t` as text in both shells); and a **quoted**
backtick body must not nest quotes (the region scanner drops them — the
accepted divergence of task #216), so get a newline from several commands: ``
`printf x; echo; printf y` ``.

## A command-substitution form belongs in the argument pipeline, not in a per-surface arm
Task #216 added backtick expansion. The tempting shortcut was a per-surface
arm in the `for … in` list (`substitute/backtick.rs`, which recognized a
whole-word `` ` … ` `` and ran it) — it existed only because
`substitute/arg.rs` had no backtick arm. That arm diverged: its fields skipped
pathname expansion (task #220), so `for w in` a `` `echo "*"` `` word never
globbed while the `$(echo "*")` shape did, and any second surface that
substitutes (assignments, `local`/`let`, `set --`, here-strings, `case` words,
heredoc bodies) would have needed its own copy. The fix is one arm in the
substitution loop, mirroring the `$( … )` arm: scan the body, run it through
`cmd_subst::run_and_capture`, push the output with
`mask::push_expanded(out, out_mask, &output, quoted)`. Every surface gets the
form with that one arm, and the mask / split / glob / quoted-empty /
`expanded`-gate rules apply uniformly, for free.

The deleted arm's doc comment had already commanded this ("Delete
this arm when task #216 expands backticks inside `substitute_arg`") — a
per-surface arm for a form the pipeline should own is a staging device, so
write that intent in the comment and delete the arm (and its unit tests, now
covered by the pipeline's) when the pipeline arm lands. Watch the file budget:
the arm pushed `substitute/arg.rs` into the 80–90 LoC band; keep the arm lean
(one call + the `idx = consumed.get()` re-sync) and prefer a helper module
(`substitute/backtick.rs`) over growing `arg.rs` past the limit.

Rule: implement a shell expansion **once**, in the pipeline every surface
already shares; a per-surface arm is a bug generator (divergence on the rules
the pipeline applies) and a coverage liability.

## Field splitting is an expansion-only rule; a text-comparison proxy for "did it expand" is unsound

`IFS=,; printf "[%s]\n" a,b` printed `[a] [b]` and
`IFS=:; set -- a:b; echo $#` printed `2`: `substitute/words.rs` ran
`split_word` on *every* non-fully-quoted word, so a literal word's own bytes
split on the current `IFS`. A mask of all `false` means "nothing is
protected", not "this word is splittable" — POSIX 2.6.5 splits the
**result of an expansion**, and a word with no `$`, no `%` and no leading `~`
has no result to split: it is one field.

Rule: track the signal, never infer it from the text. `substitute_arg_marked`
takes `expanded: &mut bool` as an **output** and sets it in exactly the five
expansion arms (`~` only when `$HOME` was pushed, `%`, `$(`, `` ` ``, `$`).
Every text proxy flips a real case: with `IFS=,` and `a=,`, the word `$a` (2
bytes) expands to 1 byte, so `out.len() != arg.len()` calls it unexpanded and
yields `$,` where bash yields one empty field; with `a=b,` the word `$a` (2
bytes) expands to `b,` (2 bytes), so the length proxy,
`mask.len() != arg.len()` and `expanded_text != arg` all call *that* word
unexpanded and keep `b,` whole where bash yields `b`. Pin both directions:
`equal_length_expansion_of_*` plus
`expansion_with_space_still_splits_on_default_ifs` (a 3-byte word whose 3-byte
expansion must split).

Rule: an output flag is cleared by the callee, and its negative test starts at
the *wrong* value. The wrapper's `let mut expanded = false` is invisible to a
test that also starts at `false` — the assertion `!expanded` then passes
without the callee writing anything (the first `literal_word` pin passed for
exactly this reason). `substitute_arg_marked` clears the flag at its entry,
and every "marks no expansion" pin starts at `true`.

Rule: the trailing-empty rule is only about the very end of the expansion. The
`trailing` flag in `split_word` is load-bearing in the whitespace arm — a
non-whitespace delimiter at the end of a field merges with the whitespace run
that follows it and is trimmed with it (`IFS=" ,"; set -- $v` with `v="a, "` →
one field `a`), so drop only its use in the *final* flush (`if
!cur.is_empty()`, not `|| trailing`) and keep the flag and its three
assignments; `delimiter_then_trailing_whitespace_merges` is the pin that kills
the "delete the flag" shortcut. `split(":")` is one empty field, not none: the
leading delimiter delimits it, and the word end adds no second one (bash:
`IFS=:; set -- $(printf ":")` → `$#` = 1).

The mechanism named above has moved once, so read the two rules through it:
the `expanded` bit was exactly the information the structural fix needed, and
task #222 replaced it with **byte provenance** (`substitute/origin.rs` — the
splitter cuts only the bytes an expansion produced), so `is_empty()` (no
splittable byte recorded) is the one signal and the tilde arm is the arm where
the two ever differed (it produces bytes that must not split). Since task
#252 the `%` arm's literal fallback records nothing either: a plain `%`, an
unbound `%name` and an unbound `%?` copy literal input bytes, and literal
bytes never delimit — bash, which has no `%` namespace, keeps `a%nosuchfd`
and `a%%b` whole under any `IFS`. The shape the
flag was flagged for — a literal `IFS` byte after an embedded expansion
cutting the word (`IFS=,; v=$(echo "b c"); printf "[%s]" x$v,y` → `[xb c][y]`
here, `[xb c,y]` in bash) — landed as provenance, not as per-part splitting,
because per-part splitting needs the whole-expansion trimming rules across
part boundaries. `safe/fdshell/src/substitute/arg.rs` is in the STYLE §2.3
80–90 band reported by `tools/complexity.py`, which is the standing complexity
chore's work list; the entry no longer files it as an open refactoring flag.

## A positional parameter is a parameter, not a variable name
`${1}` used to be the variable named `1` because only the bare `$` path had a
digit scanner, so every braced arm (plain, pattern, colon) read
`strings`/`environ` and a positional expanded to empty — and under `set -u` it
bailed `1: unbound variable` for a parameter that *is* set. The fix is one
`positional_value` shared by both paths, reached from the braced side through
the same lookup that owns the nounset rule (the existing
"unset-parameter rule is one rule shared by all four arms"), so the four
families agree by construction. Two corollaries: the **write** arm must refuse
exactly the same names (`:=` cannot store a positional — the write would be
unobservable, because the read path now prefers the positional), and the rule
reaches the operator families only if the lookup, not the arm, does the
resolving. Discriminating measurements matter: bash's `${1#a}` → `[]` is the
coincidence fdshell already produced (pattern `a` strips the whole value `a`,
and the unset name `1` expanded to the same empty string), while `${1#c}` →
`a` is the row that distinguishes the parameter from the unset name
(LESSONS: "verify bash's real output before pinning a test").

A parameter name is **exclusive**: a digit run must be answered by the
positional and never fall through to the variable lookup, because the
inherited environment can supply the very same text as a variable name
(`env 4=x`). `positional_value` reports an out-of-range index as unset, so the
plain fall-through re-enters `var_value` and expands `${4}` to `x` while the
bare `$4` stays empty — the two paths drift, and `:=` refuses to write a name
the read arm still reads. Measuring the fix therefore needs an environment
that *contains* the digit name (`env 4=x bash -c …`): a plan's ground-truth
table measured in a clean environment cannot see the fall-through at all. Keep
the exclusivity in the lookup (`is_digit_run` →
`return positional_value(..)`), not in the arm.

The write arm's "unobservable write" rationale covers the plain names only. An
indirect **target** used to keep the plain lookup (the accepted D4 divergence),
so `${!p:=q}` with `p=1` read nothing and the refusal was rc 1
`1: cannot assign in this way` where bash prints `[a]` at rc 0. Task #260
**closed** that face: the target resolves through the parameter layer like every
other name, so `${!p:=q}` with `p=1` prints `[a]` at rc 0, `p="#"` prints `[0]`,
and a target that is neither a parameter name nor a valid variable name bails
`{target}: invalid variable name` on the read, colon and write faces alike
(`p="a b"`). The guard's justification survives for the **target** it now
resolves: a parameter has no slot, so `p="@"` and `p="-"` still refuse at rc 1
(`@: cannot assign in this way` / `-: …`, where bash answers `@: invalid
variable name` and `[hBc]`) — "a parameter has no slot", never "the read path
prefers the positional". Document the face with its own bullet and pin
(`tests/unset_expand.rs::indirect_target_naming_a_parameter_resolves`).

The array writer inherits the same refusal (task #764), and the internal
inconsistency is what surfaced it: `${?[@]:=x}` used to **store** an element the
scalar face can never write, while `${?:=x}` refused — one rule, two writers,
only one of them consulted the gate. bash refuses every subscripted special or
digit name before the operator (`bad substitution`, rc 1) on both faces; the
array `:=` arm now bails the scalar writer's `CannotAssign` on the shape's own
name for **both** shapes (`[@]` and `[idx]`), and the guard sits before the
push so a bail leaves no word behind — while a no-slot `[idx]` still answers the
word, because the read face keeps its answer. The read faces of those names keep
the store answer on purpose: a read-side rejection would move pre-existing
rows' rc (0 → 1) for a family the repo has always kept-and-pinned
(the `${#name}`/`${:1}`/`${^x}` convention). The claim **excludes** a registered
`RANDOM`: bash's identifier rule accepts `${RANDOM[@]}` (the draw answers the
read and wins the `:=` value check at rc 0, measured), so refusing it on the
array face would be the one audit row moving **away** from bash — the exclusion
is `is_param_name(name) && !random_claimed(name)`, and a cell pins each side.

Pins: `tests/arrays.rs::the_special_names_keep_the_store_answer_and_refuse_the_slot`,
`src/substitute/array_fields/op/tests.rs::the_assign_arm_refuses_a_parameter_name`.

## Special parameters render values, so the shared lookup returns owned `ShortCStr`s
`${#}`, `${?}`, `${$}` and `${@}` are counts, statuses, pids and a join — none
of them is a borrow of the state, so the braced lookup cannot return
`&ShortCStr` any more; it returns owned `ShortCStr`s (STYLE §6.3: `clone` is
documented as very cheap) and every call site owns its value for the length of
its statement. Keep the nounset flag a **parameter** of the lookup rather than
reading `options` inside it: the exemption is family policy (the colon family
is exempt), and a lookup that reads the flag itself silently nounset-checks
the family that must not be checked. `colon::assign` is the one site where the
ownership matters for borrows: the shared borrow must end at its block before
the `set_var` re-borrow, with the value and the target crossing as owned
values (existing "shadowing a Ref guard does not drop it" rule).

## A digit run that overflows keeps the pinned `TooLarge` bail
Sharing `positional_value` between the two paths makes the braced
`${99999999999999999999}` hit the `usize` parse, and the tempting bash parity
(fall through to a variable lookup, expanding to empty at rc 0) would break
`tests/herestring.rs::here_string_expansion_failure_is_reported`. Keeping the
bail makes the braced form rc 1 where bash is rc 0 — an accepted divergence
with a README bullet and a unit pin, chosen over a per-path parse so one index
map stays honest. Task #762 **moved** that pin: an unbraced `$N` is one digit,
so the bare `$99999…` is `$9` (unset, empty) plus literal nines at rc 0 — bash's
row — and can no longer reach the parse; the probe is the braced shape now, and
the bare one is pinned beside it as the parity row. Rule: when two paths share a
helper, audit what each path's pinned rc is *before* moving the shared logic,
and prefer the documented divergence over duplicating the parse.

## A value substituted with an empty mask folds quoted escape pairs as unquoted
The three assignment surfaces — `run_env::expand_one` (a scoped `NAME=value`
prefix), `run_dispatch/assign_str.rs::set` (a bare `NAME=value` statement) and
`intercept/exports/expand.rs::expand_value` (the `local` value half, the
word pass the declaration surfaces share since #800) — all called
`substitute_arg(value, &[], …)`. An empty mask means every byte takes the
POSIX 2.2.1 (unquoted) arm, so a `\<char>` pair written
**inside double quotes** — which POSIX 2.2.2 keeps, dropping the backslash
only for `\$`, `\\`, `` \` `` and `\<newline>` — folded as an unquoted escape:
`x="a\ b"; printf "[%s]\n" "$x"` printed `[a b]` where bash prints `[a\ b]`,
and the same folding reached a child verbatim (`x="a\ b" env` showed `x=a b`
vs bash's `x=a\ b`) and a stored pattern (`${x#"["a]}` stripped the quoted
`[`). All three now take the value word's **own** mask:
`CommandLine::env_assigns` is `Vec<Assign>` (name, raw value, mask) and
`ParsedLine::AssignStr(Assign)`/`AssignStrs(Vec<Assign>)` carry it to the bare
statement; `local` slices its own word's `args_mask`. The slice offset
`name.len() + 1` exists in exactly one function,
`parse::envassign::value_mask`, so the three consumers cannot drift
(LESSONS: "Slice the word vector, its quote mask"); it rests on the
tokenizer's 1:1 invariant (`cur.push_byte` ⇔ `mask.push`, pinned as a test in
`parse/tests.rs::test_token_mask_is_parallel_to_the_word` — not as a
`debug_assert!`, because nextest runs debug binaries) and pads short masks as
unquoted, the same padding `substitute/arg.rs` applies. Two shapes carry the
pins: `"\$b"` (the escape pair *is* the value's first byte, so a shifted slice
misreads it) and the two-word pair `x="a\ b" y=b\ c cmd`, whose masks differ
(`[true;4]` vs `[false;4]`) — the LESSONS rule that a same-quoting pair cannot
tell an off-by-one from an off-by-two. The mask changes **folding only**: the
value is stored whole (`substitute_arg` never splits and never globs —
splitting lives in `substitute/words.rs::substitute_args`, which no assignment
path uses), so `x="a b"` keeps its space, `x="a *"` stays a literal star, and
the `&[]` → mask change cannot introduce a split; the *use* of the value still
splits on IFS (`x="a\ b"` used unquoted splits into `a\` and `b`, as bash).
The single-quote encoding is mask-independent (its `\$`/`\\` fold identically
under both arms — `x='a\ b'` prints `[a\ b]` with and without the mask, pinned
in `tests/env_assign.rs::single_quoted_value_is_mask_independent`), so task
#141's claim that it needs nothing from #217 stands. The same `&[]` literal
survived in `redirect/herestring.rs`, `redirect/heredoc.rs` and `case_exec.rs`
(here-string word, here-doc body, `case` word) until task #269 threaded those
masks too; `export` substituted nothing at all until task #667 gave it the
plain-assignment pass. LESSONS: "`export` expands the declaration's value
through the assignment substitution pass".

## No substitution surface takes an empty mask: the mask travels with the text

`substitute_arg(text, mask, …)` decides the *folding* of escape pairs from the
mask alone, so a mask shorter than the text pads as unquoted and an empty mask
makes the whole text take the POSIX 2.2.1 arm — the shape that folded
`\<char>` written inside double quotes in an assignment (task #217). Its
siblings (here-string word `redirect/herestring.rs`, here-doc body
`redirect/heredoc.rs`, `case` word `case_exec.rs`) carry their masks too, and
the review check is one command:
`grep -rn "substitute_arg.*&\[\]" safe/ --include=*.rs | grep -v tests` must
print nothing Four shapes of "the real mask":

- **A mask sliced from a token has exactly one owner of its offset.** The
  here-string offset lives in `parse::here_string::word_mask` and is
  `prefix + 3`: `prefix` is the io-number digit count `string_span` reports, 0
  for `<<<word`, 1 for `3<<<word`; the unshifted offset 3 reads `3<<<x` as
  `<x` and `3<<< T` as attached on `< T` (task #312). The assignment offset
  `name.len() + 1` lives in `parse::envassign::value_mask`; the attached form
  slices, the bare form clones the next token's mask verbatim. The
  attached/bare length test has one owner too (`has_attached_word`,
  `len > prefix + 3`), because two consumers read it (parse and
  brace-protection `word_indices`); both are pinned on the same spellings
  (`io_number_prefix_shifts_the_attached_test`, `here_string_word_protected`,
  `parse_here_string_prefixed_bare_form_takes_the_next_word`). Pins:
  `cat <<<"a\ b"` (all-quoted 4 bytes) and the two-word pair
  `cat <<<"a\ b" b\ c`, whose masks *differ* (`[true;4]` vs `[false;4]`) — a
  same-quoting pair cannot tell an off-by-one from an off-by-two; the prefixed
  pair `cat 3<<<"a\ b" b\ c` pins the shifted version of that rule
  (`parse_here_string_prefixed_word_mask_is_shifted_by_the_prefix`). `<<<""`
  keeps the empty mask, which `substitute::fully_quoted` reads as quoted (an
  empty quoted word is one word): do not "improve" it to `vec![false; 0]`;
  `word_quoted`'s span-length rule is prefix-independent, so `3<<<""` is the
  same shape for free. - **A body is a quoted context, not a token.** POSIX
  2.2 "the here-document is equivalent to double-quoting" means the mask is
  `vec![true; body.len()]`, derived at the substitution site (no parse-layer
  mask exists for a body), and the body's `\<newline>` continuations must be
  removed in the *parse* layer (`parse/heredoc/strip.rs`), because the quoted
  arm of `arg.rs` keeps `\<newline>` and the mask flag would have to ripple
  through every caller. That pass must pair backslashes left-to-right exactly
  as the substitution's quoted arm pairs them, and only these three shapes
  prove it: `a\`+newline is the continuation (`ab`), `a\\`+newline is a pair
  plus a body newline (two lines), `a\\\`+newline is a pair plus a
  continuation (`a\b`) — bash agrees on all three, and a strip that scans for
  a bare `\`+newline folds the second shape into the first. - **A quoted
  context expands the tilde it should not.** With an all-true body mask,
  `substitute/tilde.rs`'s `~` arm pushed `$HOME` for a body `~` and for
  `<<<"~"`, where bash prints `~` (POSIX expands tildes *before* quote
  removal). The gate must stay in `tilde.rs`: `substitute/arg.rs` is at 88
  tokei LoC and cannot host an inline predicate. It is **not** the mask's
  first bit alone (task #281, POSIX #2.6.1): `leads` rejects a word whose
  tilde-prefix — the bytes from `~` through the first `/` **inclusive**, the
  whole word when it has no `/` — carries **any** quoted byte, the `~`'s own
  bit (#269) included, so `prefix_quoted` scans `0..=end` with `arg.rs`'s
  short-mask padding. The bound is measured, not inferred: bash 5.3.9 prints
  `~/*` for `~"/*"`, `~/*/sub` for `~"/*"/sub`, `~/x` for `~"/x"` and for
  `~'/'x` — the terminating `/`'s own bit *is* in the prefix — while
  `~ro"ot"/x` is `~root/x` and `~/"x"`, `~root/"x"` keep expanding, because
  their quote sits **after** the `/`. Two consequences for pins: a
  mask-alignment test may not use a quoted `/` in the prefix — `~/a` with
  `[true,false,false]`, and the same shape unquoted at bit 0 as
  `[false,true,false]`, is a literal-tilde row that tests the gate, not the
  alignment; the alignment shape is `~/a` with `[false,false,true]` (`~/"a"`),
  pinning the `/` bit `false` **and** the byte after it `true`. The missing
  `~user` lookup bounds what the widened rule can change, and with it which
  parts of the scan are killable: see "A tilde-prefix scan is killable at the
  slash and at the word end (task #513)". - **A quote pair that contributes no
  bytes is invisible to the mask (task #321).** The mask is one bit per
  *word-text* byte, so `""` and `''` own no bit and `prefix_quoted`'s
  short-mask padding reads them as unquoted: `~""`, `~''`, `~""/x` and `~''/x`
  expanded where bash 5.3.9 keeps them literal (POSIX #2.6.1 counts the pair
  as a quoted character in the prefix). The mask cannot be bent to carry it —
  parallelism is pinned by
  `parse/tests.rs::test_token_mask_is_parallel_to_the_word`, and marking the
  *following* byte's bit would claim the `/` of `~""/x` is quoted (IFS/glob
  semantics). The fact is recorded where it exists: the tokenizer's quote
  state machine keeps a per-word `spans: Vec<usize>` of the word-text indices
  at which a pair closed **contributing nothing** (`~""/x` → text `~/x`, mask
  all-false, spans `[1]`; a trailing pair records the word's length, `a~""` →
  `[2]`), and the list travels with every mask into the gate, which stays in
  `tilde.rs`. A pair the tokenizer never sees — one nested inside a quoted
  `${ … }` **body** — gets its span from the body scan instead, under the same
  equality rule and in the same word-text coordinates
  (`region_scan/brace.rs::scan_brace_spans`, threaded by
  `parse/quotes/subst.rs`, task #571: `"${u:?""}"` records the pair at the
  `:?` word's start). Five consequences: (1) every structure with an
  `args_mask`/`command_mask`/`Assign.mask` carries the parallel `spans` and
  every substitution surface takes them (`substitute_args` takes `args_span`)
  — a surface without spans is #217/#269's bug family; (2) the assignment
  slicing shares `value_mask`'s single `name.len()+1` offset
  (`envassign::value_spans`), never a whole-token "word had quotes" flag,
  which is false for `x=~""`; (3) synthesized masks pass `&[]` — a
  here-doc/herestring **body**'s quote chars are data, not shell quotes; (4)
  spans are input-side only, never an output mask nor a split/glob input; (5)
  the span scan is inclusive of index 0: bash keeps `""~/x` literal, so quotes
  *before* the `~` suppress too. `~$''/x` is **parity** since task #156:
  `$'…'` decodes, the empty span contributes nothing, and the tilde rule
  applies to the resulting `~/x` — pinned by
  `tests/quotes.rs::quoted_leading_tilde_is_literal`. **The lists must be
  walked by a test:** a span slice/join whose closures no data reaches is a
  free mutant, so the three offset owners are pinned on raw lists —
  `parse::semi::tests` (the join shift: `~/a b""` joins to `[4]`,
  `case ~"" x""` to `[1, 2]`),
  `here_string::tests::word_spans_slice_at_the_operator_offset`
  (`prefix + 3`),
  `parse::tests::test_env_assign_value_spans_slice_at_the_equals`
  (`name.len()+1`; a 1-char name cannot tell `i - off` from `i / off`,
  `abc=~/x""` can) — plus the bash-measured surfaces `cat <<<""~/x`,
  `cat <<<~/x""`, the long-name assignment rows and the `case` word/pattern
  rows of `tests/case.rs::case_word_and_pattern_keep_the_zero_byte_quote_span`
  (task #328: the joined `word_span` and `pattern.spans` are substitution
  surfaces). - **The tilde gate is mask-driven; the `HOME` lookup is
  state-driven (task #282).** The gate (#269 + #281) reads only the mask, and
  `expand` must read `HOME` through exactly one lookup:
  `ShellState::var_value(c"HOME")` — the shell's `strings` first, the
  inherited `environ` snapshot as the documented fallback — the same
  `resolve.rs` lookup `$HOME` and `crate::arith` use.
  `sys::env::getenv(c"HOME")` reads the **live process** environment, so a
  shell assignment moved `$HOME` and not `~` (`HOME=/tmp/H; echo ~/x` printed
  the inherited home; POSIX #2.6.1 says the shell variable drives `~`). One
  fact, one lookup: a second `HOME` source in the arm is the "a second table
  for one fact" pattern. Measured in bash 5.3.9, pinned: `HOME=/tmp/H` drives
  `~`, `~/x`, `~/"x"`, `export HOME; ~`, `for w in ~/x`, `cat <<<~/x`,
  `case /tmp/H/x in ~/x)`, `local HOME=/tmp/H; ~` (the shadow lives in
  `strings`, so it follows for free) and an assignment value `x=~/x` — the
  threading is one argument, `cell`, at the single call site `arg.rs:41`. Keep
  the timing of the scoped **prefix** form (`HOME=/h/o/m/e printf %s ~` → the
  inherited HOME): tilde expansion runs before the prefix is applied, and
  fdshell's child substitutes its args first, so it agrees — do not "improve"
  it; `HOME=/h/o/m/e printf %s "$HOME"` shows the two share one timing. Two
  accepted divergences, pinned as measured: `HOME` in neither table gives
  nothing (`env -u HOME; printf %s ~` → bash's login directory, fdshell `[]`,
  no password database), while `HOME=""` is **bash agreement** — POSIX's
  unset-or-empty fallback is not what bash does: `HOME=; printf %s ~/x` is
  `/x`, never align that row with POSIX. `nounset` must never fire on `~`:
  `var_value` is not the `param_value` path, so `set -u; printf %s ~` is `[]`
  with rc 0. The trace wording is a known gap: a leading-`~` for-list word is
  reported as `Origin::EnvVar(HOME)` → "environment variable HOME"
  (`run_origin.rs`, `child/explain.rs`), imprecise for a state-driven `HOME`;
  renaming a `sys::Origin` variant touches `unsafe/sys`, so it is a separate
  change. `cd` with no argument resolves `HOME` through the same `var_value`
  (`cd.rs::cd_home(state)`, task #287), so rows that move `~` move the bare
  `cd` (`CdTarget::Home`). Three rows of that family stay measured, not
  aligned: an **empty** `HOME` is a value, so the bare `cd` takes the empty
  path and fails the open at rc 1 (`HOME=; cd` — bash 5.3.9 leaves the
  directory alone at rc 0, the `cd ""` family, and fdshell's report aborts the
  script, the task #179 family); `HOME` in **neither** table is
  `$HOME not set` at rc 1, where bash's `cd` answers `cd: HOME not set` at
  that same rc — the login-directory fallback is `~`'s, not `cd`'s, so that
  row is agreement; and `unset HOME` **cannot probe the fallback** here,
  fdshell's `unset` being fd-only (`variable must start with '%'`), so the
  environ fallback row is pinned by an inherited-only `HOME` (and by clearing
  `state.environ` in the unit rows), never by an unassignment. The
  `Origin::EnvVar(HOME)` provenance of the moved CWD stays as-is, so the
  explain wording carries that same known gap. The same rule governs `PATH`
  (task #738): the search reads `ShellState::var_value`
  (`exec/search/path.rs::search_path`), not `sys::env::getenv`, so an
  in-script `PATH=x` reaches the lookup — every resolve call site passes the
  state it already holds, the empty-`PATH` edge is settled with it (an empty
  value searches the working directory, bash's reading) and
  `safe/fdshell/tests/path_search.rs` pins the assignment, append, prefix and
  `export` forms. - **A joined word needs its mask joined by the same loop.**
  `case WORD in` joins several token words with an inserted space, so the mask
  join must insert a `false` bit in the *same* loop (`semi::try_join_masked`,
  whose `.0` **is** the word at every call site) — two loops means two space
  rules that drift. A text-only `try_join` wrapper over it is dead code:
  unreachable, so its only mutant is unkillable. The pin pair is
  `case "a\ b" in` (mask `[true;4]`) vs `case a\ b in` (mask `[false;4]`: the
  escape pair stays in the token text, so the word is 4 bytes `a`,`\`,` `,`b`
  and folds to `a b`, exactly bash's word). - **Measuring is not optional.** A
  planning table's fdshell column inferred from the `&[]` literal is
  guesswork; three rows were wrong: `cat <<<a\ b` already printed `a b` (the
  escaped space keeps the word whole — no divergence), body `\\\$(echo hi)`
  already printed the text `\$(echo hi)` (the pair protects the `$(`), and
  `case ~ in "$HOME")` never matched (fdshell substitutes no patterns, so a
  `$name` pattern is literal — task #280, with the quoted-escape pattern rows
  `case "a\ b" in "a\ b")` and `case "a\b" in "a\b")`, which the word fix
  turned into *new* divergences, and which #269 closed by carrying the mask,
  not an empty one).

## The quoted-empty rule must not fire on a fully quoted whole-word `$@`: bash's `"$@"` *is* the positional word list
`set --; set -- "$@"; echo $#` printed `1` where bash prints `0`, and
`for w in "$@"` iterated once where bash iterates zero times.
`substitute_args`' tail rule
("the raw span contained quotes and zero fields came out ⇒ push one empty word",
task #76) fired on `"$@"` with an empty positional deque, because the word
contains quotes. bash has no such word: a fully quoted whole-word `$@` *is*
the positional word list, so an empty deque is no word at all. The fix is a
`continue` after the push loop in the `$@`/`$*` branch of
`substitute/words.rs`, keyed on `fully_quoted(mask) && !is_star`.

The discriminator is the **mask**, never the per-word `quoted` flag — that
flag means "the raw span contained quotes", so `""$@` carries it too (mask
all-`false`) and keying the suppression on it re-creates the bug in the other
direction (see
"An empty quoted region contributes no bytes, so the per-byte mask cannot say 'this word was quoted'").
Keying it on `fully_quoted` alone is also wrong: `"$*"` is fully quoted and
*does* keep its single empty join word (bash: `set --; set -- "$*"; echo $#` →
1, `for w in "$*"` iterates once). The `fq && !is_star` pair is the whole
rule, and the empty deque's word counts are the **minimum pin triple**: `"$@"`
→ 0, `"$*"` → 1, `""$@` → 1. A test with only one of the three cannot tell the
fix from the regression it must not cause, so pin all three (unit:
`substitute/tests.rs::fully_quoted_dollar_*`, integration:
`tests/wordsplit.rs::fully_quoted_dollar_at_*` plus the `""$@` pins beside
them).

**Probe rule:** measure the word count with `echo $#`, a `for` loop, or
`arg_print`'s argv count (`tests/bins/arg_print.rs` prints `[arg] ` per argv
entry, so zero args print a bare newline). Never `printf "[%s]\n" "$@"` —
printf reuses its format with empty substitutions, so it prints `[]`
**in bash too** and reads as agreement (it did exactly that in the planning
measurement). The word-0 surface inherits the rule through
`command_word::args::consume` (an empty field list takes the next word), so
`set --; "$@" echo hi` runs `echo hi` (bash-equal); with nothing after it,
`set --; "$@"` is the pre-existing empty-command-name divergence, not new
behaviour.

**Measure the surface's own pipeline before probing through it.** The plan's
builtin probe was `set --; cd "$@"; echo rc=$?; pwd` → HOME, assuming `cd`
receives expanded words. It does not: `intercept/cd.rs` hands `cmdline.args` —
the raw parsed words — to `cd::cd`, so `cd "$@"`, `cd $1` and `cd "$HOME"` all
look up the literal text on master (measured: ENOENT reports for every form,
with and without positionals). `cd` therefore cannot probe this fix at all;
the pipeline/`become`/`timeout` shapes with `arg_print` are the
bash-comparable builtin/external probes. `cd`'s missing word expansion is its
own divergence (tracked as a task, not fixed here — it is a `cd`-local
substitution gap, orthogonal to the word count).
**Task #284 later closed that gap**: `cd`'s operand goes through
`substitute_args` now, so `set --; cd "$@"` reaches `$HOME`, and the probe
shape works; the lesson recorded here — measure the surface's own pipeline
before probing through it — is what found the gap.

## A bare name is capped at the quote region of its trigger byte
bash ends a `$name`, a `%name` and a positional `$N` at the closing quote of
the region that contains the `$`: `"$v"bc` is the parameter `v` plus the
literal `bc`, and `"$1"2` is `$1` plus `2`. fdshell's name scans were greedy
over the word text, so they read `vbc`/`12` and swallowed the literal bytes
with the name (the positional is the one arm that needs no run cap at all —
since task #762 it takes **one** digit, so for it the cap only decides whether
the arm fires). The cap is a **region** cap, not a length cap:
`mask::region_len(mask, from)` is the length of the run of mask bits equal to
the bit at `from`, and the arms get
`limit = region_len(mask, idx).saturating_sub(1)` computed at the loop top,
where `idx` is the trigger byte's own index (before the arm peeks — see the
sibling rule above, which is what makes that index trustworthy).

- **Greedy stays greedy inside the region.** `"x$vbc"` is `VBC`; the unquoted
  `$vbc` is `VBC` too. The cap only forbids crossing the region boundary.
- **A missing mask bit is no information.** `region_len` returns `usize::MAX`
  when `mask.get(from)` is `None`, and in production that only happens where
the
  mask is **shorter than the word text**: the padding rule (`arg.rs` reads a
bit
  past the mask as unquoted) makes the rest of the word unquoted, and an
  unbounded scan is exactly bash's unquoted behaviour. Unit calls that pass
  `&[]` are the other caller. Callers with a real mask never take the
missing-bit
  branch: a heredoc body passes `vec![true; body.len()]` and `case_exec`
passes
  its joined word mask, so each is one full run and stays greedy by the *run*
  rule. Do not go looking for a substitution caller that passes an empty mask
—
  there is none (LESSONS: "No substitution surface takes an empty mask").
  Pinned: `region_len_measures_the_trigger_byte_region`,
  `region_len_stops_at_the_next_region_start`, and the heredoc row `$v"bc"` →
  `q"bc"`.
- **`limit == 0` means the next byte starts a new region**, so the trigger is
  literal and consumes nothing: `$"v"` → `$v`, `"$"v` → `$v` (bash prints `v`
  for the locale `$"…"` spelling — the README's divergence row for it, the
ANSI-C
  `$'…'` half decoding since task #156 — and `$v` for `"$"v`, so that spelling
is parity).
  `expanded` stays **set**: the arm ran, which is what
  `bare_dollar_marks_expansion` pins; do not "clean up" the flag here.
  The `%` arm needs no special case: an empty name takes the existing
  literal-`%` fallback and consumes nothing.
- **Every arm of the `$` arm shares that one guard** (tasks #286, #384):
  `dollar::region_ends_at_dollar(limit, out)` is the whole rule, called as the
  first statement of `dollar_subst`, **before** any arm consumes its trigger
  byte — consuming the first digit unconditionally was once the asymmetry,
  and it made `$"1"` expand positional 1 (`[A]`) in a family where
  the name arm prints the literal (`$v`). Measured on bash 5.3.9, fdshell
after
  the guard: `$"1"` → `$1` (bash `1`), `$"12"` → `$12` (bash `12`), `a$"1"b` →
  `a$1b` (bash `a1b`), `$"0"` → `$0` (bash `0`, no program name), `"$"1` →
`$1`
  and `"$"12` → `$12` (**parity** — bash prints the same), `"$"v` → `$v`
  (parity). One consequence is a status change worth knowing: in this family
  `set -u` stops bailing, because the arm expands nothing and an expansion
that
  expands nothing has no unbound name — `set -u; set --; printf "[%s]" $"1"`
is
  `[$1]` rc 0 in fdshell, and bash prints `[1]` rc 0. Pinned by
  `substitute/tests.rs::positional_at_region_end_is_literal_and_consumes_nothing`
  and `tests/quotes.rs::locale_family_digits_obey_the_region_cap`; README's
  Parameter-expansion section states the family rule.
  The **cap is a region cap, not an "is the region empty" test**: one byte of
  region is enough to expand, so `"$1"2` is `[A2]` and `"$1a"` is `[Aa]` —
those
  rows are the discriminants that keep the guard honest (and keep the digit
arm
  alive, see the sibling entry). bash extends the same cap to the
  **special-parameter** arms (`"$"?` → `$?`, `"$"#` → `$#`, measured, all
literal
  in bash), and fdshell now ends **every** arm at the boundary through the one
  hoisted call; the whole-word `$@`/`$*` path of `substitute/fields.rs` is the
  loop's own shape and takes the same cap (`"$"@` → `$@`, `"$"*` → `$*`,
  `"$"{v}` → `${v}`, `x"$""$"` → `x$$`, bash parity). Pinned by
  `tests/quotes.rs::special_parameter_arms_obey_the_region_cap`.
- **A region boundary is a bit, not an index (task #285).** `"$v""b"` is the
  text `vb`, and under a `bool` mask every byte of it is `true`: one region,
so
  the name collects `vb` and fdshell printed `[VB]` where bash prints `[qb]`
  (`"$1""2"` → `[]` vs `[A2]`). The mask is now `Vec<MaskBit>`
  (`Unquoted | QuotedStart | Quoted`): `QuotedStart` closes the region before
it,
  `region_len` compares **bits**, so the run stops there and the name ends at
the
  closing quote — bash's rule, now at parity. Pinned by
  `tests/quotes.rs::adjacent_quoted_regions_end_the_name` (the four report
rows)
  and the adjacency rows of the `wordsplit`/`env_assign` glued-literal tables.
  Three rules keep the bit honest:
  1. **Only the tokenizer mints a `QuotedStart`** — `State::push_masked` /
     `push_masked_run` in `parse/token/mask.rs`, the two places that know the
     quote state machine (`word_reset` and `close_span` clear the
"region open"
     flag). Every mask derived from a plain `bool` — expansion output, a
folded
     word, a synthesized operator word, `command_mask` — goes through
     `MaskBit::from_quoted` and so never invents a boundary it cannot see. A
mask
     **slice** keeps its bits verbatim: a slice starting mid-region starts
with
     `Quoted`, which is the correct reading.
  2. **`quoted()` is the old `bool`.** A consumer that only asks "is this byte
     quoted?" reads one accessor (`MaskBit::quoted` / `mask::quoted_at`) and
     changes type and nothing else; exactly one function, `region_len`, reads
the
     three-state bit. That accessor is what made a 48-file type change
mechanical.
  3. **A derived mask is region-blind by construction.** `region_len` over a
     derived all-`Quoted` mask returns the full run, so the heredoc-body and
     `case_exec` callers stay greedy under the *run* rule above, and the `&[]`
     padding is untouched (`region_len(&[], 3) == usize::MAX`).
- **Bind every name a mask-alignment test probes** (LESSONS): with `vb`
  unbound, `"$v"b` prints `[]` for the greedy scan, for the cap *and* for the
  byte loss, so a test that binds nothing measures nothing. The pins glue a
  literal to a **name prefix** (`vb=VB` next to `"$v"b`) — that pair is what
  distinguishes a capped scan from a greedy one.
- **Re-measure the plan's table against bash; two of its rows were wrong.**
  The plan predicted bash `v` for `"$"v` (bash prints `$v` — parity, so the
  pin is a parity pin, not a divergence) and `"${v}"x` → `VX` for the
  adjacent-region divergence (the braced form is unaffected: the name ends at
  `}`, both shells print `[qx]`; the bare-name spelling `"$v""b"` is the shape
  that diverges). A pin typed from a plan table, not measured, pins a
  prediction.

## `dollar_subst`'s digit arm is load-bearing: a name arm that also accepts digits is not its equivalent

`cargo mutants` deletes `substitute/dollar/name.rs`'s `Some(c @ b'0'..=b'9')`
arm (the arm moved out of `substitute/dollar.rs` on task #439) and the whole
suite passes, and the arm looks redundant: the generic name arm below accepts
digits (`is_ascii_alphanumeric`) and the shared lookup routes a **pure digit
run** to the positional (`param_value` → `direct_value` → `is_param_name` →
`positional_value`, `resolve/param_name.rs`), with `collect_name(peek, limit)`
capping the name run at the trigger's region. The argument only covers runs
that are all digits. Measured deleting the arm (bash 5.3.9): 8 of 10 probe
shapes change, from bash-agreeing on 8 to 2.

| shape (`set -- A B;` prefix) | arm present | arm deleted | bash | | --- | | `printf "[%s]" "$1a"` |
`[Aa]` | `[]` | `[Aa]` | | `printf "[%s]" "$1abc"` | `[Aabc]` | `[]` | `[Aabc]` | | `printf "[%s]" $1a` | `[Aa]` | `[]` | `[Aa]` | |
`printf "[%s]" "$1_2"` | `[A_2]` | `[]` | `[A_2]` | | `set -u; printf "[%s]" "$1a"` | `[Aa]`, rc 0 | `1a: unbound variable`, rc 1 | `[Aa]` | | `set -- "$1a"; printf "[%s]\n" "$@"`
| `[Aa]` | `[]` | `[Aa]` | | `printf "[%s]" $"1"` | `[A]` (pre-#286; `[$1]` now) | `[$1]` | `[1]` |

bash ends a positional reference at the first non-digit, and since task #762
fdshell's digit arm ends it at the first digit past the first: an unbraced
positional is **one** digit, so `$1a` is `$1` plus the literal `a` and `$10`
is `${1}0` (`[a0]`, bash's row) on both surfaces. A scan that reads the whole
name looks up the parameter `1a`, which is unset (empty, and a `set -u` bail),
and a greedy run looks up `10`. The mutant is therefore **observable** — a
missed mutant is a *test gap*, not an equivalence, and the fix is a pin, not a
record. The old pins could not see it because they glue their literal
**outside** the trigger byte's region (`"$1"2`, `"$1"abc`, `$1"2"`): the
region cap truncates the run to one digit there, which is exactly the reading
the name arm produces too. Pinned inside the region by
`tests/positional.rs::positional_digit_run_ends_at_a_name_byte`; the
`delete match arm` mutant is killed by it. The one-digit rule itself is pinned
by `tests/positional.rs::unbraced_multi_digit_is_one_digit_plus_literals`
(bash's `[a0]`/`[a1]`/`[xa0y]`/`[xa2y]` and two `set -u` rows) and by
`src/substitute/tests.rs::dollar_multi_digit_is_one_digit_plus_a_literal` — a
letter-valued cell, so `a0` cannot be mistaken for the index `j`.

Two rules. (1) An arm is not redundant just because a catch-all arm accepts
its bytes: check what the catch-all does with **more** than the arm's byte
class, not with the same bytes. (2) An equivalence claim for a mutant is a
measurement over shapes, never an argument over the shared lookup — record it
as accepted-equivalent only after a probe corpus shows no difference (the
sibling entry below is one that genuinely has none). The `$"1"` row is now
pinned, at `[$1]` (task #286 resolved the `$"…"` family it was waiting on):
the digit arm obeys the name arm's region cap through the shared
`dollar::region_ends_at_dollar` guard, so inside that family the arm expands
nothing and the shape prints `[$1]` **with and without** the arm. It therefore
no longer discriminates the arm at all. Measured by deleting the arm on this
task's branch: exactly two tests fail —
`tests/positional.rs::positional_digit_run_ends_at_a_name_byte` (the `"$1a"` →
`[Aa]` vs `[]`, `"$1abc"`, `set -u; "$1a"` rows) and
`tests/quotes.rs::locale_family_digits_obey_the_region_cap` (its own `"$1a"` →
`[Aa]` row; the `limit >= 1` rows `"$1"2` → `[A2]` and `$1"2"` → `[A2]` print
the same with and without the arm). The rule to keep: **an arm-guard probe
must put the name byte inside the region** — a literal glued outside it
(`"$1"2`) is the reading both arms produce, so it measures nothing.

## `$@` has two join rules, selected by the trigger byte's quote bit
Task #222's provenance splitting replaced the `expanded` flag, and the natural
model — push each positional adjacent, let a word-boundary mark split every
one of them — is **wrong for the unquoted arm** with a **non-empty** `IFS`,
which is what bash's own rule measures. bash joins an unquoted embedded `$@`
(and any `$*`) with the first `IFS` byte, and that separator byte is what
splits: `IFS=:; set -- a b; printf %s x$@` → `[xa][b]`,
`IFS=" "; set -- "a b" "c d"; printf %s x$@y` → `[xa][b][c][dy]`. The boundary
model reproduces that row too (the positional bytes are splittable, so
`IFS=" "` splits `a b` inside the first positional), so the join is not forced
by whitespace `IFS`; it is what bash measures for every non-empty `IFS`
measured on task #222 (≈30 shapes: multi-byte positionals with whitespace
`IFS`, empty positionals at the start/middle/end, `"a,"` positionals, `$*`).
The **residual divergence is the empty `IFS`**: with no join byte the unquoted
`$@`/`$*` give one field (`IFS=; set -- a b; printf %s x$@y` → `[xa by]`, bash
`[xa][by]`, pinned in
`wordsplit.rs::empty_ifs_joins_an_unquoted_dollar_at_into_one_field`) —
pre-existing on master, and the quoted `$@` is unaffected because it never
used a join byte. Only the *quoted* `$@` emits no separator at all
(`IFS=,; set -- "a b" c; printf %s x"$@"y` → `[xa b][cy]`, no comma in bash's
output); it needs the boundary marks, and carries the quote bit there because
a quoted positional ending the word keeps its empty field
(`IFS=,; set -- a ""; printf %s x"$@"` → `[xa][]` unquoted `[xa]`).
**Record spans for the splitter, and join only where a splitter consumes the text**:
the joining arm belongs on the path that runs `split_word`, never on a surface
that stores the substituted text (an assignment value, a here-doc body, a
here-string word, a `case` word, `local`/`let`), and the separator-free text
is what makes the *splitting* path bash-accurate — re-adding a separator there
breaks `x"$@"y` → `[xa b][cy]`. **Join only where no splitter consumes the
text (task #288, enforced by `Join::Text`)**: the non-splitting surfaces —
`substitute_arg`'s wrapper (assignment/`local`/`export` values, the `case`
word, here-doc/herestring bodies, the arithmetic `${…}` splice) — run the arm
in `Join::Text`, which space-joins `$@` whatever the `IFS` is and however the
trigger byte is quoted (bash's non-word join), and joins `$*` with the first
`IFS` byte, concatenating on an empty one. That arm records **no** boundary:
no splitter consumes its text, so a boundary there is inert provenance (task
#744 removed its one consumer). `let`'s arguments are **ordinary words** —
`substitute/words.rs::substitute_args` splits and globs them like any command's
— and a quoted `"$@"` keeps its word list through the `Join::Args` boundaries
`substitute/split.rs::split_word` cuts (`set -- 3 4; let "x = $@"` evaluates
`x = 3`, then `4`); the braced `${@}`/`${*}` on such an argument take the
**same** word list (task #795 — `braced_arm` routes them to the `Join::Args`
arm, so `let "x = ${@}"` over `3 4` is `x = 3`, where the D1 join's one word
`x = 3 4` was a syntax error).
**The braced spelling is the same arm at the scalar and whole-word seams
too (tasks #853, #854).** A nested `:=` / `:?` operator word is a scalar
surface: `:=` space-joins `${@}` and joins `${*}` on the first `IFS` byte
(concatenating on an empty `IFS`), while `:?` space-joins both whatever the
`IFS` is — so a braced `${u:=${@}}` over `IFS=,` is `a b`, not the IFS join
`a,b`, and `${u:=${*}}` over an empty `IFS` is `ab`, not `a b`. The braced
spelling fell through to the resolve path's IFS join until
`at_star::braced_arm` routed `Join::Assign` / `Join::Message` to the same
arms as the unbraced ones. Likewise a whole-word `"${@}"` takes the
`positional::whole_word` detector and the `positional_fields` empty-deque
contract of `"$@"`: with no positionals it yields **no** words, where the
generic field pipeline restored one empty word (pinned in
`tests/positional.rs::braced_whole_word_empty_deque_matches_the_bare_spelling`
and `tests/unset_expand.rs::colon_word_positional_join_rows`).
**A `case` pattern adds a third shape, and it is a *word* rule (task #319).**
bash expands a pattern word and keeps only its **first expanded word**
(`execute_case_command`, `es->word->word`), never one pattern per positional —
`set -- a b; case a in "$@")` matches, `case b in "$@")` prints nothing — so
the arm's adjacent-push + boundaries is right *because*
`substitute/pattern.rs` cuts on the boundaries and takes the first piece. The
rows that must drop nothing emit **no** boundary: an empty `IFS` space-joins a
quoted `"$@"` (`IFS=; set -- a b; case "a b" in "$@")`), an unquoted `$@`
space-joins whatever the `IFS` is
(`IFS=,; set -- a b; case "pa bq" in p$@q)`), and `$*` joins with the first
`IFS` byte while an empty `IFS` **concatenates** it
(`IFS=; set -- a b; case ab in $*)`) — the pattern surface must not share the
word path's space-when-empty byte.
"Join only where a splitter consumes the text" survives: the pattern's cut is
a boundary cut, never an `IFS` split. One divergence is pinned, not fixed, and
it is the same row for both spellings: `IFS=; set -- a ""` in the pattern
`x"$@"y` is **unmatchable in bash** — its quoted-null byte (0x7f) leaks into
the pattern text — where fdshell space-joins to `xa y`
(`tests/case.rs::an_empty_positional_with_an_empty_ifs_diverges_in_a_pattern`).
**On this surface the braced spelling equals the unbraced one (task #452):**
`"${@}"` takes the first positional, `${@}` space-joins, `${*}` joins with the
first `IFS` byte and concatenates on an empty one, because
`substitute/brace.rs` routes the exact `@`/`*` contents to the *same* arm —
one arm, no drift
(`tests/case.rs::braced_dollar_at_in_a_case_pattern_takes_the_unbraced_matrix`).
**The braced spelling equals the bare one on every surface (tasks #452, #743,
#795):** `substitute/brace.rs` hands the exact `@`/`*` contents to
`dollar/at_star.rs::braced_arm`, which answers the pattern matrix on
`Join::Pattern` (#452), the text join on `Join::Text` (#743) and the **word
list** on `Join::Args` (#795), one arm per spelling, so braced and bare cannot
drift (`tests/positional.rs`, `tests/env_assign.rs`, `tests/arith.rs`). Task
#177's D1 one-string join survives on no surface rule: the two faces left are
the pattern-op face (`${@#pat}` strips the join, `tests/pattern.rs`) and the
nested `:=`/`:?` operator words (task #853) — the word/argument row is closed.
Record spans for the splitter,
never guess from `expanded`; measure every shape in bash before pinning — the
earlier "bash cuts here" pins for literal `IFS` bytes after an expansion
(`x$(true):y` → `[x:y]`, not `[x][y]`) were master-behavior pins, not bash
facts.

## Field splitting cuts expansion bytes only; `$@` positionals are word boundaries
POSIX 2.6.5 "Fields are produced by splitting the expansion of the word" is a
**provenance** rule, not a quote rule. The splitter
(`substitute/split.rs::split_word`) cuts a byte only when it is in `IFS`, its
mask bit is `false`, **and** `substitute/origin.rs` marks it as produced by an
expansion; the word's own literal bytes are always content, so a literal `IFS`
byte glues to the field it touches (`IFS=,; v=$(echo "b c"); printf %s x$v,y`
→ `[xb c,y]`, `IFS=,; v=q; printf %s "$v"b,c` → `[qb,c]`). The mask model
alone cannot say this — it knows quoting, not origin — and a per-part split
("split each expansion part, then glue") is wrong, because `IFS` whitespace
trimming and empty-field elision are properties of the **whole** expansion:
`IFS=" " v="a "; w="b"; printf %s $v$w` → `[a][b]` (the first expansion's
trailing space is not at the end of the expansion, so it delimits) and
`IFS=" " printf %s x$(printf " a")` → `[x][a]` (the leading space of an
expansion that is not at the start of the word delimits). Both rows are the
reason the algorithm stays **one linear scan** over the concatenated text with
a provenance vector (the parts are spans, the gaps are literal);
`IFS=,; v="a,"; w="b"` → `[a][b]` is the same fact with a non-whitespace byte.
Trimming corollaries, all pinned: the elision is at the end of the expansion
only (`IFS=,; set -- a ""; printf %s x$@` → `[xa]` — the join byte is the
expansion's last byte; `IFS=,; v="a,"; printf %s x$v` → `[xa]`), leading and
middle empties survive (`IFS=,; v=",a"; w="b"` → `[][ab]`, `v="a,"; w=",b"` →
`[a][][b]`), and a word with no spans has no delimiter bytes at all, so it
comes back as one field — which is why task #133's `expanded` gate is now
redundant and the tilde arm records **nothing**: bash never splits the
expanded `$HOME` (`IFS=,; HOME=a,b; printf %s ~` → `[a,b]`, `~/x` →
`[a,b/x]`), and `"~"$HOME` → `[~a][b]` shows the two provenances side by side
in one word. A `$@` positional glued into a larger word is a
**word boundary**: the boundary flush reuses the non-whitespace-delimiter
condition `!cur.is_empty() || trailing || i == 0`, and each arm of it is
pinned separately — flush the pending empty field a delimiter just produced
(`IFS=,; set -- "a," b; printf %s x$@y` → `[xa][][by]`), flush a leading empty
field at index 0 (`IFS=,; set -- "" b; printf %s "$@"y` → `[][by]`), and
**skip** the flush when the preceding text was a whitespace run just consumed
(`IFS=" "; set -- " " b; printf %s x$@y` → `[x][by]`). The end-of-word case
needs the positional's quote bit on the boundary: a quoted positional ending
the word keeps its (empty) field (`IFS=,; set -- a ""; printf %s x"$@"` →
`[xa][]`, two empties → `[xa][][]`) while the unquoted join drops it (`[xa]`).
A boundary is *not* needed in the whitespace-run look-ahead: a byte the run
consumes can never flush (`cur` empty, `trailing` false, `i != 0`), and
boundaries only exist for a quoted `$@`, whose positional bytes inherit the
trigger's quoted mask bit — so the mask test already stops the run there. That
guard was dead code and an equivalent mutant; task #222's review deleted it.
The two `$@` **code paths** — the whole-word form (`substitute/words.rs` →
`substitute::positional::expand_positional_word`, per-positional splitting)
and the embedded form (`substitute/dollar/at_star.rs`, spans + boundaries) —
are the drift risk of this design: they are not shared code, so pin both
spellings side by side (`"$@"`, `""$@`, `"$@"y`, `x"$@"y`, `x$@y`, `x"$@"`) in
`tests/positional.rs::whole_word_and_embedded_dollar_at_paths_agree` and never
move a pin to match fdshell's output — every expectation in task #222's tables
was re-measured in bash 5.3.9 first. When `IFS` holds **no whitespace byte**
the whole-word path takes the same one-pass shape (task #906,
`substitute/positional/joined.rs`): the positionals are joined without a
separator and split once over unquoted boundaries, so the boundary flush
re-materialises a non-final empty or delimiter-trailing positional
(`IFS=,; set -- "" a; set -- $@` → `2`) while a final one still vanishes.
Whitespace in `IFS` keeps the per-positional split, where an empty
positional vanishes — the gate is the whitespace test, not the emptiness.
Pins: `substitute/tests.rs::unquoted_dollar_at_keeps_non_final_empty_positionals_without_whitespace_ifs`,
`tests/positional.rs::unquoted_dollar_at_keeps_non_final_empties_without_whitespace_ifs`.

## A `case` pattern is a word: fold it, expand it, and match it with its own mask (tasks #280, #334)

`case_exec` matched the clause patterns with `envfilter::glob::glob_match`,
the `*`-only matcher that takes no mask and folds every `\X` pair, while
`CaseClause::patterns` was the joined token text, quote bytes stripped. One
rule, five consequences:

1. **A pattern is folded before the matcher reads it, and only
   `substitute_arg`'s quoted arm folds it.** `match_component` reads a
*masked*
   `\` as a literal backslash, and the single-quote encoding
   (LESSONS: "A single-quoted literal is stored") puts `\$`, `\\`, `` \` `` in
   every `'…'` span, so a pattern taken straight from token text stops
matching
   its own span (`'a$b'` demands a literal backslash in the word) —
   `glob_match`'s built-in `\X` fold hid that. `substitute_arg(text, mask, …)`
   is fold **and** expansion in one call.
2. **The mask it returns is the pattern-quoting signal for the expansion.**
   Expansion bytes inherit their trigger's bit (LESSONS:    "Command-substitution output takes its split protection"), which is bash's
   `"$p"`/`$p` pair: `p='a?x'` with `case aXx in $p)` matches, with `"$p")` it
   does not. A folded-but-never-expanded pattern cannot express that pair.
3. **A word pattern is not a pathname.** `dotglob = true` (LESSONS: "Word
   patterns have no `FNM_PERIOD` rule", cited by
   `substitute/param_op/pattern.rs`), `set -f` does not touch it (measured:
   `set -f; case abc in a*)` matches in bash), and a pattern word is never
   IFS-split (`v="x y"; case y in $v)` matches nothing in bash). Pass
   `match_component(pat, mask, name, true)`; nothing in `options` belongs in
   `case_exec`.
4. **bash expands patterns lazily, one at a time, stopping at the first
   match.** `case a in z) echo x;; a|$(touch f)) echo m;; esac` prints `m` and
   creates **no** `f`; `case q in z|$(touch f)|a) echo m;; esac` creates `f`.
   The substitution sits *inside* the match loop; hoisting it per clause
changes
   a side effect.
5. **A clause may open with the optional `(` of POSIX 2.9.4.3's
   `( pattern-list )`, and bash strips exactly that byte** (#334):
     `parse/case_clause/patterns.rs` asks the token's own
     `parse/token_word.rs::Token::take_open_paren` about the clause's
**first**
     token, and the byte goes only when mask bit 0 is `Unquoted` **and**
     `ShortCStr::strip_prefix(b"(")` matches — the two signals
   `stray::opens_groups` reads for a paren, and the mask (never
`fully_quoted`)
   is the discriminator: `"("a*`, `'('a*` and the escape pair `\(a*` keep the
   byte as text (bash agrees), a `(` behind a `|` is never reached, `((a*))`
   keeps its inner `(`. Byte 0, bit 0 and the span indices
   (`saturating_sub(1)`) move together, because the token is handed to
   `try_join_masked`, the mask's only owner. POSIX's spaced `( pattern )`
makes
   the `(` a **whole token**, so the token goes: the join gains no leading
   space, and `case x in ()` keeps the `case: empty pattern` verdict (rc 1)
   instead of matching the empty word
   (`the_leading_open_paren_is_taken_off_the_clause_s_first_pattern`). The
span
   decrement is pinned by `case_pattern_span_survives_the_stripped_paren`:
   `HOME=/tmp/H; case /tmp/H/x in (~""/x)` prints `n` in bash; without it the
pattern expands to `/tmp/H/x` and prints `m`. Resolved by task #525: the accepted `start + 1` → `*start` (`+`→`*`; its `-` twin was already killed) is killed by the rule-19 helper-level pin `parse/token_word/tests.rs::take_open_paren_answers_with_the_exact_shifted_tuple` — the old "a pattern token reaches no raw-span reader" is a program-level claim that does not bind a unit call, so the pin feeds the helper a token with `start > 0` and a quote span behind the `(` and asserts the exact returned
tuple, measured on the clean tree. The `*fully_quoted` → `false` half of the
old record generated no mutant in 27.1.0 (a tuple field deref, not a call), so
it is no longer a live family; the span-covers-text invariant (`word_quoted`'s
`end - start`) it guarded stands.

`Pattern { text, mask, spans }` (`parse/case_clause/pattern.rs`) is joined by
`semi::try_join_masked`, #269's single owner of the mask's offsets, so the
inserted inter-token space carries an unquoted bit and #321's spans ride
along.

Left measured, not fixed: a `case` pattern is **one** word (**#319**,
LESSONS: "`$@` has two join rules"), bracket negation `[^…]` (**#320**,
LESSONS: "Bracket negation takes bash's `^` beside POSIX's `!`"), and the
multi-token pattern fdshell joins (`case "a b" in a b)` matches, the inserted
space is a literal byte) where bash is a syntax error — the
"Operators are recognized at word starts" leniency family, pinned as
`multi_token_case_pattern_is_accepted` beside
`case_pattern_leading_paren_shapes_bash_rejects_are_accepted`, which pins the
strip's rc-2 shapes with their owners: **#469** (a `(` glued behind `in`) and
**#470** (a `(` in the `case` **word**); the `(a*)"b"` row rides on fdshell's
own not-found rc 1 where bash is 127. The arm-command-position `(`/bare-`)`
rows are refused now — LESSONS: "A `case` arm is a command list"

And a here-doc operator written as the **pattern word** (`case
x in <<EOF) echo hit;; esac`) stays measured too: the pattern is an ordinary
word, nothing matches, the arm body never runs, rc 0 silent — where bash is a
rc-2 syntax error (task #488, pinned in
`tests/heredoc.rs::a_heredoc_word_in_another_owner_family_keeps_its_reading`).

## Bracket negation takes bash's `^` beside POSIX's `!`, so the span and the membership scan share one prologue (task #320)

POSIX XCU 2.13.2 defines **only** `!` as the first byte of a bracket
expression; bash's matcher accepts `^` in the same slot, for pathname globs
**and** word patterns (`a[^c]` ≡ `a[!c]`, `case ab in a[^c])` matches). The
`^` arm is bash parity, not a divergence to "fix" back to POSIX. Its
neighbours, measured against bash 5.3.9: the leading-`]`-as-member rule
applies behind either marker, so `a[^]c]` is a negated `{']', 'c'}`; `^` is a
marker only in that slot, so `a[b^]`, `a[\^]` and `a["^"]` take it as a
literal member — the quote **mask** gates the test, which is why an escaped or
quoted `^` never negates; `[^^]` is negation plus a `^` member; `[^]` is
**unclosed** (its first member is the `]`), so the `[` becomes a literal byte
and `[^]` leaves the pattern-trigger set: `echo [^]*` prints `[^]*`,
`${v#[^]}` strips nothing, `case ab in a[^])` matches nothing. A leading
`[^…]` keeps the pathname dot rule (`echo [^a]*` never takes `.hidden`), while
word patterns keep ignoring `FNM_PERIOD` (`case .b in [^x]b)` matches).

The mechanical part: the prologue exists **once**, as
`glob/match/bracket/span.rs::negation` — bytes, mask, `[` index in; first
member index and negation out — and both scans call it, `span` there and
`glob/match/bracket/member.rs::scan`. Two copies of the marker test drift the
moment one side gains a marker, exactly as the class rule says
(LESSONS: "A POSIX `[[:class:]]` inside a bracket carries its own `]`, so the class must be recognized before the span is closed"):
a bracket's span validity is its membership's precondition, so a marker known
to one scan and not the other makes `[^]c]` and `[^]` disagree about the same
bytes. Only the prologue moved; the membership loop's arms and cursor advances
stayed verbatim, per
LESSONS: "A dense scanner split into a `&mut self` newtype must keep every arm's order and cursor advance"
— its accepted-equivalent mutants are keyed to that loop state, not to the
prologue.

Pins: `glob/match/tests.rs::bracket_caret_negation_is_mask_aware` (masked
marker, escape pair, mid-bracket `^`, `[^^]`, unclosed `[^]`, dot rule),
`bracket_negation`, `bracket_leading_close_is_literal`,
`has_unquoted_pattern_table` (the trigger-set consequence); integration twins
`tests/glob.rs::bracket_expressions_match`,
`tests/case.rs::case_pattern_globs_like_a_bash_pattern` — its `[^c]`
divergence pin is now a match — and
`tests/pattern.rs::bracket_ranges_negation_and_classes`.

## An operator word is a word: expand it; the outer `${…}` owns the mask (task #561)

The `word` of a colon operator (`:-`, `:=`, `:+`, `:?`) is a **word**, so it
runs the ordinary word pipeline (`substitute_arg_marked`) before the arm uses
it: tilde, `$name`, `$(…)`, `$((…))`, backticks, escape folding, quote
removal. The word's own mask governs only its own expansion, and the sub-mask
is **discarded** on the way out: the caller pads the whole `${…}` result with
the outer trigger byte's bit, exactly as it does for any other expansion. That
is why an unquoted `${u:="a b"}` splits into two fields and `${u:="*"}` globs
even though the word quoted its own content, while the fully quoted reference
keeps one field. `:=` stores the **expanded** scalar (space-joining `$@`,
first-`IFS` joining `$*`); `:?` expands its message word **unquoted** even
inside a quoted reference, and its message joins space on both spellings
whatever the `IFS` is. The absent-word test is `literal.is_empty() &&
!spans.contains(&start)`: a zero-byte quote span is a word that is present and
empty, and it is the only thing that says so — the parser strips the pair, so
no mask bit survives (the spans are rebased to the word's byte range and a
span at the word's start or end is what the tilde gate reads). Guard a word
that an unclosed `$(…)` or backtick cuts in half: the guard is the **direct-
feed** contract — since task #174 the body scanner reads nested regions whole
and reports an unclosed region itself (printing it verbatim), so only a
fragment fed straight to the pipeline reaches the guard; without it, expanding
the fragment turns an accepted literal into an `UnclosedParen` /
`UnclosedBacktick` bail (pinned in `param_op/word/truncated/tests.rs`).

Pins: `substitute/tests.rs::colon_dash_word_expands_*`,
`colon_assign_stores_the_expanded_word`,
`colon_assign_tilde_uses_the_word_mask`,
`colon_assign_folds_unquoted_backslash`,
`colon_assign_keeps_single_quoted_dollar_literal`, `colon_plus_word_is_lazy`,
`colon_question_word_expands_unquoted`,
`colon_question_message_respects_literal_emptiness`,
`colon_word_positional_joins_match_bash`,
`colon_word_truncated_paren_prints_verbatim`,
`colon_word_mask_shorter_than_word_*`, `colon_word_spans_are_rebased`;
`origin/tests.rs::append_boundaries_offsets_and_preserves_order`;
`tests/unset_expand.rs::colon_word_expansion_matches_bash` (and its sibling
tests, with bash 5.3.9's measured values), whose
`nested_paren_inside_a_brace_region_is_expanded` row is the one pin this task
moved to parity; of the residuals it lists, the reader was task #174 — built,
and its pins moved to parity with it — and the quoted zero-byte span inside a
`${…}` body was task #571's: the body scan now records the pair's
stripped-body offset (`region_scan/brace.rs::scan_brace_spans`), so the
quoted `"?""` rows print bash's empty message and the quoted `?~""` row keeps
the tilde literal.

## `export` expands the declaration's value through the assignment substitution pass; the name expands on its own mask prefix (tasks #635, #667, #632 R3)

`export x="$(echo OUT)"` stores `OUT`, quoted and unquoted alike, exactly like
a plain `x="$(echo OUT)"` assignment (measured against bash 5.3.20 on this
box). The mechanism is which intercepts own a substitution pass: `hash`, `cd`,
`source`, `set --` and `local` each expand their words before touching the
store, while `export` did not — `handle_export` split `cmdline.args` on the
first `=` and stored the raw word, so a ported bash init had to assign and
then export (task #635's record, and the reason the starship script shipped
the two-statement shape). Task #667 closed that by giving the
**declaration's value** the expansion a plain assignment gives it:
`intercept/exports.rs` splits each operand at the `=` and runs
`substitute_arg` on the value with **its own** mask and zero-byte spans sliced
at that `=` (`parse/envassign/value.rs` is the one place the `name.len() + 1`
offset exists), then traces it with `run_origin::assign_origin` so `explain`
names the value's own source. The expansion runs **before**
`cell.borrow_mut()` — the substitution forks and `assign_origin` reads state,
so a borrow cannot span it.

The **name** expands too, through the same assignment substitution pass on
its own mask prefix (task #632 R3): `export "$n"` with `n=x-y` is judged
and named as `x-y`, and with `n=x` names `x` — the value form
`export "$n=$v"` then writes `x`. The bare form is judged the same way;
it carries no value to expand. The value's mask is why `export x="a\bc"` keeps its
backslash (task #217) and why `export x=~` expands while `export x="~"` does
not. The call's status is the builtin's, never the substitution's: the
substitution runs and records its status, then `run_export` overwrites it, so
`export x=$(false); echo rc=$?` is `rc=0` in both shells — which is also why
the old rc pin could not see the bug, since an unexecuted substitution leaves
`rc 0` too. `declare`, `readonly` and `typeset` land as intercepts on this same
pass (task #732), so the three names no longer fall through to `$PATH`.

Pins:
`safe/fdshell/tests/envvars.rs::an_export_declaration_expands_its_value_like_an_assignment`
(every arm of the expansion, the child row, the in-function row, the `explain`
trace, the rejected name named with its expanded value) beside
`safe/fdshell/tests/envvars.rs::a_rejected_export_name_prints_bashs_line_and_moves_the_status`,
`safe/fdshell/tests/envvars.rs::the_name_word_expands_like_the_value`,
the rc pin
`safe/fdshell/tests/cmd_subst.rs::a_command_substitution_updates_the_exit_status`,
and the script's one-statement shape
`safe/fdshell/tests/starship_init.rs::the_session_key_comes_from_starship_session`
beside `::an_inherited_session_key_is_kept`.

## A designator's name run stops where the word grammar begins, and each failure names only its own layer (task #686)

Measured against bash 5.3.20 on this host, with a seeded list and
**one designator per session** — two designators in one session are not two
measurements, because the first row's expansion is in the list the second one
looks at — and with `HISTCONTROL` unset so nothing is dropped from that list.
The name run of `!string` is `[A-Za-z0-9_]` and stops at the punctuation the
word-designator and modifier grammar owns (`- : $ * % ^ # @` and
`. = , ! ? / ~ [ }`): the tail parses from there, and the event failure names
the **run alone** (`echo !seed:b` → `!seed: event not found`) while the word
failure names its designator as typed, colon included (`!1:9` →
`:9: bad word specifier`). The two messages are the two layers speaking, so
the rows that pin them are separate. An arm whose run is **empty** is the
exception that names the whole word (`echo !-x`, `echo !?%`, `echo !-` each
answer `event not found` for the whole word), which is why the empty-run arm
and the name-run arm are never one predicate. The quoting steps `:q`/`:x` are
applied to the **final** text, after every other step — `!1:1:q:t` answers
`'beta.gamma.txt'`, where a step-by-step chain leaves `beta.gamma.txt'` — and
word splitting is the tokenizer's own break set with one addition: a
non-whitespace break byte, a lone `;`, stands as a word of its own.

Coverage records the NUL arm of `as_typed` in
`safe/fdshell/src/history/expand/words.rs` as **unreachable by
construction** — no byte the tail grammar parses can put a NUL into a
designator's text — so the gap is recorded, not chased.

Pins: `safe/fdshell/src/history/expand/scan/tests.rs`
(`an_empty_run_opens_the_grammar_to_the_word_end`),
`safe/fdshell/src/history/expand/scan/tail/tests.rs`
(`the_word_designator_slot`, `the_modifier_chain`, `the_family_arms`),
`safe/fdshell/src/history/expand/designate/tests.rs`
(`the_two_failures_name_their_own_layer`, `the_family_and_the_line_arm`,
`event_then_words_then_modifiers`),
`safe/fdshell/src/history/expand/words/tests.rs` (`the_word_split`,
`a_pick_past_the_end_names_the_designator`),
`safe/fdshell/src/history/expand/words/select/tests.rs`
(`a_single_pick_is_exact`, `a_range_is_inclusive_of_both_bounds`),
`safe/fdshell/src/history/expand/modifiers/tests.rs`
(`quoting_quotes_the_final_text`, `the_substitution_steps`),
`safe/fdshell/src/history/expand/tests.rs`
(`a_byte_the_chain_does_not_know_is_copied_verbatim`),
`safe/fdshell/tests/history.rs`
(`a_bad_word_specifier_runs_nothing_and_moves_nothing`,
`the_current_line_designator_answers_the_line_so_far`,
`the_quoting_steps_reach_the_command_as_data`).

## The `${…}` body scanner keeps nested regions whole (task #174)

The byte reader of a `${ … }` body (`substitute/brace/scan.rs`, the entry
`brace.rs::read_until_close` delegates to) consumes the body and lets only the
`}` that closes a nested region end it: bytes inside a quote region
**opened inside the braces** are data
(LESSONS: "A quoted region is a unit for *every* byte scanner, not just the tokenizer"),
an unquoted `\X` pair is skipped whole
(LESSONS: "POSIX #4.1 escapes: the pair must be skipped by every byte-level scanner, and folded at every word surface"),
a `$(` span — which covers `$(( … ))`, one paren depth deeper — and a backtick
span are skipped whole (the `closed_tick` rule of
`param_op/word/truncated.rs`), a nested `${ … }` opens a level, and only then
does the first remaining `}` close. Two deliberate differences from the models
it is compared to: `brace_expand/gobbler.rs` and `region_scan/brace.rs` also
count a plain `{`/`(` as a level — that is brace- *expansion*'s and the scan
layer's rule, their own owners' pins — and the mask decides only for a region
opened inside the braces: bytes marked by an *enclosing* quote span
(`"x ${a[@]} y"`) follow the raw rules, because bash expands inside double
quotes and the array-boundary pins of `substitute/array_fields/tests.rs`
demand the raw reading there. Every consumed byte lands in the body text, so
the word's mask, its quote spans and `origin` stay aligned with the text every
arm slices (LESSONS: "The pattern's quote mask is the word's mask slice").

Pins: `safe/fdshell/src/substitute/brace/scan/tests.rs` — one row per clause,
each killed from a direct call
(LESSONS: "A run scanner's quote/backtick/`$( )` arms are killable only from a direct `depth_delta` pin");
the plain-paren and plain-brace rows are the controls that kill a
"count every brace" shortcut, exactly as task #520's `<VT>` control.
End-to-end shapes live in `safe/fdshell/src/substitute/array_fields/tests.rs`,
`tests/pattern.rs`, `tests/quotes.rs` and `tests/unset_expand.rs`. The rule's
**other** half is the tokenizer's unquoted `${ … }` region — one word, the same
rule, a different layer
(LESSONS: "An unquoted `${ … }` region is one word in the tokenizer: the depth the separator arm defers to (task #707)").

## The first `:` of a braced body is the marker; the next `:` is the offset/length separator (task #175)

In `${name:offset[:length]}` the colon arms of the positional scan own only a
colon followed by one of the four arm bytes; a colon followed by any other
byte is the substring marker, one byte wide, and everything behind it is the
body — so the **next** `:` inside the body is the offset/length separator.
That is why `var="${var::-1}"` trims the last byte (empty offset, length
`-1`), why an empty operand text answers `0` — the empty side *is* the zero
rule, not an `arith` expression — an empty body answers `0` there too, task
#785 — and why a
negative length that computes an end before the start is bash's
`substring expression < 0` (rc 1) while a computed length of exactly `0` is
not an error. The operands run before the state is borrowed — arithmetic
splices `$()`, which forks
(LESSONS: "Never hold a ForkCell borrow across a recursive call that re-borrows")
— and bash runs the body's substitutions before the name lookup, so the arm
keeps that order.

Pins: `safe/fdshell/src/substitute/param_op/substring/tests.rs` — the split
and the slice arithmetic, each row asserting the helper's own answer;
`safe/fdshell/tests/substring.rs` — one row per bash-measured form.

## A braced-body operator byte outside the scan's set is a name byte: a missing family expands empty, never errors (task #703)

The positional scan of a `${…}` body recognizes a fixed set of operator bytes —
the word-carrying bytes (`:` `-` `+` `=` `?`), the pattern bytes (`#` `%`) and
the subscript `[` — and every other byte is part of the name. The case family
(`^` `,` `~`) was not in the set, so `x=abcDEF; ${x^}` read the whole body `x^`
as an unset name and answered empty at rc 0, where bash flips the case: a
silent wrong value, not a bail. The fix adds the three case bytes to the set,
one arm flips the value's bytes' ASCII case, and the scan's index-0
name-in-front rule — the rule the word-carrying arms already follow — covers
them too, so `${^x}` keeps reading as the name `^x`. Rule: when a braced family
is missing from the scan's byte set the symptom is an empty expansion, never a
syntax error, so measure the family against bash's value before assuming it is
unsupported. The case arm's optional pattern argument reuses the pattern
family's word pipeline and matcher, and an omitted pattern is `?`, which matches
every byte, so the patternless spelling is the same code path.

Pins: `safe/fdshell/tests/case_modify.rs` — one row per bash-measured spelling,
the pattern-argument rows and the pinned divergences (array store, index 0,
bytes not characters); `safe/fdshell/src/substitute/param_op/case/tests.rs` —
the flip, the per-byte pattern gate and the scan split, each asserting the
helper's own answer.

## The `${#…}` length arm answers the parameter, not the name (task #259)

`${#…}` was the one arm that read its body as a **name** and consulted the
store, so every special and positional length answered the length of a name the
store holds nothing for — `0` at rc 0, where bash answers its own parameter. The
fix is one helper, `ShellState::param_length` in
`src/substitute/resolve/param_name.rs`, reached from the arm **after** the array
arm: a digit run is the length of its positional's **value** (the shared
`positional_value`, so out-of-range and `set -u` keep their pinned answers), and
the other special bytes are the length of their rendered value. Keeping the
exclusivity in the lookup, not in the arm, is the same rule the value arm uses
(LESSONS: "A positional parameter is a parameter, not a variable name").

The trap is the **asymmetry**: `${#*}` and `${#@}` are the **count**, never the
join length, while `${#1}` is the value length — the shared value lookup answers
`*` with the join, so the length arm must special-case `*`/`@` to
`positional.len()`. `${##}` needs no case at all: `special_value(b'#')` renders
the count, and its `.len()` is bash's answer.

Two guards stay. The **empty name** is the count and stays rc 0 under `set -u`,
because the guard runs before the nounset bail — an `UnboundVariable` with no
name names nothing (STYLE §4.7) — and with no positionals the count is `0`, so
the old `${#}` pin stays green. `RANDOM` left the store in task #659: the length
arm reaches the name through `var_value`, which answers a gate-claimed name from
the parameter layer, so it measures the drawn number (LESSONS: "Every arm of a
gate-claimed name answers the parameter layer"). Routing the digit run through
`positional_value` also carries the pinned overflow bail (LESSONS: "A digit run
that overflows keeps the pinned `TooLarge` bail") — rc 1 where bash is rc 0, an
accepted divergence documented in the README.

Nounset stays a **parameter** of the lookup, exactly as the value families do
(LESSONS: "Special parameters render values, so the shared lookup returns owned
`ShortCStr`s"): the arm passes `state.option_on(NOUNSET)`, so a bound parameter
answers at rc 0 and an out-of-range index bails naming the index verbatim, as
bash does. Measure the rc face before pinning it: resolving the layer *removes*
bails, and a stale "bails under `set -u`" pin then freezes the wrong half.

Pins:
`src/substitute/tests.rs::the_length_arm_answers_the_parameter_layer_for_special_names`,
`src/substitute/tests.rs::the_length_arm_answers_the_count_for_the_empty_name`,
`src/substitute/tests.rs::the_length_arm_bails_on_an_out_of_range_positional_under_nounset`,
`src/substitute/tests.rs::the_length_arm_answers_the_drawn_length`,
`src/substitute/tests.rs::the_length_arm_overflow_index_keeps_the_too_large_bail`,
`tests/unset_expand.rs::special_parameter_lengths_answer_the_parameter`,
`tests/positional.rs::braced_positional_nounset_bails_and_specials_stay_bound`,
`tests/random.rs::the_length_arm_answers_the_length_of_the_draw`.

## The anchored `${name/#pat/rep}` forms: the anchor byte is syntax behind one `/`, and only where it is unquoted

Task #746 lands bash 5.2+'s anchored spellings, and three measured rules decide
where the anchor is recognised — `safe/fdshell/src/substitute/param_op/subst/anchor.rs::recognize`, reached from the operator table of `safe/fdshell/src/substitute/param_op/scan.rs`:

1. The byte behind a **single** `/` is the anchor: `v=abc; ${v/#a/X}` replaces at the value's start (`Xbc`), `${v/%c/X}` at its end (`abX`). `//` never anchors — `${v//%c/X}` keeps `%c` as pattern bytes — and the anchor is one byte, so `${v/##a/X}` has pattern `#a` (both `abc`). The `#`/`%` **strip** family keeps its positional precedence: the `#` in front of the slash wins, so `${v#a/X}` is the strip form with pattern `a/X`.
2. The anchor is syntax only where the byte is **unquoted**: `${v/'#a'/X}` and `${v/\#a/X}` are word data (bash `abc`). The tokenizer strips the quote markers from the word text, so the scan never sees `'`/`"` — the mask is the only trace, and the rule that reads it is the region rule the body scanner already uses (`safe/fdshell/src/substitute/brace/scan/span.rs::Quoter::quoted`, clause 1): a region that opened inside the braces protects its bytes, while an enclosing `"${…}"` region reads unquoted, so `"${v/#a/X}"` still anchors (measured).
3. An **empty** pattern inserts at the anchor (`${v/#/X}` → `Xabc`, `${v/%/X}` → `abcX`, `&` splicing as the empty match, `${v/#/X&Y}` → `XYabc`) — the unanchored family has no such rule, where the `k > 0` floor of `safe/fdshell/src/substitute/param_op/subst/replace.rs::match_len` is what keeps its walk alive; the anchored walk is a separate module for that reason, and reuses the matcher and the splice.

Pins: `safe/fdshell/tests/pattern_subst.rs::the_anchored_forms_replace_at_the_anchor` (every measured row: both anchors, both insertions, the empty-value and expanded-empty insertion, the empty replacement, the non-matching pattern, the longest match at each anchor, `&`, the enclosing quote) and `::the_anchor_is_recognized_behind_one_slash_only` (the three recognition rules and the strip family's precedence); the helper rows are `safe/fdshell/src/substitute/param_op/subst/anchor/tests.rs` (`recognize`'s inputs, the anchored hit/miss/insert rows) and `safe/fdshell/src/substitute/tests.rs::the_anchored_forms_take_their_anchor_from_the_operator` (the operator split).

## An operator's operand word is classified after expansion, not on the raw token

The `>&`/`<&` operand used to be read as an fd number from the **token** at
parse time (`parse/fd_dup.rs` + `parse/redirect.rs::parse_fd`), so any operand
that needed an expansion stopped being a number and the whole token degraded to
an ordinary argument: `echo hi >&$(echo 1)` filed `1` where bash dups fd 1, and
`2>&$(echo 1)` was a parse error. The fix is not a better parse-time guess —
it is moving the decision to the pass that already resolves words: the parse
hands over `RedirectSource::DupWord` (the word, its mask, its spans, its
`quoted` flag and **whether the operator carried an io-number**, the one fact
the def cannot answer) and `redirect/open/dupword.rs::classify` answers dup /
close / file on the **resolved** name, with bash's asymmetry (a file only when
there is no io-number and the direction is `>`).

The mechanism that keeps it honest: the digit reading is **one predicate**
(`redirect/fdnum.rs::number` — a non-empty ASCII digit run that fits `i32`, no
sign, leading zeros allowed) called by both the parse fast path and the
classifier, so `2>&1` and `2>&$(echo 1)` cannot drift (LESSONS: "The redirect
target is a substitution surface"). The bare (`>& word`) spelling joins the
same family, so `>& $(echo 2)` works too. Pins:
`parse/redirect/tests.rs::the_amp_operator_operand_is_a_word_carrying_its_io_number`,
`redirect/open/tests.rs::a_dup_word_classifies_on_its_resolved_name`,
`redirect/resolve/tests.rs::a_dup_word_resolves_through_the_entry_the_open_pass_classified`,
`tests/redirect.rs::the_amp_operator_operand_expands_before_it_is_classified`,
`tests/fddup.rs::dup_operand_word_expands_to_the_fd_it_names`.

## Every word of an intercepted command is a substitution surface; the raw-word class was an artifact, not a rule (task #632)

The intercept layer ran **two** word rules for one command shape: the forked-launch
path expanded every word, while the handlers split into expanding ones (`hash`, `cd`,
`colon`, `wait`, `let`, `local`, `set`, `trap`, `eval`, `source`) and ~17 that read
`cmdline.args` verbatim (`read`, `shopt`, `export`, `exit`, `shift`, `alias`, …). bash
has one rule — every word of a simple command is expanded before the builtin runs, and
the builtin parses its own grammar on the expanded fields. The raw class was what the
architecture left behind, not a decision anyone made, and its divergences are
user-visible and cheap: `exit $c`, `shift $n`, `read "$v"`, `shopt -s $opt`,
`alias v=$f$g` answered literally where bash expands.

Four rules landed, each with the reason that generalises:

1. **Every word expands before the handler parses; the handler parses on the fields.**
The shape is `hash_cmd.rs`'s — validate → expand → borrow → parse on the fields →
return the field list — one call per family through `intercept.rs::expanded_words`.
2. **The `%` arm's policy belongs to the family's grammar, not to the pipeline.** A
family that reads an fd-variable word (`cd`'s `%`-path, `shopt --dirfd`, `read -u`,
`send_fd`, `signalfd`, `sendmsg`, `recvmsg`, `export_fd`) *and* a family whose `%` word
is fdshell's own namespace (`jobs`/`bg`/`fg`'s job specs) enter with `Off`, so `%name`
stays verbatim for the grammar to strip; every other family keeps `Fires`. Measured:
under `Fires` `jobs %sleep` becomes the descriptor number and the job row dies, which
is what made the choice for the job families — not a preference.
3. **The assignment-shaped family expands each half with the bare-assignment path.**
`export`'s name now runs `substitute_arg` on the word's own mask prefix (`name_mask`/
`name_spans` beside `value_mask`/`value_spans`), the `local` rule extended. A
`NAME=value` word's halves are not fields, so neither half splits or globs.
4. **`$_` keeps its one rule.** A handler whose words went through the pipeline hands
its field list to the frame (`handled_fields`/`handled_words`); every other handler
keeps the raw rule. The expansion runs before any `cell.borrow_mut()`, because the
pipeline re-borrows the cell (LESSONS: "Never hold a ForkCell borrow across a
recursive call that re-borrows").

What the rule does **not** decide, and why that is the right boundary: a word count
shift can move positional parsing (`timeout $t cmd` splits the seconds word into a
count and a command in bash, and fdshell reads the first field as the count and keeps
the caller's own word 1 as the command), and `export`'s `$_` stays the raw word until
#712 lands. Both are per-family residuals, not the rule's.

Pins: `safe/fdshell/tests/read.rs` (`a_name_word_expands_to_the_name_it_names`,
`the_fold_of_a_name_word_reaches_the_name_rule`,
`an_fd_variable_source_keeps_its_percent`,
`a_word_that_expands_to_no_fields_is_not_a_name`),
`safe/fdshell/tests/shopt.rs` (`the_option_word_is_expanded_before_the_grammar_runs`,
`the_dirfd_pin_keeps_its_percent`), `safe/fdshell/tests/envvars.rs`
(`the_name_word_expands_like_the_value`,
`the_pattern_word_expands_before_the_grammar_reads_it`),
`safe/fdshell/tests/positional.rs`
(`the_shift_count_word_expands_before_the_grammar_reads_it`),
`safe/fdshell/tests/ulimit.rs`, `safe/fdshell/tests/jobs.rs`
(`the_job_spec_word_expands_before_the_resolver_reads_it`),
`safe/fdshell/tests/alias.rs`, `safe/fdshell/tests/getopts.rs`,
`safe/fdshell/tests/signalfd.rs`, `safe/fdshell/tests/backslash.rs`
(`the_alias_name_folds_like_any_other_word`) and
`safe/fdshell/src/intercept/read/tests.rs::run_read_strip_prefix_dollar` (the
literal-`$` spelling is the tokenizer's `\$name`, so the strip rule keeps its pin).

## The transform family opens on one table byte; every other byte stays a name (task #718)

`split_operator` recognized only the word-carrying bytes, the pattern bytes and
the subscripts, so any other byte inside `${…}` never opened an operator and the
whole braced content became the parameter NAME — an unset-name lookup that
silently answered empty where bash transformed the value (`${x@Q}` → empty
instead of `'abcdef'`). The fix is one table in `param_op/transform.rs::op_at`:
`@` plus one of `Q K k E U u L a A` opens the family, every other byte —
including nothing — keeps its name reading. That is what makes bash's
`bad substitution` rows zero-code divergences: `${x@z}`, `${x@}`, `${@Q}` are
name reads at rc 0, pinned as measured. Two measured rules shape the family:
the case aliases (`@U`/`@u`/`@L`) are the case arm's own spellings (equal to
`^^`/`^`/`,,`, including on non-letters), so they borrow `Case` — and the scan
gives the whole family its two-byte width whatever arm the byte answers,
because `@u`'s single spelling would slice one byte too few and make `u` the
pattern argument; and `@Q` always quotes — `'…'` when every byte is printable,
`$'…'` with the measured escape set (`\a\b\t\n\v\f\r\E`, `\\`, `\'`, else
3-digit octal) when a control or non-printable high byte is present — with the
host's `iswprint` rule as the printable test (valid printable UTF-8 literal,
invalid bytes octal one at a time). An escape answering NUL truncates the whole
rest of an `@E` expansion — bash's C string drops it — which is the scanner's
stop bit, and the attribute rows read the stores, not the value lookup:
parameter names are bound and attribute-less, `!name` resolves its target first.

Pins: `tests/transform.rs` (parity rows, nounset rows, divergence rows),
`src/substitute/param_op/transform/tests.rs`,
`src/substitute/param_op/scan/tests.rs`.

## The \$+(( syntax error is the argument-position metacharacter rule, not the fold (task #731)

`echo x\$((1+1))` looked like a gap in the escape fold, and it is not: bash
5.3.20 folds `\$` to a literal `$` and *still* rejects the line at rc 2
(`syntax error near unexpected token '('`), because `(` and `)` are
metacharacters in argument position there — `echo x((1+1))`, `echo a(b)`,
`echo a) b`, `echo x\$(echo hi)` and `echo ((1+1))` all error identically. The
fold half is already at parity (`bytes/fold.rs::fold_mask`, the surfaces task
#555 landed): `echo x\$\(\(1+1\)\)` and `echo "x\$((1+1))"` print `x$((1+1))`
in both shells. Chasing bash's rc 2 inside the fold would fix nothing — the
rc-2 source is one layer up, the word model.

fdshell's tokenizer makes a `(` at a **word start** the operator token (task
**#750**) but keeps a `(` glued **inside** a word a word byte
(`parse/token/step.rs`), and every spelling above glues it — behind `x`, behind
`\`, behind `>` — so the paren bytes are word data and the line runs on
literal words: `echo x\$((1+1))` prints `x$((1+1 ) )` at
rc 0, `echo \$((1+1))` prints `$((1+1 ) )`, a word-0 `\$((1+1))` is a
command-not-found at rc 1 naming the folded `"$((1+1"` (the folded `$` is not
an arith trigger — that is the fold-side rule), and `echo hi > x\$((1+1))`
creates the file `x$((1+1`, because the redirect target is a substitution
surface (task #278) where the pair folds like everywhere else. The accepted
reading is recorded in POSIX_COMPATIBILITY.md "Operators are recognized at
word starts"; #750 closed the *spaced* argument-position half (`echo (a)`
splits) and the glued half stays a word byte, so the fold stays
as it is. Pin:
`tests/backslash.rs::the_escaped_dollar_before_a_double_paren_stays_word_data`.

## The arithmetic evaluator reports trailing tokens only after evaluating the prefix, and an empty token list is `0` (task #785)

`safe/fdshell/src/arith/parse.rs::parse` returns the complete expression
with a trailing-token flag instead of bailing on leftover tokens, and
`safe/fdshell/src/arith.rs::eval_body` evaluates that prefix first — its
side effects stand (`let "x = 1 2"` leaves `x=1`, `x++ 2` leaves `x=1`) —
and only then reports `ArithSyntax`; an evaluation error in the prefix
(division by zero, `set -u`) wins over the trailing check, and a parse
failure *inside* the expression (`x = 1 +`) still bails before any side
effect. A body that lexes to zero tokens after expansion is `0` with no
report — callers derive status from the value, so `let ""` and `(( ))` go
silent at rc 1 while `$(( ))` prints `0`; all surfaces share `eval_body`'s
empty-token rule, and a bad byte still lex-bails before the check. The
`$((…))` scan keeps its own `( … )` wrapper pair in the body, so that one
surface reaches `safe/fdshell/src/arith.rs::eval_wrapped` (from
`safe/fdshell/src/substitute/subst_paren.rs::arith_body`), where an empty
wrapper is `0`; a user-written `( )` on `let`, `((…))`, the arithmetic
`for` or substring stays a syntax error (bash 5.3.20).

Pins: `safe/fdshell/src/arith/tests.rs` (the trailing-prefix, inside-parse,
div-by-zero-wins and empty-body rows), `safe/fdshell/src/run/for_run/tests.rs`
(`bare_paren_init_is_a_resolve_error`), `safe/fdshell/tests/arith.rs`
(`arith_empty_expression_is_silent_zero`,
`arith_trailing_tokens_evaluate_the_prefix`,
`arith_bare_paren_body_is_a_syntax_error`) and
`safe/fdshell/tests/substring.rs` (`bare_paren_operand_is_a_syntax_error`).

## Arithmetic subscripts are signed keys, distinct from `${…}` from-the-end resolution (task #872)

`name[subscript]` in arithmetic parses at the comma level
(`arith/subscript.rs::parse_elem`) and evaluates the subscript once
(`arith/elem.rs::eval_elem`, `arith/eval/assign.rs::assign_elem`,
`arith/eval/update.rs::update` for `++`/`--`), then reads and writes by
that key through the store's `state/shell_arrays/entry.rs::set_str_element`
— so `a[1]`, `a[a[0]]`, `a[i++]`, `a[1]=x`, `a[1]++` and `((…))`/`let`/
`for ((…))` share one path with the `a[1]=x` spelling. The store key is
signed (`i64` in `state.rs::str_arrays`): a negative arithmetic subscript
is a *key*, not a count. `a[-1]=99` stores `-1`
(`arith/elem.rs::eval_elem_index`), `${a[@]}` answers `-1 0 1` in signed
order with the scalar bridge still at key 0
(`state/shell_arrays/elements.rs::elements_of`), and `${a[-1]}` still
counts from the end over the non-negative keys only, so it answers `20`
and `unset "a[-1]"` removes `20` (see LESSONS:
"A shell string array's subscript rules are four measurements, and every read goes through the store (task #532)").
`str_element_count` is therefore the non-negative key count, and both
braced-negative callers resolve through
`state/shell_arrays/entry/read.rs::non_negative_key_from_end`; `a[]`
stays `ArithSyntax` (bash's `bad array subscript` at rc 0 is a pinned
divergence). Pins: `arith/tests.rs::arith_elem_*`,
`tests/arith.rs::arith_array_subscript_negative_keys`,
`tests/arrays.rs::arithmetic_negative_write_keeps_braced_negatives`.

## Post-expansion intercept handlers share one field grammar (task #926)

A handler that expands its words and then hand-rolls `fields.first()` or a
flag scan re-invents the grammar, and the two defects this killed — `exit
3 extra` exiting 3 and `alias -p` / `unalias -a` read as names (tasks #920,
#921) — were both "expanded, then read with no grammar". The grammar lives
in `intercept/fields.rs`: `single` answers `TooManyArgs` for a second
field, `take_flag` consumes a leading run of `-<letter>` clusters
(`-pp`, `-aa`) and stops at the first operand (`-p=x`, `-pa`, `--`, a lone
`-` are data). Order is measured, not assumed: the word's numeric form is
judged *before* the arity (`exit abc extra`, `shift abc extra` answer the
numeric complaint), and the arity before `shift`'s range (`shift -1 extra`
is too many arguments). `-p` lists *all* aliases and `-a` clears *all*,
operands behind them ignored (bash 5.3.20 measured). Pins:
`intercept/fields/tests.rs`,
`tests/exit_status.rs::exit_with_extra_words_is_too_many_arguments`,
`tests/alias.rs::alias_print_flag_lists_all_and_ignores_operands`,
`tests/positional.rs::shift_with_extra_words_is_too_many_arguments`.
