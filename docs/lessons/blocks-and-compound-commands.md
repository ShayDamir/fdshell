# Blocks and compound commands

## An unclosed block is a statement-layer report, so it must name the construct

The layer that detects the missing closer owns the message, because a bare
`ensure!(closed, CmdError::Parse)` prints only a Rust source frame (task #277,
STYLE §4.7). `script/unclosed.rs` builds
`ParseError::MissingBlockCloser { opener, closer }` (`'f()' is missing its
closing '}'`) with a `ParsePosition` caret under the opener, as
`report_unbalanced_quote` does. The opener is the run's first word up to
whitespace or `;`, after skipping `time [-p]` via `keywords::time_prefix_len`
(LESSONS: "A statement-prefix keyword must be transparent in *every* first-word scorer").
The closer is a static `CStr`, so only the opener (user bytes) needs the
`from_vec` → `ParseError::Never` arm (STYLE §4.17, as in
`parse/heredoc::unterminated`). Splitting `report` from `parse_error` lets the
unit test assert the variant. The exit code stays rc 1, not bash's 2.
Pins: `script/tests.rs`,
`tests/cond_blocks.rs::unclosed_block_names_the_closer_it_wants`.

## A cond-list run returns loop control — every consumer must bind it

`run_cond_list` and `run_script` return `Result<Option<LoopControl>, _>`, so a
bare `?` silently drops `Break`/`Continue`. The `while`, `if` and `elif`
**condition** sites did that, making `break` in a condition loop forever (task
#205). Bind the `Option`:

- At a **loop** level map it with `loop_control::at_level` and treat the
  condition like the body: it runs inside `in_loop`, so `break 2` in a nested
  condition exits both loops. Exit early through the body's `Ok(..)`, never
  past the `loop_depth` restore (unit pins assert it).
- At a **transparent** level (`if`, group, `case`, function frame, `time`)
  propagate it whole. Counts are clamped at the call site
  (LESSONS: "Clamp a `break`/`continue` count at the call site"), so consuming
  one here loses a loop.

`cond/errexit.rs::gated` wraps conditions (task #491), so a condition's
`AtLevel::Outer(Exit)` arm is defensive; the body path exercises it, so it is
no accepted equivalent. `continue` in a condition loops forever in bash too:
never pin it. Bound every loop-condition integration pin
(`tests/loops.rs::run_bounded`, 5 s, under nextest's 10 s `slow-timeout`).

## A keyword that opens with `((` must be recognized on raw bytes, and the boundary scan must honour paren depth

The tokenizer splits `)` and `|`, so no token rule can recover `((x|y))`.
`parse::inner_parse` detects it on the trimmed raw statement before
`tokenize_statement` (`((` without `))` is a parse error). `cond::next_boundary`
cuts `&&`/`||` even earlier, so `ScanState::advance` counts a top-level `((` in
`paren_depth` and the boundary scan requires depth 0. This also fixed
`$((a||b))`, `$(cmd && cmd)` and `<<` inside `((1<<2))` (via
`scan::heredoc::operator_delims`). A single `(` opens no depth.

**`[[ … ]]`** (task #457) reuses the counter (`scan/advance/bracket.rs`), making
the body opaque to segment, cond and heredoc scans. `[[`/`]]` are gated as
words (`[[a]]` is an unknown command). Cost: a `]]` inside another open region
lowers that region's depth (saturating). `==`/`!=`/`=` use the `case` pattern
surface (`substitute::pattern::word`;
LESSONS: "Word patterns have no `FNM_PERIOD` rule"). The six integer
comparisons run the arithmetic evaluator on the expanded operands (task #757,
`bracket/eval/intcmp.rs`; `[[ x++ -eq 0 ]]` writes back), while `[`/`test` stay
strict decimal. Intercept in place: the registry's `BinaryMechanism` carries
`&ShellState`, not the `ForkCell` the evaluator needs.

**A pipe behind the closer** (task #823, `[[ a ]] | cat`):
`parse/keyword_close.rs` walks `ScanState::advance` to where depth returns to 0
(for `((` that is the first `)`, so the arm checks the second). The tail must
be blank or a bare `|` (not `||` or `|&`). `parse/keyword_pipeline.rs` prepends
the keyword as a `BlockStage`, so `PIPESTATUS`, `$?`, the `set -e` exemption
and child-side effects need no run-layer change. Pins:
`parse/keyword_close/tests.rs`,
`parse/tests.rs::bracket_command_pipe_is_a_pipeline_first_stage` and its
`arith` twins,
`tests/pipestatus.rs::keyword_command_first_stage_reports_its_status`.

## The arithmetic `for` is a second raw-byte keyword: the token layer cannot see `(( … ))`, and its clause split is the byte scan's

**Region.** `parse/for_block/arith/region.rs` measures it on raw bytes with
`ScanState::advance`, requiring the pair's second `)`. Clauses are cut with
`scan::boundary`'s predicate plus a `;`-byte test, since bash cuts on `;` only,
not newline. Exactly three clauses, each optional; `((i=0))`, `((i=0;))` and
`((i=0;i<2;i++;))` are errors (a region that runs forever is the hang risk).

**Tail.** From the region end allow at most one real `;`, then any newlines,
then `keyword_word(…, b"do")` (task #400). The byte test matters because the
tokenizer folds `;` and newline into one token: `; ;`, `;;`, newline-then-`;`
and `&` stay errors. `parse/semi/gap.rs` owns this rule for both `for` forms
(#559). Swapping its two byte constants is **not** equivalent. Pins:
`parse/for_block/tests.rs::a_run_of_terminators_before_the_body_keyword_is_accepted`,
`parse/for_block/tests.rs::a_gap_that_breaks_the_run_stays_a_parse_error`,
`safe/fdshell/tests/loops.rs::c_style_for_a_terminator_run_before_the_body_matches_bash`.

- The region ends after **both** parens: the tokenizer emits a `;` token for
  the closing paren, which must be excluded.
- Build the body with `part_text(text, body_tokens)` on the statement's
  `ScriptText`; re-tokenizing a slice shifts heredoc offsets.
- Hook in `parse/dispatch.rs`, shared by statements and pipeline stages
  (`parse/pipeline/stage.rs`), not `parse.rs`. Statements detect before
  `heredoc::layout` counts specs; stages count first, which measured as bash
  parity
  (`c_style_for_a_stage_with_a_shift_and_a_heredoc_is_bash_parity`).

**Run.** Clauses use in-process `arith::eval`. `continue` runs the step,
`break` skips it, outer controls propagate without stepping. Status is the last
body command or 0, so clauses never call `set_last_exit` (task #164).

**Divergences** (bash 5.3.9, pinned in `safe/fdshell/tests/loops.rs`): parse
errors are rc 1, not 2. A `# c` inside a clause is parity in status (rc 1).
`script/unclosed.rs` fires first for whole statements, so
`ArithForMissingCloseParen` is reachable only from fragments.

**`{ …; }` body** (task #394). `keywords/kind/arith_for.rs` answers no keyword
for a head followed by an opener (so braces net zero, no `done` frame), and the
run gate opens the block, with `span_start` pulling in the head. The tail goes
to `parse/group_block::tokens_to_group`, inheriting the group's rules and its
divergences (pipe behind the body, loop behind a pipe, body here-doc, trailing
`&`; pinned in `safe/fdshell/tests/loops.rs`).

**Gap comments** (task #518). The comment arm is `Boundary::Comment` plus
`comment_end` (lands on the newline). The `;` slot must come **before** comment
rows, which keeps bash's rc-2 family rejecting.
`brace.rs::brace_block_behind_a_head` needs the arm too: a `{` in comment text
is no opener. The cond path (task #560) reads the run tail after the last
`&&`/`||` (the #394 rule in `segment/group/prefix.rs`); its parse needs no
comment arm. Still diverging: the loop behind a pipe, and `true ||`, where
fdshell runs the body. Pins: `keywords/kind/arith_for/tests.rs`,
`brace/tests.rs::a_comment_row_hides_a_brace_written_in_its_text`,
`parse/for_block/tests.rs::a_comment_row_in_the_gap_is_bash_parity`,
`safe/fdshell/tests/loops.rs::c_style_for_every_spelling_of_a_gap_comment_matches_bash`,
`::c_style_for_a_gap_comment_in_a_cond_list_is_bash_parity`.

**Filed; do not re-open blind.** #395: `i ++` is parity; what differs is the
fork boundary, glued or spaced
(`safe/fdshell/tests/loops.rs::c_style_for_a_spaced_step_matches_bash`,
`safe/fdshell/tests/arith.rs::arith_spaced_increment_spellings_match_bash`,
`::arith_increment_side_effect_stays_in_the_command`). Landed: #396 glued
`for((` (LESSONS: "The metacharacter boundary is a keyword-word rule"), #397
`${…}` in a clause (`region_scan/brace.rs`), #298 redirects after the closer
(`parse/block_tail.rs`).

## Task #273 completes the arm-granularity rule for `for`/`case`, and the closer search must know the block's word list

- Builders receive **reconstructed** text (`cond/part.rs::reconstruct`, bytes
  plus bodies), so only the depth walk can find the closer.
  `semi::up_to_closing` is the shared truncation (`for`/`case` pass a list rule).
- Read word lists as bash does: `List::Case` scores only an `esac` not followed
  by a pattern `)`; `List::Words` scores nothing. `case_block::literal_indices`
  uses `List::Case` too, since bash never brace-expands a `case` list
  (`brace_expand/protect.rs`).
- A last clause without `;;` puts `esac` in argument position, so
  `case_block::up_to_esac` falls back to the whole list and requires a final
  `esac`.
- Every walk ending a block, byte-level and token-level, needs the same rule
  **and seed** (`segment/block/length.rs::list_seed`, `Place::Words`), or
  `for done in a` closes at the name (#522).
- Body bytes stay out of pre-parse text passes (#311), or brace expansion
  rewrites heredoc bodies and unbalanced quotes report. Terminator lines: #266
  (LESSONS: "A delimiter word is a word: quote removal strips every quote byte").
- Divergence: `case x in x) cat <<T; done;; esac` is rc 1, bash rc 2.

Pins: `tests/heredoc.rs::single_line_block_body_heredoc_of_a_quoted_delimiter_and_unbalanced_body_is_verbatim`,
`::single_line_block_body_heredoc_of_a_brace_word_body_is_verbatim`,
`tests/heredoc.rs::a_terminator_line_with_a_chevron_is_data`,
`tests/heredoc.rs::a_terminator_line_with_an_unbalanced_quote_is_data`,
`tests/brace_expand.rs::heredoc_body_is_verbatim`, `tests/cond_blocks.rs`,
`parse::tests::case_last_clause_no_semi_semi`,
`parse/semi/closing/tests.rs::a_closer_shaped_name_of_a_for_block_is_walked_as_the_name`,
`parse/for_block/tests.rs::a_closer_shaped_name_of_a_for_clause_is_the_name`,
`tests/loops.rs::for_clause_without_in_iterates_the_positional_parameters`.

## A keyword that doubles as a builtin needs the *same* disambiguation at every byte-scanning layer, and the rule must key on what the scanner can actually see

`wait` is a block keyword and a builtin. `segment.rs`,
`comment/depth_delta.rs` (needs `line`+`base` to look past its run) and
`parse/wait_block::is_block` must agree, or REPL completeness diverges. It opens
a block iff the next word (past whitespace, newlines and comment lines) is on a
**later line**, or is a same-line `readable`/`writable`/`finished`/`after`. A
pid, `$!`, name, `;`, quoted word or EOF means the builtin. Keying on pattern
keywords alone breaks `wait\ndone`; keying on "not a pid" breaks
`wait; echo hi`, and scanners see a literal `$!`.

## Recognize the `{ …; }` group at the byte level, and skip a nested group whole

- `segment/group/word.rs::is_opener_boundary` backs both `opens` (word) and
  `opens_at` (byte). The byte form must check the byte itself, or `g` in
  `local v=1; g` opens a group. `ScanState::at_word_start()` is the shared
  guard.
- The span is the whole statement (`statement_end`), so `} > out`, `&&` and `|`
  stay inside. `skip_group` treats later groups as opaque, which keeps
  `group_depth` balanced in `cond/boundary`.
- A group runs in the current shell: `exec >file` inside is permanent, so
  `Scope::restore` must not undo it.
- `time [-p]` and arithmetic-`for` heads are transparent prefixes
  (`span_start`, `trails_cond_op`, `trails_cond_head`). Pipes behind a group
  work (#186); behind an arithmetic-`for` body they still diverge.
- Only the **byte** form counts end of input (#402), since the word form is
  reached by arguments (`echo {`). Every byte caller, including
  `statement_end`'s tail arm, must AND `group_at_run`.

Pins: `segment/group/word/tests.rs`, `segment/group/tests.rs`, `cond/tests.rs`,
`keywords/kind/arith_for/tests.rs`, `repl/complete/tests.rs`,
`function_call::tests::nested_calls_restore_the_inner_frame`,
`tests/group.rs::exec_in_a_group_is_persistent`,
`::group_body_runs_in_the_current_shell`,
`tests/repl.rs::a_brace_at_the_end_of_input_buffers_in_command_position`,
`tests/group.rs::a_brace_at_the_end_of_input_reports_its_missing_closer`.

## Gate the brace word by the clause rule; a definition's body brace is the carve-out

`keywords/position/score.rs::scores` gates `{`/`}` by place like any keyword
(task #189), so `echo }` in a body is data and `if { true; }; then` works.

- Carve-out: `function f {` puts `{` at `Place::Data`. `definer_body_brace`
  asks `segment::group::definer_at_run` about the run's **tail**, so nested
  definers work. `f() {` needs nothing.
- Byte counters (`brace/block.rs::scan_brace_block`, `cond/boundary.rs`,
  `cond/boundary/gate.rs`) share `segment/group/depth.rs` (task #193).
- A counted opener restarts the run, or a nested group at body start is missed.
- The clause test reads the whole run tail, not the last word (`echo then {`
  must not count).
- `}` also follows a compound closer (set of `parse/semi/preceded.rs`).

Pins: `keywords/position/tests.rs::brace_words_follow_the_clause_rule`,
`tests/group.rs::literal_brace_argument_in_a_block_body`,
`::nested_group_at_the_body_start_keeps_the_depth`,
`tests/block_bodies.rs::the_def_site_needs_a_terminator_before_its_closing_brace`.

## A group after `&&` is a cond part: skip its span, never flush the run before it

`group_at_run`: empty run is a block; run ending in `&&`/`||` is a cond part;
else the brace is data. A cond part's group is skipped whole (`skip_group`), so
short-circuit applies to it and its `;` never splits. Flushing the run instead
ran `false && { … }` and cut the statement at a raw offset. Pins:
`tests/group.rs::group_part_respects_the_cond_short_circuit`,
`::substitution_group_after_operator_keeps_the_run_before_it`,
`segment/group/tests.rs::group_after_and_stays_a_cond_part_not_a_block`.

## An unclosed brace scan ends at the line length, so the group's span end needs no clamp

In `segment/group/block.rs::group_block` the unclosed span end **is** `close`,
so the old `min` and `+ 1` were removed (CATCHING_MUTANTS rule 24). Remaining
pins, in `segment/group/tests.rs`: `span_ends_past_the_closing_brace`,
`glued_comment_after_the_closing_brace_ends_the_statement`,
`a_multi_line_group_claims_no_bodies`, `unclosed_group_is_open`.

## A statement-prefix keyword must be transparent in *every* first-word scorer

`time [-p]` must be stripped by **every** first-word scorer, by the same rule:
`keywords::keyword_delta`, `segment::group::group_at_run`, `prefix_start`, the
consumer `parse/time_block.rs` and the definer scorer. A miss splits the block
or runs `-p` as a command.

- Share one helper (`strip_prefix`/`strip_trailing_prefix`,
  `segment::group::prefix.rs`) that repeats `time` + optional `-p` pairs.
- Definers: strip inside `keywords/function.rs::function_def_name`/`definer_len`
  (prefix-inclusive), task #861.
- Exception: a prefixed definer behind `|` is refused, as in bash
  (`midrun::span_end`, `segment/block/opener.rs::opens_run`).

Pins: `parse_prefix_run_matches_time_prefix_len` (pin each spelling:
`&& time {`, `-p`, `time time -p`),
`keywords/function/tests.rs::time_prefix_is_transparent_to_the_definer_gate`,
`segment/group/prefix/tests.rs::definer_runs_opens_the_body_group`,
`parse/time_block/tests.rs::function_definition_is_timed_whole`,
`tests/time.rs::function_definition_is_timed`.

## A verbatim token span cannot reach a block's closing keyword

Tokenization stops at the first separator, so `parse::semi::verbatim` covers
only `while false`. Use the token span for statement text and the segment span
minus the prefix (`text.subslice`) for block text.

## A keyword block is opaque to the cond-list split — and `scan_block`'s end is a *run* end, not the closer's end

`&&`/`||` inside a block is the block's own cond list (conditions run through
`run_cond_list`, task #491), so `cond/boundary::next_boundary` splits only at
`group_depth == 0 && block_depth == 0`. It counts keywords with
`cond/boundary/block.rs::word_delta` (`keywords::keyword_delta`, which already
strips `time [-p]`). Braces score ±1 inside a block (as `comment::depth_delta`
does, so a literal `}` argument eats the closer:
`tests/group.rs::literal_brace_argument_in_a_block_body`). At top level a group
opener scores 0, and the group arm's `group_at_run` keeps `echo { && echo b`
split.

1. **`comment::scan_block` returns the closer's separator, not its word end**
   (runs break only at `;`, newline, EOF), so jumping over a block with it
   swallows `done && echo b`. The cond scan therefore counts depth. The mid-run
   span (`segment/block/midrun.rs`) **relies** on the run end
   (LESSONS: "A keyword block after `&&` is a cond part").
2. **Opacity is region-aware** (task #304). The counter is always active;
   heredoc body regions are skipped whole in a statement's text and scanned
   for `&&`/`||` in a block's text (`cond/boundary/body.rs`), and only when the
   `<<` sits in a **clause**. Body-position regions are body data. Disabling
   opacity for heredoc-carrying blocks would break all their operators
   (alarm: `tests/heredoc.rs::block_heredoc_cond_run_and_and_in_body_splits_part`).
3. **A keyword scorer asks command position, not word start.** Otherwise
   `echo x > if && echo b` writes `x && echo b` into `if` (data corruption).
   Gate the top level **and** block bodies, including `# done` comment lines
   (LESSONS: "One clause rule, three scorers").

**Clause vs body mode.** `then`/`else`/`do` score 0, so depth cannot tell
`if cat <<X; then` from `if :; then cat <<X`. The mode
(`cond/boundary/block/clause.rs`) follows `keywords/position::after`'s rule,
with the keyword set shared through `keywords/position/clause.rs`.

- Feed it the `(delta, place)` pairs of the existing walk
  (`cond/boundary/block.rs::Modes`). A second walk would duplicate its
  heredoc, comment and quote skips.
- The innermost open block carries the mode; a closer inside a body region
  never reaches the stack.
- `step` zips regions with `scan::heredoc::operator_sites` over the **same
  window** (one region per operator).
- `Modes::mode_at` defaults to `Mode::Clause` for an unrecorded site, which can
  only lose a split, never invent one.
- Braces push nothing: a group keeps the surrounding mode.
- A word ending in `)` sets body mode only in `case` and event-`wait` blocks
  (task #430), decided at the push. `after`'s `)` row stays ungated because it
  answers command position.
- A definer's group body is counted by the group arm
  (LESSONS: "A definer word makes its body brace a group opener for the cond layer").

**Accepted divergences** (fdshell rc 1, bash rc 2 unless said): `<<` in any
clause (condition, `elif`, group or nested block in a condition);
`if (cat) && cat <<X; then`; an unterminated heredoc inside a block. At fdshell
rc 0 against bash rc 2: `if (echo a); then cat <<X; then` and
`if :; then echo a); cat <<X`. The unbounded `while :; do cat <<Q` … `done &&
echo tail` hangs in both shells, so pin the bounded form.

Pins: `tests/cond_blocks.rs::and_in_a_block_that_carries_a_heredoc_runs_the_block`,
`::and_in_a_block_with_an_unterminated_heredoc_is_a_parse_error`,
`::keyword_words_in_argument_position_split_the_body_operators`;
`tests/heredoc.rs::and_in_a_body_position_heredoc_region_is_body_data`,
`a_body_position_heredoc_region_in_every_block_shape_prints_its_body`,
`a_clause_position_region_still_splits_the_block_text`,
`tests/heredoc.rs::a_word_ending_in_close_paren_in_an_if_clause_splits_the_region_again`,
`tests/heredoc.rs::comment_block_closer_in_a_block_body_line_is_inert`,
`tests/heredoc.rs::comment_block_closer_in_a_heredoc_body_region_is_inert`,
`tests/heredoc.rs::a_comment_behind_a_heredoc_line_is_the_statement_level_parity`
(#333),
`tests/heredoc.rs::a_comment_terminated_line_starved_rows_reach_parity_and_deferred_rows_keep_their_owners`
(#364);
`cond/boundary/body/tests.rs::a_block_closer_inside_a_body_region_never_reaches_the_stack`,
`::block_regions_split_on_their_earliest_operator`;
`cond/boundary/block/tests.rs::keyword_shaped_argument_words_keep_the_split`,
`in_block_words_follow_the_clause_rule`;
`keywords/position/tests.rs::the_clause_keyword_set_is_one_set_with_after`,
`::glued_case_clause_close_moves_the_place_to_command`.

## A cond-list heredoc arm's `b == b'\n'` guard: a missing mid-run pin, then a dead-code equivalence, then a kill

Before calling a mutant equivalent, prove the branch is reachable; if the gap
is a pin, write down the shape that would kill it. The `cond/boundary.rs`
newline guard differed only for a **mid-run** `<<`; it was dead code under the
old `heredoc::skip_region`
(LESSONS: "Re-deriving an already-set flag is dead code with equivalent mutants")
and became killable after #234. Pins:
`tests/cond_blocks.rs::mid_run_heredoc_keeps_the_body_inside_the_part`,
`tests/heredoc.rs::midrun_block_body_heredoc_is_region_scanned`,
`cond::boundary::body::tests::statement_regions_are_skipped_whole`,
`cond::tests::line_start_words_keep_the_closer_and_argument_gates`.
Where only the cursor is observable, pin it:
`segment/block/keyword/tests.rs::an_unclosed_block_resumes_one_past_the_text_end`
(site in `segment/block/keyword.rs`).

## The cond-boundary region rule: its `+ 1` terms and the region `end` bound are pinned at the helper's granularity

Never accept a `+ 1` identity on program-level reachability: unit-test the
helper with text the program rejects (CATCHING_MUTANTS rule 19). An "offset is
equivalent" claim must name the byte it lands on.

- `line_bodies_for_line(line, anchor, nl + 1)`: pinned by an unterminated
  delimiter quote,
  `cond/boundary/body/tests.rs::window_end_is_one_past_the_runs_newline`.
- `scan/heredoc/line_start`'s `n + 1`:
  `scan/heredoc/opaque/tests.rs::a_window_starting_on_the_claiming_line_blinds_the_terminator_chevron`,
  `scan/heredoc/line/tests.rs::line_start_anchors_past_the_preceding_newline`,
  `cond/boundary/body/tests.rs::region_window_is_the_runs_own_physical_line`.
- `operator_in_region`'s `while i < end`: a region ends one **past** the
  delimiter newline (`scan/heredoc/full`), so pin a pair written there:
  `::a_pair_written_past_the_region_end_is_not_the_regions_operator`.
- A successor-byte operator test needs the **lone** byte:
  `::a_lone_ampersand_or_pipe_in_a_scanned_region_is_data`,
  `::an_operator_inside_a_quote_or_substitution_is_data`.
- The `regions()` start filter stays deleted; `full.rs` documents the
  reversed-range tail region (it would no longer be a no-op, #364).

## A region window and the skip derived from it are one pair — only on the success path

`parse/cond_bodies.rs` anchors the `operator_delims` window and the
`operator_count` skip at `line_start_of(line, cond_start)`. Adding `k`
operators adds `k` regions and raises the skip by `k`, so
`regions[skip..skip + ops.len()]` is anchor-invariant. Since #364 every
operator gets exactly one entry (the first unterminated one claims the rest of
the stream), so the anchor is observable through that claim.

- Scope an equivalence claim to the path it argues about. Measure mutants with
  no parallel load, suite twice: `-j4` flakiness reports false kills.
- A region is a byte range of **whole lines**, except the last. Bodies are
  concatenated, so close every region followed by another and leave the last
  byte-exact. `contents()` copies region text verbatim; the parse layer warns,
  once per operator, on execution only.
- The tail claim resumes at text end (swallowed lines are body data), in
  `segment/line/flush.rs::flush_line`, `segment/block/keyword.rs` and
  `parse/cond_bodies.rs`. A swallowed closer leaves the block unclosed (rc 1,
  bash 2).

Pins: `parse/cond_bodies/tests.rs` —
`condition_bodies_of_a_text_starting_with_a_newline`,
`condition_bodies_of_an_incomplete_line_stream_take_the_empty_tail`,
`condition_bodies_skip_the_regions_claimed_before_them`,
`condition_bodies_skip_is_exact_when_a_tail_region_is_present`,
`condition_bodies_claim_the_mid_line_region_of_a_multi_line_condition`,
`condition_bodies_extracted_from_block_text`.
`scan/heredoc/opaque/tests.rs::a_window_starting_on_the_claiming_line_blinds_the_terminator_chevron`,
`scan/heredoc/line/tests.rs::line_start_anchors_past_the_preceding_newline`,
`::line_bodies_of_a_partial_stream_keep_the_complete_regions`,
`scan/heredoc/full/tests.rs::contents_keeps_the_regions_own_text`,
`…_closes_a_region_that_ends_mid_line`, `…_of_a_spent_stream_is_empty`,
`…_rebuild_stays_an_end_of_file_shape`; `cond/` region pins
`a_body_position_region_is_the_bodys_own_data`,
`block_regions_split_on_their_earliest_operator`,
`region_bytes_never_fold_into_the_callers_state`,
`gate_end_skips_the_gated_and_list_to_its_separator`;
`tests/heredoc.rs::a_multi_line_block_with_a_tail_claim_past_the_closer_is_a_parse_error`,
`::single_line_block_body_heredoc_of_an_incomplete_line_stream_prints_the_complete_arm`,
`a_line_whose_first_heredoc_is_unterminated_claims_the_stream`,
`a_heredoc_behind_an_ampersand_reports_a_missing_body`.

## A keyword block after `&&` is a cond part: the group rule applies verbatim

The run's first word is not command position. Apply `group_at_run`'s three-way
rule (run start / cond part, skipped whole / argument) to keyword blocks and
definitions in `segment/block/midrun.rs`, `cond/boundary/block.rs::word_delta`
and the executors; pin each layer.

- The span ends at the closer's run **separator**, not `comment::scan_block`'s
  run end, so `done && echo y` stays and `; echo tail` survives.
- Strip `time [-p]` (all spellings); `&& time { …; }` belongs to the group arm.
- `opener_len` rejects glued prefixes (`whileish`) and answers `None` for `{`.
- Gate on `keyword_delta == Some(1)` (`span_end`), not on length: a span over
  the builtin `wait` swallows `;` and can hang a loop. A `name()` without `{`
  is word data.

Pins: `segment/block/midrun/tests.rs` (incl.
`the_scored_gate_keeps_the_builtin_wait_word_data`),
`segment/tests.rs::midrun_keyword_block_stays_one_statement_in_the_run`,
`tests/cond_blocks.rs::builtin_wait_mid_run_stays_word_data`,
`::event_case_wait_mid_run_keeps_its_block_span`,
`::operator_adjacent_to_a_block_makes_the_block_a_cond_part`,
`tests/loops.rs::mid_run_builtin_wait_keeps_the_loop_body`,
`tests/wait.rs::builtin_wait_after_a_cond_operator_stays_the_builtin`.

## An empty block arm body is a parser rule, not a syntax nit

bash requires a non-empty list after `then`/`else`/`do`, and `while true; do;
done` would loop forever. Enforce in the parser: `parse/semi.rs::block_body`
(beside `trim_semi`) at the arm sites in `if_block.rs`, `elif.rs`,
`while_block.rs`, `for_block.rs`. `first_end - 1` in `tokens_to_if` is needed;
the loop builders must not copy it
(LESSONS: "Redundant boundary ±1 produces equivalent mutants").

- Conditions (#299): `block_condition` at `semi.rs::span_verbatim`,
  `elif.rs`, `while_block.rs`. Test the **trimmed** slice (raw always holds
  `;`). A guard at the minimum reachable index (`do_idx >= 2`) is dead: delete.
- `case` word (#415): own trimmed test (`case: empty word`); quoted `""` and
  `";"` are words.
- Stay legal: empty `case` arms, empty `for` word list, `for ((;;))`.
- Empty function body: #302.

Pins: `parse/tests.rs` (`empty_then_body_is_err`, `empty_elif_body_is_err`,
`empty_else_body_is_err`, `empty_do_body_is_err`,
`for_semi_before_done_reports_before_the_empty_body`,
`empty_condition_pins_the_body_message`,
`non_empty_and_case_bodies_stay_green`, `empty_if_condition_is_err`,
`empty_elif_condition_is_err`, `empty_loop_condition_is_err`,
`non_empty_conditions_stay_green`),
`parse/semi/trim/tests.rs::block_condition_rejects_a_trimmed_empty_slice`,
`tests/block_bodies.rs`, `tests/block_conditions.rs` (bounded children),
`parse/case_block/tests.rs::the_empty_word_is_the_word_error`,
`tests/case.rs::an_empty_case_word_is_a_parse_error`.

## A `case` arm is a command list: empty at `esac`, and its stray `)` is the missing `;;`

- An arm may be empty; never call `block_body` for it. Use a flag for the
  pattern `)` (`ensure!(closed_paren, CaseMissingCloseParen)`), not position:
  newlines tokenize as `;`.
- A depth-0 `)` inside the `;;` window: after a word-list-place word it is the
  pattern paren; after a command-position non-operator word it is `missing ';;'
  between clauses` (#300); otherwise `case arm: unexpected ')'` with a caret
  (#419).

Gates:
1. `opens_groups` counts `(` (subshell, definer, array `m=(1`) over every byte
   and its quote mask, only in command position.
2. A `((` region owns two closers; `((` glued in a word (`m=$((1))`) is not
   counted. A `((` first pattern seeds the walk.
3. Quoted `")"` is excluded by `keyword_word`.
4. Neighbouring words or word edges are not enough; count the whole arm.
5. A quoted `\` arrives as a quoted pair: test the counter with a hand-written
   mask (`MaskBit::from_quoted`).

Layers: heredoc bodies are blanked (`parse/token/statement/mod.rs`). Byte scans
see `b)esac` whole and read the closer from inside the word
(`keywords/position/paren.rs`, `comment/depth_delta/word_step.rs`);
closer-shaped **patterns** stay data
(LESSONS: "A word-list rule lives at **two granularities**"), and
`case_block/literal.rs` stays lenient. Array assignment
(`parse/array_literal.rs`, `state/shell_arrays.rs`,
`substitute/array_fields.rs`) is separate (#422). Since #750 a word-start `(`
is an operator, so `echo (b) )` bails `Stray::ClausePattern`.

Pins: `parse/case_clause/tests.rs`, `parse/case_clause/stray/tests.rs`,
`stray/verdict/tests.rs`, `keywords/position/paren/tests.rs`,
`comment/tests.rs`, `parse/tests.rs::case_*`, `parse/case_block/tests.rs`,
`parse/case_block/literal/tests.rs`, `tests/arrays.rs`, `tests/case.rs`
(`a_paren_the_arm_command_list_cannot_take_is_refused`,
`a_closer_glued_behind_a_pattern_paren_closes_the_block`,
`the_semi_and_ampersand_clause_terminators_run_the_next_clause`,
`the_glued_only_boundary_stays_as_measured`),
`parse/case_clause/terminator/tests.rs`.

## A definer word makes its body brace a group opener for the cond layer

The run rule alone made `f() {`'s brace data, so a body `&&` split the
definition. `segment/group/prefix.rs::definer_at_run` (via
`segment/group/depth.rs`, used by `cond/boundary.rs`) opens a group when the
run is exactly the definer words (`keywords/function.rs::definer_len`) plus
`(`/`)`/space.

- Keep `group_at_run` unchanged: the segment layer must not flush `f()`, while
  the cond layer must treat the body as opaque.
- No word filler (`f() echo {` is an error in bash).
- Count the brace in `group_depth` only, never `block::word_delta` (it would
  score twice). See LESSONS: "A `max(0)` clamp on the closer does NOT make
  `+=`→`-=` on the opener equivalent" and
  LESSONS: "Byte-level definer words must be the tokenizer's tokens".

Pins: `keywords/function/tests.rs::definer_len_*`,
`segment/group/prefix/tests.rs::definer_*`, `cond/tests.rs::definer_*`,
`::operators_around_a_definition_split_the_list`,
`tests/cond_blocks.rs::definer_body_operators_keep_the_definition_one_part`,
`::definer_with_cond_operators_around_it_splits_the_list`,
`tests/group.rs::definer_body_keeps_the_nested_group_depth`.

## A block's closing keyword has a rule of its own: `;` before it, except after a compound command

Scan and builders must both know both halves.

- Scan: `keywords/position.rs::after` restarts command position after a closer
  only from `Place::Command`.
- Builders: `parse/semi/preceded.rs::is_closer_predecessor` +
  `ensure_before_closer` (`;`, newline, `&` or a closer; raw-span gated), at
  `if`/`while`/`for`/definer (#424) and group (#425,
  `group_block/comment.rs::terminates_closer`).
- Clause keywords restart command position under `!Place::Data`, not
  `== Command`, or `case` pair payloads break.
- Check after the condition and before the bodies, so messages stay owned.
- `;;` is not this rule's (`then echo a ;; fi` stays rc 0).
- Never-run bodies are not parsed (rc 0, bash 2). Count `bash≠0, old≠0, new=0`
  rows separately when auditing.
- Flip pins that imitate an old gate. For a restored rc, record owner, flipper
  and restorer (#301/#354).
- A dangling `||` is answered by `cond/part.rs::run_part`
  (LESSONS: "A `;` token is a newline in disguise"); line-end operators join in
  the scan (#492).

Pins: `keywords/position/tests.rs`, `parse/semi/preceded/tests.rs`,
`parse/semi/closing/tests.rs`,
`parse/tests.rs::glued_closer_reports_the_missing_semicolon_not_an_empty_body`,
`tests/block_closers.rs` (incl. `a_never_run_body_is_never_parsed`),
`tests/block_bodies.rs`, `tests/cond_blocks.rs`, `tests/group.rs`,
`cond/boundary/block/tests.rs`,
`tests/cond_blocks.rs::a_dangling_cond_operator_in_an_if_body_…`,
`tests/block_bodies.rs::a_dangling_cond_operator_before_a_block_closer_…`.

## One clause rule, three scorers: closers and openers do not share one gate

`keywords/position.rs` is the one state machine for every walk over block text:
cond-boundary counter (`cond/boundary.rs`, `cond/boundary/block.rs`), span
scan (`comment/depth_delta`), closer search (`parse/semi/closing.rs`), `case`
stray-paren walk (`parse/case_clause/stray.rs`) and `;;` walk
(`parse/case_clause/extract.rs`). All rules are measured against bash.

1. **Place gate.** Openers score in `Command`; closers in `Command | Pattern`
   (after `in`), or `case x in esac` breaks. A `max(0)` clamp hides the
   imbalance until a split lands inside the block.
2. **Transitions apply to every word and use the scoring gate.** A
   keyword-shaped argument (`echo if`) stays data (guard `!Place::Data`). A
   closer in command position restarts it; glued `x)` → `Command` (last byte);
   `in` → `Pattern` (ungated); `time [-p]` is transparent; `#` → `Data`.
3. **Braces use the same gate** (task #189), except `definer_body_brace`; byte
   counters too (task #193, `segment/group/depth.rs`).
4. **Closer kind.** Depth is a typed stack (`keywords::Closer`, `Pairing`)
   seeded with the entered block's closer. A mismatched closer scores 0 and
   leaves `Data`. Only `keywords/position/score.rs::closer_matches` decides.
   The stray walk passes `None`, and that stray-closer clamp is deliberate.
   Stacks are per-scorer: the span scan pairs braces; the cond scan leaves them
   to `group_depth`. Seeding also makes `done` in a `case` pattern list a list
   word (LESSONS: "A word-list rule lives at **two granularities**").
5. **Newly unclosed forms** (`while true; do echo x done`, `if test fi`)
   report `parse error` rc 1 (bash 2). Detailed frames stay in `parse::tests`;
   add no run-level variants.
6. **Short-circuit gate scope.** A skipped `||` chain ends at the first `;` at
   depth 0 (`cond/boundary/gate.rs::gate_end`). Reset `state.word_active` at
   the start and score full `word_delta` so depth closes; either miss hangs.
   The `&&`-failure path skips to `||` (`parts::skip_to_or`): the asymmetry is
   parity.
7. **A glued payload is a word.** Byte scans use `Glue`; token scorers see
   `a||if` whole and use `keywords::pair_payload` with the quote mask (task
   #530; byte callers pass `&[]`). Never put this in `keyword_delta`: it is
   also the leading-word-only run-open test.
8. **No profile split exists here.** A suspected `opt-level = 0` miscompile was
   the rule itself (a payload behind data is `Place::Data`). Pin what the rule
   sets; never exempt a shape from unit tests on a toolchain excuse.
9. **Foreign closers are word data**, so the body keeps its tail. A closer in
   command position with an **empty** pairing is stray (task #436; lone `}`
   #467): `Pairing::decision` answers, `Pairing::apply` is unchanged. The run
   path (`segment/marks.rs`) asks for braces; `Pairing::observe` must not
   record them, or a glued definer body reads as stray. A body closed by its
   own closer above `break` hangs as in bash: terminating it is a regression.
10. **`;;` belongs to the arm's own level** (task #418).
    `parse/semi/closing/walk.rs` serves both searches, differing in the stop
    test (pairing empty vs back at seed). Ask at payload apply **and** token
    end (`{&&fi`). Subshells keep no depth, so `;;` inside one is unfixed; a
    **second** nested clause in an arm diverges (pinned).
11. **Clause keywords belong to the builder's level** (#544, fixes
    #556/#558). `parse/semi/preceded.rs::find_preceded_by` uses the walk with
    `depth == seed`, so a nested block keeps its own `then`/`do`. The seed also
    refuses needles past the closer (`for_block` searches before
    `up_to_closing`).
12. **Count only openers the closer gate can repay** (#751). A `(` inside an
    open keyword block is body text. Both
    `parse/subshell_block/closing.rs` and `segment/subshell/pair.rs`
    (`block_open`, #811) obey this; top-level nesting still deepens (#316).

Pins:
- Gates: `keywords/position/tests.rs::closers_score_in_command_and_pattern_positions`,
  `tests/cond_blocks.rs::case_list_position_scores_closers_not_openers`,
  `cond/boundary/block/tests.rs::in_block_words_follow_the_clause_rule`,
  `cond/tests.rs::line_start_words_keep_the_closer_and_argument_gates`,
  `tests/heredoc.rs::comment_block_closer_in_a_block_body_line_is_inert`.
- Pairing (`tests/cond_blocks.rs`): `a_stray_closer_in_command_position_reports`,
  `mismatched_closers_in_a_loop_body_are_word_data`,
  `a_mismatched_closer_that_leaves_no_closer_is_a_parse_error`,
  `a_closer_shaped_case_pattern_list_word_is_a_word`,
  `a_loop_body_that_never_returns_is_bash_parity`,
  `a_loop_body_that_never_returns_reports_where_bash_refuses_the_line`; also
  `keywords/pairing/tests.rs::the_decision_reads_the_same_stack`,
  `::depth_is_the_level_the_walk_reads`,
  `comment/tests.rs::the_scan_records_a_top_level_closer`.
- `;;` and needles:
  `parse/case_clause/tests.rs::the_window_search_skips_a_nested_block_s_own_window`,
  `parse/case_clause/stray/tests.rs::the_window_test_reads_the_region_it_now_spans`,
  `tests/case.rs::a_nested_block_in_an_arm_keeps_its_semi_semi`,
  `parse/semi/closing/tests.rs::closing_index_walks_the_block_depth`,
  `parse/semi/preceded/tests.rs::a_needle_inside_a_nested_block_belongs_to_that_block`,
  `tests/block_conditions.rs::a_block_written_in_a_condition_slot_is_the_test`,
  `::a_nested_block_that_does_not_carry_the_needle_stays_at_parity`.
- Subshell:
  `parse/subshell_block/tests.rs::an_opener_inside_a_keyword_block_is_not_counted`,
  `tests/subshell.rs::a_subshell_behind_a_keyword_block_opener_spans_the_outer_paren`,
  `::a_subshell_at_a_command_run_inside_a_keyword_block_spans_the_outer_paren`,
  `segment/subshell/tests.rs::an_opener_at_an_accepted_run_inside_an_open_block_nests`.

## A hand-written score derived from a recognition table moves its `Some(0)` to `None` — audit `is_some` consumers first (task #309)

`keyword_delta` is now a one-line projection of `keywords/kind.rs::keyword_kind`
(`Opens → 1`, `Closes → -1`); keep it one line so kind and score cannot drift.
The builtin `wait` changed from `Some(0)` to `None`: before such a change, grep
callers for `is_some`, `unwrap_or` and `== Some(`. `script/unclosed.rs::closer`
reads the same table. Pins:
`keywords/tests.rs::keyword_delta_wait_block_vs_builtin`,
`script/tests.rs::OPENERS`.

## `getdents64` entry order is a filesystem property, not a kernel guarantee

`.` need not come first (ext4 returned it last). Test directory listings as
sets, and walk records by `d_reclen`, not at a fixed offset. Pins
(`tests/getdents64.rs`): `reports_type_and_reclen_for_a_record`,
`dir_batch_iter_yields_dot_with_dir_type`.

## The cond-list gate window starts behind the pair; its 2-byte back-step is equivalent until it underflows (task #326)

`cond.rs::run_cond_list` sets `after = i + 2`. A `+`→`-` back-step adds only
pair bytes and whitespace, which the gate's run rules normalize (`strip_at`,
`group_at_run`), so it is equivalent except for a one-byte left operand glued
to the pair (`:||echo b`), where `i - 2` underflows: rc 101 in dev (killed),
wrapped and equivalent in release. Pins:
`tests/glued_pair.rs::one_byte_operand_glued_to_the_pair_keeps_the_gate_behind_the_pair`,
`safe/fdshell/src/tests/run.rs::the_or_gate_skips_from_behind_the_operator_not_the_left_word`.
`+`→`*` is killed by
`cond/tests.rs::gate_end_skips_the_gated_and_list_to_its_separator` and
`tests/run.rs::short_circuit_gate_consumes_the_gated_list_bodies`.

## The block-opener gate is a separator rule, so every arm that flushes a run must consult it (task #354)

`segment/block/opener.rs::opens_run` is the one owner; the separator,
`&&`/`||` and `&` arms must all call it (`open_at_amp` clears `word_active`).
A word-start `&` is a terminator (`parse/semi/preceded.rs`,
`Term::Semi`/`Term::SemiAmp`), and the body slice keeps it so the body's own
scan marks background; thread no flag. Do not relax `segment/bg/split.rs::peek`:
statement-level `echo a & ;;` must stay an error.

**Tests create no files in the package directory** (#465), which is the CWD of
other tests. Use a guarded pid+counter scratch dir
(LESSONS: "pid + counter is collision-free only if the dir dies with its process");
CWD-dependent pins chdir into their own (nextest isolates processes). SIGKILL
runs no `Drop`. Pins: `tests/async.rs`,
`glob/tests.rs::relative_pattern_walks_from_the_base_fd`,
`glob::tests::relative_pattern_walks_from_the_base_fd`.

## A `;` token is a newline in disguise: the body-slice rule must read the token's byte (task #355)

The tokenizer (`parse/token/step.rs`) emits a `;` token for `;`, newline and
`)`, so same-line rules must test `line[token.start] == b';'`.

- Body slices keep a real `;` glued behind `&` (`parse/semi/trim.rs::trim_body`,
  `body_end`, `trim_condition`, `preceded::amp_semi`), so the body scan rejects
  it. Only slice **text** pins see this (`parse/semi/trim/tests.rs`).
- Read `;;` glue from byte ranges, not token words.
- Patterns, `case` word and `for` list keep plain `trim_semi`. A plain `&` in a
  `for` list is rejected by `for_block/words.rs::rejects_operator_word` (#360,
  #524): on the untrimmed slice, before other validators
  (LESSONS: "A separator-shaped word needs the span gate").
- A newline after `&&`/`||` joins in the scan (#492, `segment/join.rs`). Lines
  with heredoc bodies join in the runner (`script/merge.rs`) with **spaces**;
  data newlines (quoted, comment end) stay. `segment/line/flush.rs::run_joins`
  records offsets. A comment mid-chain still splits (pinned).
- Conditions run every command and gate on the last, via `scan_segments`
  (#498, #557).
- Empty `case` clause list: newline legal, real `;` not
  (`parse/semi/preceded.rs::semi_byte`, #415).
- Stray `;;` (#423): token-level stop re-reads bytes
  (`parse/semi/semisemi.rs::real_pair_gap`) so newline tokens do not pair.

Pins: `tests/heredoc.rs`, `repl/complete/tests.rs`, `cond/units/tests.rs`,
`tests/cond_blocks.rs::the_condition_runs_every_command_and_gates_on_the_last`,
`parse/case_block/tests.rs::a_semicolon_byte_in_an_empty_clause_list_is_the_clause_error`,
`tests/case.rs::a_semicolon_byte_in_an_empty_clause_list_is_a_parse_error`,
`parse/semi/semisemi/tests.rs`, `tests/semi_semi.rs`.

## A condition slice **cuts** the `&`: the job fact travels as a parsed-block field (task #356)

Bodies are re-scanned and keep `&`; the parse layer rejects a bare `&` in a
condition (`parse/command_args.rs`), so `trim_condition` cuts it.
`parse/semi/trim.rs::condition_background` records it once
(`IfBlock`/`ElifArm`/`LoopBlock::cond_background`) for `run_cond_list`'s
`background` argument; since #716 the whole list is one job.

- It reads the `;` token's byte: newline steps back, real `;` stops. Only
  slice-level bool pins kill the arms. `if true && & then` records no job
  (equivalence class).
- The `for` list never calls it.
- `run.rs::run_parsed`'s arm list solely owns the flag, including
  `break`/`continue`/`return` (#362); compounds #705.
- Job pins observe the **record** (one per condition run), end with `wait`, use
  `run_bounded`, and read the pid from a file, not stdout.

Pins: `parse/semi/trim/tests.rs`,
`src/tests/run.rs::a_loop_control_keyword_with_the_ampersand_records_a_job`,
`run/async_job/tests.rs::loop_control_dies_with_the_child`,
`tests/async.rs::a_loop_control_keyword_with_the_ampersand_is_a_job`,
`tests/cond_blocks.rs`.

## A parse-level keyword inherits an operand grammar — check the grammar you inherit (task #290)

`unset` reused the `%`-name grammar, so `unset v` was a parse error that killed
the whole statement. Before reusing a grammar, list what it **rejects**. bash
validates no `unset` operand, so the detector (`parse/detect_keyword.rs`) is
infallible; options report at run level (#510,
LESSONS: "The option-word grammar is said once; the spec is data and each surface keeps its meanings, status and wording").

- One owner, `ShellState::unset_var` beside `set_var`: `strings`, `exports`,
  inherited `environ` (else `$HOME` and `exec/environ.rs::get_environ` still see
  it) and `ifs`.
- `unset %x` closes the fd, drops the array, detaches a named task; a plain name
  touches no fd. `$_` is the last operand, else `unset`.
- Open divergences: `unset NAME` keeps a function (#386); `builtin unset` (#335).

Pins: `tests/cd_expand.rs`.

## A keyword block behind a `|` is a command: the command-position rule has a fourth arm, and every reader of that rule must carry it

`Stage::{Command, Block}` (#292). All readers move together:
`segment/block/stage.rs`, `segment/group/stage.rs`,
`keywords/position/payload.rs`, `cond/boundary/block.rs`,
`parse/pipeline/stage.rs`, `pipeline/child/block.rs` (`run::run_parsed`).
Detect the pipe with `parse::pipeline_pipe`, never a byte compare. Groups are
`group_at_run`'s `Some(false)` arm (#186). `time` behind `|` stays word 0 (rc
127, bash 2).

Pins: `tests/group.rs::the_group_runs_as_a_pipeline_stage`,
`segment/group/prefix/tests.rs`, `parse/pipeline/tests.rs`, `tests/loops.rs`,
`tests/pipeline.rs`, `tests/cond_blocks.rs`, `segment/block/stage/tests.rs`.

## A construct opened mid-run is invisible to the REPL unless the scan records its closedness (task #294)

Mid-run constructs flush as statements, so the scan carries
`Book::midrun_open` → `flush_line` → `Statement::midrun_open` for
`repl/complete.rs`.

- Set it in all three arms, each with its own unit row: `group/opener.rs::scan`,
  `block/midrun.rs::skip`, `block/stage.rs::skip`.
- `run_script` ignores it; the parse layer owns the error.
- Unclosed spans resume at `line.len()`, so stamping the whole flush is sound.
- fdshell runs the prefix before a broken construct (bash runs nothing): pinned.
- Heredoc bodies are never scanned for openers.
- A run-start group swallowing a tail needs `Segment::Block::midrun_open`.
- A field, not a new `Segment` variant (~35 match arms).
- End-of-input `{` buffers via the byte predicate only (#402).

Pins: `segment/group/tests.rs`, `repl/complete/tests.rs`,
`segment/tests.rs::a_heredoc_body_hides_a_midrun_opener_from_the_stamp`,
`tests/repl.rs::statements_before_an_unclosed_midrun_run_at_eof`,
`::a_closed_group_with_an_unclosed_tail_group_buffers`.

## A block's tail is parsed **at** its closer, by one module every builder shares (task #298)

`parse/block_tail.rs` parses redirections at the closer; `while`/`until`, `if`,
both `for`s, `case` and event-`wait` store `redirects`, opened by
`redirect::Scope::run` **before** the word list or condition (failure expands
nothing; restore also undoes body `exec`).

- Byte (`keywords::keyword_delta`) and token (`block_tail::is_closer`) boundary
  sets are a pair (`done>f`).
- The closer is the **last** match.
- `done>f>g` opens `f>g` (`POSIX_COMPATIBILITY.md`); not a block-tail bug.
- A glued tail shifts mask and zero-byte quote spans by `kw.len()`
  (`envassign::value_spans` also skips `=`). Compare the whole `RedirectDef`
  with the spaced form and assert span values.
- Stop at `<<` with the token test alone.
- Re-measure on `master` before calling a shape a regression.

Pins: `tests/block_redirect.rs::a_glued_closer_takes_its_redirection`.

## A function-definition body is a block body for the region rule too: claim at the branch, re-attach at the builder (task #305)

`f() { cat <<E; }; f` has regions past the closer, so the definer must claim
them.

- `segment/block/claim.rs::claimed_bodies` serves both block branches (group:
  #315); it never moves cursor arithmetic.
- `parse/function_block.rs` builds the body with `parse/part_text` (append or
  extension), so the stored script re-runs per call. `block_body` trims `;`:
  pin bytes. Trim only when mode is not extension.
- Body lines are blanked, terminator/delimiter words stay tokens, so the closer
  search's **score** (`parse/semi/closing`, #432) ignores them
  (LESSONS: "A brace-shaped here-doc delimiter word is structure").
- Group tail (`parse/group_block.rs`): cut at the newline before the first
  claimed region **with bytes** (empty claims stay uncut, #364). The cut reads
  the whole text's regions; tail here-docs read the reconstructed text (#187).
- `Book::rewind(line_ends)`: a block ending its line floors the resume; with
  trailing commands it keeps its own (#332). Each caller states its own mode.
- A `#` ends the physical line (#333, `segment/line.rs::end_comment`): flush
  with that line's regions. `&` deferral survives only where
  `scan::heredoc::skip` claims nothing (#468).
- Empty body (#302): call `block_body(…, FunctionEmptyBody)`. Only the def is
  judged at definition; nested bodies report at call (pin `def` and
  `def; call`, keep `&` rows asserting no "body is empty"). Check order (closer
  → empty → terminator, #424) is a message contract.
- Grep pins by script shape (`() *{ *}`), not message; `function f { }` hides.
- Record arms a caller cannot reach (#311); measure neighbours.
- Open: `f() { …; }; f | cat` (#182). `<<E {` is reported (#433); trailing
  `} > a` is accepted (#180).

Pins: `segment/tests.rs::a_comment_terminated_line_flushes_its_runs_and_jumps_its_regions`,
`segment/bg/tests.rs::a_line_opening_with_ampersand_defers_the_flush_above_it`,
`scan_multi_line_function_body_claims_no_bodies` and the `scan_*function*` pins,
`parse/group_block/tail/tests.rs::an_eof_starved_operator_is_accepted_with_an_empty_body`,
`tests/heredoc.rs::a_comment_terminated_line_owns_its_body_stream`,
`::a_heredoc_delimiter_word_below_a_line_opening_ampersand_keeps_its_owner_468`,
`::function_body_heredoc_of_an_incomplete_line_stream_is_a_divergence`,
`tests/function_keyword.rs::a_redirection_before_the_opening_brace_is_a_parse_error`,
`safe/fdshell/tests/function_keyword.rs::definer_extra_words_and_trailing_run_are_dropped`,
`tests/block_bodies.rs`.

## A word-list rule lives at **two granularities**: the builder's `List`, and the byte scans' place **plus seed** (task #306)

Nothing scores in a `for` list (`parse/semi/closing::List::Words`, #273), but
byte scans run first (`segment/block/keyword.rs`,
`cond/boundary/block::word_delta`), so put the rule in the place machine.

- The kind is the opener's fact, not `in`'s: `for` in command position →
  sticky `Place::Words`, left only by a separator or `do`.
- Need both the row (nested) and the seed (own list; first run only;
  `segment/block/midrun.rs`, `FOR_LEN`).
- The seed equals the opener's `after` transition (#310): `for` → `Words`,
  `case` → `Data` (nothing scores; chosen by `Closer::Esac`, since `wait` shares
  the length). The `case` token walk starts **at** `in`.
- At `Words` not even braces score; `Pattern` still scores `esac`.
- Name divergence pins `…_until_310` so they flip; `for x in done>f` is word
  data (bash rc 2).
- Mechanics: split before exceeding 90 LoC (`tools/complexity.py`; rows moved
  to `keywords/position/score.rs`). Moving into a child module narrows
  `pub(super)` (`E0365`). In byte pins index the word's first byte: a separator
  index scores the empty word and kills nothing.
- Measured (#488): `for x in <<EOF` is rc 1, bash 2.

Pins: `tests/block_redirect.rs::closer_shaped_words_stay_word_data`,
`tests/cond_blocks.rs::for_list_with_and_is_a_parse_error`,
`tests/group.rs::literal_brace_argument_in_a_block_body`,
`tests/heredoc.rs::a_heredoc_word_in_another_owner_family_keeps_its_reading`.

## A comment-terminated line ends a brace group's body, and no keyword block's

bash runs `{ echo a # c` + `}` but rejects `then # c` + `fi`, so the extra
predecessor lives only in `parse/group_block/comment.rs`. It reads the raw gap
bytes with the shared `boundary`/`ScanState` walk
(LESSONS: "A word-start `#` ends at its newline: the cond scan must land *on* it, not past it").
The #189 separator is emitted only when tokens exist, covering definition
bodies too
(LESSONS: "A comment swallows the newline that ends its line: emit the separator it earned").
Pins: `tests/group.rs::a_comment_line_inside_the_body_terminates_the_group`,
`parse/group_block/comment/tests.rs`,
`tests/block_bodies.rs::the_def_site_needs_a_terminator_before_its_closing_brace`,
`::empty_then_body_is_a_parse_error`, `::empty_do_body_is_a_parse_error`.

## The closer tail's stop is load-bearing: only an ordinary word bails

`parse/block_tail.rs` takes tail operators in source order; any ordinary word
reports (rc 1, bash 2; #405).

- Quoted/escaped first byte, `$( … )`, assignment and in-word `#` are data
  (#336, shared with the group).
- Stops: `bytes::word_break` set (so `done (x)`, `done<<T`), pipe token,
  word-start `#`, and delimiter-line words.
- Here-doc/string arms (`parse/block_tail/heredoc.rs`, #408) follow the byte
  scan's count. Delimiter spans come from
  `scan/heredoc/regions.rs::terminator_spans`; the group cuts instead
  (`group_block::tail::command_tail`, region list
  `cond_bodies::all_regions`, #710).
- The pipe stop has a second reader, `parse/block_tail/pipe.rs` (#490), only
  after a successful parse and only for this family's closers.
- A never-run body never reports.

Pins: `parse/block_tail/tests.rs`, `parse/block_tail/heredoc/tests.rs`,
`parse/block_tail/bg/tests.rs`, `parse/group_block/tail.rs`
(`GroupTrailingWord`), `tests/block_redirect.rs`
(`a_here_doc_or_here_string_on_a_closer_feeds_the_block`,
`the_here_doc_tail_rows_that_keep_their_measured_values`,
`the_pinned_divergences_behind_a_closer`),
`tests/cond_blocks.rs::a_comment_at_a_block_edge_keeps_the_filed_divergences`,
`tests/loops.rs::a_word_after_the_closing_keyword_is_a_parse_error`,
`tests/block_closers.rs::a_closer_shaped_word_directly_behind_a_closer_reports`,
`::a_stray_closer_reports_at_preflight`,
`tests/group.rs::a_head_heredoc_before_a_stage_group_reaches_bash_parity`.

## The closer position splits the `&>` family: its redirect arms land, its pidvar arm reports

At a closer, `&>`/`&>>`/attached/`%var` redirect the compound; `&>&name` and
`&>|&name` are simple-command only and report
`UnexpectedChar { ch: b'&' }` (#409). Bare `&` on a group is background (#188).

All three walkers (`parse/command/collect_tail.rs`, `parse/block_tail.rs`,
`parse/group_block/tail.rs`) call `parse/bg_redirect`. Order against
`parse_redirect` is non-contending, and `block_tail/word.rs::stops()` needs no
`&` carve-out. Pin the pidvar discriminator on both sides, and `extra_to` with
a second def (`done &> f 2> g` and reversed).

Pins: `parse/block_tail/bg.rs` (`parse/block_tail/bg/tests.rs`),
`parse/group_block/tail/tests.rs::the_family_at_the_closer_names_its_extra_to`,
`tests/block_redirect.rs::the_combined_redirect_family_on_a_closer`,
`tests/group.rs::the_combined_redirect_family_on_the_group_closer`,
`tests/redirect.rs`,
`tests/times.rs::times_children_total_time_increases_after_wait`.

## An operator that opens a physical line reports; the join needs a command on the other side

`cond/parts/operators.rs::dangling_operator` (#367, `last_op::walk`) and
`empty_left_side` (#406) report before anything runs (rc 1, bash 2). Right-side
check first (`echo a || &&`). The left rule applies only when
`text.start.column == 1` (`cond.rs`; computed by
`unsafe/sys/src/importedstr/text.rs::subslice`): mid-line texts are tails of
claimed lines (`f() { …; } && …`, heredoc lines). An operator-only text is
declined. Splitting the loop requires re-deriving `cond.rs`'s equivalence list.

Pins: `tests::run::an_operator_opening_a_part_reports_before_anything_runs`,
`cond/tests.rs::an_operator_that_opens_the_text_is_the_report_s`,
`::a_command_behind_the_operator_keeps_the_rule_off`,
`tests/cond_blocks.rs::an_operator_that_opens_a_physical_line_reports`,
`::the_operator_that_opens_a_line_keeps_its_boundaries`,
`::definer_with_cond_operators_around_it_splits_the_list`,
`::midrun_adjacent_shapes_stay_measured_divergences`,
`tests/function_keyword.rs::definition_at_run_start_keeps_the_cond_parts`,
`tests/heredoc.rs::a_heredoc_delimiter_word_below_a_line_opening_ampersand_keeps_its_owner_468`,
`tests/pipeline.rs`, `tests/repl.rs`.

## An optional grammar slot is not the empty one (task #416)

`for name; do` iterates the positional parameters; `for name in; do` iterates
nothing. Carry it as `words_default_to_positional`
(`parse/for_block/types.rs`, read by `for_run.rs::positional_words`), not a
synthesized `"$@"` word. Clone the deque out of the cell
(LESSONS: "Never hold a ForkCell borrow across a recursive call that re-borrows").
`parse/for_block/head.rs` owns the head and answers before other validators;
an empty `newline_list` before `do` is legal (`Term::SemiOrEmpty`, #521).
Keyword-shaped names, including `done`, are names (#522).

Pins: `parse/for_block/tests.rs`
(`a_clause_without_in_has_no_words_and_the_default_flag`,
`a_word_where_the_optional_in_belongs_stays_the_heads_error`,
`the_in_form_still_distinguishes_an_empty_list`,
`a_closer_shaped_name_of_a_for_clause_is_the_name`,
`a_second_do_behind_the_empty_newline_list_is_body_data`,
`an_operator_shaped_name_of_a_wordless_clause_stays_the_name`),
`parse/semi/preceded/tests.rs::semi_or_empty_admits_the_first_slot_behind_the_clause_word`,
`for_run/tests.rs::a_for_clause_without_in_takes_the_positional_parameters`,
`::an_empty_in_list_still_iterates_zero_times`,
`tests/loops.rs::for_clause_without_in_iterates_the_positional_parameters`,
`::the_default_for_list_is_quoted_dollar_at`.

## A clause keyword's optional terminator is the closer rule's predecessor set, gated by the keyword's place (task #711)

`} else` needs both halves: the predecessor set `is_closer_predecessor`
(`safe/fdshell/src/parse/semi/preceded.rs::behind_a_compound`) and the place
gate `!Place::Data`, or `echo a } else echo b` mis-slices.
`parse/semi/closing/walk.rs::walk_until` passes `stop` the place **before** the
token applies. `Term::SemiAmp` only; `} then`/`} do` stay errors.

Pins:
`safe/fdshell/src/parse/semi/preceded/tests.rs::a_clause_keyword_behind_a_compound_closer_is_found_in_clause_position`,
`safe/fdshell/tests/block_closers.rs::a_clause_keyword_behind_a_compound_closer_is_accepted`.

## The subshell pair is one rule at two granularities: the `(` operator token and the byte pair rule

A `(` at a word start (not `((`) is an operator (`parse/token/step.rs`, #750);
inside a word it is data (`f()`, `m=(1)`). Stage subshells: #749.

- Token: `parse/subshell_block/closing.rs`, gated on block depth 0, pattern
  place and definer pair.
- Byte: `segment/subshell/pair.rs` serves `brace/paren.rs`, `cond/boundary.rs`
  and `cond/boundary/gate.rs`. Other bare `(` nest and their `)` is data;
  nesting replaces a word-start test on the closer.
- `((` nests once; its tail `)` repays.
- Operator words cannot contain parens, so no here-doc jump twin.

Pins: `brace/paren/tests.rs`, `segment/subshell/tests.rs`,
`segment/subshell/block.rs`, `parse/token/tests.rs`,
`parse/subshell_block/tests.rs`, `run/subshell/tests.rs`, `tests/subshell.rs`,
`cond/tests.rs`.

## A trailing `&` makes the whole cond list one job: the wrap is the entry's (task #716)

`run_cond_list` runs the parse-error pre-passes in the parent, then
`spawn_list` forks the entry text; the child runs `run_units` all foreground.
Side effects and loop control die with the child; errexit leaves the parent;
a malformed list reports from the child. An unterminated quote swallows `&`.

Pins: `tests/async.rs`
(`and_list_with_trailing_ampersand_is_one_job`,
`an_and_list_background_leaves_the_parent_unset`,
`a_multi_part_conditional_job_leaves_the_parent_cwd`,
`a_multi_part_condition_is_one_job_per_iteration`,
`a_conditional_family_pins_the_measured_divergences`),
`tests/group.rs::a_group_condition_with_a_trailing_ampersand_is_backgrounded`,
`tests/cond_blocks.rs::ampersand_terminated_condition_parses_and_runs`,
`tests/errexit.rs::errexit_gate_covers_a_backgrounded_list`,
`cond/units/tests.rs::the_background_flag_makes_the_whole_list_one_job`,
`run/async_job/tests.rs`.

## A word list's opening keyword is found behind the word slot (task #748)

In `case in in x)`, the first `in` is the word. Take the first `in` at index
≥ 2, falling back to 1 so `case in esac` is an empty word.
`parse/case_block/literal.rs::opening_in` is shared. Pins:
`safe/fdshell/src/parse/case_block/tests.rs::an_in_spelled_match_word_is_the_word_and_the_second_in_opens`,
`safe/fdshell/src/parse/case_block/literal/tests.rs::an_in_spelled_match_word_protects_the_slot_and_the_pattern`,
`safe/fdshell/tests/case.rs`.

## A definer's body opener is the first `{` or non-filler `(` past the definer words — one search, two granularities (task #802)

Byte: `brace/definer_body.rs::span` (via `brace/block.rs::scan_brace_block` /
`brace/paren.rs::scan_paren_block`, tail `brace.rs::span_end`). Token:
`parse/function_block/body_opener.rs::opener`, shared by its three readers.

- Not openers: `((`, and the parameter filler `( )`
  (`keywords/function.rs::filler_paren`), which the pair rule must not count.
- Keep `segment/subshell.rs::at_run` definer-free, or `f()` flushes.
- A paren body stores the whole compound and **forks** per call
  (`parse/function_block/build_def.rs::paren_arm`), unlike a brace body.
- `brace.rs::scan_function_block` claims unclosed; `scan_definer_body` returns
  `None` for mid-run `x && f()`.

Pins: `safe/fdshell/src/brace/definer_body/tests.rs`,
`safe/fdshell/src/parse/function_block/body_opener/tests.rs`,
`safe/fdshell/src/segment/subshell/tests.rs::a_definers_body_paren_opens`,
`safe/fdshell/src/cond/tests.rs::a_paren_body_definer_keeps_one_part`,
`safe/fdshell/src/segment/block/midrun/tests.rs::a_pair_led_midrun_definer_skips_its_body_span`,
`safe/fdshell/tests/function_keyword.rs`,
`safe/fdshell/tests/subshell.rs::a_group_body_keeps_its_inner_definer`.

## A run-start definer's span extends to its statement only behind a cond operator

If a bare `&&`/`||` follows the closer and redirect tail (past blanks or
`\<newline>`), the span comes from `segment/group/span.rs::statement_end` (task
#856), so `f() { echo a; } || echo no` only defines `f`. Ungated, it would
swallow `echo hi` in `f() { :; } echo hi`. See
LESSONS: "Byte-level definer words must be the tokenizer's tokens".
Pins: `brace/statement_end/tests.rs::the_span_extends_over_a_cond_operator_tail`,
`segment/tests.rs::the_definer_span_claims_its_redirect_tail`,
`tests/cond_blocks.rs::definer_with_cond_operators_around_it_splits_the_list`,
`::a_paren_body_definer_mirrors_the_brace_form_at_a_pipe_or`.
