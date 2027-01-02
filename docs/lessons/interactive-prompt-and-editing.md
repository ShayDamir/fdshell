# Interactive prompt and editing

## EOF is sticky on a pipe and an event on a terminal: an "ignore it" policy needs the interactivity gate, not only its option bit

The REPL's EOF policy was the option bit alone: `ignoreeof` on ⇒ print
``use `exit' to leave`` and read again. `read(2)` on a pipe at EOF returns 0
**forever**, so the loop livelocked — `printf 'set -i\n' | fdshell` printed
4,607,705 hint lines in 2 s and was killed by the timeout (rc 124), same for
`set -o ignoreeof`, both on `master`. A terminal hides the bug: there EOF is
an **event**, so the shell prints exactly one hint and blocks in `read`, which
is what the old pty-adjacent tests saw and pinned as "stays alive". **Rule:**
an option that means "ignore this EOF" is the conjunction of its bit **and**
"this loop is interactive" wherever the input can reach a permanent end — bash
shapes it identically (a non-interactive shell exits at EOF:
`echo 'set -o ignoreeof' | bash` → rc 0, and `echo 'set -i' | bash` is
`set: -i: invalid option` rc 2, so a bash script never reaches the policy).
Pin the whole 2 × 2 matrix in-process on the cached state (`repl/tests.rs`:
`ignoreeof` × `interactive`, with the `true`/`false` pair at equal option
values killing the `&&`→`|`, `&=`→`|=` and `== 0`→`!= 0` mutants), because the
tty arm of a *syscall-time* branch is unkillable from the safe crates (see the
`script`-wrapper lesson above) — caching the answer is what makes the cell
reachable at all. Then pin the end-to-end rows: exit code, hint **count**
(pipe mid-continuation emits one hint per EOF read — the continuation read
that breaks, then the next primary read, so two), and aliveness.

## The cwd's printable path is `getcwd`, not its `Origin` (task #378)

**A print of "the current directory" goes through `sys::env::getcwd()`, the same mechanism `child/simple.rs::handle_pwd` uses**
— never through the cwd's stored `Origin`. `Origin` is *provenance*: the
startup cwd carries `Origin::Shell` (no path at all,
`state/setters.rs::insert_cwd`), a hop typed `cd sub` records
`Origin::File("sub")` (relative, as typed), a hop typed `cd ~` records
`Origin::EnvVar(HOME)` (a name). None of those is a printable path and there
is no logical-path store to fall back on, so `getcwd` is the shell's single
source for the cwd's path — one fact, one lookup, one source
(LESSONS: "A second table for one fact").

`cd -` is where the print shows up: POSIX XCU 4.57 makes the `-` form write
the new directory to stdout, and bash prints its own `PWD` value. fdshell
prints what its `pwd` prints — the physical path — so the two are
byte-identical wherever both shells can move; `cd`'s `O_NOFOLLOW` open means
fdshell never takes a symlink hop, and bash's logical value can only part
company on a chain that has one. The gate is per-form (the expanded-field `-`,
and only after a **successful** move) and lives in `intercept/cd.rs`, the
form's owner — not in `cd.rs`, whose doc is a pure-move contract — and the
print runs **before** `set_last_exit(0)`, so a write failure never reports
success.

Pins: `tests/cd_expand.rs::cd_dash_prints_the_new_directory` (plain form,
double bounce, `$( … )` capture, strict row),
`tests/cd_expand.rs::cd_dash_fires_on_the_expanded_field` (every route to the
field, exact bytes; the path-form row stays silent),
`tests/cd_expand.rs::cd_dash_print_goes_where_the_redirect_goes` (the line
follows the redirect, into the cwd *at redirect time*),
`tests/cd_expand.rs::cd_dash_prints_the_physical_path` (the named divergence),
`tests/cd_expand.rs::cd_dash_prints_only_after_a_successful_move`, and
`tests/cd_expand.rs::cd_dash_write_failure_is_reported` (kills the two
`write_all` arms; bash continues after its rc-1 error, fdshell aborts — the
task #179 family).

## A list form promised as re-inputtable is parsed by the parser it prints into (task #584)

A list form that must re-input as itself (POSIX's `eval "$(trap)"` round trip)
has its format, its quoting and its condition spelling as **one** contract
with the parser: the `--` end-of-options marker, the `'\''` single-quote style
and the `SIG`-prefixed name spelling each exist so the printed line parses
back. So the quoting rule has one owner —
`safe/fdshell/src/intercept/quoting.rs`, shared with the `alias` definition
printer — and the signal-name table has one owner for both directions:
`safe/fdshell/src/intercept/signalfd_cmd/signals.rs` derives the parser and
the printer from a single `[(name, sig)]` const table. A byte-identical
private duplicate of either is what drifts: a printer that quotes differently,
or a name its own parser cannot read back, breaks the round trip on inputs
nobody tests. The table answers `None` for numbers it has no row for (glibc
keeps 32 and 33 for itself on Linux), and the printer's fallback there is the
decimal spelling — which is also what bash prints.

Pins: `safe/fdshell/tests/trap.rs::the_list_form_re_inputs` (a quote inside
the action, and the line re-inputs through `eval`),
`parse_signal`/`signal_name` rows in
`safe/fdshell/src/intercept/signalfd_cmd/tests.rs`
(`every_name_spells_back_the_same_way` agrees in both directions,
`all_signal_names_resolve` keeps the parser's), the expansion rows in
`safe/fdshell/tests/trap.rs` — operands go through the shared substitution
pipeline, so a `$name` value becomes the action and a quoted `*` stays itself.

## The value provider answers per escape, and a pty pin computes its expectation (task #617)

The provider seam (decision D3) stays lazy on purpose: `value()` is asked one
placeholder at a time, so a prompt naming no value escape pays no syscall, and
each escape has exactly **one** data source — a `sys` wrapper or a
`ShellState` read, never both. That is what keeps
LESSONS: "Never hold a ForkCell borrow across a recursive call that re-borrows"
true inside the provider: the syscall arms never borrow, the borrow arms never
syscall. Nothing is cached where bash caches (the username, the hostname,
`ttyname` per fd): the prompt path is interactive-only, so a wrapper call per
prompt is cheap and a hostname change shows on the next prompt.

A source that fails answers `None` — decision D2's "no value", drawn as the
placeholder's own text. bash answers differently in the two places where that
choice shows (measured): off a terminal, where it prints `tty` for `\l`, and
in `\s \v \V`, where it prints its own identity (`bash-5.3$ `). Both are
#623's wording; the pins record fdshell's answer, never bash's.

A pty pin for a **machine-dependent** value computes its expectation from the
same wrappers the provider calls — the test process and the child share the
uid, the hostname and the password database — and hardcodes only the rules.
Where even the wrappers cannot answer (the pts number differs per run), pin
the **shape**: a non-empty run of ASCII digits inside the prompt's brackets,
which the echoed input cannot produce. Blank lines are counted by neither `\!`
nor `\#` (measured), so the counter moves once per non-blank input the REPL
executes and the prompt draws the number the **next** command will get — `1`
for the first one.

Pins: `safe/fdshell/src/repl/prompt/value/shell/tests.rs` (the
wrapper-computed answers — `\u`, `\h`/`\H`, `\$`, the off-terminal `None`,
`\s` through its setter, `\v`/`\V`, `\j`, the two counters), and the pty rows
`safe/fdshell/tests/repl.rs::the_identity_escapes_answer_their_wrappers`,
`safe/fdshell/tests/repl.rs::the_tty_escape_draws_the_last_component_of_its_path`,
`safe/fdshell/tests/repl.rs::the_command_counter_counts_commands_and_no_blank_line`,
`safe/fdshell/tests/repl.rs::the_job_escape_counts_the_task_map`.

## The clock escapes pin fdshell's own answer because bash's is machine-dependent (task #618)

bash's five clock formats are what bash *does*, not what the PROMPTING table
says (measured against bash 5.3.9): `\d` is `%a %b %e` with no time tail (the
manual shows `+%a %b %e %H:%M:%S %Z %Y`), `\@` is `%I:%M %p` **with** the
space (the manual says `%I:%M%p`), and `\t`/`\T` swap spellings against their
manual lines — `\t` prints the 24-hour `%H:%M:%S`, `\T` the 12-hour
`%I:%M:%S`.

bash formats these through glibc `strftime` after `localtime`, so the
machine's timezone rides into every answer (on this box `TZ=UTC` bash differs
from the box's own by the local offset, and `\d` can shift a whole day near
midnight), and the locale rides in through `%p` (uppercase in `C`, lowercase
under this box's `en_GB.UTF-8`). A `no_std` shell reaches neither tzdata nor
locale tables, so fdshell formats in **UTC** at the **C locale** —
byte-identical to what bash prints under `TZ=UTC LC_ALL=C`, and fdshell's own
answer by definition. The consequence for tests is
LESSONS: "A test that measures wall-clock under load cannot pin the number",
applied to the value itself: exact bytes are pinnable only where the clock is
injected — the unit rows pin exact strings through the provider's `fn()` clock
field, and the end-to-end row pins shapes only, the posture
LESSONS: "The value provider answers per escape, and a pty pin computes its expectation"
already set for the machine's uid and hostname.

Pins: `safe/fdshell/src/repl/prompt/value/clock/tests.rs` (the
injected-instant table, UTC + C spelled),
`safe/fdshell/src/repl/prompt/value/clock/civil/tests.rs` (the weekday anchor,
the era and leap boundaries, 2038), and the pty row
`safe/fdshell/tests/repl.rs::the_clock_escapes_draw_their_shapes_on_a_terminal`.

## The prompt's directory display is provenance; the printed one is `getcwd` (task #619)

The prompt's working-directory display reads the `%CWD` fd's stored
`Trace::origin` — what `cd.rs::move_cwd` recorded — and never re-resolves a
filesystem path (epic #197's rule; epic #200's TOCTOU argument is why a
re-resolution is refused). This is the mirror of LESSONS: "The cwd's printable
path is `getcwd`, not its `Origin`": that rule covers the **printed** path
(`pwd`, the `cd -` echo); the prompt is a decorator input, and the `Origin`
**is** its source.

The consequence of D-619-2 is the visible half: an origin that names no path —
the startup `open(".")` (`Origin::Shell`, `state/setters.rs::insert_cwd`),
`Captured`, `Read`, `Stdin`, `CommandOutput`, `CliArgument`, and `EnvVar` for
any name but `HOME` — is not a printable path either, so the provider answers
`None` and decision D2 draws the escape's own text (`\w` draws `\w` on the
first prompt of a session). bash draws its logical `$PWD` there; a `getcwd`
fallback for those cases would buy parity at one syscall per prompt and is
what the rule refuses. The divergence is recorded for #623.

The display rules measured off bash 5.3.9 and pinned as fdshell's own answer:
the `~` abbreviation applies when the path **is** `$HOME` or starts with
`$HOME/`, through the shell's own `var_value` lookup (the same one `$HOME` and
`~` use, LESSONS #282). A shell with no `HOME` has no abbreviation, and there
fdshell **agrees** with bash: `unset HOME` clears the startup `environ`
snapshot as well as the string table (LESSONS: "A parse-level keyword inherits
an operand grammar"), so the lookup answers `None` and both shells draw the
plain path and basename — measured byte-identical (`[/home/damir/rust][rust]`
on both sides); a relative origin displays as typed (D-619-3); separators
collapse before anything is counted or drawn (D-619-7); and no dirstack means
the `+`/`-` prefix never appears (D-619-8). The provider makes **no** syscall
— every source is a `ShellState` read
(`fd_var`, `var_value`) — so the invariant of LESSONS: "The value provider
answers per escape, and a pty pin computes its expectation" holds trivially
for its three state reads; say so in the module doc, do not re-litigate them.

Pins: `safe/fdshell/src/repl/prompt/value/cwd/tests.rs`
(`a_path_origin_draws_the_origin_itself`,
`a_relative_origin_draws_what_was_typed`, `the_home_prefix_becomes_a_tilde`,
`an_absent_home_drops_the_abbreviation`,
`an_env_var_origin_answers_only_home`,
`an_origin_without_a_path_answers_no_value`,
`no_dirstack_means_no_plus_or_minus_prefix`) and the pty rows
`safe/fdshell/tests/repl.rs::the_working_directory_escape_draws_the_provenance`,
`safe/fdshell/tests/repl.rs::an_origin_without_a_path_draws_the_escape_text`,
`safe/fdshell/tests/repl.rs::the_home_hop_draws_a_tilde`,
`safe/fdshell/tests/repl.rs::unset_home_drops_the_abbreviation`, plus the
D2-through- `resolve` row `safe/fdshell/src/repl/prompt/tests.rs`.

## `PROMPT_DIRTRIM`'s ellipsis has two thresholds (task #619)

Measured against bash 5.3.9: the **plain** branch replaces the leading
components when `components > n` and keeps the last `n` (11-component path:
`n=1 → .../8`, `n=10 → .../opencode/pdt/1/…`, `n=11` and `n=0` draw the full
path; the one-component-drop boundary **does** trim — 2 components at `n=1 →
.../opencode`). The **`~` branch** shows the ellipsis only when the components
after `~` exceed `n + 1` — at least two components must be droppable (rest 5:
trims at `n=1..3`, not at `n=4`; rest 3: does not trim at `n=2`, does at
`n=1`). Those two boundary rows are the proof that one unified rule cannot
reproduce bash, so both branches are pinned; a "simplify to one rule" refactor
changes behaviour. `$HOME` itself and `/` are never trimmed.

The value's parse is strict ASCII decimal with an optional `+`, the whole
value (`0`/`abc`/`1e3`/`-1`/overflow → no trim; `+2` and `010` trim — bash's
`010` is decimal, so fdshell agrees *by construction*, and `parse_base0_int`
with its base detection is not the right helper here). bash tolerates
surrounding whitespace and fdshell does not: pinned divergence, fdshell
answers no trim.

Pins: `safe/fdshell/src/repl/prompt/value/cwd/tests.rs`
(`dirtrim_keeps_the_last_n_components`,
`dirtrim_after_a_tilde_needs_two_components_to_drop`,
`the_dirtrim_value_is_strictly_decimal`,
`separators_are_collapsed_before_the_ellipsis_is_counted`) and the pty row
`safe/fdshell/tests/repl.rs::dirtrim_ellipsis_replaces_the_leading_components`.

## A prompt expansion acts only on the decoder's bytes, never on a provider's answer (task #620)

Bash's PROMPTING order is **decode, then expand**, and fdshell's prompt
pipeline follows it; the half that is fdshell's own is **which bytes the
expansion stage may act on**, and it splits the bytes into two classes. A byte
the decoder produced mechanically — three-octal `\044`, the fdshell-only hex
`\x24`, the `\\` pair — is part of the literal run and **is** scanned, so
`\044v ` expands. A byte a value **provider** answered with is pasted
**verbatim and never scanned**: providers run after the decoder, their answers
are data, and scanning them would re-trigger every value escape whose answer
holds a `$` or a `~` (the pins whose answers contain them —
`the_home_hop_draws_a_tilde`, the identity rows — are the guard). The
decoder's own escape is not a trigger either: `\$v ` draws `$v `, which is
exactly the row the two classes are read from.

Because the stage is a byte loop over a run, the run has
**no quote spans and no mask bits** — quote characters are literal data and
they do not protect (`"$v" ` draws `"V" `) — so the mask the engine is entered
with is the surface's grammar, and it is **not** uniformly unquoted: `\`
before `` $ ` " ' \ `` is a quote operator (its own byte goes), before
anything else it survives (`\qX ` draws `\qX `). A name arm must never span a
backslash that is not a quote operator, because a backslash is not a name
byte. This is the second escape/expansion grammar in the tree, after
LESSONS: "The two escape decoders have different grammars, and the record keeps the boundary (task #616)";
they are not interchangeable and neither is the word grammar's.

The join mode is the surface's own data, and the measured prompt row (`IFS=,`,
two positionals, `[${*}|${@}] ` → `[a,b|a b] `) is the `` `$@`
``-space-joins-`$*`-takes-the-`IFS`-byte one — `Join::Pattern`, whose existing
rows say so; `Join::Message` (both space-join) is wrong on a non-empty `IFS`,
and an empty `IFS` separates them too (`$*` concatenates).

Pins: `safe/fdshell/src/repl/prompt/render/expand/tests.rs`
(`the_backslash_quotes_only_the_special_set`,
`quote_characters_are_data_and_do_not_protect`,
`the_positional_join_reproduces_the_measured_row`,
`no_tilde_no_globbing_no_splitting_no_separators`,
`a_nul_splits_the_run_and_is_pasted`),
`safe/fdshell/src/repl/prompt/render/tests.rs::a_provider_answer_is_data_and_never_a_trigger`,
`safe/fdshell/src/repl/prompt/tests.rs::a_decoded_dollar_is_a_live_trigger`,
`safe/fdshell/src/repl/prompt/tests.rs::the_dollars_escape_answer_is_not_a_trigger`,
and the pty rows
`safe/fdshell/tests/repl.rs::a_hex_decoded_dollar_expands_in_a_prompt`,
`safe/fdshell/tests/repl.rs::the_prompt_positional_join_is_the_measured_one`.

## `PS0` is displayed, not executed, and its drawer answers are measured per stream (task #622)

bash's `NEWS` entry for 5.1 says `PS0` is *executed*; `man bash`
("expanded … and displayed by interactive shells after reading a command and before the command is executed"),
bash's own `eval.c` `reader_loop` (`decode_prompt_string` then
`fprintf(stderr, "%s", ps0_string)`) and the measured behavior all say
**displayed**: `PS0='echo FROMPS0'` prints the text `echo FROMPS0`, and a
`PS0='echo L >> /tmp/f'` never creates the file. `PS0` is the only one of the
four prompt variables that is not a prompt, and the exit-status pin is what
keeps `NEWS`'s wording from being read as a command — a real execution would
fail it, and the row is the required one.

Its drawer policy is three points the pipeline already had, measured per
stream against bash 5.3.9, and no new mechanism: the tty gate is `PS1`/`PS2`'s
— nothing off a terminal, and bash forced interactive over a pipe *does* show
it, so the gate is interactivity (bash additionally wants **stderr** a tty:
redirecting bash's stderr silences its prompts and `PS0` alike — not
implemented here, fdshell's whole gate is the cached `interactive` flag). The
`promptvars` shopt gates the expansion as it gates the two prompts and `PS4`.
The marker policy is `PS1`/`PS2`'s `Markers::Bytes`, and it is a policy about
the **record**, which is why it cannot cover the toggling arm: a toggling
`\[…\]` is consumed as a split, so fdshell writes the region's bytes
(`A\[B\]C` → `ABC`) where bash's raw display prints `A\001B\002C`, while a
stray marker keeps its readline byte in both (`a\]b` → `a\002b`). There is
**no default string** — unset and set-empty both answer nothing, so the
default `PS0` is a no-op — and the drawer writes to stderr with
**no trailing newline**. The display runs **before** the command counter
moves: bash's own comment in `reader_loop` says so and the measured `\#`
numbers agree — the display shows the number of the command it accompanies,
and a blank line gets neither a display nor a count.

Three orders are fdshell's own because its stages run at execution time, and
the pins record fdshell's answer: the display precedes a **parse-error**
report (bash shows no display for a line it cannot parse), and precedes the
**verbose echo** (bash echoes at read time, so its echo comes first — the rule
already in `safe/fdshell/src/verbose.rs`). And a `$( … )` inside `PS0` leaves
the *substitution's* status in `$?`: that is the expansion stage's rule,
shared with `PS1`/`PS2` — one fork per use — where bash keeps the command's
own status.

Pins: `safe/fdshell/src/repl/prompt/ps0/tests.rs`
(`a_set_value_is_used_verbatim`, `unset_and_set_empty_answer_nothing`,
`the_shopt_gates_the_expansion`, `a_stray_marker_keeps_its_readline_byte`,
`a_toggling_marker_contributes_no_bytes`, `off_a_terminal_answers_nothing`),
and the pty rows
`safe/fdshell/tests/repl.rs::ps0_shows_between_the_read_line_and_the_command`,
`safe/fdshell/tests/repl.rs::promptvars_off_shows_ps0_unexpanded`,
`safe/fdshell/tests/repl.rs::ps0_unset_and_set_empty_show_nothing`,
`safe/fdshell/tests/repl.rs::the_exit_status_survives_ps0`,
`safe/fdshell/tests/repl.rs::a_command_substitution_in_ps0_runs_per_use`,
`safe/fdshell/tests/repl.rs::ps0_shows_once_for_a_whole_construct`,
`safe/fdshell/tests/repl.rs::ps0_shows_the_number_of_the_command_it_accompanies`,
`safe/fdshell/tests/repl.rs::a_stray_marker_keeps_its_readline_byte_in_ps0`,
`safe/fdshell/tests/repl.rs::a_toggling_marker_contributes_no_bytes_in_ps0`,
`safe/fdshell/tests/repl.rs::ps0_is_displayed_on_the_stream_bash_uses`,
`safe/fdshell/tests/repl.rs::no_ps0_off_a_terminal`,
`safe/fdshell/tests/repl.rs::ps0_shows_before_what_the_command_itself_prints`,
`safe/fdshell/tests/repl.rs::ps0_shows_before_a_parse_error_is_reported`,
`safe/fdshell/tests/repl.rs::ps0_shows_before_the_verbose_echo`, and
`safe/fdshell/tests/repl.rs::an_inherited_env_value_reaches_ps0`.

Cross-reference (do not merge):
LESSONS: "The two escape decoders have different grammars, and the record keeps the boundary (task #616)"
(the marker byte is the drawer's answer — `PS0` is the drawer that shows the
record's bytes raw) and
LESSONS: "Test tty-gated behavior from safe-crate integration tests via `script`"
(the pty rows above; their counts include the display for the row's own
`exit`, and never a display for the read whose value was still empty).

## The editor hardcodes its byte primitives because the crate has no terminfo, so bash is the layout oracle (task #642)

`no_std` means no terminfo, so the primitives are **hardcoded**: `\x08`,
`\x1b[C`, `\x1b[A`/`\x1b[B`, `\r`, `\x1b[K` — each one the byte bash emits on
this host, and each one every ANSI terminal understands, `TERM=dumb` and the
Linux console included.
**Insert-char and delete-char are deliberately absent** — the pair a dumb
terminal may lack — so there is one algorithm for every edit (move to the
first changed column, reprint the tail, erase what the tail left, move to the
cursor), and it has no cost optimizer: a single column is the same shape as a
hundred. The **clear** joined the set in task #645 — `\x1b[H\x1b[2J` is this
box's terminfo `clear` and both primitives are ANSI-standard, so a dumb
terminal understands them exactly as it understands the five — and Ctrl+`L` is
the first key the map bound on a byte value. That is why the golden rows pin
**fdshell's** stream and bash 5.3.9 on a real pty is the *layout* oracle only
— where the cursor lands and where the line wraps. Where the two streams
differ it is bash's `ESC[1@` or its `\r`-optimizer, never a disagreement about
the screen.

Two layout facts are measured, not inferred, and both are load-bearing for the
row count. The last column of a row is the **pending wrap**: at exactly the
screen width the cursor is already on the row below, which is why a movement
from there *begins* with a row move; model it as the same row and every
wrapped edit is off by one row. A terminal that answers `0` columns — a fresh
pty's `TIOCGWINSZ`,
LESSONS: "A pty's termios baseline is host state, so pins are deltas against a snapshot"
— lays out at **80**, so a zero size is never a zero-width layout.

And no primitive is a **bell**: bash's default `bell-style` is `none`
(`bind -v` on this box, with `prefer-visible-bell on`), so the no-op answer —
a completion with no candidates — adds no byte, and the editor emits none
there (task #647).

The buffer stores the decoder's **key-units**, not raw bytes, so no fourth
copy of the UTF-8 rule exists: the cursor is a unit index, and the display
width is the prompt width module's own per-unit answer, which is how the two
layers provably agree about a column (a unit holding the ESC byte is
zero-width, and a yanked codepoint comes back as one unit). The kill ring's
capacity is what this box answers — **ten** slots, where the readline manual
documents 64 and bash's own `bind -v` prints no `kill-ring-max` line — so the
row pins the cap, not the number; consecutive kills accumulate into one slot
newest-first (typing between them does not end the chain, a cursor movement
does).

Pins:
`safe/fdshell/src/repl/line/editor/tests.rs::the_move_keys_emit_only_the_movement`,
`safe/fdshell/src/repl/line/editor/tests.rs::a_changed_prompt_width_repaints_the_whole_line`,
`safe/fdshell/src/repl/line/editor/tests.rs::a_zero_size_terminal_is_the_measured_eighty_columns`,
`safe/fdshell/src/repl/line/editor/tests.rs::the_row_boundary_at_exactly_the_screen_width_is_the_pending_wrap_measured`,
`safe/fdshell/src/repl/line/editor/tests.rs::one_column_under_the_boundary_the_cursor_is_still_on_the_first_row`,
`safe/fdshell/src/repl/line/editor/tests.rs::word_rubout_on_a_three_row_line_walks_the_row_it_emptied`,
`safe/fdshell/src/repl/line/editor/tests.rs::the_erase_walks_the_row_the_old_display_filled_measured`,
`safe/fdshell/src/repl/line/editor/tests.rs::typing_after_a_move_at_the_end_of_the_line_appends`,
`safe/fdshell/src/repl/line/editor/tests.rs::the_codepoint_the_decoder_hands_over_is_the_unit_the_cursor_uses`,
`safe/fdshell/src/repl/line/editor/tests.rs::a_zero_width_esc_unit_is_the_agreement_between_the_two_layers`,
`safe/fdshell/src/repl/line/editor/tests.rs::the_ring_holds_the_measured_ten_slots_and_drops_the_oldest`,
`safe/fdshell/src/repl/line/editor/tests.rs::consecutive_kills_accumulate_newest_first_measured`,
`safe/fdshell/src/repl/line/editor/tests.rs::a_movement_between_kills_starts_a_new_slot_measured`,
`safe/fdshell/src/repl/line/editor/tests.rs::ctrl_l_clears_and_repaints_the_line`,
`safe/fdshell/src/repl/line/editor/tests.rs::ctrl_l_with_the_cursor_mid_line_repaints_and_returns_to_it`.

## A prompt session owns raw mode, the echo and the poll — every exit restores (task #643)

On a terminal the REPL's read is a **session**, and the session holds raw mode
for the length of one prompt: `VMIN=1`/`VTIME=0`, no
`ISIG`/`ICANON`/`IXON`/`ECHO`, and `OPOST`/`ONLCR`/`IEXTEN` deliberately
untouched — `Ctrl+V` stays the driver's `VLNEXT` quote (the editor's
primitives are measured bytes,
LESSONS: "The editor hardcodes its byte primitives because the crate has no terminfo, so bash is the layout oracle (task #642)").
Three consequences, each pinned:

- **The echo is the shell's.** Raw mode switches the kernel's off, so every
keystroke the
  editor acts on is what the terminal sees, and the accept's newline is the
session's own
  byte, rendered as CRLF by `ONLCR`.
- **Every exit restores before the answer is handed on** — the accept, the
EOF, the degraded
  path, the error. The mode the shell found is the mode a child sees, and it
is the mode the
  `ignoreeof` hint is printed in.
- **`Ctrl+D` is a key, not an EOF.** `ICANON` off means the kernel no longer
*generates* an
  EOF from it; the byte is ordinary data, and the map binds it for the
**empty** line alone —
  the editor decides the emptiness, the session decides the EOF. A key the map
leaves unbound
  does nothing, and a line with text on it stays the caller's.
- **A bound key can end a prompt from the `finish()` moment** (task #645): the
arms #643 left
  waiting at the poll and at the end of input now have their owner, and a key
decided at its own
  push is the one that reaches them. The interrupt's caret and newline are the
session's own bytes,
  written while raw mode still owns the screen, and the policy runs **after**
the restore.

Two harness facts follow, and both bit during this task: closing the harness's
stdin delivers a driver EOF only while the pty is canonical (a raw reader is
never woken by the close), and `script` forwards a write only when it has
bytes to forward — so a row that means EOF feeds the `Ctrl+D` byte, and every
pty harness that writes input paces the write at the first prompt it sees land
(the event, never a sleep). Pins:
`safe/fdshell/src/repl/line/session/tests.rs::raw_mode_is_entered_at_prompt_start_and_restored_on_accept`,
`safe/fdshell/src/repl/line/session/tests.rs::the_accept_newline_is_the_sessions`,
`safe/fdshell/src/repl/line/session/tests.rs::the_restore_happens_on_every_exit`,
`safe/fdshell/src/repl/line/session/tests.rs::ctrl_d_on_an_empty_line_is_the_sessions_eof`,
`safe/fdshell/src/repl/line/session/tests.rs::ctrl_d_on_a_line_with_text_is_still_a_noop`,
`safe/fdshell/src/repl/line/editor/tests.rs::ctrl_d_on_an_empty_line_is_the_callers_eof`,
`safe/fdshell/src/repl/line/session/tests.rs::ctrl_c_ends_the_prompt_when_the_policy_answers_struck`,
`safe/fdshell/src/repl/line/session/tests.rs::a_bound_key_after_a_pending_lead_ends_the_prompt`,
`safe/fdshell/tests/repl.rs::the_echo_is_the_editors_on_a_tty`,
`safe/fdshell/tests/repl.rs::termios_is_the_baseline_after_a_line_that_runs_a_child`,
`safe/fdshell/tests/repl.rs::termios_is_the_baseline_when_the_session_execs`,
`safe/fdshell/tests/repl.rs::the_snapshot_is_the_baseline_after_a_ctrl_c_strike`,
`safe/fdshell/tests/repl.rs::an_edited_line_runs_the_edited_text`,
`safe/fdshell/tests/ignoreeof.rs::eof_on_terminal_keeps_shell_alive`.

## The prompt session feeds the decoder one byte at a time, so the putback stays bytes (task #643)

The session hands the key decoder **one push per byte**, and what the decoder
has not decided at a yield point goes back to the shared buffer. That is the
join rule of task #630 (rule two) read literally: the putback is measured in
*bytes*, so it must be the decoder's own pending bytes and never a key's
payload — a key is a decision, and a decision cannot be re-input. The pending
state is therefore the only place raw bytes survive, and it is what makes a
sequence split across two reads complete
(LESSONS: "A chunked reader that can stop mid-chunk needs a putback buffer, keyed by source identity (task #609)").
Two measured consequences, both pinned: a well-formed sequence that arrives
**inside one read** is decided by that read — a named spelling as its key, an
unnamed one as its own bytes, one key per byte — and a run that reaches the
end of a feed decides nothing until the poll answers
(LESSONS: "The two escape decoders have different grammars, and the record keeps the boundary (task #616)").

What the two layers promise each other, pinned: a run the grammar completes
**inside one feed** is that feed's key; a run that reaches the end of the feed
decides nothing and stays pending until the poll says nothing more is ready —
and then only a run of nothing but the `ESC` has an answer, so `finish()`
decides the lone `ESC` and the rest goes back
(`safe/fdshell/src/repl/line/session/tests.rs::a_lone_escape_is_decided_when_the_poll_says_nothing_is_ready`);
a sequence split across feeds **completes on the next feed**, which is why the
session keeps feeding rather than answering
(`safe/fdshell/src/repl/line/session/tests.rs::an_unterminated_escape_waits_for_the_next_read`);
and a run cut short by a byte the grammar does not accept is decided as
**unknown** — its own bytes, one key per byte — which is the boundary the two
decoders agreed on
(LESSONS: "The two escape decoders have different grammars, and the record keeps the boundary (task #616)").
The editor's buffer stores the decoder's key-units, so the putback is the only
place raw bytes survive; nothing rests in the reader or the decoder at a yield
point
(`safe/fdshell/src/repl/line/session/tests.rs::nothing_rests_in_the_reader_or_the_decoder_at_a_yield_point`).

## The history list has one owner, and its readers take data (task #644)

The list lives in one `ShellState` field and only
`safe/fdshell/src/history.rs` and its `safe/fdshell/src/history/persist.rs`
touch it; every other reader reaches it through that module and takes
**data, not a borrow** — the editor walks a snapshot `Vec`, the prompt's `\!`
reads the length, and the append path's boundary is a **count** of the entries
the startup read put in, moved by the same trim that bounds the list, because
a borrow cannot outlive a record. That is the general recipe
(LESSONS: "Test tty-gated behavior from safe-crate integration tests via `script`")
applied to a new subsystem: the state is data a unit test reaches in-process,
so the policy rows need no tty and no filesystem
(`safe/fdshell/src/history/tests.rs::the_snapshot_is_data_not_a_borrow`,
`safe/fdshell/src/history/file/tests.rs::the_default_replaces_the_content`).

The same entry's pty rule bit here in a new shape: a row may not assert on
anything that lands **after** its bounded event, and a file the shell writes
at exit is exactly that when the event is an EOF byte — closing the pty's
input lets `script` leave first and the shell dies before its write. The fix
is the event itself: end such a row by the child's own exit, and keep the
pty's input open until then, so nothing external kills the shell mid-write
(`safe/fdshell/tests/history.rs::run_tty`,
`safe/fdshell/tests/history.rs::end_of_input_writes_the_list_at_the_end`).

## The map binds a key on its byte value; the trap table decides what Ctrl+C means (task #645)

bash's `bind -p` has **no** `C-c` entry at all — readline answers the
interrupt key itself — which is why fdshell's binding lives on the byte value
in the map, and why the map's answer there is only a **flag**: the editor is a
pure state machine and owns no policy. The decision is the **trap table's**,
read as data, and the table answers three ways — the ignore form is silence
(no caret, no newline for the key, and the line continues), the default and an
action are a strike (caret, newline, the action, `$?` 128+`SIGINT`), with the
buffer abandoned and a fresh empty prompt measured on this host. The caret is
the **shell's** echo because raw mode took the kernel's, the newline is the
session's own byte, and the trap runs at the prompt's safe point **after** the
restore — never a forked child inside raw mode. The self-`kill` inside the
strike is not decoration: it is the one mechanism the sigaction machinery
documents
(LESSONS: "The deferred trap executor is the only runner; handlers flag, tables store"),
and the answer under an ignore is a raise the kernel discards, which is
exactly why `$?` survives it. A **delivered** signal is where the shells part
ways: the blocked prompt read did not answer the interruption in the measured
shape (measured, with the disposition installed, and no code pretends it
does), so the handler only flags and the action waits for the next command
boundary while the typed line survives — `POSIX_COMPATIBILITY.md` owns that
wording.

Pins:
`safe/fdshell/src/interrupt/tests.rs::the_table_answers_for_int_and_the_answer_is_the_decision`,
`safe/fdshell/src/interrupt/tests.rs::the_struck_answer_sets_the_number_bash_measures`,
`safe/fdshell/src/interrupt/tests.rs::the_raise_goes_through_the_handler`,
`safe/fdshell/src/repl/line/editor/tests.rs::ctrl_c_is_the_sessions_answer_not_the_editors`,
`safe/fdshell/src/repl/line/editor/tests.rs::the_map_names_the_keys_its_owners_bind`,
`safe/fdshell/src/repl/line/session/tests.rs::ctrl_c_ends_the_prompt_when_the_policy_answers_struck`,
`safe/fdshell/src/repl/line/session/tests.rs::ctrl_c_is_silent_when_the_policy_answers_silence`,
`safe/fdshell/tests/repl.rs::ctrl_c_at_an_empty_prompt_is_the_shells_answer`,
`safe/fdshell/tests/repl.rs::ctrl_c_mid_line_abandons_the_buffer`,
`safe/fdshell/tests/repl.rs::a_delivered_signal_runs_the_action_at_a_boundary_and_leaves_the_shell_alive`,
`safe/fdshell/tests/trap.rs::a_trapped_ctrl_c_echoes_the_caret_then_runs_its_action`,
`safe/fdshell/tests/trap.rs::an_ignored_ctrl_c_adds_nothing_and_the_line_continues`.

## The prompt-time namespace splits: prompt strings are displayed, `PROMPT_COMMAND` is executed (task #653)

The names bash reads at prompt time fall on two sides of one line, and the
side decides what a value *does*: `PS1`/`PS2`/`PS4`/`PS0` are **displayed**
(the entry above owns that half; `PS0`'s display is never a command), while
`PROMPT_COMMAND` is a **command list the shell runs** — bash's `evalstring` at
the top of the read loop — before it expands `PS1`. That difference is the
whole mechanism: an executed value's own commands land in `$?` and
`${PIPESTATUS[*]}` before the prompt is expanded, so a decorator that needs
the previous status must save it inside the hook (`_status=$?` first, the
reference decorators' shape), and the hook's printed bytes stay on the stream
and never enter the prompt record, so they cost no columns in the width the
record decides. The hook's own text is parser input, so the echo layers reach
it too: with `set -v` on, the hook text is echoed and its printed line follows
it, both ahead of the prompt — both shells identical (measured).

The hook sits **ahead of** the byte pipeline, so decoding, markers and width
are untouched; it runs in the expansion stage, before the prompt session
enters raw mode, so no hook child inherits raw mode (measured: a hook's
`stty -g` answers the pre-session snapshot). Its gates are the drawer's, with
one execution-born exception: the tty gate applies — bash runs the hook only
in an interactive shell, and a `bash -c` run with the value in the environment
answers silence — while the `promptvars` shopt does **not** gate the hook,
because it gates expansion, not execution. Unset answers nothing; a value set
empty answers nothing and leaves `$?` alone (bash requires a non-null value),
so no fork either.

bash's array form and the scalar are one namespace (task #422): elements run
in index order, the scalar is index 0, a sparse store runs only what it has,
and an empty element runs nothing.

The divergence is what happens **after** the run: bash puts `$?` and
`${PIPESTATUS[*]}` back (measured), fdshell lets the hook keep what it
changed, so the prompt's own expansion reports what the hook left. A failing
element is reported, the shell keeps prompting, and the **next** element runs.
`set -e` is the existing layer's rule, unchanged: bash ends the shell at a
failing hook command where an interactive fdshell prompts on. Pins record
fdshell's answer.

Pins: `safe/fdshell/src/repl/prompt/command/tests.rs`
(`unset_answers_nothing`, `a_set_empty_value_answers_nothing`,
`the_scalar_form_is_the_plain_string`, `the_array_form_is_index_order`,
`the_scalar_is_index_zero_of_the_array`,
`a_sparse_store_answers_only_its_elements`, `an_empty_element_runs_nothing`,
`the_gate_is_the_cached_interactive_flag`,
`promptvars_does_not_gate_the_hook`), and the rows in
`safe/fdshell/tests/repl.rs`:
`the_hooks_printed_line_lands_before_the_prompt_it_precedes`,
`the_array_form_runs_its_elements_in_index_order`,
`the_hooks_printed_bytes_never_join_the_prompt_record`,
`the_hook_is_given_the_previous_command_s_status`,
`the_hook_runs_only_in_an_interactive_shell`,
`a_failing_hook_is_reported_and_the_shell_keeps_prompting`,
`promptvars_off_does_not_gate_the_hook`, `a_blank_line_gets_its_own_hook_run`,
`the_hook_does_not_run_before_the_continuation_prompt`,
`a_hook_child_answers_the_termios_snapshot_the_session_found`,
`a_failing_hook_command_under_errexit_keeps_prompting`,
`the_hook_the_ps0_display_and_the_verbose_echo_are_one_command_s_chain`,
`the_save_first_rule_answers_past_the_hook_s_own_failing_command`,
`the_hook_line_costs_no_columns_in_the_editor_layout`.

Cross-reference (do not merge):
LESSONS: "A pty's termios baseline is host state, so pins are deltas against a snapshot"
(the snapshot the hook's own child answers) and
LESSONS: "Test tty-gated behavior from safe-crate integration tests via `script`"
(pty rows above).

## The mode is the bit, and the interactive seed seeds it on (task #684)

Job control's mode reads exactly one piece of data: the **monitor bit**
(`set -m` / `set -o monitor`, the `$-` byte `m`) — the one option-table row
every spelling reads from, the cluster parser and `$-` included. The
`interactive` flag is **not** the mode: it is the fact that seeds the bit on
at startup (the `IGNOREEOF` precedent in `safe/fdshell/src/repl/run/seed.rs`)
and the fact that owns the startup group/terminal step only. Measured on bash
5.3.20 on this host: a non-interactive `$-` has no `m` and `bash -c` with
`set -m` is reachable — a background job gets its own group while the shell's
own group stays its birth group; interactive bash answers `imBHs` (`m` on by
default), and `set +m` inside it really does turn job control back off; a
non-interactive bash with `-m` on a pty takes no group of its own. So the
group decision follows the bit, and the shell's own group and the terminal
never do. Do not make the predicate `interactive || bit`: it is wrong on both
measured rows (bash's interactive `$-` shows `m`, and `set +m` turns it off) —
the bit is the mode's single source, seeded on, never defaulted on.

Pins:
`safe/fdshell/src/options/tests.rs::monitor_is_off_by_default_and_has_a_short_flag`,
`safe/fdshell/src/state/options/tests.rs::monitor_off_by_default_on_after_a_set`,
`safe/fdshell/src/job_control/tests.rs::monitor_on_off_a_tty_turns_it_on` and
`::interactive_with_monitor_off_has_none`; the moved pty pins
`safe/fdshell/tests/ignoreeof.rs::ignoreeof_defaults_on_when_stdin_is_a_tty`
and `safe/fdshell/tests/history.rs::the_interactive_flags_show_the_option`
(moved because bash was measured, each comment says so).

## A decorator's input is a store row written at the prompt boundary, and the pin is the argument, not the render (task #673)

A value a decorator consumes through a flag — `$CMD_DURATION`, `$KEYMAP` — is
written **once, at the prompt boundary**, before `PS1` expands and before
`PROMPT_COMMAND` runs. That ordering is the whole mechanism: it is what makes the
value readable *by* the hook, and it is why the write site is the REPL's read loop
and not the prompt pipeline, which stays a pure render. The write is the **store
row only** (the `PIPESTATUS` precedent): the consumer is the prompt layer's
expansion and an init script hands the value over as an argument, so `export -p`
lists nothing and no child inherits a row; a user assignment wins until the next
boundary and is then repopulated, and `unset` is repopulated the same way.

The line editor is **not** that state's home. A prompt session builds a new editor
per prompt, so anything that must outlive one prompt belongs to `ShellState` and
the editor only transitions it. The keymap's home is `ShellState` (#775): the
session seeds each prompt's editor from it and writes every mode change back, so
the mode persists across prompts (bash's `set -o vi` rule). A lone `ESC` selects
normal (cursor one unit back onto the last unit, measured 2026-12-23) and
`i`/`a`/`A`/`I` select insert; the transition adds no bytes of its own — the
ordinary redraw reports the cursor move, so no repaint is owed on a mode change.

The second half is a pinning rule. A value the decorator renders **identically for
every input** has no render difference to assert: starship collapses
`STARSHIP_SHELL=fdshell` to `Shell::Unknown` and its `character` module answers
Insert for any keymap value (measured 1.28.0, 2026-12-16 — `STARSHIP_SHELL=zsh`
with `--keymap=vicmd` does draw the normal symbol, so the vocabulary is real; #775
made it reachable through fdshell too, `$KEYMAP` answering `vicmd` in normal mode,
and only the render stays collapsed upstream). Pinning a render would therefore pin
nothing: the delivery is pinned as the **argument** reaching the decorator, through
the argv-echoing stub.

Pins: `safe/fdshell/src/repl/line/keymap/tests.rs`
(`the_reported_values_are_the_keymap_spellings`,
`the_write_lands_in_the_store_not_the_export`,
`a_user_assignment_is_repopulated_by_the_next_boundary`,
`unset_then_a_boundary_restores_the_row`,
`the_write_reports_the_current_mode`),
`safe/fdshell/src/repl/line/editor/tests.rs`
(`escape_switches_to_normal_and_moves_the_cursor_onto_the_last_unit`,
`escape_twice_is_idempotent`, `i_enters_insert_at_the_cursor_and_the_next_letter_inserts_there`,
`capital_i_enters_insert_at_the_start_of_the_line`),
`safe/fdshell/src/repl/line/session/tests.rs`
(`a_prompt_started_in_normal_keeps_letters_noop_until_i`,
`escape_in_normal_writes_no_second_mode`),
`safe/fdshell/tests/starship_init.rs::the_prompt_holds_the_decorator_call`,
`safe/fdshell/tests/starship_pty.rs::the_keymap_reaches_the_decorator_as_an_argument`,
`safe/fdshell/tests/starship_pty.rs::a_lone_escape_reaches_the_decorator_as_vicmd`.

## The launch line is the interactivity gate's, not the mode's (task #695)

POSIX 2.9.3.1's `[%d] %d` requirement — the text Austin Group #1254's accepted
resolution added — keys on **interactivity alone**: Kre's note on #1254 says the
mode is "immaterial for this whether job control is enabled or not", and bash
5.3.20 measures the same on this host (2026-12-15), printing `[1] <pid>` on
stderr under `set +m`. So the launch line's gate is interactivity plus the
**pid half** — `state.interactive && getpid() == shell_pid` — and the pid half is
what keeps a forked `$( … )` subshell and a nested child silent (measured: the
substitution's async list prints nothing). It is deliberately **not** the
boundary's gate: LESSONS: "A status change said at the prompt boundary is said
once, by whoever's probe consumes it (task #679)" adds the monitor bit, because
that family is the `set -m` notification family and this is not.

The moment is the **launch**, not the boundary: measured, the line lands while a
same-line foreground command still runs, and the boundary's completion report is
a separate later line — so the emission sits at the two launch sites
(`run/async_job.rs`'s plain `&`, `postlaunch/pidvar.rs`'s named form), not in the
prompt reader. The number is the launch stamp `%n` reads
(`state/jobs/spec/matching.rs::numbered` answers `launch_seq + 1`), so both
inserters hand the stamp back and the line is actionable.

The pty rows are the split-stream shape of LESSONS: "Test tty-gated behavior from
safe-crate integration tests via `script`" — `BIN 2>errfile`, the row's own
bounded settle, `occurrences`/`contains` pins, the row named after itself. Pins:
`safe/fdshell/src/job_control/notify/tests.rs` for the gate's three shapes, and
`safe/fdshell/tests/job_control.rs::a_background_launch_says_its_number_and_pid_on_stderr`,
`::the_launch_number_counts_launches`, `::set_plus_m_keeps_the_launch_line`,
`::a_named_jobs_launch_is_said_too` and `::a_subshells_async_list_says_nothing`.

## An EOF that carries an unterminated line is the line, not the end (task #807)

`printf 'echo x' | fdshell` ran nothing where bash prints `x`. The REPL's EOF arm
read `read_line`'s `false` as **one** fact — *the input ended* — and returned
`None`, so the unterminated last line already sitting in `buf` had no carrier.
The answer is two facts: the input ended, **and** the buffer may hold a line.
bash's readline hands the EOF-terminated line to the parser and it runs; only an
EOF over an **empty** buffer is the end. The fix is one guard at the caller
(`safe/fdshell/src/repl/run.rs::read_input`), not a new contract in the reader:
`read_into`/`read_line` keep answering `true` = a line completed, `false` = end
of input, and what changed is the loop's *interpretation* of the false.

The tail then rides the machinery every line already takes —
`read_continuation`, the pair-aware trim, the history record — so it is a normal
line with no special case, and the EOF-during-continuation rows keep their shape.
Three answers fall out of it, each measured rather than assumed:

- A **dangling `\`** at EOF is no pair until PS2 has been asked, and the tail
  asks it, so the pair forms with the empty continuation and the line **joins**
  (`echo a\` prints `a`). The literal `a\` is the *non-interactive* reading of
  the same bytes — `bash --norc --noprofile < file` has no REPL to feed, and
  fdshell's own `-c` path answers it — so a REPL row's oracle is `bash -i`,
  which joins too (measured 2026-12-21, bash 5.3.20). The plan predicted `a\`
  from the non-interactive measurement; the row pins the interactive one.
- An **incomplete** tail (`if true; then`) runs as written and reports the parse
  error at rc 0 — the existing EOF rule, not a new one.
- A **whitespace-only** tail trims to nothing, so the loop reads on and the next
  EOF ends the shell: the guard must not turn a blank tail into a report.

The `ignoreeof` policy is untouched, and that is the half worth remembering: the
EOF read that *carried* the line still hints, so a pipe's tail costs **two**
hints — one per EOF read — not one. A policy that is observable as a hint count
is a policy pinned as a count.

Pins: `safe/fdshell/tests/repl.rs` (the five pipe rows — the run, the second
line, the joining backslash, the reporting tail, the skipped whitespace tail)
and `safe/fdshell/tests/ignoreeof.rs::an_unterminated_tail_runs_and_hints_per_eof_read`
(the two-hint count). The size-cap rows are untouched by construction: a 64 MiB+1
line bails inside `append_capped` during the read, before the guard is reached.

## A `HOME`-derived `cd` is `AT_FDCWD`-rooted absolute resolution by design (task #26)

`~` expansion is purely textual: `safe/fdshell/src/substitute/tilde.rs`
pushes the `HOME` string into the output word and opens nothing, so the
only open a `~` / `$HOME` operand can reach is the one `cd` performs —
`safe/fdshell/src/cd.rs`'s single `open_dir`, shared by the bare `cd`
(`CdTarget::Home`) and by `~` / `$HOME` operands, which arrive as
`CdTarget::Path` after substitution. That open is `AT_FDCWD`-rooted and
absolute-allowed by design: `cd` moves the base, so re-rooting it at the
strict resolution base (`strict_base_fd`) would be incoherent, and
inventing a `%HOME` fd variable to make `~` fd-relative would change
`echo` / assignment / pattern semantics for display-only text. Strict
mode therefore hardens only the symlink policy: the `cd` open carries
`RESOLVE_NO_SYMLINKS` when `strict` is on (final-component `O_NOFOLLOW`
in every mode), and no `RESOLVE_BENEATH` — absolute operands and `cd ..`
stay the documented escape hatch. A symlinked *intermediate* component
of `$HOME` is the shape that needs the flag; the final-component flag
alone leaves it open. Pins: `safe/fdshell/src/cd/tests.rs`'s
`strict_home_through_intermediate_symlink_fails`,
`strict_path_through_intermediate_symlink_fails` and
`non_strict_home_through_intermediate_symlink_succeeds`, and
`safe/fdshell/tests/strict.rs`'s `strict_cd_home_through_intermediate_symlink_fails`
with its `~/x`, `$HOME` and `echo ~/x` siblings.

## A cached directory listing is only as fresh as its stat key (task #937)

A directory-listing cache keyed on the fd number alone is wrong twice
over: numbers are reused after a close, and the key must also say
*when* the listing was taken. The key is therefore `dev`+`ino` (the
descriptor-identity rule) plus `mtime`/`mtime_nsec` and `size` from a
single `fstat` per Tab — `mtime` catches edits even when a directory's
`size` does not move. A mismatch evicts and rescans; a stat error
scans uncached and never serves stale, because providers are
infallible and an error there must degrade to "no candidates", not a
panic. Eviction is LRU, and a scan reads through a duped, rewound
clone: a dup shares the offset, so without the rewind the second Tab
sees EOF. Pins: `safe/fdshell/src/completion/cache/scan/tests.rs::a_hit_avoids_a_second_read`,
`safe/fdshell/src/completion/cache/scan/tests.rs::changing_any_key_field_invalidates`,
`safe/fdshell/src/completion/cache/scan/tests.rs::a_stat_failure_scans_uncached`,
`safe/fdshell/src/completion/cache/scan/tests.rs::a_batch_failure_returns_the_partial_listing_and_caches_nothing`,
`safe/fdshell/src/completion/cache/tests.rs::a_hit_protects_from_eviction_proving_lru_over_fifo`,
and `safe/fdshell/src/completion/cache/source/tests.rs::a_real_directory_lists_the_same_twice_through_a_clone`.

## A path provider resolves through a pinned dirfd and never re-resolves a path string (task #938)

The path provider splits the word at its last `/` and opens the
directory part with `openat2` relative to the shell's pinned cwd
dirfd (`AT_FDCWD` only when none was handed in). A string
re-resolution would race the `cd`/rename window the pinned fd closes,
and a `/proc/self/fd/N` round-trip would give up the fd-safety the
cache is keyed on. The append character is free for the same reason:
the listing carries only names plus `d_type`, so directories get `/`
and everything else — `DT_UNKNOWN`, symlinks included — gets a space,
with no per-entry stat. Pins: `safe/fdshell/src/completion/path/tests.rs`
(nested, missing-dir, cache reuse) and
`safe/fdshell/src/completion/path/render/tests.rs`.

## Command completion derives its builtin names and probes `PATH` by mode bits (task #939)

The builtin-name list is derived, never copied: `child/dispatch/names.rs::builtin_names`
chains `DISPATCH`, the `fdpass` pair, `INTERCEPTED_COMMANDS` and the
parse-level `umask`/`unset`, de-duplicated in first-occurrence order.
A list in `safe/builtins` would cover only the delegated subset, so the
true single source is the dispatch tables themselves; a set-equality
pin against `help`'s `BUILTINS ∪ SHELL_CMDS` (`child/help/tests.rs`)
fails the moment any table gains a name the other forgets. `PATH`
candidates cannot be enumerated without listing, so each segment goes
through the shared `DirCache` and every entry is probed with `statx`
flags `0` — following symlinks, as command resolution does — accepting
only `(mode & S_IFMT) == S_IFREG` with any `x` bit. The mode-bit test
is the acceptance wording, not `access(2)`: no `accessat` wrapper
exists, and probing per (segment, name) keeps a non-executable first
segment from suppressing an executable second one. Empty `PATH`
segments mean `.`, a failing segment yields nothing and the scan
continues, and `PATH` is a construction-time snapshot because the
provider seam takes no environment per call. Pins:
`safe/fdshell/src/completion/command/tests.rs` (executable-only,
segment failure, dedup, cap) and
`safe/fdshell/src/child/dispatch/names/tests.rs`.

## A spec walk consumes flag values before it reads flag names (task #941)

A pending takes-argument flag owns the next token even when it starts
with `-`: `statx --dir --n` completes the flag's value (free text, so
nothing), not flag names. Gating flag-name completion on the current
word's first byte would invert that — the walk's pending state, not
the word, decides. The walk therefore consumes in order: pending
value, then `--` terminator, then long flags, then short clusters,
then positionals, and only then reads the current word — pending
first, inline `--long=fragment`, dash-prefixed flag names, else
positional. `seen` flags are recorded during the walk so a
`single_use` flag is not re-suggested, and an unknown already-typed
flag falls back to file completion while an unknown `=` key in the
current word falls through to flag names and answers nothing.
`=` is a word-break byte, so in the real seam `--resolve=RES` arrives
as fragment `RES` with `--resolve` pending, and insertion replaces
only the fragment. Pins:
`safe/fdshell/src/completion/spec/walk/tests.rs` (pending dash
value, `--`, clusters) and
`safe/fdshell/src/completion/spec/tests.rs` (single-use, unknown-flag
fallback).


## A companion is launched once, lazily, and its failure is terminal (task #946)

A long-lived completion companion over a socketpair is launched on the
first Tab, never per keystroke and never at session start: the
`Untried → Running | Failed` state machine in
`safe/fdshell/src/completion/companion/launch.rs` takes its command
and cwd snapshot at that first attempt only, and `Failed` is terminal
for the session, so a missing binary degrades to "no candidates"
instead of a retry storm. The hand-off is the `FDSHELL_SOCKET`
pattern: fresh `export()` dups of the socketpair end and the pinned
cwd dirfd, rendered as env-var numbers inside the fork window, with
argv[0] forced to `fdshell-companion` so the binary itself serves via
argv0 dispatch. An exec failure is invisible to the parent without a
CLOEXEC error pipe (the child writes a byte, a successful exec closes
the write end), and the parent must read it before treating the launch
as running. Cleanup is explicit and single-threaded: `shutdown()` on
every `repl::run::run` exit drops the shell end (EOF, exit 0), then
`poll_exit`, and only a still-running companion gets `SIGTERM` plus a
blocking `wait_stop_or_exit` — no watcher thread, no zombie. The
reference companion enumerates only through the shared
`candidates_from` over the handed dirfd, so its hidden-file, append
and cap rules match the in-shell path provider by construction.
`FDSHELL_COMPANION` is read from the `strings` store (not `environ`,
which it is not seeded from), so in-shell assignment configures it.
Pins: `safe/fdshell/src/completion/companion/launch/tests.rs`
(started once, EOF exit, failure terminal, shutdown reaping),
`safe/fdshell/src/completion/companion/serve/tests.rs`, and
`safe/fdshell/tests/companion.rs` (argv0 dispatch, exit 2).

## An external spec either lands whole or not at all (task #947)

A decorator-supplied spec is parsed into `#941`'s shape by a pure,
infallible parser (`safe/fdshell/src/completion/spec/external/`) over
raw bytes: line-oriented `key=value` blocks separated by blank lines,
one bad line rejects its whole block, and the result behaves exactly
as "no spec" — generic file completion — never as a surfaced error
or a partial merge. The parser accumulates into scratch state and
commits at the blank line only when the block is complete and good;
duplicate command, duplicate flag, unknown key/attribute/argument
kind, and the `budget.rs` caps (`MAX_SPEC_BYTES`, `MAX_SPECS`,
`MAX_SPEC_FLAGS`, `MAX_SPEC_VALUES`) all reject whole. `Spec<'a>` is
materialized on lookup from parser-owned arenas (the flags array and
the `values:` lists) because a `&[&[u8]]` cannot borrow the input
directly; the registry merge then pins builtin > external > seed,
so a decorator may override the provisional seed but never a
builtin's own registration. Pins:
`safe/fdshell/src/completion/spec/external/tests.rs`,
`safe/fdshell/src/completion/spec/registry/tests.rs`, and the
precedence rows in `safe/fdshell/src/completion/spec/tests.rs`.

## Repeat-Tab state is re-derived from the post-insert buffer, not the pre-insert word (task #942)

`decide`'s repeat arm compares the previous Tab's word with the
current word, so the editor's `last_word` must name the word the
*next* Tab will see. A first-Tab insert changes that word: an LCP
insert makes the prefix the word, and a single candidate's trailing
append space breaks the word to empty. Recording the pre-insert word
leaves `previous` stale — the second consecutive Tab compares
against a word that no longer exists and inserts or no-ops instead
of listing. `complete.rs` therefore re-derives `last_word` from
`buffer.word_at(is_break)` after `replace_region`, and only the
`List`/`Nothing` arms keep the pre-insert word. Pins:
`safe/fdshell/src/repl/line/editor/tests.rs`
(`the_tab_after_an_lcp_insert_lists`) and
`safe/fdshell/src/completion/tests.rs`
(`the_first_tab_inserts_the_longest_common_prefix`).

## Builtin argument specs live in `builtins`, next to the parsers (task #948)

A builtin's completion spec describes its parser's flag surface, so
the spec *shape* (`builtins::spec`) and the registry
(`builtins::specs::REGISTRY`) live in `safe/builtins`, beside the
parsers they describe, and fdshell keeps only a thin adapter
(`safe/fdshell/src/completion/spec/builtin.rs`) feeding the registry
into the #947 precedence seam. The registry is one `Entry` per
dispatched builtin: a real `Spec`, or an explicit
`Entry::NoSpec(name)` marker for a builtin with no stable flag
surface — `--help` alone does not make a spec, and an empty spec
would read as an omission instead of a decision. A `NoSpec` marker
is authoritative: the registry lookup reports it as a distinct
outcome and the provider falls back to files *without* consulting
the external layer, so a decorator cannot silently spec a builtin
the builtins crate left spec-less. The agreement test is
set-based over `child::dispatch::builtin_names()` (the #939 export):
registry and dispatch must have the same length, every dispatched
name exactly once, every key dispatched — no hardcoded count, so a
new builtin fails the test until its entry lands. The #941 seed
table was deleted whole once every seeded entry was superseded:
keeping a parallel table would reintroduce exactly the two-source
drift the move removes. Pins:
`safe/builtins/src/specs/tests.rs` (uniqueness, spellings,
enumerated lists) and
`safe/fdshell/src/completion/spec/builtin/tests.rs` (agreement,
`NoSpec` blocking, registry-beats-external).

## External providers compose as engine extras, ranked provider-side (task #949)

External completion sources — captured decorator/daemon answers,
the socketpair companion, and decorator-supplied specs over the
spec table — enter through the engine's `extra` vec and its owned
spec input, never as a redesign of the seam. They are always
consulted after the in-shell providers, in both word positions,
captured before companion, and failure is structural: every
external source answers `[]` on no capture, a down or unlaunched
companion, or malformed input, so an in-shell answer is never
suppressed or replaced. Ranking stays provider-side over
unrendered candidates; the engine only de-duplicates first-wins
and applies the shared candidate cap once, after all sources
have answered — re-ranking rendered answers would destroy
append characters and history signals. The spec input is owned
and re-parsed per argument-position ask, which is what lets the
provider be `'static` with no change to the spec parser. The
shell stays single-threaded with no per-keystroke spawning; the
companion over an already-open socketpair, launched once lazily
and read synchronously with bounded frames, is the one
exception. Pins:
`safe/fdshell/src/completion/engine/tests.rs` (captured merge
and cap-once, fake-peer and down-companion rows, disabled
companion identical to no-extra, decorator-spec precedence)
and `safe/fdshell/src/repl/line/session/tty/provider/tests.rs`
(captured through `build`).

## The startup configuration resolves once, before the history load, and runs as a script (task #957)

An interactive fdshell reads one script in fdshell syntax before the
first prompt (`safe/fdshell/src/config.rs`), so the prompt, default
options, aliases, functions and `PROMPT_COMMAND` a user wants set from
the start need no new language: the file is opened, read under the
script cap and run through the existing script machinery in the current
shell, exactly like `source`'s file half (`safe/fdshell/src/config/load.rs`).
The location is a pure function of the two names it reads
(`safe/fdshell/src/config/path.rs`): an absolute, non-empty
`XDG_CONFIG_HOME` wins, a relative one is ignored per the XDG spec,
otherwise `$HOME/.config/fdshell/config.fdshell`, and no `HOME` means no
configuration. Both names are read once, through the one
`ShellState::var_value` lookup — `HOME` is read by `var_value` only, the
#282 rule, never `sys::env::getenv` — under a brief borrow that is
released before the run (LESSONS: "Never hold a ForkCell borrow across a recursive call that re-borrows"),
so a configuration that reassigns `HOME` does not re-resolve and no
borrow survives into `run_script`. The load sits
between the interactive seed and the history startup read in
`safe/fdshell/src/repl/run.rs`, so a configuration naming `HISTFILE`
is honoured by the read, and it is gated on the cached `interactive`
flag, not on entering the REPL: a piped stdin and a `-c` run read no
configuration. A missing file is silent; every other failure is reported
to stderr and the shell prompts anyway. Pins:
`safe/fdshell/src/config/path/tests.rs`,
`safe/fdshell/src/config/tests.rs`,
`safe/fdshell/src/config/load/tests.rs` and
`safe/fdshell/tests/config.rs`.
