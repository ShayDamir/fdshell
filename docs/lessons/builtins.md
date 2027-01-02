# Builtins

## Always show the caret, even at position 0

Do not suppress the caret at column 0.

## A trailing `|` is a hard parse error, not a REPL continuation — the pipeline parser cannot span a newline

Continue only for operators the parser re-joins across newlines (`&&`/`||`,
`repl/complete::top_level_op`); `&` is complete input. The dangling-operator
report (#367) runs before the list, uses the one join walk
(`scan/last_op.rs`, #492), covers one scan pass, and never fires in an unrun
body. Pins: `cond_blocks.rs`, `block_bodies.rs`,
`midrun_adjacent_shapes_stay_measured_divergences`.

## glibc `%a` normalizes through long double; an f64-based renderer cannot reproduce the trailing hex digits

Digits diverge from the 16th; do not chase bash. Pins:
`hex_float_full_significand_is_fifteen_digits`,
`hex_float_precision_above_15_zero_extends`.

## bash `strtol`/`strtod` print the parsed prefix on trailing junk, not 0

`42x` prints 42 (rc 1); only nothing-parsed prints 0, floats too. Pins:
`integer_stops_at_the_first_invalid_byte`,
`float_trailing_garbage_is_an_error`.

## The base-0 accumulation cap is observable on the negative side: name it from data, do not spell it `+ 1`

One `MAGNITUDE_CAP` const from the type's bound (`shortcstr/int.rs`,
`int/uint.rs`), shared by loop and `clamp`. Pin the **variant** on both signs.

Pins: `base0_int_overflow_at_min_magnitude_plus_a_digit`,
`base0_uint_overflow_at_max_magnitude_plus_a_digit`,
`base0_int_overflow_at_max_prefix`, `base0_uint_overflow_at_max_prefix`.

## Two near-duplicate read loops diverge silently: one lost its `eof` flag

Share one accumulator (`read/line.rs::Line`, `fd_read.rs`). The shared loop
takes the failed-syscall policy as a parameter (handlers lack `SA_RESTART`):
capture read, `read` and `read -t` resume (keeping bytes / remaining time);
`source`, `$_` handoff and `wait` report.

Pins: `a_signal_during_the_capture_read_keeps_the_bytes`,
`a_signal_during_a_blocking_read_restarts_it`,
`a_signal_during_the_read_poll_restarts_it`,
`run_source_directory_fails_on_read`, `read_to_end_over_limit_fails`,
`send_recv_roundtrip`,
`a_signal_during_the_blocking_poll_reports_its_own_chain`.

## A child-to-parent handoff read caps in the `fd_read` sink, before the append

Each sink checks the cap **before** appending and answers `Decision::Report`
(`last_arg.rs::MAX_REPORT_BYTES`, `state/report/socket.rs`). Pins:
`a_report_well_over_the_cap_is_refused_not_stored` (`last_arg/tests.rs`,
`state/report/socket/tests.rs`) and the boundary rows.

## Verify the syntax against fdshell itself before pinning a bash-verified expectation

Do not pin around a missing arm. Colon and bare operators are one arm plus a
width and a null-is-unset bit (#628). Pins: `safe/fdshell/tests/colon.rs`,
`local.rs`, `quotes.rs`.

## A catch-all short-flag parser must be the last arm of the builtin that owns it

Claim `-F` and `--stdout-capture-limit` before the cluster walk
(`set_scan/word.rs::own_form`, word 0 only). Pins:
`intercept/tests.rs::try_intercept_set_cluster_keeps_the_flag_shaped_arms_first`,
`set_scan/tests.rs::first_word_forms_are_claimed_only_at_word_zero`,
`tests/set_cmd.rs::set_dash_f_lists_fd_variables`.

## A slice-range `get` is `Some(empty)` at the length, so write the length guard as a filter

`bytes.get(1..).filter(|f| !f.is_empty())` has no dead `None` arm. Pins:
`set_short/tests.rs::signless_empty_and_lone_sign_words_carry_no_flag`,
`intercept/tests.rs::try_intercept_set_handles_every_form`.

## Apply cluster flags one by one: a mask sum is the disjoint-`|` trap, and `+` is a bug

`+` carries (`set -ee` would set nounset); `|` leaves equivalent mutants. Keep a
`Vec` and apply each (`set_short.rs::apply_bit`). Pins:
`set_short/tests.rs::duplicate_flag_bytes_stay_repeated`,
`tests/set_opts.rs::cluster_duplicate_flag_is_idempotent`.

## The shell must not consume bytes a builtin owns: `%%` is printf's, not the shell's

`%%` stays two literal bytes (`substitute/percent.rs`).

- The non-name `%` arm consumes one byte, keeping the mask 1:1.
- It fires only unquoted (`substitute/arg/arms.rs`); the word-level gate
  (`surface.rs::has_trigger`) never reads the mask.
- It records expansion bytes only when it substituted (#252), so unbound
  `%name` never splits.
- Behavior pinned only by an undocumented unit test is a bug to fix.

Pins: `substitute/tests.rs::percent_double_percent_keeps_the_quote_mask`,
`percent_double_percent_stays_literal`,
`percent_escaped_percent_with_bound_fd_is_literal`,
`unbound_percent_fd_marks_no_expansion`,
`percent_arm_records_only_a_substitution_in_a_mixed_word`,
`tests/quotes.rs::percent_bytes_are_data_in_a_span`,
`tests/printf.rs::printf_double_percent_with_bound_fd_name`,
`tests/wordsplit.rs` (`unbound_percent_word_with_ifs_byte_stays_whole`,
`unbound_percent_name_with_ifs_byte_stays_whole`,
`double_percent_word_with_ifs_byte_stays_whole`).

## POSIX `umask` mandates no output for a mode operand: bash's `-p` prints only for the no-operand report, and fdshell follows bash's `-S`

- `-p` may repeat, applies to the no-operand report only; after an operand it is
  a second operand, which is rejected. `0o` is an extension.
- Symbolic modes apply to the complement of the live mask (#554); copy specs and
  `X` read the **initial** bits; `s`/`t` do nothing; an operator is required.
- `-S` prints even with a mode (documented). Lone `--` ends options; lone `-` is
  an operand.

Pins: `parse/umask_mode/symbolic/tests.rs`, `safe/fdshell/tests/umask.rs`,
`quotes.rs::a_quoted_umask_applies_the_mask`.

## The `builtin`/`command` prefix is a lookup-layer rule: it reaches name lookups, not parse-level keywords (task #473)

Prefixes reach the builtin, `is_builtin` and intercept tables
(`parse/command.rs`). Parse-only words (`umask`, `unset`, `break`, `continue`,
`return`) fail rc 1: a builtin form would change their semantics. `wait`,
`local`, `times`, `export_fd`, `let`, `shift`, `become`, `exec`, `colon` accept
the prefix; state-bound intercepts report `prefix is not supported`.

Pins: `safe/fdshell/tests/command.rs`
(`prefix_reaches_name_lookups_not_parse_keywords`,
`a_prefix_row_loses_the_state_change`, `a_prefix_row_raises_no_loop_control`,
`command_prefix_rejected_on_intercepts`),
`quotes.rs::the_five_names_have_no_builtins_pinned`,
`set_opts.rs::cluster_error_reports_before_the_builtin_keyword_check`,
`timeout.rs::builtin_prefix_on_timeout_prints_the_message_twice`,
`pipeline.rs`.

## The two escape decoders have different grammars, and the record keeps the boundary (task #616)

Prompt octal needs exactly three digits; printf takes one to three. Do not
unify. `\[`/`\]` toggle; stray ones are data bytes, so keep run boundaries.
Marker bytes are drawer policy (`Markers`): `PS1`/`PS2` emit them, `PS4` does
not (#621).

Pins (`safe/fdshell/src/repl/prompt/`): `decode/tests.rs`
(`octal_needs_exactly_three_digits`,
`three_octal_digits_are_consumed_and_the_rest_stays_literal`,
`a_close_marker_that_closes_nothing_is_data`,
`an_open_marker_inside_a_region_is_data`,
`the_dropped_policy_draws_nothing_for_a_marker_escape`),
`decode/markers/tests.rs`,
`tests.rs::ps4_a_stray_marker_emits_nothing_while_an_octal_byte_stays`.

## printf's `\x` digit cap and its rc-0 diagnostic are bash's, not ISO C's (task #602)

`\x` takes one or two hex digits (lowercase only). With none, report once per
occurrence, keep the bytes literal and stay rc 0 (not the numeric failure path).
Shared by the format and `%b`, never `%s`.

Pins: `child/printf/tests.rs` (`hex_escape_in_format`,
`hex_escape_stops_at_two_digits`, `hex_escape_in_argument`,
`uppercase_hex_escape_is_literal`, `percent_s_does_not_expand_hex`,
`hex_escape_counts_into_precision`, `hex_escape_without_digit_reports`),
`tests/printf.rs` (`printf_hex_escape_in_format`,
`printf_hex_escape_takes_two_digits_at_most`, `printf_b_expands_hex_escapes`,
`printf_uppercase_hex_escape_stays_literal`,
`printf_percent_s_leaves_the_hex_escape_literal`,
`printf_hex_escape_without_a_digit_reports_and_continues`).

## Builtin numeric arguments name a bash grammar; Rust's `FromStr` is a fourth, wrong one (task #600)

bash uses `legal_number`, a strict digit run (`ulimit`) and fractional seconds
(`read -t`). Name the grammar at each site (`src/parse/numarg.rs`); range rules
stay local.

## The last `read` variable gets the tail of the trimmed line, not a rejoin (task #604)

Trim IFS whitespace at line edges only; the last variable keeps separators. CR
is content. Empty `IFS` splits and trims nothing.

Pins: `intercept/read/tests.rs` (`test_split_fields_last_keeps_separator_tabs`,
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
`test_split_fields_run_before_last_field_is_consumed`), `tests/read.rs`
(`last_variable_keeps_the_separator_text`,
`edges_are_trimmed_internal_separators_stay`,
`trim_applies_to_the_capped_text`, `newline_edges_trimmed_on_an_eof_read`).

## `read -p` gates on `isatty` of the fd it reads from, not on stdin (task #607)

Resolve the source first (a missing fd var reports, no prompt). The operand is
an ordinary expanded word, expanded even if nothing is drawn; its first field is
the prompt, the rest are names.

Pins: `intercept/read/tests.rs` (`run_read_prompt_stays_silent_on_a_pipe`,
`run_read_prompt_is_drawn_on_a_tty_fd_var`,
`run_read_reports_a_missing_fd_var_before_writing_the_prompt`,
`source_is_tty_a_clone_less_fd_var_is_not_a_terminal`,
`source_is_tty_a_fd_var_clone_on_a_pty_is_a_terminal`,
`run_read_draws_the_expanded_operand`,
`run_read_draws_the_first_field_of_a_split_operand`,
`run_read_expands_a_quoted_operand_and_keeps_its_glob_char`,
`run_read_reports_an_unbound_operand_and_runs_nothing`), `tests/read.rs`
(`prompt_stays_silent_when_stdin_is_a_pipe`,
`prompt_stays_silent_when_stdin_is_a_regular_file`,
`prompt_is_drawn_when_stdin_is_a_tty`,
`prompt_stays_silent_on_a_tty_when_the_u_fd_is_a_regular_file`,
`prompt_stays_silent_on_a_tty_when_the_u_fd_is_a_here_string`,
`prompt_is_drawn_on_a_tty_when_the_u_fd_is_the_tty`,
`the_operand_word_expands_on_a_tty`, `the_operand_slot_takes_the_first_field`,
`the_operand_expands_even_when_nothing_is_drawn`,
`a_nounset_operand_is_reported_and_runs_nothing`).

## A chunked reader that can stop mid-chunk needs a putback buffer, keyed by source identity (task #609)

Drain the buffer before any syscall; put back the unconsumed tail; `-t` must not
gate buffered bytes. Key by fd as spelled (stdin `0`) or fd-var name, and
validate `(dev, ino)`, dropping on mismatch. `exec <` drops; a scope's temporary
`dup2` parks and restores the entry (#783; `redirect/scope.rs`,
`state/read_pending.rs`). Reopening the same path keeps the tail (unpinned
divergence).

Pins: `state/read_pending/tests.rs`, `redirect/scope/tests.rs`
(`a_scope_parks_its_target_fds_buffer_and_returns_it`,
`a_scope_over_an_unbuffered_target_parks_nothing`,
`a_failed_open_leaves_the_buffer_unparked`,
`two_nested_scopes_on_one_fd_return_the_entry_once`),
`intercept/read/tests.rs` (`two_reads_on_one_pipe_answer_the_buffered_tail`,
`a_capped_read_leaves_the_rest_of_the_chunk_for_the_next_one`,
`a_delimited_read_leaves_the_rest_of_the_chunk_for_the_next_one`,
`two_reads_through_an_fd_var_answer_the_buffered_tail`,
`buffered_data_answers_before_the_timeout_poll`,
`a_reassigned_source_loses_a_stale_buffer`,
`stdin_two_reads_share_the_buffer_and_the_third_reports_eof`), `tests/read.rs`
(`three_reads_from_one_file_get_the_three_lines`,
`a_capped_read_leaves_the_rest_of_the_line_for_the_next_one`,
`a_delimited_read_leaves_the_rest_of_the_line_for_the_next_one`,
`two_reads_on_one_u_fd_get_the_two_lines`,
`while_read_iterates_every_line_of_the_source`,
`a_reassigned_stdin_loses_the_stale_buffer`,
`a_redirected_read_leaves_the_parsers_tail_to_the_session`,
`a_file_read_leaves_the_parsers_tail_to_the_session`,
`a_capped_here_string_read_replaces_its_tail_at_restore`,
`a_multi_line_file_read_leaves_the_parsers_tail_to_the_session`,
`a_heredoc_read_leaves_the_parsers_tail_to_the_session`,
`a_u_zero_read_leaves_the_parsers_tail_to_the_session`,
`two_redirected_reads_leave_the_parsers_tail_to_the_session`).

## A nameless `read` fills REPLY with the raw line (task #610)

No trim or split, unlike an explicit `REPLY`. EOF assigns; timeout does not. The
kind split lives in `run_read`.

Pins: `intercept/read/tests.rs`
(`run_read_no_targets_assigns_the_raw_line_to_reply`,
`run_read_no_targets_at_eof_assigns_empty_reply`,
`run_read_no_targets_timeout_leaves_reply_untouched`,
`run_read_empty_data_eof`), `tests/read.rs`
(`no_names_assign_reply_the_raw_line`, `no_names_at_eof_clears_reply`,
`an_explicit_reply_name_is_trimmed_like_any_target`,
`reply_stays_out_of_the_child_environment`).

## `read` merges an IFS whitespace run with a delimiter it touches (task #158)

A whitespace run plus one adjacent delimiter is one boundary; other delimiters
keep empty fields; no trailing empty field. Expansion splitting (`split_word`)
does not merge; a cross-check pin ties the shared shapes.

Pins: `intercept/read/tests.rs`
(`test_split_fields_colon_ifs_zero_length_field_kept`,
`test_split_fields_leading_delimiter_yields_leading_empty_field`,
`test_split_fields_no_trailing_empty_field`,
`test_split_fields_mixed_ifs_run_delimiter_run_merges`,
`test_split_fields_mixed_ifs_two_delimiters_keep_the_empty_field`,
`test_split_fields_empty_ifs_keeps_the_whole_untrimmed_line`,
`test_split_fields_default_ifs_newline_splits_multi_target`,
`test_split_fields_matches_split_word_on_pure_delimiter_ifs`), `tests/read.rs`
(`colon_ifs_splits_the_line_for_three_targets`,
`colon_ifs_keeps_the_zero_length_field`,
`empty_ifs_keeps_the_untrimmed_line_for_the_first_target`,
`internal_newline_splits_under_the_default_ifs`).

## The shared lookup chain takes its arm set as data; each surface keeps its own wording, status rule and divergences (task #692)

One chain (`child/type_cmd/lookup.rs`); `type` passes alias, function, keyword,
table, fd var, `PATH`; `command -v/-V` passes function, keyword, table, `PATH`.
It returns class and payload and never prints. No render arm for dropped
classes. Status 0 if any name is found.

Pins: `lookup/tests.rs` (`the_command_set_excludes_the_alias_and_variable_arms`,
`the_command_set_answers_its_own_arms`, `an_arm_set_orders_what_it_includes`,
`the_full_set_answers_every_arm_in_order`), `command_cmd/tests.rs`
(`the_option_words_answer_the_name_lookups`,
`the_status_rule_is_any_found_zero_none_one`,
`the_no_option_form_runs_the_name_through_the_table`,
`an_option_in_any_later_position_is_a_name`), `tests/command.rs`
(`command_v_option_is_silent_on_not_found`,
`command_v_option_status_is_any_found_zero_none_one`,
`command_v_option_prints_verbose_lines`,
`the_option_word_is_judged_on_the_word_text`,
`command_v_option_does_not_answer_aliases`), `type_cmd/tests.rs`.

## The option-word grammar is said once; the spec is data and each surface keeps its meanings, status and wording (task #694)

`optparse.rs`: clusters, `--` consumed, lone `-` is data, first non-option ends.
Spec is data; `Rejected { letter }` is returned, never printed. `unset`'s
detector stays infallible and carries the `Outcome` (a parse error would stop
the script). Optstrings with values (`read`) keep their own loop on
`word_class`; messages come from `rejected_message` and
`missing_operand_message`.

`--help` is answered only at a word start (`Outcome::Help`, #779); own walkers
use `help_scan.rs::at_word_start`/`_signed` (`set` keeps `--help` after `-o`);
bodies are bash verbatim at rc 2; `local` bypasses its gate only for a first-word
`--help` (#875).

Pins: `optparse/tests.rs` (`word_class_names_the_three_sides`,
`the_grammar_reads_the_leading_option_words`,
`a_cluster_is_read_letter_by_letter`, `the_letter_set_belongs_to_the_surface`,
`the_terminator_is_consumed_and_the_lone_dash_is_not`,
`options_stop_at_the_first_operand`,
`the_empty_list_has_no_letters_and_no_operands`,
`the_two_layers_hand_in_their_own_lists`, `the_message_is_bashs_pair`,
`the_missing_operand_message_shares_the_pair`), `command_cmd/tests.rs`
(`the_grammar_reads_clusters_the_terminator_and_the_unknown_letter`,
`the_invalid_option_pair_reaches_the_redirected_stderr`), `type_cmd/tests.rs`
(`the_grammar_decides_the_status_on_both_answers`,
`an_unknown_letter_is_bashs_status_two`), `tests/command.rs`
(`an_option_cluster_is_read_letter_by_letter`,
`the_terminator_ends_the_options`,
`an_invalid_option_is_bashs_pair_and_the_script_continues`),
`tests/type_cmd.rs` (`t_option_prints_bashs_one_word_per_class`,
`a_option_answers_every_arm_of_the_set`,
`clusters_the_terminator_and_the_spelling_layer`,
`the_letters_beyond_t_and_a_are_recognized`),
`detect_keyword/unset/tests.rs`
(`the_option_words_are_scanned_before_the_targets`,
`a_rejected_letter_leaves_the_operand_list_empty`), `tests/unset.rs`
(`each_option_letter_reaches_its_own_namespace`,
`the_function_and_variable_options_together_are_a_conflict`,
`the_option_scan_stops_at_the_first_operand`,
`a_quoted_option_word_is_the_option`), `help_scan/tests.rs`, `tests/help875.rs`
(`help_bodies_are_bashs_verbatim_at_rc_2`,
`help_after_an_accepted_option_word`,
`local_help_bypasses_the_gate_only_as_first_word`),
`test_parse_flags_glued_values`, `tests/read.rs::glued_short_options_are_parsed`.

## A stat surface carries both halves of every timestamp a primary orders (task #689)

Carry `atime`/`mtime` with nsec (`unsafe/sys/src/stat.rs::FileStat`); compare
the pairs strictly (`child/test/filetest.rs::stat_test`). Relatime makes fresh
atime relations host facts.

Pins: `child/test/tests.rs` (`modified_since_read_primaries`,
`modified_since_read_on_paths_and_fd_vars`),
`tests/test.rs::modified_since_read_primary_matches_bash`,
`unsafe/sys/tests/utimensat.rs::stat_reports_both_halves_of_the_mtime`.

## `set` walks the whole word list: the operands are the words behind the option words (task #249)

- `--` is skipped; bare `set --` clears. Lone `-` clears xtrace/verbose and ends
  options; lone `+` continues. The first signless word starts the operands.
- `o` consumes the next non-empty, non-sign word, else lists and continues.
- Validate all words before applying; the parse is pure. Expand operands before
  applying flags; `$_` is the last expanded word (probe with `printf`, not
  `echo`).

Pins: `tests/set_opts.rs`
(`operands_after_flags_rebind_the_positional_parameters`,
`bare_words_are_operands`, `multi_word_flag_lists_apply_every_word`,
`dash_o_works_inside_a_cluster`, `lone_sign_forms_are_accepted`),
`intercept/set_scan/tests.rs` (`dashdash_ends_option_parsing`,
`lone_dash_clears_xtrace_and_verbose`, `lone_plus_changes_nothing`,
`signless_word_is_the_first_operand`, `o_consumes_the_next_word_as_a_name`,
`o_consumes_one_word_per_byte`,
`first_word_forms_are_claimed_only_at_word_zero`,
`unknown_byte_aborts_the_whole_walk`),
`set_short/tests.rs::the_o_byte_is_a_name_item`,
`intercept/tests.rs::try_intercept_set_handles_every_form`,
`tests/last_arg.rs::set_operand_forms_update_last_arg_expanded`,
`tests/xtrace.rs::set_dash_x_traces_commands_on_stderr`.

## The letters' meanings are the surfaces'; the exclusive pair is a flag machine and the arm set is data (task #704)

`type`: `t`/`p`/`P` overwrite (last wins; `t` clears only `PATH_ONLY`), `a`/`f`
add (`type_cmd/mode.rs`). `-f` drops only functions; `-p` misses silently; `-P`
is `[Arm::Path]`. Rendering is in `type_cmd/render.rs`. `command -p` searches
`confstr(_CS_PATH)` (`unsafe/sys/src/env.rs::cs_path`,
`exec/search/stdpath.rs`, `command_cmd/stdpath.rs`), miss rc 127, and does not
fill the hash table (divergence).

## An arity guard is a word-consuming parser too: count the data words, not the tokens (task #708)

Count `parse::statement_redirect` data words for `break`/`continue`/`return`;
run inside the redirect scope (`run_dispatch/loop_ctl.rs`). No `<<` arm; `&>`
pidvar stays data; abort scope comes from `run/failing/special.rs::SPECIAL`.

Pins: `parse/detect_keyword/tests.rs`
(`a_control_statement_carries_its_operand_and_its_redirect`,
`every_redirect_arm_is_taken_by_the_control_statements`,
`the_control_statements_keep_the_owners_mask_gate`), `parse/tests.rs`
(`a_break_statement_carries_its_count_and_its_redirect`,
`a_continue_statement_carries_its_count_and_its_redirect`,
`a_return_statement_carries_its_status_and_its_redirect`),
`tests/redirect_scope.rs`.

## A write_all that breaks on 0 reports success with data dropped

A 0-write is `ZeroWrite`. One loop (`unsafe/sys/src/write_all.rs::write_all_with`)
also retries `EINTR`. Pins: `write_all/tests.rs`
(`zero_write_on_non_empty_is_error`, `eintr_retries_then_full_write`),
`unsafe/sys/tests/syscall_error.rs::display_zero_write`.

## A `select` menu shows once, not per iteration — and the `rows == 1` swap is load-bearing (task #870)

Reprint only first and after a body leaves `REPLY` empty. Layout follows bash
(`rows == 1` swaps to one per line); re-read `COLUMNS`/`PS3` each print. Compare
stderr bytes. `for`/`select` share `parse/name_slot.rs`.

Pins: `run/select_run/menu/layout/tests.rs::layout_follows_bashs_column_rule`,
`tests/select.rs` (`valid_choice_runs_the_body_and_the_menu_shows_once`,
`body_clearing_reply_redisplays_the_menu`, `menu_columns_at_columns_40`),
`parse/select_block/tests.rs` (`a_semicolon_slot_parses_like_for`,
`a_percent_fd_name_is_rejected`).
