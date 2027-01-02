# Builtins

## Always show the caret, even at position 0
Remove the `!(is_first_line && caret_col == 0)` guard. Fish shows `^^` at
position 0; users benefit from the marker.

## A trailing `|` is a hard parse error, not a REPL continuation — the pipeline parser cannot span a newline
The REPL's completeness check treats a trailing top-level `&&`/`||` as
"keep reading" (the cond-list splitter, `cond::next_boundary`, splits on them
and happily re-joins across a `\n`), but a trailing lone `|` is **not**: the
pipeline parser (`parse/pipeline`) requires the next command on the *same*
line, so `echo a |\nwc -w` fails `expected command after pipe` even as a plain
script. Including `|` in the continuation rule would make the REPL swallow a
continuation line and then fail anyway — worse than the immediate error. So
`repl/complete::top_level_op` detects only `&&`/`||`; a lone `|` stays a hard
parse error. (A lone `&` is no longer in that family: task #326 made it the
async operator, so `echo hi &` is **complete input** that executes at once —
the scanner consumes the `&`, and `& echo b` with nothing to terminate is a
*split-time* parse error, not an incompleteness.) General rule: a
"trailing operator continues" REPL rule is only sound for operators the parser
itself re-joins across a newline — verify each operator against the parser,
not against bash.

Task #367 put the **report** for `&&`/`||` on this same mechanism (bash
refuses the list at rc 2; fdshell reports its own message at rc 1), and four
points hold for any rule on this side. The report fires **before** any part of
the list runs — the house pre-pass shape, like `script.rs`'s `AsyncInvalid`
check — so a list bash refuses runs nothing here too. The physical-line-end
cut is the one shape that **continues** the list, and the join implementing it
has exactly one owner (task #492, the shared walk in `scan/last_op.rs`): the
report side calls that walk and never writes a second byte scanner. The
pre-pass reaches **one** scan pass, so a statement that already ran before the
failing list stays run (`echo z; echo a &&` prints `z` then reports, where
bash parses the whole input and prints nothing). And the family's pinned rc-0
rows in `cond_blocks.rs` and `block_bodies.rs` are the baseline every flip
must be deliberate about, naming its owner and quoting bash's measured value —
task #406 flipped exactly two of them (its own comment-edge row and the
line-initial row of `midrun_adjacent_shapes_stay_measured_divergences`, both
renamed to the rule that owns them now) and left the mid-text rows (`echo
a && && echo b`, `false || && builtin true`, `echo a || |`) at their measured
values, because its rule reads the operator that opens a **physical line**; an
**unrun** body (`while false; do echo a ||` + newline + `done`) stays 0,
because a body that never runs never reports.

## glibc `%a` normalizes through long double; an f64-based renderer cannot reproduce the trailing hex digits
bash's `%a`/`%A` convert the decimal argument to a **long double** (80-bit on
x86_64) and print that value's exact binary significand. fdshell is
`f64`-based, so it prints the `f64` value's significand. The two agree on the
top 15 hex digits for any value both can represent, but they
**diverge from the 16th digit on**: `0.1` is `0xc.ccccccccccccccd…p-7` as a
long double (16th digit `d`) but `0xc.cccccccccccd000…p-7` as an `f64` (16th
digit `0`); `5e-324` is `0x8.18995ce7aa0e1b2p-1077` as a long double but
`0x8p-1077` as an `f64` (the `f64` minimum subnormal has no fractional digits
at all). This is a fundamental, unavoidable deviation: there is no stable
`f128` in Rust, so the long-double significand cannot be computed. The
renderer prints the `f64` form, zero-extended to 15 fractional digits (the
`f64` significand width); the deviation is documented in the `printf.rs`
module doc and pinned by `hex_float_full_significand_is_fifteen_digits` /
`hex_float_precision_above_15_zero_extends`. Do not "fix" the trailing digits
toward bash — the `f64` value is the honest result.

## bash `strtol`/`strtod` print the parsed prefix on trailing junk, not 0
A numeric conversion with junk after the parsed prefix (`42x`, `1.5x`, `0x1g`)
is an **error** (exit status 1, diagnostic to stderr), but the value printed
is the **parsed prefix**, not 0: `printf '%d' 42x` → `42`, `printf '%f' 1.5x`
→ `1.500000`. Only a *nothing-parsed* argument (`abc`) falls back to 0.
fdshell mirrors this in all three numeric parsers: `next_int`/`next_uint`
return the `IntParse::Trailing(v)` / `UintParse::Trailing(v)` value, and
`next_float` returns `p.value` (the prefix) when `p.consumed < a.len()`. The
re-work initially left `next_float` at `0.0` on trailing junk even though the
integer conversions had already been fixed to print the prefix — an internal
inconsistency and a divergence from bash; the float path now prints the prefix
too. Pinned by `integer_stops_at_the_first_invalid_byte` (ints) and
`float_trailing_garbage_is_an_error` (floats).

## The base-0 accumulation cap is observable on the negative side: name it from data, do not spell it `+ 1`
The base-0 integer parsers spelled the accumulation bound
`(i64::MAX as u128) + 1` / `(u64::MAX as u128) + 1` and broke out of the loop
on `value > limit`. The record here declared the `+`→`*` mutant (whose bound
*is* the representable bound, one lower) and the `value > limit`→`>= limit`
twin equivalent: the overflow *classification* is computed by `clamp`, not by
the loop, and the `end` index the loop leaves behind is consulted **only** for
the non-overflow `Exact`/`Trailing` split, so a break point shifted by one
digit looked unobservable. That argument holds only for the **positive** sign.
At a negative bound, a cap one lower (or a `>=` break) stops on the 19-digit
`2^63` prefix, `clamp` then reads `value == 2^63` as representable, and the
answer flips from `Overflow(i64::MIN)` to `Trailing(i64::MIN)` — the same
printed number, so only the variant shows it — and the same flip sits at
`u64::MAX` once the cap **is** the representable bound. Killed (task #466):

1. `shortcstr/int.rs` / `shortcstr/int/uint.rs` — both sites now read one
`const MAGNITUDE_CAP: u128` (`i64::MIN.unsigned_abs() as u128` / `u64::MAX as
u128`), shared by the loop's break and `clamp`'s comparison. A method call and
a cast generate no mutant, so the `+`→`*` family has no site to land on; the
cap is stated once, so the loop and the classifier cannot drift.
2. `shortcstr/int.rs` / `shortcstr/int/uint.rs` — `value > MAGNITUDE_CAP`
mutated to `>=` is killed by the new pins:
`base0_int_overflow_at_min_magnitude_plus_a_digit` (`-92233720368547758089` →
`IntParse::Overflow(i64::MIN)`) and
`base0_uint_overflow_at_max_magnitude_plus_a_digit` (`184467440737095516159` →
`UintParse::Overflow(u64::MAX)`) assert the **variant**, and the hand-applied
`>=` twin turns the int row red on `Trailing(i64::MIN)`.

The `+`→`-` neighbours (a bound-*minus*-one limit stops the loop at the max
value and reclassifies an overflow as `Trailing`) stay killed by
`base0_int_overflow_at_max_prefix` / `base0_uint_overflow_at_max_prefix`.
**Rule:** "the loop's `end` is unconsulted" is a claim about one sign — pin
the boundary value's variant on both sides, and derive the cap from the type's
own bound (CATCHING_MUTANTS rule 22).

## Two near-duplicate read loops diverge silently: one lost its `eof` flag
`read` had two byte-accumulation loops doing the same job — a byte-at-a-time
stdin loop in `io.rs` and a 4 KiB-chunked fd loop in `read_from_fd.rs` — and
they had drifted: the stdin loop never set the `eof` out-parameter, so
`read x < /dev/null` returned status 0 + an empty variable while the identical
`read -u 0 x` returned status 1. The divergence was invisible to every test
because the suite only exercised newline-terminated stdin, where `eof` is
never consulted. Rule: when two loops accumulate the same line with the same
termination rules, factor the state machine into one shared accumulator (here
`read/line.rs::Line`, driven by both paths through `read_line_from_fd`) so the
two sources cannot drift again; keep the source-specific fd handling in the
caller. A status out-parameter that only one of two parallel paths sets is a
latent divergence — give the shared state a single `end()` that both paths
populate.

Task #581 shared that body (`safe/fdshell/src/fd_read.rs`: read a chunk, hand
it to the sink, stop on EOF or on the sink's decision) and found the same
drift one level up: what differs per site is the
**answer to a failed syscall**, and four of the five sites had never been
asked. The handler is installed without `SA_RESTART` (task #582) so a caught
signal answers `EINTR` (task #585), and each site must state its own policy —
the shared loop takes it as a parameter (resume / finish with what it has /
report) and keeps no error type of its own. The table, first three rows
measured against bash 5.3.9 on this machine, 3/3 each (the last three are the
pre-existing reports, pinned by their own unit tests for their own errno):

| site | a caught signal | pinned by | | --- | --- | --- | | the `$( … )`
capture read | resume, keeping the bytes already read (`X=[end]`) — the bug
that started this (task #587) |
`a_signal_during_the_capture_read_keeps_the_bytes` | | the `read` builtin loop
| resume; the line poked after the action is what `read x` takes |
`a_signal_during_a_blocking_read_restarts_it` | | the `read -t` poll | resume
with the time that is left, so the deadline still decides; its status stays
each shell's own rule (fdshell 1, bash 128+SIGALRM) |
`a_signal_during_the_read_poll_restarts_it` | | `source`'s file read | report
and stop | `run_source_directory_fails_on_read`,
`read_to_end_over_limit_fails` | | the `$_` handoff socket | report and stop |
`send_recv_roundtrip` | | the `wait` block | resume, re-polling with the time left, so the `after` deadline still decides |
`a_signal_during_the_wait_poll_retries_into_the_after_arm` |

**Rule:** a shared loop takes the decision as a parameter; a loop whose error
arm is "propagate" is an *untested* policy in a shell that installs handlers,
so ask each site what a caught signal means there and pin the answer (task
#581).

## A child-to-parent handoff read caps in the `fd_read` sink, before the append

The `$_` and `:=` channels (`last_arg.rs::read_all` and
`state/report/socket.rs::read`) read a child-sent memfd through the shared
`fd_read.rs::read_to_end` body. The body is shared, but a size cap cannot be:
it is a per-site decision (shell words, `last_arg.rs::MAX_REPORT_BYTES` =
1 MiB), so each sink checks `data.len() + chunk.len() > LIMIT` **before**
appending and answers `Decision::Report` with its own `LaunchError`
(`LastArgTooLarge` / `ReportTooLarge`) on the first chunk that would cross
it — retained memory never exceeds the limit, and a 64 MiB memfd costs at
most one chunk past the cap. Checked after the append, or in the shared
body, the cap would need a limit parameter the other sites do not have and
would overshoot by a chunk. Pins: `a_report_well_over_the_cap_is_refused_not_stored`
in both `last_arg/tests.rs` and `state/report/socket/tests.rs`, and the
exactly-at-cap / cap-plus-one boundary rows beside them (task #843).

## Verify the syntax against fdshell itself before pinning a bash-verified expectation

The single-spelling families are where this bites. The braced word-carrying
operators were implemented for the **colon** spelling only (`:-` `:=` `:+`
`:?`), so `echo "[${v+set}]"` printed the literal and the pins wrote around it
— `safe/fdshell/tests/local.rs` used to read
"`${v+set}` is not fdshell syntax". Task #628 implemented the bare spellings
(`-` `+` `=` `?`) as **the same arms**, the spelling reduced to the two facts
the operator table answers: the operator's byte width, and whether a null
value counts as unset (bash: `v=; ${v+x}` prints `x`, `${v:+x}` prints
nothing). Writing the arms twice is what let one arm drift; one arm plus one
bit of data is the shape that cannot. The rule that earned this entry its keep
is unchanged: measure fdshell before pinning, because a pin written around a
missing arm pins a limitation instead of the feature. The family's pins are
now `safe/fdshell/tests/colon.rs` (both spellings, the `set -u` rows, the word
pipeline) and `safe/fdshell/tests/local.rs`. (Single quotes are supported
since task #141 — a `'…'` span strips both quote bytes and masks every byte in
it, so integration tests may use them freely; `safe/fdshell/tests/quotes.rs`
is the pinning file. This entry used to be about their absence.)

## A catch-all short-flag parser must be the last arm of the builtin that owns it

`set` used to claim several flag-shaped words before its short-flag word was
treated as a cluster: `--`, `-o`/`+o`, `-x`/`+x`, `-F` (the fd list) and
`--stdout-capture-limit`. Task #142 turned the single 2-byte `-c`/`+c` mapping
into a cluster parser (`set_short.rs::word_items`) that accepts **any**
sign-shaped word, so it has to run after every one of those arms: `F` is not
one of the cluster's bytes and `--stdout-capture-limit` is a long sign-shaped
word, so moving the cluster above them silently converts two working fdshell
forms into `set: unknown option '-F'` / `set: unknown option
'--stdout-capture-limit'`. Nothing in the cluster parser changes — the defect is
pure arm order. Task #249 replaced the arms with the word walk
(`set_scan.rs`), which keeps the same ordering one level up: the two fdshell
extension words are claimed **before** the byte loop
(`set_scan/word.rs::own_form`), so `-F` at word 0 is the fd list and `-F`
anywhere else is the unknown-byte error. Plain flag tests (`set -e`, `set -eu`)
stay green under it, so the only pins are the flag-shaped ones:
`intercept/tests.rs::try_intercept_set_cluster_keeps_the_flag_shaped_arms_first`
(pins `-F`, `--stdout-capture-limit` and the `-eF` cluster error),
`set_scan/tests.rs::first_word_forms_are_claimed_only_at_word_zero` and the
pre-existing `tests/set_cmd.rs::set_dash_f_lists_fd_variables` and the
`--stdout-capture-limit` tests. Rule: when a parser grows into a catch-all
over a shape, re-audit every arm that already claimed a member of that shape.

## A slice-range `get` is `Some(empty)` at the length, so write the length guard as a filter

Scanning the bytes after the sign looks like the `ulimit_cmd/parse.rs:38`
precedent: `bytes.get(1..).unwrap_or(&[])` behind a `len() >= 2` guard. That
guard makes the `None` arm **unreachable** (`get(1..)` on a slice of length ≥
1 is `Some(&[])` when `1 == len`, never `None`), and an unreachable arm is an
unkillable equivalent mutant to be recorded, not tested around. Expressing the
same guard as a filter on the slice —
`let Some(flags) = bytes.get(1..).filter(|flags| !flags.is_empty()) else { return Ok(None) }`
— has no dead arm: the lone `-`/`+` word (length 1) takes the `else`, so the
arm is reachable and killable, pinned by
`set_short/tests.rs::signless_empty_and_lone_sign_words_carry_no_flag` and
`intercept/tests.rs::try_intercept_set_handles_every_form` (the
`filter` → `is_empty()` mutant flips exactly those words into empty clusters).
Rule: a `get(range)` whose `None` case is excluded by a length guard above it
is dead code in disguise — fold the guard into the `Option` (filter) so the
fall-through arm is real.

## Apply cluster flags one by one: a mask sum is the disjoint-`|` trap, and `+` is a bug

The cluster's bits go into a `Vec<u32>` in word order and each is applied by
its own `options::set()` call (`set_short.rs::apply_bit`). Folding them
into one mask with `|` recreates the disjoint-flag equivalence source of the
`|`→`^` entries above, and folding with `+` is not merely unkillable but
**wrong**: the bits are powers of two, so a repeated byte carries into its
neighbour — `ERREXIT + ERREXIT` = `512 + 512` = `1024` = `NOUNSET`, i.e.
`set -ee` would enable nounset (bash: errexit twice, nothing else). Keeping
the bytes as repeated entries in a vector makes the duplicate free and
idempotent by construction; `set -ee` is pinned at both levels
(`set_short/tests.rs::duplicate_flag_bytes_stay_repeated`,
`tests/set_opts.rs::cluster_duplicate_flag_is_idempotent`), so a `+` fold
fails a test and a `|` fold has no mutant to record. Rule: for a list of
disjoint flags, accumulate a *list* and apply per item; never build a mask by
arithmetic.

## The shell must not consume bytes a builtin owns: `%%` is printf's, not the shell's

`arms::percent` had a dedicated arm for a following `%`: it pushed one `%` and
**consumed the second**, a shell-level escape bash does not have. The argv
that reached `printf` was therefore `%` where bash passes `%%`, and a trailing
`%` is POSIX's *missing format character*: `printf '%%'` ended at rc 1,
`printf 'a%%b'` printed `a`, `echo '%%'` printed `%`. The arm is gone
(`substitute/percent.rs`): `%%` is two ordinary literal bytes and the `printf`
builtin (`child/printf/render_loop.rs:41-44`) interprets its own escape, which
is the only semantics that can match bash — a shell collapse and bash-parity
output are mutually exclusive.

* The `%` arm consumes **exactly the trigger byte** for a non-name `%`, so
  `arg.rs`'s `realign` keeps the quote mask 1:1 for it. Pin the mask, not just
  the text:
`substitute/tests.rs::percent_double_percent_keeps_the_quote_mask`.
* The literal-`%` escape is the POSIX #4.1 pair **outside** quotes
  (`\%s` → `%s`, pinned by `percent_escaped_percent_with_bound_fd_is_literal`
  and `tests/quotes.rs::percent_bytes_are_data_in_a_span`). The open decision
is
  closed: the `%` arm fires only on an **unquoted** trigger byte
  (`b'%' if !quoted` in `substitute/arg/arms.rs::dispatch`), so a quoted
  `%name` is an ordinary byte exactly as bash: with fd `s` bound
  `printf '%%s' x` prints `%s` at rc 0 and `printf "%s\n" hi` prints `hi` —
  pinned by `tests/printf.rs::printf_double_percent_with_bound_fd_name`
  and the quote-table rows in `tests/quotes.rs`. The two gate levels stay
   distinct: the **word-level** raw-text gate
`substitute/surface.rs::has_trigger`
  must never read the mask (a masked-out trigger byte still enters the
  pipeline — `"$(echo ls)"` must expand), while the **arm-level** gate reads
  the mask bit; on the redirect-target surface the whole arm is off
  (task #371), decided once at the surface's entry point and threaded to the
  arm as data.
* The `%` arm records expansion bytes **only when it substituted** (task
  #252): the literal fallback — a plain `%`, an unbound `%name`, an unbound
  `%?` — records nothing, so an unbound `%name` never splits on IFS. Bash has
  no `%` namespace and keeps the word whole (`IFS=b; set -- a%%b; printf
  "[%s]" "$1"` → `[a%%b]`, measured bash 5.3.20); the splitter cuts only what
  an expansion produced (LESSONS: "Field splitting is an expansion-only
  rule"). Pinned by `unbound_percent_fd_marks_no_expansion` and
  `percent_arm_records_only_a_substitution_in_a_mixed_word` (per-arm
  granularity: the bound `%v` digits split, the literal fallback's bytes do
  not) and the `tests/wordsplit.rs` rows
  `unbound_percent_word_with_ifs_byte_stays_whole`,
  `unbound_percent_name_with_ifs_byte_stays_whole` and
  `double_percent_word_with_ifs_byte_stays_whole`.
* An undocumented "feature" pinned only by a unit test is a divergence to fix,
  not a contract to preserve: `percent_double_percent_is_literal` asserted the
  collapse (`a%%b` → `a%b`) and nothing in the README ever documented it.
  Measure against bash first, then re-pin the test
  (`percent_double_percent_stays_literal`), exactly as tasks #107/#109/#141
did.

## POSIX `umask` mandates no output for a mode operand: bash's `-p` prints only for the no-operand report, and fdshell follows bash's `-S`

POSIX `umask` (XCU 2.95) lists `-S` as its only option and says
"If a mask operand is specified, there shall be no output written to standard output."
The `-p` bash 5.3.9 implements (measured) is the historical/BSD option, and it
prints the `umask MODE` form **only for the no-operand report**; with a mode
it applies silently. fdshell matches the measured bash column (task #472):
`-p` is accepted before the operand and may repeat (XBD Utility Syntax
Guidelines), and a `-p` after an operand **is** that second operand. The
single-operand rejection is kept as the keyword's own documented decision
(bash ignores extras at rc 0; POSIX defines one `mode` operand, so extras are
undefined; the report catches the typo `umask 022 077`), and the `0o` octal
prefix stays an fdshell extension (bash answers `octal number out of range`).
The report's trailing newline is script-visible and pinned in exact bytes:
`safe/fdshell/tests/umask.rs` and the quotes-family rows
`safe/fdshell/tests/quotes.rs::a_quoted_umask_applies_the_mask`.

The symbolic half is bash's `umask.def` rule, not chmod's (task #554): the
mode is applied to the **complement** of the mask — `bits` starts at `!mask &
0777`, each clause moves it, and the result is complemented back — so a
symbolic mode can only be evaluated where the live mask is, never in the
parser. Inside it: a copy spec (a `u`/`g`/`o` letter in the action run)
**replaces** the permissions the run had accumulated, and it and `X` read the
**initial** allowed bits, not the bits an earlier clause moved — that is why
`u=Xg` and `u=gX` answer differently and why a later copy erases an earlier
`X`. `s` and `t` add only bits above `0777`, which `perm &= who` erases:
accepted, doing nothing. The operator is mandatory at the start of a clause
and after a comma (bash's `%c` of the end of the word prints as the empty
character, and fdshell's operator error names the same empty name), and any
letter the action run does not know is the character error — bash's rc 1 for
both, fdshell's parse error at rc 1.

`-S` prints after a mode operand too — bash prints, POSIX wants silence, and
fdshell follows bash (recorded in `POSIX_COMPATIBILITY.md`); `-p`'s reusable
prefix stays on the no-operand line only. Options cluster and repeat (`-pS`,
`-SS`) and a lone `--` ends them, which is bash's `internal_getopt`; a lone
`-` is an **operand** — its operator is that `-`, so it is a no-op. Pins:
`parse/umask_mode/symbolic/tests.rs` (the bash-measured apply and `-S` tables)
and the rows in `safe/fdshell/tests/umask.rs`.

## The `builtin`/`command` prefix is a lookup-layer rule: it reaches name lookups, not parse-level keywords (task #473)

**Rule:** the prefix is decided at the **lookup layer**
(`safe/fdshell/src/parse/command.rs`): word 0 after the `NAME=value` prefix is
`builtin`/`command`, and the word behind it goes to the name lookups — the
`safe/builtins/` table, `safe/fdshell/src/parse/builtin.rs::is_builtin`, and
the in-process intercept table (`safe/fdshell/src/intercept/dispatch.rs`);
`command NAME` falls through to the `PATH` search for a name no table has and
`builtin NAME` answers `is not a shell builtin`. A word that lives
**only in the parser** — `umask`, `unset`, `break`, `continue`, `return`,
recognized as the statement's word 0 by `safe/fdshell/src/parse/detect.rs` and
`safe/fdshell/src/parse/detect_keyword.rs` — has no entry to reach, so both
prefixes answer the lookup failure at rc 1 while bash reaches its builtin
(`umask` prints the mask and `unset x` clears the variable at rc 0,
`break`/`continue` warn at rc 0, `return` warns at rc 2 — bash 5.3.9,
measured). The same rule decides the rest of the class, so it reads as one
rule: **accepted** on the in-process commands whose semantics the prefix can
carry — `wait`, `local`, `times`, `export_fd`, `let`
(`safe/fdshell/src/intercept/validation.rs::validate_intercept_no_builtin`,
capture check only) plus `shift`, `become`, `exec`, `colon`, which carry no
prefix check at all — and **reported** as `prefix is not supported` on the
ones whose shell state the prefix cannot honor (`check_builtin_not_supported`
via `validate_intercept`).

Why no builtin can take the five words over, which is what keeps the rows
pinned at fdshell's values: a builtin's argv is the **expansion** surface
(`%f` → the fd's number), so `unset %name` would stop closing the descriptor
its keyword parse path closes; `break`, `continue`, `return` are in-process
control signals (`safe/fdshell/src/loop_control.rs`) and a pipeline stage's
forked child cannot raise one to its parent (task #381); and a builtin of only
the quoted spelling would leave two implementations of one rule, so quoting
would change what a command means — the layer rule this entry extends,

LESSONS: "A keyword that doubles as a builtin needs the *same* disambiguation at every byte-scanning layer"

Pins:
`safe/fdshell/tests/command.rs::prefix_reaches_name_lookups_not_parse_keywords`
(the ten rows of both prefixes, plus one reaches-half row so a flip on the
lookup side fails),
`safe/fdshell/tests/command.rs::a_prefix_row_loses_the_state_change` and
`safe/fdshell/tests/command.rs::a_prefix_row_raises_no_loop_control` — the
cost, bash's column in each comment — and the quoting side
`safe/fdshell/tests/quotes.rs::the_five_names_have_no_builtins_pinned`; the
accepted/reported half of the rule stays pinned by
`safe/fdshell/tests/command.rs::command_prefix_rejected_on_intercepts`,
`safe/fdshell/tests/set_opts.rs::cluster_error_reports_before_the_builtin_keyword_check`,
`safe/fdshell/tests/timeout.rs::builtin_prefix_on_timeout_prints_the_message_twice`
and the `echo a | command cd sub` row of `safe/fdshell/tests/pipeline.rs`.

## The two escape decoders have different grammars, and the record keeps the boundary (task #616)

The prompt decoder requires **exactly three** octal digits: `\12`, `\7` and
`\01` stay literal (measured against bash 5.3.9), while printf's decoder takes
one to three (`child/printf/escapes.rs`). The grammars differ at purpose; a
"unify the escape decoders" refactor silently changes both.

bash's `\[`…`\]` markers are **state toggles**, and a non-toggling occurrence
is data: a `\]` that closes nothing emits `\002`, and a `\[` inside a region
emits `\001` (readline's `RL_PROMPT_{START,END}_IGNORE` bytes, measured). So
the decoder's record must keep the run boundaries, not just the payload — epic
#198's width math asks which bytes are visible, and only the split record
answers it.

The marker byte is that **drawer's** answer, not a decoder rule (task #621):
`PS1`/`PS2` are drawn through readline, which is where the two bytes come
from, while `PS4` is written raw to stderr, where bash emits **nothing** for
the same escape (measured `a\]b` → `ab`). Only the decoder knows which bytes
it inserted — an octal `\001` is data and both policies keep it — so the
policy enters at the decoder's entry as data (`Markers`, the `PromptVars`/task
#371 pattern), not as a second decoder.

Pins:
`safe/fdshell/src/repl/prompt/decode/tests.rs::octal_needs_exactly_three_digits`,
`safe/fdshell/src/repl/prompt/decode/tests.rs::three_octal_digits_are_consumed_and_the_rest_stays_literal`,
`safe/fdshell/src/repl/prompt/decode/tests.rs::a_close_marker_that_closes_nothing_is_data`,
`safe/fdshell/src/repl/prompt/decode/tests.rs::an_open_marker_inside_a_region_is_data`,
`safe/fdshell/src/repl/prompt/decode/tests.rs::the_dropped_policy_draws_nothing_for_a_marker_escape`,
`safe/fdshell/src/repl/prompt/decode/markers/tests.rs`,
`safe/fdshell/src/repl/prompt/tests.rs::ps4_a_stray_marker_emits_nothing_while_an_octal_byte_stays`.

## printf's `\x` digit cap and its rc-0 diagnostic are bash's, not ISO C's (task #602)

ISO C's `printf(3)` leaves `\xhh` open-ended; bash 5.3.9 stops at **two**
digits (measured `\x414` → `A4`, `\x1FF` → `0x1F F`) and takes **one** when
only one is there (measured `\x4` → `0x04`, `\xd` → `0x0D`). The cap is a
decision, so it lives in a named constant and a pin — a
"follow the C standard" change moves it silently. Lowercase `\x` is the escape
and uppercase `\X` is not (measured), so the dispatch arm is lowercase-only
and pinned as a control.

A `\x` with no hex digit is no error either: bash writes
`printf: missing hex digit for \x` **once per occurrence** — a reused format
reports once per round, two `%b` arguments report twice — leaves the escape
bytes literal and stays at **rc 0**. So the report must not travel the
numeric-report path, which raises the sink's failure flag and with it the exit
status. The scanner is shared by the format string and `%b`, so both surfaces
move together (that is the point); `%s` never expands escapes, and that
control is what pins which arm answers.

Pins: `safe/fdshell/src/child/printf/tests.rs` (`hex_escape_in_format`,
`hex_escape_stops_at_two_digits`, `hex_escape_in_argument`,
`uppercase_hex_escape_is_literal`, `percent_s_does_not_expand_hex`,
`hex_escape_counts_into_precision`, `hex_escape_without_digit_reports`) and
`safe/fdshell/tests/printf.rs` (`printf_hex_escape_in_format`,
`printf_hex_escape_takes_two_digits_at_most`, `printf_b_expands_hex_escapes`,
`printf_uppercase_hex_escape_stays_literal`,
`printf_percent_s_leaves_the_hex_escape_literal`,
`printf_hex_escape_without_a_digit_reports_and_continues`).

## Builtin numeric arguments name a bash grammar; Rust's `FromStr` is a fourth, wrong one (task #600)

bash routes each builtin's numeric word through one of a few parsers —
`legal_number` (leading whitespace skipped, sign accepted, decimal), the
strict digit-run parser (`ulimit`: no whitespace, no sign), and the
fractional-seconds parser (`read -t`: no whitespace, `+` but no `-`) — and
they differ in opposite directions, so one shared `parse::<T>()` cannot serve
them. `src/parse/numarg.rs` keeps the grammars as named constants and each
call site names the one bash uses for it; range rules stay at the call site.
Cross-reference (do not merge): LESSONS: "bash `strtol`/`strtod` print the
parsed prefix on trailing junk, not 0" (that family is bash's base-0
arithmetic/printf parsers — `printf`, `getopts`, the arithmetic lexer — which
are *not* the builtin argument grammars) and LESSONS: "A parse-level keyword
inherits an operand grammar — check the grammar you inherit (task #290)".

## The last `read` variable gets the tail of the trimmed line, not a rejoin (task #604)

bash trims IFS whitespace at the **line** edges and keeps the separator text
**between** the fields that land in the last variable: `a··b⇥c` into `x y`
answers `x=a`, `y=b⇥c`, and `··a··b··` into `x` answers `a··b`. A join with a
fixed byte (`b' '`) is a different operation — it is what loses tabs and the
edge runs — and the trim runs before any field is assigned, so an
all-whitespace line yields zero fields and every target pads to empty. A
separator run before the tail's first field is one boundary and belongs to no
field, so `a···b` into `x y` answers `a` / `b`.

CR is content, not IFS whitespace, and bash does not strip it. The trim and
the split are both driven from `state.ifs` now (task #158): only IFS
whitespace trims the line's edges, and the delimiters that cut the fields
follow the whole `IFS` under the rules of `read/words/split/ifs_scan.rs`, so a
newline acts as a delimiter wherever it sits while the default `IFS` keeps
every answer above byte-identical. An empty `IFS` splits nothing and, with no
IFS whitespace, trims nothing: bash hands the first target the whole untrimmed
line (measured). The merge rule is
LESSONS: "`read` merges an IFS whitespace run with a delimiter it touches (task #158)".

Pins: `safe/fdshell/src/intercept/read/tests.rs`
(`test_split_fields_last_keeps_separator_tabs`,
`test_split_fields_last_keeps_double_spaces`,
`test_split_fields_single_target_trims_edges`,
`test_split_fields_trimmed_edges_exact_count`,
`test_split_fields_whitespace_only_line_yields_empty`,
`test_split_fields_tab_edges_trimmed`,
`test_split_fields_tab_edges_and_separator`,
`test_split_fields_newline_edges_trimmed`,
`test_split_fields_newline_inside_tail_kept`,
`test_split_fields_cr_is_content_not_ifs`,
`test_split_fields_cr_field_with_double_space_separator`,
`test_split_fields_run_before_last_field_is_consumed`) and
`safe/fdshell/tests/read.rs` (`last_variable_keeps_the_separator_text`,
`edges_are_trimmed_internal_separators_stay`,
`trim_applies_to_the_capped_text`, `newline_edges_trimmed_on_an_eof_read`).

## `read -p` gates on `isatty` of the fd it reads from, not on stdin (task #607)

bash writes the `-p` prompt only when the fd the `read` actually reads from is
a terminal — stdin, `-u <rawfd>`, or a resolved fd var — so a piped or
file-fed stdin, and a `-u 3` whose fd 3 is a file or a here-string, draw
nothing, while a `-u 3` opened on `/dev/tty` draws it. The gate sits on the
**resolved** source, so the fd var is resolved before the prompt is written
and its failure (a missing var) is the answer the user gets, with no prompt
emitted first. A fd var with no clone has no fd to test: nothing passes the
test, so the prompt stays unsaid — the same visible answer as the non-tty
branch, and consistent with `io::read_line`, which reads nothing from a
clone-less fd var.

Pins: `safe/fdshell/src/intercept/read/tests.rs`
(`run_read_prompt_stays_silent_on_a_pipe`,
`run_read_prompt_is_drawn_on_a_tty_fd_var`,
`run_read_reports_a_missing_fd_var_before_writing_the_prompt`,
`source_is_tty_a_clone_less_fd_var_is_not_a_terminal`,
`source_is_tty_a_fd_var_clone_on_a_pty_is_a_terminal`) and
`safe/fdshell/tests/read.rs` (`prompt_stays_silent_when_stdin_is_a_pipe`,
`prompt_stays_silent_when_stdin_is_a_regular_file`,
`prompt_is_drawn_when_stdin_is_a_tty`,
`prompt_stays_silent_on_a_tty_when_the_u_fd_is_a_regular_file`,
`prompt_stays_silent_on_a_tty_when_the_u_fd_is_a_here_string`,
`prompt_is_drawn_on_a_tty_when_the_u_fd_is_the_tty`). The tty rows use the
harness of
LESSONS: "Test tty-gated behavior from safe-crate integration tests via `script`";
an fd var's tty is reached in-process with `sys::pty::openpty()` instead,
which that entry allows for the fd-var case.

bash also treats the `-p` string as an **ordinary word**: the prompt-escape
decoder serves the four drawers (`PS1`, `PS2`, `PS4`, `PS0`) and nothing else,
so the operand goes through the normal word pipeline at parse time —
parameter, command substitution in both spellings, arithmetic, the escape-pair
fold, `IFS` splitting, glob — and that expansion runs
**whether or not the gate above lets anything be drawn**. fdshell expands the
operand and draws the field at its index, which is bash's answer; task #632 ran
the pipeline over the command's **whole** word list, so when the word splits the
first field is the prompt and the rest are names — `v="A B"; read -p $v x`
prompts `A` and stores the line in `B` in both shells. Pins:
`safe/fdshell/src/intercept/read/tests.rs`
(`run_read_draws_the_expanded_operand`,
`run_read_draws_the_first_field_of_a_split_operand`,
`run_read_expands_a_quoted_operand_and_keeps_its_glob_char`,
`run_read_reports_an_unbound_operand_and_runs_nothing`) and
`safe/fdshell/tests/read.rs` (`the_operand_word_expands_on_a_tty`,
`the_operand_slot_takes_the_first_field`,
`the_operand_expands_even_when_nothing_is_drawn`,
`a_nounset_operand_is_reported_and_runs_nothing`).

## A chunked reader that can stop mid-chunk needs a putback buffer, keyed by source identity (task #609)

`read` reads its source in `CHUNK`-sized `read(2)` calls and feeds every byte
to the line accumulator; when the line finishes — a newline, a `-d` delimiter
byte, or the `-n` cap — the shared loop stops, and every byte of that chunk
the line did not consume is gone. A pipe has no pushback, so those bytes
cannot be recovered: a second `read`, a `-n` cap, a `-d` split, a `-u` fd, or
a multi-line `while read` loses everything after the first line. bash keeps
them; the shell has to own the buffer too.

The mechanism: **drain the buffer before any syscall**, and
**put back what the line did not consume**. Drain-first carries both statuses
— a line completed by buffered bytes needs no syscall at all (bash answers
buffered bytes from its own buffer), while a line that is not complete still
reaches a syscall, so EOF is still learned from a `read` returning 0. The byte
that finished the line is the line's; the tail starts after it. Two
constraints shape the code: the shared loop takes two `&mut dyn FnMut`
arguments, so the pending buffer can be captured by only one closure (give it
to the reader, let the sink collect the tail into its own local, written back
after the loop), and a `-t` poll must not gate buffered bytes — they are
already in hand and bash answers them.

**Cross-invocation state needs an identity check, because descriptors get reassigned under a stable name**:
`exec <`, `exec 3<`, a heredoc `dup2`, a scope restore, `unset %f` followed by
number reuse, a close/reopen of a raw fd. Record the descriptor identity
(`fstat`'s `dev` + `ino`) when the bytes are stored and validate it on the
next read of that source — only when an entry exists, so the unbuffered path
pays no syscall — and drop the buffer on a mismatch (a failed `fstat` counts
as one: the descriptor was closed under us). Memory stays bounded by one
chunk's tail per source, so the accumulating side needs no cap. Key the buffer
by the source's identity, in two namespaces: the fd number
**as the script spelled it** (stdin is `"0"`, so `read x` and `read -u 0 x`
share one buffer the way they share bash's single fd-0 stream) and the fd
var's **name**, whose descriptor is cloned per call and can land on a
different number each time. The map rides the `ShellState` copy a forked child
inherits, matching bash. Residual, measured first: reopening the *same path*
keeps the same `dev` + `ino`, so fdshell keeps the tail where bash discards it
— not pinned.

Reassignment has two faces: **permanent** (`exec <`, `exec 3<`) drops the
buffer; a redirect scope's **temporary** `dup2` (here-string, heredoc, file)
parks the entry for the command's duration and returns it at restore,
**replacing** whatever the command stored under the key — after the restore
the fd is the descriptor the bytes belong to again, so a pipe-fed REPL's
redirected `read` leaves the parser's tail to the session (task #783; without
the park the identity probe drops the tail and the session ends there). The
read's own tail from the redirected source dies with the scope, that
descriptor closing with it; an fd-var-keyed buffer is never parked (a scope
never temporarily moves an fd var's per-call clone). The park is
`redirect/scope.rs` over `park_read_pending`/`unpark_read_pending` in
`state/read_pending.rs`; the take/store bookkeeping is untouched.

Pins: `safe/fdshell/src/state/read_pending/tests.rs` (store/take round trip,
an empty tail stores nothing, the namespaces stay separate, validate-discard
on a mismatch and on an unanswerable identity, the park/unpark round trip
replacing the key, the decimal fd key),
`safe/fdshell/src/redirect/scope/tests.rs`
(`a_scope_parks_its_target_fds_buffer_and_returns_it`,
`a_scope_over_an_unbuffered_target_parks_nothing`,
`a_failed_open_leaves_the_buffer_unparked`,
`two_nested_scopes_on_one_fd_return_the_entry_once`),
`safe/fdshell/src/intercept/read/tests.rs`
(`two_reads_on_one_pipe_answer_the_buffered_tail`,
`a_capped_read_leaves_the_rest_of_the_chunk_for_the_next_one`,
`a_delimited_read_leaves_the_rest_of_the_chunk_for_the_next_one`,
`two_reads_through_an_fd_var_answer_the_buffered_tail`,
`buffered_data_answers_before_the_timeout_poll`,
`a_reassigned_source_loses_a_stale_buffer`,
`stdin_two_reads_share_the_buffer_and_the_third_reports_eof`) and
`safe/fdshell/tests/read.rs` (`three_reads_from_one_file_get_the_three_lines`,
`a_capped_read_leaves_the_rest_of_the_line_for_the_next_one`,
`a_delimited_read_leaves_the_rest_of_the_line_for_the_next_one`,
`two_reads_on_one_u_fd_get_the_two_lines`,
`while_read_iterates_every_line_of_the_source`,
`a_reassigned_stdin_loses_the_stale_buffer`, and task #783's rows
`a_redirected_read_leaves_the_parsers_tail_to_the_session`,
`a_file_read_leaves_the_parsers_tail_to_the_session`,
`a_capped_here_string_read_replaces_its_tail_at_restore`,
`a_multi_line_file_read_leaves_the_parsers_tail_to_the_session`,
`a_heredoc_read_leaves_the_parsers_tail_to_the_session`,
`a_u_zero_read_leaves_the_parsers_tail_to_the_session`,
`two_redirected_reads_leave_the_parsers_tail_to_the_session`).

Cross-reference (do not merge):
LESSONS: "Two near-duplicate read loops diverge silently: one lost its `eof` flag"
(the shared loop this buffer plugs into — the read-to-EOF users stay
untouched, only the line path buffers) and
LESSONS: "Capping the shared line buffer caps the whole multi-line accumulation — and a capped reader must read in chunks"
(the same chunked-reader insight one level up: a chunk can end mid-line and
the bytes after a separator belong to the next line).

## A nameless `read` fills REPLY with the raw line (task #610)

No-name `read` is bash's extension over POSIX's ≥1-name rule. The value is the
line as the reader produced it — after backslash processing, delimiter removal
and the `-n`/`-d` stop — with **no** edge trim and **no** field splitting, so
`  a  b  ` arrives whole where one named target would be trimmed to `a  b`. An
explicit `read REPLY` is an ordinary target and *is* trimmed, so "no names"
must stay a distinct signal, not a synthetic `REPLY` target.

The empty-line rule is per kind: bash assigns at EOF (name or REPLY) and
assigns nothing on a timeout; fdshell's named half is pinned the other way
(`run_read_empty_data_eof`), so the kind split lives in `run_read`, not in
`split_fields` (whose `num_targets >= 1` invariant the caller now guarantees).
REPLY is an ordinary variable — same trace origin as named targets, not
exported.

Pins: `safe/fdshell/src/intercept/read/tests.rs`
(`run_read_no_targets_assigns_the_raw_line_to_reply`,
`run_read_no_targets_at_eof_assigns_empty_reply`,
`run_read_no_targets_timeout_leaves_reply_untouched`) and
`safe/fdshell/tests/read.rs` (`no_names_assign_reply_the_raw_line`,
`no_names_at_eof_clears_reply`,
`an_explicit_reply_name_is_trimmed_like_any_target`,
`reply_stays_out_of_the_child_environment`).

## `read` merges an IFS whitespace run with a delimiter it touches (task #158)

`read`'s field splitter follows bash's measured **read** answer (5.3.20),
which implements the POSIX merged delimiter: an IFS-whitespace run and at most
one adjacent non-whitespace delimiter, on either side, are together **one**
boundary — `IFS=' :'` answers two fields for `a : b` (`[a][b]`) — while each
other non-whitespace delimiter is its own boundary and keeps the zero-length
field between adjacent boundaries (`IFS=:` on `a::b:c` answers `[a][][b:c]`
for three targets, `:a:b` answers `[][a][b]`), and a delimiter at the very end
produces no trailing empty field. `split_word`'s pins keep bash 5.3.9's
**expansion** splitting, where a whitespace run before a delimiter does
**not** merge (`IFS=" ,"; a ,b` is three fields there); that divergence lives
on the whitespace side only, so the two implementations of the one rule are
tied by a cross-check pin on the shapes they share — no whitespace byte in
`IFS` — and the module docs of `read/words/split.rs` and `substitute/split.rs`
keep the pins mirrored without paraphrasing each other. An empty `IFS`
delimits nothing, and an `IFS` with no whitespace byte trims nothing: the
whole untrimmed line rides to the first target and the rest pad.

Pins: `safe/fdshell/src/intercept/read/tests.rs`
(`test_split_fields_colon_ifs_zero_length_field_kept`,
`test_split_fields_leading_delimiter_yields_leading_empty_field`,
`test_split_fields_no_trailing_empty_field`,
`test_split_fields_mixed_ifs_run_delimiter_run_merges`,
`test_split_fields_mixed_ifs_two_delimiters_keep_the_empty_field`,
`test_split_fields_empty_ifs_keeps_the_whole_untrimmed_line`,
`test_split_fields_default_ifs_newline_splits_multi_target`,
`test_split_fields_matches_split_word_on_pure_delimiter_ifs`) and
`safe/fdshell/tests/read.rs` (`colon_ifs_splits_the_line_for_three_targets`,
`colon_ifs_keeps_the_zero_length_field`,
`empty_ifs_keeps_the_untrimmed_line_for_the_first_target`,
`internal_newline_splits_under_the_default_ifs`).

## The shared lookup chain takes its arm set as data; each surface keeps its own wording, status rule and divergences (task #692)

One chain answers "what would the shell run for this name"
(`safe/fdshell/src/child/type_cmd/lookup.rs`), and the **arm set is data** the
caller passes, in its own order: `type` passes the full order — alias,
function, keyword, dispatch table, fd variable, `PATH` — and `command -v`/`-V`
passes the name-lookup subset, function, keyword, dispatch table, `PATH`. The
two arms the subset drops are measured facts, not taste: bash answers no alias
for `command -v` (its `-c` run of `alias ll=echo; command -v ll` prints
nothing at rc 1, and only the interactive shell answers the alias), and an fd
variable is not a command. A second scanner for the second surface is what
drifts.

What stays with each surface is its wording, its status rule and its
divergences, so the chain answers with a class tag and the payload the full
set needs, and never prints: `-v` prints the name itself for the function,
keyword and builtin classes and the resolved path for a `PATH` name, and
prints **nothing** for a miss, while `-V` prints `type`'s lines and the house
not-found report; the status is 0 if at least one name was found, 1 if none, 0
with no operand (POSIX XCU `command`, measured). The option word is judged at
the parse layer on the word **as written** — the rule of

LESSONS: "A name rule has two layers: the parse keywords judge the word as written, the runtime builtins judge the operand"

so a quoted spelling counts and a word arriving from an expansion does not;
that divergence is README's, not the chain's. The renderer has **no arm** for
the two dropped classes — they land in the name-itself arm together — because
an arm this surface's set can never yield is an unkillable mutant: the set is
the guarantee, and the pin of the set is the pair that must stay unanswered.

Pins: `safe/fdshell/src/child/type_cmd/lookup/tests.rs`
(`the_command_set_excludes_the_alias_and_variable_arms`,
`the_command_set_answers_its_own_arms`, `an_arm_set_orders_what_it_includes`,
`the_full_set_answers_every_arm_in_order`),
`safe/fdshell/src/child/command_cmd/tests.rs`
(`the_option_words_answer_the_name_lookups`,
`the_status_rule_is_any_found_zero_none_one`,
`the_no_option_form_runs_the_name_through_the_table`,
`an_option_in_any_later_position_is_a_name`), and
`safe/fdshell/tests/command.rs` (`command_v_option_is_silent_on_not_found`,
`command_v_option_status_is_any_found_zero_none_one`,
`command_v_option_prints_verbose_lines`,
`the_option_word_is_judged_on_the_word_text`,
`command_v_option_does_not_answer_aliases`); `type`'s existing pins in
`safe/fdshell/src/child/type_cmd/tests.rs` are the extraction's behaviour
test.

## The option-word grammar is said once; the spec is data and each surface keeps its meanings, status and wording (task #694)

One grammar decides which leading words of a list are options
(`safe/fdshell/src/optparse.rs`): a word of accepted letters, a **cluster**
read letter by letter, `--` ending the options *and being consumed*, a lone
`-` that is data, and the first non-option word starting the operand list. The
spec — the letters of bash's optstring, the name in front of both message
lines, and the usage line bash renders from that same optstring — is data the
surface passes, so the table and its message cannot drift. A second parser for
the second surface is what drifts.

Four readers share the one boundary: `command`, `type`, the `getopts`
intercept (`safe/fdshell/src/intercept/getopts/scan.rs`), which already made
this word decision and now asks `word_class` at the word head instead of
saying the same lines again, and `unset`'s detector
(`safe/fdshell/src/parse/detect_keyword/unset.rs`). The **letters** layer is where the surfaces
legitimately differ — `getopts` reports an unknown option and continues (task
#590), while an answering builtin stops at it with bash's usage pair at status
2 — so the kernel returns the decision (`Rejected { letter }`, naming the
letter because bash's message for `-px` says `-x`) and each surface keeps its
meanings, its wording and its status; the kernel assembles the message from
the spec and never prints it.

The fourth reader is a **parse-level keyword**, and it is the one that tests
*where the report lives*. A rejection at the parse layer is a whole statement
and stops the script, where bash prints its pair and runs on (task #290), so
`unset`'s detector stays infallible and carries the scan's `Outcome` in the
parsed line: the run arm writes bash's pair at status 2 and the conflict line
at status 1, and removes nothing. The keyword's quoted option word is the
option like every other reader's — the tokenizer has already removed the
quotes, and bash's `internal_getopt` runs after quote removal too.

The word list is an argument because the two spelling layers hand in different
lists —

LESSONS: "A name rule has two layers: the parse keywords judge the word as written, the runtime builtins judge the operand"

— `command` judges its option at the parse layer on the word as written and
`type` on the expanded operand, so a quoted spelling counts in both and an
expansion only in the second. The same shape of rule as

LESSONS: "The shared lookup chain takes its arm set as data; each surface keeps its own wording, status rule and divergences"

Pins: `safe/fdshell/src/optparse/tests.rs`
(`word_class_names_the_three_sides`,
`the_grammar_reads_the_leading_option_words`,
`a_cluster_is_read_letter_by_letter`, `the_letter_set_belongs_to_the_surface`,
`the_terminator_is_consumed_and_the_lone_dash_is_not`,
`options_stop_at_the_first_operand`,
`the_empty_list_has_no_letters_and_no_operands`,
`the_two_layers_hand_in_their_own_lists`, `the_message_is_bashs_pair`); the
surfaces' grammar rows in `safe/fdshell/src/child/command_cmd/tests.rs`
(`the_grammar_reads_clusters_the_terminator_and_the_unknown_letter`,
`the_invalid_option_pair_reaches_the_redirected_stderr`) and
`safe/fdshell/src/child/type_cmd/tests.rs`
(`the_grammar_decides_the_status_on_both_answers`,
`an_unknown_letter_is_bashs_status_two`); and the binary rows in
`safe/fdshell/tests/command.rs` (`an_option_cluster_is_read_letter_by_letter`,
`the_terminator_ends_the_options`,
`an_invalid_option_is_bashs_pair_and_the_script_continues`) and
`safe/fdshell/tests/type_cmd.rs` (`t_option_prints_bashs_one_word_per_class`,
`a_option_answers_every_arm_of_the_set`,
`clusters_the_terminator_and_the_spelling_layer`,
`an_invalid_option_is_bashs_pair_and_the_script_continues`,
`the_letters_beyond_t_and_a_are_recognized`); the keyword reader's rows in
`safe/fdshell/src/parse/detect_keyword/unset/tests.rs`
(`the_option_words_are_scanned_before_the_targets`,
`a_rejected_letter_leaves_the_operand_list_empty`) and
`safe/fdshell/tests/unset.rs`
(`each_option_letter_reaches_its_own_namespace`,
`an_invalid_option_is_bashs_pair_and_the_script_continues`,
`the_function_and_variable_options_together_are_a_conflict`,
`the_option_scan_stops_at_the_first_operand`,
`a_quoted_option_word_is_the_option`).

A fifth reader takes the boundary but **not** the letter walk, and that split is
the rule: an optstring with `:` entries cannot be read by `optparse::scan`, which
judges every byte behind `-` as a letter, so `-n1` would reject `1` — a value
letter's operand is the rest of the word, consumed before the next letter is
judged. `read` keeps its own letter loop on `word_class`
(`safe/fdshell/src/intercept/read/flags/parse.rs`), and its two `internal_getopt`
complaints are run-time pairs at status 2, never error reports, so the parse
answer is an outcome the caller reports exactly as `unset`'s detector does. The
message skeleton stays in the grammar layer (`rejected_message`,
`missing_operand_message`): the surface owns the meanings and the status, the
layer owns the wording, per LESSONS: "The shared lookup chain takes its arm set
as data; each surface keeps its own wording, status rule and divergences".

The `--help` word is the same word-start rule at the letter layer (task
#779): bash's `internal_getopt` answers it only at a word start (`sp == 1`),
before any letter walk, after accepted option words alone. The grammar
therefore returns `Outcome::Help` from the option-word arm before judging
letters, gated by a `help` body on the spec, so a rejected letter, a data
word, `--`, or a value letter that consumed the word all keep it from being
help; `getopts` has no optstring of its own and checks its first field only.
The first line is assembled from the spec's name and usage, so it cannot
drift from the pair's usage line.

Task #875 carries the same rule to the surfaces that keep their own
option walks: `safe/fdshell/src/help_scan.rs::at_word_start` walks the
leading words with the surface's letter set, consuming a value letter's
next word (so `printf -v --help` is the variable, not help, and
`hash -p /tmp --help` is help), and returning `false` on a rejected
letter, a data word, `--`, or a long option, so the surface's own answer
stays in charge. One measured exception rides a `kept_value_letters`
parameter: bash's `set -o` consumes a normal name word but keeps a
`--help` next word as help (`set -o foo --help` and `set -o --help`
both answer the documentation). `set` alone takes the signed spelling
`safe/fdshell/src/help_scan.rs::at_word_start_signed`: `+` option words
walk like `-` ones, including the kept-value rule for `+o`. Bodies live
in a sibling `help.rs` next to each surface, verbatim from bash 5.3.20,
and every carried surface answers stdout at rc 2 with empty stderr;
`local` bypasses its in-function gate only for a first-word `--help` —
`local -p --help` outside a function answers the gate error at rc 1.
`getopts -h` joins the rule as the invalid-option pair on stderr at rc 2
(the call carries no optstring yet), not the bare usage line. Pins:
`safe/fdshell/src/help_scan/tests.rs`,
`safe/fdshell/tests/help875.rs::help_bodies_are_bashs_verbatim_at_rc_2`,
`::help_after_an_accepted_option_word` and
`::local_help_bypasses_the_gate_only_as_first_word`.

Pins: `safe/fdshell/src/optparse/tests.rs::the_missing_operand_message_shares_the_pair`,
`safe/fdshell/src/intercept/read/tests.rs::test_parse_flags_glued_values` and
`safe/fdshell/tests/read.rs::glued_short_options_are_parsed`.

## A stat surface carries both halves of every timestamp a primary orders (task #689)

bash orders timestamps lexicographically on `(sec, nsec)`, strictly:
`-nt`/`-ot` compare mtime against mtime (task #611) and `-N` compares mtime
against atime — true when the file was modified since it was last read. The
kernel keeps nanoseconds, so a surface carrying only the seconds half cannot
answer either family, and a comparison that carries only one half ties a
same-second pair. `unsafe/sys/src/stat.rs::FileStat` therefore carries
`atime`/`atime_nsec` beside `mtime`/`mtime_nsec`, and `to_filestat` fills all
four from one `libc::stat`: every entry point (`stat`, `lstat`, both `fstat`s)
hands the shell the same pair, so the `%fd` form rides it for free and no
per-op plumbing is needed.

The comparison lives in `safe/fdshell/src/child/test/filetest.rs::stat_test`
as `(l.mtime, l.mtime_nsec) > (r.mtime, r.mtime_nsec)` — strict, both halves
taking part. Strictness is the whole rule: an equal pair is false, so a `>=`
mutant survives unless a row pins equal timestamps on both halves.

Pins: `safe/fdshell/src/child/test/tests.rs::modified_since_read_primaries`
(both answers of each half; the equal row kills `>=`, the seconds-versus-
nanoseconds pair pins the lexicographic order) and
`modified_since_read_on_paths_and_fd_vars` (the real entry point, both
spellings, the `%fd` form);
`safe/fdshell/tests/test.rs::modified_since_read_primary_matches_bash` (the
bash-measured rows);
`unsafe/sys/tests/utimensat.rs::stat_reports_both_halves_of_the_mtime` sets
**distinct** atime and mtime so a field swap in `to_filestat` fails.

The measurement caveat is the mount's atime mode: a freshly created file's
atime/mtime relation is the filesystem's (relatime ties them at creation), so
that one integration row derives its expectation from `std`'s own `stat`
instead of pinning it —
LESSONS: "Verify bash's real output before pinning a test, not the task text".

## `set` walks the whole word list: the operands are the words behind the option words (task #249)

fdshell's `set` used to claim its forms one word at a time — `--`, `-o`/`+o`,
`-x`/`+x`, `-F`, `--stdout-capture-limit`, then the first-word cluster — and let
every other word fall through to the external lookup. bash's `set_builtin` walks
the **whole** list, and what it walks is a shape rule, not an arm list:

- `--` ends option parsing and **skips its own word**: the words behind it are
  the operands, and a bare `set --` clears the positionals.
- A lone `-` ends option parsing **after clearing xtrace and verbose** (measured
  bash 5.3.20: `set -x; set -` → `[$-]` `[hBc]`); the words behind it are
  operands. A lone `+` is a pure no-op and parsing **continues**. Measuring "no
  flag change" on a fresh shell hides the clearing: set `x` first.
- The first **signless** word ends option parsing and **is** the first operand;
  every word behind it stays an operand (`set -e foo -x` → two operands, and the
  `-x` is not a flag).
- Inside a sign word, `o` is bash's `-o` mechanism: it consumes the **next word**
  as the option name, so `-o NAME`, `-eo NAME` and `-oe NAME` are one shape. The
  word is consumed only when it is non-empty and not sign-shaped; otherwise bash
  prints the option list and the byte loop continues consuming nothing
  (`set -o -e` lists, then applies `-e`).
- Bash validates the whole word list before applying any of it, so `set -e -z`
  applies nothing. The parse is therefore pure — it touches no state — and its
  error outranks the `builtin`-keyword error.

Two consequences are worth keeping. The operand words run the **same** pipeline
`set --` has always used (expand, IFS-split, glob), so `$_` is the last
**expanded** word on every operand form — which is what let the `set --` arm's
own `$_` store and the frame's `set --` skip retire: one rule, one site. And a
flag word is expanded **before** `set` runs in bash, so the flags of the same
command do not govern its own operands (`set -u $undef` answers rc 0 there); the
substitution therefore runs before the flags are applied.

The probe trap: `$_` is usually probed as `echo "$_"`, and `echo` eats its own
`-e` when `$_` is `-e` — `set -e; echo "$_"` prints the flag, not the word. Use
`builtin echo "[$_]"` or `printf "[%s]\n" "$_"`; every `$_` row in
`safe/fdshell/tests/last_arg.rs` is quoted for that reason.

Pins: `safe/fdshell/tests/set_opts.rs`
(`operands_after_flags_rebind_the_positional_parameters`, `bare_words_are_operands`,
`multi_word_flag_lists_apply_every_word`, `dash_o_works_inside_a_cluster`,
`lone_sign_forms_are_accepted`),
`safe/fdshell/src/intercept/set_scan/tests.rs`
(`dashdash_ends_option_parsing`, `lone_dash_clears_xtrace_and_verbose`,
`lone_plus_changes_nothing`, `signless_word_is_the_first_operand`,
`o_consumes_the_next_word_as_a_name`, `o_consumes_one_word_per_byte`,
`first_word_forms_are_claimed_only_at_word_zero`,
`unknown_byte_aborts_the_whole_walk`),
`safe/fdshell/src/intercept/set_short/tests.rs::the_o_byte_is_a_name_item`,
`safe/fdshell/src/intercept/tests.rs::try_intercept_set_handles_every_form`,
`safe/fdshell/tests/last_arg.rs::set_operand_forms_update_last_arg_expanded`,
`safe/fdshell/tests/xtrace.rs::set_dash_x_traces_commands_on_stderr`.

## The letters' meanings are the surfaces'; the exclusive pair is a flag machine and the arm set is data (task #704)

The grammar decides which leading words are options and never what a letter
means (`safe/fdshell/src/optparse.rs`) —

LESSONS: "The option-word grammar is said once; the spec is data and each surface keeps its meanings, status and wording"

— so the meanings live with the surfaces that own them, and a second parser for a
second surface is what drifts. Two measurements fix the shape of those meanings.

**The exclusive letters are a flag machine and the last letter wins.** `type`'s
`t`, `p` and `P` overwrite one another while `a` and `f` add
(`safe/fdshell/src/child/type_cmd/mode.rs`), which is why `type -tP ls` answers
the path and `type -Pt ls` the word `file`, and why `type -Pt echo` answers
`file` for the *`PATH`* match: `t` clears `PATH_ONLY`, not `FORCE_PATH`. Reading
the letters as independent booleans (`letters.contains(&b't')`) answers both
clusters alike, and only the cluster rows tell them apart. `-f` is **not** "the
table arms": it drops the function arm alone (bash's `CDESC_NOFUNCS`), so the
keyword, builtin and alias still answer and `type -f f` is `type: f: not found` at
rc 1 — the general status rule, not an `-f` path. `-p` answers the path arm only
and a miss is silence, and `-P` forces the lookup.

**The arm set is data over the one chain.** `-P` selects `[Arm::Path]` alone and
`-f` drops the function arm, both selections over the same `lookup.rs` chain, so
no second scanner answers the second meaning —

LESSONS: "The shared lookup chain takes its arm set as data; each surface keeps its own wording, status rule and divergences"

The render shape belongs to the wording layer (`safe/fdshell/src/child/type_cmd/render.rs`):
the word, the path alone, the line — and the miss is silent for the first two.

**`command -p` searches `confstr(_CS_PATH)`, not `$PATH`.** bash's `CMD_STDPATH`
is that `confstr` string (`unsafe/sys/src/env.rs::cs_path`), with `/bin:/usr/bin`
the POSIX minimum standing in for a platform that reports none, and the search is
the same strict machinery with the list as data
(`safe/fdshell/src/exec/search/stdpath.rs` reusing
`safe/fdshell/src/exec/search/path.rs`'s loop). The builtins table answers first
and the miss is bash's runtime line at 127
(`safe/fdshell/src/child/command_cmd/stdpath.rs`); bash bypasses its hash table
under this mode and fdshell consults none, but bash *inserts* what it finds where
fdshell leaves the table alone — the standing divergence.

## An arity guard is a word-consuming parser too: count the data words, not the tokens (task #708)

`break > f`, `continue > f` and `return > f` were parse errors, because each
keyword's "takes at most one argument" guard counted the operator word as an
argument. The guard and the operand scan read the same statement, so the guard
must read the same word list: `parse::statement_redirect`'s **data words**, with
the redirect words left to the owners. Counting raw tokens makes every
redirection an extra argument, and the arity check then fires on a statement that
has none. The generalisation is the lesson: an arity guard is a word-consuming
parser, and it inherits the same classifier as the operands it guards.

The run side is the statement family's scope, behind one pre-match helper in
`safe/fdshell/src/run_dispatch/loop_ctl.rs` so the three arms cannot forget it.
Three facts the family settles, which this entry cites rather than repeats:

- the `<<` arm stays out of the classifier — the detectors run before the
  here-doc collector, so `break <<EOF` keeps its `LoopCountInvalid` at rc 1 where
  bash feeds the body at rc 0. Rule:
  LESSONS: "A statement of redirections **is** a command"
- the `&>`-family **pidvar** answer carries no redirect list, so `break &>&job`
  stays word data by design (bash's own answer for that spelling is a syntax
  error), and a quoted operator word stays data through the owners' mask gate;
- the open's failure scope is inherited from `run/failing/special.rs::SPECIAL`, not
  re-decided at the arm: the top level aborts, which `bash --posix` agrees with,
  and a function frame propagates a body's own report rather than converting it —
  the opposite of what `run/failing.rs::run_special` gives `unset`/`umask`.

Pins: `parse/detect_keyword/tests.rs`
(`a_control_statement_carries_its_operand_and_its_redirect`,
`every_redirect_arm_is_taken_by_the_control_statements`,
`the_control_statements_keep_the_owners_mask_gate`),
`parse/tests.rs` (`a_break_statement_carries_its_count_and_its_redirect`,
`a_continue_statement_carries_its_count_and_its_redirect`,
`a_return_statement_carries_its_status_and_its_redirect`) and
`tests/redirect_scope.rs` (the scope and restore rows, the arm rows, the abort
scope and the divergent rows).

## A write_all that breaks on 0 reports success with data dropped

`write` returning 0 for a non-empty buffer is observable on special
files (POSIX), so a loop that `break`s on `n == 0` and returns `Ok(())`
silently drops the unwritten bytes — a 0-write is a `ZeroWrite` error,
never a `Never` invariant. The two fd types' `write_all` loops were
duplicated near-identical shapes, so the fix shares one closure-based
loop (`unsafe/sys/src/write_all.rs::write_all_with`) that also retries
`EINTR` (handlers install without `SA_RESTART`, and a partial count is
already retained in `remaining`, so resuming is always sound). Pins:
`unsafe/sys/src/write_all/tests.rs::zero_write_on_non_empty_is_error`,
`unsafe/sys/src/write_all/tests.rs::eintr_retries_then_full_write`,
`unsafe/sys/tests/syscall_error.rs::display_zero_write`.

## A `select` menu shows once, not per iteration — and the `rows == 1` swap is load-bearing (task #870)

Bash's `select` reprints its numbered menu only on the first iteration
and after an empty line: `KSH_COMPATIBLE_SELECT` is always on in 5.3.20,
so after each body run `show_menu` is 0 unless the body left `REPLY`
set and empty. A first implementation that reprinted the menu every
iteration matched bash on stdout, `REPLY` and status but diverged on
stderr on every second iteration — the byte stream is the oracle, not
the body's output. The layout itself follows bash's `print_select_list`
exactly: `cols = COLS / max_elem_len` (at least 1), `rows = ceil`,
`cols = ceil(list_len / rows)`, then the `rows == 1` swap to one entry
per line — without the swap a 2-item list renders side-by-side instead
of stacked, and the plan's "≤10 entries, one per line" guess (measured:
10 items at `COLUMNS=80` give 2 rows) is wrong. `COLUMNS` and `PS3`
are re-read on every print, like bash's `default_columns` call inside
`select_query`. Pins: `run/select_run/menu/layout/tests.rs::layout_follows_bashs_column_rule`,
`tests/select.rs::valid_choice_runs_the_body_and_the_menu_shows_once`,
`tests/select.rs::body_clearing_reply_redisplays_the_menu`,
`tests/select.rs::menu_columns_at_columns_40`.

The name slot is the same check for `for` and `select` (extracted to
`parse/name_slot.rs`, one owner for the `%fd`-array exemption and the
operator-word rule), so a `select` name is judged exactly like a `for`
name — including the house leniency that `select; do` parses with var
`;` because the `;` token is a slot word, not a missing name. Pins:
`parse/select_block/tests.rs::a_semicolon_slot_parses_like_for`,
`parse/select_block/tests.rs::a_percent_fd_name_is_rejected`.
