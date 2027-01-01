# Rust and code design

## `input.get(pos)` is ambiguous when `pos` comes from a trait object
`pos` from a trait method returning `usize` makes `input.get(pos)` ambiguous
(index vs slice). Fix: extract `pos` to local, use `input.get(pos..)` or
`input.get(..pos)`.

## `Iterator::rposition` returns index from start, not from end
`rposition` consumes from the right but returns index from the **start**.
Verify with a small test.

## Use `Iterator::position` with `skip` instead of `find` + tuple destructuring
`.skip(N).position(|pred)? + N` is cleaner than
`.skip(N).find(|(_, t)| pred).ok_or(...)?.0`.

## Don't store redundant length constants in const arrays
Don't pair byte strings with `.len()` values — `kw.len()` is always available.
Avoids maintenance burden.

## `Result::unwrap_err()` requires `Debug` on the `Ok` type
Use `match result { Ok(_) => panic!(), Err(e) => e }` when the Ok type lacks
`Debug`.

## `become` is a reserved keyword in Rust — rename modules
Rename `mod become` to `mod become_cmd` (file: `become_cmd.rs`). Only the
module identifier matters.

## Prefer `Result::is_ok_and()` over `map().unwrap_or(false)`
`result.is_ok_and(|v| pred(v))` vs `result.map(|v| pred(v)).unwrap_or(false)`.

## Shadowing a Ref guard does not drop it — scope it in a block
`let state = cell.borrow(); …use…; let mut state = cell.borrow_mut()…` failed
at runtime with "cannot borrow mutably – shared borrows are active": the
shadowed `Ref` guard lives until the end of the enclosing scope, not until the
shadowing binding. Compile-time borrow checking doesn't catch this (separate
`Ref`/`RefMut` types), so it survives review and clippy. Wrap the
shared-borrow section in a `{ … }` block before the mutable re-borrow (see
`run_set_xtrace`).

## `Vec::with_capacity(n)` + `resize(n, 0)` trips `slow_vector_initialization`
The two-pass zero-fill is denied by the repo's `clippy -- -D warnings`; the
one-pass form is `let mut v = vec![0u8; n];`. In `no_std` crates use the path
form `alloc::vec![0u8; n]` (the crate's `extern crate alloc;` makes the macro
path work without a `use`).

## tokei 14 miscounts every line after a `b'"'` byte literal — quote bytes are `bytes::QUOTE`
The LoC gate (`tools/complexity.py`, tokei 14.0.0) parses Rust, and its parser
reads a `b'"'` byte literal as the *start of a string*: from that line on,
comment and blank lines are swallowed into the "string" and miscounted as
code. `parse/token/step.rs` measured 81 (true ~73) and
`brace_expand/gobbler.rs` 89 (true ~77) purely from this artifact, which had
parked them in the 80–90 band that task #85 cleared. The fix is structural,
not cosmetic: shared quote bytes live in `crate::bytes`
(`pub(crate) const QUOTE: u8 = b'"'`), so the literal exists exactly once, in
a file too small for the inflation to matter, and the scanners match on the
named constant (`QUOTE => …`, `c == QUOTE`). Do not write `b'"'` (or reach for
`0x22`) at scanner use sites: it re-introduces the miscount and silently
re-inflates the file's LoC by every comment/blank line after it.

## A side table that must stay sorted by key and stable within a key needs `partition_point`, not `binary_search_by_key`
When a keyed side table must land an entry **after the last equal key**, the
insertion point is `partition_point(|x| key(x) <= k)` — total (no indexing,
§4.11), stable within the key. `binary_search_by_key` returns an arbitrary
index inside the equal-key block, so it cannot express
"insert after the last equal key", and its `Ok(_)` invites reading a duplicate
key as an error. Rule: when the semantics is "the last entry for a key wins",
the list is a *stable* ordered table; a `HashMap<key, T>` is not equivalent,
because a consumer that zips the table with a parallel vector **by position**
mis-assigns entries the moment two keys collapse. Live user of the rule:
`substitute/origin.rs` takes both bounds of a region with `partition_point`
over `(index, _)` pairs. Predicate mutants of such a predicate: `<=`→`>`
(cargo-mutants generates it) and `<=`→`<` (cargo-mutants does **not** generate
it — it reverses the order among equal keys, so verify it by hand).
**Retired example (task #337):** `parse/bg_redirect.rs::insert_redirect` kept
a command's redirect list sorted by target fd with exactly this insertion, and
the sort was wrong — POSIX #2.5 applies every redirection
*in the order written*, and that order is observable wherever two redirections
touch one fd, so the list is a plain append now. See the entry below for the
rule and its pins.

## A guard duplicated inside the callee is an equivalent mutant
Delete the outer test when the callee already guards the same byte
(CATCHING_MUTANTS rules 11/15), and pin the surviving behaviour. Two sites had
a `b == b'\n'` conjunct whose `==`→`!=` mutant was unkillable; task #477
deleted both, folding each arm onto the callee's answer:

- `cond/boundary`: `heredoc::skip`'s `skip_region` already returns `None`
  unless `line[run_end]` is `'\n'` or the line end. The mutant was missed on
  `master` too (`cond/boundary.rs:19:18`), so it predated task #97. The
  hand-applied mutant re-measured green on the whole `-p fdshell` suite.
- `cond/boundary/gate.rs::gate_end` (task #236): `body::step` reports regions
  only when body and delimiter lines are complete, and its `Skip(resume)` *is*
  the newline ending the last delimiter line. Jumping from a non-newline byte
  lands on the byte the unmutated scan reaches anyway. The mutant survived the
  suite and a 30-shape differential sweep (re-probed by task #466, all 5 076
  tests green; a probe reporting 27 failures was polluted by files an aborted
  mutated run leaked into the crate root, CATCHING_MUTANTS rule 23).

Pins: `cond/tests.rs::gate_end_skips_the_gated_and_list_to_its_separator` and
`cond/boundary/body/tests.rs`.

## `saturating_sub` hides an inverted time delta as a silent zero
`start.saturating_sub(now)` for an elapsed time compiles, passes every test
that only checks the layout, and prints `real 0.00` for a 3-second sleep. The
delta is `now - start`; with saturating subtraction the inverted order is
invisible. Pin the direction with a lower bound on a sleeping statement
(`time -p sleep 1` → `real >= 1.00`), not with a layout-only assertion.
- **Where the decision takes stamps as data, pin the direction as data too**
(task #654): only a pair with a **moving start** separates the subtraction
from an addition — the zero-start boundary rows cannot — pin
`safe/fdshell/src/cmd_duration/tests.rs::the_span_is_end_minus_start`.

## A second table for one fact is how a documented flag goes missing

`options.rs::OPTIONS` carries each option's `set` short flag in its third
field (`(b"noclobber", NOCLOBBER, b'C')`, `(b"ignoreeof", IGNOREEOF, b'i')`),
and `options::flags` prints exactly those bytes for `$-`.
`set_short.rs::flag_bit` kept a **second** table for the same fact — a match
over `e u f v x` — and it was the one `set` consulted. So `set -o noclobber`
worked, `set -o noclobber` put `C` into `$-`, and the flag `$-` advertised was
rejected by the very word that sets it: `set -C` → `set: unknown option '-C'`,
rc 1, where bash enables noclobber; `set -i` likewise. Task #231 deleted the
duplicate: `flag_bit` now asks the table (`options::flag_lookup`), so the
cluster's accepted bytes **are** the table's third field, and auditing every
non-zero one of them is mechanical — it yields `e u f v x C i`, i.e. `-C`
(noclobber) and `-i` (ignoreeof) come for free, as does any flag a later
option adds. `-i` is accepted with fdshell's own meaning where a
non-interactive bash rejects it (`set: -i: invalid option`); that divergence
is documented in the README rather than carved out, because a carve-out would
reintroduce a parser-side list. The diagnostic trap is worth remembering too:
before the cluster parser existed (task #142) a rejected short-flag word fell
through `run_set` and went to the external lookup, so `set -C` under a
relative `PATH` reported `failed to resolve command path: "set"` — a missing
builtin flag surfaces as a *path* error, and the symptom names the command,
not the flag. **Rule:** when two modules encode one fact, make one of them
read the other, and pin the **correspondence** between the two, not each
side's own view —
`options/tests.rs::every_table_short_flag_is_accepted_and_unique` asserts
every table entry with a short flag resolves to its own bit, that no byte is
shared by two options, and that the accepted set is exactly those bytes, so a
table entry the parser would reject fails there rather than in a user's shell;
the observable side is pinned by
`set_short/tests.rs::table_short_flags_are_flag_words` and
`tests/set_opts.rs::short_noclobber_flag_blocks_overwrite`.

## Cargo's incremental cache served a stale MIR body for edited predicates — `[profile.dev] incremental = false` is the fix
While executing task #326 the `fdshell` lib repeatedly compiled the
**previous** body of a small predicate (`scan::bg::is_bg`) while picking up
its freshly edited callees: probe tests printed values that no source version
of the function could produce, and `cargo clean -p fdshell` did not reliably
help. The symptom class: a rebuilt binary behaves like an older revision,
`touch`+rebuild changes nothing, and only a *semantic* edit (negate the
predicate, add a `+2` to an index) proves which body is in the artifact. The
fix is `incremental = false` in the workspace `[profile.dev]` (the crates are
small, the rebuild is ~4 s). Discipline it demands of every agent here:
**verify behavior empirically, not compilation success** — a `cargo build`
that prints `Finished` in ~0.01 s with no `Compiling` line relinked nothing,
so the binary you are measuring is the old one; after editing a lib, measure
the acceptance shape on the binary and, when a measurement contradicts the
source, force the rebuild (`touch` the edited file, check a `Compiling` line
appears) before believing the measurement.

## A tool that skips every `target/` directory mis-resolves source references (task #441)

`safe/fdshell/src/redirect/open/target/` is a real source package (STYLE
§2.9), and `.gitignore` re-includes it because the unanchored `target` rule
hides it — an ignored file is silently dropped from the nix build (AGENTS.md).
A tree walker that skips **every** directory named `target`, the usual
cargo-build filter, reports `redirect/open/target/expand.rs` as missing, and
any gate built on that walk then fails a correct document. Rule: prune the
build directory only at the repository root, never a nested one. Pin:
`tools/lessons_check.py` walks `root` and prunes exactly `root/target` and
`.git`, so its own nested-`target` reference resolves.

## Data-driven descents ride one shared depth cap (`depth.rs`)

A descent whose depth is a property of the **data** — the arithmetic
evaluator/parser, `test` expressions, brace expansion — cannot ride the
`ShellState` counter
(LESSONS: "Keep execution-context counters in ShellState, not threaded parameters"):
these sites have no state to ride, so they share `depth.rs::MAX_DATA_DEPTH`
and one guard call. The bounds are the rule: above the pinned-legal nesting
(100 — `nest.rs`, `arith/var.rs`), below the lowest measured crash depth (2
200, brace expansion), so the cap bites on hostile input only.
LESSONS: "Recursive glob_match caused stack overflow on long inputs" says
*prefer* iterative; for these descents the accepted shape is the cap, because
the recursion is a precedence-climbing/mutual one whose side-effect order must
not move (arith short-circuits, `update` pre/post, the brace cross-product
order).

One guard, one boundary-test family, one pin per site. The boundary pins are
**integration** tests on purpose: a unit test's thread stack is too small to
*reach* the cap, so a deep pin there would be the thing that overflows. Where
a guard sits at a production's entry, the boundary is one input level early
(the parser's own level counts) — pin the measured boundary, not the intended
one.

Pins: `depth/tests.rs::at_the_cap_the_closure_runs`,
`depth/tests.rs::past_the_cap_the_guard_reports`,
`tests/arith.rs::arith_flat_chain_from_data_is_capped`,
`tests/arith.rs::arith_paren_nesting_is_capped`,
`tests/test.rs::nested_groups_and_negation_chains_are_capped`,
`tests/brace_expand.rs::deep_nesting_reports_the_depth_cap`. README "Security"
states the rule for users.

## A predicate whose only data is the domain type's state is a method; the orphan rule marks the border

`parse/word_quoted.rs` owned the span test `end - start > t.len()`; ten files
called it, and every argument but the span was `ShortCStr`'s, so STYLE §6.4
moved it to `ShortCStr::is_shorter_than_span`
(`unsafe/sys/src/shortcstr/len.rs`). The same move took
`get_byte`/`first_byte` (`access.rs`), replacing two local copies (four files
each); `BadState` answers `None`. The parse module keeps the span reading as
"quotes or escapes" and the gates combining the test with a `Token`. Mirror
case: `extend_from_slice_fallback(this, bytes)`, first argument named `this`,
became a method beside the `push` family it serves.

Same mechanism on the read side: seven `child/` builtins each carried a
byte-identical `resolve(...)` whose body was a lookup in `ShellState`'s `fds`
table, so the getter became
`ShellState::fd_var(&self, name) -> Option<&FdVar>` in `state/fds.rs` — the
read half of `set_fd_var`, kept in the `FdVar`-owning family. The error
mapping stays with the caller (STYLE §4): each site maps `None` itself.
Operators follow the state too: `ShellState::option_on(bit)` answers for the
`options` field thirteen files copy-pasted as `options & FLAG != 0`, and
`strict()` delegates.

What cannot cross stays free (reason in its module doc): **What reads only the
domain type's own fields goes onto the type:** `parse/token_word.rs` carries
the seven methods `span_word`, `is_semi`, `is_list_terminator`,
`separator_data`, `is_operator`, `glued`, `take_open_paren`. **What reads the
raw script text `line` — through `quoted_word`, `pipe_token_span` or the byte
scanners — stays free:** the `parse/word_quoted.rs` family (`keyword_word`,
`gated_word`, `operator_word`, `is_the_word`) and its neighbours
`parse/block_tail/word.rs`, `parse/semi/preceded.rs::semi_byte` and
`parse/function_block.rs::is_definer`. **What the orphan rule blocks stays
free for that reason alone:** the `&ScriptText` family `parse/cond_bodies.rs`
and the `&ShortCStr`/`&[MaskBit]` family `parse/redirect.rs` — no
`impl ScriptText` or `impl ShortCStr` here may take a parse-layer type; and
the four `last_status_code` copies over `ForkCell<ShellState>`
(`child/intercepted.rs`, `child/user_function.rs`, `pipeline/child/block.rs`,
`run/async_job.rs`) — the `impl` belongs to sys, which cannot name
`ShellState`, and the copies share only one field read. **What answers about
another module's own data** (a `Term`, a `CommandLine`, the operator parse's
offset) **or serves exactly one caller** stays free for that reason:
`parse/semi/preceded.rs`, `parse/block_tail.rs`,
`parse/command/collect_tail.rs`, `child/printf/spec_helper.rs`, and the
two-copy families whose each copy has a single caller, `swap_positional`
(`function_call.rs`, `intercept/source.rs`) and `write_trace`
(`child/explain.rs`, `child/fdexplain.rs`). **And a method that returns
another owner's type or calls that owner's private helper keeps its
`impl Token` block in that owner's module** — `parse/redirect/path_word.rs`,
`parse/redirect/attached.rs`, `parse/array_literal/words.rs` — the shape
`ShortCStr` already uses inside its own family.

Pins: `tests/shortcstr.rs::span_longer_than_the_string`. The sys crate's own
test binary is the only scope the gate gives a sys file, so the rows live
there, one per mutation of `end - start > self.len()`: equal span and text, a
longer span, a non-zero `start` (kills `-` → `+`), a short quotient (kills `-`
→ `/`); plus the byte-accessor rows — `get_byte` in-range and past-the-end,
`first_byte` non-empty and empty, and `BadState` answering `None` for both.
Getter pins: two rows in `state/fds/tests.rs`, one per answer — a name nothing
holds answers `None`, a `set_fd_var`-ed name answers `Some` with its fd;
`option_on` pins: two rows in `state/options/tests.rs`, one per answer — flag
set alone `true`, flag off with another bit set `false`.

## A mass rename of a domain type is a gate task, not a diff

The recipe that made an 84-file rename plus a 52-file method move mechanical:
keep the re-export (`pub(crate) use token_word::Token;` in
`safe/fdshell/src/parse.rs`) so every `use` site stays put; give the type a
**new** sibling file (STYLE §2.9) and leave the old file's name alone when the
docs' citations bind to it — `parse/token.rs` keeps the tokenizer precisely
because entries cite
`parse/token/tests.rs::empty_quote_pairs_record_their_closing_index`. Three
mechanical shapes carry the whole rename: construction sites, whole-shape
destructurings, and positional reads.

The cost a plan under-assumes: a rename makes previously-ungated files
**gateable**. The first changed-file gate run over the freshly-mapped files
surfaced 35 missed mutants — 28 closed by one row per decision, 7 recorded as
provably equivalent — so a mass rename must budget the mutation gate
**inside** itself and expect test churn wherever its plan says "pure rename".
Pins: the seven #549 records in the then-active allowlist (retired by #888;
their proofs are this paragraph's evidence), and the re-export line above,
which is the first paragraph's.

## The doc pointer is a dependency the health tool cannot gate

`python3 tools/lessons_check.py --check` exits 1 on a cited heading that
matches no heading, on a `*.rs` **path** that resolves to no file in the tree,
and — since task **#483** — on a `<file>.rs::ident` reference inside a `*.rs`
comment whose ident is gone (a source comment is exact-or-wrong). In this
file's own prose the ident rows stay **report-only**. So `--check` stayed green
through all of #549 and #550 while seven prose pointers in this file named
functions that no longer lived in the files they named; only the two that also
named a *test* surfaced as report rows, because a test name is unique enough to
be noticed missing.

Rule: a move/rename task lists the doc pointers it strands, or schedules the
reconciliation as a sibling task — epic #547 did exactly that, and this
entry's task is that schedule. "The gate is green" is not evidence the docs
are. Pins: the two report rows this task closed,
`parse/token_word/tests.rs::span_word_gates_every_separator_spelling` and
`parse/token_word/tests.rs::take_open_paren_answers_with_the_exact_shifted_tuple`
— both resolve to a real file **and** a real ident, which is the whole point:
a pointer the checker cannot resolve is invisible to it.

## A method can only be added to a type this crate defines (task #567)

The standalone-function-to-method chore stops at a crate boundary: an inherent
`impl` on another crate's type is E0116 even when a generic argument is local
— the orphan-rule relaxation covers *trait* impls, not inherent ones: the
defining crate owns its type's inherent methods. So
`impl sys::fork_cell::ForkCell<ShellState>` in fdshell does not compile, and a
helper whose receiver is `sys`'s type stays a free function (or takes a local
extension trait, when the call syntax earns its keep).
`safe/fdshell/src/nest.rs::deeper` is such a helper; its own comment records
the rejection.

Inside the defining crate the same rule reads positively, and `sys` lives by
it: a syscall whose receiver is a *reference* to one of the crate's own fd
types is a method on that type — the fd-type files already spell it so
(`fallocate`, `flock`, `dir_batch`, `set_passcred`), and task #601 moved the
last reference-receiver fd syscalls (accept/listen/bind/connect/getsockname/
sendmsg/recvmsg, timerfd_settime, `ForkCell::fork_pidfd`) into `impl` blocks.
The reference is the criterion: the `*at` family (`execveat`, `mkdirat`,
`mkfifoat`, `renameat2`, `unlinkat`, `utimensat`, `statx`, `readlinkat`) takes
its `AtFd` **by value** — STYLE §5.10's borrowed view — so it stays a free
function. Two borders close the census: a receiver of a foreign type is E0116
(the half above), and a receiver that is a *slice* is E0390 —
`poll(&mut [PollFd], ..)` cannot become a method on one `PollFd`, because an
element cannot poll the set.

## A docs trim drops the README half of an accepted divergence while every pin stays green (task #685)

The README trim (25832511) deleted the per-section deviation lists, and six live
arithmetic rows went with them — each still pinned by a passing test, each named
by a pin comment that cited the README row. Nothing failed and nothing was
reported: the pins stayed green, and the comments' `(README)` references dangled
silently — the same mechanism that turned the `**` negative-exponent row into a
task of its own (#161) after its README line was already gone. Rule: a docs
rewrite changes an accepted divergence's **record**, not only its wording — after
a trim, walk every divergence's pin comment and restore the README row when the
pin still cites it. The walk is what task #685 performed: six rows restored, one
superseded by a newer row, one stale claim (`((x)) &` as a parse error) left out
because it is parity today.

## `ShortCStr::from_vec(slice.to_vec())` pays a heap copy for inline-sized text (task #824)

`ShortCStr` holds up to 30 bytes inline (`INLINE_MAX`,
`unsafe/sys/src/shortcstr.rs`), and `from_vec` copies those bytes into the
inline buffer and **drops** the `Vec` it was handed. So
`from_vec(slice.to_vec())` spends a heap allocation on every result that fits
inline — waste on that path, and only earned above 30 bytes, where the `Vec`
becomes the `Arc` backing instead. The cheap source is whatever the site
already owns: an existing `ShortCStr` is `clone()`d (STYLE §6.3 — an inline copy
or an `Arc` bump, and its no-NUL invariant makes the old `from_vec` bail
unreachable); an owned `Vec<u8>` is **moved** in, which also means a helper that
only forwards the bytes should take them by value; and guaranteed-short
constructed text is built with `ShortCStr::new()` + `push_checked` (or
`sys::format!`), which appends inline — and since `push_checked` tests the whole
slice *before* appending, its error path leaves the value untouched, so an
`unwrap_or_default()` there still answers the empty string exactly as the old
`from_vec(...).unwrap_or_default()` did.

A borrowed `&[u8]` (or `CStr::to_bytes()`) has its own constructor:
`ShortCStr::from_slice` (task #852, `unsafe/sys/src/shortcstr/from.rs`)
reuses the inline/Arc split without materialising a `Vec` — zero heap
allocations at or below 30 bytes, one `Arc` allocation above (was `Vec`
plus `Arc`) — and keeps the same NUL check, so call sites swap
`from_vec(slice.to_vec())` for `from_slice(slice)` with their error
handling unchanged. Do not fold `from_vec` into it: the owned-`Vec` move
for > 30 bytes is the point of the existing constructor. A `&CStr` source
has its own infallible constructor, `ShortCStr::from_cstr` (task #826):
a `CStr`'s data range is NUL-free by definition, so it copies inline /
one `Arc` exactly as `from_slice` does but skips the NUL scan and the
error handling entirely — use it whenever the bytes already come from a
`CStr`, and keep `from_slice` for a bare `&[u8]` whose NUL-freedom is
not guaranteed by type.

The one site that is **not** a free win is a shared borrow whose failure
semantics differ: handing one `ShortCStr` to many readers instead of per-reader
copies changes what a single bad byte does (one NUL would drop every line, not
just its own), so that trade is a semantics decision, not an allocation one.

A shared owned buffer can now back many views without that trade:
`ShortCStr::from_arc_range` (task #825,
`shortcstr/from.rs::from_arc_range`) checks only the view's bytes for NUL, so
one `Arc<Vec<u8>>` wrapped once serves every view of a buffer — short views
still go inline, longer ones keep the shared `Arc` with the range's
offset/length instead of a per-view copy. `history/file.rs::entries` shares
one `Arc` across all the file's lines and `state/report/socket.rs::decode`
shares one across the two halves of a `NAME\0VALUE` wire, so a NUL drops
only its own line or half, not its neighbours.

Pins: the suites of every touched site — `safe/fdshell/src/alias_expand.rs`
(expansion), `safe/fdshell/src/history.rs::record` (the recorded line),
`safe/fdshell/src/substitute/proc_subst.rs::run_body` (the body child),
`safe/fdshell/src/main_cli.rs` (`execute_script`),
`safe/fdshell/src/intercept/read/assign.rs` (`read`'s three branches),
`safe/fdshell/src/repl/run.rs` (the REPL's blank and continuation rows),
`safe/fdshell/src/intercept/history_cmd/act.rs` (the out-of-range message),
`safe/fdshell/src/parse/block_tail/word.rs` (the closer's trailing word) and
`safe/fdshell/src/shellnames.rs` (`BASH_VERSINFO`); the shared-buffer rows are
`tests/shortcstr.rs::from_arc_range_inline_max_from_middle_with_nuls_outside`
and `tests/shortcstr.rs::from_arc_range_nul_inside_view`,
`history/file/tests.rs::a_nul_in_one_line_drops_only_that_line`, and
`socket/tests.rs::decode_round_trips_long_halves`.

## A borrowed `&[Token]` cannot give up its mask/spans
An owned structure (`CommandLine`, `ArrayWord`, `Assign`, `RedirectDef`)
materialized from a `&[Token]` slice must clone each word's `mask` and
`spans`: the slice is borrowed, so nothing can be moved out of it, and
offset-shifted slices (`value_spans`, `word_spans`, a glued closer's
`mask.get(off..)`) have no borrowed view at all — the shifted `Vec` is
the representation. Spend the allocation budget where a borrow *can*
stand in: the substitution pipeline reads mask/spans as slices
(`substitute/pipeline.rs::run`, `substitute::substitute_one`) instead
of cloning them back into owned `Vec`s, and a tail whose closer is
unglued stays `Cow::Borrowed` (`parse/block_tail/close.rs::split_close`,
`parse/group_block/tail.rs::command_tail`) — only the glued split,
which mints a new token, allocates. A crate-wide `Vec<Token>`-ownership
refactor through `parse::detect` would be needed to go further; do not
chase the remaining parse-boundary clones one site at a time.

Pins: `safe/fdshell/src/substitute/tests.rs::substitute_one_borrows_mask_and_spans`,
`safe/fdshell/src/command_word/tests.rs::expand_owned_matches_expand_and_keeps_the_tail`,
`safe/fdshell/src/parse/block_tail/tests.rs::a_truly_glued_word_splits_on_either_operator_byte`.

## A two-stack cursor buffer keeps its dirty hint only as long as every edit is followed by a remember
The line editor's buffer is two stacks around the cursor (`left` in
order, `right` reversed), with a prefix-width vector per stack and a
stored total width. Only the push/pop helpers in
`safe/fdshell/src/repl/line/editor/buffer/stack.rs` may touch those
vectors: every other push that bypassed a helper would drift a prefix
width, and `width_before` answers from the prefixes in O(1). Edits
record the first unit they changed in `dirty_from` (the earliest wins
inside one keystroke); movements never set it, and no-ops never set it.
`Shown` is scalars only — length, width and cursor width — and the
single reset point is `remember` calling `note_shown`. That hint is
sound only under the audited invariant that every edit is followed by
exactly one redraw that remembers (`first_draw`, `step`, `repaint`,
including the mid-`handle` repaint in the completion list arm and the
clear arm, whose second remember then sees no edit). A replacement
must not dirty at `from` or at `0`: the new line may share a prefix
with the shown line past the removed range (a completion extending a
word), so `replace_region` walks the new sequence (`inserted` then the
tail) against the shown one (`removed` then the tail) and dirties at
the first mismatch. Pins: `editor/tests.rs::a_ten_thousand_char_line_reprints_only_the_last_keystroke`,
`editor/tests.rs::a_wide_and_a_combining_unit_keep_their_columns_across_moves`,
`editor/tests.rs::up_from_a_mid_line_cursor_replaces_only_before_the_cursor`.
