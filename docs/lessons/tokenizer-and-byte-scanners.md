# Tokenizer and byte scanners

## A block-keyword scan seed must measure the keyword, not the prefix

Score `kw_len` on the word with `time [-p]` stripped, or `if`/`for` take the
5-byte branch and the scan skips the condition head
(`time for fi in 1; …` closed at the wrong word). Pin:
`segment/block/keyword/tests.rs` (prefixed end equals unprefixed
`+ time_prefix_len`).

## A tilde-prefix scan is killable at the slash and at the word end (task #513)

`substitute/tilde.rs` expands only `~` before `/` or word end (no password
database); `prefix_quoted` (#281) consults quotes only inside that prefix.

- Killable: the prefix check, the inclusive `0..=end`, stopping at the first
  `/`, mask padding `unwrap_or(false)`, `any`, and the no-slash
  `unwrap_or(bytes.len())`.
- Empty-pair spans (#321): `1..=end`, inclusive (`""~/x` literal; `~/""`,
  `~/x""` expand).
- The tokenizer's `span_open` test is written with `matches!(…cmp(…))`, leaving
  no operator site.
- Quotes inside `~user` are pinned at helper level (#569, rule 19); `~"a"/x`,
  `~a"b"/x`, `~\/x` are documentation pins only.

Pins: `substitute/tilde/tests.rs`,
`substitute/tests.rs::quoted_tilde_prefix_stays_literal`, the
`env_assign`/`loops`/`quotes` e2e rows,
`parse/token/tests.rs::empty_quote_pairs_record_their_closing_index`.

## A text-replacement drift counter must be signed when replacements can shrink

In `alias_expand` the span drift is a net change, so use `isize`; `usize`
underflows on a shorter or empty alias. Index with `s as usize` and `get(..)`:
a negative wraps to `None` → `Never`.

## A pre-parse text rewrite is re-tokenized: generated `#`/keyword bytes are re-recognized

`alias_expand` and `brace_expand` output is tokenized again, so generated `#`
or keywords are recognized (bash keeps them literal; README notes braces).

A rewrite that needs a word's parse role must ask the parser's owners, where
the (written, expanded) pair still exists (#324): an ambiguous redirect like
`<&{3,4}` can only be caught in `brace_expand::rebuild`
(`brace_expand/redirect_guard.rs`; operand start from
`parse/redirect/operand.rs`).

- Count non-empty words of the operand region only (`{,zz}` legal, `{,}`
  bails).
- Run before the parse, so nothing is opened.
- Protected words (`brace_expand/protect.rs`) and `<<`/`<<<` never reach it.
- Map token offsets back through stripped quote regions and empty pairs.

Pins: `parse/redirect/operand/tests.rs::the_operand_slice_is_the_operand_the_parser_derives`,
`tests/brace_expand.rs::a_protected_word_stays_literal_while_a_redirect_operand_bails`,
`tests/redirect.rs::brace_expanded_redirect_operand_is_ambiguous`,
`…::brace_expanded_redirect_operand_parity_rows`,
`…::ambiguous_redirect_fails_the_command_and_continues` (#179, #370).

## Slice the word vector, its quote mask, and its quoted-flag vector with the same offset

`args`, `args_mask`, `args_quoted` are parallel; any dispatcher dropping words
must slice all three (`replacer.rs`, `intercept/set_positional.rs`,
`intercept/timeout_cmd/parse.rs`; `replacer/external.rs` was the bug). Pin the
offset with differently quoted words. Same for `Token`'s `word`, `mask`,
`spans`, `start`: `Token::take_open_paren` shifts all together (#549/#550).

Pins: `parse/token_word/tests.rs::take_open_paren_answers_with_the_exact_shifted_tuple`,
`parse/tests.rs::test_token_mask_is_parallel_to_the_word`,
`parse/token/tests.rs::empty_quote_pairs_record_their_closing_index`.

## An empty quoted region contributes no bytes, so the per-byte mask cannot say "this word was quoted"

`""$(true)` has an all-unquoted mask. Use the raw span
(`end - start > t.len()`: quotes **or escapes**), derived once in
`parse/word_quoted.rs` (`CommandLine.args_quoted`, `ForBlock.words_quoted`), so
zero fields becomes one empty word, except a fully quoted `"$@"`
(LESSONS: "The quoted-empty rule must not fire on a fully quoted whole-word `$@`").

## A keyword word is gated on its raw span, and the span scan stops at the word break

One gate, `keywords::quoted::quoted_word`, called via `keyword_is_quoted`
(bytes) and `parse::word_quoted::keyword_word` (tokens). Never re-derive it
(#323), and do not use the mask or `fq` (`""if`, `i"f"`).

- Glued words (`done>f"f"`) measure only the keyword's bytes (#413). At token
  level locate them in `line`; `word.len()` is not the span length.
- A definer token carries its `(` (`f'oo'()`): `is_definer` pairs
  `word_quoted` with `quoted_word`; `keywords::function::function_def_name`
  measures the name's bytes.
- `break`/`continue`/`return`/`umask`/`unset` have no builtin, so they stay
  quote-blind permanently: a gate would make spelling change behaviour.
- Feed byte gates the untrimmed offset: callers add `keywords::leading_ws`
  (`segment/group/prefix.rs::definer_at_run` flipped with indentation). Pin
  `start > 0` with gap ≥ 2.

Pins: `keywords/kind/tests.rs` (`closers_carry_their_block_closer`,
`a_glued_opener_with_a_quoted_operand_is_scored`,
`a_quoted_keyword_word_stays_data_at_the_gate`,
`the_gate_of_an_unalignable_word_is_the_row`,
`non_keywords_and_the_time_prefix`),
`tests/block_redirect.rs::a_glued_closer_takes_its_redirection`,
`::a_quoted_keyword_word_in_a_block_stays_data`,
`tests/quotes.rs::the_quote_bytes_of_a_control_keyword_are_transparent`,
`::a_quoted_break_and_continue_still_control_the_loop`,
`::the_five_names_have_no_builtins_pinned` (#473),
`parse/detect_keyword/tests.rs::the_quote_bytes_of_a_control_keyword_are_transparent`.

## Token spans are the contract of the pre-parse rewrites: every word boundary must move `start` as well as the word flags

`word_reset` (`parse/token/step.rs`) clears flags only; every word-ending arm
must also move `start`. The `|` arm did not, so `alias_expand` and
`brace_expand::rebuild` mangled `a|b`. When auditing a span bug, grep every
reader of the tuple element.

## The metacharacter boundary is a keyword-word rule: one byte set, one reserved list, read at both granularities (task #396)

A metacharacter splits a word only if it is exactly reserved
(`safe/fdshell/src/keywords/reserved.rs`), using
`safe/fdshell/src/bytes.rs::word_break`, in byte scans (`keywords/quoted.rs`,
`keywords/kind.rs`, `segment/block/length.rs::opener_len`,
`keywords/position/clause.rs`) and tokenizer (`parse/token/step/keyword.rs`).
Excluded: definer `(`, quoted keywords, `wait`, `time`. General splitting:
#316/#470/#422/#499.

Pins: `keywords/reserved/tests.rs`, `parse/token/tests.rs`,
`safe/fdshell/tests/loops.rs`, `safe/fdshell/tests/block_closers.rs`,
`safe/fdshell/tests/group.rs`.

## `next_boundary`'s `run_start` reset is load-bearing for block text: word state, and (since #234) the region anchor

In `cond/boundary.rs::next_boundary`, the `;`/newline reset (1) clears
`word_active` so closers score and `group_at_run` works, and (2) anchors the
region walk at the physical line start (`cond/boundary/body.rs::regions` →
`line_bodies_for_line`). It matters only for block text; statement bodies
travel separately (#79).

Pins (`safe/fdshell/tests/heredoc.rs`):
`block_heredoc_cond_run_and_and_in_body_splits_part`,
`block_body_heredoc_delimiter_line_operator_is_region_data`;
`heredoc_after_semicolon_word_drives_boundary_skip`,
`heredoc_attached_operator_before_semicolon_is_not_a_delimiter`.

## A word-start `#` ends at its newline: the cond scan must land *on* it, not past it

`next_boundary` skips a word-start `#` with `scan::comment_end`, **not**
`skip_comment`: the newline must still reach the region arm and run reset.
`cond/boundary/gate.rs::gate_end` shares the rule, or a `;` in a comment ends
the gate. `cond/boundary/body.rs::operator_in_region` does not: heredoc bodies
are literal. Only keyword-block spans carry comments into `run_cond_list`.

Pins: `boundary_of(b"if cat <<X; then # c\nbody && x\nX\nfi") == (26, false)`,
`a_comment_tail_next_to_a_block_stays_inert` (#296),
`tests/cond_blocks.rs::a_comment_at_a_block_edge_keeps_the_filed_divergences`
(#404–#406),
`tests/heredoc.rs::a_comment_behind_a_heredoc_line_is_the_statement_level_parity`
(#333).

## A single-quoted literal is stored in the double-quote escape form

`'…'` is encoded as `\`→`\\`, `$`→`\$`, backtick escaped, all mask-quoted;
`substitute/arg.rs` and `bytes/fold.rs::fold_mask` decode it identically
(mask-independent).

- Test `in_single` before the `\` arm (no escapes inside).
- `$'…'` decodes into the same encoding (#156); `$"…"` stays literal.
- `fold`, `fold_quotes`, `fold_mask` are one machine (`fold_impl`); keep in
  lockstep.
- `MaskBit` (#285): read via `MaskBit::quoted()`/`mask::quoted_at`; only
  `region_len` reads three states.

Pins: `tests/env_assign.rs::single_quoted_value_is_mask_independent`.

## A dense scanner split into a `&mut self` newtype must keep every arm's order and cursor advance

`glob/match/bracket/member.rs` + `member/arm.rs` keep each arm's position and
`i` arithmetic (#437). Tests see outcomes, not cursors, so re-derive the
accepted-equivalent list after such a split (`close + 1` became killable).
Pin: `glob/match/tests.rs::class_then_range_keeps_the_cursor_one_past_the_class`.

## A bare redirect operator token takes the next token as its operand; "bare" is a suffix test, not an emptiness test

`parse/redirect/bare.rs`: a suffix of exactly `>`, `>>`, `<`, `<>` (optional
digit prefix) consumes the next token (`skip = extra`).

- One operand guard, `scan/heredoc::op::invalid_delimiter`, for heredoc, bare
  redirect and `&>` (a private copy drifted, #323).
- `/dev/fd/N` stays a **path** def (#337): a dup shares offset and skips
  truncation.
- `op::operator_word` fires only on an unquoted operator byte; byte twin
  `lines::delimiter_span`.
- Empty operand: only the raw span (`parse/word_quoted.rs`) separates `<< ""`
  from missing (#330); path families pass `false`.
- `cat > %v` rc 1 diverges (`%` namespace).

Pins: `scan/heredoc/op/tests.rs::invalid_delimiter_gates_operator_bytes_on_the_quote_mask`,
`parse/heredoc/tests.rs` (`layout_bare_quoted_operator_delimiter_is_a_delimiter`,
`layout_bare_quoted_empty_delimiter_is_a_delimiter`),
`scan/heredoc/ops/tests.rs::bare_quoted_operator_delimiter_counts_one_at_both_levels`,
`safe/fdshell/tests/heredoc.rs::a_bare_quoted_empty_delimiter_delimits_on_the_empty_line`,
`safe/fdshell/tests/redirect.rs::unquoted_operator_operands_stay_syntax_errors`.

## POSIX #4.1 escapes: the pair must be skipped by every byte-level scanner, and folded at every word surface

The `\X` pair stays in token text (mask `false`) so offsets and syntax gates
work (#109).

- Every byte scanner consumes it whole (`scan/advance.rs`, `paren_scan.rs`,
  `brace_expand/gobbler.rs`), clamping `(i + 2).min(len)` or the last word
  drops.
- Fold in the **same pass** as quote removal
  (`scan/heredoc/op.rs::Operator::new` → `bytes/fold.rs::fold_quotes`): later,
  `<<"E\OF"` and `<<a\"b` are indistinguishable.
- `printf %s\n` prints `n`; tests use `"%s\n"`.
- Fold word **and mask** at every surface that does not substitute, with
  `fold_mask`/`fold_word` (not raw `fold`); the folded byte gets mask `true`.
  Surfaces: `command_word::expand`, `redirect/open/target.rs::literal`,
  `replacer.rs`, `replacer/external.rs`; `intercept/hash_cmd.rs` now
  substitutes (#279).
- Not folded: arith lexers, backtick bodies (#216). NUL errors map to `Never`.
- Accepted divergences: alias lookup, `builtin`/`command`/`if` recognition and
  identifiers read raw text.

Pins: `tests/backslash.rs::for_list_words_fold_escape_pairs`,
`alias_name_keeps_the_escape_pair`,
`keyword_recognition_runs_on_the_raw_token`.

## A `|` preceded by `>` is the `>|` operator byte, and the byte-level and token-level rules must call ONE predicate

`parse/redirect/clobber.rs::clobber_word`, over **raw** bytes plus quote mask:
last byte is an unquoted, unescaped `>` with no earlier unquoted `<`/`>`
(`%` words keep their own rule). Callers: `parse/token_pipe.rs`,
`scan/heredoc/ops.rs` (`clobber_pipe` + `quote_mask`). Word text is not
equivalent (`"a>"|`, `x\>a>|`). `> |` stays a pipe.

Pins: `parse/token/tests.rs` (`clobber_pipe_absorbed_into_operator`,
`quoted_word_is_not_terminated_by_the_operator_byte`,
`prefix_word_absorbs_pipe_is_one_word`),
`parse/heredoc/tests.rs::operator_count_clobber_forms_agree_at_both_levels`,
`::operator_count_leading_operator_forms_agree` (#185),
`scan/heredoc/ops/tests.rs::clobber_pipe_is_an_operator_byte_not_a_pipeline`,
`::redirect_operator_leading_run_counts_the_operator`,
`tests/redirect.rs::quoted_operator_word_keeps_the_pipe_and_consumes_the_body`,
`quoted_operator_word_does_not_shift_the_next_heredoc_body`.

## A comment swallows the newline that ends its line: emit the separator it earned

`skip_comment` eats the newline, so the comment arm emits `;` before one (#189),
only if `!self.tokens.is_empty()` (a cond continuation would otherwise get a
leading `;`). Keyword rows keep rc 1 (bash 2). Pins:
`parse/tests.rs::tokenize_comment_shifts_positions`,
`::tokenize_comment_with_trailing_token_position`, `parse/semi/gap/tests.rs`,
`tests/group.rs::a_comment_line_inside_the_body_terminates_the_group`.

## Byte-level definer words must be the tokenizer's tokens

`keywords/function.rs` (`name_len`, `function_def_name`) serves
`brace::scan_function_block` and `parse::function_block`; the byte split must
equal the tokenizer's.

- `)` is its own word, even glued (`function)f`); skipping it dropped commands.
- A `$( … )` region is one word (`keywords/function/walk.rs::word_end` via
  `paren_scan::scan_at`, #277); unterminated takes the rest. Name validity:
  #166.
- A region word in a name slot reports
  (`parse/function_block/definer_region.rs`, #368), after the quote gate, never
  via `name_len`.
- Redirects before `{` report (`definer_prefix.rs`, #433) using the collectors'
  own predicates in their order; plain words stay lenient (#247). Keep the byte
  span claim.
- Redirects after `}` belong to the definition (#180):
  `keywords/function/tail.rs::claimed_tail_len`, collected by
  `parse/block_tail.rs`, stored parsed in `state/functions.rs::StoredFunction`,
  opened per call inside the call scope (`function_call/def_scope.rs`), after
  the positional swap. Empty list opens no scope.

Pins: `keywords/function/tests.rs` (incl.
`glued_close_paren_after_the_keyword_is_its_own_word`,
`definer_word_consumes_a_substitution_region`, `carries_region_arms`),
`keywords/function/tail/tests.rs`,
`brace/tests.rs::the_span_covers_the_redirect_tail`,
`segment/tests.rs::scan_substitution_region_at_a_run_start_is_a_statement`,
`::the_definer_span_claims_its_redirect_tail`,
`scan_function_block_trailing_statement_offset`,
`scan_function_block_resume_gap_eats_glued_byte`,
`parse/function_block/tests.rs` (`a_definer_word_carrying_a_region_is_reported`,
`only_the_production_shape_reports`,
`a_redirection_in_the_definer_prefix_is_reported`,
`the_prefix_gate_runs_before_the_empty_body_rule`,
`a_prefix_of_plain_or_quoted_words_stays_a_definition`,
`every_collected_arm_survives_a_definer_tail`,
`a_word_behind_the_brace_that_is_not_a_redirect_is_reported`),
`function_call/tests.rs`, `state/tests.rs`, `tests/redirect_scope.rs`,
`tests/cmd_subst.rs::word0_substitution_body_starting_with_a_space_*`,
`::definer_position_substitution_word_is_not_a_definition`,
`tests/function_keyword.rs::a_definer_word_carrying_a_region_reports_the_stray_closer`,
`::a_redirection_before_the_opening_brace_is_a_parse_error`.

## A quoted region is a unit for *every* byte scanner, not just the tokenizer

Express it in both `parse/quotes.rs` and `scan/advance.rs::advance`, fed by
`paren_scan::scan_at` and `region_scan::{scan_brace_at, scan_backtick_at}`.
Share `bytes::escape_applies` (#156): in `$'…'` the escape test precedes the
close test. `advance` skips a region without touching `in_quote` or
`paren_depth`; unbalanced returns `None` (byte fallback);
`parse/quotes/subst.rs` leaves the outer-quote report to `State::finish`. Pin:
`cmd_subst_paren_in_quotes_is_data`.

## `pos` counts raw bytes, `cur`/`mask` count token bytes

Keep `mask.len() == cur.len()` and `pos` = raw exclusive end; region scanners
return consumed raw bytes (`scan_brace`, `scan_backtick`:
`(body, consumed, closed)`). Unit-test both.

## Quote bytes inside a region: kept in `$( … )`, dropped in `${ … }` and backticks

`$( … )` is re-parsed, so keep quotes. `${ … }`
(`substitute/brace.rs::read_until_close`) and backticks push content verbatim,
so drop them (accepted backtick divergence, #216). Write the reason at each
choice.

## Mask bits, not just text: a quoted region's bytes must carry mask `true`

Otherwise `substitute/words.rs` re-splits. `read_dollar_paren(…, quoted)` takes
the bit from the caller (`token/step.rs` false, `parse/quotes/subst.rs` true).
Pin with differently quoted neighbours (`tests` with `IFS=:`).

## The pipeline-pipe test is the tokenizer's pipe token — unquoted, unescaped, not `>|`-absorbed; the arith region stays opaque to the byte scan

One predicate per structural question:

- Bytes: `parse/redirect/clobber/pipe.rs::pipeline_pipe` (reader
  `scan/heredoc/ops/pipe.rs::precedes_pipe`).
- Tokens: `parse/redirect::pipe_token_span`, never token text. Used by
  `parse.rs`, `parse/pipeline.rs`, `alias_expand::command_positions`,
  `parse/case_clause/patterns.rs`, `parse/group_block/tail.rs`.
- `scan/heredoc/op.rs::invalid_delimiter` reads text gated on the mask (#347,
  #530); the raw-span flag feeds only the empty arm.
- Delimiter walks consume `\X` whole
  (`scan/heredoc/lines/word.rs::word_span`), clipped at the window end;
  `\`+newline in `bytes/fold/raw.rs::fold_impl` (#489/#555).
- Line-opening `&` deferral applies only if `scan::heredoc::skip` claims
  nothing (#468).
- Run start and any word break open an operator
  (`scan/heredoc/ops.rs::opens_word`, #345).
- `operator_count` counts sites; an unreadable delimiter yields no regions
  (`semi_terminated_regions`' guard is live). `precedes_pipe`'s final `false`
  is unreachable: record it.

**Do not align** `$( … )`/`(( … ))`: the byte scan keeps them opaque. Counting
an inner `<<` would claim and blank wrong lines; `(( <<EOF` byte≠token is an
accepted exception.

**Mutants:** `sites` uses `if dash { i + 3 } else { i + 2 }` to remove an
equivalence.

Pins: `parse/heredoc/tests.rs` (`arith_region_count_divergence_is_pinned`,
`escaped_delimiter_words_fold_the_same_at_both_levels`,
`heredoc_invalid_delimiter_keeps_the_parse_errors`),
`scan/heredoc/ops/tests.rs` (`arithmetic_and_substitution_regions_are_opaque`,
`word_break_bytes_and_the_run_start_open_the_operator`,
`count_counts_sites_delims_keeps_none`,
`dash_marker_leaves_the_next_operator_visible`, `window_end_is_exclusive`),
`scan/heredoc/tests.rs` (`skip_escaped_delimiter_word_is_one_word`,
`delimiter_span_clips_a_trailing_escape_pair_to_the_window`,
`semi_terminated_regions_guard_is_live`),
`scan/heredoc/op/tests.rs::invalid_delimiter_gates_operator_bytes_on_the_quote_mask`,
`line_start_anchors_past_the_preceding_newline`,
`line_bodies_of_an_empty_window_are_empty`,
`parse/redirect/tests.rs::a_quoted_separator_operand_is_a_path_and_the_unquoted_one_is_not`,
`parse/case_clause/tests.rs`, `parse/group_block/tail/tests.rs`,
`segment/bg/tests.rs::a_line_opening_with_ampersand_defers_the_flush_above_it`,
`tests/redirect.rs::a_heredoc_only_statement_is_a_redirect_only_statement`,
`tests/heredoc.rs` (`a_quoted_separator_delimiter_with_an_empty_body_is_parity`,
`a_quoted_delimiter_may_be_a_separator_word`,
`an_escaped_delimiter_word_is_one_word_at_both_levels`,
`an_escaped_delimiter_word_at_the_line_end_keeps_its_owners`,
`chevron_terminator_known_divergences`,
`a_heredoc_delimiter_word_below_a_line_opening_ampersand_keeps_its_owner_468`).

## A peeked byte must not count as consumed

`mask::Counting` owns its peek buffer, so `consumed` is the next unread index
(#223); wrapping it in `Peekable` put masks one byte ahead. Helpers take
`&mut mask::Counting`; next-only ones (`paren_scan.rs`) take `impl Iterator`.
Re-derive moved pins from bash, with `--no-fail-fast`. Pins:
`substitute/tests.rs::counting_ignores_peeked_bytes`,
`tests/wordsplit.rs::quoted_expansion_glued_to_*`.

## A run reset must clear `word_active`

Every new-run arm in `cond/boundary.rs` must, or an unindented `done && …` is
swallowed. Pins:
`cond/tests.rs::line_start_closer_scores_the_blocks_trailing_operator`,
`::line_start_words_keep_the_closer_and_argument_gates` (heredoc arm: #248).

## Validate `&` at split time: the scanner consumes it, so the parse layer never sees a bare one

`scan/bg::is_bg` classifies; `segment/bg::mark` validates and marks, appending
`Segment::AsyncInvalid`, which `script::run_script` rejects before running
anything.

- The async arm owns the cursor (`continue`).
- `mark` flushes what it marks. `book::resume_past` takes max with `sep + 1`.
- The pending word beats buffered runs, in the same order in `has_target` and
  `mark` (#588).
- Exception: block text keeps bare `&` for the body scan (#354).

Pins:
`segment/bg/split/tests.rs::the_pending_word_wins_the_tie_with_a_sep_closed_buffered_run`,
`::mark_pushes_the_pending_word_of_a_sep_closed_run`,
`tests/async.rs::the_word_between_a_separator_and_the_ampersand_is_the_job`.

## A redirect is made of unquoted bytes: one mask gate per parser, the `fq` guards are its redundant copy (task #264)

Quotes end an operator; quoted digits are no io-number (default fd).
`parse/redirect.rs::quoted_bytes` + `token_fd`, once each in `bare.rs`,
`attached.rs`, `bg_redirect.rs`. Operand twin:
`scan::heredoc::op::operator_word` (#323). No byte-level copy (`clobber_word`
agrees); `parse/capture.rs` (`%`) is exempt.

- "Quoted digits → no redirect" would regress `'1'>|f`.
- The `fq` guards were removed (full suite before and after; `cargo mutants`
  is blind to `if *fq {`).
- `fq` is not `fully_quoted(mask)`.
- Gate at the parser top: all `&>` arms (#250), pinned quoted per arm, checking
  `pidvar.is_none()`, `!bg_force` and an empty scratch listing.
- `path_offset` solely owns the operator end.
- `op_pos + 1` → `*` in the dup arm is equivalent. Quote the third byte to pin
  `&>` width.
- Pin redirect fixes at the filesystem.

Pins: `parse/tests.rs::test_fully_quoted_bare_operator_does_not_swallow_a_heredoc`,
`tests/redirect.rs`.

## A physical line's region list is one global stream, so a boundary that flushes mid-line must leave the cursor on the line (task #313)

A mid-line `&` flush (`segment/bg.rs::mark`) must claim only its prefix
regions, set the cursor to `amp + 1`, keep `line_start`, and publish
`book.body_floor`. Do not widen `flush_line`'s window (glued `A&` reads as the
delimiter). `amp + 1` is computed once (#525), making its mutants killable;
keep the tail guard. Body-less trailing runs and unreadable delimiters stay
pinned divergences.

Job pins: end with `wait;` or `wait $!` (bare `wait` opens a block); compare
line sets or per-writer files; fd 3 via `run_fd3_closed` (#312); run under
nextest; a missing line means the writer never wrote it, so do not retry
(#463). A leaked `async-*` file breaks
`glob::tests::relative_pattern_walks_from_the_base_fd`.

Pins:
`segment/bg/tests.rs::both_the_glued_and_the_comment_suffix_carry_their_bodies`,
`::invalid_splits_are_marked`,
`segment/line/tests.rs::flush_line_indexes_the_line_stream_globally`,
`flush_line_multi_line_runs_are_body_less`,
`tests/run.rs::block_body_ampersand_then_semicolon_records_no_job`,
`safe/fdshell/tests/async.rs::a_conditional_with_a_heredoc_prints_its_body_and_records_a_job`.

## A separator-shaped word needs the span gate, because the scan-back breaks on the separator byte itself

Quoted `";"`, `"|"`, `"&"` are word data, but their token text is the
separator. Gate with `parse/token_word.rs::Token::span_word` (text plus raw
span, #545; also `is_semi`, `is_list_terminator`) at every token-level site,
never a copy.

- Not the mask (`"";` is blind) and not `quoted_word`'s scan-back (stops on the
  separator; keyword words only).
- Escapes (`\;`) keep the pair in the text: pin that nobody widens to a
  quote-removed comparison.
- Gate text before `semi/trim/background.rs::is_newline_semi`'s byte test.
- Byte splitters need no gate.

Pins: `parse/token_word/tests.rs::span_word_gates_every_separator_spelling`,
`parse/semi/trim/tests.rs`, `parse/semi/preceded/tests.rs` (slice text),
`tests/quotes.rs::a_quoted_separator_word_is_word_data`.

## An operator word in a word slot is ONE predicate's answer; each position supplies only its owned set

`parse/word_quoted.rs::operator_word`
(`keywords/position.rs::separator_shape` plus `pipe_token_span`, span-gated).
Per site, only the `owned` closure varies: `for` owns parens and the terminator
before `do`; `case` patterns own `| ( ) ;`. Pin both answers of `owned`.

- The `for` list passes itself minus one real `;` plus newlines from the end
  (`parse/semi/gap.rs`, #559), reading the untrimmed slice before `trim_semi`.
- `case` terminators `;;`, `;&`, `;;&` are glued-only, by raw span
  (`parse/case_clause/terminator.rs`, #420). The head must be a real `;`
  (`echo A;;`+newline+`& b)` diverges).

Pins: `parse/word_quoted/tests.rs::operator_word_reads_the_gate_and_the_owners_set`,
`parse/case_clause/terminator/tests.rs`,
`parse/case_clause/tests.rs::an_operator_word_in_a_pattern_slot_reports_the_empty_pattern`,
`parse/for_block/tests.rs` (`an_operator_word_in_the_word_list_is_a_parse_error`,
`the_terminator_run_before_the_do_belongs_to_the_word_list`,
`the_gap_that_breaks_the_run_stays_a_parse_error_for_the_word_form`),
`parse/semi/gap/tests.rs::the_byte_test_separates_the_semi_byte_from_the_newline`,
`::the_gap_is_one_rule_read_from_both_ends`,
`tests/case.rs` (`the_semi_and_ampersand_clause_terminators_run_the_next_clause`,
`the_glued_only_boundary_stays_as_measured`,
`an_operator_word_in_the_pattern_list_is_a_parse_error`),
`tests/loops.rs` (`a_standalone_operator_word_in_a_for_word_list_is_a_parse_error`,
`the_parens_of_a_for_word_list_are_rejected`,
`other_operator_words_in_a_for_word_list_stay_words`,
`a_terminator_run_before_the_word_for_body_matches_bash`),
`tests/cond_blocks.rs::for_list_with_and_is_a_parse_error`,
`tests/block_redirect.rs::closer_shaped_words_stay_word_data`.

## A text comparison in the recognition layer is the ONE quotedness gate's answer; the glue row, the payload row and the bare-operand arms are one rule at three granularities (task #530)

Text comparison to a separator must be gated:

- Glue: `parse/semi/closing/word.rs::glue_at` uses `span_word`.
- Payload: `keywords::pair_payload`, `keywords/position/payload.rs` take
  `mask`/`op_quoted` for the **operator's** bytes (byte callers pass `&[]`).
- Bare operand: `scan/heredoc/op.rs::invalid_delimiter` reads
  `mask::quoted_at(mask, 0)`; the empty arm takes `empty_span_quoted`.

Pin each new input on both answers in at least two families. Pins:
`parse/semi/closing/tests.rs::a_quoted_operator_word_is_no_pair_half`,
`keywords/position/tests.rs::a_quoted_operator_word_starts_no_stage_and_no_pair`,
`keywords/pair/tests.rs::a_quoted_operator_byte_carries_no_pair`,
`scan/heredoc/op/tests.rs::invalid_delimiter_gates_operator_bytes_on_the_quote_mask`,
`parse/redirect/tests.rs::a_quoted_separator_operand_is_a_path_and_the_unquoted_one_is_not`,
`tests/redirect.rs` (`a_quoted_separator_operand_is_the_file_name`,
`quoted_empty_target_stays_a_parse_error`,
`unquoted_operator_operands_stay_syntax_errors`),
`tests/glued_pair.rs::a_quoted_separator_word_is_word_content_end_to_end`,
`tests/heredoc.rs::a_quoted_delimiter_may_be_a_separator_word`.

## A word-slot operator rule sees the tokenizer's word granularity, not the bytes

At `case WORD` and `for` lists, reject a word-**start** `(` (mask plus leading
byte, a `Token` method) or a `)` token. An inner `(` stays data (divergence); a
per-byte scan would over-reject `\(`. Pin each side of the `||` alone (rule 8).

Pins: `parse/token_word/tests.rs::opens_with_open_paren_reads_the_two_signals`,
`parse/word_quoted/tests.rs::slot_rejects_pins_both_sides_of_the_or`,
`parse/case_block/tests.rs::the_word_slot_rejects_the_operators_bash_rejects`,
`parse/for_block/tests.rs::a_quoted_ampersand_in_the_word_list_stays_a_word`,
`tests/case.rs::a_paren_in_the_case_word_slot_is_rejected`,
`tests/loops.rs::the_parens_of_a_for_word_list_are_rejected`.

## A pre-parse rewriter runs per statement, so a mid-run option toggle moves the later statements (task #471)

Aliases expand in every mode, in `run.rs::run_one` against live `ShellState`,
so an earlier `shopt` affects later statements. Divergences from bash are
accepted; `shopt` is the control. Pins: `tests/alias.rs`
(`expansion_is_not_gated_to_interactive_accepted_divergences`,
`a_mid_script_shopt_enable_takes_effect_on_later_statements`,
`expand_aliases_gate_disables_expansion`),
`tests/shopt.rs::expand_aliases_on_by_default`.

## A separator the splitter erases: the parse layer never sees a line-leading `;`

The splitter drops empty runs, so only the scan can reject it:
`Segment::LeadingSeparator`, reported first with
`ParseError::ExpectedCommandBeforeOp` (rc 1, bash 2). Gates: a real `;` byte,
empty run at a scan-unit head, `!in_block` (#300 leniency). `;\n;` diverges.

Pins:
`segment/tests.rs::the_line_leading_mark_fires_at_the_scan_unit_head_only`,
`tests/semi_semi.rs::the_measured_families_stay_measured`,
`tests/heredoc.rs::heredoc_after_semicolon_with_no_command_word_reports_the_separator`,
`tests/pattern.rs::unset_parameter_expands_to_empty_with_a_pattern`,
`segment/bg/tests.rs`.

## The block-depth scan closes a `'…'` span at its closing quote (task #519)

`comment/depth_delta.rs`'s `'` arm mirrors `"`: the quoted word is word data,
so a closer behind it is an argument (`case 'x' in esac`). Pins:
`tests/case.rs::a_single_quoted_case_word_or_pattern_word_keeps_the_block_closed`,
`comment/tests.rs::a_quoted_run_exits_its_scope_at_the_closer_byte`,
`tests/block_closers.rs::the_rc_1_family_stays_a_parse_error`.

## The block scan's run splits its words on a space or a tab (task #520)

Exactly space and tab in `comment/depth_delta.rs`: not `bytes::word_break`
(metacharacters are run content) nor `is_word_break` (`\v\f\r`). One word gives
one score (LESSONS: "A run scanner's quote/backtick"). Kill each side with a
single-byte row; `<VT>` is a control. Pins:
`comment/tests.rs::the_run_splits_its_words_on_a_space_or_a_tab`,
`tests/case.rs::the_tab_spelling_of_the_empty_clause_list_is_the_space_one`.

## A `\`+newline pair is joined before tokenization (#570 word start, #573 keyword edges, #765 recognition surfaces, #766 unit trims, #806 residual five)

bash drops the pair first; fdshell keeps raw offsets, so **recognition reads
fold and offsets stay raw**.

- Word start: `parse/token/escape.rs::read_line_continuation` joins only if
  `cur.is_empty() && !word_quoted`.
- Keywords: `keywords/kind.rs` reads the full quote-aware fold
  (`bytes/continuation.rs::continuations_folded`, borrowed when clean; `'…'`
  literal). A fragment folding to empty is no word.
- Scan: `scan/advance/escape.rs::advance_escape` is word-neutral; first words
  read past pairs (`pair_head`, `leading_gap`, `leading_pair_gap`).
- Trims: tokenizer hand-offs use `trim_pair_aware`
  (`bytes/continuation/trim.rs`), keeping the break or escaped blank after an
  odd `\` run: `segment.rs`, `script/segments.rs::run_block`, `segment/bg.rs`,
  `repl/run.rs::read_input`.
- Others: `keywords/function/walk.rs::word_end`,
  `keywords/kind/arith_for.rs::is_run_head`,
  `parse/group_block.rs::split_close`.
- REPL: `repl/trailing.rs::trailing_open` uses run parity and the `boundary`
  walk (comments have no escapes).
- No-`;` loop heads stay rejected (#559).

Pins: `bytes/continuation/tests.rs`
(`a_continuation_pair_is_stripped_from_the_word_edges`,
`a_line_break_after_the_word_takes_its_dangling_backslash`,
`the_full_fold_drops_every_bare_pair_in_the_word`, `the_full_fold_is_quote_aware`,
`the_full_fold_keeps_every_other_escape_and_the_dangling_rule`,
`the_full_fold_is_invisible_to_a_clean_word`,
`pair_head_counts_the_pairs_at_the_runs_front`,
`a_trailing_pair_keeps_its_newline_through_the_trim`,
`a_trim_with_no_pair_at_the_tail_is_the_plain_trim`,
`a_backslash_with_no_break_behind_it_is_no_pair`,
`an_escaped_whitespace_byte_at_the_tail_survives_the_trim`,
`the_leading_gap_counts_pairs_behind_whitespace`),
`parse/token/tests.rs` (`a_pair_at_a_word_start_is_joined`,
`a_pair_after_an_empty_quoted_word_stays_in_the_word_text`,
`a_word_start_pair_joins_only_before_a_newline`,
`a_joined_pair_after_a_separator_keeps_the_separator_token`,
`escaped_newline_stays_in_the_word`),
`keywords/kind/tests.rs` (`an_edge_continuation_pair_is_not_word_text`,
`the_fold_reaches_every_bare_pair_and_never_a_quoted_word`),
`keywords/function/tests.rs::name_len_of_definer_words`,
`scan/advance/tests.rs`,
`parse/block_tail/tests.rs::a_closer_with_a_continuation_pair_is_the_closer`,
`parse/group_block/tail/tests.rs::a_pair_glued_to_the_closing_brace_is_no_tail_word`,
`repl/trailing/tests.rs::an_odd_backslash_run_is_dangling_and_an_even_run_is_not`,
`::the_run_is_counted_from_the_end_of_the_buffer`,
`::a_formed_pair_or_a_terminated_line_is_complete`,
`::a_comment_covers_the_tail_and_a_word_hash_does_not`,
`::the_comment_gate_reads_only_the_last_physical_line`,
`repl/complete/tests.rs` (`a_continuation_pair_before_a_closing_keyword_completes_the_block`,
`a_dangling_backslash_leaves_the_buffer_incomplete`),
`tests/repl.rs::an_end_of_line_pair_buffers_until_the_pair_forms`,
`tests/backslash.rs` (`a_join_at_a_word_start_happens_before_the_word`,
`a_mid_word_pair_is_folded_where_the_keyword_table_reads`,
`a_pair_before_a_block_opener_is_dropped_before_the_first_word`,
`a_pair_behind_whitespace_inside_a_run_is_no_word_byte`,
`a_pair_with_no_command_behind_it_is_empty`,
`an_escaped_whitespace_byte_at_end_of_line_is_word_content`,
`an_end_of_line_pair_is_joined_where_a_plain_trim_left_a_literal`,
`an_end_of_line_pair_does_not_reach_a_redirect_target`,
`an_end_of_line_pair_is_joined_in_the_deferred_background_word`),
`tests/block_closers.rs` (`a_line_continuation_pair_at_a_closing_keyword_matches_bash`,
`a_closer_pair_that_is_not_a_line_continuation_stays_rejected`,
`a_pair_as_a_runs_first_word_leaves_the_place_unchanged`,
`a_pair_glued_to_a_compound_closer_is_a_predecessor`),
`tests/group.rs` (`a_continuation_pair_inside_a_group_body_is_folded`,
`a_group_body_pair_followed_by_a_word_stays_open`,
`a_pair_glued_to_the_closing_brace_runs_the_group`),
`tests/subshell.rs::a_continuation_pair_before_a_subshell_closer_is_folded`,
`tests/cond_blocks.rs::a_pair_behind_a_cond_operator_or_before_a_group_opener_is_folded`,
`::a_line_continuation_join_at_a_block_head_gap_matches_bash`,
`tests/loops.rs` (`a_line_continuation_join_at_the_word_for_gap_matches_bash`,
`a_line_continuation_join_at_the_c_style_for_gap_matches_bash`,
`c_style_for_a_brace_body_behind_a_pair_in_a_cond`).

## An unquoted `${ … }` region is one word in the tokenizer: the depth the separator arm defers to (task #707)

A counter, `parse/token/state.rs::brace_depth` (`${` +1, `}` saturating -1),
makes separators word bytes (`parse/token/step/region.rs`). A counter because
`${` nests; a plain `{` does not count. `word_reset` clears it; masks and
offsets are unchanged. The byte layer consumes the region too (#777,
`advance_dollar`, `region_scan::scan_brace_at`). Unterminated: rc 0 verbatim
and field-split, bash rc 2.

Pins: `safe/fdshell/src/parse/token/tests.rs`,
`safe/fdshell/tests/pattern.rs`, `safe/fdshell/tests/unset_expand.rs`,
`safe/fdshell/tests/substring.rs`.

## A pass that reads an escape must run before the surface that folds it

`${name/pat/rep}`'s `&` rule needs quote truth after `\&` folding (#289, #745):
the protection bit (`substitute/arg/escape.rs`) survives, the **effective**
mask (`substitute/param_op/subst/scan.rs::effective`) tells an enclosing
`"${…}"` from an inner `'&'`, and `subst/replace.rs` gates each `&`.

- `region_scan/brace.rs::scan_brace_spans` reports inner quote pairs;
  `parse/token/mask.rs` mints `QuotedStart`/`QuotedResume` (#796), read by
  `substitute/brace/scan/span.rs::Quoter`.
- `$'…'` is recorded in `region_scan/brace/core.rs::scan_core` and decoded at
  push time (`parse/token/mask/body/segments.rs::push_masked_body`,
  `parse/token/ansi_c.rs::push_ansi_interval`), rebasing later spans (#878).
- The separator scan sees inside braces; pattern bytes stay literal under an
  enclosing quote (LESSONS: "The pattern's quote mask is the word's mask
  slice"). The asymmetry is deliberate.

Pins: `safe/fdshell/tests/pattern_subst.rs` (`the_ampersand_is_the_matched_text`,
`a_quoted_or_escaped_ampersand_is_literal`,
`an_enclosed_inner_quote_pair_inhibits_its_ampersand`,
`the_anchored_forms_replace_at_the_anchor`, `pinned_as_measured`), and tests of
`safe/fdshell/src/substitute/param_op/subst/scan/tests.rs`,
`subst/replace/tests.rs`, `subst/body/tests.rs`.

## A word-boundary rule is a mode flag on the one tokenizer, not a second scanner (task #756)

For `=~`, `tokenize_conditional` sets `cond: true` on the same `State`;
`rhs_word` routes bytes to the ERE-word arm. Only boundaries move. The arm is
consumed by the next **emitted** word (including `""`), and the statement
surface is unchanged. In the Thompson NFA, reset visit marks at **every input
position**, or `(a|ab)` on `ab` answers `a`.

Pins: `safe/fdshell/src/parse/token/tests.rs`,
`safe/fdshell/src/regex/tests.rs`, `safe/fdshell/src/tests/bracket.rs`.

## A `(` joined only by a folded pair is a metacharacter, not word data (task #871)

`parse/token/step/folded_paren.rs::folded_paren` raises
`ParseError::LineContinuationParen` when `\`+newline precedes `(`
(LESSONS: "A `\`+newline pair is joined before tokenization"). Exempt: definers,
array literals (`parse/array_literal/words/fold.rs::open_skip`), `${ … }` and
`[[ … ]]` (tracked as `State::bracket_depth` in `parse/emit.rs` for pre-parse
passes, cleared at `]]`).

Pins: `parse/token/tests.rs` (`a_fold_created_paren_is_a_parse_error`,
`a_fold_created_definer_or_array_paren_stays_a_word_byte`,
`a_fold_created_paren_inside_brackets_stays_a_word_byte`,
`a_fold_created_paren_inside_a_braced_region_stays_a_word_byte`),
`parse/array_literal/words/tests.rs::a_folded_pair_between_the_sign_and_the_paren_opens_the_region`,
`tests/backslash.rs` (`a_fold_created_paren_is_a_parse_error`,
`folded_word_data_shapes_run_as_the_direct_spellings`,
`a_fold_created_paren_inside_brackets_is_word_data`).

## An assignment word is a name, not a `=` in the word (task #905)

`parse/envassign.rs::is_env_assign` is a loose shape test; validity is in
`assign_of` (`parse/envassign/value.rs::valid_name`). So `${u=hello}` stays a
command word. Keep the shape test loose (array opener
`parse/array_literal/words.rs::opens` validates itself). Pins:
`parse/envassign/tests.rs::only_a_valid_name_makes_an_assignment_word`,
`tests/colon.rs::a_lone_braced_assign_as_word_zero_assigns_then_looks_up_the_value`.
