# Expansion and quoting

## Positional parameters: the deque is `$1..$N`, and `$0` is a separate parameter

`state.positional` holds only `$1..$N` (`get(idx - 1)`); `$0` is
`state.program_name`, never touched by `set --`, functions, `source`, `shift`.

- CLI numbering already matches bash argv; do not re-base seeds.
- `-c 'echo $0' a b` diverges (fdshell keeps extras as `$1..`; README).
- Script mode pops the path into `$0` only for `Origin::File` (not `--fd N`).

## The splice word's length **is** the word path's name-run cap

To reuse the word path, pass a word of exactly the reference's length with an
all-`Unquoted` mask (`substitute/arg/arms.rs` caps at `region_len - 1`):
arithmetic's `$1` is a two-byte word (#517, #762), and `${…}`, `$*`, `set -u`
come free.

Pins: `safe/fdshell/src/arith/tests.rs::arith_unbraced_specials_splice_like_the_word_path`,
`safe/fdshell/tests/arith.rs::arith_unbraced_specials_match_bash_on_every_surface`.

## A POSIX `[[:class:]]` inside a bracket carries its own `]`, so the class must be recognized before the span is closed

`glob/match/bracket/span.rs` must skip `[:name:]`'s inner `]`, in lockstep with
`bracket/class.rs::class_contains`, which returns `Option<bool>` (`None`:
unknown class, literal bytes as in bash).

## Word 0 is a substitution surface: expand it once, in the parent, and gate on raw text

`run/cmd.rs::run_cmd` expands word 0 before every lookup (#268);
`command_word::expand` borrows when there is nothing to do.

- Gate on raw bytes (`fields::has_trigger`, `passes_through`), not the mask:
  `"$(echo echo)"` runs.
- Never fold before substitution (`'\$HOME'` would expand).
- Glob once, in the parent.
- `CommandLine::command_quoted` keeps a quoted empty name as one field.
- Later fields are re-injected single-quote encoded
  (`command_word/args.rs::quote_encode`).
- Apply a scoped `NAME=v` prefix around the expansion (`IFS=:` split diverges).
- Pin the report, not just rc (`err.contains("\"\"")`).
- Pipeline stages decide once, in `child_main` (#481, #381): function, both
  builtin tables, `PATH`. The stage carries its own text
  (`parse/cmdline/stage.rs`); `intercept::try_intercept` owns trace and `$_`;
  the fork discards mutations. `timeout` stays external.

Pins: `safe/fdshell/tests/cmd_subst.rs::word0_scoped_ifs_divergence`,
`safe/fdshell/tests/pipeline.rs::a_function_stage_runs_the_function`,
`::an_intercepted_stage_runs_the_intercept_table`,
`parse/pipeline/stage/tests.rs::a_command_stage_carries_its_own_text_slice`,
`tests/group.rs::the_group_runs_as_a_pipeline_stage`,
`safe/fdshell/tests/heredoc.rs::function_body_heredoc_shapes_that_stay_divergent`
(#186, #190, #433, #490).

## A parent-side intercept's words are a substitution surface: expand before borrowing the state

`intercept/hash_cmd.rs::run_hash` uses `substitute::substitute_args` (#279).

- Expand **before** `cell.borrow_mut()` (the expansion re-borrows and forks).
- Table keys must equal what `launch.rs::prehash` stores.
- Parse options on expanded fields; zero fields is the bare listing.
- fdshell's `hash` extensions over bash are pinned (#375). Usage and
  `failglob` errors abort the run (#179).
- Unit rows pass real masks (empty means quoted); glob rows run in a `Scratch`
  CWD (`run_in`).

## An intercept's operand is a substitution surface, and the raw word decides the fdshell-only forms (task #284)

`intercept/cd.rs::run_cd` expands, then hands `crate::cd::cd` a `CdTarget`
(`Home`/`OldCwd`/`Var`/`Path`).

- Expand before borrowing.
- `%name` is decided on the **raw** word and skips the pipeline (which would
  give the fd number); strip `%` once (#371).
- `-` fires on the **expanded** field; `./-` reaches a directory named `-`.
- 0 fields is `$HOME`; 2+ is "too many arguments".
- Pipeline policies (globs, quoting, folding) apply unchanged.
- `cd` is not strict-banned; do not probe strict with `$( … )`.
- Options parse on expanded fields (`intercept/cd/options.rs::operands`, #380):
  `--`, `-L`, `-P`, `-e` only, whole words; `-@` rejected.
- Mask twin is the `'…'` encoding, not all-`true`. Directory-moving unit rows
  run in `child_test`.

Pins: `cd/tests.rs::cd_path_dash_opens_the_literal_dir`,
`intercept/cd/tests.rs::target_consumes_the_accepted_option_words`,
`::target_reports_an_unaccepted_option_word`, `tests/cd_expand.rs`
(`cd_parses_the_accepted_option_words`, `cd_last_arg_is_the_expanded_field`,
#376), `cd_to_self`.

## Word patterns have no `FNM_PERIOD` rule

Pass `dotglob = true` to `match_component` from
`substitute/param_op/pattern.rs`; pin a leading dot.

## The nounset rule is operator-family-dependent, the indirect rule is not

Only the `set -u` bail is family policy (flag into `resolve/param_value.rs`):
pattern operators bail; colon **and bare** operators (`-`, `+`, `=`, `?`) are
exempt (`?` bails only when unset, "parameter not set").

- `!name` is resolved once (`indirect_target`/`indirect_value`). An
  unresolvable reference is rc 1 in every family; `:=` writes the target.
- An invalid target name is `InvalidVariableName` on read, colon and write
  faces (#260).
- `$!` (empty indirect name, #742, #784) goes through `bang_value`; `${!!}` is
  bad substitution. `#`/`?` right after `!` is a name byte; `%` is not.
- `${#!v}`: #173.

Pins: `tests/unset_expand.rs::empty_indirect_name_with_a_pattern_operator_rows`,
`safe/fdshell/tests/colon.rs`.

## The pattern's quote mask is the word's mask slice

Mask index is `content_start + name.len() + op.word_offset()` (1 for `#`/`%`,
2 for `##`/`%%`). Quoted bytes are literal, including in assigned values
(#217). A word with a trigger uses the pipeline's **output** mask (#174). Bind
the probed variable in tests. Pins:
`tests/pattern.rs::quoted_pattern_byte_in_an_assignment_value_stays_literal`,
`::the_matcher_sees_the_output_mask`.

## `printf` emits no trailing newline and `echo` drops empty unquoted words

Pin empty expansions as `rN=<expr>; printf "[%s]" "$rN"`.

## A word list that must keep per-word provenance expands **word by word**

`expand.rs::expand_for_words` calls `substitute_args` per word to keep mask,
quoted flag and provenance (`run_origin::has_cmd_subst` on the source). Hold no
`RefCell` borrow across it.

## Command-substitution output takes its split protection from the word's quote mask

Unquoted: `split_word(&out, &[], &ifs)`. Fully quoted: one field. Never key on
the per-word `quoted` flag (#216). In `IFS` pins quote the value inside the
body; use `printf %b` for TAB and several commands for newlines.

## A command-substitution form belongs in the argument pipeline, not in a per-surface arm

One arm in `substitute/arg.rs` (`cmd_subst::run_and_capture`,
`mask::push_expanded`) serves every surface; per-surface arms diverge (#216,
#220). Use a helper (`substitute/backtick.rs`) to stay within size budgets.

## Field splitting is an expansion-only rule; a text-comparison proxy for "did it expand" is unsound

Literal bytes never split. Never infer expansion from text or length; track it.
It is now byte provenance (`substitute/origin.rs`, #222): only expansion output
splits; tilde and the literal `%` fallback (#252) record nothing. An output
flag is cleared by the callee and its negative test starts `true`. Keep
`split_word`'s `trailing` flag except in the final flush.

Pins: `equal_length_expansion_of_*`,
`expansion_with_space_still_splits_on_default_ifs`,
`delimiter_then_trailing_whitespace_merges`.

## A positional parameter is a parameter, not a variable name

One `positional_value` serves bare and braced reads. A digit run never falls
through to variables (`env 4=x`; test with such a name in the environment). The
write arms (`:=`, and the array `:=`, #764, for `[@]` and `[idx]`) refuse
specials and digits, guarding before the push; a registered `RANDOM` is
excluded (`is_param_name(name) && !random_claimed(name)`). Read faces keep the
store answer. Indirect targets resolve through the parameter layer (#260).

Pins: `tests/unset_expand.rs::indirect_target_naming_a_parameter_resolves`,
`tests/arrays.rs::the_special_names_keep_the_store_answer_and_refuse_the_slot`,
`src/substitute/array_fields/op/tests.rs::the_assign_arm_refuses_a_parameter_name`.

## Special parameters render values, so the shared lookup returns owned `ShortCStr`s

The nounset flag stays a lookup **parameter** (family policy). In
`colon::assign` end the shared borrow before `set_var`.

## A digit run that overflows keeps the pinned `TooLarge` bail

Braced `${999…}` is rc 1 (bash 0; README, `tests/herestring.rs::here_string_expansion_failure_is_reported`).
Bare `$999…` is `$9` plus literals (#762). Check each path's pinned rc before
sharing a helper.

## A value substituted with an empty mask folds quoted escape pairs as unquoted

Assignment surfaces (`run_env::expand_one`,
`run_dispatch/assign_str.rs::set`, `intercept/exports/expand.rs::expand_value`)
use the value's own mask (`Assign`, offset `name.len()+1` only in
`parse::envassign::value_mask`; short masks pad unquoted). The mask affects
folding only, never splitting. Pins need differing masks (`x="a\ b" y=b\ c`).
Pins: `parse/tests.rs::test_token_mask_is_parallel_to_the_word`,
`tests/env_assign.rs::single_quoted_value_is_mask_independent`. `export`: #667.

## No substitution surface takes an empty mask: the mask travels with the text

Check: `grep -rn "substitute_arg.*&\[\]" safe/ --include=*.rs | grep -v tests`
prints nothing.

- One owner per offset: `parse::here_string::word_mask` (`prefix + 3`;
  `has_attached_word`), `parse::envassign::value_mask`/`value_spans`.
- Bodies are all-quoted; continuations removed in `parse/heredoc/strip.rs`,
  pairing backslashes left to right. `<<<""` keeps the empty mask.
- Tilde gate stays in `substitute/tilde.rs`: any quoted byte in the prefix
  (through the first `/`) suppresses it (#269, #281).
- Zero-byte pairs have no mask bit, so `spans` travel with every mask (#321,
  #571 via `region_scan/brace.rs::scan_brace_spans`), index 0 included.
  Synthesized masks pass `&[]`. Pin span offsets on raw lists.
- `HOME` is read by `ShellState::var_value` only (#282; also bare `cd`,
  `cd.rs::cd_home`). `HOME=` gives `/x` (bash, not POSIX); nounset never fires
  on `~`; prefix timing is unchanged. `PATH` likewise (#738,
  `exec/search/path.rs::search_path`).
- Joined words join masks and spans in one loop (`semi::try_join_masked`).
- Measure; do not infer fdshell's column.

Pins: `io_number_prefix_shifts_the_attached_test`,
`here_string_word_protected`,
`parse_here_string_prefixed_bare_form_takes_the_next_word`,
`parse_here_string_prefixed_word_mask_is_shifted_by_the_prefix`,
`parse::semi::tests`,
`here_string::tests::word_spans_slice_at_the_operator_offset`,
`parse::tests::test_env_assign_value_spans_slice_at_the_equals`,
`tests/quotes.rs::quoted_leading_tilde_is_literal`,
`tests/case.rs::case_word_and_pattern_keep_the_zero_byte_quote_span`,
`safe/fdshell/tests/path_search.rs`.

## The quoted-empty rule must not fire on a fully quoted whole-word `$@`: bash's `"$@"` *is* the positional word list

In `substitute/words.rs` skip the empty word when
`fully_quoted(mask) && !is_star` (mask, never the `quoted` flag). Pin the
triple for no positionals: `"$@"`→0, `"$*"`→1, `""$@`→1. Probe with `echo $#`
or `tests/bins/arg_print.rs`, not `printf`. Measure a surface's own pipeline
before probing through it (#284). Pins:
`substitute/tests.rs::fully_quoted_dollar_*`,
`tests/wordsplit.rs::fully_quoted_dollar_at_*`.

## A bare name is capped at the quote region of its trigger byte

`limit = mask::region_len(mask, idx).saturating_sub(1)`, taken before the arm
peeks. Missing bits mean unbounded (unquoted).

- `limit == 0`: the `$` is literal, consumes nothing, `expanded` stays set. All
  arms share `dollar::region_ends_at_dollar`, called first (#286, #384),
  including `substitute/fields.rs`'s `$@`/`$*`.
- Adjacent regions need `MaskBit::QuotedStart` (#285), minted only by
  `parse/token/mask.rs` (`push_masked`, `push_masked_run`). Derived masks use
  `MaskBit::from_quoted`; only `region_len` reads three states.
- Glue a literal to a bound name prefix in pins.

Pins: `region_len_measures_the_trigger_byte_region`,
`region_len_stops_at_the_next_region_start`, `bare_dollar_marks_expansion`,
`substitute/tests.rs::positional_at_region_end_is_literal_and_consumes_nothing`,
`tests/quotes.rs` (`locale_family_digits_obey_the_region_cap`,
`special_parameter_arms_obey_the_region_cap`,
`adjacent_quoted_regions_end_the_name`).

## `dollar_subst`'s digit arm is load-bearing: a name arm that also accepts digits is not its equivalent

Deleting the arm in `substitute/dollar/name.rs` breaks `"$1a"` (the name arm
reads `1a`). An unbraced positional is one digit (#762). A catch-all does not
make an arm redundant; claim equivalence only after a probe corpus, with the
name byte **inside** the region.

Pins: `tests/positional.rs::positional_digit_run_ends_at_a_name_byte`,
`::unbraced_multi_digit_is_one_digit_plus_literals`,
`src/substitute/tests.rs::dollar_multi_digit_is_one_digit_plus_a_literal`,
`tests/quotes.rs::locale_family_digits_obey_the_region_cap`.

## `$@` has two join rules, selected by the trigger byte's quote bit

- Splitting path: unquoted `$@`/`$*` join with the first `IFS` byte; quoted
  `"$@"` emits word boundaries only. Empty-`IFS` unquoted diverges.
- Non-splitting surfaces use `Join::Text` (#288): `$@` space-joins, `$*` uses
  the first `IFS` byte; no boundaries. `Join::Args` keeps word lists (`let`,
  #795); `Join::Assign`/`Join::Message` (#853, #854): `:=` space-joins `@`,
  IFS-joins `*`; `:?` space-joins both.
- Braced equals bare everywhere via `dollar/at_star.rs::braced_arm`
  (#452, #743, #795). Whole-word `"${@}"` uses `positional::whole_word`.
- `case` patterns take the first word (`substitute/pattern.rs`, #319); empty
  `IFS` concatenates `$*`.

Pins: `wordsplit.rs::empty_ifs_joins_an_unquoted_dollar_at_into_one_field`,
`tests/positional.rs::braced_whole_word_empty_deque_matches_the_bare_spelling`,
`tests/unset_expand.rs::colon_word_positional_join_rows`,
`tests/case.rs::an_empty_positional_with_an_empty_ifs_diverges_in_a_pattern`,
`::braced_dollar_at_in_a_case_pattern_takes_the_unbraced_matrix`,
`tests/env_assign.rs`, `tests/arith.rs`, `tests/pattern.rs`.

## Field splitting cuts expansion bytes only; `$@` positionals are word boundaries

`substitute/split.rs::split_word` cuts only unquoted `IFS` bytes that
`substitute/origin.rs` marks as expansion output, in **one linear scan** (not
per part: trimming is whole-expansion). The tilde records nothing. Boundary
flush is `!cur.is_empty() || trailing || i == 0`, each arm pinned; a quoted
final positional keeps its empty field. Without `IFS` whitespace the
whole-word path joins and splits once (#906,
`substitute/positional/joined.rs`). Whole-word
(`positional::expand_positional_word`) and embedded (`dollar/at_star.rs`)
paths are separate: pin both.

Pins: `tests/positional.rs::whole_word_and_embedded_dollar_at_paths_agree`,
`substitute/tests.rs::unquoted_dollar_at_keeps_non_final_empty_positionals_without_whitespace_ifs`,
`tests/positional.rs::unquoted_dollar_at_keeps_non_final_empties_without_whitespace_ifs`.

## A `case` pattern is a word: fold it, expand it, and match it with its own mask (tasks #280, #334)

- `substitute_arg(text, mask)` folds and expands; its output mask quotes
  expansion bytes.
- `match_component(…, true)`; no options, no splitting.
- Expand lazily inside the match loop (side effects).
- One leading `(` is stripped by `Token::take_open_paren` only if unquoted,
  moving bytes, mask and spans together.
- `Pattern { text, mask, spans }` joins via `semi::try_join_masked`.
- Left measured: multi-token patterns, #469, #470, #488.

Pins: `the_leading_open_paren_is_taken_off_the_clause_s_first_pattern`,
`case_pattern_span_survives_the_stripped_paren`,
`parse/token_word/tests.rs::take_open_paren_answers_with_the_exact_shifted_tuple`,
`multi_token_case_pattern_is_accepted`,
`case_pattern_leading_paren_shapes_bash_rejects_are_accepted`,
`tests/heredoc.rs::a_heredoc_word_in_another_owner_family_keeps_its_reading`.

## Bracket negation takes bash's `^` beside POSIX's `!`, so the span and the membership scan share one prologue (task #320)

`^` negates only as the first, unquoted byte; leading `]` is a member after it;
`[^]` is unclosed (literal). One prologue,
`glob/match/bracket/span.rs::negation`, used by `span` and
`bracket/member.rs::scan`.

Pins: `glob/match/tests.rs` (`bracket_caret_negation_is_mask_aware`,
`bracket_negation`, `bracket_leading_close_is_literal`,
`has_unquoted_pattern_table`), `tests/glob.rs::bracket_expressions_match`,
`tests/case.rs::case_pattern_globs_like_a_bash_pattern`,
`tests/pattern.rs::bracket_ranges_negation_and_classes`.

## An operator word is a word: expand it; the outer `${…}` owns the mask (task #561)

Colon-operator words run `substitute_arg_marked`; the inner mask is discarded
and the result takes the outer `$`'s bit. `:=` stores the expanded scalar; `:?`
expands unquoted and space-joins. Absent means
`literal.is_empty() && !spans.contains(&start)`. Keep the unclosed-region guard
for directly fed fragments (`param_op/word/truncated/tests.rs`).

Pins: `substitute/tests.rs` (`colon_dash_word_expands_*`,
`colon_assign_stores_the_expanded_word`,
`colon_assign_tilde_uses_the_word_mask`,
`colon_assign_folds_unquoted_backslash`,
`colon_assign_keeps_single_quoted_dollar_literal`, `colon_plus_word_is_lazy`,
`colon_question_word_expands_unquoted`,
`colon_question_message_respects_literal_emptiness`,
`colon_word_positional_joins_match_bash`,
`colon_word_truncated_paren_prints_verbatim`,
`colon_word_mask_shorter_than_word_*`, `colon_word_spans_are_rebased`),
`origin/tests.rs::append_boundaries_offsets_and_preserves_order`,
`tests/unset_expand.rs::colon_word_expansion_matches_bash`,
`nested_paren_inside_a_brace_region_is_expanded`.

## `export` expands the declaration's value through the assignment substitution pass; the name expands on its own mask prefix (tasks #635, #667, #632 R3)

`intercept/exports.rs` splits at `=` and runs `substitute_arg` on each half
with its own mask and spans (offset only in `parse/envassign/value.rs`),
**before** `cell.borrow_mut()`, tracing with `run_origin::assign_origin`. Status
is the builtin's (`export x=$(false)` is rc 0). `declare`, `readonly`,
`typeset` share the pass (#732).

Pins (`safe/fdshell/tests/envvars.rs`):
`an_export_declaration_expands_its_value_like_an_assignment`,
`a_rejected_export_name_prints_bashs_line_and_moves_the_status`,
`the_name_word_expands_like_the_value`;
`safe/fdshell/tests/cmd_subst.rs::a_command_substitution_updates_the_exit_status`,
`safe/fdshell/tests/starship_init.rs::the_session_key_comes_from_starship_session`,
`::an_inherited_session_key_is_kept`.

## A designator's name run stops where the word grammar begins, and each failure names only its own layer (task #686)

Measure one designator per session, `HISTCONTROL` unset. The `!string` name
run is `[A-Za-z0-9_]`. An event failure names the run; a word failure names the
designator as typed; an **empty** run names the whole word (a separate arm).
`:q`/`:x` apply to the final text. A lone `;` is its own word. The NUL arm of
`as_typed` (`history/expand/words.rs`) is unreachable.

Pins (under `safe/fdshell/src/history/expand/`): `scan/tests.rs`
(`an_empty_run_opens_the_grammar_to_the_word_end`), `scan/tail/tests.rs`
(`the_word_designator_slot`, `the_modifier_chain`, `the_family_arms`),
`designate/tests.rs` (`the_two_failures_name_their_own_layer`,
`the_family_and_the_line_arm`, `event_then_words_then_modifiers`),
`words/tests.rs` (`the_word_split`, `a_pick_past_the_end_names_the_designator`),
`words/select/tests.rs` (`a_single_pick_is_exact`,
`a_range_is_inclusive_of_both_bounds`), `modifiers/tests.rs`
(`quoting_quotes_the_final_text`, `the_substitution_steps`), `tests.rs`
(`a_byte_the_chain_does_not_know_is_copied_verbatim`);
`safe/fdshell/tests/history.rs`
(`a_bad_word_specifier_runs_nothing_and_moves_nothing`,
`the_current_line_designator_answers_the_line_so_far`,
`the_quoting_steps_reach_the_command_as_data`).

## The `${…}` body scanner keeps nested regions whole (task #174)

`substitute/brace/scan.rs` skips quotes opened inside the braces, `\X` pairs,
`$(`/backtick spans and nested `${…}` before a `}` closes. Plain `{`/`(` do
**not** nest (unlike `brace_expand/gobbler.rs`, `region_scan/brace.rs`). Under
an enclosing quote the raw rules apply. Every consumed byte stays in the body,
keeping mask alignment. Tokenizer half: #707.

Pins: `safe/fdshell/src/substitute/brace/scan/tests.rs`,
`safe/fdshell/src/substitute/array_fields/tests.rs`, `tests/pattern.rs`,
`tests/quotes.rs`, `tests/unset_expand.rs`.

## The first `:` of a braced body is the marker; the next `:` is the offset/length separator (task #175)

A `:` not followed by `-+=?` is the substring marker, so `${var::-1}` trims one
byte. Empty operands are `0`; an end before the start is "substring expression
< 0". Evaluate operands before borrowing state and before the name lookup.
Pins: `safe/fdshell/src/substitute/param_op/substring/tests.rs`,
`safe/fdshell/tests/substring.rs`.

## A braced-body operator byte outside the scan's set is a name byte: a missing family expands empty, never errors (task #703)

A family missing from the scan set (`^ , ~` once) silently expands empty;
measure before assuming unsupported. `${^x}` stays a name; an omitted case
pattern is `?`. Pins: `safe/fdshell/tests/case_modify.rs`,
`safe/fdshell/src/substitute/param_op/case/tests.rs`.

## The `${#…}` length arm answers the parameter, not the name (task #259)

`ShellState::param_length` (`substitute/resolve/param_name.rs`), after the array
arm. `${#*}`/`${#@}` are the **count**; `${#1}` is value length. The empty name
is the count, before the nounset guard. Nounset is a parameter; overflow keeps
`TooLarge`; `RANDOM` measures the draw.

Pins: `src/substitute/tests.rs`
(`the_length_arm_answers_the_parameter_layer_for_special_names`,
`the_length_arm_answers_the_count_for_the_empty_name`,
`the_length_arm_bails_on_an_out_of_range_positional_under_nounset`,
`the_length_arm_answers_the_drawn_length`,
`the_length_arm_overflow_index_keeps_the_too_large_bail`),
`tests/unset_expand.rs::special_parameter_lengths_answer_the_parameter`,
`tests/positional.rs::braced_positional_nounset_bails_and_specials_stay_bound`,
`tests/random.rs::the_length_arm_answers_the_length_of_the_draw`.

## The anchored `${name/#pat/rep}` forms: the anchor byte is syntax behind one `/`, and only where it is unquoted

`param_op/subst/anchor.rs::recognize` (task #746): one byte behind a **single**
`/`; the strip operator `#`/`%` before the slash wins; quoted anchors are data
(mask rule via `brace/scan/span.rs::Quoter::quoted`; an enclosing `"${…}"`
still anchors). An empty anchored pattern inserts; the anchored walk is its own
module (unlike `subst/replace.rs::match_len`).

Pins: `safe/fdshell/tests/pattern_subst.rs::the_anchored_forms_replace_at_the_anchor`,
`::the_anchor_is_recognized_behind_one_slash_only`,
`param_op/subst/anchor/tests.rs`,
`safe/fdshell/src/substitute/tests.rs::the_anchored_forms_take_their_anchor_from_the_operator`.

## An operator's operand word is classified after expansion, not on the raw token

`>&`/`<&` yields `RedirectSource::DupWord` (word, mask, spans, quoted,
io-number present); `redirect/open/dupword.rs::classify` decides dup / close /
file on the resolved name (file only for `>` without io-number). One digit
predicate, `redirect/fdnum.rs::number`.

Pins: `parse/redirect/tests.rs::the_amp_operator_operand_is_a_word_carrying_its_io_number`,
`redirect/open/tests.rs::a_dup_word_classifies_on_its_resolved_name`,
`redirect/resolve/tests.rs::a_dup_word_resolves_through_the_entry_the_open_pass_classified`,
`tests/redirect.rs::the_amp_operator_operand_expands_before_it_is_classified`,
`tests/fddup.rs::dup_operand_word_expands_to_the_fd_it_names`.

## Every word of an intercepted command is a substitution surface; the raw-word class was an artifact, not a rule (task #632)

Expand every word, then parse on the fields (`intercept.rs::expanded_words`),
before borrowing the cell. Families reading `%` words (`cd`, `shopt --dirfd`,
`read -u`, fd passing, job specs) enter with the `%` arm `Off`. `NAME=value`
halves neither split nor glob. `$_` takes the field list
(`handled_fields`/`handled_words`). Residuals: `timeout $t cmd`, `export`'s
`$_` (#712).

Pins (`safe/fdshell/tests/`): `read.rs`
(`a_name_word_expands_to_the_name_it_names`,
`the_fold_of_a_name_word_reaches_the_name_rule`,
`an_fd_variable_source_keeps_its_percent`,
`a_word_that_expands_to_no_fields_is_not_a_name`), `shopt.rs`
(`the_option_word_is_expanded_before_the_grammar_runs`,
`the_dirfd_pin_keeps_its_percent`), `envvars.rs`
(`the_pattern_word_expands_before_the_grammar_reads_it`), `positional.rs`
(`the_shift_count_word_expands_before_the_grammar_reads_it`), `ulimit.rs`,
`jobs.rs` (`the_job_spec_word_expands_before_the_resolver_reads_it`),
`alias.rs`, `getopts.rs`, `signalfd.rs`, `backslash.rs`
(`the_alias_name_folds_like_any_other_word`);
`safe/fdshell/src/intercept/read/tests.rs::run_read_strip_prefix_dollar`.

## The transform family opens on one table byte; every other byte stays a name (task #718)

`param_op/transform.rs::op_at`: `@` plus one of `QKkEUuLaA`, width two; anything
else is a name read. `@U`/`@u`/`@L` borrow `Case`. `@Q` always quotes (`$'…'`
for non-printables per `iswprint`). A NUL escape truncates `@E`.

Pins: `tests/transform.rs`,
`src/substitute/param_op/transform/tests.rs`,
`src/substitute/param_op/scan/tests.rs`.

## The \$+(( syntax error is the argument-position metacharacter rule, not the fold (task #731)

bash's rc 2 for `echo x\$((1+1))` comes from `(` in argument position, not the
fold. fdshell keeps a glued `(` as word data (`parse/token/step.rs`, #750;
POSIX_COMPATIBILITY.md). Do not "fix" the fold. Pin:
`tests/backslash.rs::the_escaped_dollar_before_a_double_paren_stays_word_data`.

## The arithmetic evaluator reports trailing tokens only after evaluating the prefix, and an empty token list is `0` (task #785)

`arith.rs::eval_body` evaluates the prefix (side effects stand), then reports
`ArithSyntax`; prefix errors win; an inner parse failure bails first. Empty
bodies are `0`. Only `$((…))` uses `eval_wrapped`
(`substitute/subst_paren.rs::arith_body`); a user `( )` elsewhere is an error.

Pins: `safe/fdshell/src/arith/tests.rs`,
`run/for_run/tests.rs::bare_paren_init_is_a_resolve_error`,
`safe/fdshell/tests/arith.rs` (`arith_empty_expression_is_silent_zero`,
`arith_trailing_tokens_evaluate_the_prefix`,
`arith_bare_paren_body_is_a_syntax_error`),
`tests/substring.rs::bare_paren_operand_is_a_syntax_error`.

## Arithmetic subscripts are signed keys, distinct from `${…}` from-the-end resolution (task #872)

Subscripts evaluate once (`arith/subscript.rs::parse_elem`,
`arith/elem.rs::eval_elem`, `eval/assign.rs::assign_elem`, `eval/update.rs`) and
store through `state/shell_arrays/entry.rs::set_str_element`. Arithmetic `-1`
is a key; `${a[-1]}` and `unset` count from the end over non-negative keys
(`entry/read.rs::non_negative_key_from_end`). `a[]` is `ArithSyntax`.

Pins: `arith/tests.rs::arith_elem_*`,
`tests/arith.rs::arith_array_subscript_negative_keys`,
`tests/arrays.rs::arithmetic_negative_write_keeps_braced_negatives`.

## Post-expansion intercept handlers share one field grammar (task #926)

`intercept/fields.rs`: `single` (second field is `TooManyArgs`), `take_flag`
(leading `-x` clusters only). Numeric check, then arity, then range. `alias -p`
and `unalias -a` ignore operands.

Pins: `intercept/fields/tests.rs`,
`tests/exit_status.rs::exit_with_extra_words_is_too_many_arguments`,
`tests/alias.rs::alias_print_flag_lists_all_and_ignores_operands`,
`tests/positional.rs::shift_with_extra_words_is_too_many_arguments`.
