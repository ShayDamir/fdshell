# Tokenizer and byte scanners

## A block-keyword scan seed must measure the keyword, not the prefix
**The premise is "the length measures the keyword".** Score `kw_len` on the
*prefix-stripped* word: with a `time [-p]` prefix in front of the keyword,
testing `starts_with` on the raw run sends `if`/`for` down the 5-char `else`
branch, so the scan starts 3 bytes *past* the keyword and skips the head of
the condition. There the equivalence breaks — a nested keyword lives there:
`time for fi in 1; do echo $fi; done` scanned the seed after the nested `fi`
and closed the block at `done` (the unprefixed form closes at the nested
`fi`). `segment/block/keyword/tests.rs` pins the prefixed scan to end exactly
where the unprefixed one does (`+ time_prefix_len`), which makes the seed
measurable.

## A tilde-prefix scan is killable at the slash and at the word end (task #513)

fdshell has no password database, so `substitute/tilde.rs`'s arm expands only
a `~` followed by `/` or the end of the word, and pushes `~` **literally** for
every other `~x…` — byte for byte the text a suppressed prefix produces, with
the same mask bit and no provenance span. Task #281's `prefix_quoted` inherits
that split, measured with `cargo mutants`-style hand mutations on the full
suite:

- **Killable (the arm can change its mind):** the prefix check itself
(deleting it is the old bug),
  the **inclusive** `/` bound (`0..=end` → `0..end`: kills `~"/*"`), scanning
the whole word instead
  of stopping at the first `/` (`0..=end` → `0..bytes.len()`: kills `~/"x"`,
i.e. a quote *after* the
  slash), the short-mask padding `unwrap_or(false)` → `unwrap_or(true)` (kills
bare `~`), and `any` →
  `all` (kills `~"/*"`, whose `~` bit is `false`).
- **Resolved by task #569 (the accepted rows are measured now, not argued):**
the
  quoted-character **inside a `~user` prefix** (`~ro"ot"/x`) is pinned at
helper
  level by the unit rows in `substitute/tilde/tests.rs` — each row feeds the
  guard the text the program rejects and asserts the guard's own answer
  (rule 19), so `== → !=` on the slash, the disjunction's `|| → &&` and
  `<= → >` fail on it; the file gained the mutants map naming those rows plus
  the `env_assign`/`loops`/`quotes` e2e rows. The backslash branch is gone
from
  `prefix_quoted` ("deliberately not consulted"), so the `\X` half of the old
  claim has no site. Read `~"a"/x`, `~a"b"/x` and `~\/x` as documentation pins
  of the agreement, not as kill pins.
- **Resolved by task #513:** the no-slash fallback `position(...) → None`,
written
  `unwrap_or(bytes.len())` → `unwrap_or(0)` — the old
"whole suite green under it" proof is stale.
  Applying it on the current tree fails 20 rows (reproduced twice), killed by
the task #321 pinned:
  `substitute/tests.rs::quoted_tilde_prefix_stays_literal` plus the
`env_assign`/`loops`/`quotes`
  e2e rows. The source stays as written; the mutant is killable.
- **Task #321's span check is killable the same way:** deleting
`spans.iter().any(...)` is the bug
   (`~""` expands), the exclusive bound `1..=end` is killed by the `""~/x` row
(bash keeps it literal,
   so index 0 is in the prefix), the inclusive `i <= end` by `~/""` and
`~/x""` (the pair sits after the
   prefix's end and bash expands), and a whole-word span scan by `~/""`.
Resolved by task #513: the
   recording gate that accepted `span_open ==` → `<=` (equivalent because
`cur` only grows after a pair
   opens, so `<=` answered like `==` — re-proven by hand on the current tree)
is now written
   `matches!(cur.len().cmp(&span_open), core::cmp::Ordering::Equal)` — no
operator site, so the family
   is gone from `--list` (rules 3/22/24). The exact-list rows of
   `parse/token/tests.rs::empty_quote_pairs_record_their_closing_index` keep
both sides of the
   predicate pinned.

## A text-replacement drift counter must be signed when replacements can shrink
`alias_expand` tracked the byte-offset drift between original token spans and
the edited line as `usize`, doing `*delta += value.len() - (e - s)`. A value
shorter than the word it replaces (or an empty alias) underflows `usize` — a
debug panic (SIGABRT) and, in release, a wrapped offset that mispositions
every later replacement. The drift is a *net length change* and is
legitimately negative, so it must be an `isize`. For the
out-of-range/invariant path, cast the offset with `s as usize` and let the
`Option`-returning `get(..)` bounds-check it: a negative `isize` wraps to a
huge index that `get()` rejects with `None`, which maps to a `Never` — no
`try_from`, no panic.

## A pre-parse text rewrite is re-tokenized: generated `#`/keyword bytes are re-recognized
`alias_expand` and `brace_expand` rewrite the line text before `parse`, and
the tokenizer runs on the result — so a generated word that starts with `#` at
a word start begins a comment (`echo {#a,#b}` runs `echo` with no arguments)
and a generated word that is a block keyword in command position is recognized
as one (`{if,fi} hi` fails with `missing 'then'`). bash recognizes comments
and keywords in the *original* input and keeps the expanded bytes literal for
both (`echo {#a,#b}` prints `#a #b`, `{if,fi} hi` runs `if`). Any new
pre-parse rewrite inherits this behavior (the README documents it for brace
expansion).

A text-rebuilding pass must know the **parse-level role** of the word it
rewrites, and ask that role from the parser's own owners — never re-derive it
(task #324). Brace expansion rewrote `cat <&{3,4}` into two valid `<&3`/`<&4`
redirects, last one won, where bash refuses the operand outright (POSIX XCU
2.7 `worddef`: exactly one word — `{3,4}: ambiguous redirect`, rc 1, nothing
opened). The pair *(word as written, expanded words)* exists **only** inside
`brace_expand::rebuild`: every offset has moved, the parse layer cannot tell
`cat <&3 <&4` from a script that wrote exactly that, so no span-based
parse-time rule can express the constraint; the rule runs where the pair
exists (`brace_expand/redirect_guard.rs`), and its one role —
"at which byte does this token's redirect **operand** begin" — is answered by
`parse/redirect/operand.rs`, which delegates to the parser's owners
(`bare::is_bare`, `quoted_bytes`, `token_fd`, `redirect_op`, the `&>` family's
`op_end`) pinned against `parse_redirect`/`parse_bg_redirect` by
`parse/redirect/operand/tests.rs::the_operand_slice_is_the_operand_the_parser_derives`
(the ONE-predicate idiom: "A `|` preceded by `>` is the `>|` operator byte").
Four shape rules make the guard a one-liner, each buying a measured row: the
count is taken on the **operand region's** expansion, counting **non-empty**
words (bash's own count: `{,zz}` is `zz` and stays legal, `{,}` bails), so a
brace in an io-number prefix is outside the rule for free and the message
names the operand as bash writes it (`>x{a,b}`, `>%{a,b}`); the guard runs
**before** the parse, so the command opens nothing: `>{a,b} 2>z` leaves `z`
absent (bash parity), and a redirect that *precedes* it stays unopened too
(`echo x >out >{a,b}` leaves no `out`, where bash opens it); the protected
words of `brace_expand/protect.rs` (assignment, case words/patterns,
here-string words, heredoc delimiters, terminator lines) never reach it, and
`operand_offset` returns `None` for `<<`/`<<<` —
`tests/brace_expand.rs::a_protected_word_stays_literal_while_a_redirect_operand_bails`
is that detector; and the token-text answers are decoded by the tokenizer's
own record: a mask region ending strictly before the offset, and an empty-pair
anchor at or before it, each add two stripped bytes (one run per pair, one
anchor per empty pair — the tokenizer's own facts, pinned by
`parse/token/tests.rs`), exact on the reachable domain the io-number gate
draws. A quoted io-number prefix is outside the rule only after the mapping:
`cat "2">{a,b}`, `cat '2'>{a,b}` and the dup arm `echo x "2">&{a,b}` are rc 1
naming `{a,b}`, nothing opened, as bash does. Pins:
`tests/redirect.rs::brace_expanded_redirect_operand_is_ambiguous` (the
matrix), `…::brace_expanded_redirect_operand_parity_rows` (the kept
divergences — `>{,zz}`, `cat {3,4}>f`, the unopened preceding `out`, the
`<&word` rows #370 owns),
`…::ambiguous_redirect_fails_the_command_and_continues` (the guard's report
now fails only the command — bash parity, task #179). Coverage records the
guard's `span.get(off..)`/`ShortCStr::from_vec` and `operand_offset`'s
in-range slicing `?`s as **unreachable by construction** (a raw span is never
shorter than its quote-stripped text; source bytes are NUL-free).

## Slice the word vector, its quote mask, and its quoted-flag vector with the same offset
`CommandLine` keeps `args`, `args_mask` and `args_quoted` as parallel,
equal-length vectors: `args[i]` is described by `args_mask[i]` (per-byte quote
mask) and `args_quoted[i]` (the word's raw span contained quotes). Any
dispatcher that drops leading words — the binary in `exec`/`become`, the
`builtin` keyword, the `set`/`--` flag, the `timeout` keyword — must slice
**all three** by the same offset. `replacer/external.rs` passed
`args.get(1..)` against the *full* `args_mask`, so every argument carried its
predecessor's mask and `exec printf "[%s] " x "a b"` word-split both the
quoted format and the quoted argument. The defect is silent for single-word
commands, which is why it survived. A missed third slice is just as silent —
it disables the quoted-empty-word fix (task #76) for one path with no error.
Correct sites to copy from: `replacer.rs` (`.get(2..)` on all three),
`intercept/set_positional.rs` (`.get(1..)` on all three),
`intercept/timeout_cmd/parse.rs` (`.get(2..)` on all three). Rule for the
regression test: pin the *offset*, not just the symptom — use words with
**different** quoting (one fully quoted, one not), otherwise an off-by-one and
an off-by-two slice are indistinguishable.

The same rule at struct granularity (tasks #549/#550): the parallel carriers
are now **named fields of one struct** — `word`, `mask`, `spans`, plus the raw
`start`/`end` — so any method that shifts the word must shift every carrier in
the same step. `Token::take_open_paren` moves byte 0, mask bit 0, every
closed-span index (`saturating_sub(1)`) and `start` together — exactly the
shape task #321's rule predicted. Pins:
`parse/token_word/tests.rs::take_open_paren_answers_with_the_exact_shifted_tuple`,
`parse/tests.rs::test_token_mask_is_parallel_to_the_word`,
`parse/token/tests.rs::empty_quote_pairs_record_their_closing_index`.

## An empty quoted region contributes no bytes, so the per-byte mask cannot say "this word was quoted"
The tokenizer stores a word as its unquoted bytes plus a per-byte quote mask
parallel to them. A quoted region that expands to nothing — the `""` in
`""$(true)` — contributes **no bytes** to either, so the mask of `""$(true)`
is all-`false` over `$(true)`, indistinguishable in shape from an unquoted
word. `fully_quoted` (an empty or all-`true` mask) therefore cannot serve:
`""$(true)` is not fully quoted (the middle is unquoted), and the empty-mask
case it does catch (`""` alone) is already one word via the fast path. The
information has to come from the raw token span: `end - start > t.len()` ⇔ the
word contained quotes *or escapes* (an escape like `"a\"b"` keeps both bytes,
so the span is longer too — intended, since bash keeps such a word whole as
well). That derivation lives once in `parse/word_quoted.rs` and is carried as
a per-word `Vec<bool>` (`CommandLine.args_quoted`, `ForBlock.words_quoted`)
alongside `args`/`args_mask`; `substitute_args` and `expand_for_words` use it
to turn "zero fields after splitting" into one empty word (bash:
`set -- ""$(true); echo $#` → 1), **except** for a fully quoted whole-word
`$@`, whose mask is all-`true` and which *is* the positional words, so an
empty deque yields none at all (task #219 — see
"The quoted-empty rule must not fire on a fully quoted whole-word `$@`"). Do
not "fix" the span test into a quote-only test — the escape bytes are
load-bearing.

## A keyword word is gated on its raw span, and the span scan stops at the word break

POSIX §2.9.1 recognizes a reserved word only when it is unquoted, and
fdshell's gate is `keywords::quoted::quoted_word(line, word_end)`: the quote
bytes of the word's own raw span. It is **called**, never re-derived — keyword
recognition opens with it through `keywords::quoted::keyword_is_quoted` (byte
level: block-depth scan, closers) and the token level reaches it through
`parse::word_quoted::keyword_word` (dispatch openers, the `in` searches, the
definer, braces), because a byte-identical private duplicate of a quoting rule
is what drifts (task #323). **The gate measures the keyword's own bytes**
(task #413): a word carrying a byte that breaks it is a keyword *glued* to an
operand, the row's matched literal prefix proves those bytes carry no quote
byte, and what sits behind the breaking byte is the operand's — bash splits
the word there, so `done>f` and `done>f"f"` are one keyword word either way.
Only a word that is nothing but its keyword is measured on the span. That
proof is the **byte-level** readers' alone: the token-level reader hands the
gate quote-removed text with the *raw* span end, so its `word.len()` is not
the span's length and the keyword's own bytes have to be located in `line` — a
fully quoted word whose text carries a break byte (`"done x"`, `"fi>y"`) then
reads its own bytes, finds them inside the quote, and stays data as bash does;
taking the length off `word` instead moves exactly those words, silently. Pin
both answers:
`keywords/kind/tests.rs::closers_carry_their_block_closer` (glue, quoted
operand, `>>`/`>&`),
`keywords/kind/tests.rs::a_glued_opener_with_a_quoted_operand_is_scored`,
`keywords/kind/tests.rs::a_quoted_keyword_word_stays_data_at_the_gate`,
`keywords/kind/tests.rs::the_gate_of_an_unalignable_word_is_the_row` (the pin
that sees the alignment fail), e2e
`tests/block_redirect.rs::a_glued_closer_takes_its_redirection` and
`tests/block_redirect.rs::a_quoted_keyword_word_in_a_block_stays_data`; the
non-glue answer stays pinned by
`keywords/kind/tests.rs::non_keywords_and_the_time_prefix`. The per-byte mask
and `fq` are **not** the gate: `""if`/`''if` carry no mask bit on the keyword
bytes and are command words in bash (rc 127); `i"f"` is quoted but not fully
quoted (bash: `if: command not found`). A `\if` word needs no arm: its text is
`\if`.

The span scan stops at the byte that breaks a word, and that set includes `(`
and `)`. Consequence: the **POSIX definer token carries its trailing `(`**
(`f'oo'()` tokenizes as `foo(`), so a scan from the token's end breaks on that
`(`, never reaches the quote bytes before it, and `quoted_word(line, end)`
calls a quoted word unquoted. Both granularities need a fix: `is_definer`
pairs the span test `word_quoted` (span longer than the text ⇔ quotes *or* the
glued `(`) with `quoted_word`; at byte level
`keywords::function::function_def_name` measures the **name's own bytes**
(head minus its `(`, or the name word's end in the keyword form), since that
rule is the recognizer the quote-removal rewrites feed — ungated,
`function 'f'() { … }` defined `f`. Pin both: `f'oo'() { :; }` kills only the
token level, `function 'f' { … }` only the byte level.

Gating a keyword is a parity win only where a command of that name exists:
fdshell has `time`/`wait` builtins, so their quoted forms already match bash.
With **no** builtin of the name the site stays quoted-blind **permanently**:
`break`/`continue`/`return`/`umask`/`unset` are parse keywords, and the
decision has a mechanism. A command **argument** is an expansion surface, so a
builtin's argv receives `%f` as the fd's *number* (measured: with `%f` bound
`echo %f` → `8`) and `unset %name`, a documented feature, would close nothing
— reading the raw token word is why the word is a keyword. `LoopControl` is an
in-process return value, so a `break` builtin in a forked pipeline stage ends
the child silently and controls nothing; the visible `not found` is the honest
failure. A quoted-only gate leaves **two implementations of one rule**, so one
command answers differently by spelling (`'break' 1` rc 0 from a builtin,
`break 1` rc 1 from the keyword): quoting must not change what a command
means. Fences:
`tests/quotes.rs::the_quote_bytes_of_a_control_keyword_are_transparent`,
`tests/quotes.rs::a_quoted_break_and_continue_still_control_the_loop` (a gate
prints `after` where bash prints nothing),
`parse/detect_keyword/tests.rs::the_quote_bytes_of_a_control_keyword_are_transparent`;
cost: `tests/quotes.rs::the_five_names_have_no_builtins_pinned`
(`command umask`, `builtin break` rc 1, owner #473, closed).

**A byte-level gate must be fed the byte its own word starts at.**
`function_def_name(word, line, start)` walks `line` from `start`, so a caller
handing it *trimmed* text with the run's **untrimmed** start shifts the walk
left by the leading whitespace: `segment/group/prefix.rs::definer_at_run` did,
and the multi-line `function 'f' { … }` verdict flipped with the
**indentation width** — a verdict that moves with the indentation is the
signature of a misaligned byte offset. The sibling scan carries the term
already (`keyword_block` seeds with `start + leading_ws + kw_len`, see
"A block-keyword scan seed must measure the keyword, not the prefix"); the
definer needs it identically: each caller aligns itself (`segment.rs`,
`block::open_block`, `definer_at_run`; `midrun::span_end` by construction)
with `keywords::leading_ws`. Walk, don't sum: `head_len + gap + len` against
trimmed text is what hides the shift. Pin `start > 0` with a gap ≥ 2, the only
measurable shape, and the multi-line quoted-definer **stdout**
(POSIX_COMPATIBILITY.md: the body runs as a group statement).

## Token spans are the contract of the pre-parse rewrites: every word boundary must move `start` as well as the word flags
Every branch that ends a word must advance the tokenizer's `start` position in
addition to clearing the word flags (`word_reset` in `parse/token/step.rs`
clears only flags; `start` is the position half). The `|` arm reset the flags
but not `start`, so a word after an *unspaced* `|` inherited the previous
word's start (`a|b` → `b` spanned `(0,3)`). Task #83 filed it as
"latent, not user-observable" after checking the caret errors (which use the
live `pos` counter) and `semi::token_range` (first-token start); the real
consumers were the pre-parse rewriters, which slice the line with exactly the
token spans and run on every line: `alias_expand` (`command_positions` returns
the token after each `|` *with its span* and `expand_at` replaces that byte
range — `alias g=…; echo hi|g` rewrote `hi|g` and deleted `hi|`) and
`brace_expand::rebuild` (per-token `line[start..end]` + re-emission of the
`line[pos..start]` gap — a `start < pos` gap slice is invalid and the span
covers already-emitted text, so the prefix was duplicated: `echo hi|b{x,y}` →
`echo hi| hi|bx hi|by`). Rule: when auditing a span/index bug, grep for every
reader of the tuple element, not just the one the symptom names.

## The metacharacter boundary is a keyword-word rule: one byte set, one reserved list, read at both granularities (task #396)
Bash's tokenizer ends **every** word at a metacharacter; fdshell's word
segmentation does not, and the open general break stays the work of tasks
**#316/#470/#422/#499**. What task **#396** adopted is the **narrow** rule:
the boundary applies only when the accumulated word is exactly a word of the
one reserved list (`safe/fdshell/src/keywords/reserved.rs`), read through the
one byte set (`safe/fdshell/src/bytes.rs::word_break`) at **both**
granularities so they cannot drift — the byte scans (the scan-back in
`safe/fdshell/src/keywords/quoted.rs`, the recognition boundary of
`safe/fdshell/src/keywords/kind.rs` as measured by
`safe/fdshell/src/segment/block/length.rs::opener_len`, the clause scorer
`safe/fdshell/src/keywords/position/clause.rs`) and the tokenizer's split arm
(`safe/fdshell/src/parse/token/step/keyword.rs`). A second word-break list or
a second keyword list on either granularity is the drift this entry exists to
prevent. **Not part of the rule:** the definer's glued `(` token (a
non-reserved name — `f'oo'()` and `function 'f'` keep their word, as that
rule's pins insist), and gated words — a quoted or escaped keyword keeps the
word whole (POSIX §2.9.1, the raw-span gate of
LESSONS: "A keyword word is gated on its raw span"). `wait` and `time` are
**not** on the list (`wait` is no bash reserved word, `time` a prefix), so
their glued spellings answer what they answered before. Pins:
`safe/fdshell/src/keywords/reserved/tests.rs` (the list),
`safe/fdshell/src/parse/token/tests.rs` (split and gates at token
granularity), the glued `for`/`if`/`while`/`until` family in
`safe/fdshell/tests/loops.rs`, and the glued-closer and definer families in
`safe/fdshell/tests/block_closers.rs` and `safe/fdshell/tests/group.rs`.

## `next_boundary`'s `run_start` reset is load-bearing for block text: word state, and (since #234) the region anchor
The `;`/`\n` `run_start` reset in `cond/boundary.rs::next_boundary` is
load-bearing **for block text** in two ways. (1) It clears `word_active`, so a
closer written at the start of a physical line is scored
(`state.at_word_start()`), and it anchors the group-opener rule
(`group_at_run`: a brace opens a group only at a run start). Forgetting the
reset swallows a block's trailing operator into its text. (2) Task #234
replaced the `heredoc::skip` window with a region walk anchored at the
**physical line start** of the run (`cond/boundary/body.rs::regions` →
`line_bodies_for_line`), which is what makes the pinned
`tests/heredoc.rs::block_heredoc_cond_run_and_and_in_body_splits_part` split
survive: block text (`if … fi`) travels whole through `run_cond_list` with its
condition bodies inside the span, so a `;`-terminated `<<` in a block
condition (`if cat <<X; then`) has its bodies on the block text's following
lines. Before #234 that was only visible through the run window — with it, the
region scan always sees the `<<` of the physical line and walks the body
region: its top-level `&&` splits the part (rc 1 `missing 'fi'`, bash rc 2),
while every other region byte stays opaque. Top-level statement segments are
not affected by either mechanism, because their part text is a subslice of the
command bytes only — the body regions travel separately as `run_cond_list`'s
`bodies` (Task #79) — so `next_boundary` never sees a `;`-terminated `<<` run
with a body at top level; the killing case is the block wrapper. The split
pins are `block_heredoc_cond_run_and_and_in_body_splits_part` and
`block_body_heredoc_delimiter_line_operator_is_region_data` in
`safe/fdshell/tests/heredoc.rs`; the top-level window semantics are covered by
`heredoc_after_semicolon_word_drives_boundary_skip` and
`heredoc_attached_operator_before_semicolon_is_not_a_delimiter`, which the
region anchor keeps green unchanged.

## A word-start `#` ends at its newline: the cond scan must land *on* it, not past it
A `#` at a word start comments out the rest of its **physical** line, so no
`&&`/`||` written in comment text may split a cond list (bash). The cond-list
boundary scan (`cond/boundary.rs::next_boundary`) is a byte walk with no token
layer under it, so the rule had to be added there: at a word start
(`state.at_word_start()`, the same gate the block scorer uses — a `#` inside a
word (`done#c`, `x#y`) stays data, and a `#` in a quote / backtick / `$( … )`
region is covered by the existing bare-guard) skip the comment with
`scan::comment_end`. Only the **keyword-block** paths showed the defect: the
segment scanner ends a *plain statement* at the `#`
(`segment/group/span.rs::statement_end`'s `Boundary::Comment` arm) and a
`{ …; }` group ends there too, so their text never reaches `run_cond_list`
with a comment tail; a keyword block's span (and task #232's mid-run span)
carries the closing keyword's whole run, **comment included**, because
`scan_block`'s runs break only at `;`/`\n`/end-of-input (trap 1 of
"A keyword block is opaque to the cond-list split"). Fixing the split is
enough because the **parse layer stops at a comment inside a part's text**:
`… done # c ; echo after` was already parity, so once the operator stops
splitting, the comment's tail text is inert — pinned
(R4/`a_comment_tail_next_to_a_block_stays_inert`) so the day the parse layer
changes, the pin names #296.

**Landing *on* the newline that ends the comment is the load-bearing choice**,
and `scan::skip_comment` (which lands *past* it) is the wrong helper here: two
arms of the scan are keyed on the `\n` byte — the heredoc **region** arm
(`body::step`) and the **run-reset** arm (`run_start = i`, `place =
Place::Command`, `state.word_active = false`, the entry above). A
`;`-terminated operator line whose run ends in a comment (`if cat <<X; then #
c`) must still reach the region arm for its bodies on the following lines:
`boundary_of(b"if cat <<X; then # c\nbody && x\nX\nfi") == (26, false)` is the
pin, and landing past the newline turns it into `(35, false)` — that row is
the mutant-killer for this decision. Landing on the newline also keeps the
comment's own run in the run-reset arm, so the operator on the **next** line
still splits (`… done # c\n&& echo x` → 36).

The rule is shared, deliberately: `cond/boundary/gate.rs::gate_end` (the gate
of a short-circuited `||`) takes the same arm, because the gate's own `\n` arm
is the gate's end — a `;` written inside the comment must never end the gate,
since `run_cond_list` resuming there resumes **inside comment text**
(`true || if :; then :; fi # fi ; echo tail` ran `echo tail`; bash prints
nothing). And deliberately **not** shared:
`cond/boundary/body.rs::operator_in_region` gets no comment rule. A here-doc
**body** region is literal text — bash reads a `#` there as data, and the
split inside a block-carried region is pinned
(`tests/heredoc.rs::block_heredoc_cond_run_and_and_in_body_splits_part`).
Neighbours filed with their own owners, all pinned with their current result
in
`tests/cond_blocks.rs::a_comment_at_a_block_edge_keeps_the_filed_divergences`:
**#404** a `#` line inside a `{ …; }` body **landed** in task #404
(LESSONS: "A comment-terminated line ends a brace group's body, and no keyword block's"),
**#405** a word after the closing keyword **landed** in task #405
(LESSONS: "The closer tail's stop is load-bearing: only an ordinary word bails")
— the `fi x#y` row reaches the house rc-1 convention now, and only its glued
`done#c` row, where the closer never closes, stays pinned at its measured
value, **#406** a `&&`/`||` at the start of a physical line **landed** in task
#406
(LESSONS: "An operator that opens a physical line reports; the join needs a command on the other side")
— its `echo a # c` + `&& echo y` row reaches the house rc-1 report now, and so
does the comment-head row `if :; then` + `#c` + `&& echo y` + `fi`, because
the parse layer reads comment text only up to its newline and the body the
cond layer is handed opens with the operator, **#304** the region position
gate (**landed**: a region claimed by a word of the block's *body* is the
body's own data, and the `# c` row of that family is **parity** — its region
half closed here, its **statement-level** half closed by the
comment-terminated line of task **#333**, pinned in
`tests/heredoc.rs::a_comment_behind_a_heredoc_line_is_the_statement_level_parity`;
the redirect after the closing keyword is no longer a divergence — task #298's
block tail).

## A single-quoted literal is stored in the double-quote escape form
Task #141 gave the tokenizer a single-quote state, but the quote **mask**
stays `Vec<bool>` — it is read by ~15 consumers (word splitting, globbing,
param-op patterns, clobber/redirect detection, `word_quoted`, `args_quoted`,
for-list words), and a per-byte quote *kind* would touch every one of them.
**Task #285 paid that bill**, and this warning was right in shape:
`Vec<MaskBit>` touched ~95 sites in 48 files (`CommandLine.args_mask`,
`ForBlock.words_mask`, `Assign.mask`, `Token.mask`, `substitute_arg(s)`,
`fold_mask`, `pattern_mask`, the redirect and `spans` carriers). What made it
mechanical is the discipline the entry predicts: keep **one accessor** for the
`bool` reading (`MaskBit::quoted()` / `mask::quoted_at`), so a consumer that
only asks "quoted?" changes type and nothing else, and let exactly one
function (`region_len`) read the three-state bit. `args_quoted`/`words_quoted`
stay `Vec<bool>` — they are per-word flags, not a mask — which is why the
change is 48 files and not the whole crate. So a `'…'` span is encoded as the
text the **double-quote arms** of the word readers produce: `\` → `\\`, `$` →
`\$`, `` ` `` → `` \` ``, every other byte verbatim, all with mask bits `true`
(the `` ` `` pair exists because the substitution pass reads an unescaped
backtick as a command substitution, so the literal backtick of a `'…'` span
must reach it in the same escape encoding `$` uses). Word text is read by
exactly two layers, and both decode that encoding to the literal bytes:
`substitute/arg.rs` (quoted arm, POSIX 2.2.2: `\$`→`$`, `\\`→`\`,
`` \` ``→`` ` ``, any other `\X` keeps the backslash) and
`bytes/fold.rs::fold_mask` (the path for a word that never reaches
substitution — a command name and a redirect target, each a *no-trigger* word
since tasks #268 and #278 moved those two positions to substitution surfaces,
and a `builtin`/`hash` name), whose quoted arm #141 aligned with `arg.rs` so
one rule decides both. The encoding is **mask-independent**: `\$`/`\\` fold to
the same literals under the POSIX 2.2.1 (unquoted) *and* 2.2.2 (quoted) arms,
so an assignment value is right with and without the mask — the paths are
`run_dispatch/assign_str.rs` and `run_env::expand_one` (mask-carrying since
task #217, and pinned mask-independent by
`tests/env_assign.rs::single_quoted_value_is_mask_independent`) and the
empty-mask `case_exec` (task #269); that is why #141 needs nothing from #217.
Consequences to remember when touching a scanner: (1) inside `'…'` there is
**no escape pair** (POSIX 2.2.3) — every `in_single` test must precede the `\`
arm, or a span's `\` swallows the next byte (`echo 'a\'` → `a\`, `echo 'a\b'`
→ `a\b`); (2) `$'x'` decodes — bash's ANSI-C quoting (task #156): the
`b'$' if peek == SQUOTE` arm is the span's **opener** (the pair contributes no
byte) and every decoded byte then goes through this same encoding, so
`echo $'x'` is `x`; only the `$"…"` half of the family keeps the POSIX-sh
reading (the README's divergence row). The scanners that track the span stay
blind to its contents and lockstep on its boundary through
`bytes::escape_applies`; (3) `fold` and `fold_quotes` read quote bytes off raw
text and `fold_mask` reads the mask — keep all three in lockstep: they are one
state machine (`fold_impl`) with three contracts (task #207 added
`fold_quotes`, the raw-text **quote removal** a heredoc delimiter word gets;
`fold` keeps the quote bytes and is now used by its pins alone).

## A dense scanner split into a `&mut self` newtype must keep every arm's order and cursor advance

The #405 accepted-equivalent list for the bracket membership scan was written
against the *state* of that loop (`c = bytes[i - 1]`, `i` one past it), which
is what made its `close + 1` → `close * 1` mutant equivalent there. Task #455
re-derived it against the new shape and **killed** it: the mutant re-reads the
class's own closing `]` position, so a class followed by a range
(`[[:alpha:]-z]`) turns the byte after the class into a range start and
`glob/match/tests.rs::class_then_range_keeps_the_cursor_one_past_the_class`
fails on the `5` row. Task #437 moved that loop out of `bracket.rs::contains`
into a scanner newtype: `glob/match/bracket/member.rs` keeps the state
(`bytes`, `mask`, `i`, `c`, `start`, `end`, `negated`), the prologue and the
turn dispatcher, `member/arm.rs` holds the arms (`class`, `range`, `tail`);
the three exits `Step::Matched` / `Step::Stop` / `Step::Next` are exactly the
old `return !negated` / `return negated` + `break`, and each arm keeps its `i`
arithmetic verbatim. That is the rule: turning a dense loop into methods is
semantics-preserving **only** while every arm keeps its position in the turn
and its exact cursor advances. An arm reordered, or `i` moved by one byte,
breaks the invariant the equivalence argument of #405 rests on — and every
test can still pass, because the pins exercise outcomes, not cursor states. So
when such a split lands, the mutation Chore must **re-derive** that file's
accepted-equivalent list against the new shape (the old `bracket.rs::contains`
list, and this entry's site name, are history, not the current sites).

## A bare redirect operator token takes the next token as its operand; "bare" is a suffix test, not an emptiness test
A token whose suffix from the first `>`/`<` byte is exactly `>`, `>>`, `<`,
`<>` (an optional all-digit fd prefix precedes it) consumes the **next** token
as its path operand (`parse/redirect/bare.rs`), mirroring the bare `<<`
delimiter (`parse/heredoc/operator_at.rs::operator_at`, `extra = 1`) and the
bare `<<<` (`parse/here_string.rs`). Test bare-ness on the operator *suffix*:
`>>` and `<>` have a one-byte (`>`) `after_op`, which the attached path's
`redirect_op` rejects as `InvalidRedirect` — that is why `cmd >> file` was a
parse error while `cmd >file` worked, and the attached path's emptiness branch
is dead logic once the bare branch exists (deleted — a mutant source). A
non-numeric prefix (`a> file`) is two arguments, never a redirect. A
bare-operand site must **consume** its operand (`skip = extra` in
`finish_command`): left in place it re-enters the token loop as an argument —
`cmd &> file` opening `""` and passing `file` to the command. (The `&>` family
is bare *by* an emptiness test, and is one operator with one open: see
"The `&>` family is one operator".)

The operand guard is literally **one function**,
`scan/heredoc::op::invalid_delimiter`, imported by
`parse/heredoc/operator_at.rs`, `parse/redirect/bare.rs` and
`parse/bg_redirect/bare.rs`: lockstep is structural, not a copy — a
byte-identical private duplicate is what drifts, and it did:
`parse/here_string.rs`'s `is_bare_operand` read the post-quote-removal
**word text**, so `cat > "&f"` — a plain word in bash — was a syntax error in
all four bare families (task #323). One divergence inside the family used to
be deliberate: the bare `>` mapped a `/dev/fd/N` operand to a
`RedirectDef::dup` while `&>` kept it a plain path source. Task #337 removed
it: **every** family keeps the magic-path operand a path def, because bash
performs a real `open()` of it (a fresh description, the operator's flags) and
that open belongs to the resolver's magic arm, where the fd state is known
(see
"A redirect source resolves against the fd state the earlier redirections left").
A `dup` was never equivalent: it shares the target's open file description, so
its offset is shared and `>` does not truncate.

**The operator-byte arm reads the mask; the empty arm reads the raw span.**
`op::operator_word(word, mask)` fires only when the leading `<`/`>`/`&`/`%`
byte is unquoted (a missing bit pads to unquoted, the house idiom,
`substitute/tilde.rs::prefix_quoted`): POSIX #4.1 removes quotes after
tokenization, so `"&f"` is a plain word. Its byte-level twin is
`lines::delimiter_span`'s gate on the **raw span's** first byte, so the levels
agree on `cat << "<x"` (1, accepted) and on the unquoted `cat << <x` (the
scan's `None` arm, the parse's syntax error) — the
"byte-level and token-level counts must agree" framing. The empty arm took one
more gate (task #330): an empty text is undecidable in the mask, a zero-byte
quoted region having no bit (see
LESSONS: "An empty quoted region contributes no bytes, so the per-byte mask cannot say"),
so `parse/word_quoted.rs`'s span test is the only signal separating the quoted
empty pair `""` / `''` — the word a here-document delimits **on** (`<< ""`,
`<< ''`, `<<- ""`, `3<< ""` + body + a blank line print the body, rc 0) — from
the missing operand (`cat <<`, `cat << ;`). The split is **family-specific**:
the path families pass the flag as `false`, because bash parses `> ""` and
fails at the **open** (rc 1, `bash: : No such file`) — the rc already agrees,
only the message differs, and the parse keeps the pin's "no file created"
assertion. The byte level needs no twin: `delimiter_span` rejects an empty
**raw** word, and `""` is not empty. Two rules are NOT substitutes for the
mask gate: `word_quoted` accepts `&"f"` (bash is a syntax error, measured rc
2), and the token's zero-byte `spans` list is deliberately not consulted — a
`""` pair at index 0 does not quote the byte after it (`> ""&f` stays the
rejection). The `%`-arm divergence (`cat > %v`: fdshell rc 1 where bash
creates the literal `%v`) is owned by the `%`-namespace design, not by quoting
(its attached twins, #329, are the mask rule
`parse/redirect.rs::fd_var_operand` — see
"An attached `%var` target is a mask-gated rule").

Pins:
`scan/heredoc/op/tests.rs::invalid_delimiter_gates_operator_bytes_on_the_quote_mask`
(one row per arm byte, and both directions of the span flag — for an empty
text the flag is the *only* discriminator, so those rows are the kill rows),
`layout_bare_quoted_operator_delimiter_is_a_delimiter` and
`layout_bare_quoted_empty_delimiter_is_a_delimiter`
(`parse/heredoc/tests.rs`),
`bare_quoted_operator_delimiter_counts_one_at_both_levels`
(`scan/heredoc/ops/tests.rs`),
`safe/fdshell/tests/heredoc.rs::a_bare_quoted_empty_delimiter_delimits_on_the_empty_line`,
and the stays-errors family
`safe/fdshell/tests/redirect.rs::unquoted_operator_operands_stay_syntax_errors`
(the `> ""` family split, whose comment records the decision).

## POSIX #4.1 escapes: the pair must be skipped by every byte-level scanner, and folded at every word surface
POSIX #4.1's
"outside quotes `\X` removes the backslash and `X` loses its meaning" (task
#109). The pair stays in the token text (mask `false`) so byte offsets and the
token-text syntax gates (`if`, `)`, `<<`, `#`, keyword prefixes) keep working,
and the backslash is dropped where the word's text is turned into what a
lookup sees: at substitution, and at every word surface that never goes
through substitution. Consequences recorded as rules:

1. Every byte-level scanner that classifies bytes must consume the pair
together, or it diverges from the tokenizer: `scan/advance.rs` (a `\<newline>`
would end the line, an escaped `"` would toggle the quote state, an escaped
`;` would break the word), `paren_scan.rs` (an escaped `)` closes `$( … )`),
`brace_expand/gobbler.rs` (an escaped `{` opens a group). The rule is
unconditional (inside double quotes too) — the quoting rule is applied by the
tokenizer/substitution, not by the scanner.
2. A pair jump must clamp to the slice end: `advance` returns
`(i + 2).min(line.len())`. The unclamped jump lands past EOF, so the caller's
end-of-line boundary never fires and the final word is dropped
(`printf "[%s]" a\` printed nothing).
3. Fold the escape pairs **in the same pass as** the quote removal, and never
after it. The heredoc delimiter rule lives in
`scan/heredoc/op.rs::Operator::new` → `bytes/fold.rs::fold_quotes` (one pass
over the raw word: quote tracking folds every unquoted `\X` pair and drops
every `"`/`'` **marker** byte), so the byte scanner and the token parser share
one decision. Folding inside `matches` breaks the quoted form: `<<"E\OF"` must
delimit the literal `E\OF`, and folding after the quotes are gone cannot tell
that the pair was quoted. The same reason covers the quotes (tasks #207,
#263): stripping first cannot tell an escaped quote from a marker (`<<a\"b`
delimits the literal `a"b`, and the folded pair **quotes** the word, so the
body is literal), so the fold and the strip share one state machine.
`Operator` lost its lifetime (`delim: Vec<u8>`, `Clone`) for the same reason.
4. `printf %s\n` is not a newline emitter: POSIX #4.1 folds `\n` to `n`, so
bash prints `n` and fdshell agrees. A test that prints one line per argument
must use the quoted `printf "%s\n"` form; `printf %s\n` pins the old fdshell
deviation.
5. **The escape pair must be folded at every word surface, not only at substitution.**
bash folds the pair in *every* word at tokenization, so any surface that
consumes raw word text and never substitutes it sees the folded text:
`e\cho hi` runs `echo`, `echo hi > a\*b` writes `a*b`, `for x in a\ b` binds
one word, `exec e\cho hi` replaces the shell with `echo`, `timeout 1 e\cho hi`
runs `echo`, `hash a\*` finds the `PATH` file `a*`. The tool is
`bytes::fold::fold_mask(bytes, mask)` / `fold_word(word, mask)` — the raw
`fold` cannot be used on word text, because the tokenizer strips the `"` bytes
from it, so the quote state must come from the word's mask. Surfaces folded
(each folds the word *and* its aligned mask): `command_word::expand` (word 0
is a **substitution** surface since task #268, so its pairs fold inside
`substitute::substitute_args`; the one expanded word feeds the command-name
glob, `exec::resolve_path`, builtin/`command`/`builtin`-keyword dispatch,
`intercept` dispatch, the function lookup, `set --`, `prehash`, xtrace and
`argv[0]`; see the section below), `redirect/open/target.rs::literal` (the
redirect target is a **substitution** surface too, task #278: a target with an
expansion trigger folds inside `substitute::word_fields`, `fold_word` being
the no-trigger fast path; `> a\*b` and `> a\*b$(true)` must yield the same
bytes), `replacer/external.rs` + `replacer.rs` (the `exec`/`become` command
word and the `builtin` keyword's name, whose words 0 `command_word::fields`
splits and globs), and `intercept/hash_cmd.rs` (`hash`'s name words, its pin
path and the `hash -r`/`-d` name lists, moved to a **substitution** surface by
task #279, so the pairs fold inside `substitute::substitute_args` and
`fold_word` is gone from that module; the table key is the *expanded* name,
the text word 0's expansion yields for `a\*`, so `prehash` and `hash a\*`
still share the key `a*` — see the section
"A parent-side intercept's words are a substitution surface"). Surfaces
deliberately NOT folded: the arith lexers (`$((1\+2))` stays a syntax error,
as in bash) and a backtick command-substitution body (its bytes are command
text, never a word surface — task #216 expanded the body through the argument
pipeline, yet the body reaches the child verbatim) — fold only the surfaces
that consume word text, and never before a check that keys on the raw bytes.
The for-list is not a fold surface (task #131): it delegates its words to
`substitute/arg.rs`, which folds the pair in its own `\\` arms, so
`for x in a\ b` binds one word through the substitution pipeline
(`tests/backslash.rs::for_list_words_fold_escape_pairs`). A folded word must
carry mask `true` on the escaped byte, otherwise the folded `*` becomes a
pattern again. The fold's `ShortCStrError` is a NUL-free invariant, so it
chains onto the domain's `Never` variant (never `ExecFailed`). Pin every
surface with a bash-parity test (see `tests/backslash.rs`); the accepted
divergences of the same design are the alias name lookup, the
`builtin`/`command`/`if` keyword recognition, and the identifier grammar — all
three run on the raw token text, so an escaped keyword word is a command name
(`b\uiltin echo hi` looks up `builtin`, rc 1, where bash prints `hi`), pinned
by `alias_name_keeps_the_escape_pair` and
`keyword_recognition_runs_on_the_raw_token`.

## A `|` preceded by `>` is the `>|` operator byte, and the byte-level and token-level rules must call ONE predicate

POSIX #2.2 `>|` (clobber: a write that bypasses `noclobber`) makes the
tokenizer's `|` rule load-bearing: a `|` absorbed into a `>`-terminated word
is an operator byte, not a pipeline pipe, and the byte-level heredoc scan must
see the same byte the same way, or the two `<<` counts drift silently.
`cat >| <<EOF` counts 1 token-level and 0 byte-level (the scan hits the
absorbed `|`), `echo a>|<<EOF` 1 byte-level vs 0 token-level, and a real
script breaks observably: `cat "a>"| <<EOF` then the body then `EOF` reports
`missing terminating delimiter` on the divergent tree, where master and bash
read the body (rc 1 / rc 0). Task **#364** retired the error half of that
counterfactual: the parse layer now accepts the end-of-file shape and warns,
so a byte/token count drift of this kind would show as a warning, not a
failure.

ONE predicate decides both layers: `parse/redirect/clobber.rs::clobber_word`,
over the word's RAW bytes + quote mask — the word's last byte is `>`, unquoted
and not the second byte of an escape pair, and no unquoted `>`/`<` byte comes
before it; a `%`-leading word (the capture operator) keeps its own absorption,
where earlier operator bytes do not disqualify it. The tokenizer passes its
word text and mask (`parse/token_pipe.rs`); the byte scan rebuilds the word
from the line with the mask scanned from the line start (`scan/heredoc/ops.rs`
→ `clobber_pipe` + `quote_mask`), so a word that begins with a closing `"`
gets the quote state it really has. Reading the *unquoted* word text, or the
byte right before the `|`, is NOT the same rule: `echo "a>"|b` absorbs the
pipe (one word, rc 0) where master and bash give a pipeline (rc 1, 127);
`cat "a>"| <<EOF` measures byte=0 token=1; `cat x\>a>| <<EOF` measures byte=1
token=0 under the word-text rule — the same trap as
"a token-text predicate that decides raw-byte structure".

Corollaries: a `|` separated by whitespace from a bare `>` stays a pipeline
pipe (`> | f`); `>>`, `>&`, `<>` and `a>b` never absorb (an unquoted operator
byte precedes the last byte); a quoted `>` never terminates a word, and `x\>`
never does.

Pins: `parse/token/tests.rs::clobber_pipe_absorbed_into_operator`,
`quoted_word_is_not_terminated_by_the_operator_byte` and
`prefix_word_absorbs_pipe_is_one_word` (`echo x\>a>|b` is one word — the
word-break deviation from bash, recorded in README), the byte/token count
agreement list in
`parse/heredoc/tests.rs::operator_count_clobber_forms_agree_at_both_levels`
with
`scan/heredoc/ops/tests.rs::clobber_pipe_is_an_operator_byte_not_a_pipeline`,
and the real-script pair
`tests/redirect.rs::quoted_operator_word_keeps_the_pipe_and_consumes_the_body`
(renamed by task #345, which made the pipe-position `<<` a stage's own
redirection, so the body is consumed) /
`quoted_operator_word_does_not_shift_the_next_heredoc_body`. The *run-start*
half of the `cat >| <<EOF` / `>| <<EOF` divergence (the byte scan required a
preceding command word, so a `>|`-leading run counted 0 against the token
layer's 1) was closed by task #185 and pinned by
`parse/heredoc/tests.rs::operator_count_leading_operator_forms_agree` and
`scan/heredoc/ops/tests.rs::redirect_operator_leading_run_counts_the_operator`
— see the entry
"The byte scan's 'preceding token' test must mirror the token layer's `i != 0 && prev != |`".

## A comment swallows the newline that ends its line: emit the separator it earned

`skip_comment` consumes the comment **and** the `\n` that ends it, so the word
behind a comment-terminated line never sees the separator its line earned.
Once the brace gate became clause-aware that swallow was observable: the `}`
of `{ echo a # c` + `}` landed in argument position and the group went
unclosed (task #189). The tokenizer's comment arm now emits `;` when the byte
behind the comment is a `\n`, guarded on `!self.tokens.is_empty()`: the
segment layer splits a cond continuation before the tokenizer runs, so
`echo a && #c` + `echo b` hands the comment arm an **empty** token list, and
an unguarded separator there is a leading `;` the cond layer rejects with
`expected command`. Measured, not guessed: emitting unconditionally fixed the
five comment-body rows and broke seven cond/heredoc/tokenizer rows (21
failures against 19). The keyword-block rows keep their old answers —
`if true; then # c` + `fi` still reports at rc 1 where bash stops at rc 2 — so
the guard is what keeps the predecessor set of `parse/semi/preceded.rs`
unchanged. Pins: `parse/tests.rs::tokenize_comment_shifts_positions`,
`parse/tests.rs::tokenize_comment_with_trailing_token_position`,
`parse/semi/gap/tests.rs`,
`tests/group.rs::a_comment_line_inside_the_body_terminates_the_group`.

## Byte-level definer words must be the tokenizer's tokens
The `function name { … }` definer rule is one implementation
(`keywords/function.rs`: `name_len` + `function_def_name`) shared by the
byte-level span scanner (`brace::scan_function_block`) and the token-level
parse dispatch (`parse::function_block`), so the segment span and the dispatch
accept exactly the same shapes. The byte word split must equal the tokenizer's
word split, and the tokenizer emits `)` as a separator **token** (`(` is a
word char): a lone `)` is a word of its own, not a terminator to skip.
Skipping it shifts the following words, so `function ) f {` pairs `function`
with `f` at the byte level while the token layer pairs it with `)` and rejects
it — the span would be claimed by text the parser runs as commands. A definer
word `)` is therefore produced by the byte split and rejected by `name_len`
(which rejects `)`, `{`, `}`, whitespace, and any `(` that is not the word's
last byte). The same rule covers a `)` **glued to the preceding word**:
`function)f` splits into `function` + `)`, and the rest returned with a word
must start at the `)` (never past it), so `)` is always the next word, never
consumed — consuming it claimed `function)f g { … }` as a `g`-named block the
token layer rejects and `echo hi` was silently dropped (rc 0, killed by
`keywords/function/tests.rs::glued_close_paren_after_the_keyword_is_its_own_word`).
The same alignment makes `function f ( ) {` work, and keeps `f ( ) {` (POSIX
form, split parens) rejected by both layers.

**A byte-level word rule must be stated over the unit the tokenizer emits, and the tokenizer's unit here is a whole `$( … )` region.**
`parse/token/step.rs` reads `$(` with `read_dollar_paren` and returns the
closed region as **one word token**, so the byte word split must consume a
`$(` region whole (task #277: `keywords/function/walk.rs::word_end` jumps to
the region's end through `paren_scan::scan_at` — the shared entry point
`scan/advance/subst.rs` and `arith/expand.rs` use, one implementation at both
levels, no per-position special case). Ungated, the split stopped at the
whitespace inside the region: `$( echo true )` at a run start became the word
`$(`, `name_len` read it as the definer of `$` (a `(` is legal as a word's
last byte), the scan found no `{`, and the statement died as a bare
`parse error` rc 1 where bash runs `true`; the same walk owns `x=$( echo a )`,
whose head word was `x=$(`. The `$(echo true )` spelling was never broken —
`name_len` already rejected `$(echo` (its `(` is not last), the
space-after-`$(`-only pattern. Consequences, both pinned: an unterminated
region claims the rest of the word (`region_end` answers `None`, the walk
takes the remainder) so the gate can never pair a word behind a region the
tokenizer rejects with a `{`, and the jump stays terminating
(`keywords/function/tests.rs::definer_word_consumes_a_substitution_region`; an
`unwrap_or(0, …)` mutant hangs the scan, so the unterminated rows are the
kill); the byte gate now rejects **every** word that carries a substitution
region, so the definer-position shapes bash rejects at parse time
(`$( echo hi ) { :; }`, `x$( echo hi ) { :; }`, `$() { :; }`) stay simple
commands — their `}` closes no open group, so since task **#467** the
stray-closer rule refuses the whole line (bash rc 2, house rc 1, nothing run —
the family task **#499** had filed), and the name-validity rule (`a$b()`,
`$F()`) belongs to task **#166**, which is why `def(b"$F() {")` is pinned to
`Some(b"$F")` here.

**The production's shape is what makes a word a name slot** (task #368). A
region word that lands in it — the unquoted `{` token behind the `name(` + `)`
pair, or behind `function` behind the name word — is *reported*, rc 1, naming
the word (`parse/function_block/definer_region.rs`); a region word the shape
does not match runs its words. The report rides the parse/dispatch layer and
never `name_len` — that `None` is the scan's own answer and the pins above are
what keep it — and the quote gate stays first, so a quoted word and the
escape-folded `\$(…)` (whose text only *looks* like a region) stay word data.
Pins: `keywords/function/tests.rs`,
`segment/tests.rs::scan_substitution_region_at_a_run_start_is_a_statement`,
`tests/cmd_subst.rs::word0_substitution_body_starting_with_a_space_*`,
`tests/cmd_subst.rs::definer_position_substitution_word_is_not_a_definition`,
`parse/function_block/tests.rs::a_definer_word_carrying_a_region_is_reported`
(asserts the variant) plus
`parse/function_block/tests.rs::only_the_production_shape_reports`,
`keywords/function/tests.rs::carries_region_arms`,
`tests/function_keyword.rs::a_definer_word_carrying_a_region_reports_the_stray_closer`.

**The walk between the definer and its `{` belongs to the parse layer** (task
#433). A **redirection** word written there — the here-doc (`<<E`, `3<<T`),
the path operator (bare and attached), the here-string, the dup, the `&>`
family, in both definer spellings — is bash's
`syntax error near unexpected token` at rc 2 and a report here (rc 1, naming
the word), with no definition made and nothing else in the script run; a
**plain** word there stays the documented leniency (task #247), so the rule is
the redirect vocabulary and nothing wider. The report lives at the
parse/dispatch layer (`parse/function_block/definer_prefix.rs`) while
`keywords/function` keeps its span claim untouched: the claim is what puts the
whole shape in front of the parser, and widening the byte rule instead drops
the claim, moves the statement boundary and leaves the parse layer nothing to
report. The word predicate is the same owners the collection loop uses, in the
loop's own order (the principle `parse/command/redirect_first.rs::leads`
states) — `parse_bg_redirect`, `parse_here_string`, `parse_redirect`, the
here-doc `is_operator` — each carrying its own quote gate, so a quoted `">"`
word stays word data for free and no vocabulary is re-derived. The rows that
keep the rule honest are the ones on which each owner **passes**, one pin per
arm
(`parse/function_block/tests.rs::a_redirection_in_the_definer_prefix_is_reported`),
plus the message-order pair
`parse/function_block/tests.rs::the_prefix_gate_runs_before_the_empty_body_rule`
(the gate runs before the builder, so `f() <<E { }` is the prefix message and
`f() { }` keeps the empty body's) and the non-reporting controls
`parse/function_block/tests.rs::a_prefix_of_plain_or_quoted_words_stays_a_definition`;
the e2e family is
`tests/function_keyword.rs::a_redirection_before_the_opening_brace_is_a_parse_error`.
**The definer's claim extends over the redirect tail behind its closing brace — redirect words only**
(task #180). POSIX #2.4 and bash perform a redirection written **on** a
definition at every call, not at definition time, so `f() { …; } > a` is one
statement: `keywords/function/tail.rs::claimed_tail_len` extends the definer's
span over the redirect words (the byte rule stated over the tokenizer's word
split, as this section's rule demands), and the parse layer collects them at
the closer through the block tail's one owner (`parse/block_tail.rs`, the same
call the `if`/`while`/`for`/ `case`/`wait` arms make), so the definition
stores body + redirects (`state/functions.rs::StoredFunction`) and each call
opens them as a scope **inside** itself (`function_call/def_scope.rs`) —
inside the call's own scope, so the definition wins a composition and restores
first, back to the call-time state, then the caller's scope (the
reverse-apply-order rule). The store keeps the **parsed** list, never a
pre-expanded path, because the target word is expanded at call time (`> "$v"`,
`> "$1"` name what the call supplies); the positional swap therefore precedes
the scope. The claim is redirect-only and that is what keeps the neighbours
intact: the plain-word define-and-call idiom (task #368), the glued-byte
resume pin, and the prefix report (task #433) all stay exactly as pinned — at
the parse layer a plain word behind the `}` is still `BlockTrailingWord`, and
an empty stored list opens no scope at all so the per-command boundary (and
the procsub drain of task #19) does not move. Pins, one row per arm on
**both** sides so the byte rule and the collectors cannot drift:
`keywords/function/tail/tests.rs` (every collected arm; the declines — a
quoted `">"` word, a plain word, the pipeline `|`, the background `&`, a
comment, and the region/escape rows that keep the walk's flags individually
live), `keywords/function/tests.rs`,
`brace/tests.rs::the_span_covers_the_redirect_tail`,
`segment/tests.rs::the_definer_span_claims_its_redirect_tail` beside the
untouched `scan_function_block_trailing_statement_offset` and
`scan_function_block_resume_gap_eats_glued_byte`,
`parse/function_block/tests.rs::every_collected_arm_survives_a_definer_tail`
and
`parse/function_block/tests.rs::a_word_behind_the_brace_that_is_not_a_redirect_is_reported`,
`function_call/tests.rs` (the scope opens and is put back, an empty list opens
nothing, a failed open fails the call with its body unrun and the frame
popped), `state/tests.rs`, and the bash-measured end-to-end table in
`tests/redirect_scope.rs` (per-call application, the definition-only row that
creates no file, a failing target that fails the call not the definition, the
definition winning a composition, append re-applied per call, call-time
expansion, last-wins per fd, the backgrounded and pipeline-stage rows where
bash loses the definition with the fork, and the plain-word control).

## A quoted region is a unit for *every* byte scanner, not just the tokenizer
`"$(echo "a; b")"` failed in two independent layers. The tokenizer's quoted
scanner (`parse/quotes.rs::quoted_char`) knew only `"`, `\\` and
"literal byte", so the inner `"` closed the outer region and the bytes after
it went through the *unquoted* step arm, where `)`, ` `, `|` and `<`/`>` do
their normal damage. The byte-level scanner (`scan/advance.rs::advance`)
computed `bare = !in_quote && !in_backtick`, so inside a quote a `$(` never
raised `paren_depth` and the inner `"` toggled `in_quote` off — and
`scan.rs::boundary`, `cond/boundary.rs`, `segment.rs`, `segment/group.rs`,
`comment.rs`, `brace.rs`, `repl/trailing.rs` and `scan/heredoc` all consume
`advance`. Fixing only the tokenizer made `echo "$(echo "a; b")"` tokenize and
then split the *statement* at the region's `;`;
`echo "$(printf "x && y")" && echo ok` split the cond list;
`echo "$(printf "<<EOF")"` opened a heredoc;
`if echo "${u:-"a && b"}"; then echo yes; fi` lost its `fi`.

Rule: the rule "a region is a unit" is expressed in **both** scanners, fed by
one shared scanner pair (`paren_scan::scan_at` + `region_scan::{scan_brace_at,
scan_backtick_at}`), exactly like `scan::heredoc::skip` feeds every scanner.
Task #156 added the second half of the same rule: the **escape-pair test** is
one shared predicate, `bytes::escape_applies(in_single, ansi, b)` — no pair
inside a plain span (POSIX 2.2.3), the pair inside a `$'…'` span, and the `$'`
opener itself consumed as a unit by every scanner that walks a span. An
escaped `'` therefore never closes an ANSI-C span, and a `;`/`|`/`#`/`)`/`}`
written behind `'` is still span data — in the tokenizer and in every byte
scanner at once. The escape test runs **before** the close test there, the
exact inversion of a plain span, so the two kinds cannot share a hand-written
pair test. with one helper (LESSONS #183). A fix in the tokenizer alone leaves
every byte scanner blind; a fix in `advance` alone leaves the words
mis-tokenized.

Corollaries measured here: `advance`'s skip must **not** touch `in_quote` (the
outer quote stays open across the region) and must **not** touch `paren_depth`
(the region is consumed whole, not nested); and an unbalanced region returns
`None`, so the scanner falls back to byte-at-a-time — which is exactly the
pre-existing behavior for unbalanced input, never a new error class.
(`parse/quotes/subst.rs` mirrors it: an unterminated `${ … }`/backtick pushes
what it got and lets `State::finish` report the *outer* quote.)

## `pos` counts raw bytes, `cur`/`mask` count token bytes
A region reader that drops quote bytes (the `${ … }` and backtick bodies drop
them) advances `self.pos` by the **raw** consumed count while `cur`/`mask`
shorten by the dropped bytes. Getting these apart breaks two things at once:
token spans `(start, end)` feed the pre-parse rewriters (`alias_expand`,
`brace_expand::rebuild`, LESSONS #255) and `word_quoted`'s span test
`end - start > len` (#253), and the per-byte mask goes out of parity with the
word text, so a later slice indexes the wrong bit.

Rule: in the tokenizer's word state, `pos` is a raw-line offset and
`cur`/`mask` are token bytes; every new code path must keep
`mask.len() == cur.len()` (one bit per pushed byte, no bit for a dropped
quote) and `pos == raw exclusive end`. Unit-test both — do not assume them.
The region scanners return the consumed byte count
(`scan_brace`/`scan_backtick` return `(body, consumed, closed)`) precisely so
the caller can advance `pos` by the raw count while pushing the shorter body.

## Quote bytes inside a region: kept in `$( … )`, dropped in `${ … }` and backticks
Whether a nested region's quote bytes belong in the word text is a
**per-region decision**, set by what consumes the body downstream:
* `$( … )` — kept verbatim: `cmd_subst` re-parses the body quote-aware, so the
  quotes are markers *there* (the existing `cmd_subst_paren_in_quotes_is_data`
  pins it); `echo a"$(echo "x y")"` → `ax y`.
* `${ … }` — dropped: `substitute/brace.rs::read_until_close` takes the braced
  content verbatim and `param_op::colon::apply` pushes it verbatim, so kept
  quotes would print literally. `"${u:-"z w"}"` must expand to `z w` (bash
  parity); kept quotes give `z w` with literal `"` around it.
* backtick — dropped, for the same reason: task #216 expanded the body through
  the same `cmd_subst` path as `$( … )`, so the body text is handed to the
  child verbatim (the drop is the accepted divergence: `echo "`printf "q r"`"`
  prints `q`, bash `q r`).

Rule: write the reason next to the choice. The same byte is a marker in one
region type and content in another; a "consistent" rule applied to all three
breaks one of them.

## Mask bits, not just text: a quoted region's bytes must carry mask `true`
`"$(printf "a b")"` tokenizes to one word with the right text, and still
became two words. `substitute/words.rs` decides field splitting from
`fully_quoted(mask) == false` → split on IFS, so a region whose bytes carry
mask `false` (the unquoted path's bit) re-splits its expansion.
`set -- "$(printf "a b")"` printed `n=2`; `"${u:-"z w"}"` and
`"a$(printf " b")c"` behaved the same way.

Rule: the mask bit is a *parameter of the reader*, not a constant:
`read_dollar_paren(bytes, line, quoted)` takes it from the call site — `false`
on the unquoted path (`token/step.rs`), `true` from `parse/quotes/subst.rs`
(inside double quotes). Pin the split-count divergence with words of
*different* quoting around the region (`IFS=:;
builtin printf "[%s]" x$(true)":z"` → `[x:z]` stays 2 words,
`"x$(printf "a b")"z` → `[xa bz]` is one): a test with only fully quoted words
cannot tell a correct mask from an inverted one.

## The pipeline-pipe test is the tokenizer's pipe token — unquoted, unescaped, not `>|`-absorbed; the arith region stays opaque to the byte scan

The leading-redirect-operator class of the byte/token `<<`-count divergence
(task #185) left four shape classes. The byte count is
`scan::heredoc::operator_count(line, 0, len)`, the token count
`parse::heredoc::operator_count(line, &tokens)`; the measured rows,
byte/token: `\| <<EOF`, `x\| <<EOF`, `echo x\| <<EOF` → 1/1; `"|" <<EOF`,
`'|' <<EOF` → 1/1; `>> << <<EOF`, `cat <<- <<EOF` → 2/2; `cat << <x`,
`cat << &x`, `cat << %x` → 1/1; `cat <<- <<EOF ; cat <<B`,
`>> << <<EOF && cat <<B` → 3/3; `cat <<A ; cat <<- <<X ; cat <<B` → 4/4;
`if true; then cat <<- <<X; fi` → 2/2; `\n<<EOF`, `\n<<EOF <<B` → 1/1, 2/2;
`((1<<2))`, `echo $((1<<2))`, `x=$(cat <<EOF … )` → 0/0; and the two pinned
exceptions `(( <<EOF`, `(( 1 <<EOF`, `(( x <<EOF`, `(( 1 << 2 ))` → 0/1 and
`(( 1 << 2 )) && cat <<B` → 1/2.

Four rules came out of them:

- **The pipeline-pipe test is a property of the bytes, never of a neighbouring
  token text.** `parse/redirect/clobber/pipe.rs::pipeline_pipe(line, k)` is
  the ONE predicate: the `|` at `k` is the tokenizer's pipe token iff it sits
  outside every quote span (`quote_mask`), is not the tail of an unquoted `\X`
  pair (`clobber_word`'s escape walk, started at the shared `word_start`, must
  land exactly on `k` — `x\|` is one word), and is not absorbed into a
  `>`-terminated word (`clobber_pipe`).
  `scan/heredoc/ops/pipe.rs::precedes_pipe` is its only byte reader; the
  escaped-pipe shapes were exactly its missing mask/pair walk. - **The token
  side has the same trap, in the other direction.** `is_operator` tested the
  preceding token's *text* (`p.eq_bytes(b"|")`), and quote removal makes
  `"|"`, `'|'` and `\|` word tokens whose text *is* `|` — measured byte 1 /
  token **0**. The test is
  `parse/redirect::pipe_token_span(line, start, end)`: a pipe token's span is
  exactly one `|` byte. The **pipeline split** reads the same predicate
  (`parse.rs`'s "this line has a pipe" and `parse/pipeline.rs`'s stage
  boundary) and `alias_expand::command_positions` too, because splitting a
  line at a `|` is the same structural decision as counting an operator after
  one: `echo "|" <<EOF` is one command (rc 0, prints `|`, bash-equal), not a
  pipeline whose second stage's command word is `<<EOF`. Two `|`-text readers
  were left out of that migration (message/pattern family only, nothing feeds
  the heredoc counts): `parse/case_clause/patterns.rs`'s pattern separator
  (measured `case '|' in "|") echo hit;; esac`: fdshell rc 1
  `case: empty pattern`, bash rc 0 `hit`) and `parse/group_block.rs`'s
  trailing-word test (`{ true } "|" out`: fdshell rc 1
  `expected ';' before '}'`, bash rc 2). **Both readers landed**, so no token
  layer reads `|` text any more:
  `parse/case_clause/patterns.rs::collect_patterns` threads `line` out of the
  `ScriptText` (the `as_bytes().change_context` idiom every block builder
  uses) and `parse/group_block/tail.rs::redirects` (the site task #354 split
  out of `parse/group_block.rs`) both call `pipe_token_span`. Review check:
  `grep 'eq_bytes(b"|")' safe/fdshell/src` — the only hit is
  `scan/heredoc/op.rs` (byte-level reader, own `span_quoted` gate). Task
  #336's `span_word` gate already removed the rc divergence above: today
  `case '|' in "|") echo hit;; esac` is rc 0 `hit` (bash-equal) and
  `{ true } "|" out` is rc 1 `expected ';' before '}'` vs bash rc 2 (message
  family; with the terminator, `{ true; } "|" out` reports the tail's own
  `group: unexpected word after '}'`). The migration is behavior-preserving by
  the token invariant: `tok.span_word(b"|")` ⇔ `pipe_token_span`, because a
  span-gated token has span ≤ text, so its span is one byte, the raw `|`,
  while a quoted `"|"` / `'|'` (span 3, text 1) and an escaped `\|` (pair
  stays in the text, `parse/token/escape.rs`) fail both gates. Pinned by task
  #336's rows of `parse/case_clause/tests.rs` and
  `parse/group_block/tail/tests.rs` plus #346's `case '|' in "|")`,
  `case x in "|")`, `case x in \|)` and group rows. - **The third `|`-text
  reader is `scan/heredoc/op.rs`, and it owns its rule** (task #347).
  `invalid_delimiter`'s `;`/`|` arms read the operand's **text**, gated on
  `mask::quoted_at(mask, 0)` — the mask every caller already owns; the
  raw-span flag (`parse/heredoc/operator_at.rs` passes
  `word_quoted(word, start, end)`) is the **empty** arm's input alone since
  task #530. For a word whose text is the **one-byte** separator, that span
  test *is* the quote-mask decision: span longer than text ⇔ the span carries
  a quote byte ⇔ `mask::quoted_at(mask, 0)`, and the span form is the
  canonical separator gate (`parse/token_word.rs::Token::span_word`). Escape
  spellings reach **neither** arm: `\;` / `\|` keep the pair in the token
  text, so their text is never `;`/`|`. The four headline rows of the report —
  `cat <<"|"`, `<<'|'`, `<<"|x"`, `<<"|EOF"` (plus `<<";"`, `<< ";"`), each
  with its delimiter line, **empty body** — measure rc 0 and silent,
  bash-equal:
  `tests/heredoc.rs::a_quoted_separator_delimiter_with_an_empty_body_is_parity`
  (the with-body shape is #336's `a_quoted_delimiter_may_be_a_separator_word`;
  the report's rc-1 numbers were measured before #336's gate). The
  path-redirect callers pass `span_quoted=false` because that flag is the
  **empty** arm's input alone (task #530): the separator arms read the mask
  themselves, so `echo x > ";"` is the file name at rc 0 — bash parity, #475
  closed — while `> ""` keeps its documented parse error. The arms' gating is
  pinned by
  `scan/heredoc/op/tests.rs::invalid_delimiter_gates_operator_bytes_on_the_quote_mask`,
  the path families' answers by
  `parse/redirect/tests.rs::a_quoted_separator_operand_is_a_path_and_the_unquoted_one_is_not`.
  - **A byte walk over a delimiter word consumes `\X` pairs whole** (task
  #347, closing #349's scope). The tokenizer keeps the pair in the word text
  (`parse/token/escape.rs::read_escape`), so
  `scan/heredoc/lines/word.rs::word_span` that steps over the `\` alone ends
  the word at the separator byte **behind** it (`token_word_end`'s set: ` `,
  tab, `;`, `|`, `)`) and the region layer delimits on the truncated word
  while the parse layer compares the **folded** word — the signature is the
  false `missing terminating delimiter line 'a b'` for `cat <<a\ b` + body +
  `a b` (rc 1, bash rc 0, delimiter `a b`). Twin rules: `read_escape`, and
  `pipeline_pipe`'s escape walk (the word walk must land exactly on the `|`
  byte — `x\|` is one word); the general form is "byte-level and token-level
  counts must agree". The pair is clipped at the window end (`min(to)`): a `\`
  at the physical line's end stays a lone byte (`fold_quotes` keeps the
  backslash, delimiter `a\`), and the `\`+newline join is decided by task
  **#489**, **landed with task #555** — the arm in
  `bytes/fold/raw.rs::fold_impl`, gated on `!single` (POSIX §2.2.3), and the
  mask-blind twin in `bytes/fold.rs::fold_mask` (single-quote-encoding); the
  clip stands. Pins:
  `scan/heredoc/tests.rs::skip_escaped_delimiter_word_is_one_word`,
  `scan/heredoc/tests.rs::delimiter_span_clips_a_trailing_escape_pair_to_the_window`,
  `parse/heredoc/tests.rs::escaped_delimiter_words_fold_the_same_at_both_levels`
  (the byte layer's `Operator`s fold to the token layer's),
  `tests/heredoc.rs::an_escaped_delimiter_word_is_one_word_at_both_levels`
  (every row bash-measured: the `<<-` form, the io-number form, two operators
  on one line, the escaped-tab word, and `X=v; cat <<a\ b` + `$X` + `a b`,
  whose folded pair quotes the body), and the flipped #349 pin
  `tests/heredoc.rs::chevron_terminator_known_divergences`. When #555 landed,
  its pinned test moved to **bash's values** (joined-word rows silent in both
  shells). What stays pinned as measured is what the fold cannot decide alone:
  `cat <<a\ ` + `a ` (bash is **silent** — its word `a ` matches the
  terminator line — while fdshell's word is `aa`, the escaped trailing space
  having vanished from the word text before the fold; owner: the pass that
  drops a trailing space before a newline, not the fold) and the no-newline
  script `cat <<a\` + `a\` (bash's trailing lone `\` escapes nothing and keeps
  its backslash — word `aa\` — where fdshell's word text ends in a `\`+newline
  pair the arm drops, answering `aa`), both running at rc 0 in both shells
  (**#364** narrowed the family to the word text and the warning's absence) in
  `tests/heredoc.rs::an_escaped_delimiter_word_at_the_line_end_keeps_its_owners`;
  the EOF-starved delimiter rows (**#275** / **#429**) these tests used to pin
  are parity now. - **A region's first body/delimiter line is data for the
  deferral rule too.** The line-opening-`&` deferral
  (`segment/bg.rs::async_ahead`, the #326/#333 family) read the **next**
  physical line's raw bytes *before* the flush computed this line's region
  claims, so it swallowed the region the current line's operator owns whenever
  that next line was the region's body or delimiter line. **#468** landed the
  gate at the deferral decisions (the newline arm of `segment.rs` and the
  comment arm of `segment/line.rs` ask the **one** definition of an opaque
  body — `scan::heredoc::skip` for the physical line — and the deferral
  survives only when it answers `None`): a line that claims a region ends
  itself with the region attached, the `&` line below it is region data, and
  the gate needs kills on both answers. The delimiter-word family
  (`cat <<"&x"`, `<<'&x'`, `<<\&x`, `<< "&x"`, `<<-"&x"`, `<<"&&"`, `<<"& x"`)
  and the `&`-body rows (`cat <<EOF` + `&x` + `EOF` prints `&x` rc 0,
  `wc -c <<EOF` + `&x` + `EOF` says `3` rc 0) are pinned at bash's values —
  silent, no command report, no end-of-file warning (the swallowed-delimiter
  shape of task **#364** is gone for them: the delimiter line arrives on the
  claim) — in
  `tests/heredoc.rs::a_heredoc_delimiter_word_below_a_line_opening_ampersand_keeps_its_owner_468`,
  with the two answers pinned at segment granularity in
  `segment/bg/tests.rs::a_line_opening_with_ampersand_defers_the_flush_above_it`.
  The deferral keeps its documented shapes for lines that claim nothing
  (POSIX_COMPATIBILITY "Line deferral"). - **the byte scan's word-break test
  is the tokenizer's separator arm byte-wise** (the helper was
  `is_token_byte`; task #345 folded its byte set into the word-break /
  run-start arms of `scan/heredoc/ops.rs::opens_word`): `token/step.rs` emits
  a `;` token for `\n` and `)` and nothing for ` `/`\t`, so a newline-leading
  run *has* a preceding token (1/1). The space/tab-leading rows are **task
  #345's** change: every word break *and the run start* open the operator, so
  ` <<EOF`, `\t<<EOF`, `\n<<EOF` count **1/1** and their statements are
  redirections-only commands. Pinned as measured: `\n<<EOF` + body and
  `true &&\n<<B` + body print nothing at rc 0 and run no `body`/`EOF` command
  (`tests/redirect.rs::a_heredoc_only_statement_is_a_redirect_only_statement`).
  The whitespace-leading rows remain the kill pins of this byte set (the #185
  rule above), and
  `ops/tests.rs::word_break_bytes_and_the_run_start_open_the_operator` is the
  row list. - **The count is a shape count; the region scan keeps its
  `None`.** `operator_count` counts *sites* (`scan/heredoc/ops.rs::sites`),
  the delimiter gate stayed in `operator_delims`, and the split is
  allocation-neutral by the window-subset invariant named in `regions.rs`:
  every counting window is a sub-window of the physical line's window, and a
  line with an unreadable delimiter yields an empty region list, so
  `skip(…).take(n)`/`take_bodies`/`claimed_regions` take nothing, which is the
  pinned behavior on every class-3 pin
  (`heredoc_invalid_delimiter_keeps_the_parse_errors`,
  `scan/heredoc/ops/tests.rs::count_counts_sites_delims_keeps_none`).
  Consequence: `semi_terminated_regions`' empty-`ops` guard is **live** now
  (an unclosed `((` hides the operator from the line window while the run
  window counts it — `(( x ; cat <<B; fi`), pinned in
  `scan/heredoc/tests.rs::semi_terminated_regions_guard_is_live`. The inverse
  pair is recorded too: `precedes_pipe`'s final `false` (every byte before the
  `|` whitespace) has **0 coverage hits** and is unreachable by construction —
  its call site is gated on `preceded`, and a preceding token byte is a
  non-whitespace byte in front of the operator, so the walk always finds one
  first. LESSONS pattern: keep the underflow-safe guard, record the
  unreachability, do not chase the coverage.

**Two rules must NOT be aligned, and the measurements that prove it.** The
byte scan treats `$( … )` and `(( … ))` as opaque regions
(`ScanState::advance` consumes `((`/`$(` as one unit; `operator_delims`'
`bare` gate requires `paren_depth == 0`). (1)
`x=$(cat <<EOF\nbody\nEOF\n); echo "$x"`, `echo "$(cat <<EOF\nb\nEOF\n)"` and
`cat <<A\n$(echo x <<Q\nq\nQ)\nA` are rc 0 **only because** the outer byte
scan ignores the `<<` inside the substitution; taking the gate away makes the
outer scan claim and blank those body lines. (2) Counting the arithmetic `<<`
is worse than a divergence: `(( 1 << 2 )) && cat <<B` + body is rc 0 `body`
(bash-equal), and if the byte scan counted that `<<`, `operator_delims` would
read `2` as its delimiter, `body_spans` would find no `2` line, and the line's
first operator would end in the end-of-file claim of task **#364** — `cat <<B`
behind it would get an empty body and the script would run with a stray
warning where bash prints `body`. So the `((`-leading pairs are pinned as the
accepted byte≠token exception
(`parse/heredoc/tests.rs::arith_region_count_divergence_is_pinned`,
`scan/heredoc/ops/tests.rs::arithmetic_and_substitution_regions_are_opaque`),
and the token layer's count is unobservable because `((expr))` with trailing
words is intercepted in `parse/arith_cmd` before any heredoc allocation.
`((1<<2))`/`echo $((1<<2))` agree at 0/0 through `io::word_start` (a digit run
glued to a longer word is no io-prefix), not through the paren gate — do not
credit the gate for them.

Rule: mirror the tokenizer on both sides with **one** predicate per structural
question (pipe byte, pipe token, token byte, operator site), and check what a
"count agreement" would do to the *region stream* before aligning a byte scan
with a token count: the byte scan's job is the region stream, and an opaque
substitution/arith region is a feature it owns. All pinned in
`safe/fdshell/tests/heredoc.rs` (bash 5.3.9, stdin `/dev/null`):
`echo x\| <<EOF` + body is **rc 0 `x|`**, `echo \| <<EOF` rc 0 `\|`,
`echo "|"`/`echo '|'` rc 0 `|` (bash-equal); the `(( …` rows, every class-3
row, `echo "a>"| <<EOF` + body and `x\n<<EOF` + body keep their pinned rc and
messages; the "heredoc with no command word" family (bash rc 0) stays task
#345's.

**Mutation residuals of this fix.** The `i + 2 + usize::from(dash)` form of
`sites`' `tail` has an *equivalent* `+`→`-` mutant (it re-reads the operator's
own bytes, which set the same flags), and the rule is to remove the
equivalence, not accept it, so `tail` is `if dash { i + 3 } else { i + 2 }`;
its offsets are killable, and the two kill pins are
`dash_marker_leaves_the_next_operator_visible` (`cat <<-A <<B` → 2 sites with
delims `A`/`B`, so any "walk too far" mutant reads as 1 site) and
`window_end_is_exclusive` (`cat <<A <<B` window `0..8` → 1, so `sites`'
`i <= to` mutant's phantom site at `to` reads as 2). `line_start`'s `n + 1` is
killed by `line_start_anchors_past_the_preceding_newline` (every row has the
newline at index > 0, where `n * 1` is off by one) and
`line_bodies_for_line`'s `line_end > 0` by
`line_bodies_of_an_empty_window_are_empty` (with the guard gone the
`line_end - 1` read underflows at 0 and the test panics).

## A peeked byte must not count as consumed
`mask::Counting` counted bytes for the substitution loop, and it was wrapped
in `Peekable`: `Peekable::peek()` pulls through `Counting::next()`, so every
byte a helper only *looked at* was already in `consumed` — and `realign`
assigns `consumed` to the loop's `idx`. `idx` therefore ran
**one byte ahead of the mask** after every arm that peeks, and `mask.get(idx)`
handed the byte that directly follows an expansion its *neighbour's* mask bit.
The visible shape (task #223): `a%%b` read the second `%` at mask index 3
instead of 2, and any quantity computed from `idx` at the loop top (task
#223's name cap) is off by one.

Fix shape: the counting iterator owns its peek buffer (`Counting
{ inner, consumed, peeked }`, `peek()` fills the buffer without counting,
`next()` takes from it first), so `consumed` is exactly the index of the next
unread byte and the loop's documented `idx == consumed` invariant is true
rather than approximate. Consequences worth knowing before touching this
again:

- The stream type is now fixed to the word's bytes
  (`Copied<slice::Iter<'_, u8>>`), so substitution helpers take `&mut
  mask::Counting<'_>` instead of `&mut Peekable<impl Iterator<Item = u8>>`.
  Helpers that only ever call `next()` (`paren_scan.rs`) take
  `&mut impl Iterator<Item = u8>` and stay callable from both worlds; the
  generic `I: Iterator<Item = u8>` parameters that only existed to build a
  `Peekable<Counting<I>>` (`subst_paren.rs`) disappear with the wrapper.
- `Counting` carries its own `Cell` and exposes `consumed()`, so the caller no
  longer borrows a cell through the iterator; `realign`'s second parameter is
  the stream (`*idx = peek.consumed()`), which makes the coupling explicit.
- The accounting change is **global**: every arm's mask bits for the bytes
  following an expansion change from neighbour-bit to exact-bit at once.
Expect
  state-asserting unit tests to be the ones that move; run the whole suite
with
  `--no-fail-fast` (LESSONS: "Grep for literal-printing tests is not enough")
  and re-derive any moved pin
  from bash/POSIX — never encode the old index.
- The two faces of task #223 compose: with the accounting fixed alone the
bytes
  after an expansion keep their own bits, and with the name cap alone every
  quantity derived from `idx` is one byte off. Pin both faces (unit:
  `substitute/tests.rs::counting_ignores_peeked_bytes` plus the region-cap
  tests; integration: `tests/wordsplit.rs::quoted_expansion_glued_to_*`).

## A run reset must clear `word_active`
In `cond/boundary.rs` the `;`/`\n` arms reset `run_start` (the group/keyword
counters' command-position anchor) — and *only* that. `word_active` stayed
`true` from the last word of the closed run, so a closing keyword written at
the start of the next physical line was not at a word start, never reached
`block::word_delta`, the block depth never returned to 0, and the operator
written after the multi-line block was swallowed into the block's text:
`while :; do / echo a / break / done && echo x` printed `a` only (bash gates
the tail on the block's status and prints `x`). The tell is the indentation:
the indented block (` done && echo x`, closer preceded by a space) worked, the
unindented one did not — the space made the scanner `advance` over it, which
cleared `word_active`, and the closer scored. Rule: every arm that starts a
new run (`;`/`\n` and the heredoc body-skip) must start a new word:
`state.word_active = false`. Pins:
`cond/tests.rs::line_start_closer_scores_the_blocks_trailing_operator` (both
indentations, the `if` twin, the nested multi-line row) and
`line_start_words_keep_the_closer_and_argument_gates` (stray closers clamp at
0, the argument-position gate keeps `echo if` word data at a line start too).
The heredoc arm's clear is bookkeeping symmetry: the block rule is off on any
`<<`-carrying text, so that arm's clear is not observable through `word_delta`
(its observable behavior — resuming past the delimiter line — is pinned there
as well; the arm's mutation follow-up is task #248's).

## Validate `&` at split time: the scanner consumes it, so the parse layer never sees a bare one
fdshell's parse layer is fed contiguous statement text, and bash rejects an
async `&` **before executing anything** (`echo a & ; echo b`: syntax error, no
output). Keeping that preflight property needs the check where the split
happens: `scan::boundary` classifies the bare `&` (`scan/bg::is_bg` —
glued-byte rules, a `>`/`<` before it across spaces owns the byte, a word
character after it makes it fdshell's task-name word), `segment/bg::mark`
validates the split (a target exists: a buffered run, the word being scanned,
a statement flushed by the deferral, a closed block; and no `;`/`|`/`&` peeks
behind the `&`) and marks the target `background`, appending
`Segment::AsyncInvalid` when it is invalid; `script::run_script`'s pre-pass
bails on that marker **before executing any segment** (rc 1, no output). Two
consequences to keep: (1) an `Async` boundary must **own the cursor** —
`segment.rs` `continue`s after `mark`, because the separator bookkeeping would
advance past the `&` a second time and eat the *next* line's first byte
(`f &\nwait` ran `ait`); (2) the `&` terminates only the command list since
the previous `&`, so `mark` **flushes** the buffered runs it marks — leaving
them buffered lets a later `&` re-target them and silently drops the statement
between the two (`echo a & echo b &` printed only `a`). `book::resume_past`
takes the max of the resume and `sep + 1`, so a flush that resumed further on
(a heredoc body region, a block's line floor) never adds a byte on top of it.
**Exception (task #354):** the scanner *skips* a block's span, so inside block
text the parse layer **does** see a bare `&` — it must read it as a
command-list terminator and keep it in a body slice, where the body's own
`run_script` scan creates the job; see the #354 entry below.

Task #588 fixed the **order** of that target list: the word being scanned wins
the tie with the buffered runs, and `has_target` and `mark` must ask in the
same order. The word between a `;` and the `&` **is** the run the `&` faces —
bash's `async_list` target — so `echo a; echo b & echo c` prints `a`, `b`, `c`
at rc 0 (measured 5.3.9), and so does `echo a; echo b &`. The `sep_since_run`
gate answers only for a `&` with **no word of its own** (`echo a ; & b` —
bash's rc 2, which the preflight mirrors); gating the pending word on it
refused a shape bash accepts, and `mark` marking runs first would background
`echo a` and silently lose `echo b`. The tie (runs non-empty **and** pending
non-empty) is reachable only through a `;`-family separator — `&&` and `|` are
word bytes at scan time — so the order is the whole fix, and the flush rule
above (the `&` terminates only the list since the previous `&`) still owns the
rest. Pins:
`segment/bg/split/tests.rs::the_pending_word_wins_the_tie_with_a_sep_closed_buffered_run`
and
`segment/bg/split/tests.rs::mark_pushes_the_pending_word_of_a_sep_closed_run`
(one per reordered function, each kills the other order; the mark pin also
pins `pending_off`), and
`tests/async.rs::the_word_between_a_separator_and_the_ampersand_is_the_job`
(both bash-accepted rows pinned at the filesystem: one file per writer,
`wait`, never stdout order).

## A redirect is made of unquoted bytes: one mask gate per parser, the `fq` guards are its redundant copy (task #264)

POSIX XCU 2.9.1 (`<redirection> ::= [[io-number] redirection-operator] word`)
reads a redirect from **unquoted** bytes, so a quote byte ends the operator
and begins the word (R1), and quoted digits are no io-number — the operator
takes its default descriptor (R2). One gate function,
`parse/redirect.rs::quoted_bytes(mask, from, to)` (mask slice, pad-past-end =
unquoted, the house idiom), plus `token_fd` for the digit rule; each parser
calls it once: `bare.rs` (whole operator suffix), `attached.rs` (first
operator byte, the dup arm's `&`, the operator tail into `redirect_op`),
`bg_redirect.rs` (the `&>`/`&>>`/`&>&`/`&>|` operator prefix). The
operand-side twin is `scan::heredoc::op::operator_word` (#323); the byte-level
twins that already encode the rule structurally are `clobber_word` (a quoted
`>` never terminates the operator word — `'1'>|f` absorbs the `|` at **both**
levels) and the raw-span readers `io_prefix`/`span_operator`/`string_span` (a
quote byte between the `<`s kills the heredoc/here-string operator; the digits
must begin the span). The `%`-prefixed capture operator (`parse/capture.rs`)
is exempt: `clobber_word`'s percent arm is its own rule, do not extend the
gate there. The byte scan never recognizes a `>`-family operator, so
**do not build a byte-level copy of the gate** — the two layers already agree
through `clobber_word`.

R2's rationale is measured, not guessed: the naive
"quoted digits ⇒ no redirect at all" **regresses** `'1'>|f` (bash-parity
clobber of fd 1 today: the operator bytes are unquoted, the redirect stands,
the quoted digit takes the default fd 1 — the descriptor bash used).
`token_fd` encodes exactly that: digits ∧ quoted ⇒ empty prefix ⇒ `parse_fd`'s
default.

`fq` is a **weaker copy of R1**, derivable from `parse/token/step.rs`: the
flag is set only when a quote opens an empty word and cleared by
`word_start()` on the first unquoted byte, so a fully quoted word has every
operator byte quoted and the mask gate fires on it. The three
`if *fq { return Ok(None); }` guards (`parse_redirect`, `parse_here_string`,
`parse_bg_redirect` #250) were guards duplicated inside the gate — deleted.
Order that proves it: land the gates, run the **full** suite, delete the
guards, run the full suite again (#250 measured `cargo mutants` to be blind at
an `if *fq {` line, so only the suite can show the redundancy). Here-string
`fq` was redundant for a second, structural reason: `string_span` requires the
digits at the raw span's start, and an `fq` word's raw span starts with a
quote byte.

The operator-end offset has **exactly one owner**: `path_offset` in
`attached.rs` and `bg_redirect.rs` *is* the gate's `to` bound (one past the
operator's last byte) — name it in a comment at both sites, do not add a
second offset (LESSONS: "Slice the word vector, its quote mask"). Mutation
notes for the gates: the dup arm's `&`-bit read (`attached.rs`,
`quoted_bytes(mask, op_pos + 1, op_pos + 2)`) has a provably equivalent mutant
— `op_pos + 1` → `op_pos * 1` widens the range by the operator byte at
`op_pos`, which the first-byte gate has already proven unquoted, so no input
distinguishes it (the surviving `replace + with *` in a mutation run here is
this equivalence, not a pin gap). The killable arms: the `op_end` width of the
`&>` gate needs rows quoting the **third** byte of the three-byte forms
(`&">"&p`, `&>"&"p`, `&>"|"&p` — a shortened gate turns them into pidvar jobs,
so pin stdout *order* and the no-file listing), and the multi-digit dup
fall-through (`12>"&"x` opens the file `&x` at fd 12, bash parity).

Measured flips worth naming: a coincidental parity turned into a documented
divergence (`echo a "&">x`: fdshell today wrote `x` = `a` like bash's `x` = `a
&`; under the gate the word prints `a &>x` and no file — the word-split family
owns it); rc 1 → rc 0 (`echo hi 1'>'` was an `invalid redirect` parse error,
`echo a '<'f` an ENOENT open, `echo a '&>'%v` an unset-fd-variable error); a
report-text flip (`cat "<f_in"x` now reports `cat: '<f_inx'`, the argument, as
bash does). Pin a redirect bug's fix at the **filesystem** (the scratch
listing), not only stdout: every row of the family shows its truth in which
files exist.

**The operand side and the four `&>` arms** (task #250)

The bare operator's **operand** is gated on the leading `<`/`>`/`&`/`%` byte's
mask bit (`scan::heredoc::op::operator_word`, task #323: `> "&f"` opens `&f`).
`fq` is **not** `fully_quoted(mask)`: `"&>$(echo x)f"` has an all-`true` mask,
while `""$(true)` has no mask bit at all.

The gate belongs at the **top of the parser**, never on the redirect
construction: `parse_bg_redirect` has four arms over the same word start
(`&>f`, `&>>f`, the bare `&>` + next token, `&>&name`, `&>|&name`), and a
path-arm-only gate leaves `echo hi '&>&name'` recording a background job (the
literal word eaten, its output arriving *after* the next statement's) and
`echo hi '&>' f` eating `f` as its operand. The minimum pin set is therefore
each arm fully quoted, in both layers: `parse/tests.rs` for the parse shape
(`args`, `redirects.is_empty()`, **`pidvar.is_none()`**, **`!bg_force`** — the
last two are what a partial fix passes without) and `tests/redirect.rs` for
the filesystem fact (the scratch listing must be empty: the stdout assert
alone cannot tell a redirect from an argument that happens to print nothing).

One side effect is worth naming: the top gate also aligns the byte-level
heredoc count with the token layer. `echo a '&>' b <<EOF` counted one body at
byte level while the token layer turned the quoted `&>` into a bare operator
that swallowed the next word — `b`, or the `<<EOF` itself, an
`invalid redirect` parse error. After the gate both layers see the same words
and the line runs, as bash
(`parse/tests.rs::test_fully_quoted_bare_operator_does_not_swallow_a_heredoc`).

No arm is needed for a `\&>`-leading word: its token text starts with `\`, so
`strip_prefix(b"&>")` already fails — the same rule LESSONS records for `\if`.
Mutation note for the gate line: `cargo mutants` (27.1.0) generates **no**
mutant for an `if *fq {` gate — a deref of the `&bool` bound by the token
pattern is not a mutation site for it, in `parse_bg_redirect` and in the two
older gates (`parse/redirect.rs`, `parse/here_string.rs`) alike (all three
`fq` guards are gone since #264, subsumed by the mask gate below — the blind
spot applies to any future `fq`-style deref gate). What it does generate for
the parser is the whole-function value mutants; the `Ok(None)` one is caught,
the `Default::default()` pair is unviable (`BgRedirectResult` has no
`Default`). So a mutation run reporting no mutant at the gate line reports the
tool's blind spot, not a hole in the pins — the pins that own this rule are
the four-arm set above, and they fail on the ungated tree (verified by
stashing the gate: 7 unit + 4 integration pins fail, the deviation pin
passes).

## A physical line's region list is one global stream, so a boundary that flushes mid-line must leave the cursor on the line (task #313)

`cat <<A & cat <<B` + four body lines printed `x` and then ran `y`/`B` as
commands: the plain `&` flushes the runs it terminates, and
`segment/bg.rs::mark` parked the cursor at that flush's **resume** — the end
of the physical line's **last** body region — while also bumping
`book.line_start` past the `&`. The command text behind the `&` was therefore
never scanned, and its body lines became statements. Every other separator is
fine because it flushes at a boundary the region stream does not straddle: the
`;`/newline flush sees the whole line, and the `&&`/`||` layer hands out
bodies by the same global count (`cond/parts.rs::take_bodies`).

The invariant ("bodies are allocated in **global per-line operator order**",
the entry above) has a cursor half that the `&` split was missing: a physical
line's region list is **one** stream, so a boundary that flushes *inside* a
line must (1) claim only its own prefix regions, (2) leave the cursor
**on the line** (`amp + 1`) so the text behind it is scanned as runs, (3) keep
`line_start` at the physical line's start, so the suffix flush's `assigned` =
`operator_count(line, line_start, run.off)` picks the suffix's region by its
**global** index, and (4) publish its resume as `book.body_floor`, so no later
flush of that line resumes inside a claimed region. `mark`'s tail guard (`if
book.i <= amp`) stays the sole advancement rule (see the #326 entry);
`segment.rs` still `continue`s after the `Async` arm.

**Measure the plan's fix, not only its bug.** The plan's §2.1 widened
`flush_line`'s region window from the flush's to the physical line's bounds
(`heredoc::line_start` / `line_end_after`). Measured, that widening is
**unnecessary** — with `line_start` untouched, the suffix flush's window *is*
already the physical line — and it **costs** the glued form: the window that
swallows the `&` reads the operator's word as `A&` (`&` is an ordinary word
byte for the tokenizer, `scan::heredoc::lines::token_word_end`), so no line
matches that delimiter — and since task **#364** that is the end-of-file
claim: the glued line's first operator claims the rest of the stream and the
suffix behind it carries an empty tail region instead of flushing body-less;
the two shells still part on the warning (fdshell warns, bash reads `&` as the
operator, pinned in
`segment/bg/tests.rs::both_the_glued_and_the_comment_suffix_carry_their_bodies`).
One unit pin
(`segment/line/tests.rs::flush_line_indexes_the_line_stream_globally`) records
the two flushes of the same line and the index each uses; keep the window
where the caller put it. The two rows the widening was meant to fix
(`cat <<A & cat <<B # note`, glued `cat <<A& cat <<B`) are not new rules: a
run that trails its physical line is flushed body-less
(`flush_line_multi_line_runs_are_body_less`) and a line whose operator word is
unreadable claims no regions (#275's all-or-nothing granularity). They stay
pin-as-measured divergences.

Pin-writing rules, both of them bitten here: a background-job pin **reaps**
its job, and `wait` must be the script's **last** line, written `wait;`, or
`wait $!` — a bare `wait` at the end of a line inside a multi-line script
opens fdshell's event-`wait` **block** (`POSIX_COMPATIBILITY.md`), so a pin
ending `…\nwait\necho tail` is a parse error at `script.rs:53`. Async output
has **no** order: the *same* binary printed `x y` and `y x` on consecutive
runs of the same script, so compare line **sets** (the `lines()` helper sorts)
or give each writer its own file; pinning the concatenation is a flake. fd-3
rows go through `run_fd3_closed` (LESSONS/#312), and `git status --porcelain`
after the run catches a leaked `async-*` scratch file before it breaks
`glob::tests::relative_pattern_walks_from_the_base_fd`.

Task #463 adds two facts to that rule. A line **missing** from a
`Command::output()` capture is not a scheduling race: the harness reads to
EOF, EOF needs every writer closed, and the pin's `wait` precedes the exit — a
write that happened is never left behind, so a missing line means the writer
wrote nothing, died, or wrote elsewhere. The load-dependent channels of these
rows sit **outside** the assertion: nextest's 10 s per-test slow-timeout, and
the harness's spawn failure, LESSONS: "e2e tests that assert" (a
`.output().unwrap()` in a helper reports fork `EAGAIN`/`ETXTBSY` as an
`io::Error` and is itself a flake) — which is why the fix here is the
per-writer shape and never a retry. Second: a **direct** run of a test binary
is not a load detector for a file whose rows share a pid-named scratch file,
because libtest threads share the pid and two rows using one tag collide on
one file (measured: 16 of 50 direct runs of the async binary red on an
unmutated tree, all of them in the two rows sharing `mla`/`mlb`); the loop
must run under nextest, where every test gets its own process.
`safe/fdshell/tests/async.rs::a_conditional_with_a_heredoc_prints_its_body_and_records_a_job`
is on the per-writer file shape now, and it is green in 350 focused runs under
concurrent full-suite load.

Resolved by task #525 (rule 17): `mark`'s `amp + 1` is now computed **once**
(`let past_amp = amp + 1;`) and shared by both consumers, so the family sits
at one site and a mutation there hits the load-bearing consumer too — the two
mutants this entry recorded as **provably equivalent** (`+`→`*`, `+`→`-`) are
now **caught**, killed by existing pins
(`segment/bg/tests.rs::invalid_splits_are_marked` and
`tests/run.rs::block_body_ampersand_then_semicolon_records_no_job` go red at
`-j1`). Why they were equivalent before the sharing: the sole advancement rule
directly below normalized every value ≤ `amp` to `amp + 1`, so the fast path's
mutated write was recomputed away and the final `Book` state was identical
byte-for-byte — the convergence became observable the moment both consumers
read one value. Deleting the tail guard is *not* an option (that entry pins
what it protects).

## A separator-shaped word needs the span gate, because the scan-back breaks on the separator byte itself

POSIX §2.9.1 recognizes a metacharacter only **unquoted**, so bash reads
`";"`, `';'`, `"|"`, `"&"`, `")"` as ordinary **word bytes**: `echo a ";" b`
prints `a ; b`, `case x in a) echo A ';;' ;; esac` prints `A ;;`, and a quoted
`;` never restarts command position inside a block body. fdshell's tokenizer
emits each of them as a **word token whose text is the separator**, so every
whole-word separator test in the parse layer reads word data as a statement,
pipeline or `case`-clause boundary. One gate owns the fix: the token's own
`parse/token_word.rs::Token::span_word` — text **and** the span test, now
`ShortCStr::is_shorter_than_span` (task #545) — called at every site. A
call-site copy of the `te - ts == t.len()` arithmetic is the byte-identical
private duplicate that drifts (the entry above "An empty quoted region…").

The gate is the **raw span**, never the mask and never the scan-back:

- the mask is blind — `"";` is an empty word token **plus** a real `;` token
  (the pair owns no bit, and the `;`'s span is one byte), and `a";"b` is
  **one** word whose text is `a;b`, so no separator-shaped text exists to gate
  at all; - `keywords::quoted::quoted_word`'s scan-back stops at the byte that
  breaks a word, and **that set contains `;`, `|`, `&`, `(`, `)`, `<`, `>`** —
  for a separator-shaped word the walk ends on its own byte, so the scan-back
  is sound only where the word ends in a *letter*: it stays the **keyword**
  gate (`keyword_word`), and the separator gate cannot be it. The span form is
  also the only one computable at the sites that have the token and no `line`
  in reach; two of them are where the rule was born (`semi/trim.rs`,
  `semi/preceded.rs`), and because the gate's only data is the token's own
  fields it sits on the type — `parse/token_word.rs::Token::is_semi` and
  `parse/token_word.rs::Token::is_list_terminator` — with those files as its
  callers. The rest reach it through the same method
  (`pipeline/stage.rs::trim_at_semi`, `envassign.rs`'s statement bounds,
  `case_block/literal.rs::word_at`) — one gate for all of them, no `line`
  threaded through the parse layer.

The **escape** spellings need no arm, and that is the tokenizer's standing
rule (#109, "POSIX #4.1 escapes"): `\;`, `\|`, `\)` keep the pair in the token
**text** (`parse/token/escape.rs`), so their text is `\;`, not `;`, and no
separator test fires — `echo a \; b` is parity today. Pin them: the pin kills
anyone who "widens" a separator text test into a quote-removed comparison,
which is what would split `echo a \; b`.

The byte test one gate away is real:
`semi/trim/background.rs::is_newline_semi` asks `line[start] != b';'` of a `;`
token to tell a newline from a `;` byte ("A `;` token is a newline in
disguise", task #355) — for a quoted `";"` that byte is `"`, so it read **word
data as a newline** and let the `&`-terminator flag walk over it. Gating the
text test first is what makes the byte arm mean what it says.

Byte/token lockstep: the byte splitters (`segment`, `cond`, `scan/advance`)
need no gate, because they read raw bytes where a quoted separator's word text
is `";"` / `"|"` and no separator row can fire;
`parse/redirect/clobber/pipe.rs::pipe_token_span` is this rule for the `|`,
and its doc is the template. A token-level rule that fires on word data is the
divergence; a byte-level rule that sees the quote bytes is not.

Pins: `parse/token_word/tests.rs::span_word_gates_every_separator_spelling`
(the `";"` / `';'` / `"";` / `a";"b` / `\;` spellings — `"";` is the
mask-blindness pin, `\;` the no-widening pin), `parse/semi/trim/tests.rs` +
`parse/semi/preceded/tests.rs` (slice **text**, never the rc, per #355),
`tests/quotes.rs::a_quoted_separator_word_is_word_data`, and the fence the
blast radius names: `tests/heredoc.rs`, `tests/block_bodies.rs`,
`tests/cond_blocks.rs`, `tests/case.rs`, `tests/group.rs`,
`tests/pipeline.rs`, `tests/async.rs`, `tests/env_assign.rs`,
`tests/glued_pair.rs` green untouched.

## An operator word in a word slot is ONE predicate's answer; each position supplies only its owned set

The parse layer used to test "is this token this operator word"
**at every site separately**, and each site listed only the words it happened
to notice: the `for` word list knew the plain `&` (task #360), the `case`
pattern list only the `;` it skips. One missed site is exactly one bug — tasks
#495 and #496 were two of them. The rule is now one predicate,
`parse/word_quoted.rs::operator_word`: the set
`keywords/position.rs::separator_shape` plus the pipeline `|`, which stays
`parse/redirect/clobber/pipe.rs::pipe_token_span`'s byte, read through the
span gate of task #396's — see
LESSONS: "A `|` preceded by `>` is the `>|` operator byte, and the byte-level and token-level rules must call ONE predicate"
and
LESSONS: "The metacharacter boundary is a keyword-word rule: one byte set, one reserved list".
A quoted `"&&"`, `'&'`, `\&` or glued `x&`/`x&&` fails the gate and is word
data. The only per-site variation is **data**: the `owned` closure naming the
words this position's own grammar puts in a word slot — the `for` list owns
its `(`/`)` (task #470 decided them) and the `;`/newline terminator before
`do`; the `case` pattern list owns `|`, `(`, `)`, `;` (`;;`, `;&` and `;;&`
are two tokens each, and task #420 owned that family in the
**clause-terminator** position). Everything a position does not own is
reported, and each site answers with its own error: the `do` expectation at
the `for` list, `case: empty pattern` at the pattern list, because there the
operator word leaves the pattern empty.

The owned half must be a **word**, so the `for` list's terminator cannot be
decided inside the closure — the caller hands the predicate the list minus its
trailing terminator **run**: at most one real `;` byte, then any run of
newlines, read from the **end** of the slice (task #559 — this gap is one rule
with the arithmetic tail's, and the byte test plus both run directions now
have one owner, `parse/semi/gap.rs`, the byte as data; comment rows need no
arm because the tokenizer drops them, so the newline of the row **before** a
comment is what stands in the run). The trim stays **asymmetric**: the leading
side is not the gap. That is why the gate reads the **untrimmed** slice and
lands before `trim_semi`: `for i in ; 1; do` is the leniency flipping to
bash's side, and the rule stays a builder rule, per
LESSONS: "A word-list rule lives at **two granularities". Both directions of
`owned` are pinned at each site: a parameter that never changes the answer is
an equivalent mutant, per
LESSONS: "A shared parser must gate the flag only one builtin honors".

Task **#420** finished the `case` half of this rule, on the
**clause-terminator** side only: the family is `;;` stops, `;&` runs the next
clause's body, `;;&` tests the next clause's patterns against the same word,
and it is **glued-only** — the tokenizer emits a token for `;` alone and `&`
is an ordinary word byte, so `;&` and `;;&` arrive as two and three tokens and
the raw span **is** the rule. `; &`, `; ;&` and `;; &` stay body data with the
answers they already had, and the scan that finds the window and the kind it
assigns are one predicate (`parse/case_clause/terminator.rs`: `kind_at` plus
the resume step), because "which window" and "which kind" are the same
decision (STYLE 2.1/2.6). The **pattern-slot** rows are untouched and stay
this site's own answer: `collect_patterns` runs first and never lets an
operator word into a word slot, so `case a in a;& b) echo B;;` and
`case x in 1 ;& ) echo hit;;` answer `case: empty pattern` (fdshell rc 1, bash
rc 2).

One cost is pinned: a terminator's **head must be a real `;` byte**. The
tokenizer's newline-as-`;` token is bash's *list* separator, not the
terminator's head (see
LESSONS: "A `;` token is a newline in disguise: the body-slice rule must read the token's byte (task #355)"),
and that is exactly what makes bash's accepted `echo A` + newline + `;& b)`
answer the chain's `A`,`B`: the newline ends the list and the real bytes
behind it are the terminator. The price is the mirror row `echo A;;` + newline
+ `& b)`, which bash stops at rc 2 and fdshell answers through the plain `;;`
and the pattern-slot error — pinned as measured, not fixed.

Pins: `parse/word_quoted/tests.rs::operator_word_reads_the_gate_and_the_owners_set`, `parse/case_clause/terminator/tests.rs`, `tests/case.rs::the_semi_and_ampersand_clause_terminators_run_the_next_clause`, `tests/case.rs::the_glued_only_boundary_stays_as_measured`,
`parse/for_block/tests.rs::an_operator_word_in_the_word_list_is_a_parse_error, `parse/case_clause/tests.rs::an_operator_word_in_a_pattern_slot_reports_the_empty_pattern`, `tests/loops.rs::a_standalone_operator_word_in_a_for_word_list_is_a_parse_error`, `tests/loops.rs::the_parens_of_a_for_word_list_are_rejected` (renamed and flipped by task #470, which decided the parens it used to leave), `tests/case.rs::an_operator_word_in_the_pattern_list_is_a_parse_error`; the flipped fences `tests/cond_blocks.rs::for_list_with_and_is_a_parse_error`, `tests/block_redirect.rs::closer_shaped_words_stay_word_data` (`done|cat`: the `|` breaks the word, so it was never glued) and `tests/loops.rs::other_operator_words_in_a_for_word_list_stay_words` (the glued and quoted spellings that stay divergences); the gate's own LESSONS: "A separator-shaped word needs the span gate, because the scan-back breaks on the separator byte itself". Task **#559**'s gap run is pinned at its owner — `parse/semi/gap/tests.rs::the_byte_test_separates_the_semi_byte_from_the_newline` and `parse/semi/gap/tests.rs::the_gap_is_one_rule_read_from_both_ends` — with the word-form builders `parse/for_block/tests.rs::the_terminator_run_before_the_do_belongs_to_the_word_list`, `parse/for_block/tests.rs::the_gap_that_breaks_the_run_stays_a_parse_error_for_the_word_form` and `tests/loops.rs::a_terminator_run_before_the_word_for_body_matches_bash`.

## A text comparison in the recognition layer is the ONE quotedness gate's answer; the glue row, the payload row and the bare-operand arms are one rule at three granularities (task #530)

A rule that compares a **word's text** to a separator shape —
`word.eq_bytes(b";")`, `tokens[j].0 == word`, `rest.starts_with(b"|")` — has
already answered the quotedness question, and answered it wrong: POSIX §2.9.1
builds syntax out of **unquoted** bytes, so every site must supply the gate
rather than trust the text. The gate is the one
LESSONS: "A separator-shaped word needs the span gate, because the scan-back breaks on the separator byte itself"
names, and the three copies that read text now call it:

- **the glue row** — `parse/semi/closing/word.rs::glue_at` decided a split
`||`/`&&`
  pair's head/tail from the neighbours' **texts**, so a quote-protected `"|"`
word
  standing next to a real `|` read as a pair half; both comparisons go through
  `parse::Token::span_word` (`parse/token_word.rs`, text **and** span).
- **the payload rows** — `keywords::pair_payload` and
`keywords/position/payload.rs`
  read the payload behind a glued pair or pipeline byte from quote-removed
text, so
  `a"&&"if` scored a pair with payload `if` and `x"|"` took the pipeline-stage
row.
  The gate is an input now (`mask` / `op_quoted`) and it reads **the
operator's own
  bytes** — the pair's offset inside the word, byte 0 for the `|`-prefix rows
— so a
  word whose *payload* is quoted and whose operator is not keeps scoring (the
#413
  rule, LESSONS: "An operator word in a word slot is ONE predicate's answer; each position supplies only its owned set").
- **the bare-operand arms** — `scan/heredoc/op.rs::invalid_delimiter` gated
its `;`/`|`
  arms on a flag whose value each family chose, so the path families' `false`
made
  `echo x > ";"` a syntax error where bash writes the file `;`. The arms read
  `mask::quoted_at(mask, 0)`, exact for a word that **has** bytes, and the
empty arm
  keeps the raw-span flag as its own input (`empty_span_quoted`) because a
zero-byte
  quoted region has no mask bit; the path families pass `false` and keep their
  documented `> ""` answer.

A byte-level caller passes the neutral `&[]` and stays byte-identical: a short
or empty mask pads to *unquoted*, so the gate degrades to the text rule it
already implemented.

Measured against bash 5.3.9 (stdout, rc, files created): `> ";"`, `> ';'`, `>
\;`, `> "|z"`, `>> ";"`, `&> ";"`, `<> ";"`, `> "|"`, `> "&"`, `> \&` and
`> ";" ; echo after` are bash-equal now; `cat < ";"` is rc parity (both rc 1,
the message style differs); `> ""` and `> %v` keep their owners' answers. The
#474 shapes (`echo "|" | cat`, `echo "|" \| cat`, `echo "&&" && echo Y`,
`a"&&"if`, `x"|"`) are bash-equal **before and after** — what the gate moves
shows in-process, which is why the fence is a unit pin and the end-to-end rows
are parity pins.

Pins: `parse/semi/closing/tests.rs::a_quoted_operator_word_is_no_pair_half`
(runs red on the ungated glue rule),
`keywords/position/tests.rs::a_quoted_operator_word_starts_no_stage_and_no_pair`,
`keywords/pair/tests.rs::a_quoted_operator_byte_carries_no_pair`,
`scan/heredoc/op/tests.rs::invalid_delimiter_gates_operator_bytes_on_the_quote_mask`,
`parse/redirect/tests.rs::a_quoted_separator_operand_is_a_path_and_the_unquoted_one_is_not`,
`tests/redirect.rs::a_quoted_separator_operand_is_the_file_name`,
`tests/glued_pair.rs::a_quoted_separator_word_is_word_content_end_to_end`,
`tests/heredoc.rs::a_quoted_delimiter_may_be_a_separator_word` (flipped to
bash parity), `tests/redirect.rs::quoted_empty_target_stays_a_parse_error` and
`tests/redirect.rs::unquoted_operator_operands_stay_syntax_errors`. Every new
input is pinned on **both** answers at ≥2 families — a parameter that changes
nothing is an unkillable mutant.

## A word-slot operator rule sees the tokenizer's word granularity, not the bytes

At a **word slot** (POSIX 2.9.4.3's `case WORD in`, POSIX 2.9.1's `for` word
list) the reject rule runs on the tokenizer's granularity, and that is exactly
enough: a `(` at a word **start** is the word's first byte (word-opening
`(`abc`), a bare `)` arrives as its own separator token, and both land inside the rule. The two signals of the word-opening reading are the same ones `take_open_paren`/`opens_groups` read — the mask bit of byte 0 plus the leading byte — and the predicate's only data is the token's own state, so it is a method (see LESSONS: "A predicate whose only data is the domain type's state is a method; the orphan rule marks the border"). A `(` **inside** a word stays word data where bash rejects it (accepted divergence, pinned as measured); escape spellings never fire because the pair keeps the backslash as the leading byte, so a per-byte "word contains an unquoted `(`" scan is the wrong shape — it would over-reject the escaped `\(` the span-gate family keeps out of text tests (see LESSONS: "A separator-shaped word needs the span gate, because the scan-back breaks on the separator byte itself"). Each side of the rule's `||` must carry the verdict on its own (CATCHING_MUTANTS rule 8): the word-opening row `(abc` never reaches the ONE set, the predicate- only row `a
) b` never opens with `(`.

Pins:
`parse/token_word/tests.rs::opens_with_open_paren_reads_the_two_signals`,
`parse/word_quoted/tests.rs::slot_rejects_pins_both_sides_of_the_or`,
`parse/case_block/tests.rs::the_word_slot_rejects_the_operators_bash_rejects`,
`parse/for_block/tests.rs::a_quoted_ampersand_in_the_word_list_stays_a_word`,
`tests/case.rs::a_paren_in_the_case_word_slot_is_rejected`,
`tests/loops.rs::the_parens_of_a_for_word_list_are_rejected`.

## A pre-parse rewriter runs per statement, so a mid-run option toggle moves the later statements (task #471)

**Rule:** alias expansion is **mode-independent** in fdshell — REPL, `-c` and
a script file alike — because the rewriter sits inside the per-statement run
(`run.rs`'s `run_one`, reached one statement at a time from
`script.rs`/`cond.rs`) and reads the **live** `ShellState`. So an option
written as an *earlier* statement decides what a *later* statement's rewriter
sees: `alias e=echo; shopt -u expand_aliases; e hi` does not expand (the
resolve layer's error naming `e`, rc 1) while
`shopt -u expand_aliases; alias e=echo; shopt -s expand_aliases; e hi` does.
bash parses the **whole** `-c` input before running anything and substitutes
aliases only in the interactive shell — non-interactively it needs `shopt -s
expand_aliases`, and that row therefore stays unexpanded — so each row of the
measured table is an accepted divergence, pinned at fdshell's value with
bash's in the assertion message: `alias e=echo; e hi` prints `hi` at rc 0
where bash gives rc 127 `e: command not found`; `alias x=true; x; echo rc=$?`
prints `rc=0` against bash's `rc=127`; `alias ls=x; ls` names `x` at rc 1
where bash runs the real `ls`; `alias e=echo; case abc in (a*) e m;; esac`
prints `m` at rc 0 where bash gives rc 127 — the row #334 exposed by making
that arm reachable (its `(`-strip pins stay in `tests/case.rs`, which never
aliases a word, so the two suites do not overlap). `options::DEFAULTS` already
ships `expand_aliases` on for every mode and its own doc comment names bash's
interactive-only rule, and the sibling rewriter (`brace_expand`) runs in every
mode for the same reason, so the decision is to keep the mode-independent rule
with the `shopt` toggle as the user's control; making the default
mode-dependent is a behavior migration (DEFAULTS → 0, an interactive seed in
`repl/run.rs`, ~20 flipped pins, pty tests) this task does not own.

Not the same mechanism as
LESSONS: "A pre-parse text rewrite is re-tokenized: generated `#`/keyword bytes are re-recognized"
— that entry is about what the tokenizer re-recognizes in rewritten bytes;
this one is about *when* the rewrite runs relative to the statements that set
its options.

Pins:
`tests/alias.rs::expansion_is_not_gated_to_interactive_accepted_divergences`,
`tests/alias.rs::a_mid_script_shopt_enable_takes_effect_on_later_statements`,
`tests/alias.rs::expand_aliases_gate_disables_expansion`,
`tests/shopt.rs::expand_aliases_on_by_default`, plus the README "Aliases"
paragraph.

## A separator the splitter erases: the parse layer never sees a line-leading `;`

The segment splitter drops the empty run before a separator token
(`segment.rs`, `if !part.is_empty()`), and `parse/semi/trim` trims bracketing
`;`s off bodies — so a statement whose line **opens** on a separator is a fact
only the segment scan can see, and the rule lives in the preflight-marker
family (`Segment::LeadingSeparator`, marked at a scan unit's head: top-level
scan units are physical lines). bash 5.3.9 rejects every member of the family
with rc 2 (measured table in the task); the house convention is fdshell's own
message at rc 1 (task #367's pre-pass shape — the report rides **first**,
because bash names the leftmost token — the order is pinned by
`; echo a ;& echo b`). The message reuses
`ParseError::ExpectedCommandBeforeOp` naming the token (the #406 family — its
column-1 gate is this rule's cond-list twin; STYLE §4.7). Three gates keep it
narrow: byte-gated on the real `;` (the newline's `;` and end of input keep
their measured leniency — `echo a` + blank line + `b` is parity, and the
`;\n;` spellings arrive at the top level as one ScriptText, so their `;` is
mid-scan: measured divergences, the `&` owners' deferral precedent of
#326/#468 — cross-ref
LESSONS: "A word-0 redirection operator is a **three-layer** rule", and the
`;\n;` delegation entry above, whose reader must-not-fire pins across newlines
stay true at both granularities); empty-run-gated at the scan-unit head
(`x ; y`, `x;`, the `;;` pair's own single mark — `;; x`, `x ;; y` — stay
their owners'); and `!in_block`-gated (task #300's parse trim leniency —
`{ ; x; }`, `then\n; x`, `do ; x` — "stay as they are";
`if :; then\n; echo hi\nfi` is pinned rc 0 naming the gate). The #492 join
rule and the split.rs `peek` comment
("the `;` line is fdshell's accepted divergence") describe where the rule does
**not** reach.

Pins:
`segment/tests.rs::the_line_leading_mark_fires_at_the_scan_unit_head_only`
(both sides of every gate, each gate killed), the flip rows and new pins in
`tests/semi_semi.rs::the_measured_families_stay_measured` (lone `;`, `x\n; y`,
`# c\n; x`, the order row, `; >f`, the rc-0 gate pin),
`tests/heredoc.rs::heredoc_after_semicolon_with_no_command_word_reports_the_separator`
+ its `cat`/`> f` twins,
`tests/pattern.rs::unset_parameter_expands_to_empty_with_a_pattern` (surfaced
pin: an empty def makes the helper's script open on the `;`), and the
unchanged `segment/bg/tests.rs` scan pins (`&\n;` stays a whole-string
divergence — `newline_ends_the_peek`).

## The block-depth scan closes a `'…'` span at its closing quote (task #519)
`comment/depth_delta.rs`'s `'` arm is symmetric with its `"` arm and with
`ScanState::advance`: the closing byte toggles the span shut, the completed
quoted word splits, is scored `0` by the word gate, and leaves the place an
ordinary word leaves. The old asymmetry (a `bare` gate so the closing `'`
never matched its arm and the span kept the rest of the run) leaned on
"a run's tail is data" — which holds only **outside** a word list. Inside one,
task #273's rule keeps command position alive (the `in` row puts the rest of
the list in `Place::Pattern`, and the block's own closer scores there), so a
quoted word must stay word data and put a closer written behind it in argument
position: bash takes `case 'x' in esac` at rc 0, and fdshell reported a
missing `esac` until this task.

Pins:
`tests/case.rs::a_single_quoted_case_word_or_pattern_word_keeps_the_block_closed`
(word slot, pattern slot, empty quote pairs, and the body-carrying controls,
with bash 5.3.9's measured values); the three closing-byte rows of
`comment/tests.rs::a_quoted_run_exits_its_scope_at_the_closer_byte` (all three
quote kinds exit their scope at the first byte, `-1`); the four blast-limit
rows added to `tests/block_closers.rs::the_rc_1_family_stays_a_parse_error` (a
quoted body word keeps the closer an argument, both quote kinds — the rc-1-vs-
bash-2 family unchanged).

## The block scan's run splits its words on a space or a tab (task #520)

`comment/depth_delta.rs`'s word unit is the tokenizer's whitespace
**minus the run-boundary bytes**: a space and a tab. A `;` or a newline is
exactly where `scan_block` breaks a run, so neither can sit inside one, and
neither shared predicate can be reused at this arm: `bytes::word_break`'s
metacharacters (`; | & < > ( )`) are run *content* — the glued cond pair of
task #236, the glued closer operand of task #413, the clause `)` of tasks
#396/#421 — and `scan::advance::is_word_break`'s wider whitespace is bash's,
which refuses a `\v`/`\f`/`\r` break here. Three word-break sets, three
owners; the arm names its two bytes. The set matters because one word yields
**one** score and only `word_step` moves `place`
(LESSONS: "A run scanner's quote/backtick"), so a shape that needs two words —
`in` opening the `case` word list, then the closer scoring behind it — is
unreachable until the run splits.

Kill rows are the **single-byte** rows, one per side of the arm
(CATCHING_MUTANTS rules 3/8): a byte can be only one of the two comparisons,
so the `||`→`&&` mutant splits nothing at all and dies on both, while each
inverted comparison fails its own byte's row. The `<VT>` row is a control, not
a kill row — no mutation of this arm turns it into a word break — so it is the
row that breaks if someone "simplifies" the arm to a shared whitespace
predicate. Pins:
`comment/tests.rs::the_run_splits_its_words_on_a_space_or_a_tab` (tab row
closed, space row closed, `<VT>` row not closed; each of the three kills all
three mutants, measured by hand) and
`tests/case.rs::the_tab_spelling_of_the_empty_clause_list_is_the_space_one`
(every tab spelling of the empty clause list equals its space spelling at
bash's rc 0; the `\v`/`\f`/`\r` and closer-behind-an-argument rows stay at
their measured rc 1, and the other blocks' tab-before-closer rows stay as
their own owners pinned them).

## A `\`+newline pair is joined before tokenization (#570 word start, #573 keyword edges, #765 recognition surfaces, #766 unit trims, #806 residual five)

bash removes every `\<newline>` pair *before* tokenization, so a pair can
never be word bytes. fdshell keeps a pair in the word text (see
LESSONS: "POSIX #4.1 escapes") because a word's `start`/`end` index the
**raw** line and the folding surfaces (`bytes/fold/raw.rs::fold_impl`,
`bytes/fold.rs::fold_mask`, `substitute/arg/escape.rs::unquoted`) are what
drop it from the text they consume: a tokenizer-wide drop would move every raw
offset a word surface reads. So the join is gated on the **word start** — the
tokenizer's `b'\'` arm calls `parse/token/escape.rs::read_line_continuation`,
which consumes the pair only when no byte has been pushed for the current word
and no quote has started it (`cur.is_empty() && !word_quoted`) and re-anchors
`start` after the pair. Mid-word pairs stay exactly as they were.

The join buys the plain spelling the gap rules already accept — `;` token,
then body keyword. Accepted at bash's rc 0 (bash 5.3.9): `for i in 1 2 ;\` +
row + `do …`, the glued `;\`, a space/tab/blank/comment row, a body-side
here-doc, and the `if`/`while`/`until`/C-style-`for` twins. Still rejected
(bash's rc-2 class, fdshell rc 1): the **no-`;`** spellings — the join cannot
rescue a head with no control operator (#559 owns that) — a second `;`, and
the `&`. A pair behind an empty quoted word (`""\` + row + `x`) has already
started a word, so it stays word text; bash's answer still holds: the folding
surface drops the pair at expansion.

The closing-keyword family was the same seed where that rule does not reach;
the fix is no third scanner: the recognition table (`keywords/kind.rs`) reads
a keyword word **without the pairs at its edges**
(`bytes/continuation.rs::continuation_free`) — `\<newline>done`,
`done\<newline>`, both. The table is the one owner (four scorers,
`script/unclosed.rs`) and the fold moves no offset: the quote gate, the
lookahead rows and the stray caret keep the raw `word_end`. A fragment-level
drop desyncs `span_start`/caret; tokenizer-wide drops move raw offsets
(above). Two readers feed it, each holding a different word: the **scan**
reader's is a trimmed run, so a trailing pair's newline is gone and the word
ends in the pair's `\` alone — the byte behind it (`line[word_end]`) says the
break is there; the **token** reader's carries the pair verbatim, and a `\`
ending its span is the pair's head (`continuation_free_span`). A `\` with no
line break behind it — end of input, an escaped space, an escaped backslash —
is no continuation, so bash's syntax error stays one.

Task #765 closed the five surfaces the table did not own with one rule per
read site: **a recognition read folds the bare pairs; every offset a caller
measures stays raw**. The table reads the **full** fold
(`bytes/continuation.rs::continuations_folded`), quote aware — every bare pair
in the word drops, a pair inside a plain `'…'` span stays literal (POSIX
§2.2.3), and a word with no pair comes back **borrowed**, so the fold is
invisible to it and idempotent. That one owner carries the mid-word rows
(`d\<NL>one` is `done`), the brace-group/subshell/definer run-tail reads and
the raw-span predecessor gate together, so the layers cannot drift. The scan
side added two more: `scan/advance.rs`'s pair arm is **word-neutral**
(`scan/advance/escape.rs::advance_escape` — a word start stays unstarted, a
mid-word word stays alive), which is what lets `)` close a subshell, `{` open
a group and `#` be a comment behind a consumed pair; and a run's first word is
read past the pairs (`bytes/continuation.rs::pair_head`), their length counted
in every seed. A fragment whose fold is empty is **not a word**: it scores
nothing and leaves the place unchanged, so a pure pair in front of a closer no
longer eats it.

Task #766 closed the family the fold cannot reach: the pair at the **end of a
line**, where the closing byte is the line's own break and every trim between
scan and tokenizer eats it as padding. Nothing downstream can rescue it — a
trim that ate the break left a bare `\`, byte-identical to bash's
end-of-**input** shape, so join and literal are the same bytes by the time any
fold runs (`echo a\` printed `a\`, `done>f\` wrote the file `f\`). So the join
owns the trim: `bytes/continuation.rs::trim_pair_aware` trims both edges
**except** the break that closes a trailing pair, and the four sites that hand
a unit's text to the tokenizer read it — the run (`segment.rs`), a block's
command text (`script/segments.rs::run_block`), the deferred-`&` word
(`segment/bg.rs`) and the REPL buffer (`repl/run.rs::read_input`). It needs no
quote walk of its own: the scan stops at a plain break, so a break sitting
behind the tail's `\` is always a pair's tail, while whitespace **behind** the
pair is still padding. A second trim (`cond/units.rs::unit_text`) was measured
and is **not** reachable with a trailing pair, so it was left alone.

Task #806 closed the residual five read sites the same way — route the read
through the one owner, extending the owner where it was too narrow, rather
than adding a new fold. The trim generalized from "keep the newline closing a
trailing pair" to "keep the byte closing a trailing escape pair when that byte
is whitespace and the `\` run before it is odd"
(`bytes/continuation/trim.rs::trim_pair_aware`): an escaped space or tab at
end of line is word content the tokenizer keeps, an even run is an escaped
backslash plus padding. The first-word reads gained a leading gap of
whitespace and pairs interleaved (`bytes/continuation/head.rs::leading_gap`
for trimmed runs, `bytes/continuation/head.rs::leading_pair_gap` at a cursor,
where a whitespace run counts only when a pair follows it), so a pair behind
whitespace inside a run (`\<NL>  \<NL>f() { … }`) starts the first word behind
every pair; the definer walk skips bare pairs without ending the word
(`keywords/function/walk.rs::word_end`), and the arith-`for` run head reads
its gap the same way (`keywords/kind/arith_for.rs::is_run_head`). A run whose
fold is empty is not a word at the segment flush either
(`segment.rs::scan_segments`), so a pair whose tail is only a comment or end
of input is an empty script, and the group closer split strips leading pairs
from the rest after `}` (`parse/group_block.rs::split_close`). Pins:
`bytes/continuation/tests.rs::an_escaped_whitespace_byte_at_the_tail_survives_the_trim`,
`bytes/continuation/tests.rs::the_leading_gap_counts_pairs_behind_whitespace`,
`keywords/function/tests.rs::name_len_of_definer_words`,
`tests/loops.rs::c_style_for_a_brace_body_behind_a_pair_in_a_cond`,
`tests/backslash.rs::a_pair_behind_whitespace_inside_a_run_is_no_word_byte`,
`tests/backslash.rs::a_pair_with_no_command_behind_it_is_empty`,
`tests/backslash.rs::an_escaped_whitespace_byte_at_end_of_line_is_word_content`,
`parse/group_block/tail/tests.rs::a_pair_glued_to_the_closing_brace_is_no_tail_word`
and `tests/group.rs::a_pair_glued_to_the_closing_brace_runs_the_group`.

The REPL needed the rule's other half — a prompt fact, not just stdout.
`read_line` strips the break, so a buffer ending in `\` holds the pair's head
unpaired; the join happens only *after* PS2 is asked, in
`repl/trailing.rs::trailing_open`'s dangling arm. Greedy left-to-right
consumption makes the run's **parity** the test (an odd run leaves the last
`\` unpaired, an even run's is an escaped backslash), and a `#` comment's text
is never scanned for escapes, so the arm reads the tail through the scan's own
`boundary` walk rather than a byte compare: `echo a#\` + row + `echo b`
continues (the `#` is word data) while `echo a # \` + row + `echo b` does not.
Measured under a pty against bash 5.3.20 — bash draws the continuation prompt
on exactly the rows fdshell does, and a raw byte count got the comment row
wrong.

Pins: `parse/token/tests.rs::a_pair_at_a_word_start_is_joined` (the raw range
starts after the pair),
`parse/token/tests.rs::a_pair_after_an_empty_quoted_word_stays_in_the_word_text`
(the `word_quoted` gate),
`parse/token/tests.rs::a_word_start_pair_joins_only_before_a_newline`,
`parse/token/tests.rs::a_joined_pair_after_a_separator_keeps_the_separator_token`
next to the mid-word `escaped_newline_stays_in_the_word`; the bash-parity rows
in `tests/loops.rs`
(`a_line_continuation_join_at_the_word_for_gap_matches_bash`,
`a_line_continuation_join_at_the_c_style_for_gap_matches_bash`),
`tests/cond_blocks.rs::a_line_continuation_join_at_a_block_head_gap_matches_bash`
and `tests/backslash.rs::a_join_at_a_word_start_happens_before_the_word`.

Task #573's:
`bytes/continuation/tests.rs::a_continuation_pair_is_stripped_from_the_word_edges`,
`a_line_break_after_the_word_takes_its_dangling_backslash`;
`keywords/kind/tests.rs::an_edge_continuation_pair_is_not_word_text`;
`parse/block_tail/tests.rs::a_closer_with_a_continuation_pair_is_the_closer`;
`tests/block_closers.rs::a_line_continuation_pair_at_a_closing_keyword_matches_bash`
and `a_closer_pair_that_is_not_a_line_continuation_stays_rejected`;
`repl/complete/tests.rs::a_continuation_pair_before_a_closing_keyword_completes_the_block`.

Task #765's:
`bytes/continuation/tests.rs::the_full_fold_drops_every_bare_pair_in_the_word`,
`the_full_fold_is_quote_aware`,
`the_full_fold_keeps_every_other_escape_and_the_dangling_rule`,
`the_full_fold_is_invisible_to_a_clean_word`,
`pair_head_counts_the_pairs_at_the_runs_front`;
`keywords/kind/tests.rs::the_fold_reaches_every_bare_pair_and_never_a_quoted_word`;
`scan/advance/tests.rs` (the word-neutral pair arm);
`tests/backslash.rs::a_mid_word_pair_is_folded_where_the_keyword_table_reads`,
`a_pair_before_a_block_opener_is_dropped_before_the_first_word`;
`tests/group.rs::a_continuation_pair_inside_a_group_body_is_folded` and
`a_group_body_pair_followed_by_a_word_stays_open`;
`tests/subshell.rs::a_continuation_pair_before_a_subshell_closer_is_folded`;
`tests/block_closers.rs::a_pair_as_a_runs_first_word_leaves_the_place_unchanged`
and `a_pair_glued_to_a_compound_closer_is_a_predecessor`;
`tests/cond_blocks.rs::a_pair_behind_a_cond_operator_or_before_a_group_opener_is_folded`.

Task #766's:
`bytes/continuation/tests.rs::a_trailing_pair_keeps_its_newline_through_the_trim`,
`a_trim_with_no_pair_at_the_tail_is_the_plain_trim`,
`a_backslash_with_no_break_behind_it_is_no_pair`;
`repl/trailing/tests.rs::an_odd_backslash_run_is_dangling_and_an_even_run_is_not`,
`the_run_is_counted_from_the_end_of_the_buffer`,
`a_formed_pair_or_a_terminated_line_is_complete`,
`a_comment_covers_the_tail_and_a_word_hash_does_not`,
`the_comment_gate_reads_only_the_last_physical_line`;
`repl/complete/tests.rs::a_dangling_backslash_leaves_the_buffer_incomplete`;
`tests/backslash.rs::an_end_of_line_pair_is_joined_where_a_plain_trim_left_a_literal`,
`an_end_of_line_pair_does_not_reach_a_redirect_target`,
`an_end_of_line_pair_is_joined_in_the_deferred_background_word`;
`tests/repl.rs::an_end_of_line_pair_buffers_until_the_pair_forms`.

## An unquoted `${ … }` region is one word in the tokenizer: the depth the separator arm defers to (task #707)

An **unquoted** `${ … }` region is one word, so the bytes that end a word outside
it are word bytes inside it: `sp="a b"; printf "[%s]" ${sp#* }` is one word whose
strip yields `b`, where the tokenizer's word-boundary rule used to split at the
space and leave `}` as a command path. The rule is expressed as one `usize`
counter (`parse/token/state.rs::brace_depth`): `${` raises a level, the `}` arm
lowers one (`saturating_sub`, so a plain `}` outside any region stays the word byte
it is today — no guard, no comparison mutant), and the tokenizer's five separator
bytes defer to it (`parse/token/step/region.rs`). A **counter, not a flag**: a
nested `${` opens a second level, so `${${a} b}` is one word — a boolean would
close at the inner `}` and split. A **plain** `{`/`(` opens nothing, which is
bash's rule and the body scanner's sibling rule
(`substitute/brace/scan.rs`), *not* `region_scan/brace.rs`'s — counting a plain
brace would collapse `${v#a{b} x}` from two words to one.

The depth is the third half of the word-boundary contract: a boundary moves
`start` **and** the word flags, so `word_reset` clears it with the flags
(LESSONS: "Token spans are the contract of the pre-parse rewrites"). Every byte keeps the mask
bit and the raw offset it gets on the unquoted path today — the region is still
tokenized byte by byte and only the **boundary** decision moves
(LESSONS: "`pos` counts raw bytes, `cur`/`mask` count token bytes"), so the
substitute layer's mask-driven body scanner sees exactly what it saw before.

**Two layers, one rule, both halves landed.** The tokenizer's quoted path
and `scan::advance` already make a region a unit
(LESSONS: "A quoted region is a unit for *every* byte scanner, not just the
tokenizer"). Task #777 closed the unquoted gap on both layers: the byte
scanner's `advance_dollar` consumes an unquoted `${ … }` whole via
`region_scan::scan_brace_at` (an unbalanced region falls back byte-at-a-time,
as before), and the tokenizer defers the `|` and `<(`/`>(` arms to the
`brace_depth` counter (task #707). The predicates still differ — a plain
`{`/`(` counts as nesting in `region_scan`, not in `brace_depth` — so the
fallback asymmetry stays. The `&`, bare `<`/`>`, and `(` arms need no guard:
inside a region the word is already started and never a reserved word, so
each answers as a word byte. A fix in one layer still leaves the other
blind, in both directions.

The unterminated region is a measured divergence, not a new error class: bash bails
at rc 2 (`unexpected EOF while looking for matching '}'`), fdshell keeps the region
whole and prints it verbatim at rc 0 — and the verbatim text is expansion output,
so its unquoted space field-splits like any unquoted expansion
(`printf "[%s]" ${v#a b` → `[${v#a][b]`).

Pins: `safe/fdshell/src/parse/token/tests.rs` — one row per clause (the space,
the `)` inside and outside the region, the nested level, the one-level close, the
plain-brace control, the mask/span invariant, the `#` word start, and the quoted
and `$( … )` controls); `safe/fdshell/tests/pattern.rs`,
`safe/fdshell/tests/unset_expand.rs` and `safe/fdshell/tests/substring.rs` carry
the end-to-end parity rows and the unterminated-region divergence.

## A pass that reads an escape must run before the surface that folds it

Task #289's `${name/pat/rep}` replacement carries bash's `&` rule: every
unquoted `&` byte of the replacement is the matched text, and bash checks the
**expanded** STRING for it (`patsub_replacement`), so a `&` that arrived
through an unquoted variable counts too. The word pipeline folds `\&` to `&`
(LESSONS: "POSIX #4.1 escapes: the pair must be skipped by every byte-level
scanner, and folded at every word surface") **before** the arm sees the text,
and the mask the expansion derives carries no `QuotedStart`
(`safe/fdshell/src/mask.rs`) — a rule that reads escape information therefore
has to run on a surface that has not folded it yet, or it degrades to the bare
rule. Task #289 shipped the bare rule (`\&` / `'&'` were accepted divergences);
task #745 honours both halves by carrying the quote truth into the
replacement's output mask: the fold's protection bit
(`safe/fdshell/src/substitute/arg/escape.rs`) survives into it, and the
**effective** mask — the region-start rule applied to the raw mask at the side's
entry (`safe/fdshell/src/substitute/param_op/subst/scan.rs::effective`) —
separates an enclosing `"${…}"` region, which reads unquoted, from an inner
`'&'` region, which protects;
`safe/fdshell/src/substitute/param_op/subst/replace.rs`'s splice gates every
`&` on its own bit.

The enclosed `"${ … }"` reader reaches the same rule only if the tokenizer
keeps the body's inner regions: `safe/fdshell/src/region_scan/brace.rs`'s
`scan_brace_spans` reports every closed inner quote pair's stripped-body
range, and `safe/fdshell/src/parse/token/mask.rs`'s segment pusher mints a
`QuotedStart` for each pair and a `QuotedResume` (`safe/fdshell/src/mask.rs`)
for the first byte after it — quoted on the word surface, but the region it
belongs to opened before the braces, so `safe/fdshell/src/substitute/brace/scan/span.rs`'s
`Quoter` reads it (and the `Quoted` bytes that follow) unquoted. Task #796
is the residual this closes: `"${v/a/X'&'Y}"` → `X&Ybc` while the trailing
`&` in `"${v/a/X'&'&}"` still splices (bash `X&abc`).

The `$'…'` pair is the same shape one layer down: a `$` followed by a
plain byte is not the ANSI-C trigger, so the interval alone cannot carry
the decode. Task #878 records the ANSI-C fact in
`safe/fdshell/src/region_scan/brace/core.rs`'s `scan_core` (a closed
`$'…'` pair also lands in the ANSI-C intervals) and decodes those
ranges at push time in `safe/fdshell/src/parse/token/mask/body/segments.rs`'s
`push_masked_body`, through `safe/fdshell/src/parse/token/ansi_c.rs`'s
`push_ansi_interval`, dropping the leading `$`: `"${v/a/X$'&'Y}"` →
`X&Ybc` (and `"${v/a/$'\101'}"` → `Abc`) where the body scan alone had
left `$&`. Decoding happens where the unenclosed path already decodes, so
the escape table is written once; the pure terminator scanner keeps its
quote-stripped body contract, and spans after a decoded interval are
rebased through its length change.

The same layering decides the two sides of the body, which are deliberately
not the same word: the **separator** scan reads the raw mask through
`safe/fdshell/src/substitute/brace/scan/span.rs`'s `Quoter` (machinery sees
inside the braces, so a fully quoted `"${v/a/X}"` still finds its separator),
while the **pattern** bytes keep the byte-level rule where an enclosing quote
makes a metacharacter literal (LESSONS: "The pattern's quote mask is the
word's mask slice"). One rule per layer, both cited in the module doc of
`safe/fdshell/src/substitute/param_op/subst/scan.rs`, so the asymmetry cannot
be read as an oversight.

Pins: `safe/fdshell/tests/pattern_subst.rs::the_ampersand_is_the_matched_text`
(bare `&`, `&` from a variable, the whole expansion quoted — all at bash's
value) and `::a_quoted_or_escaped_ampersand_is_literal` (`\&`, `'&'`, `"&"`,
the quoted `$r`, the global spelling, the enclosed escape — all at bash's
value) and `::an_enclosed_inner_quote_pair_inhibits_its_ampersand` (the three
enclosed shapes, the trailing-byte and escaped-inner-quote probes); `::the_anchored_forms_replace_at_the_anchor` carries the anchored
`/#pat/rep` / `/%pat/rep` rows at bash's value, `::pinned_as_measured` keeps the
nameless `${/a/b}` and the quoted pattern metacharacter. The helper
rows: `safe/fdshell/src/substitute/param_op/subst/scan/tests.rs` (the effective
mask's two halves),
`safe/fdshell/src/substitute/param_op/subst/replace/tests.rs` (the `&` bit's
two answers),
`safe/fdshell/src/substitute/param_op/subst/body/tests.rs` (the two sides' surface
policies).

## A word-boundary rule is a mode flag on the one tokenizer, not a second scanner (task #756)

The `=~` right-hand side needs bytes the statement tokenizer splits out — `|`,
`{`, `}`, a matched `( … )` pair — so the temptation is a dedicated `[[ ]]`
lexer or a second pass that re-reads the RHS. Both duplicate the machinery that
already owns quotes, escapes, `$()`/`${}`/backtick regions, the per-byte mask and
the raw spans, and the duplication is thousands of lines of drift risk. The shape
that works is the one `parse/token/step/region.rs` set for `${ … }`: **one
tokenizer, one mode flag**. `tokenize_conditional` seeds the same `State` with
`cond: true`, `=~`'s raw span arms `rhs_word`, and the loop's unquoted-byte call
site routes through one dispatcher that picks the statement arm or the ERE-word
arm per byte. Every byte keeps the mask bit and the raw offset it gets on the
unquoted path — only the **boundary decision** moves, so the word that arrives
at the grammar is the ordinary `Item::Word(Token)` and the `case` pattern surface
behind it is unchanged.

Two rules make the mode safe. The statement surface stays bit-identical because
the flag is off there: `echo x =~ (a|b)` tokenizes exactly as it did before, and
the existing tokenizer tests pin it. And the arm is consumed by the next
**emitted** word, not by the next byte, so `[[ x =~  a ]]` (two spaces) still
delivers `a` and an empty quoted word `""` — a word the tokenizer emits with no
bytes — consumes the arm like any other.

The ERE engine beside it is a Thompson NFA plus a priority thread simulation,
and its own lesson is the **reset**: the visit-once marks are cleared at every
input position, not per match attempt. Seated once per attempt, the higher-ranked
thread's epsilon path marks the shared group-close instruction and the longer
alternative is dropped before it can run — `(a|ab)` on `ab` answers `a`. Reset
per step, a lower-ranked thread arriving one byte later still runs, and the
longest end of the winning start is the answer.

Pins: `safe/fdshell/src/parse/token/tests.rs` (the trigger's span gate, the
one-word RHS, the pair's swallowed bytes, the ending bytes, and the unchanged
statement surface), `safe/fdshell/src/regex/tests.rs` (the measured engine rows,
including `(a|ab)`, `(a)*`, `(a)(b)+` and the interval quirks),
`safe/fdshell/src/tests/bracket.rs` (the end-to-end rows through `run_one`).

## A `(` joined only by a folded pair is a metacharacter, not word data (task #871)

bash removes every `\<newline>` pair before tokenizing (LESSONS: "A `\`+newline pair is joined before tokenization"), so a `(` that reaches the word only because the pair in front of it folds away sits at a metacharacter position in bash — `echo $+\<newline>(1+2)` is rc 2 there, not the word `$+(1+2)` the kept pair printed at rc 0 in fdshell. The tokenizer therefore rejects a `(` whose word tail is an unquoted `\<newline>` pair (`parse/token/step/folded_paren.rs::folded_paren`, new `ParseError::LineContinuationParen`), while the direct glued spelling (`echo a(1)`) keeps the word-data leniency of task #750. Two folded shapes stay word data, the direct spellings' shapes: a definer (folded prefix a valid identifier, next byte `)`) and an array literal (folded prefix `<identifier>=`), the latter also read through the fold by `parse/array_literal/words/fold.rs::open_skip`. The guard is shape-only — no command-position test, since block bodies are sliced before statement parsing — and never fires inside `${ … }` or `[[ … ]]`, which keep their own `(` rules. The `[[ … ]]` exemption is not only the conditional-mode flag: the pre-parse statement tokenization (`alias_expand`/`brace_expand` before `bracket_cmd` extracts the body) tracks bare `[[`/`]]` words as `State::bracket_depth` in `parse/emit.rs`, so `if [[ … ]]` and `[[ … ]] && …` keep the conditional rule too, and the depth clears at `]]` so a folded `(` on the next command still fails. Pins: `parse/token/tests.rs::a_fold_created_paren_is_a_parse_error`, `parse/token/tests.rs::a_fold_created_definer_or_array_paren_stays_a_word_byte`, `parse/token/tests.rs::a_fold_created_paren_inside_brackets_stays_a_word_byte`, `parse/token/tests.rs::a_fold_created_paren_inside_a_braced_region_stays_a_word_byte`, `parse/array_literal/words/tests.rs::a_folded_pair_between_the_sign_and_the_paren_opens_the_region`, `tests/backslash.rs::a_fold_created_paren_is_a_parse_error`, `tests/backslash.rs::folded_word_data_shapes_run_as_the_direct_spellings` and `tests/backslash.rs::a_fold_created_paren_inside_brackets_is_word_data`.

## An assignment word is a name, not a `=` in the word (task #905)

`parse/envassign.rs::is_env_assign` is only a shape test (non-empty lhs, no
`%`, no `\`); name **validity** lives in `assign_of` via
`parse/envassign/value.rs::valid_name` — `[A-Za-z_][A-Za-z0-9_]*` plus an
optional trailing `+` or `[...]` subscript. `${u=hello}` splits at its `=`
into the lhs `${u`, which is no name, so the word stays a command word:
`command_word` expands it, the `:=` arm assigns `u`, and `hello` is looked
up. The shape test must stay loose, because the array opener
(`parse/array_literal/words.rs::opens`) validates names on its own door
(R8); strictness in the shared shape test breaks `declare -a 1abc=(1 2)`.
`has_command_word` judges by `assign_of`, so a statement of only
invalid-name words still has a command word. Pins:
`parse/envassign/tests.rs::only_a_valid_name_makes_an_assignment_word`,
`tests/colon.rs::a_lone_braced_assign_as_word_zero_assigns_then_looks_up_the_value`.
