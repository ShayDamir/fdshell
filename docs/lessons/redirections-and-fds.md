# Redirections and fds

## An fd pins the inode; a path does not

When a file is re-read after an untrusted program has run, re-opening the
name and reading whatever it then resolves to executes content the shell
never validated: the program can unlink and replace the name between the
create and the re-read. `fc`'s edit file (task #848) instead re-opens by
name (unavoidable — a write-and-rename editor would leave a held create fd
on a stale unlinked inode), `fstat`s the re-opened fd, requires the create
fd's `(dev, ino)` or a regular file owned by the effective uid, and reads
from that fd (`safe/fdshell/src/intercept/fc_cmd/edit/validate.rs`); a
symlink answers `ELOOP` under `O_NOFOLLOW`. The classification rides the
opened description, never the path, and the same-user replacement that
passes the owner arm is a documented ceiling, pinned by
`tests/history.rs::fc_symlink_swap_refuses_and_runs_nothing` — bash follows
the swapped name and runs it, so the refusal is a deliberate divergence.

## The redirect target is a substitution surface: expand to fields, glob at the target's own base
The target of `>`/`>>`/`<`/`<>`/`>|`/`&>`/`&>>` expands like a word (task
#278): `echo hi > $(echo f)` writes `f`, not a file literally named
`$(echo f)`. The surface is `redirect/open/target.rs::resolve` →
`redirect/open/target/expand.rs`, and the pipeline is
`substitute::word_fields` → per field: strict ban → `glob::names` (the raw
`glob::matches(…, base)` plus the shared `glob::no_match` policy) →
`one_name` (`word_fields` is the **pre-glob** half of `substitute_args`,
extracted so the two surfaces share the expansion and keep their own glob
base). Each rule below is a bash 5.3.9 measurement:

1. **The quote mask is never the gate.** bash's `"` does not suppress command
substitution, so `> "$(echo f)"` writes `f`; only `'` suppresses
(`> '$(echo f)'` creates the name `$(echo f)`). A gate of the shape
"trigger byte && `!mask`" keeps the bash-parity case literal — word 0's trap,
same shape. `substitute/surface.rs::has_trigger` reads bytes only; the no-trigger word
keeps the pre-#278 fold-and-glob path, so `> a\*b` and `> a\*b$(true)` print
the same bytes.
2. **The rule counts *fields*, not words.** 0 fields (`> $(true)`, `n=; > $n`,
`> $@` with no positionals) and >1 fields (`n="a b"; > $n`,
`> $(echo a; echo b)`, `> $(echo \*)` re-globbed to two matches, a two-match
`> a*`) are bash's `ambiguous redirect` with **nothing** created;
`> $(echo "f g")` splits into two fields and is ambiguous, while
`> "$(echo 'f g')"` is one field naming `f g`. `target::one_name` is the
single owner, shared by both paths, and reports the word **as written**.
3. **The target keeps only the *base* of its own; the no-match policy is
shared.** `substitute_args` globs CWD-rooted, so a target shares just the
pre-glob half and globs at the strict `%CWD` base
(`glob::matches(…, base)`). The no-match decision is one owner,
`glob::no_match` (`safe/fdshell/src/glob.rs`), applied **per field** by
`safe/fdshell/src/redirect/open/target/glob.rs` (task #369): `nullglob`
deletes (0 names is the `ambiguous redirect`), `failglob` errors naming the
field — the redirect's own `OpenRedirectError::GlobNoMatch` renders
`no match: <field>`, not the resolve domain's — otherwise the literal word
(`> zzz*` creates `zzz*`, and `set -f` passes the pattern through, so the
policy never runs).
4. **The strict absolute ban runs on the *expanded* field, before the walk.**
Banning `> /etc/x` on the word alone leaves `: > $(echo /etc/x)` resolving at
the filesystem root under `shopt -s strict` — exactly the hole strict mode
exists to close. Measure it against README "Strict mode", never against bash:
bash has no base to compare with.
5. **Keep `%` out of the target's trigger gate** — the deliberate deviation
from word 0's gate. bash expands no `%` form in a redirection word, and
fdshell's fd targets are decided at **parse** time (the attached `>%var` is a
variable source and `>&N` is a dup form; a `/dev/fd/N` word is an ordinary
path word, the magic meaning being read by the resolver at open time — task
#337), so a `%` byte inside a target word is file-name data: `> a%b` creates
`a%b`, `> a%CWD/x` is ENOENT on that name.
 A word carrying *another* trigger still reaches the `%name` arm, so
`> a%log$(echo x)` expands `log`; accepted, owned by task #371. The
`&`-operator's operand word is a target word on this same surface (task
#370): it expands, and the open pass classifies the resolved name, so
`>&$(echo 1)` dups fd 1; only a plain digit run, the `-` and the `%` name keep
a parse-time fast path (task #461).
6. **The here-doc *delimiter* word is not a substitution surface; do not "unify" the neighbours.**
`cat <<$(echo EOF)` delimits on the literal `$(echo EOF)` in bash, and the
`<<<` word right beside it already expands (`cat <<< $(echo hi)` → `hi`).
Folding the delimiter into the target pipeline would break a delimiter bash
matches; the delimiter's own surface stays `bytes::fold::fold_quotes` (quote
removal only, see the POSIX #4.1 entry).
7. **The target opens where the command is opened.** `redirect/open` runs in
the parent for a simple command and inside the forked stage child for a
pipeline stage, so a `$( … )` in a stage's target forks a **grandchild** (the
shape argument substitution already has in the child). The `%fd` cache is
created per open call, the IFS is cloned out of the `ForkCell` before the glob
re-borrows it, and every borrow stays block-scoped (see
"Never hold a ForkCell borrow across a recursive call that re-borrows").
8. **Pins encode behaviour; an rc change is a visible edit.** Task #179 closed
   the divergence this rule used to pin: a failed redirection now fails only
   the command — stderr report, status 1, the shell continues — at bash's
   parity: `echo hi > $(true); echo after` prints `after` at rc 0. Special
   builtins and `exec` keep the POSIX abort scope (bash's default mode
   continues; `set -o posix` agrees with fdshell), and non-redirect failures
   on this surface (expansion, write failures) stay on the abort channel with
   their own pins.
9. **Its one accepted-equivalent mutant is now killed, by narrowing the
   accessor.** The dup arm's gate in `parse/redirect/attached.rs` read the `&`
   bit through the 2-byte window `quoted_bytes(mask, op_pos + 1, op_pos + 2)`,
   whose `op_pos + 1`→`op_pos * 1` mutant only widens a range whose first byte
   the operator gate above has already proven unquoted — green suite, recorded
   as "do not chase". The same bit is now the one-byte
   `mask::quoted_at(mask, op_pos + 1)`, so that mutation answers *unquoted*,
   the dup arm fires on `2> "&" 1`, and
   `attached::tests::quoted_dup_ampersand_falls_through_to_the_path`,
   `redirect::tests::quoted_continuation_byte_makes_the_operand_a_path` and
   `quoted_dup_ampersand_after_a_multi_digit_io_number_is_a_path` go red (the
   `+`→`-` twin dies on index underflow in `parse::block_tail`). Rule: a range
   accessor that is provably equivalent on a one-byte range is a round-trip
   through a wider interface — call the accessor that takes one byte.
10. **The child reports its own failure; the parent's bash-parity message must
    not name a cause the parent cannot observe.** The child's only channel is
    stderr (its stdout *is* the capture pipe) and its exit status is pinned as
    never the command's status
(`tests/cmd_subst.rs::word0_pipeline_stages_and_set_e`),
    so an unresolvable program under strict leaves an *empty* expansion and
rule
    2 answers `ambiguous redirect`. The positive control for a strict
    substitution is a relative `PATH` entry; the pins use `builtin …` or the
    helper binaries so the program ban does not shadow the row.

## A redirect source resolves against the fd state the earlier redirections left
POSIX #2.5's "one by one, in the order written" gives a `Dup` source (`2>&1`)
and a `/dev/fd/N` target the descriptors the command's **earlier**
redirections leave, which a resolve-then-export pipeline does not have for
free: `redirect/resolve.rs` resolves every def before any consumer exports
one, so a `Dup(from)` that dups the *process* fd snapshots the pre-command
descriptor and `cmd > f 2>&1` sends fd 2 to the terminal, where bash sends it
into `f`. The resolver keeps its shape (five consumers, none of which touches
the shell's fds) and carries an **fd-state table** of the entries it has
already built, plus a `seed` — `redirect/resolve/table.rs`. Three arms, one
per bash mechanism: an entry for `from` → `try_clone_above(min_fd)` of *its*
descriptor, so `F_DUPFD_CLOEXEC` shares the open file description
**and its offset** and exporting the clone is bash's `dup2` of the
post-redirect fd; a `Close` entry → `FdNotOpen` (`echo x 1>&- 2>&1` fails rc
1, bash's `1: Bad file descriptor`), the same variant the `>&N` arm already
produces, with no syscall attempted; no entry → the inherited process fd, as
bash's plain `dup` of an untouched fd.

The `seed` is the pipeline child's pipe ends: bash applies a stage's
redirections on top of them, so `cat missing 2>&1 | cat > g` puts the message
in the **pipe** (`pipeline/child.rs` passes them; every other caller passes
`&[]`). The seed is older than every def, so a stage's own `> f` wins fd 1 and
its `2>&1` lands on `f`. Two rules this design must not lose: the walk is
**reverse** (`latest`), because the last entry to a fd is its winner — and
that half is reachable only through
**two defs on one fd followed by a source from that fd** (`cmd > a > b 2>&1`),
so the shape needs its own pin, or a forward walk passes the whole suite; and
the clone takes `min_fd`, because a source landing on a target makes the
`dup2` a no-op whose `Drop` closes the target. `Scope`'s per-entry save stays
sound: the first *save* of a fd precedes its first *export*, so the shell's
original value is the earliest copy and the reverse restore replays it last.

The same table answers the **magic path**: `/dev/fd/<n>` and
`/proc/self/fd/<n>` are ordinary `Path` defs whose `open()` the resolver runs
at resolve time, through the number the table gives for `n`
(`redirect/resolve/fd_path.rs`; the parse layer used to turn the word into a
`RedirectDef::dup`, and that shortcut is gone). bash's open follows the
kernel's symlink to the file the fd points at *then*, so the def gets a
**fresh** description: `f > z 2> /dev/fd/1` leaves `z` = `e\n\n` (two
descriptions racing at 0, `>` truncating), `cat < /dev/fd/0` after a partial
read starts at byte 0, and a seed entry behaves like a def. A `dup` is **not**
that effect on Linux: it shares the description, so the offset is shared and
nothing truncates. The reading is on the **final expanded name** the open pass
resolves (`redirect/open/target/fd_path.rs`), in canonical decimal only — so a
target that only *expands* to the magic form is opened at resolve time too
(task #479) — and the kernel's entry for fd 1 is named `1`, so `/dev/fd/01`,
`/dev/fd/1x` and `/dev/fd/-1` are plain paths whose open fails (bash rc 1),
and a `Close` entry fails it too. Say that **"then"** all the way (task #482
closed the boundary): the table now answers the magic open's **success** too —
the pre-open pass runs the expansion pipeline, keeps the noclobber gate on the
expanded word (its refusal and its exclusive create stay the pass's, their
errno *is* the decision), and opens nothing for a flagged magic word, so the
def's `open()` runs at the resolver's point in the walk and a target naming an
fd that an **earlier def of the same command** opens succeeds there, as bash's
per-def application does (`echo e 3> z 2> /dev/fd/3`: both shells rc 0, `z`
empty, fd 2 = `z`; `POSIX_COMPATIBILITY.md` the rows). What the two-pass shape
can no longer do is order **across** the boundary, recorded in the entry above
with its killers.

Pins:
`tests/redirect.rs::stderr_dup_after_a_write_redirect_lands_on_the_file`,
`stderr_dup_before_a_write_redirect_keeps_the_shell_fd` (the fd-major trap a
sorted table cannot answer),
`stderr_dup_after_duplicate_write_redirects_lands_on_the_last_file` (the
reverse walk's killer), `dup_from_a_fd_the_command_closed_fails`,
`stderr_dup_after_a_write_redirect_in_a_pipeline_stage` (the seed, both
precedences), `exec_and_group_scopes_apply_in_written_order`,
`dev_fd_target_is_a_fresh_open_of_the_file_that_fd_points_at`,
`dev_fd_read_target_starts_at_byte_zero`,
`dev_fd_target_is_canonical_digits_only`,
`dev_fd_target_in_a_pipeline_stage_lands_on_the_pipe`,
`dev_fd_target_expands_to_the_magic_form`,
`dev_fd_target_names_an_fd_an_earlier_def_opens`,
`dev_fd_target_names_an_fd_a_here_string_def_opened` (the success half, task
#482), `set_c_on_an_expanded_magic_target_loses_the_refusal_to_the_pipe`
(flipped to fdshell's side of the boundary by task #480, its bash column in
the doc comment); unit:
`redirect/resolve/tests.rs::dup_after_a_path_def_shares_the_preceding_def_s_description`,
`dup_shares_the_last_def_s_description_when_two_defs_target_one_fd` (the same
killer at the resolver), `dup_after_a_close_def_reports_the_fd_as_not_open`,
`dup_clone_of_a_process_fd_sits_above_every_target`,
`dup_from_a_seed_entry_shares_the_seed_s_description`,
`seed_entries_are_older_than_every_def`,
`dev_fd_target_is_a_fresh_open_of_the_named_fd_s_file`,
`a_magic_def_opens_through_the_fd_an_earlier_def_left` and
`dev_fd_target_after_a_close_def_fails_the_open` (the pass→resolver contract:
flag, no fd),
`redirect/open/target/tests.rs::dev_fd_word_is_recognized_only_in_the_exact_form`,
`redirect/open/tests.rs::an_expanded_magic_word_flags_the_entry_and_opens_nothing`
(the pass's side of the hand-off),
`redirect/scope/tests.rs::interleaved_scope_restores_both_fds_after_a_dup`,
and task #183's pins of the same rule, measured against bash 5.3.20:
`tests/redirect.rs::forked_command_writes_its_error_into_the_file_of_a_write_redirect`,
`tests/redirect_scope.rs::function_write_and_dup_redirect_lands_on_the_file`,
`cd_write_and_dup_redirect_lands_and_the_cd_persists` and
`the_scope_restores_both_fds_after_a_write_and_dup`. Closing the gap retired
the sibling-dup divergences of tasks #178/#183/#363 (`cat 3<<<str <&3`,
`cat 3<<T 1>&3`, `cat 3<<'a <<b' <&3` now match bash):
`herestring::prefixed_here_string_sibling_dup_sees_the_descriptor` and the
`*_known_divergences` rows of `tests/heredoc.rs`.

## The redirect scope restores in reverse apply order, on every exit path
The last redirection to a fd is its winner, so restoring forward leaves the
loser in charge. `Scope::restore` iterates `saved.iter().rev()`, exports the
copy (`Drop` closes it) and closes a `None` target. Like `run_env::restore`,
the restore runs on the success path with `?` and on the handler's error path
as `let _ =` (the handler's report is the actionable error). Pins, all through
`Scope::restore()` and never through a copy of it:
`last_wins_within_one_scope` (fd 1 comes back past the loser),
`reverse_restore_leaves_the_shell_fd_on_its_original_target` and
`post_restore_write_lands_on_the_restored_target` (a write after the restore
must land on the restored target, so a forward restore leaves the loser's file
holding that write).

**The apply arm and the restore arm agree: a close of a fd the process does not own is not an error.**
`close(2)` answers `EBADF` for such a fd, the requested end state already
holds, so there is nothing for the user to fix (§4.12) — bash calls
`close(2)`, ignores that errno and continues, and `Redirect::export()`'s
`Close` arm maps `EBADF` to success for the same reason. The other errnos keep
the `CloseFd` chain: only a fd that *is* open answers `EIO`/`ENOSPC`/`EINTR`,
and its close really lands, so what gets reported is the consequence (a failed
read from the fd, a lost saved copy). Silence is the whole shape —
`exec 4>&-`, `4<&-`, a double close, `set -e`, a special builtin — rc 0, no
message, the run continues, because POSIX's special-builtin abort needs an
error and there is none. Pins:
`redirect/tests.rs::close_of_a_never_opened_fd_is_silent` and
`close_of_an_open_fd_actually_closes_it` (the two unit arms),
`tests/redirect_scope.rs::closing_a_never_opened_fd_is_silent` (every shape,
its fds closed in the child's start state),
`tests/redirect_scope.rs::a_body_that_closes_a_never_opened_fd_is_silent`,
`tests/block_redirect.rs::a_body_that_closes_a_never_opened_fd_is_silent` and
its `a_tail_that_closes_a_never_opened_fd_is_silent` (the call, block and
group scopes), and the live-fd controls
`tests/redirect_scope.rs::a_close_of_an_opened_fd_lands_and_the_next_command_reports`
and `tests/fddup.rs::close_redirect_closes_fd_in_shell` (asserts the
`fd 3 is not open` report: it must stay unsilenced).

**The saved copy sits above the range a script can name (fd >= 10, as bash's save does), so the parent-level restore failure needs a fd at or above the floor.**
Task **#184** floored every fd the shell allocates for itself — the saved
copies, the re-homed opens and the source clones — at 10. A body that closes
one of them: the close succeeds, the restore's `dup2` has lost its source, and
the report is the two-context `redirection failed` + `Bad file descriptor`
with **no** `failed to close redirection target fd N` middle frame, at rc 1.
Pins: `run/parent/tests.rs::body_that_closes_the_saved_copy_fails_the_command`
(the copy fd measured by opening the same scope once, so it is the proof of
the mechanism, not of a number),
`redirect/scope/tests.rs::restore_of_a_lost_saved_copy_is_a_redirect_error`
(the deterministic unit version) and
`tests/redirect_scope.rs::body_that_closes_the_saved_copy_above_the_floor_fails_the_restore`
(with fds 3-9 closed in the child the open pass takes fd 10, the source clone
11 and the saved copy 12, so `exec 12>&-` closes the copy and the restore
fails). A fd sweep used to see rc 1 from `exec 4>&-`, `5>&-` and `7..11>&-`;
those are silence now, so rc 1 names only this arm or a close of a live fd
(the middle frame present). The shell's `-c` fd table is `0,1,2,3` plus
whatever the harness left above it (the original strace saw `8,9`), not
"0-2 plus its own CLOEXEC fds" — which is why a low fd was once nameable, and
why the floor is 10.

## `exec`/`become` must opt out of the redirect scope restore
They replace the process image, so `exec >file` stays permanent.
`run/parent.rs` gates on `is_in_process` (the intercepted set minus the
process-replacing family), so the in-process set and the dispatch table must
stay in sync: `is_intercepted` includes the `quit`/`.` aliases that
`INTERCEPTED_COMMANDS` (`help`) does not list; a dispatch-table word missing
from the set is silently sent to the forked launch path. Pinned by
`intercept/tests.rs::intercepted_commands_are_in_process_except_the_replacers`.

## Model a redirect bypass as a `RedirectDirection` variant, not a flag on the def
`>|` clobber is the direction `Clobber`: `redirect/open.rs` gates the
noclobber check on `matches!(r.direction, RedirectDirection::Write)`, so a
direction that is not `Write` *structurally* cannot be gated, and the bypass
needs no change in `open.rs`. A `clobber: bool` field on `RedirectDef` would
have touched the def struct, `insert_redirect`, the `Scope`, and every
`RedirectDef` constructor (`var`/`dup`/`heredoc`/…), and clearing the
`NOCLOBBER` bit during the redirect would mutate shell state (the `set -o` /
`shopt -q` contract, pinned by `tests/shopt.rs`, and reentrancy). The
mutation-cost record this design carried is retired (task #693): neither
`bare::direction` nor `redirect_op` generates a `Write`→`Clobber` mutant any
more, and the noclobber pin that made the shared arm observable,
`shopt.rs::clobber_bypasses_noclobber_on_an_existing_file`, keeps both answers
green.

## A shared parser must gate the flag only one builtin honors — a flag that parses and does nothing is a usage error
`netaddr::parse_net_args` is shared by `bind`, `listen` and `connect`, and it
accepted `--backlog` for all three. `bind`/`connect` never call `listen(2)`,
so `builtin bind --backlog 99 @x` succeeded with the flag silently discarded —
the user reads "exit 0" as "the backlog is 99". A flag that parses and does
nothing is worse than a rejection (STYLE.md §4.7: the error must be
actionable). Rule: when a parser is shared, a flag whose effect depends on the
caller is passed in as a capability (`allows_backlog`), checked *before* the
value is consumed, and rejected with a `Suggestion` naming the builtin that
accepts it. The same file also shows the flag-shape half of the lesson:
`--bind ADDR --port N` reads as a local bind, which is exactly wrong for
`connect`, where the pair names the **peer**; the fix is a neutral alias
(`--addr`) accepted by all three, not a peer-shaped flag that would be
nonsense on `bind`/`listen`. **Corollary (mechanical):** `Suggestion` strings
are pinned by the `tests/sockets.rs` parse-error tables via
`err.contains(suggestion)`, so changing one (the missing-address text moved to
`--addr ADDR --port N`) must update every pin **in the same commit**, or the
integration suite fails for a wording change.

## An io-number prefix is a raw-byte rule, so both count levels must read the same helper (task #276)

`[N]<<word` is a here-doc operator; `[N]<word` is the read redirect (bash
5.3.9 measured). Making it work meant one predicate for two layers:
`scan::heredoc::io::io_prefix` (raw bytes, walking back from the `<<` to the
digit run, gated by `word_start`) is the byte scan's gate, and
`scan::heredoc::io::span_operator` (the operator's *raw span*:
`span[line[..at]] == [digits] <<`, never `<`) is the token layer's, so
`is_operator`, `delimiter_token_indices` and `operator_at` all read the span
and not the token text. The failure mode this avoids is the count mismatch
that tasks #261/#274 recorded: the token text of `cat 3"<<"T`, `cat "3"<<T`
and `cat \3<<T` is exactly `3<<T`/`3<<T`/`3<<T`, so a token-text rule counts 1
where the byte scan counts 0, and the region allocation shifts. Pinned:
`operator_count_io_number_forms_agree` (byte == token on 26 lines) and
`io_number_prefixed_operators_carry_their_fd`.

Related rules that must stay separate: the *word-start* test (`word_start`,
space/tab/`;`/`\n`, deliberately **not** `|`) decides whether a digit run
begins the operator's word; the *preceding-token* test (the old
`token_before`, the `is_operator` mirror `i != 0 && prev != b"|"`) decided
whether the operator was a command word.
**Task #345 deleted that third rule**: a word-0 operator is a redirection, so
nothing may veto a site, and `ops.rs::opens_word` is the surviving gate — its
io arm is `word_start` with `io::is_chevron` (one io-number helper at both
levels, which is this record's rule), and its `|` arm is
`ops/pipe.rs::precedes_pipe`, the **pipeline-split** rule, not a command-word
rule. Merging them breaks the pinned `a | <<B` / `cat a|3<<T` rows (the
pipeline's command word) and the `> <<EOF` rows. `parse::redirect::parse_fd`
is the single fd rule (`N>file` and `N<<word` share it), so the fd-number
semantics cannot drift between the two operators.

**The `<<<` sibling (task #312).** `[N]<<<word` is the here-string on fd `N`,
and it reuses this architecture exactly: the digit walk is extracted into
`scan::heredoc::io::digit_run` (the run that ends at `op`; `io_prefix` keeps
its `word_start` gate on top of it) and `scan::heredoc::io::string_span` is
the here-string's raw-span predicate, mirroring `span_operator` arm for arm.
The byte scan **keeps ignoring `<<<`** — `is_chevron` (`<<`, never `<<<`)
gates `io_prefix`, and `ops.rs`/`body_regions`/`delimiter_token_indices` never
see a here-string, which `io_prefix_never_reads_a_here_string` and
`span_operator_is_none_for_word_data` (its `cat 3<<<x` row) pin. Loosening
`is_chevron` to share one chevron test between the operators is the
count-mismatch door: the here-doc body regions would start claiming
here-string "bodies". `heredoc_fd` is renamed `io_fd` and is the descriptor
rule of all four operators (`N>file`, `N<file`, `N<<word`, `N<<<word`), so the
fd-number semantics cannot drift; its `None` is `InvalidRedirFdWord` at a `<<`
and at a `<<<`. Pinned: `string_span_reports_the_chevron_and_prefix`,
`string_span_is_none_for_word_data`, `io_fd_is_the_redirect_fd_rule`,
`prefixed_here_string_shapes_that_are_not_digits_are_word_data` (the `<<`
family's twin) and `io_number_prefixed_operators_carry_their_fd`.

## A heredoc source must be allocated above every export target, the target included (task #276)

`redirect/resolve.rs`'s `HereDoc`/`HereString` arms now clone the body memfd
with `heredoc::here_doc(…)?.try_clone_above(min_fd)` (and the `here_string`
twin), where `min_fd = RedirectDef::max_target(redirects) + 1` is the maximum
over **all** the command's targets — the here-doc's own `export_to` included.
With the unprefixed form the source was always a free slot ≥ 1 and `export_to`
was 0, so the ordering was invisible. With `N<<word` the source can be handed
to the very descriptor it was allocated on: `exec 3<<T` whose source lands on
3 dup2s a memfd onto itself, which truncates it to 0 bytes (measured:
`cat <&3` prints nothing). `cat 3<<T 1>&3` and the unit test
`numbered_here_doc_source_sits_above_the_export_targets` pin the same rule.
Any new source-allocating redirect arm must take the same minimum.

**Redirect source fds must be allocated above the command's highest target.**

`resolve_path`/`resolve_dup` cloned sources with `F_DUPFD_CLOEXEC(0)` (lowest
free fd), which can land exactly on a redirect target. The
`dup2(local, target)` then no-ops and the local's `Drop` closes the target fd
— silent truncation (data to fd N is lost, targets closed, multi-redirect
interleave clobbers the pre-opened `open_redirect_files` temp). Fix: compute
`min_fd = max(export_to)` over the whole redirect list + 1, and allocate/clone
open fds (`open.rs` re-home, `resolve.rs` path/dup/var arms) strictly above
it. That arm list is not exhaustive: every source-allocating arm takes the
same minimum, the `HereDoc`/`HereString` memfd arms included (task #276).
Empirical note: the same hazard in `pipeline/child.rs` pipe clones does NOT
reproduce — children inherit the low pipe-fd numbers, so a clone never lands
on a file target.

**Saving a target fd is the same rule on the save side, `dup_cloexec` included.**
It returns the **lowest** free fd, which can be a hole below a later target;
the next `dup2` (e.g. `2>&1`) closes its target fd and clobbers the saved
copy, so the restore resurrects the wrong fd. The fix is
`try_dup_above(max_target + 1)`, the `resolve_redirects`' `min_fd` rule above.
A closed target saves as `None`. Since task **#184** the minimum is
`max(max_target + 1, 10)`: the floor swallows every target below fd 10, so the
fold is only observable for a command that names an fd at or above it, and the
pin for the fold is
`redirect/scope/tests.rs::saved_copy_above_the_floor_survives_a_lower_target_dup2`
(it fills the table below the floor with its own opens, so the hole the later
`dup2` closes is the lowest free fd); the neighbouring
`saved_copy_survives_a_later_dup2` now tests the floor, and
`saved_copy_lands_above_the_shell_fd_floor` pins the floor alone.

## The `&>` family is one operator, so one open, so one description shared by fd 1 and fd 2 (task #251)
`cmd &> f` is bash's `> f 2>&1`: one `open()`, `dup2`'d onto fd 1 **and** fd
2, so the two streams share one offset and append to each other. fdshell
emitted **two** `RedirectDef`s with the same `Path` source (fd 1 and fd 2),
and `open_redirect_files` opens one fd per `Path` source — two descriptions at
independent offsets, fd 2's open truncating at 0 and overwriting fd 1's bytes
(`echo hi; echo e >&2` wrote `e\n\n`, bash writes `hi\ne\n`). The second face
of the same double open is `noclobber` on a **fresh** target: fd 1's exclusive
create makes the path exist, fd 2's second exclusive open hits its own file
and reports `Noclobber`, so `set -o noclobber; cmd &> fresh` failed where bash
succeeds (`noclobber_creates_fresh_combined_target`). Rule: the sharing is
keyed on the **operator**, never on the path. A path-keyed share in
`resolve_redirects` would fix `&>` and silently break `> f 2> f`, whose two
operators mean two opens; that shape is pinned byte-for-byte (`e\n\n`, in
`redirect/resolve/tests.rs::two_path_defs_keep_two_independent_opens` and
`tests/redirect.rs::separate_write_and_stderr_redirects_keep_two_opens`) so
the sharing cannot be generalized to paths. Data model:
`RedirectDef::combined` carries fd 1 in `export_to` and fd 2 in the new
`extra_to`, and `max_target` folds **both** — `extra_to` is a *target*, and a
source clone landing on it makes the `dup2` a no-op whose drop closes the
target (the "redirect source fds above the highest target" rule above). fd 2
is fed by a **second clone of the same source fd** (`F_DUPFD_CLOEXEC` shares
the description, `dup2` shares it too), *not* by emitting
`RedirectDef::dup(2, 1)`: the clone needs no fd state at all, so the open
cannot depend on how the def list is ordered. Task #337's fd-state table (the
entry above) makes a `dup(2, 1)` at the `&>`'s own slot resolve to that same
open description, so the two forms agree today — the clone stays as the
shorter path to it, one open and no table lookup. Pin layers, one per
observable (a missing pair, a second open, a wrong order): parse shape
(`combined_def`, one def with `extra_to: Some(2)`), open count
(`combined_def_opens_the_path_once`: exactly one fd, fd ≥ 3), resolve shape
(`combined_path_def_resolves_to_a_pair_from_one_open`: two `Redirect`s, fd 1
then fd 2, distinct fds ≥ 3, one consumed source, file bytes `hi\ne\n`), the
in-shell scope (`combined_def_shares_one_description_between_fd1_and_fd2`) and
the integration bytes (`combined_redirect_shares_one_file_description`,
`exec_combined_redirect_shares_one_file_description`, the append order, the
`/dev/fd/N` operand, `combined_redirect_noclobber_blocks_existing_file` and
`combined_redirect_noclobber_creates_fresh_file`). The `Option<i32>` arms are
mutant-prone (`extra_to: Some(2)`→`None`, `pair_of -> Ok(None)`, the pair's
clone losing its `min_fd`, the pair pushed before its fd-1 twin). The fd-≥-3
assertions alone do **not** kill the `min_fd` mutants — with fds 0–2 open in
the test process `try_clone_above(2)` already returns ≥ 3 — so the pin that
folds `extra_to` into `min_fd` is
`combined_def_target_folds_into_the_source_minimum`, which closes fd 2 first:
the hole is what makes a source landing on the fd-2 target observable (its
`Drop` closes the target, and the fd-2 write fails). The def shape's one real
cost was **ordering**, and it belongs to the def list, not to the def: the old
fd-sorted table (the retired `partition_point` example above) applied the fd-2
half in **fd 1's slot**, i.e. before every def that targets fd 2, so a `2>&-`
/ `2>&1` written *after* `&>` won fd 2 — `f(){ echo e >&2; }; f 2>&- &> f` was
rc 1 with `f` created empty (bash rc 0, `e\n`), `f 2>&- &>> f` left `hi\n`
(bash `hi\ne\n`), and `f 2>&1 &> f` leaked `e\n` onto the **pre-redirect** fd
1 (bash `hi\ne\n`, terminal silent). Task #337 closed all three by making the
list a plain append (POSIX #2.5: apply every redirection in the order it was
written), which puts the fd-2 half
**immediately after its fd-1 half, at the def's own slot** — one `&>`
operator's semantics, no def-shape change. Pins: the three bash rows
`tests/redirect.rs::combined_redirect_after_close_stderr_reopens_stderr`,
`combined_append_after_close_stderr_reopens_stderr` and
`combined_redirect_after_dup_stderr_to_stdout_reopens_both`, and the bash
orderings `cmd &> a > b` (fd 1 = `b`, fd 2 = `a`), `cmd &> a 2> b` (fd 1 =
`a`, fd 2 = `b`), `cmd 2> b &> a` (both streams on `a`). The two *table*
entries sharing one open by identity that this entry used to prescribe are
only worth building while the table is fd-sorted: under source order they
would add an `Rc`-keyed open registry, churn ten test files, and still leave
`2>&1 > f` broken. Sorting the whole def by its max target is **not** a valid
shortcut either — it moves fd 1's half out of fd 1's slot and breaks
`cmd &> a > b`.

## A statement of redirections **is** a command: gate on the loop's own predicates plus the here-doc-operator arm (task #303)

`>f` reported `failed to resolve command path: ">f"` at rc 1. POSIX #2.9 makes
a list of redirections with no command word a **command**: the redirections
apply, the shell's descriptors come back, the status is **0**, and **no fork**
happens. The parse gate (`parse/command.rs`) calls
`parse/command/redirect_first.rs::leads` right after `envassign::prefix_len`,
and `build` constructs a `CommandLine` with an **empty** command word;
`run/cmd.rs` runs that shape in-process through `redirect::Scope` (the `: >f`
machinery, so a failed open fails the command rc 1 with the fds put back) and
`child/run.rs` has the matching arm for forked pipeline stages, placed
**before** the `$_` send because the child's `$_` dies with the fork (the
arm's `$_` rule is at the end of this entry: bash does **not** leave `$_`
alone).

**The load-bearing shape is the loop's own predicates plus the here-doc arm —
one disjunction, in the loop's order.** The gate fires on the raw word-0 token
through the **same predicates the collection loop uses** (`parse_bg_redirect`,
`parse_here_string`, `parse_redirect`) with task **#345**'s here-doc arm
(`is_operator`) as a member, so it inherits every operator-quoting gate and
adds no operator vocabulary. The `specs.is_empty()` branch that used to
**replace** the predicates for a statement carrying a here-doc body was
over-broad, and task **#488** deleted it: a here-doc body behind word 0 no
longer closes the gate for an operator that **carries its operand** —
`>f <<EOF` and its siblings `>x <<EOF`, `>>x <<EOF` and `>| x <<EOF` are
redirect-only commands at bash's rc 0 with the operand created. The surviving
guards are the **bare** operator words (`> <<EOF`, `>| <<EOF`), which now
report the loop's own parse error, not the operator-word report. Pins
`tests/redirect.rs::a_heredoc_only_statement_is_a_redirect_only_statement`,
`parse/command/redirect_first/tests.rs::the_gate_fires_on_a_heredoc_word_zero`,
`parse/command/redirect_first/tests.rs::a_bare_operator_without_operand_keeps_the_parse_error`
and
`tests/heredoc.rs::a_heredoc_word_in_another_owner_family_keeps_its_reading`
(word-list, `case` pattern and subshell rows, each kept as measured by its own
owner). The tail collector moved into `parse/command/collect_tail.rs` with one
added parameter, `word0_slot`: the **first** plain word becomes the command
word (`>f g` runs `g` with the redirect), every other word is an argument — a
move, not a copy, so `finish_command`'s behavior is byte-identical.

**The run-side guard is `command_quoted == false`, and it is not decoration.**
It is the only thing that distinguishes the parser-built empty command from a
**quoted** empty word 0 (`"" >f` — bash 127, and the redirect still applies,
so the file is created) and from an **expanded**-empty word 0
(`command_word::with_fields` sets `command_quoted: true`, the family **#426**
owns). A guard on `command.is_empty()` alone turns `"" >f` into rc 0.

**Persistence is a deliberate skipped restore — of the shell store only.**
`run_env::apply` is applied, the scope runs, and the `EnvSave` is **not**
restored: bash keeps `VAR=x` from `VAR=x >f`, because there is no command for
the prefix to scope to. POSIX 2.9.1 adjusts "the shell variables but not the
execution environment", so the exports the apply **added** are put back after
the scope by `run_env::drop_new_exports` (`run_env/shell_local.rs`): the arm
keeps the `strings` store and the `ifs` field, plus every name already visible
to a child — an `exports` entry, or a row of the inherited `environ` the env
filter allows, the same predicate `exec/environ.rs::export_entry` applies so
the two cannot drift. The drop lands **after** the scope because a redirect
target is expanded inside it (`VAR=x >$(printenv VAR)`). Two rows must not
regress: `export VAR=y; VAR=x >f; printenv VAR` answers `x` and
`HOME=y >f; printenv HOME` answers `y` — the apply updated an export that
already existed instead of adding one. Pinned by
`safe/fdshell/tests/redirect.rs::a_prefix_on_a_redirect_only_statement_stays_shell_local`
and the `drop_new_exports` pins in `safe/fdshell/src/run_env/tests.rs`.

**Inheriting a parser's vocabulary inherits its divergences — measure the
inherited rows, not only the fixed ones.** `>>&x` is a path redirect in
fdshell's loop (`>>` with the operand `&x`, the same reading `echo a >>&x` has
always had), so the gate makes it an rc-0 redirect-only command while bash
rejects the word outright (rc 2). Pin the inherited shape with the bash
reference beside it. Two more measured rows that read as fixes and are
divergences: `>f <nofile` creates **no** file here (every target is opened
before any is applied — the all-or-nothing rule `: >f <nofile` has always had)
where bash leaves `f` behind, and a `%tag>%name` capture word on a
redirect-only statement is dropped (nothing is launched) at rc 0 while bash
reports job-control noise. A `%o`-style word is not a capture operator at all,
so it is the command word — the capture arm's `None` branch shares the
plain-word arm.

**A pin of the old behavior is part of the fix's blast radius.**
`tests/herestring.rs::prefixed_here_string_at_a_run_start_is_a_redirection_only_command`
pinned `3<<<x` as the command word; the io-number form is a redirection token,
so the row became
`prefixed_here_string_at_a_run_start_is_a_redirection_only_command` (rc 0, and
`3<<<x; cat <&3` is rc 1 from the **trailing** command, which is exactly
bash's row). Re-measure every name that mentions the old rule, and update the
owner lists that name this task (`POSIX_COMPATIBILITY.md`, `tests/heredoc.rs`,
`tests/redirect.rs`) in the same commit.

**Task #426 took the expanded-empty family and made it the same arm** (POSIX
#2.9.1): a word 0 whose expansion produces **no field** — `$(true) >f`,
`false >f`, `$unset >f`, `set --; "$@" >f` — is bash's *omitted* command name,
so the arm applies the redirections, launches nothing, and answers with **the
status of the last command substitution performed, 0 when none ran**. The
`command_quoted` clause above stays load-bearing: `with_fields` sets the flag
for anything an expansion produced, so `!command_quoted` is the parse-shape
half only, and the zero-field half arrives as a `ShellState` scratch pair —
`word0_vanished` + `last_substitution` — because `expand`'s `Cow<CommandLine>`
return cannot carry it ("Keep execution-context counters in `ShellState`, not
threaded parameters"). Both fields reset at the top of `command_word::expand`,
i.e. per command and per pipeline stage, and the reset is load-bearing in
**both** directions: `$(false); $unset; echo rc=$?` answers 0 only because the
earlier substitution is forgotten, and `$(false) >f; $(true) >g` answers 0
only because the *last* one wins. A *quoted* empty expansion (`"" >f`,
`"$(true)" >f`) yields one empty field, so it stays a lookup — bash 127
against fdshell's rc 1 — and the clause is what keeps it there.

**The status rule needs the substitution child's exit code.**
`cmd_subst::run_and_capture` reaped its child and threw the `WaitStatus` away
("exit code irrelevant"); the reap site is the one path both `$( … )` and
` … ` share, so it records the status in the scratch slot and the child exits
with its script's status — the only way a `$(false)` in word-0 position can
report 1. Task **#533** was the general rule that paragraph deferred, and it
is written at the **same site**: the reap records the status as the shell's
`$?` the moment the substitution completes, left to right inside a word,
because bash's update happens at completion time — `echo "$(false) $?"`
answers ` 1`, `echo "$? $(false)"` answers `0 `. The two `$?` renderers stay
untouched (they already read `last_status`), and the slot's `None` is the only
thing that can answer "none ran → 0": that answer is the **bare assignment's**
POSIX #2.9.1 decision (`run_dispatch::state::finish_assignment`), not the
renderer's, so both halves land. A statement whose own command or builtin runs
takes *that* status — bash's `local x=$(false)` and `export x=$(false)` rows
stay 0.

**An assignment statement never reaches `command_word::expand`**, so the
per-command scratch reset needs a per-statement twin at the top of the
statement dispatcher. Only a substitution the **parent** ran can leak into the
next statement — an argument-position one is reaped by the child that launches
the command, into the child's own copy of the state — so the reset's kill
tests are the parent-side shapes: `x=$(false); y=1; echo rc=$?` → `rc=0` (both
spellings) and the omitted-name arm's `$(false); x=1; echo rc=$?` → `rc=0`;
delete the reset and both answer 1. Pins:
`tests/cmd_subst.rs::a_command_substitution_updates_the_exit_status` (the
family, every row bash-measured),
`cmd_subst/tests.rs::the_reap_records_the_substitution_status`,
`state/tests.rs::the_word_scratch_is_per_command`, `tests/last_arg.rs` (the
`$_` half) and `src/tests/run.rs::the_substitution_scratch_is_per_statement`.
The `&` row cannot move here — the backgrounded **assignment** is a job (task
**#705** closed owners **#352**, **#353**), so the substitution runs in the
child and `$?` after the `&` is the async 0 while `wait $!` reports the job's
own status; pinned by
`tests/async.rs::a_backgrounded_assignment_reports_the_job_status`.

**The arm must not swallow an async statement.** A `&` job is a fork in bash
too, so the gate says "not background" (`bg_force`/`pidvar`) and the forked
job runs the arm through `child/run.rs`; the pid-var spelling `&>&x` is
registered under its name. Both are pinned as a family
(`an_ampersand_operand_follows_the_loops_own_vocabulary`, `tests/heredoc.rs`).

**The per-stage reset means only the last stage's word still knows it
vanished**: the parent expands every stage's word 0 before forking any of
them, so a stage's state copy holds the *last* stage's values — which is
exactly the stage whose status the pipeline reports (task #381).
`cat | $(false) >f` is full bash parity at rc 1, while `$(false) >f | cat`
answers bash's rc 0 but keeps fdshell's lookup message: the measured residual,
pinned on rc only.

**Correction, measured against bash: bash sets `$_` to the empty command
name** for this arm — which is what
`tests/last_arg.rs::plain_assignment_clears_last_arg` has always pinned for
the assignment arm — so the arm clears it; both spellings are pinned by
`tests/last_arg.rs::the_omitted_command_name_clears_last_arg`.

**Pins of the old rule moved:**
`word0_empty_expansion_consumes_the_next_field` split its loop — the quoted
`"$(true)" echo hi` keeps the message, the unquoted `$(echo )` row is silent
rc 0; `empty_dollar_at_alone_in_word_zero_reports_the_empty_name` became
`empty_dollar_at_alone_in_word_zero_omits_the_command_name` (bash prints
nothing at rc 0); `word0_deep_nesting_is_bounded`'s depth-101 row answers
**0** with no report, because past the cap no substitution runs to record a
status — bash, which has no cap, answers 127 through its own lookup, and
*under* the cap the status now travels up the chain, which is how bash's 127
travels. New pins:
`command_word/tests.rs::only_a_vanished_word_marks_the_name_omitted` (both
sides of the flag), `state/tests.rs::the_word_scratch_is_per_command`,
`cmd_subst/tests.rs::the_reap_records_the_substitution_status`,
`tests/redirect.rs::a_word_that_expands_to_no_word_is_the_omitted_command_name`,
`tests/cmd_subst.rs::the_omitted_command_name_reports_the_last_substitution_status`.

**The shared collectors answer for the *statement* detectors now (task
#181).** `unset`, `umask` and the assignment form read their operands out of
them, so a word that *begins* with an unquoted operator byte is a redirection
and the operand scan must stop there: taking it as data is what makes
`umask 022 > f` the second-operand error and `unset > f` an empty name. The
classifier is `parse/statement_redirect.rs`, run by both statement detectors
and by the assignment collectors; it answers through the owners' own parsers —
`parse_bg_redirect`, `parse_here_string`, `parse_redirect`, in the order the
words are written — and stops at the `;` that ends the statement's token list,
so it adds no operator vocabulary of its own. Its arm list is exactly the
owners the statement path can execute: the here-doc arm is **not** on it,
because a here-document body is collected at the parse layer, which these
detectors never enter, so `umask <<EOF` and `umask 022 <<EOF` stay the operand
grammar's own errors at rc 1 where bash feeds the body at rc 0 — measured and
documented in the README, not an oversight. Rule: a word-consuming statement
parser consults the shared classifier before it takes a word as data, and
every arm it cannot run is pinned as the divergence it is. The collector's
caller contract is part of the rule too: **the open word-0 slot takes an
assignment-shaped word into the scoped prefix** (POSIX #2.9 — `x=1 > f y=2`
applies both assignments), so `word()` asks `envassign`'s own judgement before
filling the slot and leaves the slot open for the next word; with the slot
already closed, an assignment word is an ordinary argument. Both answers are
pinned at the collector's own granularity.

**The array-assignment arm is such a parser too, and its ordering is the
opposite of the block executors' (task #612).** Outside a region the arm asks
the same owners per token, so `A=(1) >f` is its statement with a redirection
instead of a word that ends its claim — the `Cmd` walk it fell into ran `)` as
the command word, so even a *successful* open answered `")" not found` at rc
1. The run applies the assignment, finishes it, and **then** opens the scope:
a failing open keeps the array at status 1 (`A=(1) >d` → `[1] rc=1`, bash
5.3.20), the ordering `run/cmd/gate.rs::run_name_omitted` already gives the
scalar arm. The block executors open **first** and the body runs inside —
their body needs the scope, an assignment needs nothing from it — so the two
orders are not a contradiction, and the conversion stays in
`run/failing.rs::pass` because a bare assignment is not special. A here-doc
tail is not on the classifier's arm list, so it keeps its measured reading.
The in-region `>` no longer stays an element (task #778): `absorb` now asks
`def_at` before pushing, and a `Some` answer is `ArrayLiteralRedirect` at rc 1
— the same parse-error class as the unclosed region — while the declaration
surfaces keep the element-or-redirect divergence, because `collect_tail`
strips redirects into `CommandLine.redirects` positionally before any
intercept sees the operands, so an in-region `>` there is indistinguishable
from a legitimate trailing `declare -a m=(1 2) >f`.

**The `%`-namespace assignment forms are such a parser too, and they take the
block executors' order (task #709).** `%v=%x`, `%v=%arr[N]`, `%v=[]` and
`%v+=%x` are word-0-only detectors: the statement was claimed from word 0
alone, so a redirect word in the tail was dropped and nothing was opened
(`%v=%CWD > a` created no `a`). Their tails go through the same classifier,
keeping only the redirect list — the arm keeps its word-0 claim, so trailing
**data** words stay dropped. The open is **first**, the handler runs inside it
and the fds come back at the statement's end: `x=1; %v=%x > a` creates `a`
empty before the `fd variable not set` report ends the script, because the row
that matters is the redirection happening at all, not the copy succeeding. The
array arm's apply-first order is forced by *its* measured row (`A=(1) >d` →
`[1] rc=1`); the `%` forms have no such row, since bash reads the word as a
job spec, so the family shape — the statement detectors this classifier was
built for — wins. The conversion stays in `run/failing.rs::pass` at the
dispatch arm, a bare assignment not being special, and the `%`-namespace
message itself is the accepted divergence that design owns: only the
redirection lands here.

Pins: `safe/fdshell/src/parse/tests.rs`
(`an_unset_statement_carries_its_words_and_its_redirect`,
`an_unset_statement_keeps_the_written_order`,
`an_umask_statement_carries_its_operand_and_its_redirect`),
`parse/detect_keyword/tests.rs`
(`the_owners_mask_gate_answers_for_both_statements`), the arm tables in
`parse/detect_keyword/unset/tests.rs` and
`parse/detect_keyword/umask/tests.rs`, and
`parse/command/collect_tail/tests.rs` (the three slot answers). End-to-end
rows: `tests/redirect_scope.rs`, `tests/umask.rs`, `tests/unset.rs`,
`tests/env_assign.rs`. The array arm's rows: `parse/array_literal/tests.rs`
(`a_trailing_redirect_is_the_arm_s_own`,
`a_spaced_operator_takes_its_operand`, `a_dup_operator_keeps_its_target`,
`a_quoted_operator_word_stays_word_data`,
`a_redirect_word_inside_a_region_is_the_arm_s_own_report`,
`a_quoted_or_glued_in_region_word_stays_an_element`) and
`tests/redirect.rs::failing_open_fails_the_command_and_continues`. The
in-region rows end-to-end: `tests/arrays.rs`
(`a_redirect_word_inside_a_region_is_a_parse_error`,
`an_in_region_redirect_creates_no_file`) and the declaration-surface
divergence,
`tests/declare.rs::an_in_region_redirect_on_a_declaration_surface_stays_the_commands`.
The `%`-fd forms' rows: `parse/tests.rs`
(`test_assign_fd_carries_a_trailing_redirect`,
`test_assign_fd_spaced_operator_takes_its_operand`,
`test_assign_fd_dup_operator_keeps_its_target`,
`test_assign_fd_combined_operator_is_a_combined_open`,
`test_assign_fd_quoted_operator_word_stays_word_data`,
`test_assign_fd_redirect_after_a_separator_is_not_its_own`,
`test_fd_assign_forms_carry_the_statement_redirect`) and
`tests/redirect.rs::fd_assign_forms_apply_their_redirections_and_restore`.

## A redirect source's access mode must be enforced by a fresh open file description at export (task #325)

`dup`/`dup2`/`fcntl(F_DUPFD)` copy a descriptor **inside** one open file
description, and the access mode is a property of the description, so no clone
in the redirect path can make a read/write source refuse writes. fdshell's
here-doc/here-string body is a memfd (memfds are always RW), so the descriptor
the redirect opened was writable: `exec 3<<<x; echo hi >&3; cat <&3` wrote
`hi\n` over the body at offset 0 and left the shared offset at EOF, so the
read back printed nothing — silent data loss in the shell's own fd table,
where bash opens its source read-only and reports
`echo: write error: Bad file descriptor` with the body intact. The rule: the
arm that **creates** a source fd picks the mode with a new open file
description, before the clone/export. `LocalFd::reopen_read_only`
(`unsafe/sys/src/localfd/reopen.rs`) re-opens `/proc/self/fd/N` with
`O_RDONLY` through `openat2::open`; measured on Linux 7.3.0:

- the re-open is a fresh description, so its offset starts at 0 independently
of
  the source fd's offset — which is why both redirect arms dropped their now
  unobservable `lseek(0, SEEK_SET)` (LESSONS: "Re-deriving an already-set flag is dead code with equivalent mutants");
- `write` on the re-open fails `EBADF` (bash's diagnostic) and so does `write`
  on a `dup` of it: the mode travels with the description, which is what makes
  `exec 4<&3` share fd 3's refusal;
- `/proc` reopening does **not** restrict the mode by itself — `O_WRONLY` on
the
  same memfd succeeds — so the caller must ask for the mode it exports with,
and
  the wrapper takes no mode parameter at all;
- `F_SEAL_WRITE` is **not** the mechanism: sealed writes fail `EPERM`, so the
  report stops matching bash ("Operation not permitted" versus "Bad file
  descriptor"), and `MFD_ALLOW_SEALING` would be an open flag whose only
  consumer is a seal.

`O_RDONLY` goes in alone, never inside a `|` expression, so the flag
expression carries no unkillable operator
(LESSONS: "`|` on disjoint bit flags produces equivalent mutants").
The source still takes the minimum of every export target — the re-open
changes only the mode, and the `try_clone_above` clone is still what `dup2`s
onto the target
(LESSONS: "A heredoc source must be allocated above every export target, the target included").
Cost, accepted: `/proc` becomes a runtime dependency of here-docs and
here-strings, and each one holds one extra fd for the length of the redirect
(the writable memfd dies at the return).

The magic-path redirect's outcome on such a descriptor is decided by the
**backing**: a regular inode takes the operator's `O_TRUNC` and writes at
offset 0, a pipe ignores `O_TRUNC`, appends, and shares its offset per stream
— so `>` onto a here-body fd diverges while `>>` is parity, and the parity row
is the proof the direction rule and the open rule are both intact.

Pins: `memfd.rs::reopen_read_only_hands_back_a_fresh_fd_at_offset_zero`,
`reopen_read_only_refuses_writes` (the errno, the dup, the surviving body),
`redirect/resolve/tests.rs::here_string_source_refuses_writes` and
`here_doc_source_refuses_writes`, and the integration rows
`tests/herestring.rs::here_string_source_refuses_writes_and_keeps_the_body`,
`here_string_write_failure_sets_the_status`,
`here_string_offset_survives_a_refused_write`,
`tests/heredoc.rs::heredoc_source_refuses_writes_and_keeps_the_body`,
`heredoc_write_dupe_refuses_writes`,
`tests/redirect.rs::dev_fd_target_on_a_here_body_fd_writes_through_its_backing`
and `dev_fd_target_on_a_regular_file_backing_reaches_parity`.

## An attached `%var` target is a mask-gated rule: the parse layer, the operator gate and the bare-operand guard state one quoting rule

POSIX #4.1 removes quotes after tokenization, so the attached fd-variable
target — the `%` right after the operator — names a descriptor only while that
byte is **unquoted** (task #329; `>"%v"` is the file `%v` in bash). The rule
has three call sites and gets ONE predicate,
`parse/redirect.rs::fd_var_operand(operand, mask, at)`:
`parse/redirect/attached.rs` (the `%` arm, below the hoisted `path_offset`),
`parse/bg_redirect.rs` (the `&>`/`&>>` source decision,
`path_offset == op_end`), and `parse/redirect_op.rs` (the `>>` reject, where
the operand's first byte is index `1` of `after_mask`, i.e. `after_op[1]`). A
byte-identical private duplicate at any site is the drift #323 named
(LESSONS: "A bare redirect operator token takes the next token as its operand")
and an equivalent-mutant source. The mask index `at` **is** `path_offset`, the
same offset `path_word::suffix` slices the word, its mask and its spans with
(LESSONS: "Slice the word vector, its quote mask"). The off-by-one killers pin
both directions: `>%v"w"` → `Var("vw")` (a gate reading the byte *after* the
`%` sees the quoted `w` and wrongly yields a path) and `>"%v"x` → `Path` with
a quoted first mask bit (a gate reading the operator byte at index 0 wrongly
yields a var). A missing mask bit pads to *unquoted* (the house idiom, shared
with `quoted_bytes` and `scan::heredoc::op::operator_word`), so a short mask
degrades to today's text rule — pinned, and no site may flip it to
pad-to-quoted.

The fix needs no word-path change and must not get one "for symmetry": a
quoted `%v` lands as a `RedirectSource::Path` word, and the target's expansion
gate — `substitute/surface.rs::has_trigger(bytes, PercentArm::Off)`, called
from `redirect/open/target.rs` (commit 2a74c348 collapsed the old
`substitute::target_trigger` pair) — **excludes `%`**, so even a bound `%v` is
no more expanded in a target than bash expands it —
`tests/redirect.rs::a_bound_fd_variable_does_not_capture_a_quoted_target` pins
the parity; removing that gate creates `a<fd>`-shaped names and re-opens
#371's leak. Quoting is the escape at **both** layers (task #252 closed): a
bound `%name` inside quotes stays literal at the word layer, as bash, and the
**redirect target** goes one step further — the `%` arm is off for the whole
surface (task #371), decided once at the surface's entry point and threaded
to the arm as data. One rule per layer, stated once in the README's
fd-variables section and in POSIX_COMPATIBILITY "`%` is a file descriptor
namespace".

The measured asymmetry: the **dup** arm `2>&%var` (`parse/fd_dup.rs`) stays
mask-blind. bash answers `ambiguous redirect` rc 1 for `2>&%v` **and**
`2>&"%v"` — with an io-number a `>&word` operand is never a file name — so
quoting offers no file-word escape, and gating the arm would turn today's
rc-parity row into fdshell printing the word at rc 0. Without an io-number
bash's file-word rule does reach the dup — `>&%v` creates the file `%v` at rc
0 — and the `%` arm answers first there too (task #461). Non-arms, pinned so
nobody re-litigates them: `\%` needs no rule (the token text starts with `\`,
the text rule never fires); `> ""%v` stays fdshell's parse error where bash
creates `%v` (an empty quoted region contributes no bytes and no mask bit, as
#323's `> ""&f`); `> %`/`>%` (empty name) stays `fd variable ''' is not set''`
where bash creates `%`; `>>%v` keeps its `InvalidRedirect` arm (bash appends
to the file `%v`) while `>>"%v"` became the append — same predicate, and its
empty-tail half stays quote-blind.

Pins:
`parse/redirect/attached/tests.rs::quoted_percent_target_is_a_path_not_an_fd_variable`
(the pairs, the mask-offset asserts, the mask-blind dup rows),
`parse/redirect_op/tests.rs::append_rejects_the_fd_var_target_only_while_unquoted`
and `the_other_operator_tails_are_unchanged`,
`parse/bg_redirect/tests.rs::quoted_percent_target_is_the_combined_path_word`
and `the_unquoted_var_and_pidvar_arms_are_unchanged`, and the filesystem rows
`tests/redirect.rs::attached_quoted_percent_target_creates_the_plain_file`,
`quoted_clobber_target_carries_the_noclobber_rule`,
`quoted_combined_target_takes_stdout_and_stderr`,
`quoted_read_target_opens_the_plain_file`,
`unquoted_percent_targets_stay_fd_variable_lookups`,
`the_dup_percent_target_stays_mask_blind`,
`a_bound_fd_variable_does_not_capture_a_quoted_target`,
`the_empty_pair_and_the_bare_percent_stay_documented_divergences` — each at
the **filesystem**, per the #264 entry.

## A word-0 redirection operator is a **three-layer** rule: the byte site gate, the token index and the parse gate open together (task #345)

POSIX XCU 2.1 `simple_command = [NAME=value …] REDIRECT… [word…]` has no
mandatory command word, so a `<<` / `<<-` written as a statement's **first
word** is a redirection of a **redirections-only** statement: the body feeds
the *empty* command's stdin, the statement is silent, rc 0, and the io-number
form (`3<<T`, `0<<T`) opens the descriptor it names. That is task #303's rule,
extended to the here-doc operator — and it lives in three places that must
open **in one step**:

- the **byte site gate**, `scan/heredoc/ops.rs::opens_word` (a `<<` is an
  operator site at a run start, after a word break, or behind a pipeline `|`);
  - the **token index**, `parse/heredoc/operator.rs::is_operator` +
  `operator_indices` (the scan starts at index **0**: no `i != 0` skip, no
  pipe-predecessor bail); - the **parse gate**,
  `parse/command/redirect_first.rs::leads()` (the loop's own predicates, in
  the loop's own order, with the here-doc arm as a member: the gate recognizes
  exactly what the loop consumes. Task **#488** removed the spec-count branch
  that used to **replace** them whenever a body was collected — the branch was
  over-broad, it refused an operator word carrying its operand).

**The operator count is the region contract between the scan layer and the
parse layer.** Opening one layer alone shifts the body-region allocation: with
only the parse gate open, `cat&&3<<T` + body + `T` reported
`here-doc: missing terminating delimiter line 'T'` — the **part window**
counted 1 operator and the **physical line** counted 0, so the part asked for
a region the line never claimed
(LESSONS: "A region window and the skip derived from it are one pair"). Rule:
change the count at **both** levels in the same commit and run the
`operator_count_*_agree` pairs (`parse/heredoc/tests.rs`) before anything
else.

**Do not add a window-local io-number arm.** The temptation at the byte layer
is to let a window look back so `3<<T` at a window start reads as an io-number
(`cat&&3<<T`). A per-window io rule diverges from the line-level count and
breaks the glued-pair invariant (every counting window is a sub-window of the
line's window — `regions.rs`). The glued spellings are **three signatures**:
the word-glued `x<<EOF` is word data at both levels (the tokenizer never
splits a word at an operator byte), so its lookup fails rc 1 and the body
stays free, pinned. The `&&`-glued word-0 spellings (`cat&&3<<T`, `true&&<<B`)
count 0 on the physical line (`&`, `(`, `<`, `>` are word bytes for the
tokenizer; `;`, `\n`, `)`, space and tab are word breaks) and their two
members diverge from their cond part windows **differently** (the cond
splitter cuts the part right after the `&` of the glued pair; both members
report the **false** `here-doc: missing terminating delimiter line` — the body
*is* present and terminated — rc 1 where bash is rc 0, pinned as measured in
`tests/redirect.rs::a_heredoc_word_zero_keeps_its_owner_guards`):

- **Chevron `true&&<<B`**: the part `<<B` opens **on the operator**, the
  window-relative `run == from` arm of `opens_word` opens the site gate, and
  the window counts 1 where the line counts 0 — a byte-vs-byte mismatch (the
  window-start arms pinned by
  `scan/heredoc/ops/tests.rs::window_end_is_exclusive`), and the part asks for
  a region the line's list never claimed. Owner: the **glued-pair family**
  (the window must report the physical line's word-start status, i.e. the cond
  splitter cutting at a word boundary for a glued pair). - **Io-number
  `cat&&3<<T`**: the part `3<<T` opens on the **digit run**, `io_prefix`
  rejects it and `opens_word` is false at the chevron, so the byte layer
  reports 0 in the window **as on the line** (pinned by
  `scan/heredoc/ops/tests.rs::io_number_prefixed_operators_carry_their_fd`) —
  it agrees with itself. The 1 comes from the **token** level:
  `cond::part::reconstruct` hands `run_one` the part text `3<<T` and
  `parse/heredoc/operator.rs::is_operator` / `operator_indices` start at index
  0 — a byte(0)↔token(1) disagreement: the parse layer expects a body the byte
  layer never allocated, while the part asks for **no** region
  (`cond::parts::take_bodies` takes 0). Owner: the **byte/token word-0
  agreement for a part whose text begins with an io-number operator** — the
  glued-pair word-boundary cut changes nothing for this member.

**Measure a position-dependent shape with its real prefix.** The
bare-separator scripts that read like the shape are bash syntax errors *for
the separator*: `; <<EOF`, `&& <<EOF`, `| <<EOF`, `& <<EOF` as a script's
first line are bash rc 2 (`syntax error near unexpected token`), while
`echo a; <<EOF`, `true && <<EOF`, `cat | <<EOF`, `echo x & <<EOF` are bash rc
0. Every one of those rc-2s is a leading-separator artifact, not a here-doc
rule, and a "bash is rc 2 → keep rc 1" decision taken from such a script is a
**fake divergence**. Re-measure with a real command in front before writing
any divergence bullet.

The **guards** of the family must not start succeeding: `<<EOF` with **no
body** is the end-of-file shape of task **#364** now (both shells warn and run
at rc 0 — the pins assert the warning); a `>`-led statement keeps its own rc-1
reading for the **bare** operator words `> <<EOF`, `>| <<EOF` (bash rc 2),
whose report is now the collection loop's own parse error — the same one
`cat >| <<EOF` gives; and the **glued** word keeps its lookup rc 1 with the
body free. Task **#488**: `>f <<EOF` **is** the family because `>f` alone
already is (entry above) — a spec count is not a predicate; `leads()`'s
disjunction of the loop's own predicates answers it.

Pins:
`tests/redirect.rs::a_heredoc_only_statement_is_a_redirect_only_statement`
(every position: run start, cond part, block arm, group, pipeline stage,
io-number, `&`, the persisting `NAME=` prefix),
`…_with_a_word_runs_that_word`, `a_heredoc_word_zero_keeps_its_owner_guards`,
`tests/pipeline.rs::heredoc_only_stage_is_a_redirect_only_stage`,
`tests/heredoc.rs::numbered_heredoc_known_divergences`,
`scan/heredoc/ops/tests.rs::word_break_bytes_and_the_run_start_open_the_operator`,
`parse/heredoc/tests.rs::operator_count_counts_word_zero` /
`operator_count_pipe_position_is_an_operator`,
`parse/command/redirect_first/tests.rs::the_gate_fires_on_a_heredoc_word_zero`
/ `a_heredoc_operator_without_a_body_never_reaches_the_gate`,
`tests/heredoc.rs::a_heredoc_word_in_another_owner_family_keeps_its_reading`
(task **#488**: the three shapes whose here-doc word sits in another owner's
position, pinned as measured, with the with-operand rows in
`tests/redirect.rs::a_heredoc_only_statement_is_a_redirect_only_statement`).

**Renaming a pin is a LESSONS.md edit.**
`python3 tools/lessons_check.py --check` gates a dangling heading citation and
an unresolved `<file>.rs` **path**; the `::ident` rows are **report-only in
this file** and check-fatal in `*.rs` comments (task **#483** extended the
scan to the source tree) — see
LESSONS: "The doc pointer is a dependency the health tool cannot gate".
Deleting a helper folded into `opens_word` by this task breaks citations of
records that *reasoned* about it: add "task #N rewrote this body / renamed
from X" instead of rewriting its measurement.

**The byte scan's "preceding token" test must mirror the token layer's
`i != 0 && prev != |`.**

`scan/heredoc/ops.rs` counted a `<<` only after a *command word* (`seen_word`,
set from `state.word_active`) while `parse/heredoc/operator.rs::is_operator`
counts it whenever a **token** precedes it and that token is not a pipeline
`|`. `is_word_break` ends a word at `>`, `<`, `|`, so a word-seen flag can
*never* express the token rule: re-measured on master, `> <<EOF`, `>| <<EOF`,
`>> <<EOF`, `>& <<EOF`, `<> <<EOF`, `< <<EOF`, `; <<EOF`, `& <<EOF`,
`&& <<EOF`, `( <<EOF`, `>> >& <<EOF`, `> << EOF`, `> <<EOF <<B` (1/2) and
`> <<EOF && cat <<A` (1/2) diverged (byte 0 / token 1 where not noted), while
`<<EOF` (run start), `| <<EOF`, `> | <<EOF`, `>x<<EOF`, `><<EOF`, `> "<<EOF"`,
`# x\n<<EOF`, `\< <<EOF`, `>>x <<EOF`, `cat ; > <<EOF` and the multi-statement
forms `cat <<A ; <<B`, `cat <<A && <<B`, `cat <<A && cat <<B`,
`cat <<A | tr <<B` agreed. The fix is a flag with the token layer's meaning
(`seen_token`), not a wider word rule. The measured shape of the mirror:

- `;`, `&&`, `&` and `(` **are** tokens for the tokenizer, so they set the
  flag: `; <<EOF` is 1 at both levels, `cat <<A ; <<B` is 2. A flag reset at
  `;`/`&&` was measured (task #185's planning worktree) and **rejected** — it
  re-diverges in the other direction (`; <<EOF` 0 vs 1, `cat <<A ; <<B` 1 vs
  2). "Count agreement" pins must be measured against the token layer, never
  against intuition about what starts a statement. - A pipeline `|` never sets
  the flag; the `|` absorbed into a `>|` clobber is operator content of its
  word and is decided by `precedes_pipe`/`parse::redirect::clobber_pipe`,
  never by this flag. - The flag's byte is read **before** `state.advance`:
  the `\<`, `$(`, `((` and quoted-region arms jump 2+ bytes, so a post-jump
  read misses the token of a run that opens with an escape pair (`\< <<EOF`
  counts 1). - Do not derive it from `scan::advance::is_word_break`: it names
  word-enders, and `;`/`&`/`<`/`>` are word-enders **and** tokens. -
  Whitespace never sets the flag, so the pins that kill the `is_token_byte`
  mutants are the **whitespace-leading runs**: `  <<EOF`, ` <<EOF`, `\t<<EOF`,
  `  <<EOF x`, `  <<-EOF`, `   | <<EOF` → 0 at both levels. **Task #345
  inverted this row set**: a word break *and the run start* open a site, so
  all of them are **1/1** and their statements are redirections-only commands
  (rc 0); the kill pins for the byte set moved to the rows of
  `ops/tests.rs::word_break_bytes_and_the_run_start_open_the_operator`. Every
  other pin has a token before the `<<`, so its flag is already set and a
  mutation making *every* byte a token byte (`is_token_byte -> true`,
  `delete !`, `&& -> ||`) cannot be seen there. Pinned in
  `scan/heredoc/ops/tests.rs::redirect_operator_leading_run_counts_the_operator`
  and `parse/heredoc/tests.rs::operator_count_leading_operator_forms_agree`.

Rule: when two layers count the same thing, write the predicate on the layer
that owns the definition (the tokenizer here) and mirror it byte-wise; a
*word*-shaped approximation is equal only on the lines that happen to carry a
command word. The delta is pinned, not "fixed" silently: the line-level count
claims the body region, so a token-leading line now consumes its body and
reports its operator word (`> <<EOF` + body → rc 1 `">" not found`, `; <<EOF`
+ body → rc 1, message `expected command before ';'` since task #487
re-decided this row as the line-leading separator report (bash rc 2 names the
`;` — the message matches exactly; the `">" not found` row stayed #185's own
(both closed)) where master ran the body lines as commands; bash is a syntax
error (rc 2) on all of them (task #185,
`tests/heredoc.rs::heredoc_leading_*`).

## bash's dup-word rule is not one rule: measure each spelling separately (task #461)

`>&word` and `<&word` look like one rule and are not. bash files the word only
for `>&` **without** an io-number (`>&x` creates the file `x`, rc 0); every
spelling with an io-number, and every `<&` spelling, answers
`ambiguous redirect` rc 1 naming the word and opens nothing (`2>&x`, `<&x`,
`3<&x`). Quoting the word is not an escape (`>&"x"` files `x`), a digit run
with any other text is not a number (`>&1x` files `1x`), and a word that needs
an expansion is decided **before** the expansion — the parse site reads the
literal word, which is why `>&$(echo 1)` files `1` where bash dups fd 1 (task
#370). The `%` namespace arm sits in front of both answers, so `>&%v` stays
fdshell's fd lookup where bash creates `%v`.

The reproduction: `bash -c` 5.3.9 against this tree's build,
**one scratch directory per row** — the io-number and the operator byte each
change the answer, so never generalise from one spelling, and a shared
directory hides the file a file-word row created behind the ambiguous row that
follows it. Pins:
`tests/redirect.rs::the_dup_word_files_only_without_an_io_number`, plus the
unit rows in `parse/redirect/attached/tests.rs` and
`parse/redirect/operand/tests.rs`.

The word-split family caveat stands: bash splits a word at an unquoted
operator byte and fdshell never does, so `>&>f`, `>&|f` and `>&-5` are syntax
errors or separate words in bash and **whole** words here — the pins encode
fdshell's own readings and name the divergence.

## The noclobber check rides the opened fd, not the path (task #846)

**Rule:** the `set -C` decision is made on the **opened fd**, never on a
path stat. The exclusive create (`O_WRONLY|O_CREAT|O_EXCL`, mode `0o666`) is
the only probe; on `EEXIST` the target is opened with the direction's flags
**minus `O_EXCL`, `O_TRUNC` and `O_CREAT`** and `fstat`ed: regular → close
and refuse, non-regular → keep. A swap between the attempts can change
*which* file is opened, but no regular file is ever truncated or written
before its refusal — the check and the use are one object. Dropping
`O_CREAT` on attempt two makes a dangling symlink answer the kernel's
`ENOENT` (non-strict) or `ELOOP` → `StrictSymlinkTarget` (strict) instead of
creating the link's target; that divergence from bash (bash refuses via its
exclusive arm) is pinned deliberately, not by accident. The magic-word
resolver runs attempt two alone (an exclusive create on `/dev/fd/<n>` is
meaningless) against the fd state the preceding defs leave. The
`RedirectDirection::noclobber_existing_flags()` mask and the shared
`redirect/open/noclobber.rs::classify` carry this for both routes and the
resolver.

**Why errno alone cannot express bash's rows** (task #480): bash's
`noclobber_open` (`redir.c`) stats before it opens, and the kernel is **not**
lenient: `O_WRONLY|O_CREAT|O_EXCL|O_TRUNC` answers `EEXIST` for a FIFO, a
character device and a pipe reached through `/proc/self/fd/1` alike (measured
with Python and bash 5.3.9). So fdshell must classify the target itself.
Copying bash's `stat()` would import the TOCTOU the project exists to avoid.
A divergence doc that attributes behaviour to the kernel must itself be
measured: the claim "Linux ignores `O_EXCL` for a non-regular file" was wrong.

**Harness coupling:** a unit test must not assert on the type of the harness's
fd 1; it must own the fd it redirects to. nextest's fd 1 is a pipe, so a row
backed by it flipped when the gate matched bash. That row now opens a regular
file in its scratch dir as `/dev/fd/<n>`, and the pipe row builds its own
`pipe2`. The FIFO row stays documented only (its open blocks without a
reader).

Pins: `redirect/open/noclobber/tests.rs` (the classifier arms),
`redirect/open/tests.rs` (the both-route matrix, including the dangling-link
pins), `redirect/resolve/tests.rs` (magic-word regular/pipe classification),
`safe/fdshell/tests/redirect.rs` (`set_c_on_a_pipe_backed_magic_target_writes_through`,
`set_c_on_a_character_device_target_opens_it`,
`set_c_on_a_directory_target_reports_the_errno`,
`set_c_on_a_symlink_to_a_regular_file_refuses`,
`set_c_on_a_dangling_symlink_reports_no_such_file`,
`strict_set_c_on_a_dangling_symlink_reports_the_symlink`), and
`safe/fdshell/tests/noclobber_race.rs` (the concurrent swapper: no
truncation, no write-to-regular ever lands).

## An export dup is only ever created in a forked child (task #503)

`%name` renders the fd variable's **own** number in the process that owns the
fd table; the `dup` into `ExportedFd` belongs to the after-`fork`, pre-`exec`
window (STYLE §5.6). The guard is process identity: `state.shell_pid` is the
startup `getpid()` (`$$`, `state/ctor.rs`), so it equals `getpid()` exactly in
the process that built the state — the shell — and a `fork()`ed child takes
the `dup` branch. POSIX_COMPATIBILITY.md's `%`-namespace row already
documented the answer ("`%name`
expands to the number of the descriptor bound to `name`"); the code matches it
now.

Populating the export cache **in the shell** was the bug. `dup` does not
inherit `FD_CLOEXEC`, so a parent-side dup was CLOEXEC-clear — exactly what
`ExportedFd` means — and every later `exec` inherited it, so an unrelated
subprocess gained read/write access to a shell-private pipe (captured output,
SCM_RIGHTS traffic). Nothing closed the dup either: the per-call cache's drop
does not close an `ExportedFd`, so each evaluation leaked one descriptor,
unbounded toward `EMFILE` (4000 assignments drove the numbers from 4 to 4005),
and two evaluations of one word rendered different text — `a="x %rd"` then
`b="x %rd"` answered `x 4` and `x 6`. Every parent-side surface leaked:
assignments, `for`/`case` words, `set --`, heredoc bodies, here-strings,
function `local`, `eval`, `source`, word 0 and the word-list paths. The forked
paths (`builtin`-call args with a redirection, `$(…)` args) are the design and
are unchanged.

Two consequences are user-visible. A rendered number now names the fd
**variable's** descriptor, so `unset %name` invalidates a number printed
earlier — the leak used to keep it alive. And `exec`/`become` replace the
shell **without** a fork, so they hand over no descriptor: the word they carry
is the variable's own number, that descriptor is CLOEXEC, and the exec'd image
keeps nothing (the pre-fix child gained `4 -> pipe:[…]`); README
"Passing file descriptors to a subprocess" states the window rule.

Pins:
`substitute/tests.rs::the_shell_process_renders_the_fd_variable_s_own_number`,
`substitute/tests.rs::two_evaluations_of_one_percent_word_agree`,
`substitute/tests.rs::in_a_forked_child_the_name_still_names_a_dup` (both
sides of the guard — a test process is un-forked so it takes the shell-side
branch, hence that pin builds its state in the parent and asserts in the
child), `tests/run.rs::a_shell_side_percent_evaluation_opens_no_descriptor`,
`tests/pipeline.rs::a_shell_side_fd_evaluation_is_not_inherited_by_an_exec`
(compare fd-number listings, not inode numbers), and
`tests/fddup.rs::exec_hands_over_no_descriptor_for_a_shell_side_fd_number`,
and
`safe/fdshell/tests/fdcontract.rs::a_number_rendered_in_the_shell_is_only_a_number_to_the_child`
(the receiver's answer for both shapes; note that the assignment surface
renders the fork window's number, and that two variables' renders can
**coincide** — measured — so a number carries no identity, only the object it
names does).

## `exec`'s command-omitted rule does not require redirections, and an alias is no licence to drop an operand rule (task #625)

`exec` with **no operands** — with or without redirections — is POSIX #2.9's
command-omitted rule: the redirections are applied to the shell's own
descriptors, the status is **0**, and the shell continues. Reading `exec` as
merely an alias for `become` does not license handing back `become`'s
missing-argument error: `become` is fdshell's own verb, has no POSIX
counterpart and keeps it, while `exec` had the rule already — for the row
*with* redirections. The guard that demanded a non-empty redirect list sent
the no-operand, no-redirection row down the replace path, where every report
is terminal because that path exists to replace the process image: the shell
printed `missing argument`, exited **1**, and the rest of the script never
ran. bash measures `exec; echo rc=$?` as `rc=0` with the script running, and
`POSIX_COMPATIBILITY.md` keeps the rule that a gap merely not implemented is a
bug, not a design divergence.

Pins: `safe/fdshell/tests/readme_example.rs`
(`exec_no_operands_is_a_no_op_at_status_zero`,
`exec_no_operands_sets_the_status_to_zero_after_a_failure`,
`exec_no_operands_lets_the_shell_continue`, and the `become` control
`become_no_args`), and the redirect row
`safe/fdshell/tests/redirect.rs::space_separated_redirect_after_exec`.

## A raw-word intercept sees `%name` verbatim, so a bound fd variable cannot steal its word (task #678)

fd's fd variables own the `%name` namespace — and `%?` is the `wait` arm's
matched descriptor — so a word like `%sleep` looks like a fd reference in a
job spec. It is one only for the commands whose words go through the
substitution pipeline with the `%` arm **live**: bound to a real descriptor,
`echo [%sleep]` renders the **fd number**, and that is what such a command
receives. `jobs` is not one of them. Its words enter the pipeline through
`substitute_args_percent` with `PercentArm::Off` (task #632), so the job-spec
word arrives exactly as typed and a bound `%sleep` does not steal `jobs %sleep`:
it still matches the job whose command begins with `sleep`, exactly as it does
when nothing is bound. Quoting is therefore not needed for
`jobs` — and for the commands that *do* expand, quoting (`jobs '%sleep'`,
`echo '[%sleep]'`) is the way to keep the word.

The asymmetry is not obvious from either module alone: the resolver in
`safe/fdshell/src/state/jobs/spec.rs` is written against the word it is
handed, and nothing there says whether that word was substituted; the answer
is the per-family `%`-arm policy the dispatch table hands each pipeline entry,
which the `$_` rule already depends on
(LESSONS: "A parent-side intercept's words are a substitution surface: expand before borrowing the state").
Pins: `safe/fdshell/tests/jobs.rs`
(`a_bound_fd_variable_does_not_steal_the_job_spec_word`, with its unbound
control), and for the substitution side the `fddup.rs` rows that render a
bound name as a number.

## A process substitution's descriptor is owned by the process that performs it, and dies with the command (task #19)

The path the region expands to names the pipe end in the process that **ran**
the substitution, so the number follows the export-dup rule
(LESSONS: "An export dup is only ever created in a forked child"): in a forked
child the path names the `dup` that survives the `exec()`; in the shell itself
— the surfaces that expand a word without forking first — no `dup` qualifies,
so the path names the shell's own `CLOEXEC` descriptor and `state/procsub.rs`
keeps it open until the command's boundary closes it. That boundary is the one
that restores the redirect scope
(LESSONS: "The redirect scope restores in reverse apply order, on every exit path"):
the pipes are per-command resources exactly like redirections. bash's
`x=<(echo hi); cat "$x"` — the text survives, the read fails — is the proof of
the rule, and it is why `exec cat <(echo hi)` diverges in fdshell: the
`exec()` closes a `CLOEXEC` end, so the path arrives in a process that no
longer owns the descriptor.

Pins: `safe/fdshell/src/state/procsub/tests.rs`,
`safe/fdshell/src/substitute/proc_subst/tests.rs`
(`the_read_direction_expands_to_a_path_that_reads_back`,
`in_a_forked_child_the_path_names_the_export_dup`),
`safe/fdshell/tests/procsub.rs`
(`an_assignment_keeps_the_text_not_the_descriptor`,
`exec_diverges_because_the_pipe_end_is_cloexec`,
`parent_side_pipes_close_at_the_command_boundary`).

## A digit glued to `&>` is word data in both grammars: bash's io-number needs the operator byte adjacent, fdshell never splits a word (task #314)

`cat 3&>f` does not mean "fd 3". bash's `io_number` is digits **immediately**
before a `<`/`>` byte, so a digit glued to `&>` is an ordinary word in bash's
grammar too, and the whole divergence is its **word split** at the operator
byte: bash files both streams and names the digit word, fdshell hands the
whole token to `cat` and opens nothing. The decision is documentation plus
pins, and a future agent must not "fix" fdshell into fd-N semantics: POSIX has
no `&>` at all, so `3&>` as "fd 3 *and* stdout+stderr" would run `cat` with
**no** argument — fdshell would wait on stdin where bash names `3` — and it
would need exactly the word split this project has ruled out and pinned at
`safe/fdshell/tests/redirect.rs::clobber_inside_a_word_stays_one_argument`,
`safe/fdshell/tests/redirect.rs::the_dup_word_expands_and_the_glued_operator_stays_an_argument`
and
`safe/fdshell/tests/redirect.rs::quoted_combined_operator_bytes_are_an_argument`.

Why one gate is enough: `safe/fdshell/src/parse/bg_redirect.rs` opens with
`strip_prefix(b"&>")`, so a token that does not *start* with the operator is
never claimed and the word reaches the child whole, and the quote mask
(`safe/fdshell/src/parse/redirect.rs::quoted_bytes`) ends an operator at a
quoted byte — so the quote and escape spellings ride the same gate. Every
measured spelling follows from those two gates with no special case: `&>>`,
the `&>%v` capture, the `&>&p` pidvar, the backgrounded row, and the two-word
control `cat 3&> f`, where the operand split leaves both words as arguments.
The spaced operator (`cat 3 &>f`, `echo x 3 &>f`) is the boundary where the
gate does claim the token, and those rows are bash parity. Keep that shape;
the operator's own semantics are elsewhere — do not restate them here, the
section is at its byte budget:

LESSONS: "The `&>` family is one operator, so one open, so one description shared by fd 1 and fd 2 (task #251)"

Reproduction trick: run every spelling in a **fresh** directory for both
shells — the created-set is the discriminator, not the printed text — and
re-measure before pinning, because a task's table goes stale:

LESSONS: "Verify bash's real output before pinning a test, not the task text"

This task's 2026-10 table already was, its headline row claiming fdshell
creates `f` for `cat 3&>f`. Pin the `&`-terminated spelling with `run_cwd` (a
`&` segment does not survive the `cd {dir}; ` prefix), end it with `wait`, and
assert rc plus the listing, never the output ordering:

LESSONS: "A background-job pin must pin the **job record**, never the output (task #326)"

Never close fd 2 in these pins — their answers are external `cat` reports on
the harness's own stderr:

LESSONS: "Closing fd 2 in a test silences the harness"

Pins:
`safe/fdshell/tests/redirect.rs::an_io_number_glued_to_the_combined_operator_stays_one_word`,
`safe/fdshell/src/parse/bg_redirect/tests.rs::a_digit_prefixed_operator_word_is_not_claimed`,
documented at `POSIX_COMPATIBILITY.md`
§"Operators are recognized at word starts".

## A close hidden in a `Drop` is invisible to the cleanup module's audit — close by number and `forget` the stale owner

Task #270's audit filed the stage's own capture pair's parent end as a leak:
`close_inherited` skipped the whole own pair (the `j == i` guard), so the
parent end "leaked for the whole stage". Measured, the steady state was
already clean — `run_child`'s extraction `take()`d the pair out of
`capture_pairs`, and the dropped `_` (parent end) ran `LocalFd::drop`: a
close no audit of `safe/fdshell/src/pipeline/child/close_inherited.rs` could
see, because the module's contract says its values are "never dropped" and
the close happens in a `Drop` outside it. The fix makes the close explicit —
the parent end closes by number for every stage, the own child end stays for
`child_main` — and the extraction `mem::forget`s the already-closed parent
end, so its drop cannot close a number the redirect setup reused
(`safe/fdshell/src/redirect/open.rs` opens at the lowest free fd then re-homes
above `MIN_SHELL_FD`; `safe/fdshell/src/redirect/resolve/fd_path.rs` opens at
the lowest free — the freed parent-end number can be reused before the
extraction's drop fires). Rule: an fd close that must survive an audit
belongs in the cleanup module's numeric-close list; a value representing an
already-closed number is `mem::forget`-ed at the site that takes it out.

Pin: `safe/fdshell/tests/pipeline.rs::builtin_stage_does_not_hold_own_capture_parent_end`
— every stage of a blocked pipeline captures
(`builtin openat2 --flags O_RDWR lock %>%f; builtin openat2 --flags O_RDWR
lock %>%g | builtin flock %f %>%m | builtin openat2 --flags O_RDWR lock %>%h`),
so the guard's every inversion leaks a socket into the blocked stage; the
end-to-end capture success stays pinned by
`safe/fdshell/tests/pipeline.rs::builtin_stage_keeps_own_capture_pair`.

## A const static cannot verify an fd invariant — normalize at first use

`sys::IN`/`OUT`/`ERR` are `const`-constructed `ImportedFd`s, so no
`verify()` can run at construction; a launcher with `FD_CLOEXEC` set on
0/1/2 would silently break the "CLOEXEC clear" invariant every consumer
relies on. The fix is not to trust the launcher but to normalize at
startup: `unsafe/sys/src/stdio.rs::init` calls
`unsafe/sys/src/importedfd.rs::ImportedFd::clear_cloexec` on the three
statics as the first thing `run_main` does, failing fast on a closed
stdio fd. Pins: `unsafe/sys/tests/importedfd.rs::clear_cloexec_clears_set_bit`,
`unsafe/sys/tests/stdio.rs::init_clears_cloexec_on_stdio`.

## A hash pin holds the validated fd, not the name it was found by (task #849)

`state.hash_table` used to cache path **names**, and every exec
re-resolved them: `pinned_path` verify-opened the pinned path and
discarded the fd, then `resolve_path` opened the name again. The
validation happened at pin time and the use at exec time, arbitrarily
later — the one exec surface that still cached a name in a
capability-over-name shell. The entry is now `HashPin { path, fd }`:
a pin produced by a real search/open stores the validated `O_PATH` fd
(`HashPin::validated`), and exec clones it (`try_clone`) instead of
re-resolving; the stored name is display only (`hash`, `hash -t`,
`type`, `command -v`) and is never re-read from the filesystem.
`resolve_path_str` answers an fd pin from the stored name with no
open at all.

Two honest boundaries keep the guarantee exact. The explicit pin
forms (`hash NAME PATH`, `hash -p PATHNAME NAME…`) are measured to
insert with no existence or slash check, so they stay `fd: None`
(`HashPin::name_only`) until a real search validates them — and a
name-only pin keeps today's verify-open-and-fall-back (self-heal)
behaviour. And a validated pin survives unlink/replacement of the
name: the exec runs the pinned inode until an explicit `hash -r` /
re-pin, where bash re-resolves and runs the new file — a documented
divergence (README, POSIX_COMPATIBILITY), pinned by
`tests/hash.rs::validated_pin_execs_the_pinned_inode_after_replacement`
and `::validated_pin_survives_unlinking_the_name`, with the inode
identity unit row in `exec/search/tests.rs`. `prehash` and
`hash name` / the per-name loop store validated pins; `prehash`
upgrades a same-path name-only pin on its first run, which is what
makes the replacement row's first `cap` fd-bound. Pins in `hash_table`
ride `ForkCell` like `%CWD`/`state.fds` — the child's address-space
copy holds its own fd-table entries — so no fork-time clone is
needed, but a pin fd stored by `prehash`/`hash` is raised above
`MIN_SHELL_FD` (`exec::raise_pin_fd`): a low pin fd in the parent
would shift the launch's socketpair numbering (the fd-5 report
channel the `procsub` clobber row pins) and be inherited by the
child. The exec-time clone in `pinned_path` deliberately takes the
lowest free fd like the other arms, so a script-closed 0/1/2 is
consumed by the exec fd before `prepare_envp` dups its env exports. Pins: `safe/fdshell/src/state/hash_pin.rs::HashPin`,
`safe/fdshell/src/exec/search/pin.rs::pinned_path`,
`safe/fdshell/src/launch/prehash.rs::prehash`.
