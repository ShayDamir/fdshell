# Mutation testing

## `|` on disjoint bit flags produces equivalent mutants
`O_WRONLY | O_CREAT | O_TRUNC` mutates `|`→`^`, which is unkillable because
the O_* flags are disjoint single bits (`|` ≡ `^` ≡ `+` on them). Sum the
flags with `+` instead: same value, but `+`→`-`/`*` mutants change the value
and are killable by an exact-value test. See `RedirectDirection::open_flags`
and `memfd::CREATE_FLAGS` (the `MFD_CLOEXEC + MFD_ALLOW_SEALING` sum, pinned
by `create_flags_yield_a_cloexec_sealable_memfd`), and `options::DEFAULTS`
(task #596's third measured application of the same recipe: `EXPAND_ALIASES +
PROMPTVARS`, the `+`→`*` mutant killed by the existing `options/tests.rs`
rows, `+`→`-` a const-eval overflow).

The same trap sits on disjoint **value ranges**, not only flag bits, and the
sum is equally safe there: the hex-float significand `(1u64 << 52) | frac`
(`child/printf/fmt_hexfloat.rs`) has `frac` masked to the low 52 bits, and
`(h as u128) << 60 | frac60` (`child/printf/fmt_hexfloat_prec.rs`) keeps
`frac60` in the low 60 bits, so no input sets an overlapping bit and each
`|`→`^` is unkillable. Writing the composition as `+` leaves `+`→`-`/`*`/`/`
mutants that move the significand, killed by the exact `%a` rows
(`hex_float_form`, `hex_float_full_significand_is_fifteen_digits` — including
the subnormal `5e-324` row that pins the `expb == 0` arm — and
`hex_float_precision_rounds_half_to_even`).

Task #624 measured the same shape a third time, in the two UTF-8 decoders: the
accumulate step `(cp << 6) + (tail & 0x3F)` in
`safe/fdshell/src/repl/prompt/width.rs` and
`safe/fdshell/src/repl/line/keys/byte.rs` sums a shifted nibble and a masked
fraction, so it is written `+` and its `+`→`-`/`*` die on the
exact-codepoint/exact-width rows that already existed
(`repl/line/keys/tests.rs::a_four_byte_codepoint_is_one_key`,
`repl/prompt/width/tests.rs::a_combining_mark_written_as_octal_bytes_is_zero`).

**Drop inert or redundant flags instead of summing them.** A single flag needs
no operator, so there is nothing to mutate.

- `O_RDONLY` is `0`: in `O_RDONLY | O_DIRECTORY` the `|`→`^` mutant is
  identical and `|`→`&` still opens the same object. Keep only `O_DIRECTORY`.
  Task #624 applied this to `safe/fdshell/src/history/file.rs`'s startup read
  (`open(path, O_CLOEXEC)`), which removed the `O_RDONLY + O_CLOEXEC` sum.
- Flags on a just-created path: `mkdirat_exec` re-opened the new directory
  with `O_DIRECTORY | O_NOFOLLOW`, but mkdirat guarantees a real directory, so
  both `|`→`^` and `|`→`&` were unkillable. Pass `0`. If the flags ever matter
  (e.g. a symlink race), add them back with a test of the failure mode.

## `while cond` with an invariant condition produces equivalent mutants
In `read_paren_expr`, `while depth > 0` was always true at the loop top (depth
starts at 1 and the only path to 0 breaks immediately), so `>`→`>=` was
unkillable. A loop whose exit is fully decided by `break`/`bail!` inside the
body should be a bare `loop`; the redundant condition is both dead logic and a
mutant source. See `parse/backtick.rs`.

## Redundant boundary ±1 produces equivalent mutants
In `tokens_to_for`, `get(in_pos + 1..do_idx - 1)` adjusted bounds the
surrounding code already guaranteed: `find_preceded_by_semi` only returns a
`do` preceded by `;`, and `trim_semi` strips that `;` anyway — so the trailing
`- 1` was unkillable (`-`→`/` is identity). When a later step normalizes what
an offset excludes, drop the offset. Likewise, scanning from `in_pos` instead
of `in_pos + 1` is equivalent when the token at `in_pos` can never match the
needle. The same pattern in `tokens_to_loop` (`done_idx - 1` on the body
slice) was worse: `done` is *not* guaranteed to be `;`-preceded, so the offset
silently dropped the last body token in `while …; do cmd arg done`. Dropping
it fixed a real off-by-one, not just the mutant.

Same mechanism at **loop** granularity, task #327: `parse/wait_block/arm.rs`'s
leading-`;` skip loop carried a `pos < done_idx` bound, and `<`→`<=` was
unkillable. `tokens[done_idx]` is the block's `done` keyword —
`block_tail::closer_index` returns the **last** token the closer rule matches,
bare `done` or the redirection-glued `done>f` — so the extra probe can never
match the `;` needle, and `pos ≤ done_idx` is guaranteed by the callers
(`tokens_to_wait` starts at 1; `case_clause::extract::body` resumes at the
`;;` pair's end, at most `done_idx`, or at `done_idx`). Fix: drop the bound —
`.get(pos)` + `is_some_and` already stop the walk at the closer and past the
slice end, and the `pos >= done_idx` bail keeps the "only `;`s remain"
contract. The bail's own `>=` is **not** redundant, and is pinned: with `>` a
`;`-only tail before `done` is searched for a `)` and bails
`WaitMissingCloseParen`; all four rows of `parse/wait_block/tests.rs` (arm
ending exactly at `done`, `;`-only tail, leading-`;` run, a call starting on
the closer) fail under that mutation, measured by hand.

Task #248 measured the same shield on a text walk's end bound:
`scan/heredoc/line.rs::line_end_after`'s `while i < line.len()` head carried a
`<`→`<=` family no test can kill — the extra iteration at `i == len` is inert
(`line.get(len)` is `None`, and `ScanState::advance` returns `len + 1` in every
state, so the mutant terminates and answers `line.len()` identically). The
bound is load-bearing here (it ends the walk), so the fix is not a drop: the
walk ends through the line's own `get` — `while let Some(&b) = line.get(i)`
leaves no comparison operator at the head (CATCHING_MUTANTS rules 18/22; the
shape `next_boundary` and `depth_delta` already use) — and the newline `==`
mutant stays killable on the existing `line_end_after_*` rows.

## A conjunct mirroring the callee's own gate is measured only from the side where that gate passes
`parse/time_block.rs::inner_text` decides the timed text with
`!word_quoted(word, start, end) && keyword_delta(…).is_some_and(|d| d > 0)`.
The `delete !` mutant survived a 70-file sweep because every row that "covers"
it is a **quoted** row: `word_quoted` is true exactly when the word's raw span
is longer than its text, i.e. when the span carries a quote byte, and
`keywords::keyword_kind` opens with that very rule (`quoted_word` scans the
raw run back to a word break) — so on a quoted row the delta conjunct is
already `false` under **both** builds. Measured by hand: the whole `fdshell`
package suite is green under the mutation, `time "while" false; do :; done␠␠`
included.

The gate's twin is measured from the other side of the gate, by an
**unquoted** opener with bytes behind its last token: a block's timed text is
the segment text behind the prefix (`while … done`, `{ …; } > out`), so
`time while false; do echo x; done␠␠` keeps the trailing whitespace, and the
mutation shrinks **every** block to the token range.
`parse::time_block::tests::block_opener_inner_span_owns_the_bytes_behind_the_last_token`
pins the exact bytes for `while`/`if`/`case`/`{` and kills the mutation
(measured, one rebuild + 6 s). Two corollaries from the same measurement: an
escaped opener (`\{`, `\if`) is not even a `word_quoted` word — the tokenizer
keeps the backslash in the token's **text**, so span and text have equal
length — so
`parse::time_block::tests::escaped_block_keyword_inner_takes_the_token_span`
is a documentation pin of the command-word behavior and decides nothing about
the `!`; and the surface row
`tests/time.rs::heredoc_body_of_a_timed_block_statement_stays_inside` stays
green under the mutation, because a here-doc body reaches the inner text
through the body-region layer, not through the span length — a bash-parity
pin, not a kill pin. Rule: when a guard conjunct restates a rule the callee
already applies, the kill rows are the inputs on which the callee's rule
**passes**; rows that exercise the callee's rule measure the callee, not the
conjunct.

## `cargo mutants` gates here: the full-suite sweep costs a relink per mutant, and one harness-sensitive e2e row can make the baseline red
Two mechanics measured (task #327); both are about the **gate**, not about the
code.

1. **Cost.** A mutation inside `safe/fdshell/src` relinks every
integration-test binary (each one links the `fdshell` lib — visible in the
`rustc --extern fdshell=…rlib` lines), so in a scratch copy a mutant costs ~55
s build + 6 s test: ≈6 min per mutant, and a 4-file scope (73 mutants) is
hours. `cargo mutants --in-place` reuses a warm `target/`: the same mutant is
16 s build + 6 s test, the unmutated baseline builds in 0 s, and a 24-mutant
file finishes in 9 min. In-place is serial (`--in-place` refuses `--jobs`),
which is the honest setting anyway: the `-j4` sweep on a loaded host returns
false kills *and* false misses (the flaky-test entry above), so a parallel
run's split is only a hypothesis to re-verify by hand.
2. **Baseline.** `cargo mutants` runs the suite on the **unmutated** tree
first and aborts with
`cargo test failed in an unmutated tree, so no mutants were tested` if any
single test fails, so
**one harness-sensitive e2e row blocks every mutation sweep in the repo**
(`safe/fdshell/tests/redirect.rs`'s two harness-sensitive rows are now
harness-safe and the baseline is green with **no `-E` exclusion**: the
`cat <&{,3}` row asserted `fd 3 is not open` — a jobserver-inherited fd 3 made
it live, and task #460 made it harness-safe by routing it through the
`run_fd3_closed` spawn, so
`-E 'not test(brace_expanded_redirect_operand_parity_rows)'` is no longer
needed; the `/dev/fd/7` row of `dev_fd_target_is_canonical_digits_only`
asserted fd 7 is closed — a harness-inherited jobserver fd 7 made the magic
open succeed, and task #539 routed it through the `run_fd_closed` fd-7-closed
spawn). Nextest also stops at the first failure by default, so the command
needs `-- --no-fail-fast`. Corollary for test authors: an e2e row that asserts
a **process state** (an fd's openness, a pipe count, a wall-clock budget) must
be harness-safe, because the sweep is the only place its determinism gets
tested at scale.
3. **Raw entry point (task #747).** A plain `cargo mutants` run is legitimate
beside the gate, and its shape differs: cargo-mutants holds its output files on
fd 5-9 (measured: `lock.json`, `missed.txt`, `caught.txt`, `unviable.txt`,
`timeout.txt`) and leaks the jobserver pipe into every test process, so *any*
inherited fd shifts fdshell's own low-fd allocation, not just the named one
(LESSONS: "A pin that asserts "the parent's fd N is closed" must close it in
the child's start state (task #276)" — the #740 generalization: close every
inherited fd above 2). The raw baseline runs the **full suite regardless of
`-E`** and aborted on two fd-premise rows — the procsub clobber row
(`safe/fdshell/tests/procsub.rs`, fd 5) and the redirect_scope floor row
(`safe/fdshell/tests/redirect_scope.rs`, fd 12) — both harness-safe now (#740,
#786 route them through the all-above-2 fd-closing wrapper), so the fd class is
closed; the remaining red is #793's environment-dependent rows (the harness's
`_`), owned there until it lands — until then raw runs keep `--baseline skip`
(the mitigation the gate passes). Rule: the gate is the fast path, not the only
entry point; when a new harness-sensitive row appears, make the row
harness-safe rather than rely on `--baseline skip`.

## `--baseline skip` inverts on a red baseline: run the full suite first, unconditionally (task #821)

`cargo mutants --baseline skip` marks a mutant **caught** when the test
command fails, so one red row inside a group's `-E` filter makes the
filtered command fail for *every* mutant and the group reports clean while
nothing was measured (measured on task #771: three environment-dependent
rows masked three `test(/^tests::run::/)` groups and hid three real
misses). That skip-baseline shape is gone: `gamma.toml` sets
`no-baseline = true` for cargo-gamma, and `tools/mutants_gate.py` `--run`
always runs the full nextest suite first and aborts on any non-zero
status, invoking no group until the suite is green. There is no flag to
skip that baseline. A red suite is a baseline failure, never a clean
report and never a missed mutant.

## Re-deriving an already-set flag is dead code with equivalent mutants
In `depth_delta` (quote-aware block scan in `comment.rs`), a per-char
`frag_quoted |= in_quote || in_backtick || depth > 0;` could never change the
result: a fragment that contains any quote, backtick, or paren byte can never
*exactly* match a keyword, so only the run-start state (caller
mid-quote/mid-backtick) can taint a keyword-shaped fragment, and that is
covered by the `frag_quoted` initialization. The dead line carried four
replacement mutants of its own and masked the initialization's `||`→`&&`
mutant (the tail re-tainted after the broken init). Drop the redundant
derivation instead of chasing tests; the init is killable by a unit test that
calls `scan_block` with `in_quote = true` and a closer inside the open quote.
Same species: a delegating `Iterator::size_hint` override (`Counting` in
`substitute/mask.rs`) is unobservable because no consumer consults the hint —
six replacement mutants all survived; removing the override removed the
source.

The `time_prefix_len`/`one_prefix_len` pair is the same species in *length*
form: `one_prefix_len` returned `4 + ws`/`6 + ws + ws2` (it had already
consumed the whitespace closing the prefix) and the caller's loop added its
own whitespace step on top of it, a term that was always 0. The dead step
masked the `4 + ws` mutants (`* ws` was rescued by the outer `+= ws`). Fix:
the helper returns the prefix's own length and the loop owns the closing
whitespace, so every term is load-bearing. Two more rules came out of it:
derive the shared word lengths from the matched bytes
(`const TIME_LEN: usize = b"time".len();`) so there is no integer literal for
`cargo mutants` to move, and pin each whitespace term with an exact length
(`time \t-p  ls` → 10).

## A run scanner's quote/backtick/`$( )` arms are killable only from a direct `depth_delta` pin
Task #308 cleared six survivors in `comment/depth_delta.rs`: the two `&&` of
`bare = !quotes.double && !quotes.single && !in_backtick`, the `!` of each
quote toggle (`quotes.single = !quotes.single`,
`quotes.double = !quotes.double`), the `$(` arm's second `&&`, and the
backtick arm's `bare != in_backtick`. Every scan-level shape the suite had for
these arms is *blind* to them, because it puts the closer in **argument**
position (`echo 'q' done`, `if a; then echo $(echo for); fi`): task #236's
command-position rule scores a closer behind a command word `0` under **both**
builds, so what the arm decides never reaches an assertion.

The kill lever is the run's own state, reachable only from a direct
`depth_delta` call: seed `quotes`/`in_backtick` (that is what sets
`frag_quoted` at the run start) and put the closer in command position
**behind a split**. A *quoted* fragment is skipped at a split **without**
calling `word_step`, and `word_step` is the only thing that moves `place`, so
`place` stays at the run's seed (`Place::Command`) and the word behind the
split scores. Pinned that way:
`comment/tests.rs::a_quoted_run_start_keeps_a_later_word_out_of_the_score`
(both `bare` `&&`, through the run-start flag skipping the run's first
fragment), `a_quoted_run_exits_its_scope_at_the_closer_byte` (the `"` toggle,
the `'` toggle — since task #519 the arm is symmetric and its run exits its
scope at the closing byte like the other two — and the backtick arm's `!=`),
`a_glued_open_paren_is_word_data_not_a_substitution` (the `$(` arm's `&&`,
with `$(fi` as the measured non-kill control). All six measured by hand in a
scratch worktree, `-1`/`+1` against the pinned `0`/`-1`.
`a_span_opened_in_a_run_swallows_the_closer_behind_it` and
`span_opened_in_a_run_keeps_the_closer_from_scoring` keep their values but no
longer kill the `'` toggle (the kill is the closing-byte test's, task #519):
they are documentation pins of the word rule — a completed quoted word is word
data (scored `0` by the word gate) and puts the closer behind it in argument
position, which is bash's own reason.

Two mechanics from the same measurement. (1) Measure the row values on the
**clean** tree before writing them into a doc comment: the plan's trace of
`'a fi' done` under the dropped `'` toggle was `-2`, the measured value is
`-1` — every fragment before a split carries a quote byte, so it is skipped
and only the run's tail fragment is scored. (2) A byte-string row table must
bind each row's text as `let raw: &[u8] = b"…";` — an array literal of
`&[u8; N]` rows with different `N` does not compile.

The same lever reaches the **substitution-depth counter** that decides which
spaces split the run. Its two guards are `comment/depth_delta.rs:126`'s
`$(`-detection (`raw.get(i + 1) == Some(&b'(')`: the `i + 1` offset and the
`==`) and `:129`'s nested-paren (`b == b'(' && depth > 0`: the `==` and the
`>`) — four mutants, two per guard. The split arm reads the counter, and a
split is what moves `place`, so a mutant of these
arms reaches an assertion **only** through a row that shows the counter's
answer, never through a row that shows a fragment's content. The substitution
seeds itself, which is cheaper than the `quotes`/`in_backtick` seeding above:
a `$( … )` fragment ends with `)`, and `keywords/position.rs::after` restarts
command position behind a `)`-ending word, so the word written after it scores
with no seeded state.

Rows of
`comment/tests.rs::substitution_depth_gates_which_spaces_split_the_run`,
measured on the clean tree: `$( a ) if` = `+1`, `$( ( ) if` = `0`,
`$( a ) $x b&&if` = `0`. Measured under each mutant, in the same row order:

* nested-paren `==`→`!=`: `0 / 0 / 1` — **row 0** kills it (every byte inside
raises the depth, so the depth never returns to `0`, the run stays one
fragment and the `if` is never scored).
* nested-paren `depth > 0`→`depth < 0`: `1 / 1 / 0` — **row 1** kills it (the
arm never fires, the first `)` closes the substitution, the space behind it
splits at depth `0`, and the `if` scores `+1`).
* `$(`-detection `i + 1`→`i * 1`: `1 / 1 / 0` — **row 1** kills it (no
substitution opens at all, every space splits, and the `(`/`)` fragments
restart command position, so the `if` scores `+1`).
* `$(`-detection `==`→`!=`: `1 / 1 / 1` — **rows 1 and 2** kill it (the guard
inverts, so a bare `$` opens the depth: in row 2 the run never splits and the
glued payload `b&&if` is scored at the substitution's command position; in row
1 the real `$(` stops opening one, and the splits make the `if` scorable).

Row 0 is **not** the killer of the `$(`-detection offset mutant, and that is
the transferable rule: a row whose score is the same under both builds kills
nothing. `$( a ) if` degrades to the fragments `$(`, `a`, `)` under it, and
the `)`-ending fragment restarts command position, so the `if` keeps scoring
its clean `+1`. Measure the whole row table under the mutation before naming a
killer row, and prefer the row whose clean score *depends* on the depth.

## A match guard that re-peeks the scrutinee is always self-referential
`dollar_subst` matched on `peek.peek()` and guarded the `$_` arm with
`!name_continues(peek.peek())` — the guard re-peeks the SAME item (`_`
itself), so it always saw a name-continuation and the arm was dead code.
Peekable has no two-item lookahead: to branch on "the byte after `_`", consume
`_` first (or fold the special case into the shared name path, as done now).
Mutation testing found it: guard→false mutants were equivalent because the arm
never executed.

## `cargo mutants` runs only the mutated package's own tests unless `--test-workspace true`
By default cargo-mutants runs only the test targets of the package being
mutated. This repo's `unsafe/sys` wrappers are exercised mostly through
`safe/fdshell` / `safe/builtins` tests, so a mutation in a sys function no
`unsafe/sys/tests/` test covers is reported MISSED even when an fdshell test
would kill it — and the fdshell test binary is not rebuilt for a sys mutation
(symptom: the sys mutant's line shows `0s test` while an fdshell-only mutant
shows `~2s test`). Two fixes: pass `--test-workspace true` (slower — every
mutant runs the whole ~1800-test suite), or give each sys wrapper its own
integration test in `unsafe/sys/tests/` (preferred — keeps per-crate runs fast
and tests the wrapper at its own layer). The latter is the convention; e.g.
`unsafe/sys/tests/{access,tty,pipe}.rs` cover the `test` builtin's sys side.
When a tty is an *fd var* rather than stdin, `sys::pty::openpty()` (returns
CLOEXEC `LocalFd`s) is cleaner than the `script` wrapper above: register the
slave as an fd var and drive it through the normal `%var` path.

## `literal_indices`: the pinned pattern tokens can't match the searched needles — delete an operator that restates that fact
In `parse/case_block/literal.rs`, each clause's `)` is pinned by the
`)`-search, and the walk steps into a `;;`-pair search. `close` **is** the `)`
token, so no `;;` pair can start at `close - 1`, `close` or `close + 1`: the
first pair found lands every step-offset build on the same `pos = pair + 2`.
The same fact makes a window trim redundant: probes past the searched zone
land on the token before the `esac` closer and the closer itself, where
`word_at(tokens, esac_idx, b";")` is false — no pair is found and the walk
ends at the same `break`. Task #477 **deleted** the operators that carried
these families — the step's `+`→`-` and `+`→`*` (equivalents re-measured by
hand on tasks #455 and #477, whole `-p fdshell` suite green) and the window's
`saturating_sub(1)` method swap (green on both #321's original record and task
#477's hand application) — so the code now reads `pos = close` and
`(pos..esac_idx)` and generates no family. The fact stays pinned by the
exact-index tests in `case_block/literal/tests.rs`: the step base
`base = in_idx + 1` (shared by the walk **and** by `out`'s range, so `+`→`-`
underflows and `+`→`*` drops a pattern word), the range's `base - 1`
(`-`→`+`/`/`/`*`), `pos += 1` (`+=`→`-=` fails
`case_block/literal/tests.rs::lone_semi_before_first_pattern`; `+=`→`*=` is a
deterministic livelock, killed at the 10 s nextest period by the same row),
the pair search's `&&`→`||` and its `i + 1`
(`case_block/literal/tests.rs::clause_body_with_lone_semi`), and
`pair.map_or(esac_idx, |i| i + 2)`'s `+`→`-`/`*` — measured **killed** on task
#455, so the old worry that the leading-`;` arm makes that step converge is
closed.

Task #455 **deleted** three sites of this entry, and their mutant families
with them: the rebinding `let esac_idx = tokens.len() - 1;` (a duplicate of
the truncation one line above — `tokens.get(..=esac_idx)` makes
`tokens.len() - 1 == esac_idx` by construction), the loop bound
`while pos < esac_idx` (now a bare `loop` exited by the searches' `break`,
whose ranges carry no operators), and the step base duplicated between `out`
and the walk. Rule: a loop bound that only re-probes tokens which cannot match
is a shield — drive the loop from the searches' own `break` and keep their
ranges. Do **not** replace such a bound with a slice `get(a..)` plus an
`unwrap_or_default` fallback: `replace … with None` **is** the fallback, and
the equivalence is back.

Re-derive the proof against the **current** shape whenever the sweep re-lists
a site (task #321's 70-file sweep re-listed the then-five; the step and window
pairs are now resolved by deletion, task #477). The gate's `||`→`&&` was the
survivor of that re-derivation — measured green by hand again — and task #501
**deleted the dead operand**: the truncation gate runs **first**, and
`list_closing_keyword_index(tokens, line, Closer::Esac, List::Case)` reports
`Some` only for a line whose word-list walk closes on an `esac`-shaped token,
so on every line that reaches the guard `!is_closer(last, b"esac")` is
`false`; the disjunct restated the gate's own rule and its `||` family died
with the operand (`--list` no longer shows a gate site). The guard keeps the
one rule left, and its `delete !` is killed by
`brace_expand::tests::case_word_and_patterns_protected`;
`case_line_closed_by_a_non_esac_closer_is_empty` stays as the pin of the
**truncation gate's** rejection (task #273 read it as the pin of the `||`), so
a gate that ever accepts a non-`esac` closer is caught there.

## A mutant "caught" by a flaky test is a false kill — re-run the gate honestly after fixing the test
A flaky test can "kill" a mutant by timing out: when a gate reports
"N caught, 0 missed" on a run that had flaky tests, distrust the miss list and
re-derive honestly (apply the mutation, run the suite) after fixing the test.
The fix for a genuinely missed mutant is a deterministic test that kills it,
not a re-skip of the baseline. The mechanism that made this task's case
observable: the `close_inherited` `j == i` skip inversion closes the stage's
*own* capture socketpair, so `true | builtin memfd %>%m` fails `EBADF` where
the clean build exits 0. Pins: the deterministic row
`safe/fdshell/tests/pipeline.rs::builtin_stage_keeps_own_capture_pair` asserts
both halves — clean rc 0 **and** the capture's success — and fails on the
inversion (verified on the mutated tree, task #577).

The same failure hits a **whole sweep** in **both** directions when
`cargo mutants` runs at `-j4` on a shared target dir on a loaded host: mutants
come back *caught* with logs full of failures of tests unrelated to the
mutation plus nextest 10 s per-test timeouts, and others come back *missed*
that hand-application kills in 0.15 s. A sweep's caught/missed split is a
hypothesis, not a measurement. Anything landing in the accepted-equivalent
registry, a residual census for the next sweep, or a "this mutant is dead"
claim must be re-derived by hand — apply the mutation, run the package's
suite, revert (one rebuild + ~6 s per mutant) — or be swept at `-j1` and
re-verified per mutant. Escape-rate figures from a parallel run are a
**lower bound**: the false kills hide escapes. At `-j8` it bites a
**pinned-boundary** test hardest, its CPU being unshrinkable:
`word0_deep_nesting_is_bounded` hit 9.11-9.76 s against 0.23-0.35 s quiet, and
its 10 s kill fake-killed a `safe/builtins/src/argparse.rs` mutant (now on a
40 s override). The three `safe/fdshell/src/tests/nest.rs` construct rows
(`case`/`while`/`for` bodies at the same pinned boundary) are the same
mechanism at three sites, and were the worst of them: the plain period killed
33/33/31 of 160 harness runs — a quarter of every sweep's runs, each killing
*every* mutant in that copy — and their un-truncated tail runs to 17.3 s
(median ~9.0 s, a quarter over the plain period); on a shared 40 s override
they log 0 kills in 320 runs.

Hand-application flakes too, and the culprit is a *wall-clock budget* in a
test: `safe/fdshell/tests/ignoreeof.rs::run_tty` used to sleep a fixed 500 ms
then `try_wait` the `script`-attached shell, so while 86 test binaries
competed for the CPU its two tty rows failed on an unmutated tree. Signature:
failures at ~0.5 s in the binary, in tests whose code path cannot touch the
mutation (a heredoc-region mutation "killed" by an EOF/pty test). Read the
failing test names, then re-run the mutant 2-3 times and the clean tree before
recording anything. **Rule:** a tty test whose verdict is a fixed sleep needs
a bounded *event* to be sweep-safe — the fix made both rows decide by one:
`try_wait` for the exit, `poll`+readiness for the hint, a 5 s window under the
10 s slow-timeout, reads only on readiness, none after, and the load loop is
the detector a fixed sleep can never pass: 50 runs of the binary while the
full package suite runs concurrently.

## A cmsg control buffer sized by arithmetic has an unobservable over-reserving mutant and a silent stack-overflow twin (net sendmsg/recvmsg)
In `unsafe/sys/src/net/cmsg.rs` the two sizes were arithmetic: `cred_space()`
was `(size_of::<cmsghdr>() + size_of::<ucred>() + 7) & !7` and `MAX_CTRL` a
sum of two spaces. Their `+`→`*` mutants over-reserve the recv control buffer
(e.g. `MAX_CTRL` 320 → 11200), and `recvmsg` hands the kernel the *needed*
size as `msg_controllen` (computed from `max_fds`, not from `MAX_CTRL`) while
the kernel writes only as much control data as the message actually carries,
so over-allocation is invisible — which is why the four `+` mutants were
accepted, not chased, at the time; re-checked against `--list` for task #569
and no site of that old arithmetic remains. The `+`→`-` twins are different
animals: `cred_space` `-` (→16) truncates the cred cmsg in a combined fd+cred
receive and is killed by `test_recvmsg_creds_with_fd`; `MAX_CTRL` `-` (→240 <
the 280 a 64-fd rights cmsg needs) is a
**silent stack overflow, verified unkillable** — the wrapper still passes
`msg_controllen = 280`, stable rustc enables no stack protector, the 40
overflow bytes land inside the wrapper's own frame, and because the kernel
writes the *real* fd values there the cmsg walker reads exactly those bytes
back, so every assertion of `test_recvmsg_max_fds` and the whole 409-test sys
suite passes under the mutant. Both families are gone (task #466) without
paying for a sentinel canary on every `recvmsg`: the sizes are now `size_of`
over `#[repr(C)]` layout types (`CredCmsg` = 32, `CtrlLayout` = 304 — the same
numbers the arithmetic produced, with no operator left to mutate), and the
safety direction is a compile-time fact (three asserts:
`size_of::<CredCmsg>() == 32`, `MAX_CTRL == 304`, and
`MAX_CTRL >= rights_space(MAX_FDS) + cred_space()`), so a layout that shrinks
is a compile error with a name on it instead of a 40-byte overflow into the
wrapper's frame. `test_recvmsg_max_fds` still earns its place pinning the
max-size path against size-math regressions. **Rule:** for a buffer whose size
the kernel is *told* and must *fit*, arithmetic is a mutant family whose
dangerous direction no test can see; make the size a type and assert the fit
(CATCHING_MUTANTS rule 20).

## A `saturating_sub` in a stage-index comparison aliases two different stages
`if j == i.saturating_sub(1)` in `pipeline/child.rs` matched `j == 0` for
**both** `i == 0` and `i == 1`, so the first pipeline stage's stdin was wired
to its own output pipe and `cat | cat` deadlocked. A saturating clamp is the
wrong tool for "the element before index `i`": it collapses the boundary case
onto the first element. Write the relation so it cannot hold at the boundary
(`j + 1 == i`) — the extra `i > 0` guard that looks clarifying is dead logic,
and both of its mutants (`> → >=`, `&& → ||`) were equivalent on the old
spelling; re-checked against `--list` for task #569, the guard is gone from
the source and the family left with it. A cheap, hang-free regression probe
for a miswired fd: have a builtin `statx` (or any non-reading inspector)
report `/proc/self/fd/0` as the *first* pipeline stage and assert on
`kind=`/`size=` — a read-based probe can only fail by deadlocking.

## The `CHUNK` `*` → `+` in `dump_read` is equivalent — the hexdump output is chunk-boundary-independent
In `safe/fdshell/src/child/verity/dump_read.rs`, the streaming read buffer for
`verity %fd --dump` is sized by `const CHUNK`. The old `64 * 1024` product
carried a `*` family: the `*` → `+` mutant (CHUNK = 1088) was unkillable —
every hex row carries a **cumulative absolute** offset (not a per-chunk
offset) and rows are 16 bytes, so the rows concatenated for any chunk size ≥
16 are byte-identical on stdout; only the syscall count and the buffer size
changed, neither observable. Task #477 resolved the site at the source:
`CHUNK` is now the plain literal `65_536` (verified by `cargo mutants --list`
to generate nothing), so the family is gone. The `*` → `/` twin (CHUNK = 0)
was **not** equivalent — it was killed by `tests/verity.rs::dump_descriptor`,
`dump_non_verity` and `dump_offset_length`, which reach the read loop. The
chunk size bounds memory only (the whole point of streaming).

## The post-block `line_start` `<`→`<=` in the block scanners is resolved: the comparisons are written operator-free (tasks #513, #525)
Both block-scanner residuals were recorded as unkillable so future
`cargo mutants` runs and reviews would not re-flag them; both are resolved
(2026-11):

1. Resolved by task #525 — `segment/block.rs::open_block` and its
`segment/group.rs::open` twin: both comparisons are written through
`matches!(resume.cmp(&line_end), Ordering::Less)` (rules 3/16/24 — a method
call and a macro expose no operator), so the `<`→`<=` family — and its
`==`/`>` twins, previously killed by the pins listed below — have no site to
land on. The equality-case argument lives at the sites' own comments: both
branches agree there because the equality case's resume was already pushed
past every body region of the line, so the remaining scan is a final flush of
an *empty* run buffer (pre-block runs were drained by the `pre_resume` flush,
and `flush_line` returns before reading `line_start` when the buffer is
empty). The rewrite was proven behaviour-preserving by a green full suite on
the clean tree, and the equality shapes from the original probe
(`cat <<X; f() { echo hi; }` + `bodyX`/`X`, `f() { echo hi; }echo hi`,
`cat <<X; { echo a; }` + `bodyX`/`X`, and the multi-line follow-on shapes)
stay green.
2. Resolved by task #513 — `comment.rs`'s heredoc branch of `scan_block`
(`i = resume; *start = i + 1;`, `replace + with -` and `replace + with *`),
where `resume` indexes the newline terminating the delimiter line. The old
"both unobservable, re-proven by running" proof covered only the path where
the loop *keeps going* (the run measured at the newline boundary contributes 0
either way and the `else` arm recomputes the value). Re-derived on the current
tree: `+`→`-` is **killed** — RED twice, by the existing `block_redirect` pins
`the_here_doc_tail_rows_that_keep_their_measured_values` and
`a_here_doc_or_here_string_on_a_closer_feeds_the_block`. `+`→`*` stayed green
by hand, and is killed by the rule-9 direct pin
`comment/tests.rs::the_heredoc_branch_records_start_past_the_delimiter_newline`:
when the run's own closer closes the pairing on the heredoc command line, the
loop exits right after the branch, so the assignment — not the recomputation —
is the final state, asserted exactly (measured on the clean tree). Coordinates
drift with every split: re-derive the site from the heredoc branch of
`scan_block`, never from the recorded line number, and re-prove a status
change by applying the mutation and running the suite — a parallel
`cargo mutants` log line is not proof (the entry
"A mutant caught by a flaky test is a false kill").

## `Line::end_eof`'s `esc` reset is unobservable — an equivalent mutant, removed
`read/line.rs` had `end_eof()` (mark end of input) whose only body was
`self.esc = false` — resetting the pending-backslash flag after the last byte.
`esc` is private and read only inside `feed()`, and no path feeds a byte after
`end_eof()` (`read_line_from_fd` breaks on the empty read; `read_line` then
only reads `buf` and `end()`), so the reset is unobservable by any test: the
`end_eof()` → `()` mutant is equivalent. The fix removes the equivalence
source — `end_eof()` and its call site are gone (the empty-read arm is a bare
`break`); EOF is already expressed as `!done` → `LineEnd::Eof` via
`Line::end()`. A trailing `\` at EOF is dropped by construction (the backslash
is consumed into `esc` and no byte follows to store it), not by the reset.
Rule: a state reset that runs after the last observable input, on a field no
later code reads, is dead weight — delete it rather than test around it (task
#112).

## `finish_command`'s `spec_at += 1` mutant became killable when duplicate redirect targets became legal; its `args_from - 1` neighbour is killable too
`cargo mutants` on `parse/command_args.rs` (task #109) found two mutants on
lines that are not escape-fold code:

1. `command_args.rs:33:73` `collect_range(tokens, args_from - 1)`: the `-`→`/`
mutant (range widened by one token, to `args_from`) and the `-`→`+` mutant (to
`args_from + 1`) are **killable, not equivalent** — recorded here because the
first analysis got it wrong. The claim
"the command word is by construction the first *non*-assignment token, which `collect_range` skips"
holds only when `kw == 0`. On the `command`/`builtin` keyword path
`args_from = prefix_len + kw + 1` with `kw = 1`, so the widened range includes
the command **name** word, which can be assignment-shaped: with a `PATH` file
named `X=1` that echoes `$X`, the real code prints `[]` for `command X=1`
(bash prints `[]`) and both mutants print `[1]`. Pinned by
`command_keyword_keeps_the_name_word_out_of_the_env_prefix`
(`tests/backslash.rs`), which also runs the `A=2 command X=1` shape. Rule: a
range widened by "the word before the args" must be checked on every path that
computes `args_from`, the keyword path included. Task #146, which #101's
review opened as a request to *accept* this neighbour as an equivalent mutant,
is closed by that correction plus the two pins: the integration test above and
the in-process unit pin
`test_env_assign_prefix_stops_before_the_keyword_name_word`
(`parse/tests.rs`), whose `env_assigns.is_empty()` assertions fail on `-`→`/`
and `-`→`+` for `command X=1`, `builtin X=1` and `A=2 command X=1` with no
fork and no scratch `PATH` file. A focused run on that tree
(`cargo mutants -j4 --test-tool nextest -f safe/fdshell/src/parse/command_args.rs`,
11 mutants) measures every generated mutant of this file **caught**, the one
exception being `command_args.rs:23:5`
(`replace finish_command -> Ok(Default::default())`), which is Unviable — so
the file has no accepted equivalent mutant and its `args_from - 1` bound must
stay load-bearing for any future refactor (task #151's split).
2. `command_args.rs:61:21` `spec_at += 1` → `spec_at *= 1`: `spec_at` indexes
the heredoc body specs of the *next* `<<` operator of the same command. It was
accepted-equivalent **only while single-heredoc-per-command-fd stood** (two
heredocs on fd 0 were rejected at parse with `duplicate redirect target`, so
index 1 was never read). Task #105 made duplicate targets legal (POSIX #2.5
last-wins), so the mutant reads the first body for the second operator and
prints it twice: killed by `test_heredoc_twice_keeps_both_bodies_in_order`
(unit, two distinct bodies) and
`heredoc_bodies_of_one_command_are_read_in_operator_order` (integration,
`wc -c` of the second body = 3 bytes, not 2). Rule:
"equivalent because the input that reaches here is rejected" is a *temporary*
claim — it must be re-checked when the rejection is removed, and the
acceptance note should name the rejection it depends on; and a spec walk that
consumes a list positionally is observable the moment the list can hold more
than one entry, so a parse test asserting the **exact list contents** with
distinct entries is the cheap kill.

The neighbours of `command_args.rs:24:24` (`tokens.get(args_from - 1)`, the
command mask) are **not** equivalent: `-`→`/` and `-`→`+` read a later word's
mask, and a quoted command word with an escape pair (`"e\cho" hi`) exposes
them — the mask must be word 0's, so the pair stays in the name and the lookup
misses. Pinned by `command_name_folds_escape_pairs`.

The stage-level twin is `parse/pipeline/stage.rs`'s `*spec_at += count` (`:53`
block, `:77` command); its `*=`/`-=` mutants hand the next stage the first
body, caught by `parse/pipeline/stage/tests.rs` and, for `count`,
`test_heredoc_pipeline_spec_window_advances_by_operator_count`
(`parse/tests.rs`); the plain shape is pinned by the new rows.

## A `max(0)` clamp on the closer does NOT make `+=`→`-=` on the opener equivalent
`cond/boundary` counts group depth: the opener is `group_depth += 1`
(**unclamped**), the closer is
`group_depth = group_depth.saturating_sub(1).max(0)` (clamp on the
**closer only**). The `+=`→`-=` mutant drives the depth negative; the next
closer clamps `max(0, -n)` back to `0`, so a negative depth is
indistinguishable from `0` **at that closer** — the true and mutated counters
agree on every *single-open* statement. They diverge only on the
**counted-open, counted-open, closer, then operator** sequence: true depth is
`+1` at the operator (no split) while mutated depth is `0` (split), so the
mutant splits inside the body and reports `group is missing a closing brace`
rc 1. Kill it with
`tests/group.rs::nested_group_at_a_cond_part_start_keeps_the_body_depth`
(`{ echo a && { echo b; } && echo c; } && echo d` → bash `a b c d`, plus the
`||` variant). The rule: a per-closer clamp keeps the depth's
**sign observable through the clamp**, so the test must cover the nested-open
sequence — not just the `== 0` predicate. Do not assume an unclamped counter
is sign-blind.

## `cargo mutants` dies with a nutmeg "View mutex" panic when the filesystem is full
Symptom: the run aborts in its first two minutes with
`thread '<unnamed>' panicked at .../nutmeg-*/src/lib.rs: View mutex is not poisoned: PoisonError { .. }`,
and `mutants.out/outcomes.json` stops after ~10 outcomes (`success: false`).
The run's `missed.txt` is then empty, so a crashed run *looks* like
"0 missed": the only honest completion signal is the
`N mutants tested in ...m: ... caught, ... unviable` summary line.
cargo-mutants builds every mutant in a fresh copy of the tree under `$TMPDIR`
(default `/tmp`), so a full filesystem makes its child processes fail to
write, one worker thread panics, and the progress view takes the whole run
down (with `-j1` too — parallelism is not the trigger). Rule: `df -h` the
whole filesystem (not just `/tmp`) before a mutant run; if it is at 100%, free
the space the crash itself leaves behind (`/tmp/cargo-mutants-*.tmp` lab dirs,
stale `/tmp/nix-shell.*`, an old `CARGO_TARGET_DIR`) or send the labs to a
roomy filesystem: `TMPDIR=/path/to/space cargo mutants ...`.

## A guard whose true arm returns what the code below it returns is a mutant source — delete it (task #236)

In `keywords/position.rs::after` (the payload rules now live in
`keywords/position/payload.rs`, task #439) two rules answered `Place::Data`
for exactly the inputs the plain `_ => Place::Data` fall-through answers, so
no input could tell them apart and every mutant in them survived the whole
suite:

- the `Glue::None` flag `pipeline = glue::tail(w).is_some()`, feeding
`pipeline && (place == Data || rest.starts_with("|")) → Data`: a `|`-leading
word's first byte matches no keyword arm, a `&`-leading word's too, and a word
ending in `)` returned `Command` two arms earlier — so the fall-through says
`Data` for all of them. Its `glue::tail -> Option<&[u8]> with None` and its
guard's `||`→`&&` mutants were unkillable.
- the all-operator payload arm `rest.iter().all(|&b| b == b'&' || b == b'|') →
Data`: an all-operator payload reaches no keyword arm, so it lands on `Data`
without the arm. Its `||`→`&&` mutant was unkillable.

Both sources are now **deleted**, not tested around: `glue.rs` keeps only
`strip`, and the payload rules read
`matches!(glue, Glue::Head | Glue::Tail) && (place == Data ||
rest.starts_with("|"))`. The pinned rows pass unchanged
(`pair_payloads_take_the_place_the_pair_sets`,
`operator_pair_halves_keep_the_place_the_pair_set`), and the arms that *are*
load-bearing are pinned on the words that need them: `|usr` stays data (the
guard is the whole payload, not its first letter) and `||x)` opens the arm's
body (the last byte decides). General rule: if a guard's `true` arm and the
code below it return the same value for every input that reaches the guard,
the guard is a mutant source, not a rule — delete it and pin the fall-through.

## `operator_delims`' bound, backward-scan and comment-skip mutants are equivalent — scanner invariants close every probe (task #276)

Task #276's mutation runs on the touched files missed, consistently, four
mutants in `ops.rs` plus the two new-code ones the pins now kill
(`pipeline.rs` `+=`→`*=` by
`test_heredoc_pipeline_spec_window_advances_by_operator_count` +
`heredoc_pipeline_spec_window_survives_a_two_operator_stage`, `io.rs`
`run == start`→`true` by the quoted-space rows of
`operator_count_io_number_forms_agree`/`io_number_prefixed_operators_carry_their_fd`
+ `numbered_heredoc_shape_inside_a_quoted_word_is_word_data`). The four were
accepted equivalents, unkillable by scanner invariants; all four are now
resolved — items 1–3 by task #513, item 4 by task #525:

- `ops.rs` `while i < to`→`<=`: **killed** (task #698, re-derived) by
  `scan/heredoc/ops/tests.rs::window_end_is_exclusive`, which asserts
  `operator_count(b"cat <<A <<B", 0, 8) == 1` — the bound is load-bearing, and
  the phantom site the extra iteration reads at `to` makes the count 2. The
  task #513 entry above owns this re-derivation.
- `ops.rs` `while i < next`→`<=`: **resolved** (task #513) — the inner walk
  ends through the range's own `is_empty`, so the bound carries no operator
  (rules 18/24); the `seen_token`/`token_before` argument above describes
  deleted code.
- `ops.rs` `while k > 0`→`>=` in `precedes_pipe`: **resolved** (task #513) —
  the walk is written over the exact range `(0..i).rev()`, which carries no
  operators (rule 18); the `preceded` argument above describes deleted code.
- Resolved by task #525 — the comment skip: **the recorded mutant is now the
  source** (`Some(p) => i = i + p,`, rule 1). The entry's own proof licensed
it —
  landing **on** the comment's newline, one byte short of `i + p + 1`, costs a
  state-neutral extra iteration (`advance` consumes the newline: `word_active`
  was already false, no quote is open, `paren_depth` unmoved) and resumes at
the
  same index with the same state; #276 measured it three ways and #513
re-proved
  it green twice. The full suite is green on the rewritten source,
  and the one operator the site now carries (`i + p`) keeps the `-`/`*`
mutants
  that were **caught** by the existing comment tests — the `+`→`*` shape's
  `i = 1, p = 1` livelock lives on in the new form (a deterministic hang on
the
  comment rows, rule 17: counted as a kill, attributed to those rows). Do
**not**
  "simplify" the jump by reusing `line_end_after`: it is quote-aware and this
raw
  search is not — `# it's` makes them disagree.

## A guard the window invariant makes unreachable is recorded, not chased (task #311, `scan/heredoc/regions.rs`)

`semi_terminated_regions` states its two opening rules as their own early
returns — `if line.get(semi) != Some(&b';') { return None }`, then
`if operator_count(line, run_start, semi) == 0 { return None }` (rules 11/24)
— and closes with `if ops.is_empty() { return None }`. Task #693 re-derived
the reachability argument on the current body (rules 7/10/14): the closing
guard is **live**, an unclosed `((` (or `$(`) region hides the operator from
the line window that `operator_delims` scans while the run's own window counts
it, and the guard is pinned by
`scan/heredoc/tests.rs::semi_terminated_regions_guard_is_live` — the
`(( x ; cat <<B; fi` shape the source comment names. The guard sits at a
method call with no operator (rule 24), so it keeps no mutant site. The
accepted-equivalent mutant and coverage record that grew this entry, and the
task #525 split that resolved the first of them, are history — git keeps the
proofs.

Rule: prove the invariant in the comment where the guard sits, record the
residual here, and let the killers of the reachable guards stay the suite's
business.

## A clamp the tail guard already enforces is a provably equivalent mutant: delete it, and pin a cursor rule with the rows that need it

`segment/bg::mark` advanced its cursor twice over:
`book.i = resume.max(amp + 1)` after flushing the runs the `&` terminated,
**and** the tail guard
`if book.i <= amp { book.start = amp + 1; book.i = amp + 1; }`.
`cargo mutants` missed `replace + with *` in the clamp:
`resume.max(amp) == resume.max(amp + 1)` wherever the clamp runs (on the valid
path `resume.max(amp + 1) ≥ amp + 1`, so the guard was inert; on the invalid
path the clamp line never executes), so **no input distinguishes the arms** —
a test cannot kill it. Rule: when two consecutive rules compute the same
advancement, keep exactly one and say in a comment that it is the sole rule.
The clamp is gone (`book.i = resume;`; the tail guard is now the only
advancement rule) and the file's mutant count drops by two.

The same run *also* missed `replace += with -=` in `bg::async_ahead`'s
blank-skip loop, and that one **is** killable: every deferral row so far wrote
the `&` immediately after the newline, where the loop performs no iteration,
so an advancing and a backwards loop agree there. Rows whose `&` is
**indented** (`echo a\n & echo b`, plus the tab and space-tab twins) separate
them — with `j -= 1` the loop stops on the newline, `async_ahead` reports
"no `&` ahead", the runs flush above it, and the `&` below is targetless
(`AsyncInvalid`, rc 1, whereas the deferral runs both statements). Pinned in
`segment/bg/tests.rs::a_line_opening_with_ampersand_defers_the_flush_above_it`
and
`tests/async.rs::indented_ampersand_on_the_next_line_claims_the_statement_above_it`
(bash on those shapes: `a`, then rc 2 — the documented line-deferral
divergence). Rule for the next mutation run: a whitespace-skipping loop is
only pinned by rows that **have** whitespace to skip, so such a loop needs at
least one indented row.

## A boundary comparison whose equality case does nothing is a mutant source

`<`→`<=` (and `>`→`>=`) is unkillable when the equality case performs a no-op:
a zero padding, a one-element sequence, a discarded final iteration. No test
can kill it — no input makes the equality observable. Rewrite the comparison
as a **predicate** or an **explicit delta**: the equality stops being a
boundary, and the mutants the generator can still produce must force a
*value*, which ordinary boundary pins kill.

- `v < 0` → `v.is_negative()` (`child/printf/conv.rs`, the negative `*`
  width): the surviving value-forcing mutants invert left-justification, and
  both sides of the sign are pinned in `negative_star_width_left_justifies`
  (`%*d -5 42` → `42   `, `%*d 5 42` → `   42`, `%*d 0 42` → `42`).
- `digits.len() < p` → `let fill = p.saturating_sub(digits.len()); if fill
  != 0` (`child/printf/fmt_int.rs`): the padding is a value, killed by the
  exact rows in `int_precision_zero_is_empty` — `%.2d 42` → `42` is the old
  equality row, `%.3d 42` → `042` its neighbour.
- `(start < end) == (incr < 0)` → `start.cmp(&end) == Ordering::Less` and
  `incr.is_negative()` (`brace_expand/seq/mkseq.rs`): every surviving mutant
  flips the direction, killed by `mkseq_direction_is_a_predicate_pair` and
  `mkseq_generates_elements`.
- the same shape inside a loop or scan: drop the `e > 0` guard in front of
  `b = b.wrapping_mul(b)` (`arith/pow.rs` — the last square it skipped was
  never read) and the `i + 1` seed of the octal scan (`arith/lex_num.rs` — a
  leading `0` is value 0 in base 8 and advances the run by exactly one),
  pinning the walk in `arith_pow_exponent_walk` and the values in
  `arith_octal`.
- a dead **gate** is deleted at its **call site**: removing the caller's
  conjunct deletes the callee's whole mutant family, which deleting the
  callee alone does not (`repl/trailing.rs`: `top_level_op` is no longer
  gated on `is_bare`; the balanced/unbalanced scope rows of
  `quoted_cond_list_operator_is_complete` pin both sides).

Keep the contrast: the neighbouring `*` **precision** guard `v < 0` stayed a
comparison, because a `*` precision of 0 *is* a precision — pinned by
`star_precision_zero_rounds_to_integer`. And a guard deleted because a
downstream rule already reports the same thing (the arithmetic
"value too great for base" guard: the out-of-base digit ends the digit run and
the parser's trailing-input rule bails) moves only the `╰╴at …`
source-location line — the message and the exit status are unchanged, so pin
that pair at the user surface
(`arith_digit_outside_base_reports_the_syntax_error_and_fails_the_command`).

## A mutation filter rooted at a module's `tests` excludes its submodules

The first `// mutants:` map for `parse/case_block.rs` anchored its nextest
filter at `test(/^parse::case_block::tests::/)`, so
`parse::case_block::literal::tests::*` never ran under the gate. That hid a
real miss: `tokens_to_case`'s empty-slot guard
(`closed.get(in_idx + 1..esac_idx)`) mutated to `in_idx - 1` scans the token
before `in`; `case x; in esac` (accepted because the case word is `;`-trimmed)
then sees a real `;` and reports the empty-clause error, but the filtered
suite was green. Broadening the filter to the module prefix
(`test(/^parse::case_block::/)`) ran 20 tests and killed the `-` twin;
`a_separator_before_in_is_trimmed_out_of_the_word_slot` pins the accepted trim
directly. The `*` twin (`in_idx * 1`) no longer sits in the registry:
re-running this map for task #569 caught it on the current tree, so its old
equivalence claim (the slot starts at the `in` keyword, never a `;` byte, so
the guard's answer cannot change) no longer holds. Rule: a per-file filter
must anchor at the module (or the crate), not at its `tests` submodule, or the
gate silently under-tests every nested test module.

## A probe only counts if the mutation landed and the filter is the map's filter

Hand-fed mutation probes during task #549's gate lied twice. A `sed` whose
pattern doesn't exist rewrites nothing, and the "green under the mutant"
reading that proves equivalence (CATCHING_MUTANTS rule 1) then just reports
the clean tree; and a probe run with a narrower filter than the file's
`// mutants:` map answers a different question — the map's binaries are where
several kills live. Both checks are cheap: `diff` the file against the
pre-mutation backup before trusting a probe, and run the probe with the map's
own `-E` filter, binaries included. The tool's verdict is the only
authoritative one; when a hand probe disagrees with a gate run, the probe is
wrong.

Pins: this is process, not behavior — the first probe written for
`parse/wait_block/gate.rs` (rule 19's one-row-per-operand test
`each_gate_operand_decides_once_on_its_own`) survives every mutant it should
kill in the hand loop yet kills them all under the tool.

## Gamma's per-workspace lock lives under the user cache directory, not in `--cache-dir` (task #895)

`cargo-gamma` 0.4.0 takes a process-held lock in
`$XDG_CACHE_HOME/cargo-gamma/<workspace-identity>` (the identity is a
hash of the workspace root) and only one `cargo-gamma` command may
operate on an original workspace at a time — the lock applies even
when `--cache-dir` redirects the reusable state. Distinct
`--cache-dir`s alone therefore do not parallelise shards: all but one
shard fail with "another `cargo gamma` run is already using ...".
Concurrent shards from one checkout need a distinct `XDG_CACHE_HOME`
per shard as well (in addition to a distinct `--cache-dir` and
artifact dir); the gate's `tools/mutants_gate.py` sharded runner does
this. Reusing a `--cache-dir` across runs is fine (incremental).

**Retaining every shard's cache is not fine** (task #902).
A sharded gate run keeps one `--cache-dir` and one `XDG_CACHE_HOME`
per shard (~1.3G of instrumented build each), so retaining them all
made `mutants.out.gate/` grow as groups × shards × ~1.3G — 58G for
13 groups at `--shards 4`, against a 10G hard limit, while the verdict
data (merged and per-shard reports) was 20M. The caches hold no
verdicts and are only needed while shards run concurrently, so
`tools/mutants_gate.py::run_group_sharded` prunes them by default
after a successful `cargo-gamma merge` that produced the merged
report, retaining only the `shard-*` reports and the merged report
(`--no-prune-caches` keeps them, e.g. for hint promotion). Pruning
must never run on a shard or merge failure or a missing report — an
unmerged group is then the only record. Pins:
`tools/mutants_gate.py::run_group_sharded`,
`tools/mutants_gate.py::prune_group_caches`.

## Gamma suppressions are in-source comments, placed above the statement (task #888)

`cargo-gamma` 0.4.0 has no allowlist file: an equivalent mutant is
suppressed by a comment-form directive directly above the statement
that contains it — `// #[gamma::skip(<mutator>, reason = "…", tag =
"equivalent")]` — one directive per exact mutator (never a family).
Placement is the statement's scope: a directive above a method chain
suppresses every mutant in the chain, so put it above the
`.attach_opaque(...)` line itself to spare the chain's killable
literals. Verify with `cargo-gamma list mutants --file <path>` (it
takes no workspace lock, unlike `run`): the row gains a
`[suppressed: comment]` marker and the count moves by exactly the
intended rows. Survivors are never suppress-eligible (`cargo gamma
suppress` refuses them by design); only timeout/OOM (and `unviable`
with an explicit `--eligible`) go through that command. Two shapes
proved unobservable and were suppressed this way: a `Suggestion`
attached with `attach_opaque` (no error-stack hook is installed, so
its text never reaches output) and `split`'s error arm (the value
suffix keeps the original trailing NUL, so `from_bytes_with_nul`
cannot fail). Pins: `safe/builtins/src/mkdirat/parse.rs`,
`safe/builtins/src/mkfifoat/parse.rs`. (The `argparse.rs` `split`
error arm needed no directive after its `bail!` rewrite: the literal
inside the macro generates no `literal.str_to_*` mutant at all.)

## Gamma 0.4.0 report statuses: `CompileError` is unviable, and hangs land as `Killed` (task #889)

In `gamma-report.json` (schemaVersion 2) the status vocabulary is
`Killed`, `Survived`, `Timeout`, `NoCoverage`, `RuntimeError`,
`CompileError`, `Ignored`, `Pending` — there is no `Unviable`,
`OutOfMemory`, or `Uncovered` spelling in the report, and a fresh
single-file run still reports `populationComplete: false` (do not gate
on it). `CompileError` mutants did not compile and are the unviable
population: they are excluded from gamma's assertion-killed score,
whose denominator is killed + timeout + out-of-memory + survived +
uncovered. In this repo `Timeout` and out-of-memory verdicts are not
observed in practice: a hanging mutant is killed first by nextest's
10 s slow-timeout (terminate-after 1) and a runaway-allocation mutant
by the memory abort, both of which gamma reads as a test failure, so
the report shows `Killed` and the diagnostics bundle reports
`timeout: 0, outOfMemory: 0`. Only mutants in tests with a widened
slow-timeout kill (40 s / 120 s in `.config/nextest.toml`) can
outlive nextest and reach gamma's 20 s `minimum-test-timeout`. Pins:
`tools/mutants_gate.py` tally/check (`Timeout`/`OutOfMemory`/
`NoCoverage` in the denominator, `CompileError` excluded), probe runs
on `safe/fdshell/src/nest.rs` and `safe/builtins/src/argparse.rs`.

## `last-gamma-run.json` holds only the last campaign; promote hints per file (task #890)

`cargo-gamma` 0.4.0 writes one `last-gamma-run.json` per cache, and
each campaign overwrites it: a combined multi-file gate run promotes
only its last group with a bare `cargo gamma hints` (measured in
#890: a nest.rs + editor.rs run promoted nest alone, 10 records; a
following editor-only run merged 22 more and preserved the 10). The
same applies per shard with `--cache-dir`. Promote after each file
(or each shard's cache) and use merge (the default), never
`--replace`, on a partial population; verify the hints file lists
every intended file group and that a re-run of `cargo gamma hints
--dry-run` reports 0 added/updated. Hints are consumed only under
incremental behaviour (`incremental = "build"` / `--incremental
build`); in `gamma-diagnostics.json`, cold runs show
`phases.sweep.accounting.initialExactHints` 0 and warm runs show it
> 0 with the exact-hint execution in the hundreds of milliseconds —
the phase evidence that reuse actually happened, not a wall-time
guess. Pins: `gamma.toml` hints section (measured cold/warm
diagnostics for `safe/fdshell/src/nest.rs` and
`safe/fdshell/src/repl/line/editor.rs`), `gamma-hints.yaml`.

## Disable a noisy mutator by name instead of suppressing its mutants (task #903)

`try.propagate_to_unwrap` generated more suppression noise than bug
findings: 75 `// #[gamma::skip(try.propagate_to_unwrap, …)]`
directives in 29 files at HEAD, mostly for `?` sites (syscalls,
`ForkCell` borrows, `ShortCStr` invariants) that cannot fail in a
test under the no-mock/no-injection test architecture, and
function-level directives hid every `?` in the function. The fix is
one config line, not 75 annotations: `mutators = ["@default",
"!try.propagate_to_unwrap"]` in `gamma.toml` — the `!` prefix
subtracts exactly that mutator from the preset (selectors apply left
to right; use the exact name, not the `try` family, so a future
family member is not silently disabled). There is no `exclude` key
for mutators in cargo-gamma 0.4.0 and `--mutators` replaces the
whole list, so the exclusion must live in `gamma.toml`; the gate
picks it up without a script change because
`tools/mutants_gate.py::gamma_argv` never passes `--mutators` and
`tools/mutants_gate.py::mutated_files` runs a bare
`cargo-gamma list mutants` — both read `gamma.toml` from the
workspace root. `gamma.toml` itself is invisible to the gate's
`--changed` selection (`*.rs` only), so prove the config with
`cargo gamma list mutants --file <path>` on a sample (zero
`try.propagate_to_unwrap` rows, other mutators still listed) before
deleting any directives, then re-prove after. Stale
`gamma-hints.yaml` entries for vanished mutants need no regeneration:
hints are scheduling guesses and stale ones fall back to cold
scheduling. Pins: `gamma.toml`, `tools/mutants_gate.py::gamma_argv`,
`cargo gamma list mutants --file safe/fdshell/src/fatal.rs`.

## A comment `gamma::skip` suppresses by mutator within the next function, not by site (task #869)

A `// #[gamma::skip(<mutator>, …)]` comment suppresses **every** mutant
of that mutator in the function that follows it — `cargo gamma list
mutants --file` is the authority, and removing one duplicate skip
leaves the others suppressed. A marker naming one site therefore
over-suppresses whenever the function holds another site of the same
mutator: in `safe/fdshell/src/run/async_job.rs::record_job` the
`stmt.delete_call` skip written for `give_the_group` also suppressed
`record_status(Exited(0))`, whose deletion the existing tests kill
(`a_conditional_records_one_job_per_iteration`), and in
`safe/fdshell/src/wait/arm/reap_at_fire.rs::reap_task` the skip written for
`record_status` also suppressed `add_child_times`. Isolate a site
first — `let _ = call()` removes the `stmt.delete_call` mutant for
that call alone — and only then keep a skip for the site that truly
survives the mapped oracle. The marker's `invariant:` states the
condition and the skip's `reason:` the proof (what was applied as
source, which oracle passed); copying one into the other certifies
nothing. Pins: `safe/fdshell/src/run/async_job.rs::record_job`,
`safe/fdshell/src/wait/arm/reap_at_fire.rs::reap_task`.

## Gamma lists files by extension discovery, not cargo target membership, so `build.rs`-compiled bins need a gate-side subtraction (task #904)

`cargo-gamma list mutants` finds every `*.rs` under the workspace, including
`tests/bins/` inputs that only a package's `build.rs` compiles with a bare
`rustc` (`safe/fdshell/build.rs::compile`). Gamma's instrumented build then
re-enters `build.rs`, and plain `rustc` cannot resolve `::gamma_rt`, so every
shard fails with status 3 (`failed to compile <name>`) — measured on
`fd_probe.rs` (107 mutants) and `report_injector.rs`, and also on
`exec_ok.rs`, a declared `[[bin]]` that `build.rs` recompiles, so "not a
target `src_path`" alone is not the predicate. The gate subtracts
`tests/bins/` files named by a `compile("...")` call in a package-root
`build.rs` or not the `src_path` of any target of that package
(`tools/mutants_gate.py::build_script_compiled_files`, called from
`select_files`), and such bins carry no `// mutants:` comment. Pins:
`tools/tests/test_mutants_gate.py::BuildScriptCompiledFilesTests`,
`tools/tests/test_mutants_gate.py::SelectFilesTests`.
