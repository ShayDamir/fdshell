# Variables and state

## Keep execution-context counters in ShellState, not threaded parameters
A limit that must be visible to both the block executors and `$(…)` (the
`nesting` depth cap) should live in `ShellState`: a forked `$(…)` child
inherits the state copy, so the counter propagates for free. Threading a
parameter would have forced it through `substitute_arg` and its many callers.

## Never hold a ForkCell borrow across a recursive call that re-borrows
`nest::deeper` increments the depth, drops the borrow, runs the body (which
borrows the same cell), then re-borrows to decrement. Holding the `RefMut`
across the body would clash with the body's own borrows.

## A RefCell borrow conflict can masquerade as an unrelated domain error
`nest::deeper` bailed with `NestingTooDeep` both when the depth limit was hit
AND when `borrow_mut()` failed (a RefCell still borrowed). `substitute_args`
held a shared `cell.borrow()` across the whole arg loop, so any `$(` command
substitution inside a command arg hit `borrow_mut()`, got a borrow conflict,
and was misreported as "nesting too deep." Fix: scope the borrow to the
narrowest use (only the `$@`/`$*` branches needed `state.positional`). General
rule: when a `borrow_mut()` fallback bails with a domain error, a held borrow
elsewhere surfaces as that unrelated error and is hard to diagnose.

## Scoped `NAME=value cmd` assigns must apply **after** the child's `substitute_args`, and `restore` must save the first-touch values plus the old `state.ifs`
A leading `NAME=value` word on a command is scoped to that command (POSIX
2.9.1): expanded against the shell, applied to the command's execution
environment (exported to external children), never persisted. Three traps, all
pinned by `safe/fdshell/tests/env_assign.rs` and `run_env/tests.rs` (task
#120):

1. **Apply after substitution, in the forked child.** `child_main` calls
`run_env::apply_child` *after* `substitute_args` and `last_arg::send`, before
xtrace/dispatch. Applying earlier would let a scoped `IFS` re-split the
command's *own* words: `IFS=: echo a:b` must print `a:b` (the words were split
with the parent IFS); only the command's execution environment sees `:`. The
parent never applies for forked commands — it expands once
(`run_env::expand`), applies/restore **only** around the parent-side handlers
(functions, intercepts), and passes the expanded `EnvAssigns` to `launch` →
`child_main`.
2. **Expansion must not hold a `RefCell` borrow.** `expand_one` substitutes
each value word with no borrow held — a `$(…)` in a value *forks* (command
substitution runs a child that borrows the same cell; a held `borrow_mut`
would panic). `apply`/`restore`/`apply_child`/`drop_new_exports` are the only
functions that borrow, and only around plain map ops.
3. **`restore` saves the first-touch values, and the old `state.ifs` separately.**
`EnvSave` records, per name, the previous `strings` and `exports` values on
**first touch only** — `FOO=pre; FOO=1 FOO=2 cd /tmp; echo $FOO` must restore
`pre`, not `1`. And `IFS` is special: `set_var` syncs `state.ifs`, and the
split set is a **field** of the state, so the per-name entry restore cannot
reach it — without `old_ifs` a scoped `IFS=:` would leak into the parent
through `state.ifs`. `record` therefore captures `old_ifs: Option<ShortCStr>`
when the name is `IFS`, and `restore` writes it back after the entry loop.
(Since task #388 the entry loop covers the name as well: the shell seeds `IFS`
in `strings` at the default split set at startup — POSIX XCU 2.5.1, bash — so
a scoped `IFS=:` is an ordinary entry shadow; the field still needs its own
slot.)

Parse-side invariants: a statement of *all* assignment words (up to `;`) stays
a bare assignment (`AssignStr` / new `AssignStrs`); a non-assignment word
following the assignments makes it a command with a scoped prefix
(`parse/envassign.rs::has_command_word` drives the detect fall-through,
`prefix_len` + `collect_range` extract the words). `FOO=bar | cat`
(all-assignment pipeline stage) is a clean `expected command` parse error —
accepted divergence from bash's no-op subshell component, documented in the
README's "Shell variables" section.

## The scoped-prefix parse bounds are load-bearing; the `i + 1` lookahead is deleted

`parse/envassign.rs` counts the leading `NAME=value` words with **one** bound,
computed once in `prefix_len`: `stmt_end` is the first `;` (or the token end),
found by `take_while`, and the walk runs
`while i + 1 < stmt_end && assign_word(tokens, i).is_some()`. That single
comparison states both rules — `;` ends the statement, and the statement's
last word is never a prefix word, because a trailing assignment has no command
word to attach to. What it replaces is `assign_at`'s per-word lookahead (`let
next = tokens.get(i + 1)?; if next.0.eq_bytes(b";") { return None; }`), which
restated the same rule at every word; its `i + 1` → `i * 1` mutant was
accepted-equivalent because the re-check hit the token the guard above had
already cleared, and `detect` claims every all-assignment statement before
`parse_command` runs, so no production input reached the `;`-adjacent shape at
all. Deleting the duplicate deleted the family: `+`→`*`, `+`→`-`,
`<`→`<=`/`==`/`>`, `&&`→`||`, the bound's `delete !` and `take_while` →
`skip_while` are **all killed** now, by the two unit pins
`test_env_assign_prefix_len_stops_at_the_semicolon` (the `;` bound) and
`test_env_assign_prefix_len_never_counts_the_last_word` (the one-word-short
bound), measured by hand. Rule: a defensive lookahead whose failing case is
the caller's precondition **and** is computable once belongs in the caller as
one bound, with pins on both sides of it.

The neighbouring `args_from - 1` bound in `finish_command` is **not**
equivalent; see
LESSONS: "`finish_command`'s `spec_at += 1` mutant became killable"

## A save/restore frame must carry `strings`, `exports` and `IFS` together
The `local` frame is the `run_env::EnvSave` shape (see the scoped-assignment
lesson above), and the same three fields are needed for the same reasons:
writing `state.exports` is what makes a `local` visible to children forked
*inside* the call (`export E=env; f(){ local E=loc; env | grep ^E=; }; f` →
`E=loc`, bash parity), and `IFS` needs its old value saved separately because
`set_var` syncs `state.ifs` and the split set is a **field** — the per-name
entry restore cannot reach it, so a `local IFS=:` would leak through the field
without `old_ifs`. (Since task #388 the entry half of the frame covers the
name too: `IFS` is seeded in `strings` at the default split set at startup, so
the seed is what `end_frame` puts back — the field and the entry must agree,
and both are pinned.) The declare form (`local NAME`, no `=`) must leave
`exports` untouched: bash keeps the export attribute global, so
`export E=env; f(){ local E; env | grep ^E=; }` still shows `E=env`. Restore
the recorded `IFS` last, after the entry loop.

**Extension (task #593):** the rule is about **every mirror field**, not just
IFS — any field a setter syncs from a store name must be carried by both
save/restore structures under the same first-touch discipline. The `OPTIND`
counter (`state.optind`, synced by `set_var`/`unset_var`) is the second such
field: `end_frame`'s per-name `restore()` helper writes the stores directly
and never goes through `set_var`, and `EnvSave::restore`'s entry loop only
syncs the field through the setter when an entry existed — the unbound-name
branch removes the entry **without** the setter, and bash reaches exactly that
branch after `unset OPTIND`. Record `old_optind` on the same first touch and
write it back after the entry loop. Pins: `state/frames/tests.rs`
(`a_local_optind_restores_the_counter`,
`first_touch_keeps_the_caller_counter`), `run_env/tests.rs`
(`apply_syncs_optind_and_restore_reverts_it`,
`restore_reverts_the_counter_when_the_name_was_unbound`,
`drop_new_exports_keeps_the_optind_entry_and_the_counter`).

**Extension (task #532):** the **array store** is the third store a `local`
must carry, beside `strings` and `exports`. `state/frames.rs::VarFrame` gained
an `arrays` map recorded on the same first touch and written back by the same
`restore()` helper (now generic over the value type), and
`intercept/local.rs::store` takes the store entry away for **both** forms —
bash's `a=(1 2); f(){ local a; echo "[$a]"; }; f` answers `[]` inside and
`1 2` outside, and `local a=zz` shadows the array with the scalar. Miss it and
the frame restores a name whose array the call has already mutated.

## `local`'s name comes from the raw word; its value from `substitute_arg` with the assignment mask
The name is the raw word up to the first `=` (never substituted, so
`local '$x'=1` shadows the literal name `$x`), and the value goes through
`substitute_arg(value, mask, cache, cell)` + `run_origin::assign_origin`
exactly as `run_dispatch/assign_str.rs::set` does — no IFS splitting, no
globbing, so `local x=*` stores `*` and `local v2=$v` with `v="a b"` keeps the
space. Since task #217 the mask is the **value word's own** quote mask, not
`&[]`: `local` reads `CommandLine::args_mask` by index (never `zip`) and
slices it at the `=` with `parse::envassign::value_mask`, the same offset the
`Assign` of the other two surfaces carries (see
"A value substituted with an empty mask folds quoted escape pairs as unquoted").
`substitute_args` would glob `x=*` into a file list. Rule: any new
assignment-shaped builtin expands its values with the bare-assignment path,
not the command-argument path, and passes the value's own mask. Task #632
extends the rule to the **name** half of `export` (LESSONS: "Every word of an
intercepted command is a substitution surface"): the name runs the same pass on
the word's own mask prefix (`parse::envassign::name_mask`/`name_spans`), so
`export "$n"` names what `n` holds; `local` keeps its raw name.

## The unset-parameter rule is one rule shared by all four arms
POSIX 2.6.2 makes an unset parameter expand to the empty string, and `set -u`
makes it an error. The four parameter arms (`$name`, `${name}`, `${#name}`,
`${!name}`) must agree, so the empty + nounset decision lives in one place:
`resolve_var_name` is the rule for `$name` and `${name}`, the `${#name}` arm
bails on the same `UnboundVariable` and prints `0` otherwise (POSIX 2.7.1: the
length of an unset parameter is 0), and the indirect arm reuses
`UnboundVariable` with the **whole braced body** as the name, which is what
makes the nounset message bash's `!q: unbound variable`. A per-arm literal
fallback is the drift source: the #118 nounset commit added the bail to
`$name` only, and the braced arms silently kept printing literal text. Rule:
put the unset policy in the shared lookup, never in the arm that renders the
value. Deleting `literal_braced` is part of the same rule — dead code with no
coverage is a coverage hole, so remove the literal path once no arm can reach
it.

## A new bail must not steal an accepted literal divergence: guard the degenerate name before dispatching
`${!}` (an empty indirect name) reached `resolve_indirect` because the `!`
dispatch in `brace.rs` ran **before** the `${}` empty-name guard, so the new
`InvalidIndirect` bail turned a pinned rc-0 literal divergence into an rc-1
divergence. Rule: when a task adds a bail, walk the dispatch order for each
degenerate input (an empty name, an empty body), and keep accepted divergences
rc-identical to master. Write the literal guard **once, before** the dispatch,
so every arm shares it (`${}` and `${!}` are the same case), and give every
accepted divergence both a README bullet and a test pin — a divergence in
neither is an undocumented rc change.
The audit that rule asks for is what let task #260 retire half of it: `${!}`
became bash parity (the last background pid, empty with none) at the **same**
rc 0, so the guard split into `${}` (kept literal) and `${!}` (a value), and
the rc-invariance is why the change needed no rc audit — the pin moved with the
behaviour (`tests/unset_expand.rs::empty_indirect_name_is_the_last_bg_pid`).
An rc-identical divergence may still be *retired* by a parity change; the rule
is about the rc, not about the literal.

## The operator scan can manufacture the empty name, so the degenerate guard runs ahead of it
Task #106 moved the `${}`/`${!}` guard ahead of `split_operator` and still
left a nameless message: the scan of `${%x}` returns the empty name (a pattern
operator at index 0), so `param_value` bailed `UnboundVariable { var: "" }` →
`: unbound variable`, which names nothing (STYLE §4.7) and broke master's
`%x: unbound variable`. Rule: a scan that *produces* a name is a new source of
degenerate input — guard an empty scan name before the dispatch and resolve
the whole braced content as the parameter name, so every nounset message
prints a name. Pin the scan result (`scan(c"#x")` is a scan fact, not an
expansion) **and** the expansion (`set -u; printf "[%s]" "${%x#y}"` rc 1,
nounset-off rc 0 empty).

## A namespace-selection predicate must cover every store the delete path owns

`unset NAME` with no options is bash's **variable first, function second**
rule — `bash -c 'help unset'` states it outright — and the predicate that
picks the namespace must consult **exactly** the stores the delete path owns,
no narrower and no wider. `unset_var`'s footprint is the string table, the
export attribute, the inherited `environ` row *and* the single-name `IFS` sync
— but that last one is a **mirror** of the entry, not a store, so it answers
nothing in `state/functions.rs::is_variable`. `IFS` is a variable
**while a store holds it**, and since task #388 the startup seed is what holds
it; the standalone `IFS` clause this predicate carried from task #386 (written
before the seed existed) answered "variable" for a name no store has any more,
and so **kept** a function on the second `unset IFS` that bash removes. The
row where the name lives in the function store only is bash's parity row, not
a caught removal, and the state-dependence is pinned from both sides — seed
present, seed gone.

The same rule at pinning granularity: the priority is only observable from a
name that lives in **two** stores at once, so a single-store pin decides
nothing about it — pin one store each, and measure the row on the clean tree
before naming a killer
(LESSONS: "Verify bash's real output before pinning a test, not the task text").

The half that is easy to get wrong is the frame asymmetry. Variables are
frame-restored — a `local` records its first-touch value
(LESSONS: "A save/restore frame must carry") — while function definitions are
global, so a removal performed inside a call
**outlives the frame that performed it**, and a numeric name is no variable
either: positionals are not one of the stores, so `unset 1` reaches a function
named `1` while `$1` stays.

Pins: `state/tests.rs`
(`a_name_in_both_stores_loses_the_variable_and_keeps_the_function`,
`a_name_only_the_function_store_has_is_removed`,
`the_export_attribute_is_a_variable_so_the_function_stays`,
`the_inherited_environment_is_a_variable_so_the_function_stays`,
`ifs_is_a_variable_so_a_function_named_ifs_stays`,
`once_no_store_holds_ifs_the_function_goes_too`,
`an_unbound_name_leaves_both_stores_alone`) and `tests/unset.rs`
(`a_bare_unset_names_a_variable_first_and_a_function_second`,
`a_function_removal_outlives_the_frame_that_performed_it`,
`a_positional_name_is_not_a_variable_so_the_function_goes`,
`a_function_named_ifs_survives_unset_ifs`,
`a_second_unset_ifs_reaches_the_function_store`), plus
`src/tests/run.rs::unset_reaches_the_function_store_through_the_dispatch_arm`
for the dispatch arm.

## A listing reads the store that owns the value; a sync mirror must not resurrect a name (task #511)

`set`'s variable listing reads `state.strings` then `state.exports` — the
stores that **own** the values — and a name absent from both is not listed, as
bash lists only bound names (measured 5.3.9: `unset IFS; set` prints no `IFS=`
row). `state.ifs` is the **split-set field**, kept in sync by `set_var`
(`state/setters/vars.rs`) so field splitting keeps the default set after
`unset IFS`; it is one mechanism's state, not a store entry, and must not feed
a name-answering surface (listing, expansion, child environment) on its own.
Cross-ref LESSONS: "Scoped `NAME=value cmd` assigns must apply" and
LESSONS: "A save/restore frame must carry `strings`, `exports` and `IFS` together".

Before task #388's startup seed, `IFS` had no store entry, so
`set_list/vars.rs` had an injection: push the name when no store lists it and
print it from the field. The seed made that injection reachable **only** at
the unbound state — where it answered the other way than bash — while the
startup row stayed the accepted formatting divergence (bash `IFS=$' \t\n'`,
fdshell the raw bytes). Deleting the injection and the value special-case
gives bash's answer on both rows: while the name is bound, `set_var`, the
prefix restore and the local frame keep stores and field identical, and
`unset_var` removes the name from **every** store, so nothing is left to list.

Pins: `tests/set_cmd.rs::set_lists_ifs_exactly_once` (bound → once, unbound →
zero) with the file's exact-output rows (sorted order, exports, dedup); the
field's own meaning after `unset IFS` stays pinned by
`tests/unset.rs::unset_ifs_restores_the_default_split_set` and
`tests/ifs_startup.rs::unset_ifs_still_unbinds_the_name` — splitting still
uses the default, only the **name** is gone.

## `$RANDOM` answers a draw only while the name is registered (task #651)

The name is a **dynamic** one, and the registration is data on the state, not
a latch: the shell starts with it on, `unset RANDOM` turns it off, and
re-assigning does **not** turn it back on (measured:
`RANDOM=7; unset RANDOM; RANDOM=7; echo $RANDOM` prints `7`, and `set -u`
reports the read before that). While the flag is on, the parameter gate claims
the name and every reference is a draw, so `set -u` has nothing to report;
once it is off, the name is an ordinary variable and the store answers
instead.

`unset RANDOM` does **not** reseed *visibly*, which is the part a task text
can get wrong: bash's detach callback does reseed its generator, and nothing
observes it — the observable is the name stopping being special. A quotation
from bash's source is not a measurement; pin what the shell prints (and name
the mode when the rc is part of the row, per
"Bash's `-c` mode exits 127 on an unbound-variable expansion error; script mode exits 1").

Pins: `src/random/tests.rs::deregister_stops_the_gate_claiming_the_name`,
`src/state/tests.rs::only_a_random_unset_ends_the_registration`,
`src/substitute/resolve/param_name/tests.rs::the_gate_claims_the_name_only_while_registered`,
`tests/random.rs::unset_random_stops_being_special`,
`tests/random.rs::set_u_bails_after_unset_random_and_the_modes_keep_their_rc`.

## Only a seeded generator has pinnable numbers (task #651)

A row about a random source pins **properties** — the range, the format,
"two runs of this differ" — and never a value, because the seed is the only
state a test controls. The value pins seed first (`RANDOM=5` seeds; fdshell's
own numbers are then stable across runs and processes), and a cross-process
determinism row is the strongest form of the rule: the same seeded script, run
twice, byte for byte. A determinism row and a randomness row must not be
merged into one test: the first asserts equality and would pass for a
generator that never advances, the second asserts difference and is luck on a
single draw — pin a **tuple** of draws, so the collision odds are the product,
and leave the single-draw coincidences to properties
(LESSONS: "A mutant "caught" by a flaky test is a false kill — re-run the gate honestly after fixing the test").

Pins: `src/random/tests.rs::seeded_determinism_pins_the_sequence`,
`src/random/tests.rs::range_over_a_fixed_seed`,
`src/random/tests.rs::the_entropy_path_is_fresh_each_call`,
`tests/random.rs::a_seeded_run_is_byte_identical_across_two_runs`,
`tests/random.rs::the_range_holds_over_two_hundred_draws`.

## Every arm of a gate-claimed name answers the parameter layer (task #659)

The gate in `src/substitute/resolve/param_name.rs` answers the plain-name
reference paths — bare `$name`, `${name}`, the colon and pattern families —
because those go through the shared lookup, and since task #659 it answers
**every** arm: `resolve.rs::var_value`, the one lookup arithmetic, the `${#…}`
length arm, the indirect arm, tilde/`cd`/`HOME`, the prompt readers and
`history` meet, consults the gate first. `${#RANDOM}` measures the drawn
number and `$((RANDOM))` is the draw. The two rows the lookup cannot reach —
the `set` listing and `export NAME` — read the **record** the draw leaves
behind, which is what bash shows there
(LESSONS: "A rendered value has no borrowable home, so the record is the observable").
The assignment form `export RANDOM=value` is the same shape one step earlier
(task #790): the setter seeds from the operand, then the export door draws and
the row records the draw, not the operand — `declare -x` keeps the operand, so
the draw lives in the `export` door only.

The divergence this entry used to record was the shape of the two lookups, not
drift: the shared one returns owned values because a rendered value has no
home to borrow from, and `var_value`'s borrow is exactly what kept the store
arms answering the store. Task #651 left those arms on the store deliberately
and pinned them; task #659 moved them, and the measurement moved them too
(bash 5.3.20). The shape lesson survives for the next name added to the gate:
audit **which** arms read which layer, because an arm that reaches a name
through the store still answers the store, and the pin moves with the arm. A
rendered special name (`PIPESTATUS`, task #652) is the standing case: the
store holds nothing for it, so its store-reading arms answer `0`.

Consequence: every arm answers the draw, so its tests pin the draw on all of
them; the README says which number is whose (bash's come from its own
generator). Cross-reference the mechanism entries:
LESSONS: "Special parameters render values, so the shared lookup returns owned `ShortCStr`s"
and
LESSONS: "The nounset rule is operator-family-dependent, the indirect rule is not".

The length arm was the one arm that answered without consulting the identifier
predicate, so a name the program would reject (`${# }`, `${#a b}`, `${#x:-y}`)
reached the store as a plain name; task #706 closed that: the arm now runs the
identifier predicate before the store, so a name that is neither a parameter
name nor an identifier bails `{name}: invalid variable name` at rc 1 (bash's
rc, its own wording) and the store row is **plain identifiers** plus `RANDOM`
(which answers the draw through `var_value`, task #659). An **array shape**
still answers before the guard (`${#a b[@]}` is `0` rc 0 where bash bails),
and the wording divergence is documented in the README's bullet. Rows are
documented once (README *Parameter expansion*) and pinned twice.

Pins:
`src/substitute/resolve/param_name/tests.rs::dollar_and_braced_reference_answer_the_seeded_draw`,
`tests/random.rs::the_length_arm_answers_the_length_of_the_draw`,
`tests/random.rs::arithmetics_bare_name_answers_the_draw`,
`tests/random.rs::the_indirect_arm_answers_the_draw`,
`tests/random.rs::the_set_listing_answers_the_recorded_draw`,
`tests/random.rs::an_explicit_export_exports_the_draw`,
`tests/random.rs::an_export_assignment_draws_after_seeding`,
`src/exports/store/tests.rs::export_assignment_draws_for_a_claimed_name`,
`tests/unset_expand.rs::an_invalid_length_name_bails_where_bash_rejects_it`,
`tests/unset_expand.rs::an_invalid_length_name_bails_under_nounset`,
`tests/unset_expand.rs::special_parameter_lengths_answer_the_parameter`,
`src/substitute/tests.rs::the_length_arm_rejects_a_name_that_is_not_an_identifier`,
`src/substitute/tests.rs::the_length_arm_answers_the_drawn_length`.

## A rendered value has no borrowable home, so the record is the observable (task #659)

A draw is computed under a shared borrow of the state, so it cannot be written
into the `strings` map (that sits behind `&mut`) and `Cell<ShortCStr>::borrow()`
needs `Copy` (verified on the pinned toolchain). The observable is therefore a
**record**: one `RefCell<ShortCStr>` field beside the seed, written by every
reference (`RefCell::borrow_mut` takes `&self`), empty before the first draw — a
draw always renders at least one byte, so empty is the sentinel.

The record is what the readers that cannot reach a lookup show, and it is the
right value because bash updates the variable on each reference and `set` shows
that value without drawing (measured: two reads leave the last draw listed, and
a third `set` repeats it). `export NAME` is itself a reference, so it draws and
exports the draw (measured: the sequence advances past it). A forked child
inherits the record, which is bash's measured subshell row — the fork rule
reseeds the generator and leaves the record alone.

The record is **not** a second source of truth for the name: the strings row keeps
the assigned bytes, the parameter layer answers every lookup, and the record is
read only where the gate claims the name and a draw exists. Exotic store readers
that bypass all three (`state/frames.rs`'s `local` save, `run_env/apply/save.rs`,
`child/explain.rs`) keep answering the stored bytes.

Pins: `src/random/tests.rs::a_draw_records_its_value`,
`tests/random.rs::the_set_listing_answers_the_recorded_draw`,
`tests/random.rs::an_explicit_export_exports_the_draw`.

## bash regenerates `PIPESTATUS` after every command; a write is unobservable, not an error (task #652)

The array is rebuilt after **every** command, not only after a pipeline: every
status write in the shell — the pipeline reap, the single-command writers, the
`wait` arms, the async-job writers — funnels through the two doors in
`src/state/setters.rs` (`record_status` clears the prefix,
`record_pipeline_statuses` splits it and keeps the last element as
`last_status`). A write to the name is therefore invisible: `PIPESTATUS=x`,
`=(a b)`, `[0]=9`, `+=(7)` and `unset` land nowhere, **silently at rc 0**. The
store's writers drop the name; its readers answer it.

The name is *not* bash-readonly — `readonly -p` does not list it; explicitly
running `readonly PIPESTATUS` does turn a later assignment into a
`readonly variable` report (fdshell has no `readonly` builtin, so that half
stays unmeasurable). The task text called the assignment an error; the
measurement says rc 0 and silence, and the pins follow the measurement
(LESSONS: "Verify bash's real output before pinning a test, not the task text").

The same door shape carries a derived **name**: `SHELLOPTS`/`BASHOPTS` render the
option bitfield, so their refresh hangs off `ShellState::set_option` — the one
door that writes an option bit — and not off the four sites that happen to change
one (`src/shellnames.rs`, task #772). A stored copy refreshed at each site drifts
the moment a fifth site appears, which is why the refresh is one call, not five.

Pins: `tests/pipestatus.rs::writes_land_nowhere_silently_at_rc_0`,
`tests/pipestatus.rs::unset_takes_nothing_away`,
`src/state/shell_arrays/pipestatus/tests.rs::the_single_status_door_empties_the_prefix`,
`src/state/shell_arrays/pipestatus/tests.rs::the_readers_answer_the_name_and_the_writers_drop_it`,
`tests/shellnames.rs::set_o_posix_appends_to_shell_opts`,
`src/shellnames/tests.rs::a_toggle_refreshes_both_names_at_the_one_door`.

## A special array name is answered by the store layer, so the read arms come free (task #652)

Every array read already funnels through two functions in
`src/state/shell_arrays.rs` (`elements_of`, `holds_str_array`), so a new
special name needs exactly one arm each — and the braced arms, the `${#…[@]}`,
`[idx]` and colon-family arms then agree for free, including the two join
rules
(LESSONS: "`$@` has two join rules, selected by the trigger byte's quote bit")
and `set -u`, which sees the name as always set while an unresolved `[idx]`
still bails. The rules live in the submodule
`src/state/shell_arrays/pipestatus.rs` (the `random.rs` shape), which renders
each status through `exit_code()`.

What the store cannot answer is what gets touched: the owned element
(`src/substitute/array_fields.rs::element_value` routes through `elements_of`
and `get`, never indexing) and the **bare name**, which needs an owned arm
because the shared lookup returns owned values
(LESSONS: "Special parameters render values, so the shared lookup returns owned `ShortCStr`s").
Everything else that reads the store keeps answering the store, and the store
holds nothing for a name that is only rendered — `${#PIPESTATUS}`,
`$((PIPESTATUS))`, the indirect arm, the `set` listing, `export NAME` — so
those are its divergences
(LESSONS: "Every arm of a gate-claimed name answers the parameter layer").

Pins:
`src/state/shell_arrays/pipestatus/tests.rs::a_pipeline_renders_every_stage_in_order`,
`src/state/shell_arrays/pipestatus/tests.rs::a_signal_death_renders_as_128_plus_n`,
`src/substitute/array_fields/tests.rs::the_special_name_reads_through_the_same_arms`,
`tests/pipestatus.rs::the_two_join_rules_hold_for_the_special_name`,
`tests/pipestatus.rs::the_name_is_not_exported`,
`tests/pipestatus.rs::pinned_as_measured`.

## `local` shadows a special name in bash (task #652)

Bash's special arrays are ordinary array variables with a generator attached,
so a function's `local PIPESTATUS=q` wins and
`f(){ local PIPESTATUS=q; echo "$PIPESTATUS"; }; f` prints `q`. Here the name
is answered by the store layer's array arm, which is not scope-aware — `local`
writes the scalar table, and `export NAME`/the `set` listing read that same
table — so the local changes nothing for the name. Pin the divergence rather
than teaching `local` about special names: the shadowing rule belongs to
`local`, the name belongs to the store.

Pins: `tests/pipestatus.rs::pinned_as_measured`.

## A maintained exported name writes both stores (task #656)

`COLUMNS`/`LINES`, `PWD` and `SHLVL` are the same mechanism: the shell
maintains a name and exports it, so it lives in **both** stores that own
visible names — a row in the variable store and a row in the export table,
written the way the `export` builtin writes one — and the existing
child-environment path ships it through the per-name filter, with no new path
and no second table (the shape `safe/fdshell/src/winsize.rs` documents: one
fact, one owner). The **syscall stays out of the decision half**: the rule is
a function that takes the answer as data, so every row of the measured table
is pinnable in-process, and only the two call sites are allowed to run the
syscall.

The split behind `PWD` is three consumers and three sources, one writer each,
and it must stay that way: the printed path is `getcwd`
(LESSONS: "The cwd's printable path is `getcwd`, not its `Origin`"), the
prompt's `\w` is provenance
(LESSONS: "The prompt's directory display is provenance; the printed one is `getcwd`"),
and the *variable* is `getcwd` at write time — the seed at startup and the
refresh after every `cd`. They can only part on a path reached through a
symlink hop, and `cd`'s `O_NOFOLLOW` open refuses one, so fdshell never takes
such a hop and the two agree everywhere else; bash keeps the logical value it
was handed, which is the pinned divergence.

bash's measured asymmetry is the reason the refresh writes **both** rows and
not just the value: `unset PWD` takes the name and its export attribute, and
the next `cd` revalues it without re-exporting it (measured — the child row
stays gone), while a name the row never set is already bound to `getcwd` by
bash's own startup seed and ships normally. fdshell's rule has no such
asymmetry, so the `unset`-then-`cd` child row is a pinned divergence and every
other row of the table is byte-identical.

`OLDPWD` is the same mechanism at a third name (task #666): its value is the
previous cwd's **printed** path, captured by `cd` **before** the move and written
to both rows on every successful move (XCU `cd` requires the set once `PWD` is
set). It has **no startup seed** — bash measures the name unset at a clean
startup, and blanks an inherited row there (2026-12-16) — a failed move writes
nothing, the `unset`-then-`cd` child row is the same asymmetry, and `cd -` keeps
reading the `%OLDCWD` fd variable, never the name.

Pins: `safe/fdshell/src/envvars/tests.rs`
(`the_seed_writes_both_names_to_both_stores`,
`refresh_oldpwd_writes_both_rows`, `a_missing_old_path_writes_nothing`,
`the_seed_leaves_oldpwd_unset`,
`unset_pwd_then_the_refresh_writes_both_rows_again`,
`unset_oldpwd_then_the_move_writes_both_rows_again`,
`insert_cwd_seeds_both_names`), `safe/fdshell/src/cd/tests.rs`
(`a_successful_move_writes_oldpwd_to_both_stores`) and
`safe/fdshell/tests/envvars.rs`
(`unset_pwd_leaves_nothing_and_a_cd_brings_it_back`,
`oldpwd_is_the_previous_cwd_of_every_successful_move`,
`export_pwd_of_a_name_with_no_row_ships_the_seeds_answer`,
`a_provenance_only_move_writes_the_printed_path_too`,
`an_inherited_logical_path_is_a_pinned_divergence`).

## `SHLVL`'s increment is a startup rule, not a per-fork rule (task #656)

The shell parses the row it **inherited** and takes `parsed + 1`, at startup
only; nothing else ever moves the number. That is the same rule `FDSHELL_PID`
and `FDSHELL_SOCKET` express for the child: the child shell is what
increments, so a `$( … )` child — a fork that copies the state without an
`exec` — answers the parent's number unchanged (measured in both shells), and
only a nested shell process adds one.

The parse is **strict base-10 decimal over the whole value**, and
`parse_base0_int` / `parse_base0_uint` are the wrong helpers here: bash's
`010` measures **11** (decimal, not octal) while its `0x10`, `3abc` and empty
rows all answer `0 + 1`. A value bash reads and fdshell does not is a pinned
divergence rather than a bug to chase — `INT_MAX` (bash 0, fdshell
2147483648), the negative rows, and the `+` / whitespace-padded rows —
matching the `PROMPT_DIRTRIM`'s ellipsis has two thresholds precedent, which
already refuses surrounding whitespace.

The nested shell is **parity**, not a divergence: under the recipe this
entry's pty row uses — an interactive bash under a pty, a **single-quoted**
child script, `SHLVL=5` — bash answers `6`, `6`, `7`: its own number, the
`$( … )` fork's unchanged copy, and one more for the nested shell, exactly
what fdshell pins. A shell with no inherited row gives `1`, then `2` for the
shell it starts — the same in both shells, and it settles the point on its
own: if bash handed a child the row it had inherited, the nested shell would
answer `1` there. Re-measure with the recipe named here, because the shape is
what decides the answer: a double-quoted child script has its `${SHLVL}`
expanded by the *outer* shell before the child runs, and a run taken through a
capture does not behave like a direct child — both said `6 / 6 / 6` here once,
and that artifact is what had made this row look like a divergence.

Pins: `safe/fdshell/src/envvars/tests.rs`
(`the_level_is_the_parsed_number_plus_one`, `a_negative_row_answers_one`,
`whitespace_and_a_plus_sign_answer_one`,
`the_int_max_row_answers_the_next_number`) and the pty row
`safe/fdshell/tests/envvars.rs::a_nested_shell_adds_one_and_a_command_substitution_does_not`
(LESSONS: "A pty golden row pins only what the row itself caused").

## A name rule has two layers: the parse keywords judge the word as written, the runtime builtins judge the operand (task #166)

Measured on bash 5.3.20 on this host. One rule — `[A-Za-z_][A-Za-z0-9_]*`,
ASCII-only, non-empty, never a leading digit — but **two layers**, and they
read different arguments. The parse-level keyword judges the word
**as written**, quotes and backslash included (`for "xy"`, `for x\y`), because
that is what bash names in its report. The runtime builtin judges the
**expanded** operand: `export "v"` is fine, `export "$n"` with `n=x-y` is the
error — and it judges the **name** part of a `NAME=value` word while the
message names the **whole** word. fdshell hands its builtins the word as
written, so that last row prints `$n` here where bash prints `x-y` (the
expansion divergence is older than this rule, which measures identical). The
rule sits once, in `safe/fdshell/src/ident.rs`, with the message and its
writer next to it; the surfaces' exemptions are each surface's own fact and
never this file's.

The definer's set is **wider** than the identifier set, measured and not
inferred: bash defines `x-y()`, `1abc()`, `x*y()`, `f[g]()`, `f/g()`, `f~g()`,
`.fg()`, `..()` and a backtick name, and refuses only a name carrying an
expansion (`a$b()`, `$F()`, `function $F`) or an empty one. So the definer
predicate is not the identifier predicate; merging them would move rows bash
runs. `unset` stays out — it validates nothing
(LESSONS: "A parse-level keyword inherits an operand grammar").

Each surface keeps its exemptions: `export`'s option words and `%`-fd names,
`read`'s `$name` strip (the name that would be *written* is the one judged, so
`read $MYVAR` assigns and a bare `$` does not), `local`'s empty / `%` /
leading-`-` house report (task #699 keeps `LocalBadName` for those names),
`for`'s fd-array spelling and the control-operator words of its name slot,
which are the tokenizer-shape family with an answer pinned elsewhere. One
measured fact about the builtins: bash applies every valid operand and
**stops assigning at the first rejected one** — `export zz x-y` ships `zz`,
`read v x-y` fills `v`, `read x-y v` fills nothing — and it prints one line
per rejected `export` operand but only the first for `read`; `local` follows
`export`'s apply-everything shape in both operand orders and names the
assignment form whole (task #699). Parse-level
reports are the parse-error family (house rc 1, nothing runs) where bash
prints its identifier line and keeps going; runtime lines are bash's message
with `$0` as given and no `line N:` field, and they move the status without
stopping the script.

Pins: `safe/fdshell/src/ident/tests.rs`
(`the_plain_rule_accepts_the_identifier_set`,
`the_plain_rule_rejects_the_measured_set`,
`the_definer_rule_is_wider_than_the_name_rule`,
`a_non_ascii_name_is_rejected_and_echoed_verbatim`,
`the_message_keeps_bashs_shape_without_the_line_field`,
`the_print_reaches_the_redirected_stderr`),
`safe/fdshell/src/parse/for_block/tests.rs`
(`the_name_slot_judges_the_word_as_written`),
`safe/fdshell/src/parse/function_block/tests.rs`
(`the_definer_rule_reports_only_the_expansion_byte`),
`safe/fdshell/src/intercept/read/tests.rs`
(`the_first_rejected_target_is_the_one_bash_reports`),
`safe/fdshell/tests/envvars.rs`
(`a_rejected_export_name_prints_bashs_line_and_moves_the_status`),
`safe/fdshell/tests/read.rs`
(`a_rejected_target_prints_the_line_and_stops_the_assignments`),
`safe/fdshell/tests/loops.rs`
(`the_for_variable_name_is_judged_before_the_loop_runs`),
`safe/fdshell/src/intercept/local/tests.rs`
(`an_invalid_name_is_rejected_without_a_shadow_and_moves_the_status`,
`the_rejection_and_the_valid_operand_hold_in_both_orders`,
`the_assignment_form_is_judged_as_a_whole_word`),
`safe/fdshell/tests/local.rs`
(`a_rejected_local_name_prints_bashs_line_and_moves_the_status`,
`the_consumed_words_include_the_rejected_operand`).

## A shell string array's subscript rules are four measurements, and every read goes through the store (task #532)

Task #422 left the shapes below open; each is one measured bash 5.3.20 rule,
and the reusable half is that **all four fall out of the store's own element
order** — no arm invents index arithmetic of its own.

1. **A scalar is index 0, and an element write materializes it.**
   `a=hello; a[1]=x` answers `hello x`, so the first element write copies the
   scalar into the store and retires it from `strings`
   (`state/shell_arrays/entry.rs::set_str_element`), and the bridge in
   `elements_of` then only serves names with no store entry. Reading it the
   other way round — keeping the scalar and skipping index 0 — is what made
   `a=hello; a[0]=x; unset "a[0]"` leave the name bound.
2. **A negative subscript counts elements, not the highest index.**
   `a=(1); a[3]=x` answers `${!a[@]}` = `0 3`, `${#a[@]}` = `2` and
   `${a[-1]}` = `x`, so `-n` resolves against the element **list's** length
   (`substitute/array_fields.rs::element_value`) — a sparse store still lands on
   its last element. A mere scalar has no elements to count and answers nothing
   (bash `a: bad array subscript` at rc 0).
3. **`[@]`/`[*]` slice the element list; `[idx]` slices bytes.**
   `a=(1 2 3); ${a[@]:1:1}` is `2` while `a=(b c); ${a[1]:1:1}` is empty — two
   shapes, one range rule (`substitute/array_fields/op/slice.rs::apply`, on
   `param_op/substring.rs::byte_range`).
4. **`${#name[@]}` and `${#name[idx]}` demand a real array.** bash bails for a
   mere scalar and answers `0` for an out-of-range element of a real array
   (`substitute/array_fields/length.rs::len`); the expansion arm bails for both.

The operator gate is **one** `if` in `substitute/param_op.rs::apply_param_op`
routing an array-shaped name to `substitute/array_fields/op.rs::apply`, which
returns `false` for the families it does not own — refactoring the five existing
arm families (they read the parameter layer **by name**) would have been the
largest change in the repo for a residual. The word-carrying arms reuse the
scalar arms' `arm_value` policy verbatim, so the spelling bit (`:-` vs `-`)
comes free: `a=()` answers `z` to `${a[@]-z}` and nothing to `${a[@]+z}`, while
`a=("")` answers nothing to `-z` and `z` to `+z`. `:=`/`=` is the gate's only
**writer** and takes the shape's *slot*
(`substitute/array_fields/op/assign.rs::arm`): `${a[5]:=z}` writes element 5,
and `${a[@]:=z}` on an empty list writes the whole list — where bash refuses to
write a list shape whose join is empty (`a[@]: bad array subscript`, rc 1, no
write).

Pins: `safe/fdshell/tests/arrays.rs`
(`a_negative_subscript_counts_elements`, `the_operator_arms_read_the_shape`,
`the_assign_arm_writes_the_shapes_slot`,
`a_negative_subscript_takes_the_operator_arms`,
`the_reports_name_the_whole_subscript`, `the_length_arm_demands_a_real_array`,
`the_indirect_shape_answers_the_indices`, `local_scopes_the_array_store`,
`unset_one_element_leaves_the_array`, `scalar_append_concatenates`,
`pinned_as_measured`), and at helper level
`safe/fdshell/src/parse/array_ref/tests.rs`,
`safe/fdshell/src/state/shell_arrays/entry/tests.rs`,
`safe/fdshell/src/substitute/array_fields/op/tests.rs`,
`safe/fdshell/src/substitute/array_fields/length/tests.rs`.

## An assignment updates the exported row of a carried name (task #594)

bash keeps **one** variable with the export attribute, so an assignment reaches
the child with its current value: `export FOO=one; FOO=bar; env` answers
`FOO=bar`, and an inherited row carries the attribute the same way. fdshell
splits the attribute across two stores — an `exports` entry and the inherited
`environ` row, which `state/ctor/seeds.rs` documents as the carrier of "the
parent exported this name" — so the assignment side has to push into `exports`
explicitly, and it did not: `set_var` wrote `strings` only, leaving the child's
row stale (a bare `export FOO` snapshot empty, an `export FOO=one` value frozen)
while `unset_var` already reached **every** store (task #290's pins).

The sync lives at the **door** — `state/setters/vars.rs::set_var`, where the
per-name syncs already are (LESSONS: "A maintained exported name writes both
stores"): `sync_exported_row` writes the new value into `exports` when either
carrier holds the name, so every assignment path inherits it — a plain
assignment, `read`, `for`, `:=`, `_`, the getopts name operand and `OPTARG` —
while a name that carries nothing stays out of the child environment (the #589
pins). The **env filter is not consulted**: `exec/environ.rs::export_entry`
applies it downstream to both stores, so the child-visible result is identical.
`get_environ` already prefers `exports` over `environ`, and every save/restore
structure carries the `exports` half (LESSONS: "A save/restore frame must carry"),
so **no new mirror field is needed**. The one documented bypass is getopts'
`write_counter` (`intercept/getopts/vars.rs`, whose counter write skips
`set_var` for task #590's cursor reason): it calls the helper itself with the
row it builds.

The `export` listing follows the same store: a carried name's row is its current
value (bash `declare -x FOO="bar"`, fdshell `export FOO=bar` — the row format is
decided, not open: XCU 2.14's `-p` format, task #769). `run_env/shell_local.rs::was_visible`
keeps its own filter check: its question is "was it visible to the child", not
"does it carry the attribute", so the two predicates must not merge.

The attribute-only half (task #768): bash distinguishes **exported, unset**
from **exported, empty** (`export FOO` → `declare -x FOO`, no child row;
`export EMPTY=""` → a row), and an empty value collides, so the row's value is
optional — `exports` holds `Option<ImportedStr>`, `None` **is** the attribute.
Every key-based door rides unchanged (sync promotion, `unset_var`,
`is_variable`, `@a`, declare — `contains_key` still answers), and the
save/restore frames carry the optional row as-is; only the value readers handle
`None`: `get_environ` ships no row, `list_exports` renders `export NAME` (no
`=`), `set` skips the name.

Pins: `safe/fdshell/src/state/tests.rs`
(`an_assignment_updates_the_exported_row`,
`an_assignment_updates_an_inherited_row`,
`an_assignment_to_a_name_carrying_nothing_exports_no_row`,
`an_assignment_and_then_an_unset_leaves_no_store_holding_the_name`,
`an_assignment_promotes_an_attribute_only_row`),
`safe/fdshell/src/intercept/getopts/vars/tests.rs`
(`an_exported_optind_row_follows_the_counter_into_the_exports`,
`an_unexported_optind_stays_out_of_the_exports`), `safe/fdshell/tests/envvars.rs`
(`an_assignment_to_an_exported_name_reaches_the_child`,
`an_assignment_to_an_inherited_name_reaches_the_child`,
`an_assignment_to_a_plain_name_exports_no_row`,
`the_export_listing_shows_the_assigned_value`,
`a_bare_export_of_an_unset_name_ships_no_child_row` and its listing/unset/
declare siblings), `safe/fdshell/tests/set_cmd.rs`
(`set_does_not_list_an_attribute_only_name`),
`safe/fdshell/src/exports/store/tests.rs` (the store's own forms) and the two
epic rows of
`safe/fdshell/tests/getopts.rs::an_exported_getopts_name_reaches_the_child_with_the_scans_value`.

## The export attribute has two carriers, and the listing reads both (task #769)

An inherited environment row carries the export attribute (XCU 2.5.3: a
variable initialized from the environment is marked for export immediately),
so `export` with no operands lists it — the listing was the one surface left
reading only the `exports` store, which #594's assignment sync pushes into
but startup never seeds. `safe/fdshell/src/exports/store.rs::list_exports`
therefore reads both carriers: `exports` wins over an `environ` row of the
same name (the current value after an assignment), a repeated `environ` name
keeps its first row, rows are sorted by name bytes, and the `envfilter` is
deliberately not consulted — the listing answers "does the name carry the
attribute", not "what does a child get" (`exec/environ.rs::get_environ`
applies the filter downstream). The row stays `export NAME=value` /
`export NAME`: XCU 2.14's `-p` format, not bash's `declare -x NAME="value"`
(that row lives on `declare -p`).

Pins: `safe/fdshell/src/exports/store/tests.rs`
(`list_exports_shows_an_inherited_name`, `list_exports_prefers_the_exports_value`,
`list_exports_is_sorted_and_deduped`), `safe/fdshell/tests/envvars.rs`
(`the_export_listing_shows_an_inherited_name`,
`the_export_listing_shows_the_assigned_inherited_value`,
`the_export_listing_drops_an_unset_inherited_name`,
`the_export_listing_is_sorted`) and `safe/fdshell/src/tests/run.rs::export_list_writes_entries`
(membership, not exact bytes, since the listing now reads the carriers).

## An attribute is a store and the write doors are the gate; each reporting surface keeps its own wording and status (task #732)

`declare`/`readonly`/`typeset` land as intercepts on the `export` surface's
word pass, and the `-r` attribute is **one store** (`ShellState.readonly`,
`state/readonly.rs`) consulted by **every write door**: `set_var`, the three
array writers (`set_str_array`, `append_str_array`, `set_str_element`) and
`unset`'s operand path. Each door answers `false` and the surface that owns the
call prints bash's line and keeps bash's status. That split is the reusable
half — an attribute is not a rule inside one builtin, and a door that reports
nothing silently swallows the violation.

Two orderings are load-bearing. The gate runs **first**, before the
`PIPESTATUS` anti-sync, because `state/shell_arrays/pipestatus.rs` promises that
a marked `PIPESTATUS` makes a write report; a gate placed after that arm drops
it. And inside a declaration the **value write precedes the mark**, or
`declare -r x=1` refuses its own mark.

The wording is per surface, measured and **not normalised**: a plain assignment,
`export`, `let`, `(( … ))`, `for`, `read`, a prefix assignment and `getopts`'
name write answer the bare `<prog>: <name>: readonly variable`, `local`,
`declare` and `typeset` carry their own label, `unset` carries a different tail
(`cannot unset: readonly variable`), `getopts` answers status **2**, and
`${x:=z}` is silent. The internal writers (`CMD_DURATION`, `winsize`, the
envvars seed, `_`, the report channel) ignore the bool, because bash's own
internal writes are silent.

The attribute is **global, never frame-scoped**: `readonly` inside a function
outlives the call and `local x=2` over a readonly name fails leaving the outer
value visible, so `state/frames.rs` carries no readonly entry.

Pins: `safe/fdshell/tests/declare.rs` (the enforcement battery, the wording
matrix, the `PIPESTATUS` ordering, the array writers and the `set`-listing
rows), the two flipped pins in
`safe/fdshell/tests/arrays.rs::pinned_as_measured` (`declare -a a` → `2`,
`declare -p a` → the array line), `safe/fdshell/tests/read.rs::the_a_option_refuses_a_readonly_array`
for `read -a`'s array door, and `safe/fdshell/tests/help.rs` for the three
names in the shell-command list.

## A name the parameter layer claims is a variable for `unset`'s Auto rule even when no store holds it (task #789)

`unset`'s no-option rule asks one question — does the **variable** side answer
this name? — and two places own an answer to it: the four stores `unset_var`
deletes from (`strings`, `str_arrays`, `exports`, `environ`) and the parameter
layer's claim (`safe/fdshell/src/substitute/resolve/param_name.rs::random_claimed`,
the registered `RANDOM`). `safe/fdshell/src/state/functions.rs::is_variable`
consulted only the first, so a name the second claims and **no store holds** fell
through to the function branch, where `unset_function` is a silent no-op: on a
fresh shell `unset RANDOM` ended nothing, and the name kept drawing a number,
`set -u` never bailed and `export RANDOM` still drew (bash measures `[]`,
`RANDOM: unbound variable` and no child row). The claim is now the predicate's
fifth arm, so the Auto door reaches `unset_var`'s deregistration — and bash's
precedence agrees: a function named `RANDOM` **survives** the unset (measured
`[]` then `F`), which is the variable-first rule, not the function branch.

The **fresh-shell** row is the only observable that separates the two owners.
Every earlier pin of the path went through `unset_var` **directly** or through an
**assigned** name — `RANDOM=7; unset RANDOM` puts a `strings` row there first, so
the store half answers and the gap is invisible. That is why #651 and #659 left
it green: on every name either owner had measured, the two agreed. A predicate
with two owners needs a row where they disagree.

The `IFS` distinction survives the added arm and is worth keeping straight: the
`ifs` field is a mirror of an entry, not a claim, and the gate does not answer
`IFS` — so `IFS` stays "a variable *while a store holds it*" (#386/#512 rows
unchanged), while `RANDOM` is claimed whether or not a store holds it.

Pins: `safe/fdshell/src/state/tests.rs::a_fresh_shell_unset_name_ends_the_registration`
(the direct row, and the kill for the new `||`→`&&` mutant),
`safe/fdshell/src/state/tests.rs::the_function_namespace_leaves_the_registration_alone`
(the claim does not leak into `-f`, which bash measures as still drawing),
`safe/fdshell/src/state/tests.rs::a_function_named_random_survives_the_auto_unset`
(the changed edge),
`safe/fdshell/tests/random.rs::unset_random_ends_the_registration_on_a_fresh_shell`,
`safe/fdshell/tests/random.rs::set_u_bails_after_unset_random_and_the_modes_keep_their_rc`
(the fresh-shell half of both modes) and
`safe/fdshell/tests/random.rs::unset_random_leaves_no_export_row`, beside the
existing `safe/fdshell/src/random/tests.rs::deregister_stops_the_gate_claiming_the_name`.

## The declaration surfaces claim a `NAME=(…)` operand with the statement arm's own word predicates (task #800)

`declare`, `typeset`, `readonly`, `export` and `local` each walked their words
one operand at a time, so a glued `m=(1 2)` reached them as three words and the
builtin answered `2` and `)` as identifiers. The claim now lives in **one**
place — `safe/fdshell/src/array_operand.rs::walk` — and it is the statement
arm's rule, not a second spelling of it: the two word-level predicates
(`opens`, `closes`) have a single owner in
`safe/fdshell/src/parse/array_literal/words.rs`, and the token-level arm
(`Token::open_word`, `safe/fdshell/src/parse/array_literal.rs::absorb`) and the
operand-level walk read the same signals off the same borrowed `WordRef`.

The reusable half is the **mask gate on the region's end**. A text-only `)` test
ended the region at a quoted `")"`, which is word *data*: bash measures
`a=(1 ")")` as two elements. `closes` is therefore the `)` bytes **plus** the
unquoted mask bit — the same discriminator `Token::open_word` already reads for
its `(`. Two spellings of one rule drift, and the statement arm's row is the
proof: the gate flipped `a=(1 ")")` from a `")" not found` report to two
elements, which is the measurement and not a regression.

Three refusals keep the claim honest, each measured. A name ending in `+` does
**not** open one (`declare -a a+=(7)` keeps today's words: the scalar `+=`
operator landed in #776, the region-append claim stays deferred) — the
predicate still answers the append flag, the claim does not take it. A region with **no** closing `)` word in the list is not
claimed either: bash's row is a parse-time syntax error at rc 2 and these
surfaces run after parsing succeeded, so raising one from a builtin handler
would add a new abort-channel report, the opposite of what #771 and #809 do to
that channel. And the words *behind* a closed region are ordinary operands
again, so the leak stays for them while the array is still assigned.

The write door is `set_str_array` and **never** `set_var`, so the region implies
the array with or without `-a`; the value lands first and the marks second (the
#732 ordering), and the array door's refusal prints the **bare** line on every
surface — the door decides, not the surface, which is why `declare -a x=(2)`
over a readonly `x` answers ``sh: x: readonly variable`` where its scalar door
answers the labelled one.

Pins: `safe/fdshell/tests/declare.rs::a_glued_array_region_is_one_operand` (the
five surfaces, two regions of one call, the listing, the empty region, the
quoted element, the IFS split, `$_`, the report word and the words behind the
region), `safe/fdshell/tests/local.rs::a_glued_array_region_is_one_operand` (the
frame row and the bare-listing divergence),
`safe/fdshell/tests/envvars.rs::an_export_region_is_one_operand_and_ships_no_child_row`,
`safe/fdshell/tests/arrays.rs::a_local_region_is_the_statement_arms_own`,
`safe/fdshell/src/array_operand/tests.rs` (the claim, the two refusals, the
quoted `)`, the absolute-index mask invariant) and
`safe/fdshell/src/parse/array_literal/tests.rs::a_quoted_close_paren_is_an_element_not_the_end`.

## An array write retires the scalar in all three carriers; the empty store is a real store (task #792)

`a=5; a=()` answered `[5] [5] [1]` where bash answers `[] [] [0]`: the store
took the name but the scalar survived in `strings`, and the read bridge
(`elements_of` / `var_value`) answered it at index 0. The fix is on the one
write door, not on the reads: `safe/fdshell/src/state/shell_arrays.rs::set_str_array`
retires the scalar before clearing the store — `strings` removed, the
inherited `environ` row dropped, and an `exports` row demoted to `None`
(attribute-only, task #768) — for **every** write, empty or not, after the
readonly/`PIPESTATUS` guards. A non-empty write shadowed the scalar for reads
but left it in the carriers, which is why `a=5; a=(1 2); unset "a[0]"` and an
exported array's child row were wrong too. Keeping the empty store entry is
what makes `${#a[@]}` answer `0` and `set -u` exempt the length arm, while
`+`/`:-` see the name as unset. `VarFrame` (`safe/fdshell/src/state/frames.rs`)
now carries the `environ` half of each shadowed name as well, so `local FOO=()`
over an inherited `FOO` restores it on return — the frame's shadow/restore
pair lives in `safe/fdshell/src/state/frames/restore.rs`.

Pins: `safe/fdshell/tests/arrays.rs::an_empty_array_replaces_the_scalar`,
`safe/fdshell/src/state/shell_arrays/tests.rs` (empty/non-empty over a scalar
and an `environ` row, the export demotion, the readonly guard) and
`safe/fdshell/src/state/frames/tests.rs` (the `environ` restore).

## A fd scope saves by dup, first touch only, and records at the setter (task #46)

`%name` bindings are lexical: `safe/fdshell/src/state/fd_scopes.rs`
holds a stack of scopes, each a first-touch map from name to the saved
scalar and array rows. The setters (`state/arrays.rs`) record the touch
*before* mutating, so the save sees the pre-block binding; callers never
record. A saved descriptor cannot move — the in-scope binding needs its
own fd while the outer one is still readable — so the save `dup`s
(`LocalFd::try_clone`) and a dup failure propagates before any mutation
rather than falling back to `None`, which would silently close the
outer descriptor at exit. Restoring writes both stores from one saved
entry, so a scalar-over-array (or reverse) first touch restores the
other store too. `%CWD`/`%?` are exempt (shell-maintained, set through
other doors), and with no scope on the stack recording is a no-op, so
top-level bindings stay global. `unset %name` records before removing:
inside a scope the outer binding returns at the block's end, while a
named-job detachment stays global.

Pins: `safe/fdshell/src/state/fd_scopes/tests.rs` (dup identity via
`(dev, ino)`, nested unwind, cross-store restore),
`safe/fdshell/tests/fd_scope.rs` (group/if/loop/for/case/function,
`local %name`, `unset` restore, `%CWD`) and
`safe/fdshell/src/intercept/local/tests.rs` (`local %name=%src`).
