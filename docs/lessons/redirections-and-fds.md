# Redirections and fds

## An fd pins the inode; a path does not

Never validate a name and re-read it after an untrusted program. `fc` re-opens
the edit file (editors rename), `fstat`s that fd, requires the create fd's
`(dev, ino)` or a regular file owned by the euid, reads from it, and uses
`O_NOFOLLOW` (`intercept/fc_cmd/edit/validate.rs`). Same-user replacement
passes (documented). Refusing a symlink diverges from bash. Pin:
`tests/history.rs::fc_symlink_swap_refuses_and_runs_nothing`.

## The redirect target is a substitution surface: expand to fields, glob at the target's own base

`redirect/open/target.rs::resolve` → `target/expand.rs`: `word_fields`, strict
ban, glob, `one_name`.

1. Gate on bytes (`substitute/surface.rs::has_trigger`), never the mask.
2. Exactly one field, else `ambiguous redirect`, creating nothing; report the
   word as written.
3. Glob at the `%CWD` base; share `glob::no_match` per field (#369;
   `redirect/open/target/glob.rs`, `OpenRedirectError::GlobNoMatch`).
4. The strict absolute-path ban runs on the **expanded** field.
5. `%` is file-name data, not a trigger (`%name` with another trigger: #371).
   `>&` operand words expand too (#370, #461).
6. The here-doc delimiter is **not** a surface
   (`bytes::fold::fold_quotes` only).
7. Open where the command runs (stage child for pipelines); hold no `ForkCell`
   borrow.
8. A failed redirect fails only the command (#179); special builtins and `exec`
   abort.
9. Use `mask::quoted_at` for one byte, not a 2-byte range
   (`parse/redirect/attached.rs`).
10. The parent's message must not name a cause only the child saw.

Pins: `attached::tests::quoted_dup_ampersand_falls_through_to_the_path`,
`redirect::tests::quoted_continuation_byte_makes_the_operand_a_path`,
`quoted_dup_ampersand_after_a_multi_digit_io_number_is_a_path`,
`tests/cmd_subst.rs::word0_pipeline_stages_and_set_e`.

## A redirect source resolves against the fd state the earlier redirections left

`redirect/resolve/table.rs` holds built entries plus a `seed`: entry for `from`
→ `try_clone_above(min_fd)` (shares offset); `Close` → `FdNotOpen`; none → the
process fd. The seed is the stage's pipe ends (`pipeline/child.rs`). Look up
**latest first** (pin `cmd > a > b 2>&1`).

`/dev/fd/N` and `/proc/self/fd/N` are paths, opened at resolve time
(`resolve/fd_path.rs`, `open/target/fd_path.rs`) as a **fresh** description;
canonical digits only, judged on the expanded name (#479). The pre-open pass
keeps the noclobber gate and opens nothing for them (#482).

Pins: `tests/redirect.rs` (`stderr_dup_after_a_write_redirect_lands_on_the_file`,
`stderr_dup_before_a_write_redirect_keeps_the_shell_fd`,
`stderr_dup_after_duplicate_write_redirects_lands_on_the_last_file`,
`dup_from_a_fd_the_command_closed_fails`,
`stderr_dup_after_a_write_redirect_in_a_pipeline_stage`,
`exec_and_group_scopes_apply_in_written_order`,
`dev_fd_target_is_a_fresh_open_of_the_file_that_fd_points_at`,
`dev_fd_read_target_starts_at_byte_zero`,
`dev_fd_target_is_canonical_digits_only`,
`dev_fd_target_in_a_pipeline_stage_lands_on_the_pipe`,
`dev_fd_target_expands_to_the_magic_form`,
`dev_fd_target_names_an_fd_an_earlier_def_opens`,
`dev_fd_target_names_an_fd_a_here_string_def_opened`,
`set_c_on_an_expanded_magic_target_loses_the_refusal_to_the_pipe`,
`forked_command_writes_its_error_into_the_file_of_a_write_redirect`),
`redirect/resolve/tests.rs`
(`dup_after_a_path_def_shares_the_preceding_def_s_description`,
`dup_shares_the_last_def_s_description_when_two_defs_target_one_fd`,
`dup_after_a_close_def_reports_the_fd_as_not_open`,
`dup_clone_of_a_process_fd_sits_above_every_target`,
`dup_from_a_seed_entry_shares_the_seed_s_description`,
`seed_entries_are_older_than_every_def`,
`dev_fd_target_is_a_fresh_open_of_the_named_fd_s_file`,
`a_magic_def_opens_through_the_fd_an_earlier_def_left`,
`dev_fd_target_after_a_close_def_fails_the_open`),
`open/target/tests.rs::dev_fd_word_is_recognized_only_in_the_exact_form`,
`open/tests.rs::an_expanded_magic_word_flags_the_entry_and_opens_nothing`,
`redirect/scope/tests.rs::interleaved_scope_restores_both_fds_after_a_dup`,
`tests/redirect_scope.rs` (`function_write_and_dup_redirect_lands_on_the_file`,
`cd_write_and_dup_redirect_lands_and_the_cd_persists`,
`the_scope_restores_both_fds_after_a_write_and_dup`),
`herestring::prefixed_here_string_sibling_dup_sees_the_descriptor`.

## The redirect scope restores in reverse apply order, on every exit path

`Scope::restore` iterates in reverse, on success (`?`) and error (`let _ =`).
Closing an unowned fd (`EBADF`) is silent in both apply and restore; other close
errnos report. Saved copies sit at fd ≥ 10 (#184); a body closing one fails the
restore (`redirection failed`).

Pins: `last_wins_within_one_scope`,
`reverse_restore_leaves_the_shell_fd_on_its_original_target`,
`post_restore_write_lands_on_the_restored_target`,
`redirect/tests.rs::close_of_a_never_opened_fd_is_silent`,
`close_of_an_open_fd_actually_closes_it`, `tests/redirect_scope.rs`
(`closing_a_never_opened_fd_is_silent`,
`a_body_that_closes_a_never_opened_fd_is_silent`,
`a_close_of_an_opened_fd_lands_and_the_next_command_reports`,
`body_that_closes_the_saved_copy_above_the_floor_fails_the_restore`),
`tests/block_redirect.rs::a_tail_that_closes_a_never_opened_fd_is_silent`,
`tests/fddup.rs::close_redirect_closes_fd_in_shell`,
`run/parent/tests.rs::body_that_closes_the_saved_copy_fails_the_command`,
`redirect/scope/tests.rs::restore_of_a_lost_saved_copy_is_a_redirect_error`.

## `exec`/`become` must opt out of the redirect scope restore

`run/parent.rs` gates on `is_in_process`; keep it in sync with dispatch
(`quit` and `.` too). Pin:
`intercept/tests.rs::intercepted_commands_are_in_process_except_the_replacers`.

## Model a redirect bypass as a `RedirectDirection` variant, not a flag on the def

`>|` is `Clobber`, so the `Write`-only noclobber gate cannot fire and no shell
state is mutated. Pin: `shopt.rs::clobber_bypasses_noclobber_on_an_existing_file`.

## A shared parser must gate the flag only one builtin honors — a flag that parses and does nothing is a usage error

Pass a capability (`netaddr::parse_net_args`, `allows_backlog`), reject before
consuming, with a `Suggestion`. Use neutral names (`--addr`). Suggestion text is
pinned in `tests/sockets.rs`.

## An io-number prefix is a raw-byte rule, so both count levels must read the same helper (task #276)

Byte layer `scan::heredoc::io::io_prefix`, token layer `span_operator` on the
raw span (quoted digits differ in token text). `word_start` excludes `|`; the
`|` arm is `ops/pipe.rs::precedes_pipe` (#345); do not merge. `parse_fd` /
`io_fd` is the one fd rule. Here-strings use `digit_run` and `string_span`; the
byte scan ignores `<<<` (`is_chevron`), or body regions claim them.

Pins: `operator_count_io_number_forms_agree`,
`io_number_prefixed_operators_carry_their_fd`,
`io_prefix_never_reads_a_here_string`, `span_operator_is_none_for_word_data`,
`string_span_reports_the_chevron_and_prefix`,
`string_span_is_none_for_word_data`, `io_fd_is_the_redirect_fd_rule`,
`prefixed_here_string_shapes_that_are_not_digits_are_word_data`.

## A heredoc source must be allocated above every export target, the target included (task #276)

Every source (path, dup, var, memfd) is cloned above
`RedirectDef::max_target + 1`, else `dup2` is a no-op and `Drop` closes the
target. Saves likewise use `try_dup_above(max(max_target + 1, 10))`. A closed
target saves as `None`.

Pins: `numbered_here_doc_source_sits_above_the_export_targets`,
`redirect/scope/tests.rs::saved_copy_above_the_floor_survives_a_lower_target_dup2`,
`saved_copy_survives_a_later_dup2`, `saved_copy_lands_above_the_shell_fd_floor`.

## The `&>` family is one operator, so one open, so one description shared by fd 1 and fd 2 (task #251)

Key sharing on the operator, never the path (`> f 2> f` is two opens).
`RedirectDef::combined`: `export_to` 1, `extra_to` 2 (in `max_target`), fd 2 a
clone applied right after fd 1 in written order (#337). Never sort defs.

Pins: `redirect/resolve/tests.rs::two_path_defs_keep_two_independent_opens`,
`combined_def`, `combined_def_opens_the_path_once`,
`combined_path_def_resolves_to_a_pair_from_one_open`,
`combined_def_shares_one_description_between_fd1_and_fd2`,
`combined_def_target_folds_into_the_source_minimum`, `tests/redirect.rs`
(`separate_write_and_stderr_redirects_keep_two_opens`,
`noclobber_creates_fresh_combined_target`,
`combined_redirect_shares_one_file_description`,
`exec_combined_redirect_shares_one_file_description`,
`combined_redirect_noclobber_blocks_existing_file`,
`combined_redirect_noclobber_creates_fresh_file`,
`combined_redirect_after_close_stderr_reopens_stderr`,
`combined_append_after_close_stderr_reopens_stderr`,
`combined_redirect_after_dup_stderr_to_stdout_reopens_both`).

## A statement of redirections **is** a command: gate on the loop's own predicates plus the here-doc-operator arm (task #303)

- **Gate** (`parse/command/redirect_first.rs::leads`): the collection loop's
  predicates plus `is_operator`; tail in `collect_tail.rs` (`word0_slot`).
  It runs in-process (`run/cmd.rs`, `child/run.rs`), status 0.
- Guard on `command_quoted == false`, or `"" >f` returns 0.
- `VAR=x >f` keeps the variable but drops new exports
  (`run_env::drop_new_exports`, after the scope).
- Vanished word 0 (#426) takes the same arm; status is the last substitution's
  (`word0_vanished`, `last_substitution`; reset per command **and** per
  statement). The reap sets `$?` (#533). `$_` is cleared. Async stays a job.
- Inherited divergences stay pinned (`>>&x`, `>f <nofile`).
- Word-consuming statement parsers (`unset`, `umask`, assignments) consult
  `parse/statement_redirect.rs` before taking a word; no here-doc arm. An open
  word-0 slot takes assignments into the prefix.
- Array assignment applies, **then** opens (#612; `run/cmd/gate.rs`); in-region
  `>` is `ArrayLiteralRedirect` (#778). `%` forms open first (#709). Blocks open
  first.
- Update every pin and doc naming the old rule.

Pins: `parse/command/redirect_first/tests.rs`
(`the_gate_fires_on_a_heredoc_word_zero`,
`a_bare_operator_without_operand_keeps_the_parse_error`), `tests/redirect.rs`
(`a_heredoc_only_statement_is_a_redirect_only_statement`,
`a_prefix_on_a_redirect_only_statement_stays_shell_local`,
`a_word_that_expands_to_no_word_is_the_omitted_command_name`,
`failing_open_fails_the_command_and_continues`,
`fd_assign_forms_apply_their_redirections_and_restore`), `tests/heredoc.rs`
(`a_heredoc_word_in_another_owner_family_keeps_its_reading`,
`an_ampersand_operand_follows_the_loops_own_vocabulary`),
`tests/herestring.rs::prefixed_here_string_at_a_run_start_is_a_redirection_only_command`,
`tests/cmd_subst.rs` (`a_command_substitution_updates_the_exit_status`,
`the_omitted_command_name_reports_the_last_substitution_status`,
`word0_empty_expansion_consumes_the_next_field`,
`empty_dollar_at_alone_in_word_zero_omits_the_command_name`,
`word0_deep_nesting_is_bounded`), `command_word/tests.rs::only_a_vanished_word_marks_the_name_omitted`,
`state/tests.rs::the_word_scratch_is_per_command`,
`cmd_subst/tests.rs::the_reap_records_the_substitution_status`,
`src/tests/run.rs::the_substitution_scratch_is_per_statement`,
`tests/last_arg.rs` (`plain_assignment_clears_last_arg`,
`the_omitted_command_name_clears_last_arg`),
`tests/async.rs::a_backgrounded_assignment_reports_the_job_status`,
`parse/tests.rs` (`an_unset_statement_carries_its_words_and_its_redirect`,
`an_unset_statement_keeps_the_written_order`,
`an_umask_statement_carries_its_operand_and_its_redirect`,
`test_assign_fd_carries_a_trailing_redirect`,
`test_assign_fd_spaced_operator_takes_its_operand`,
`test_assign_fd_dup_operator_keeps_its_target`,
`test_assign_fd_combined_operator_is_a_combined_open`,
`test_assign_fd_quoted_operator_word_stays_word_data`,
`test_assign_fd_redirect_after_a_separator_is_not_its_own`, `test_fd_assign_forms_carry_the_statement_redirect`),
`parse/detect_keyword/tests.rs::the_owners_mask_gate_answers_for_both_statements`,
`parse/array_literal/tests.rs`
(`a_trailing_redirect_is_the_arm_s_own`,
`a_spaced_operator_takes_its_operand`, `a_dup_operator_keeps_its_target`,
`a_quoted_operator_word_stays_word_data`,
`a_redirect_word_inside_a_region_is_the_arm_s_own_report`,
`a_quoted_or_glued_in_region_word_stays_an_element`), `tests/arrays.rs`
(`a_redirect_word_inside_a_region_is_a_parse_error`,
`an_in_region_redirect_creates_no_file`),
`tests/declare.rs::an_in_region_redirect_on_a_declaration_surface_stays_the_commands`.

## A redirect source's access mode must be enforced by a fresh open file description at export (task #325)

`dup` cannot restrict mode and memfds are RW, so here-doc/string bodies are
re-opened via `/proc/self/fd/N` with `O_RDONLY` alone
(`unsafe/sys/src/localfd/reopen.rs`, `LocalFd::reopen_read_only`): writes get
`EBADF` as in bash (not seals, which give `EPERM`). Offset starts at 0. Still
clone above every target. `/proc` becomes a runtime dependency.

Pins: `memfd.rs::reopen_read_only_hands_back_a_fresh_fd_at_offset_zero`,
`reopen_read_only_refuses_writes`,
`redirect/resolve/tests.rs::here_string_source_refuses_writes`,
`here_doc_source_refuses_writes`, `tests/herestring.rs`
(`here_string_source_refuses_writes_and_keeps_the_body`,
`here_string_write_failure_sets_the_status`,
`here_string_offset_survives_a_refused_write`), `tests/heredoc.rs`
(`heredoc_source_refuses_writes_and_keeps_the_body`,
`heredoc_write_dupe_refuses_writes`), `tests/redirect.rs`
(`dev_fd_target_on_a_here_body_fd_writes_through_its_backing`,
`dev_fd_target_on_a_regular_file_backing_reaches_parity`).

## An attached `%var` target is a mask-gated rule: the parse layer, the operator gate and the bare-operand guard state one quoting rule

`%` names an fd variable only while unquoted (#329): one predicate,
`parse/redirect.rs::fd_var_operand(operand, mask, at)`, with `at` =
`path_offset`, used by `redirect/attached.rs`, `bg_redirect.rs` and
`redirect_op.rs` (`>>` reject). Missing mask bits pad unquoted.

- A quoted `%v` is a path; the target surface keeps the `%` arm off (#252, #371).
- The dup arm `2>&%var` (`parse/fd_dup.rs`) stays mask-blind for bash rc parity
  (#461).
- Documented divergences: `> ""%v`, `> %`, `>>%v`.

Pins:
`parse/redirect/attached/tests.rs::quoted_percent_target_is_a_path_not_an_fd_variable`,
`parse/redirect_op/tests.rs::append_rejects_the_fd_var_target_only_while_unquoted`,
`the_other_operator_tails_are_unchanged`,
`parse/bg_redirect/tests.rs::quoted_percent_target_is_the_combined_path_word`,
`the_unquoted_var_and_pidvar_arms_are_unchanged`, `tests/redirect.rs`
(`attached_quoted_percent_target_creates_the_plain_file`,
`quoted_clobber_target_carries_the_noclobber_rule`,
`quoted_combined_target_takes_stdout_and_stderr`,
`quoted_read_target_opens_the_plain_file`,
`unquoted_percent_targets_stay_fd_variable_lookups`,
`the_dup_percent_target_stays_mask_blind`,
`a_bound_fd_variable_does_not_capture_a_quoted_target`,
`the_empty_pair_and_the_bare_percent_stay_documented_divergences`).

## A word-0 redirection operator is a **three-layer** rule: the byte site gate, the token index and the parse gate open together (task #345)

A leading `<<` is a redirections-only statement. Change together:
`scan/heredoc/ops.rs::opens_word`,
`parse/heredoc/operator.rs::is_operator`/`operator_indices` (from index 0) and
`parse/command/redirect_first.rs::leads`. Operator counts at both levels are the
region contract: run the `operator_count_*_agree` pairs.

- No window-local io-number arm. `cat&&3<<T` and `true&&<<B` diverge (pinned).
- Measure with a real command in front: `; <<EOF` rc 2 is a separator artifact.
- Guards: no body warns (#364); `> <<EOF` stays a parse error; `>f <<EOF` is in
  the family (#488).
- Byte "preceding token" tests mirror the token layer (`;`, `&&`, `&`, `(` are
  tokens; `|` is not), read before `advance`, not via `is_word_break` (#185).
- Renaming a pin is a LESSONS edit (`tools/lessons_check.py --check`).

Pins: `tests/redirect.rs`
(`a_heredoc_only_statement_is_a_redirect_only_statement`,
`a_heredoc_only_statement_with_a_word_runs_that_word`,
`a_heredoc_word_zero_keeps_its_owner_guards`),
`tests/pipeline.rs::heredoc_only_stage_is_a_redirect_only_stage`,
`tests/heredoc.rs` (`numbered_heredoc_known_divergences`, `heredoc_leading_*`,
`a_heredoc_word_in_another_owner_family_keeps_its_reading`),
`scan/heredoc/ops/tests.rs` (`word_break_bytes_and_the_run_start_open_the_operator`,
`window_end_is_exclusive`, `io_number_prefixed_operators_carry_their_fd`,
`redirect_operator_leading_run_counts_the_operator`),
`parse/heredoc/tests.rs` (`operator_count_counts_word_zero`,
`operator_count_pipe_position_is_an_operator`,
`operator_count_leading_operator_forms_agree`),
`parse/command/redirect_first/tests.rs`
(`the_gate_fires_on_a_heredoc_word_zero`,
`a_heredoc_operator_without_a_body_never_reaches_the_gate`).

## bash's dup-word rule is not one rule: measure each spelling separately (task #461)

Only `>&word` without io-number creates a file; io-number and `<&` forms are
`ambiguous redirect`. The literal word is judged before expansion (#370); `%`
answers first. Measure one scratch dir per row. fdshell never word-splits, so
`>&>f`, `>&|f`, `>&-5` differ.

Pins: `tests/redirect.rs::the_dup_word_files_only_without_an_io_number`,
`parse/redirect/attached/tests.rs`, `parse/redirect/operand/tests.rs`.

## The noclobber check rides the opened fd, not the path (task #846)

Exclusive create first; on `EEXIST` reopen without `O_EXCL|O_TRUNC|O_CREAT` and
`fstat`: regular refuses, otherwise keep. Never pre-`stat` (TOCTOU). The kernel
answers `EEXIST` for FIFOs and devices too, so classify yourself. A dangling
symlink answers `ENOENT`, or `StrictSymlinkTarget` (deliberate). Magic words run
attempt two only. Shared: `redirect/open/noclobber.rs::classify`,
`noclobber_existing_flags()`. Unit tests own the fd they redirect to (nextest's
fd 1 is a pipe).

Pins: `redirect/open/noclobber/tests.rs`, `redirect/open/tests.rs`,
`redirect/resolve/tests.rs`, `safe/fdshell/tests/redirect.rs`
(`set_c_on_a_pipe_backed_magic_target_writes_through`,
`set_c_on_a_character_device_target_opens_it`,
`set_c_on_a_directory_target_reports_the_errno`,
`set_c_on_a_symlink_to_a_regular_file_refuses`,
`set_c_on_a_dangling_symlink_reports_no_such_file`,
`strict_set_c_on_a_dangling_symlink_reports_the_symlink`),
`safe/fdshell/tests/noclobber_race.rs`.

## An export dup is only ever created in a forked child (task #503)

`%name` renders the variable's own fd number in the shell (`shell_pid ==
getpid()`); only a forked child `dup`s, after fork and before exec (STYLE §5.6).
A parent-side dup is CLOEXEC-clear and leaks to every child. `exec`/`become`
hand over no descriptor.

Pins: `substitute/tests.rs`
(`the_shell_process_renders_the_fd_variable_s_own_number`,
`two_evaluations_of_one_percent_word_agree`,
`in_a_forked_child_the_name_still_names_a_dup`),
`tests/run.rs::a_shell_side_percent_evaluation_opens_no_descriptor`,
`tests/pipeline.rs::a_shell_side_fd_evaluation_is_not_inherited_by_an_exec`,
`tests/fddup.rs::exec_hands_over_no_descriptor_for_a_shell_side_fd_number`,
`safe/fdshell/tests/fdcontract.rs::a_number_rendered_in_the_shell_is_only_a_number_to_the_child`.

## `exec`'s command-omitted rule does not require redirections, and an alias is no licence to drop an operand rule (task #625)

`exec` with no operands returns 0 and continues; `become` keeps its error.

Pins: `safe/fdshell/tests/readme_example.rs`
(`exec_no_operands_is_a_no_op_at_status_zero`,
`exec_no_operands_sets_the_status_to_zero_after_a_failure`,
`exec_no_operands_lets_the_shell_continue`, `become_no_args`),
`safe/fdshell/tests/redirect.rs::space_separated_redirect_after_exec`.

## A raw-word intercept sees `%name` verbatim, so a bound fd variable cannot steal its word (task #678)

`jobs` expands with `PercentArm::Off` (#632), so `jobs %sleep` stays a job spec
(`state/jobs/spec.rs`). Commands that expand `%` need quoting. Pins:
`safe/fdshell/tests/jobs.rs::a_bound_fd_variable_does_not_steal_the_job_spec_word`,
`fddup.rs`.

## A process substitution's descriptor is owned by the process that performs it, and dies with the command (task #19)

Forked child: the path names the exported dup. Shell: the CLOEXEC end held by
`state/procsub.rs` until the command boundary that restores redirects. So
`exec cat <(…)` diverges.

Pins: `safe/fdshell/src/state/procsub/tests.rs`,
`substitute/proc_subst/tests.rs`
(`the_read_direction_expands_to_a_path_that_reads_back`,
`in_a_forked_child_the_path_names_the_export_dup`), `tests/procsub.rs`
(`an_assignment_keeps_the_text_not_the_descriptor`,
`exec_diverges_because_the_pipe_end_is_cloexec`,
`parent_side_pipes_close_at_the_command_boundary`).

## A digit glued to `&>` is word data in both grammars: bash's io-number needs the operator byte adjacent, fdshell never splits a word (task #314)

`3&>f` is not fd 3; fdshell passes the word whole
(`parse/bg_redirect.rs` needs a leading `&>`; `redirect.rs::quoted_bytes`). Do
not "fix" it. Test in fresh dirs, use `run_cwd` plus `wait`, never close fd 2.
See `POSIX_COMPATIBILITY.md`, "Operators are recognized at word starts".

Pins: `safe/fdshell/tests/redirect.rs`
(`an_io_number_glued_to_the_combined_operator_stays_one_word`,
`clobber_inside_a_word_stays_one_argument`,
`the_dup_word_expands_and_the_glued_operator_stays_an_argument`,
`quoted_combined_operator_bytes_are_an_argument`),
`parse/bg_redirect/tests.rs::a_digit_prefixed_operator_word_is_not_claimed`.

## A close hidden in a `Drop` is invisible to the cleanup module's audit — close by number and `forget` the stale owner

Put closes in the numeric-close list
(`pipeline/child/close_inherited.rs`) and `mem::forget` the owner, or its drop
may close a reused number. Pins:
`safe/fdshell/tests/pipeline.rs::builtin_stage_does_not_hold_own_capture_parent_end`,
`::builtin_stage_keeps_own_capture_pair`.

## A const static cannot verify an fd invariant — normalize at first use

`unsafe/sys/src/stdio.rs::init` calls `ImportedFd::clear_cloexec` on 0/1/2
first, failing fast on a closed one. Pins:
`unsafe/sys/tests/importedfd.rs::clear_cloexec_clears_set_bit`,
`unsafe/sys/tests/stdio.rs::init_clears_cloexec_on_stdio`.

## A hash pin holds the validated fd, not the name it was found by (task #849)

`HashPin { path, fd }` (`state/hash_pin.rs`): a searched pin keeps the `O_PATH`
fd and exec clones it; the name is display only. Explicit `hash NAME PATH` /
`-p` pins are name-only until searched. The pinned inode survives replacement
until `hash -r` (documented divergence). Raise stored fds above `MIN_SHELL_FD`
(`exec::raise_pin_fd`); the exec-time clone takes the lowest fd.

Pins: `tests/hash.rs::validated_pin_execs_the_pinned_inode_after_replacement`,
`::validated_pin_survives_unlinking_the_name`, `exec/search/tests.rs`,
`exec/search/pin.rs::pinned_path`, `launch/prehash.rs::prehash`.
