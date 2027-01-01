# Blocks and compound commands

## An unclosed block is a statement-layer report, so it must name the construct
`ensure!(closed, CmdError::Parse)` printed the bare `parse error` with a Rust
source frame and nothing a user can act on
(`╰╴at safe/fdshell/src/script.rs:51:17` for `{ echo a`,
`if true; then echo a`, `f() {` alike — task #277, STYLE §4.7). The layer that
detects the missing closer owns the message: `script/unclosed.rs` builds
`ParseError::MissingBlockCloser { opener, closer }`
(`'if' is missing its closing 'fi'`, `'f()' is missing its closing '}'`) and
attaches the `ParsePosition` caret under the opener, the mechanism
`report_unbalanced_quote` uses. The opener word is the run's first word up to
whitespace or `;`, with the `time [-p]` prefix run skipped through the shared
`keywords::time_prefix_len` (`time while true` is named `while`,
LESSONS "A statement-prefix keyword must be transparent in *every* first-word scorer").
The closer is a static `CStr` (`c"fi"`, `c"done"`, `c"esac"`, `c"}"`)
converted with `ShortCStr::from`, so only the opener — user bytes — needs the
`from_vec` NUL-impossible → `ParseError::Never` arm (STYLE §4.17, the shape of
`parse/heredoc::unterminated`); splitting `report` from `parse_error` is what
lets the unit test assert the variant, not just its context.
**The exit code does not move:** a parse error is the shell-wide rc 1 (the
rc-1-vs-2 family), and naming the construct does not make it bash's rc 2.
Pins: `script/tests.rs`,
`tests/cond_blocks.rs::unclosed_block_names_the_closer_it_wants`.

## A cond-list run returns loop control — every consumer must bind it
`run_cond_list` and `run_script` return `Result<Option<LoopControl>, _>`, and
a bare `?` propagates only the error: the `Some(Break(_))`/`Some(Continue(_))`
is dropped on the floor. That is how a `break` written in a `while` condition
became an infinite loop (task #205): the loop body sites consumed the control,
while the three **condition** sites — `loop_.rs`'s condition and
`if_exec.rs`'s `if` and `elif` conditions — ran it with `?` and re-tested.
Rule: bind the `Option`. At a **loop** level map it with
`loop_control::at_level` (`Break(1)`→stop this loop, `Continue(1)`→its next
iteration, `n`→hand `n-1` outward, `Return`/`Exit`→unchanged) and treat a
condition exactly like the body — the condition runs inside the loop's own
level (`in_loop`), so consuming it there is what makes `break 2` in a nested
condition exit both loops; an early exit must return through the loop body's
`Ok(..)`, never past the `in_loop` restore (the unit pins assert `loop_depth`
is restored). At a **transparent** level (`if`, `{ …; }`, `case`, a
function-call frame, `time`) propagate the control whole and consume nothing:
clamping already happened at the call site (see
"Clamp a `break`/`continue` count at the call site"), so any level that
consumes a count it does not own loses one loop. Conditions run inside the
errexit gate (`cond/errexit.rs::gated` wraps them whole since task #491), so
`Exit` never comes out of one and the `AtLevel::Outer(Exit)` arm is defensive
— it is exercised through the body path (`set -e; while true; do false;
done`), so it is not an accepted-equivalent-mutant source. A `continue` in a
condition advances the loop to its next condition test, which is an infinite
loop in bash too (`while continue; do …; done`): never pinned, and every
integration pin of a loop condition runs under a bounded child
(`tests/loops.rs::run_bounded`, 5 s, strictly under nextest's 10 s
`slow-timeout`) so a regression panics with the script in its message instead
of hanging the suite.

## A keyword that opens with `((` must be recognized on raw bytes, and the boundary scan must honour paren depth
The `((expr))` arithmetic command cannot be a token-level keyword: the
tokenizer splits `)` into a separator token and `|` into a pipe token, so
`((1+2))` reaches dispatch as the word `((1+2` and `((x|y))` as a two-stage
pipeline — no token rule can recover the expression. It must be detected in
`parse::inner_parse` on the *trimmed raw statement bytes* before
`tokenize_statement` (a leading `((` + trailing `))` ⇒ the keyword; a leading
`((` without a close ⇒ a clean parse error). The second half of the trap is
the cond-list splitter (`cond::next_boundary`), which cut on `&&`/`||`
*before* any parse and ignored paren depth, so `((a||b))` was sliced into
`((a` and `b))`. The `ScanState` already tracked `$( … )` depth; extending
`advance` to consume a top-level `((` pair (raising the same `paren_depth`)
and gating `next_boundary` on `paren_depth == 0` fixes the keyword **and** two
pre-existing breakages (`$((a||b))` and `$(cmd && cmd)` both failed to parse).
The same depth counter is what `scan::heredoc::operator_delims` already gates
on, so `<<` inside `((1<<2))` is no longer misread as a here-doc operator. A
single bare `(` still opens no depth, so ordinary word/paren splitting
(`echo (a) && echo b`) is unchanged.

`[[ … ]]` (task #457) is the same keyword at a third granularity, and it
**reuses the one counter instead of adding a field**: a bare `[[` raises
`paren_depth` and a `]]` above zero lowers it (`scan/advance/bracket.rs`), so
the body is opaque to the segment, cond and heredoc scans for free and
`[[ ( a ) == a ]]`, `[[ $(f) == x ]]` balance through the nested arms. The
opener and the closer are gated as **words**, not byte pairs — `[[a]]` is the
command word bash cannot find either, and `[[ a]]` is bash's syntax error — so
`detect` reads `[[` + whitespace and `whitespace` + `]]`. What the shared
counter costs is the one shape it cannot tell apart: a `]]` written *inside*
another open region lowers that region's depth (saturating, so no underflow).
Its own grammar then owns `&&`/`||`/`!`/`( )` and reads its primaries from the
`test` registry, while `==`/`!=`/`=` are intercepted before the lookup and
matched with the `case` pattern surface — LESSONS: "Word patterns have no
`FNM_PERIOD` rule" — so a pattern operand is `substitute::pattern::word`, not
an argument word. The six integer comparisons are intercepted the same way
(task #757): the registry row keeps `[`/`test`'s strict decimal reading, which
bash's `[` agrees with, and `[[ ]]` answers them with the workspace's arithmetic
evaluator run on each **already-expanded** operand
(`bracket/eval/intcmp.rs`), so `[[ 0x3 -eq 3 ]]` holds, `[[ x -eq y ]]` is
`0 -eq 0` and `[[ x++ -eq 0 ]]` writes back. Evaluating the intercepted row in
place is the cheap shape: the registry's `BinaryMechanism` carries `&ShellState`,
not the `ForkCell` the evaluator needs, so a second row family would have forced
a signature change through all fifteen adapters.

A pipeline behind either closer is the same raw-byte shape (task #823):
`[[ a ]] | cat` and `((0)) | cat` run as pipelines whose first stage is the
keyword command. The `detect` arms no longer demand the closer be the
statement's tail; one `ScanState::advance` walk (`parse/keyword_close.rs`)
finds the first index where `paren_depth` returns to 0 — just past `]]` (a
unit) but after only the first `)` of `))`, so `((`'s arm checks the second
`)` there, as the `for ((…))` region does — and each arm validates its own
closer pair and word boundary there. The tail is then classified on raw
bytes: whitespace-only is the plain command, whitespace then a bare `|`
(never `||`, never `|&`, which is no pipe token for fdshell generally) is a
pipeline-first outcome, and anything else stays the malformed report.
`parse/keyword_pipeline.rs` rebases the tail past the pipe, tokenizes and
parses it as an ordinary pipeline, and prepends the keyword stage as a
`BlockStage`, so the run layer needs no change: `PIPESTATUS`, `$?`, the
non-last-stage `set -e` exemption and child-side death of side effects
(`((x++)) | cat` leaves `x` unchanged) all fall out. Pins:
`parse/keyword_close/tests.rs`, `parse/tests.rs::bracket_command_pipe_is_a_pipeline_first_stage`
and its `arith` twins, `tests/pipestatus.rs::keyword_command_first_stage_reports_its_status`.

## The arithmetic `for` is a second raw-byte keyword: the token layer cannot see `(( … ))`, and its clause split is the byte scan's

`for ((i=0;i<3;i++))` reaches `dispatch_keyword` as the words `for`, `((i=0`,
`;`, `i<3`, `;`, `i++`, `)`, `)`, `;`, `do` — the tokenizer splits every `)`
into a separator token and reads a `|` as a pipe, so no token rule recovers
the three clauses (the same reason the entry above gives for `((expr))`).
`parse/for_block/arith/region.rs` therefore measures the region on the
statement's raw bytes with `ScanState::advance`, the existing opaque-region
rule: consume the `((` pair, walk until the depth returns, require the byte
there to be the pair's second `)`. The clause cut reuses `scan::boundary`'s
separator predicate plus the `;`-byte test, because the separator is a `;`
**or** a newline and bash cuts clauses on `;` only: `for ((i=0;\ni<2;\ni++))`
is the loop, `for ((i=0\ni<2\ni++))` is its
`syntax error: arithmetic expression required`. Exactly three clauses, each
optional (empty cond = true, empty init/step = no-op), and the shapes bash
rejects (`((i=0))`, `((i=0;))`, `((i=0;i<2;i++;))`) stay parse errors — a
region that runs forever is the hang this shape invites.

The `do … done` tail **is** token-level, and the two layers join by byte
offset: take the tokens starting at or past the region's end, drop the **gap**
— at most one real `;` byte, then any run of newline tokens — and require
`keyword_word(…, b"do")` (task #400: bash gives this tail one
`simple_list_terminator` slot and absorbs newlines **behind** it, so
`)) ;\ndo`, `))\n\ndo`, `)) ;\n\ndo` and the gap's two `{ …; }` twins run —
measured, rc 0). The raw byte is the whole rule (as on the clause cut): the
tokenizer folds a `;` byte and a newline into one `;` token, so without the
byte test a `;` run and a newline run collapse and bash's rejections are lost
— `; ;`, `;;`, a `;` **behind** a newline, and the `&` that
`is_list_terminator` counts stay parse errors (bash rc 2, measured). The rule
is this tail's own — the word-form `for`, `while` and `if` are looser than
bash at the same spot — and the same gap stands in front of the `{` of task
#394's group body, which is the rule decided once, as #394 asked. Task
**#559** made the word-form `for` measure this same rule at the same spot (its
list gate reads the run from the slice's end), so the byte test and both run
directions now have one owner, `parse/semi/gap.rs`, with the byte as data. Pin
both sides:
`parse/for_block/tests.rs::a_run_of_terminators_before_the_body_keyword_is_accepted`,
`parse/for_block/tests.rs::a_gap_that_breaks_the_run_stays_a_parse_error`,
`safe/fdshell/tests/loops.rs::c_style_for_a_terminator_run_before_the_body_matches_bash`.
Swapping the gap walk's two byte constants (the `;` slot and the newline run)
looks like an equivalent mutation and is not — it loses `))\n\ndo` and the
pins above kill it, as they kill a dropped byte test (which folds `;` and
newline into one set and accepts `; ;`, `;;`, newline-then-`;`). Two offset
details are load-bearing. (1) The region end is the byte after **both**
closing parens, not after the first: the tokenizer emits a `;` token *for the
closing-paren byte*, so ending after the first paren would leave `)) ; do`
with two leading `;` tokens (and reject bash's accepted spelling), while
ending after both excludes the paren token by its start offset and makes
`))do` (glued), `)) do`, `)) ; do` and `))`+newline all one rule. `)) ;; do`
and `)) ; ; do` keep two `;` and are rejected, as bash's rc 2 pair does. (2)
The body text is built with `part_text(text, body_tokens)` on the
**statement's** `ScriptText` and statement-relative token offsets (the word
form's rule); re-tokenizing a tail slice would shift every heredoc region
offset.

The hook is in `parse/dispatch.rs`'s `is(b"for")` arm, not in `parse.rs`:
`dispatch_keyword` is the single entry both the statement path and the
pipeline-**stage** path (`parse/pipeline/stage.rs`) share, and `parse.rs` sits
at 89 LoC (STYLE 2.3 band) and never sees a stage. In the statement path the
detect runs *before* `heredoc::layout` counts the specs, so a `<<` shaped byte
inside the region (`i<(1<<2)`) claims no heredoc; the stage path counts them
first, and that predicted spec-share desync measured as **bash parity**
(`echo a | for ((i=0;i<(1<<2);i++)); do cat <<B; done` prints the body once
per iteration in both, pinned as
`c_style_for_a_stage_with_a_shift_and_a_heredoc_is_bash_parity`) — the pair of
the `(( … <<` count rule recorded above, and pinned so a future spec-cursor
change shows up.

Run side: the clauses are evaluated by `arith::eval` **in-process**, exactly
as `((expr))` does, so the loop var survives the loop in the parent and dies
with the fork in a stage. `continue` runs the step and re-tests the condition,
`break` skips the step (`AtLevel::Stop` breaks before it),
`break 2`/`return`/errexit propagate through `AtLevel::Outer` without
stepping. The status is the body's last command, and `0` when the body never
ran — task #164's rule, so a clause evaluation must never touch `last_status`
(only `arith::eval`, no `set_last_exit`).

Measured divergences (bash 5.3.9), all pinned in
`safe/fdshell/tests/loops.rs`: every parse rejection is rc 1 here against
bash's rc 2 (the repo-wide convention); a clause that is not valid arithmetic
ends the loop with rc 1 like bash's (no body printed), and the
`# c`-in-a-clause shape is **parity** — the byte scan has no comment rule
inside the region, so the region stays closed and only the step's own
arithmetic fails, `0` then rc 1, where bash prints `0` then its
`((: i++ # c: arithmetic syntax error`. The statement-level unclosed-`for`
check (`script/unclosed.rs`) fires **before** this parser for whole
statements, so `for ((i=0))` reports `'for' is missing its closing 'done'` and
`ArithForMissingCloseParen` is reachable only from a fragment (a stage, a
mid-run part, a unit call).

Task **#394** closed the `{ …; }` body: bash's `for_action` ends with a
compound list, so a group opener written behind the region is the loop's body.
One byte rule answers both sides of it (`keywords/kind/arith_for.rs`): the
recognition-table row — the text behind the `for` word is a closed region with
the opener behind it, through the one `;` the tail rule allows — answers **no
keyword**, so the brace pair nets zero in every scorer and no `done` frame is
opened; the run gate's twin — the whole run is the head and the opener stands
behind the run — is what opens the block, and `span_start` pulls the head into
the span, the `time [-p]` prefix's design, so the parse layer sees one
statement. The parse path hands the tail to
`parse/group_block::tokens_to_group`, and from there the **group's** rules
answer the body: its `;`-before-`}` terminator, its emptiness rule, its
trailing redirections, its quote gates. Inheriting them also inherits the
group layer's pinned divergences at the positions it never claimed — a pipe
behind the body (`unexpected pipe`), the loop behind a pipe
(`group is missing a closing brace`), a here-doc in the body, a trailing `&` —
bash runs all four, fdshell reports the group's own error, pinned in
`safe/fdshell/tests/loops.rs`.

Task **#518** gave that byte rule its **comment arm**: a `#` row in the gap
between region and body keyword runs the loop for bash (`a a`, rc 0, every
spelling), and the arm belongs in `keywords/kind/arith_for.rs` alone *for a
statement* — the tokenizer drops the comment row before the parse walk
(`parse/for_block/arith/tail.rs`) ever sees it, which is why the `do`-body
spellings already worked with no code. The arm is the shared `scan::boundary`
gate (`Boundary::Comment`) plus `comment_end`, which lands **on** the newline
that ends the comment, and its position is load-bearing: the one `;` slot
stays **before** the comment rows, because that order is what keeps bash's
rc-2 family rejecting — the comment-**before**-`;` row, the quoted `"#"` row,
the escaped `\#`, the `#` glued to a word, and the comment that swallows the
body's brace. The brace search `brace.rs::brace_block_behind_a_head` needed
the same arm: a brace written *inside* comment text is not the body's opener
(byte scanners are blind to comments), and the pair that differs only in
whether the comment's text carries a brace is the detector — bash runs the
definer twin `f()` + `# c {` + `{ echo a; }` + `f` as `a`. Pinned at
`keywords/kind/arith_for/tests.rs`,
`brace/tests.rs::a_comment_row_hides_a_brace_written_in_its_text`,
`parse/for_block/tests.rs::a_comment_row_in_the_gap_is_bash_parity` and
`safe/fdshell/tests/loops.rs::c_style_for_every_spelling_of_a_gap_comment_matches_bash`.
**The cond path is closed** (task **#560**, bash parity): the run gate gained
the cond arm — the run's tail after its last `&&` / `||` is the head, the same
run-tail rule `segment/group/prefix.rs` has read since **#394**, now at the
run's end — opener behind the whole run, `;` slot still **before** the comment
rows (load-bearing order above). The cond parse needs **no** comment arm of
its own: the tail walk (`parse/for_block/arith/tail.rs`) receives no token for
a comment row — the tokenizer's drop serves the cond path as it serves the
statement path — so `parse/semi/gap.rs`'s header ("Comment rows need no arm in
either direction") stays true; nothing is to be re-added there. The family is
pinned at bash's measured values in
`safe/fdshell/tests/loops.rs::c_style_for_a_gap_comment_in_a_cond_list_is_bash_parity`;
the no-comment row keeps the proof that this is the cond path (it diverged
before the comment arm existed), and the two rows that keep diverging — the
loop behind a pipe (the group layer's inherited error) and the `true ||` row
(fdshell runs the body where bash skips the operator's right side) — are
pinned there at fdshell's measured value naming bash's.

Filed, measured, do not re-open blind: **#395** the spaced step `i ++` is
**parity** on both spellings (`i ++`/`++ i`, `i --`/`-- i`), pinned by
`safe/fdshell/tests/loops.rs::c_style_for_a_spaced_step_matches_bash` and by
`safe/fdshell/tests/arith.rs::arith_spaced_increment_spellings_match_bash`;
what it measured is the **fork-boundary** rule, shared by the glued and the
spaced form and pinned by
`safe/fdshell/tests/arith.rs::arith_increment_side_effect_stays_in_the_command`.
Mechanism: the lexer joins an operand to its `++`/`--` from the token stream
(postfix) and by whitespace-skipping lookahead (prefix), so whitespace cannot
separate the pair; only the same-command observation separates a parse claim
from the fork deviation, and it shows glued and spaced agree. **#396** the
glued `for((…))` has **landed** with the boundary rule (see
LESSONS: "The metacharacter boundary is a keyword-word rule"), **#397** a
`${…}` inside a clause **landed** with the pre-expansion splice through the
word path's non-split substitution entry (the scanner is the shared
`region_scan/brace.rs`), and the redirect-after-the-closer family **#298**,
since closed by `parse/block_tail.rs`.

## Task #273 completes the arm-granularity rule for `for`/`case`, and the closer search must know the block's word list

The two word-list blocks task #238 left out are not a mechanical copy. (1) The
truncation cannot be measured in bytes: the builders receive the
**reconstructed** text (`cond/part.rs::reconstruct` = the part's bytes + `\n`
+ its bodies), so a body's tokens sit in a text that has no marker for the
split point — "the last token ending inside the block's own text" is undefined
there, and a `for` whose bodies are appended has `done` *before* them, not at
its end. The only measure that identifies the closer in that text is the depth
walk of `closing_keyword_index`, so `semi::up_to_closing` is now the shared
truncation of all four builders (`if`/`while` keep it plain, `for` and `case`
pass a list rule). (2) The walk must read a
**word list the way bash reads it**: in `Place::Pattern` a `case` pattern and
a `for` word are word data, so `case x in done) cat <<T;; esac` + body + `T`
and `case x in fi) …` are bash parity (rc 0) while plain `scores` closed the
block at the pattern word; `List::Case` scores only `esac`, and only when no
pattern `)` follows it (`case x in esac` is a complete block,
`case x in esac) …` is a clause), `List::Words` scores nothing (a `for` list
is closed by `do`, a non-closer). `case`'s own leniency stays: a last clause
body that is not `;;`-terminated puts its `esac` in argument position, where
no closer scores (bash rejects it,
`parse::tests::case_last_clause_no_semi_semi` pins the accept), so
`case_block::up_to_esac` falls back to the whole list and requires its last
token to be `esac` — the master invariant. (3) A closer-shaped word is word
data for **every** consumer of the clause region:
`case_block::literal_indices` (bash applies no brace expansion to a `case`
word list, `brace_expand/protect.rs`) now walks with `List::Case` too, so
`case '{a,b}' in {a,b}) cat <<T;; esac` matches and prints `hit` (the pattern
of a body-carrying clause used to be brace-expanded out of the match).
Consequences measured against bash 5.3.9, all pinned in
`tests/heredoc.rs`/`tests/cond_blocks.rs`: multi-arm `case` bodies run in arm
order, a `for` body's two here-docs run per iteration (`for x in a b` prints
the second body twice, like bash), the body's `&&`/`||` is the block's own
cond list for `for`/`case` exactly as for `if`/`while` (the #234 rule, #273's
parity rows), blocks nested in a body close in order, body keywords
(`done`/`esac`/`;;`) stay body text, and quoted/`-` delimiters and
pipeline/`&&`/`||` tails behave. Five divergences were measured-and-pinned,
not "fixed"; task **#311** has since fixed the first and the last (its rule
sits at the other granularity — the entry above), the **terminator-line** half
is closed, and the other two stay: a `<<'Q'` delimiter whose body line carries
an unbalanced `'` reported `unmatched quote` (rc 1, bash prints the body) —
the **body-line** half of #266's opacity class, flipped to bash parity by #311
and re-pinned as
`tests/heredoc.rs::single_line_block_body_heredoc_of_a_quoted_delimiter_and_unbalanced_body_is_verbatim`;
the **terminator-line** half is closed at bash parity too (task **#266**:
`cat <<'a <<b'` + body + `a <<b` and `cat <<a\"b` + body + `a"b` each print
the body, rc 0 = bash), pinned by
`tests/heredoc.rs::a_terminator_line_with_a_chevron_is_data` and
`tests/heredoc.rs::a_terminator_line_with_an_unbalanced_quote_is_data`; the
mechanism and the whole pin family are the entry
LESSONS: "A delimiter word is a word: quote removal strips every quote byte";
`case x in x) cat <<T; done;; esac` reports `case: missing 'esac'` (rc 1)
where bash reports a syntax error (rc 2), the rc-1-vs-2 family; and a
closer-shaped word that must **match** (`for x in done; do echo "$x"; done`,
`case done in done) echo p;; esac`) ended the block *span* at the word-list
word, rc 1, where bash ran both — the byte-level scans (`segment/`, `scan/`)
did not know the list rule then; tasks **#306**/#309/#310 closed it at both
granularities (the seed is the entry below); and a
**brace word written in an arm body** is brace-expanded (` a b` where bash
prints `{a,b}`), because in append mode the arm's text is rebuilt from the
regions its own operators claim, so the body bytes travel *inside* that text
and the pre-parse `brace_expand::expand` pass rewrites them:
`for x in a; do cat <<T; done` + `{a,b}` + `T`, the `case` clause twin and the
`if`/`elif`/`else`/`while` arm sites — the four safe-arm sites printed ` a b`
(the shape #238 built) and `for`/`case` joined them on #273. Task **#311**
fixed the family (body bytes stay out of the pre-parse text passes at both
granularities) and re-pinned the rows at bash parity:
`tests/heredoc.rs::single_line_block_body_heredoc_of_a_brace_word_body_is_verbatim`.
The top-level statement path keeps the regions out of the line it
brace-rewrites, which is why `tests/brace_expand.rs::heredoc_body_is_verbatim`
prints `{a,b}`, and the body's `$`-expansion neighbours (`$X`, `$( … )`, a
literal `a,b`) stay in bash parity at the very same arm sites: bash's body
expansion is `$`-expansion only, never brace expansion. Rule: a closer search
is only correct together with the list kind of the block it walks, and every
scan that ends a block's text — token-level **and** byte-level — has to carry
the same rule; a rule fixed at one granularity, as #238 learned of its
append/extension predicate, is a divergence at the other. And the rule has a
**seed** half: the byte-level scan's `for` seed
(`segment/block/length.rs::list_seed`, `Place::Words`) must be the seed of
*every* walk that ends a `for` block — the token walk carried the list rule as
a `scores_at` arm with **no** seed, so the first word behind the opener, the
grammar's *name* (POSIX #2.9.1), stayed syntax and `for done in a; do …`
closed the block at a closer-shaped name (task **#522**: the walk starts in
the seed; pins
`parse/semi/closing/tests.rs::a_closer_shaped_name_of_a_for_block_is_walked_as_the_name`,
`parse/for_block/tests.rs::a_closer_shaped_name_of_a_for_clause_is_the_name`,
`tests/loops.rs::for_clause_without_in_iterates_the_positional_parameters`).

## A keyword that doubles as a builtin needs the *same* disambiguation at every byte-scanning layer, and the rule must key on what the scanner can actually see
`wait` is both the event-case block keyword and (POSIX #6.7) the `wait [pid…]`
builtin. The disambiguation must agree at all three layers that see `wait`
bytes, or the REPL (which reuses the byte scanners for completeness) diverges
from the parser: `segment.rs` (block vs statement segment),
`comment/depth_delta.rs` (block depth while hunting for `done` — it only sees
its own run, so `line`+`base` are threaded in to look across run ends), and
the token parser (`parse/wait_block::is_block`, which gets the `text` to
detect the newline and honors the quoted flag). The rule: a `wait` opens a
block iff the next word — skipping whitespace (incl. newlines) and whole-line
comments — is **on a subsequent line**, or is a **same-line** pattern keyword
(`readable`/`writable`/`finished`/`after`); a same-line pid/`$!`/name, a `;`
(statement separator), a quoted word, or EOF is the builtin. Two tempting
rules fail: a *pattern-keyword-only* rule misclassifies `wait\ndone` /
`wait\n sleeping` (existing block tests) as the builtin and `wait $!` as a
block (the byte scanner sees the literal `$!`, not the expanded pid — a pid
test fails for the same reason); a *not-a-pid* rule misclassifies
`wait; echo hi` as a block (the `;` is a statement separator, not a block
arm). The newline is the reliable signal that the arms are coming.

## Recognize the `{ …; }` group at the byte level, and skip a nested group whole
`segment/group/word.rs` holds one boundary rule (`is_opener_boundary`) used by
the word predicate `opens(word, line, word_end)` (the `keyword_delta` `+1`)
and by the byte predicate `opens_at(line, i)` (the scanner, `cond/boundary`).
A word predicate alone is not enough for the scanner: the first version passed
a hard-coded `b"{"` word to `opens`, so the byte at `i` was never checked and
`local v=1; g` started a "group" at `g`
(`function_call::tests::nested_calls_restore_the_inner_frame` failed with a
parse error). `opens_at` checks the byte; `ScanState::at_word_start()` is the
shared four-guard
(`!in_quote && !in_backtick && paren_depth == 0 && !word_active`) the scanner,
`statement_end`, and `cond/boundary` all need.

The group's span is the **statement** it opens (`group_block` →
`statement_end`), so `} > out`, `} && echo b`, `} | cat` stay inside the group
and the parse layer decides the trailing operators. `statement_end` must treat
a **second group in the same statement as opaque** (`skip_group` jumps past
its closing brace): with the plain `;`-based scan,
`{ echo a; } && { echo b; }` spanned only up to the first `;` after the
closing brace, cutting the second group, and the cond split reported
`group is missing a closing brace` for `{ echo b`. The `cond/boundary`
group-depth counter (`&&`/`||` only split at `group_depth == 0`) relies on
every group in the statement being a whole span — and the `group_at_run` +
`skip_group` design **enforces** that span: a cond-part group is skipped whole
inside the run, so its inner `;` is never a top-level separator and the
counter sees balanced open/close pairs.

A group is the current shell, not a subshell, so `exec >file` inside the body
is **permanent** (bash agrees): `Scope::restore` undoes the group's own
trailing redirections at the group end, and must not be "fixed" to undo
`exec`. Pinned by `tests/group.rs::exec_in_a_group_is_persistent` (stdout
empty, the file holds `after`). The same fact makes the group's assignment
persist (`group_body_runs_in_the_current_shell`), which is the fork-free
proof.

A statement **prefix** written in the run before the brace is transparent to
these run tests: a `time [-p]` prefix, and since task #394 an arithmetic-`for`
head (`for ((…))`) — neither is a word of its own, so the brace behind it is
the same group and `span_start` pulls the prefix into the span for the parser
that owns it; behind a `&&` / `||` each is the cond part's group
(`trails_cond_op`, `trails_cond_head`). The group's rules then own the body
whole — its terminator, its emptiness rule, its trailing redirections — and
the positions these rules never claimed (a here-doc, a trailing `&`) stay the
pinned divergences they are, which is exactly what an arithmetic-`for` brace
body reports in those shapes. The two pipeline positions closed with task #186
*for the group itself*: the parse layer asks the closer-tail walk before the
group builder, so a pipe behind `}` splits a stage and a brace behind the
tokenizer's pipe is an opener. The arithmetic-`for` body keeps its divergence
there, because its own builder parses the group and the group tail's refusal
of a pipe answers on its behalf (bash runs those lines, rc 0).

The two predicates do **not** share the end-of-input boundary (task #402): the
byte form counts it — a lone `{`, an `x && {` and the arithmetic-`for`'s
`)) {` written last are openers in bash, and the definer family already rows
this on its side — while the word form does not, because it is reached in
argument position too, where bash keeps the brace a word (`echo {` prints
`{`). The asymmetry therefore lives on the predicate, and every byte-form
caller brings the `group_at_run` command-position rule: the segment scanner
and the cond boundary already AND it in, and `statement_end`'s tail arm must
state it explicitly, or an **argument** brace at the end of input takes the
arm and buffers where bash answers at once (`{ echo a; } && echo {`). Pins:
`segment/group/word/tests.rs`, `segment/group/tests.rs`, `cond/tests.rs`,
`keywords/kind/arith_for/tests.rs`, `repl/complete/tests.rs`,
`tests/repl.rs::a_brace_at_the_end_of_input_buffers_in_command_position`,
`tests/group.rs::a_brace_at_the_end_of_input_reports_its_missing_closer`.

## Gate the brace word by the clause rule; a definition's body brace is the carve-out

A `{`/`}` is a keyword like every other, so
`keywords/position/score.rs::scores` gates it by **place** and no longer
short-circuits on `opens || closes` (task #189, POSIX #1.2): an opener scores
in command position, a closer in command position or at a `case` pattern list.
A literal brace written as an argument inside a block body is therefore word
data — `if true; then echo { x; fi` prints `{ x` and
`if true; then echo }; fi` prints `}`, both at rc 0 as bash does — while a
command-position brace still opens, so `if { true; }; then echo yes; fi` and
`f() { { echo nested; }; }; f` close at their own keyword.

The one carve-out is a **definition's body brace**. `function f { … }` writes
the `{` at `Place::Data` (`function` is an ordinary word to the place
machine), so the opener gate would refuse it; `definer_body_brace` claims it
by asking `segment::group::definer_at_run` — the one implementation of
"this text is a definer head" — about the brace's run read as its **tail**.
Reading the tail is load-bearing for a nested definition: the inner head is
`function g`, and a whole-run read only ever sees the outer head, whose `{` is
no definer filler. The POSIX `f() { … }` form needs no carve-out — its `()`
already ends the word in command position. Pins:
`keywords/position/tests.rs::brace_words_follow_the_clause_rule` and
`tests/group.rs::literal_brace_argument_in_a_block_body`.

The byte-level brace counter reaches the same rule (task #193). Both counters
counted every bare `{`/`}` byte with no place knowledge:
`brace/block.rs::scan_brace_block` and the cond-list walk (`cond/boundary.rs`,
`cond/boundary/gate.rs`), so `{ { echo a; } && { echo b; }; }` was a parse
error where bash prints `a b` and `f() { echo {; }; f` stayed rc 1. Both now
read **one** predicate — `segment/group/depth.rs` — built from the run rules
(`segment/group/prefix.rs`'s `group_at_run` and `definer_at_run`) and the
recognition table (`keywords/position/clause.rs`, `keywords/kind.rs`), so a
rule fixed at one granularity cannot diverge at the other. Two constraints the
gate had to keep:

* **A counted opener restarts the run.** A nested group written at the group or
  definer body start otherwise sees the enclosing `{` inside its own run, so the
  run rule answers "not a clause" and the opener never counts — the depth reaches
  0 at the inner `}` and the `&&` behind it splits the line. Restarting the run
  makes the nested group a run start, and it is also what keeps the
  closer-after-a-closer case (`{ { echo a; } }`) closing.
* **The clause row reads the whole run tail, not its last word.** `while :; do
  { …; }` counts because the walk restarts the run at every `;`, so the tail
  *is* the keyword; `echo then {` does not count, because its tail is `echo then`
  and bash rejects that line at rc 2. A last-word reading would count the
  keyword-shaped argument and lose the rejection.

A `}` adds one row the opener does not carry: a **compound command's closer**
(`fi`/`done`/`esac`/`}`/`)`, the set `parse/semi/preceded.rs` reads at the
token layer, because bash makes the separator before a closer optional. Pins:
`tests/group.rs::nested_group_at_the_body_start_keeps_the_depth`,
`tests/group.rs::literal_brace_argument_in_a_block_body` and
`tests/block_bodies.rs::the_def_site_needs_a_terminator_before_its_closing_brace`.

## A group after `&&` is a cond part: skip its span, never flush the run before it
Flushing the text before a mid-run group opener as a statement and pushing the
group as its own `Segment::Block` were both wrong. `false && { echo g; }` ran
the group (bash skips it, rc 1): the group left the cond list, so the
short-circuit could not skip it. And the flushed run's offset was the *raw*
run start, not the trimmed part's first byte, so a leading space shifted the
statement slice and cut its tail: inside `$( echo inner && { echo g; } )` the
substitution body starts with a space, the statement became `echo inner &`,
and the parse reported `unexpected character`. The fix: `group_at_run`
classifies the brace (empty run → block; run ends with `&&`/`||` → cond part;
else word data), and a cond part's group is **skipped whole inside the run**
(the same `skip_group` `statement_end` uses), so the body's `;` is never a
top-level separator, the run keeps the group's text, `cond` splits the
operator into one part per group, and `&&`/`||` short-circuit apply to the
group. Pinned by `tests/group.rs::group_part_respects_the_cond_short_circuit`
and `substitution_group_after_operator_keeps_the_run_before_it` (both fail on
the flushing version), and by
`segment/group/tests.rs::group_after_and_stays_a_cond_part_not_a_block`.

## An unclosed brace scan ends at the line length, so the group's span end needs no clamp
`scan_brace_block`'s walk runs to the end of the text when a group never
closes, so in `segment/group/block.rs::group_block` the span end of that arm
**is** `close`: the `min` it used to carry had nothing to clamp and its `+ 1`
was a `+`→`*` identity no test could see (measured green once more) — so the
operand is gone and the family with it (CATCHING_MUTANTS rule 24). The
operators left are pinned in both directions, and they are the reason the
shape is worth keeping: the closed case's `close + 1` feeding `statement_end`
is killed under `+`→`-` by
`segment/group/tests.rs::span_ends_past_the_closing_brace`,
`glued_comment_after_the_closing_brace_ends_the_statement` and
`a_multi_line_group_claims_no_bodies`, and under `+`→`*` by
`glued_comment_after_the_closing_brace_ends_the_statement`; the unclosed arm's
`open_end + 1` resume is killed by
`segment/group/tests.rs::unclosed_group_is_open` (`+`→`*` answers 8 where the
pin asserts 9). All measured on the current tree.

## A statement-prefix keyword must be transparent in *every* first-word scorer
`time [-p] <statement>` only stays one statement if each place that scores a
statement's first word sees through the prefix: the segment scanner's
block-keyword test (`keywords::keyword_delta`), the group opener's run test
(`segment::group::group_at_run`), and the group span's start (`prefix_start`).
The token list of a statement stops at the first `;`, so a prefix missed
anywhere in that set splits the block and the parse hook never sees it:
`time while x; do y; done` scanned as `Stmt "time while false"` produced
`expected 'done'`. Rule: when a new prefix form is added, enumerate the
scorers of the statement's first word and make each one strip it, then pin
each with a test.

**Sharing the scorer is not enough — the *strip* must be the same rule.**
`segment::group::prefix.rs` stripped the whole prefix run with
`time_prefix_len` for the statement case and hand-stripped one `-p` plus one
`time` for the cond-part case, so `true && time time -p { sleep 0.2; }` left
`time` at the end of the run: the cond test said "not a cond part", the `{`
became word data, and the group split at `;` ("group is missing a closing
brace"). All three spellings work in bash. Rule: one strip helper used by both
scorers (`strip_prefix` / `strip_trailing_prefix`), pinned per spelling of the
run (`&& time {`, `&& time -p {`, `&& time time -p {`).

The scorer that *consumes* the run is the third one to keep in step, and it
drifts the same way: `parse/time_block.rs` took every `time` token plus a
*single* `-p`, so `time -p time -p :` consumed `time -p time`, left `-p` as
the inner statement, and ran a command named `-p` (exit 1; bash consumes each
`time` with its own flag, exit 0). Rule: the consuming loop must accept `time`
+ its own optional `-p` as a *pair*, repeated, and pin the agreement in bytes
against the measuring helper — `parse_prefix_run_matches_time_prefix_len`
asserts the inner text is exactly the line behind `time_prefix_len(line)`, so
a run of four prefixes with two flags cannot leave a word behind in one scorer
and not the other.

The **definer** scorer drifted the same way: `keywords/function.rs::function_def_name`
read the run's first word, so behind a `time [-p]` prefix the head was `time`,
no definer span was claimed, and the body's `}` was a stray closer
(`time f() { echo x; }; f` rc 1, bash rc 0, task #861). Rule: strip the
prefix *inside* `function_def_name`/`definer_len` once (the one
implementation `brace::scan_function_block`, `brace/definer_body.rs` and
`segment/group/prefix.rs::definer_at_run` share), with `definer_len`
prefix-inclusive so `start + definer_len` lands past the definer words;
`parse/time_block.rs::inner_text` then takes the segment-minus-prefix
span for a definer too (`is_function_def` on the rest tokens). The one
place the prefix stays opaque is a pipeline stage: bash rejects
`echo a | time f() { … }` (rc 2), so `midrun::span_end` and
`segment/block/opener.rs::opens_run` refuse a *prefixed* definer behind
a `|` (the keyword arm keeps seeding its span, rc 127 — the stage
asymmetry above). Pins: `keywords/function/tests.rs::time_prefix_is_transparent_to_the_definer_gate`,
`segment/group/prefix/tests.rs::definer_runs_opens_the_body_group`,
`parse/time_block/tests.rs::function_definition_is_timed_whole`,
`tests/time.rs::function_definition_is_timed`.

## A verbatim token span cannot reach a block's closing keyword
`parse::semi::verbatim(text, tokens)` spans the first token's start to the
last token's end, which is right for commands and pipelines (and carries their
heredoc bodies). For a block it is wrong: tokenization stops at the first
separator, so `while false` is all the tokens cover and the span ends long
before `done`. A timed block's text must be the *segment* span minus the
prefix (`text.subslice` from the block keyword to the text's end). Rule: use
the token span for statement-level text, the segment span for block-level
text.

## A keyword block is opaque to the cond-list split — and `scan_block`'s end is a *run* end, not the closer's end

`&&` / `||` inside a `while`/`until`/`if` condition, a loop body, an `if`
body, a `case` arm or a `wait` arm is the block's *own* cond list: the block
executors run a condition through `run_cond_list` (inside the errexit gate
since task #491) and parse bodies inside the block. So
`cond/boundary::next_boundary` must not split a block text in half — it counts
the block's keywords (`cond/boundary/block.rs::word_delta`, the shared
`keywords::keyword_delta` scorer) and only splits at
`group_depth == 0 && block_depth == 0`, exactly the rule it already had for a
`{ …; }` group. The counter's brace rule is layered the same way: inside a
block (`block_depth > 0`) `{`/`}` score `keyword_delta`'s ±1 (the rule
`comment::depth_delta` uses to find the span, so a literal `}` argument eats
the closer there — the accepted divergence
`tests/group.rs::literal_brace_argument_in_a_block_body`), and at top level a
group opener scores 0 because the group arm applies the segment scanner's
clause-position rule (`group_at_run`), keeping `echo { && echo b` a split. A
`time [-p]` prefix needs no special case: `keyword_delta` already strips it,
so the depth fires at the keyword behind it.

1. **`comment::scan_block` returns the closing keyword's *separator*, not its
   word end.** Its runs break only at `;`/`\n`/end-of-input — spaces are not
   run boundaries — so a "jump over the block" built on it swallows everything
   written after the closer on that run: `while true; do a; done && echo b`
   jumps to the end of the line, the trailing `&&` disappears, `echo b` runs
   unconditionally, and `run_one` gets `… done && echo b` as one part (a parse
   error). A depth counter over the words `next_boundary` already walks has no
   such boundary, so the scan resumes exactly where the block ends. The
   **segment** scanner's mid-run span (`segment/block/midrun.rs`) **relies**
   on the run-end semantics: the run keeps everything the closer's run carries
   (so `done && echo y` rides inside the statement and `cond` re-splits it),
   and it resumes at the separator closing that run, not past it, so a `;`
   after the closer still ends the statement
   (LESSONS: "A keyword block after `&&` is a cond part"). 2. **The opacity
   rule must be region-aware, not gated on a heredoc-free text.** A block's
   condition bodies travel *inside* its span (`segment/block/keyword.rs`
   extends `end_pos` past them), so making that text opaque also hides the
   `&&` written in a *body* line, which must stay a split point:
   `tests/heredoc.rs::block_heredoc_cond_run_and_and_in_body_splits_part` (rc
   1 `missing 'fi'`, bash rc 2) is the alarm. A blunt gate (the block is
   opaque only when `heredoc::operator_count(line, i, line.len()) == 0`)
   leaves *every* `&&`/`||` of a heredoc-carrying block broken. The rule: the
   block counter is **always** active, and the heredoc **body regions** of the
   run are walked region by region — skipped whole in a statement's text,
   scanned for their earliest top-level `&&`/`||` in a block's text
   (`cond/boundary/body.rs`). Only regions the text actually carries take
   part: a statement's regions start past its command bytes and drop out, so
   its bodies stay fully opaque. The alarm's body-`&&` split survives
   unchanged and the block's *command* bytes stop splitting
   (`tests/cond_blocks.rs::and_in_a_block_that_carries_a_heredoc_runs_the_block`);
   a block whose heredoc has no delimiter line inside its text stays a
   parse-error divergence (rc 1, bash rc 2 —
   `tests/cond_blocks.rs::and_in_a_block_with_an_unterminated_heredoc_is_a_parse_error`).
   The *position* half: the region scan asks `keywords::position` for the
   **place** of every word of the block's text
   (`cond/boundary/block.rs::Modes`, fed from the same `word_delta` the block
   counter uses) and scans a region **only when its `<<` sits in the block's
   clause** text; a region claimed by a word of the block's **body** is the
   body's own data. The clause row keeps splitting (rc 1, bash rc 2 — the
   accepted clause family), the body row is bash parity again (rc 0, body
   printed):
   `tests/heredoc.rs::and_in_a_body_position_heredoc_region_is_body_data` and
   `a_body_position_heredoc_region_in_every_block_shape_prints_its_body`
   (`if`/`elif`/`else`, `for`/`while`/`until`, `case` arms, nested blocks,
   `{ …; }`, two operators on one line, a run entered behind a `&&`), while
   `a_clause_position_region_still_splits_the_block_text` pins the clause rows
   that did **not** move. Two facts come with it: (1) the mode is carried by
   the *innermost open block*, so a closer hands the mode back to its outer
   block, and a block closer written **inside** a body region never reaches
   the stack (the region is skipped whole) —
   `cond/boundary/body/tests.rs::a_block_closer_inside_a_body_region_never_reaches_the_stack`;
   (2) a word **ending** with `)` sets the body mode only in a block whose
   clause *ends* with an arm `)` — a `case` arm and the event-`wait` arm (task
   **#430**): the mode stack gates that one row on the kind of the block its
   frame belongs to, decided once at the push through the shared recognition
   table, while `keywords/position::after`'s `)` rule stays ungated (its glue
   and payload rows are mask-gated since task #530) because it answers
   **command position**, not the mode. So in an `if` *clause* a `)` from a
   subshell (`if (cat) && cat <<X; then`) moves nothing, the region behind it
   stays scanned, and the shape is back in the accepted rc-1-vs-bash-2 family,
   fdshell rc 1 `missing 'fi'` against bash's rc 2
   (`tests/heredoc.rs::a_word_ending_in_close_paren_in_an_if_clause_splits_the_region_again`).
   The rows of the family that still run at rc 0 against bash's rc 2 get their
   body answer one word later, from `after`'s ungated row (the `then` behind
   `a)` puts the clause keyword in command position), and that same pin names
   them as such. The `# c` row of the same family (`if :; then cat <<Q # c`)
   is **not** a region-rule row: it reproduces without any block
   (`cat <<Q # c` + body + `Q` → rc 1 on `master` where bash prints the body),
   so it split into two halves — the `missing 'fi'` half closed by #304's
   region rule, the statement-level half closed by #333's comment-terminated
   line and pinned in
   `tests/heredoc.rs::a_comment_behind_a_heredoc_line_is_the_statement_level_parity`.
   The twin case — a `&&` in a function-definition group body, where the
   definer word keeps the `{` off the run start — is closed: the group arm
   counts a definer's body opener, see "A definer word makes its body brace a
   group opener for the cond layer". 3. **A keyword scorer must ask *command
   position*, not word start.** `keywords::keyword_delta` scores
   `if`/`while`/`for`/`case`/`until` as `+1` wherever the word sits, and a
   word start is not a command position: scoring `echo if && echo b` as a
   block loses the part's `&&` and prints one argument `if && echo b`;
   `echo x > if && echo b` wrote `x && echo b` into the file named `if` and
   never ran `echo b` — data corruption. Every other layer already knows the
   rule — bash, the segment scanner, and this scan's own group arm
   (`group_at_run`: the run is empty, or it ends with `&&` / `||`, a
   `time [-p]` prefix transparent) — so the keyword arm must call it too, with
   `run_start` passed in. Gating the *top level* only leaves the in-block half
   as the gap (argument-position keywords inside a block body, comment lines
   inside a body: `# done` drops the counter and re-opens the split). The
   shared state machine (`keywords/position.rs`: `Place` + `scores` + `after`)
   and its gates are the "One clause rule, three scorers" entry; pins of the
   *split* shapes are
   `cond/boundary/block/tests.rs::keyword_shaped_argument_words_keep_the_split`
   and `in_block_words_follow_the_clause_rule`, `keywords/position/tests.rs`,
   `tests/cond_blocks.rs::keyword_words_in_argument_position_split_the_body_operators`,
   and `tests/heredoc.rs::comment_block_closer_in_a_block_body_line_is_inert`
   (the comment parity, gained through the shared rule).

**A heredoc's place inside a keyword block — clause vs body — decides whether
its body region is a cond-list split point** — the gate on the region rule
(task #304); the position half is rule 2 above.

**`block_depth` cannot answer the question, so the rule needs the clause
keywords.** `then` / `else` / `do` score `0` in
`cond/boundary/block.rs::word_delta` (they are clause keywords, not block
openers), so the depth is `1` both in `if cat <<X; then` — where the `<<` is
in the condition and the split ends where bash also rejects the text — and in
`if :; then cat <<X` — where the `<<` is in the body and bash prints the body.
The discriminator is the same clause rule `keywords/position::after` runs
(`then`/`else`/`do` and a `case` arm's `)` open a body, `elif` and `in` open a
clause), read by the cond scan as a mode (`cond/boundary/block/clause.rs`),
and the keyword set is shared with `after` through
`keywords/position/clause.rs`, pinned as one set by
`keywords/position/tests.rs::the_clause_keyword_set_is_one_set_with_after`.

**Feed the mode from the walk that already exists** — a copy per call site is
where it starts to drift. The mode stack takes the `(delta, place)` pair the
cond-boundary scan already computes at every word start, so it inherits that
walk's heredoc-region, comment and quote skips and its command-position rule.
A second walk over `line[..site]` inside `body.rs` would duplicate all of them
and would re-walk region bytes, where a body line's `fi` / `done` must stay
inert
(`tests/heredoc.rs::comment_block_closer_in_a_heredoc_body_region_is_inert`).
Its twin, region → site alignment, is the one-region-per-operator allocation
invariant: `step` zips the regions with `scan::heredoc::operator_sites` over
the **same window**, never a wider one.

**The fallback is the conservative side.** `Modes::mode_at` answers
`Mode::Clause` for a site the walk never recorded (a run whose window starts
past the opener, a synthetic unit-test text — the tripwire pin is the
`cat <<A <<B` row of
`cond/boundary/body/tests.rs::block_regions_split_on_their_earliest_operator`):
an unknown site stays scanned, so the gate can only *lose* a split relative to
the pre-gate behaviour, never invent one. Failing toward opacity is the known
parity gap, not a new divergence.

**Braces push nothing.** A `{ …; }` group is counted by `cond/boundary.rs`'s
`group_depth`, never by `block_depth`, so a group written in a block's
**clause** keeps the clause mode (`if { cat <<Q; } then` stays in the
rc-1-vs-bash-2 family) and a group in its **body** keeps the body mode
(`if :; then { cat <<Q` gains parity). A `)`-ending word is the one row the
two rules do **not** share (task **#430**): the mode stack gates it on the
kind of the block its frame belongs to — only a block whose clause *ends* with
an arm `)`, a `case` and the event-`wait` — while `after`'s `)` row stays
ungated, because it answers command position and the pinned
`keywords/position/tests.rs::glued_case_clause_close_moves_the_place_to_command`
keeps it that way.

**Parity is carried by pins, not by a table.** Every body-position shape
(keyword block, nested block, group in a body, `case` arm, loop body, `else`
arm, `&&`/`||` prefix, a statement after the closer, the `<<-` twin,
multi-operator line) prints its body at rc 0, byte-identical to bash 5.3.9:
pinned by
`tests/heredoc.rs::and_in_a_body_position_heredoc_region_is_body_data` and
`a_body_position_heredoc_region_in_every_block_shape_prints_its_body`. **Rows
that must not move** are the accepted clause family — the `<<` in a condition,
an `elif` condition, a group in a condition, two operators in a condition, a
nested block's condition — all bash **rc 2**, fdshell **rc 1**
(`tests/heredoc.rs::a_clause_position_region_still_splits_the_block_text`).
Unchanged as a pair: `f() { cat <<Q` / `z && y` / `Q` / `}` / `f` is rc 0 on
bash and fdshell alike (a definition group is no block, so no mode). The
**unbounded** `while :; do cat <<Q` / `z && y` / `Q` / `done && echo tail`
twin loops forever on bash and on fdshell alike (rc 124 under a timeout): not
pinnable in this suite, so the pinned shape is the bounded one (`break` in the
body, rc 0). Two rows of the `)` family stay **documented accepted
divergences** (rc 0 against bash's rc 2, because their body answer arrives one
word later through `after`'s still-ungated `)` row — the `then` behind `a)`):
`if (echo a); then cat <<X; then` and `if :; then echo a); cat <<X`, pinned
with the `if (cat) && cat <<X; then` row of task **#430** by
`tests/heredoc.rs::a_word_ending_in_close_paren_in_an_if_clause_splits_the_region_again`.
The comment-terminated delimiter row `if :; then cat <<Q # c` / `cat <<Q # c`
(task **#364** brought it to bash's side: both shells run at rc 0 with the
end-of-file warning) is pinned by
`tests/heredoc.rs::a_comment_terminated_line_starved_rows_reach_parity_and_deferred_rows_keep_their_owners`.

## A cond-list heredoc arm's `b == b'\n'` guard: a missing mid-run pin, then a dead-code equivalence, then a kill

`cond/boundary.rs` skips a heredoc's body with
`if b == b'\n' && let Some(resume) = heredoc::skip(line, run_start, i)`. Its
`==`→`!=` mutant moved through three states as the tree changed, and each
state has a mechanism worth keeping:

- It survived for a long time because every cond-list heredoc pin the suite
had put the `<<` at a **run start**, where the two forms agree; the mutant
differs only for a `<<` written **mid-run** whose body follows
(`cat <<X && echo b` + body + delimiter inside a cond list). Naming the shape
is the fix: the mid-run pins
`tests/cond_blocks.rs::mid_run_heredoc_keeps_the_body_inside_the_part`
(bash-measured) and
`tests/heredoc.rs::midrun_block_body_heredoc_is_region_scanned` close the gap.
- Under the old `heredoc::skip_region` the guard required
`line[run_end] == b'\n'` (`run_end` is the arm's `i`), so the mutant's
`b != b'\n'` contradicted the `Some` condition and the arm body was
unreachable for every input:
**dead code, the species of LESSONS: "Re-deriving an already-set flag is dead code with equivalent mutants"**.
Verified by hand — the mutated binary passed the new pins byte-identically.
- The region rewrite (task #234) made the arm body reachable for every
non-newline byte (`body::regions(line, run_start, i)` runs with
`line_end = i + 1`, so the mutant computes regions for a truncated line and
jumps), so the mutant is now genuinely **killed**:
`cond::boundary::body::tests::statement_regions_are_skipped_whole` and
`cond::tests::line_start_words_keep_the_closer_and_argument_gates` fail under
the hand-applied mutation while the unmutated tree is green. The
"accepted equivalent" label on it is retired.

**Rules:** before recording a mutant as equivalent, prove the branch is
reachable at all; and when a survivor is a *pin gap*, write down the shape
that would pin it — the survivor then dies with the pin, as it did to the
±1-offset site recorded here (`segment/block/keyword.rs`'s unclosed-block
resume, `+`→`*` and `+`→`-`): the segment **text** is the same in both builds,
so the cursor is the only observable half, and the pin asserts the cursor —
`segment/block/keyword/tests.rs::an_unclosed_block_resumes_one_past_the_text_end`.

## The cond-boundary region rule: its `+ 1` terms and the region `end` bound are pinned at the helper's granularity

The `+ 1` terms here were the **identity** mutations (`+`→`*`) of a window
bound, recorded as unobservable, and the region bound's `<`→`<=` was recorded
with them; all three are now killed at the helper's own granularity:

1. `line_bodies_for_line(line, anchor, nl + 1)` — the `+`→`*` mutant is
`nl * 1`,
   the identity, and the old record's argument was that no input **the program
   can produce** distinguishes it: the difference needs an unterminated quote
in
   the delimiter word (e.g. `cat <<'a b` + `a b`, where the raw window end
   decides the match — `nl` finds the raw delimiter `a b`, `nl + 1` matches
   `a b\n` and never a delimiter line), and the parse layer rejects the
unmatched
   quote before the cond layer ever sees such a text. That is a statement
about
   the **program**, and the helper is unit-tested with exactly the text the
   rejection forbids:
`cond/boundary/body/tests.rs::window_end_is_one_past_the_runs_newline`
   calls the window directly and asserts the triple — at `to == nl` the quote
   region stops at the window edge, the delimiter reads `a b`, the next line
    matches it and the run owns a region `(11, 14)` to skip; one past the
newline
    the quote swallows the newline byte, the delimiter is `a b\n`, no line
matches
    — and since task **#364** the run owns the same region there too (no match
is
    the end-of-file claim now), so the test's **window** assertion is what
    separates the two answers. Same accepted species as
   `parse/cond_bodies.rs`'s `n + 1` → `n * 1`
   (LESSONS: "A region window and the skip derived from it are one pair") —
that
   file has no `n + 1` site left, so the pair lives only here now. The `+`→`-`
   twin, a real shift of the window's end, stays **killed** (measured).
2. `scan/heredoc/line_start`'s `.map(|n| n + 1)` — `+`→`*` is again the
identity,
   answering with the newline's own index. A loaded mutation run listed it
   *caught*: that is the flakiness the entry
"A mutant caught by a flaky test is a false kill" warns about (measured
quietly twice on
   the mutated tree, the whole suite passes), so it was accepted-equivalent,
not
   killed. It is now killed by
   `scan/heredoc/opaque/tests.rs::a_window_starting_on_the_claiming_line_blinds_the_terminator_chevron`:
   the region filter in `scan/heredoc/opaque` compares this anchor with the
   window's `from`, so a window that starts exactly on the line whose operator
   claimed the region drops out of the filter under the mutant — the
terminator
   line's own `<<` is counted, and the opaque count collapses to the plain
count
   (1 vs 2 on the pinned text). The `+`→`-` twin stays killed, by
   `cond/boundary/body/tests.rs::region_window_is_the_runs_own_physical_line`:
at
   `p == 0` the mutation computes `0 - 1` in `usize` — a debug panic, and in
   release `line.get(0..usize::MAX)` is `None`, so the anchor collapses to `0`
and
    the window widens. `region_window_is_the_runs_own_physical_line` no longer
    kills the helper's literal mutants `→ 0` and `→ 1`;
    those are killed by the opaque pin above and by
`scan/heredoc/line/tests.rs::line_start_anchors_past_the_preceding_newline`,
    which also kill the `+`→`*` mutant (both fail under it). The anchor
is
    the run's **own physical line**, and widening it to the
    text start drags an earlier line's unterminated heredoc into the region
list
    (since task **#364** that heredoc arrives as an end-of-file claim — the
list
    is never emptied any more — so what the pins assert is the changed claim),
    while a window starting one byte right stops recognizing a `<<` that
    opens its line after a word break.
3. `operator_in_region`'s `while i < end` — `<`→`<=` was accepted because a
   region's `end` "is the newline that closes the region (or nothing, at the
   end of the text)". It is not: the allocation ends a region **one past** the
   delimiter line's newline (`(end + 1).min(line.len())` in
   `scan/heredoc/full`), so when the delimiter line is not the last line the
   byte the bound lands on belongs to the *following* line — and a real
   `&&` / `||` pair written there is exactly what the bound excludes. Pin the
   helper with that text:
   `cond/boundary/body/tests.rs::a_pair_written_past_the_region_end_is_not_the_regions_operator`
   answers `Skip` (the delimiter line's newline) while the mutant answers
   `Split(12, false)` on the same call (measured by hand).

**Killed** (verified on the hand-mutated tree): the pair test's successor read
`line.get(i + 1)` — `+`→`*` compares a byte with *itself*, so every *lone* `&`
(a background, a `&>` redirect) and every lone `|` (a pipe stage) becomes an
operator — and each conjunct of the scan's top-level test, where `&&`→`||`
loosens exactly one state (a double quote, a single quote, a backtick). Pins:
`cond/boundary/body/tests.rs::a_lone_ampersand_or_pipe_in_a_scanned_region_is_data`
and `an_operator_inside_a_quote_or_substitution_is_data`.
**Rule for this shape:** an operator test that reads a successor byte must be
pinned at the *lone* byte — passing on a real `&&` says nothing about a scan
that never reads the successor.

A sweep residual that outlives the new pins is usually pre-existing code, not
the new module: the sites left outside the touched files were
`cond/boundary/gate.rs` (`b == b'\n'` → `!=`, the region rule consulted at
every byte) and `scan/heredoc/ops.rs` (`while i < next` → `<=`, one `advance`
past the delimiter word) — tracked as task #431 with the probes that failed to
kill them (CATCHING_MUTANTS rule 23 covers false kills from probes leaked into
the crate root). The gate.rs site is resolved (entry:
 "A guard duplicated inside the callee is an equivalent mutant"); the ops.rs
 residual is resolved too — task #513 ends the inner walk through the range's
 own `is_empty`, so the `while i < next` site is gone (entry:
 "The `scan/heredoc/ops.rs` walker … seven families resolved").

**Rule:** a `+ 1` identity is never accepted on a program-level reachability
argument: pin the helper with the very text the program rejects
(CATCHING_MUTANTS rule 19). A "±1 offset is equivalent" claim must name the
byte the offset lands on and prove the scan treats it identically — item 3
named the wrong byte, so the bound has a kill now and the rule has no survivor
left.

Not an equivalence but dead code: the old `regions()` ended with
`.filter(|&(start, _)| start < line.len())` and a doc claim that the filter
keeps a statement's bodies fully opaque. It never dropped anything *then* —
`body_regions_full` returned `Err` before it could push a region whose start
was `line.len()` (its `pos = end + 1` reaching the text end made
`next_delimiter` fail), so that filter's `<`→`<=` mutant was unkillable by
construction, and statement opacity is the shared helper's own
`body_start >= line.len()` guard in `scan/heredoc/line.rs`. Deleting the
filter deleted the mutant (the species of
LESSONS: "Re-deriving an already-set flag is dead code with equivalent mutants").
**The dead-code verdict would now go the other way** — with the end-of-file
claim the allocation can push a tail region whose start is at or past
`line.len()` (`pos` one past the text end when the last delimiter line has no
terminating newline), so the filter would no longer be a no-op and its mutant
would be killable; the filter stays deleted, and the reversed-range tail
region is documented in `full.rs` instead.

## A region window and the skip derived from it are one pair — only on the success path

`parse/cond_bodies.rs` anchors both halves of a condition's body extraction at
`line_start_of(line, cond_start)`: the **window** `operator_delims` scans for
the line's operators (their regions are laid out contiguously after the
condition line's newline, in operator order) and the **skip** `operator_count`
computes for the operators that claimed the head of that stream. Prepending
`k` operators to the window prepends `k` regions and raises the skip by
exactly `k`, so the slice `regions[skip .. skip + ops.len()]` is identical for
every anchor: the pair-shift is invariant **on the success path**.

- **The accepted/missed mutants of the anchor** (the `n + 1` of `line_start`,
  `scan/heredoc/line.rs:128`, reached from `parse/cond_bodies.rs` through the
  shared helper; the private copy this record was written against is gone).
  `n + 1` → `n * 1` was accepted on the argument that the newline byte is
never
  part of an operator, so on a line whose head is not `<<` the anchor shift
counts
  the same operators — that argument is **retired**: the shift now also moves
the
  end-of-file claim (task **#364**), and the mutant is killed, by
  `scan/heredoc/opaque/tests.rs::a_window_starting_on_the_claiming_line_blinds_the_terminator_chevron`
  and
`scan/heredoc/line/tests.rs::line_start_anchors_past_the_preceding_newline`
  (re-derived by hand). `n + 1` → `n - 1` is still **killed**, by
  `condition_bodies_of_a_text_starting_with_a_newline` (the same equivalence
only
  for `n ≥ 1`: at `n = 0` it computes `0 - 1` in `usize` — a debug panic
(release
  wraps to `usize::MAX`), emptying the window; verified). The `line_start`
  **literal** mutants `→ 0` and `→ 1` are **not** equivalent — still killed,
but
  no longer by
  `parse/cond_bodies/tests.rs::condition_bodies_window_is_bounded_to_the_conditions_line`
  (it passes under both since #364): the killers are the two pins
  above plus the `cond/` region pins
`a_body_position_region_is_the_bodys_own_data`,
  `block_regions_split_on_their_earliest_operator`,
  `region_bytes_never_fold_into_the_callers_state` and
  `gate_end_skips_the_gated_and_list_to_its_separator`. The `b == b'\n'` →
  `b != b'\n'` mutant (the newline search now inside `line_start`'s
`rposition`,
  `scan/heredoc/line.rs:127`) is likewise **not** equivalent: killed by
  `condition_bodies_of_an_incomplete_line_stream_take_the_empty_tail`
(verified —
  the claim, not the old `found == 0` fallback, is what the pin asserts) and
  `condition_bodies_skip_the_regions_claimed_before_them`
  (`condition_bodies_skip_is_exact_when_a_tail_region_is_present` pins the
same
  `skip` with a tail region in the list, so the pair stays exact).
  `condition_bodies_claim_the_mid_line_region_of_a_multi_line_condition` pins
the
  non-trivial anchor (operator mid-line in a multi-line condition, the shape
bash
  rejects with a syntax error) and the exact region it claims
(`cat <<A; echo x` +
  `Z`, bytes 18..36).
- **The missing-delimiter path is anchor-invariant again, because it is a
claim
  like any other.** `body_regions_full` (`scan/heredoc/full.rs`) is **one
entry
  per operator**, and since task **#364** no path empties the list: the
*first*
  operator of the window's line whose delimiter line never arrived claims the
rest
  of the stream (the old `found == 0` exception is gone; only a line with no
  readable operator yields nothing). Widening the window to an
  earlier line makes *that* line's unterminated heredoc the window's first
  operator, and it now arrives with its claim, so the anchor's observable half
is
  no longer narrower than the pair rule suggests — the pair-shift invariance
holds
  on every path, and the heading's "only on the success path" is the retired
  history of the exception arm.
- **Scope an equivalence claim to the path it argues about** — a shift that is
  invisible once the regions are consumed is visible on the path that refuses
to
  consume them. A blanket "a window starting before, at, or after the newline
  counts the same operators" is exactly the over-claim this entry forbids. And
  never record a mutant as unkillable from a loaded run: measure it quietly
(no
  parallel load, the suite twice) first — a `-j4` mutation run reports the
  equivalent anchor mutant *caught*, which is load flakiness — and write down
  which tests kill the ones that are killed.

**A region is a byte range; a region whose structure line is missing carries only its own bytes.**
Allocation hands out **byte ranges**, and every consumer rebuilds a
**command line** from bytes (`cond/part.rs::reconstruct` =
`cmd + "\n" + bodies`, and `parse/part_text.rs` for an arm body). A region
`(body_start, delimiter_line_end)` stands for a complete heredoc only because
its last line *is* the delimiter line, and a region whose delimiter line never
arrived is the end-of-file one — which task **#364 accepted**: the body is the
range the claim covers, the command runs at rc 0, and the parse layer prints
its end-of-file warning. The synthesis of the missing delimiter line retired
with the rejection: `contents()` copies each region's own text verbatim, so
the rebuild is a text the parse layer can still decide for and warn from —
exactly once, per operator the parse layer decides for, on the **execution**
path only. Synthesis existed solely because a parse layer rejected the shape;
when the decision moved, the `found == 0` exception arm retired with it.

* A region's bytes are **whole lines**, except the last region's. The bodies
are
  **concatenated** into one text and a `-c` script may end mid-line, leaving
its
  last delimiter line unterminated: an unclosed region glues the next body's
first
  byte onto its delimiter line (`…\nT` + `E\n` = `TE\n`, which terminates
nothing —
  the arm then re-parses its own `<<T` bodyless). So close every region that
is
  followed by another one; leave the last region byte-exact, which is what the
  exact-bytes pins (`condition_bodies_extracted_from_block_text`) keep green.
* `found == 0` **no longer keeps a refusal**: the exception arm retired with
task
  **#364** — the first operator whose delimiter line never arrived is claimed
by
  the same tail-claim rule as the operators behind it, and the parse layer
accepts
  the claim with its warning. The
  `condition_bodies_of_an_incomplete_line_stream_take_the_empty_tail` /
  `a_heredoc_behind_an_ampersand_reports_a_missing_body` families now pin
bash's
  warn-and-run parity as measured (the second test's name is historical: it
  asserts warnings and rc 0).
* **One entry per operator** is what keeps the pair rule above alive: the
  rest-of-stream claim and the empty regions behind it are entries of their
own,
  so the window's `skip`/`take` arithmetic stays exact in
  `segment/line/flush.rs::flush_line`, `segment/block/keyword.rs` and
  `parse/cond_bodies.rs`. The tail claim's `resume` is the **text end**: the
bytes
  it claims are body data, so the scan must not resume inside them
  (`cat <<T; cat <<E` + `bodyT`/`T`/`extra` prints `extra` — it is a body, not
a
  command).
* An extension-mode span grows with the tail claim (`keyword_block`'s
  `end = end.max(e)`), so a closing keyword written in the swallowed lines
becomes
  body data: `if true; then`/`cat <<T`/`T`/`cat <<E`/`fi` never closes. bash
  consumes the same lines as body data and stops at a syntax error (rc 2),
fdshell
  at the block parser's `is missing its closing 'fi'` (rc 1) — pinned as the
  accepted divergence
  `tests/heredoc.rs::a_multi_line_block_with_a_tail_claim_past_the_closer_is_a_parse_error`.

Pins: `scan/heredoc/full/tests.rs::contents_keeps_the_regions_own_text`,
`…_closes_a_region_that_ends_mid_line`, `…_of_a_spent_stream_is_empty`,
`…_rebuild_stays_an_end_of_file_shape` (the region's-own-text property, so the
parse layer keeps the decision),
`scan/heredoc/line/tests.rs::line_bodies_of_a_partial_stream_keep_the_complete_regions`,
`tests/heredoc.rs::single_line_block_body_heredoc_of_an_incomplete_line_stream_prints_the_complete_arm`,
and the residual rows in
`a_line_whose_first_heredoc_is_unterminated_claims_the_stream`.

## A keyword block after `&&` is a cond part: the group rule applies verbatim
The segment scanner's run-start scorer (`first_word_end` + `keyword_delta` on
the run's first word) is **not a command-position scorer**.
`true && while :; do echo hi; break; done` scored the run
`true && while [ … ]` only at its first word `true`, so the block was not
recognised, the block's own `;` split the run, and `while [ 1 ]` reached
`tokens_to_loop` without its `do`/`done` (`expected 'done'` rc 1). The rule
already existed —
LESSONS "A group after `&&` is a cond part: skip its span, never flush the run before it"
— and applies verbatim to keyword blocks and `name() { … }` definitions: the
three-way classification `segment/group.rs::group_at_run` (run start → the
block path owns it; cond part mid-run →
**skip the span whole inside the run**; argument position → word data) must be
applied by the segment scanner (`segment/block/midrun.rs`, the twin of
`skip_group`), by the cond layer (`cond/boundary/block.rs::word_delta`), and
by the block executors — three layers, one rule; pin the tri-state
classification per layer.

Four edges the twin rule carries:

1. **The span end is the closer's run *separator*, not the run end.**
`comment::scan_block`'s run end swallows the `;` written after the closer
(`true && while … done; echo tail` loses `echo tail`: the whole rest of the
line joins the block statement and the tokenizer stops at the first `;`).
Resume at the byte `scan_block`'s `start` minus one — the `;`/`\n`/EOF closing
the closer's run — so the statement ends at the closer's separator and
everything between the closer and that separator (`done && echo y`) stays in
the run for `cond` to re-split (measured: `hi` `tail`; `hi` `y`).
2. **The `time [-p]` prefix must be stripped by the mid-run scorer too** (see
"A statement-prefix keyword must be transparent in *every* first-word
scorer"): `group_at_run` strips it on both sides of the run, `opener_len`
measures the keyword behind it, and the scan seed adds `time_prefix_len`. Pin
the three spellings mid-run (`&& time while`, `&& time -p while`,
`&& time time -p while`) and pin the `{` twin (`&& time { …; }`) to the group
arm, not to `midrun`.
3. **Sharing the length rule needs the boundary check.** The extracted
`opener_len` (seed of the keyword scan, shared by `keyword_block` and
`midrun::skip`) must reject glued keyword prefixes (`whileish`, `iffy`) with
the same boundary rule `keyword_delta` scores with, and answer `None` for the
group brace (`segment/group.rs` owns `{ …; }`). A measured length on a
`starts_with` prefix seeds the scan inside the word, and the scan then
swallows the rest of the run.

4. **The mid-run scorer must *call* `keyword_delta`, not parallel it.** The
span's gate is the shared run-start scorer, not the length: `opener_len`
measures a word, only the scorer says whether that word opens a block. `wait`
is the proof — `opener_len` answers `Some(4)` for the POSIX builtin too, and a
span over it swallows the whole rest of the run **harmfully**: the cond layer
re-splits `&&`/`||` only, never a `;`, so `true && wait; echo tail` printed
nothing with rc 0 and no diagnostic, and
`while :; do true && wait; echo tail; break; done` hung, because the swallowed
text held the `break` (bodies are re-scanned, so mid-run applies inside them).
Take the keyword branch only on `keyword_delta == Some(1)` (`span_end`): the
event-case `wait` (pattern keyword behind it) keeps its span, a `wait` that
opens no block stays **word data** and the run splits at its `;` as it did
before the mid-run rule. The same gate is what keeps a `name()` word with no
`{` body word data — the run-start path requires `scan_function_block` to
match, so the mid-run path requires the brace body to exist. Pins:
`segment/block/midrun/tests.rs::the_scored_gate_keeps_the_builtin_wait_word_data`,
`tests/cond_blocks.rs::builtin_wait_mid_run_stays_word_data` and
`event_case_wait_mid_run_keeps_its_block_span`,
`tests/loops.rs::mid_run_builtin_wait_keeps_the_loop_body` (bounded: a
regression must panic with the script, never hang the suite),
`tests/wait.rs::builtin_wait_after_a_cond_operator_stays_the_builtin`.

Pins: `segment/block/midrun/tests.rs` (tri-state, openers, agreement, the
scored gate, `time`, function definitions, unclosed → resume = end of input,
quotes, comment, brace words),
`segment/tests.rs::midrun_keyword_block_stays_one_statement_in_the_run`,
`tests/cond_blocks.rs::operator_adjacent_to_a_block_makes_the_block_a_cond_part`
and its siblings.

## An empty block arm body is a parser rule, not a syntax nit
bash requires a non-empty `list` after `then`, after `elif … then`, after
`else` and after `do` (`if x; then; fi`, `while x; do; done`, `for i in a; do;
done`: bash 5.3.9 rc 2, measured). An empty `do` body is not a cosmetic
defect: `while true; do; done` is an **unbounded loop** the moment the body is
empty — the condition stays true and the no-op body returns, and nothing at
run time bounds it (it hung to the 3 s measurement timeout). Grammar rules of
the form "the grammar requires a non-empty list" therefore live in the parser,
never in the executors: one helper (`parse/semi.rs::block_body` beside
`trim_semi`) is called at the five arm-body sites (`if_block.rs`, `elif.rs`,
`while_block.rs`, `for_block.rs`) with one plain `ParseError` variant per
keyword so the message names the arm to fill in. The tokenizer drops comments,
so a comment-only body is an empty range and is rejected — exactly bash's rule
(a comment is not a command). Two boundaries are load-bearing, cf.
"Redundant boundary ±1 produces equivalent mutants": the `first_end - 1` in
`tokens_to_if` is what makes the glued form `if a; then b fi` an empty `then`
body, and `while_block.rs`/`for_block.rs` must **not** gain such a `-1`
(`done_idx` is the closer's own index and `trim_semi` eats the `;`). The rule
is scoped: `case` clause bodies stay allowed empty (`case x in a) ;; esac` is
bash rc 0), and the `is_empty` filter on `IfBlock::else_body` became
unreachable once the empty `else` body is an error — a guard that can never
fire is an equivalent-mutant source, so it was deleted, not kept "defensive".
Sibling forms deliberately left open (measured, filed): `case x in a) esac`
(#300, **closed** by the entry below — bash allows that arm), missing `;`
before `done`/`fi` (#301, **closed** by the closer-rule entry beside
"One clause rule, three scorers" — bash's rule plus its compound exception),
empty function body (#302), redirect-only command (#303, **closed** by the
entry "A statement of redirections **is** a command"). Pins: `parse/tests.rs`
(`empty_then_body_is_err`, `empty_elif_body_is_err`, `empty_else_body_is_err`,
`empty_do_body_is_err`, `for_semi_before_done_reports_before_the_empty_body`,
`empty_condition_pins_the_body_message`,
`non_empty_and_case_bodies_stay_green`) and `tests/block_bodies.rs` (every
form rc 1 with its message; the two empty-`do` hang forms under the bounded
child so a regression panics, never hangs; the heredoc arm-body pins; the
bash-parity green pins).

The **condition** sibling closed the same way (task #299): bash rejects an
empty `if`/`elif`/`while`/`until` condition (rc 2) and an empty condition is
**true** at run time, so `while ; do echo x; done` ran forever. One helper
`block_condition` **beside** `block_body` is called at the three condition
sites (`semi.rs::span_verbatim` for the `if`, `elif.rs`, `while_block.rs`),
each with the keyword family's **existing** variant — `missing condition` for
`if`/`elif`, `expected condition` for the loops — so no variant was added and
the two that were unreachable became live. Two rules came out of it.
**Test the trimmed slice, never the raw one**: the raw slice between the
keywords always carries POSIX's `;`, so a raw `is_empty` never fires, and the
`&`-only slice (`if & then`, `while & do`) is raw-**non**-empty / trimmed
empty — that is the row that pins the choice (and the `&` is cut by
`trim_condition`, not by the rule).
**The minimum reachable index is the bound**: `while_block.rs` carried
`ensure!(do_idx >= 2, ExpectedCondition)`, dead code, because
`find_preceded_by` only scores a keyword preceded by a `;`/`&` and token 0 is
the block's own keyword, so 2 is the smallest reachable `do_idx` — a `>= 2`
guard can never fire and `while ; do` walked straight through it (the
"redundant boundary ±1" pattern read from the other side: a guard at the
minimum is as dead as one past it, and deleting it is the fix, not keeping it
"defensive"). The rule stays scoped: a `for` **word list** may be empty
(`for i in; do …; done` iterates zero times, bash rc 0), a `case` word is not
a condition (its own rule, task #415, is the paragraph below), and the arith
clause's empty condition is true in bash, so `for ((;;))` is untouched. Pins:
`parse/tests.rs` (`empty_if_condition_is_err`, `empty_elif_condition_is_err`,
`empty_loop_condition_is_err`, `non_empty_conditions_stay_green`),
`parse/semi/trim/tests.rs` (`block_condition_rejects_a_trimmed_empty_slice`)
and `tests/block_conditions.rs` (every form rc 1 with its message; the loop
forms under the bounded child — the empty condition is true, so the regression
is a hang; the neighbouring leniencies green).

The **`case` word** closed the same way (task #415): POSIX #2.9.1's
`case_clause` production requires a `word` between `case` and `in`, so bash
rejects every spelling whose slot trims to nothing (`case; in`, `case ; ; in`,
`case` + newline `in`, a comment-only word — all rc 2, measured) and fdshell
answers its own `case: empty word` at rc 1. The same **trimmed**-slice test as
above, with the span gate on the other side: a quoted empty pair and a quoted
`";"` are **words**, so `case "" in esac` and `case ";" in esac` stay green,
as bash leaves them at rc 0. `block_condition` is **not** called there — the
`case` word keeps the plain `trim_semi` (the `& ;` glue is statement text, and
a word slot is not a condition), so the guard is the builder's own. Pins:
`parse/case_block/tests.rs` (`the_empty_word_is_the_word_error`) and
`tests/case.rs` (`an_empty_case_word_is_a_parse_error`).

## A `case` arm is a command list: empty at `esac`, and its stray `)` is the missing `;;`

bash's `case` grammar reads an arm body as a command sequence; every rule
below comes out of that one place (measured against bash 5.3.9):

- **An arm may be empty**, closed straight at `esac` (`case x in a) esac` rc
0; so
  is an empty **last** clause). Deliberate opposite of the
`then`/`elif`/`else`/`do`
  rule of the entry above: `parse/semi.rs::block_body` is **not** called for a
  `case` arm and must not be. An empty **clause list** is not this rule's
empty body
  (task #415's guard is one slot earlier; bash accepts the newline spelling,
rejects
  a real `;`). A pattern list ended *by position* misreports
`case x in a) esac` as
  `case: missing ')'`; the fix is the flag the position was imitating
  (`ensure!(closed_paren, CaseMissingCloseParen)`, set at the `)` break): the
  tokenizer turns a newline into a `;` token, so a position test hides a shape
a
  flag test catches.
- **A depth-0 `)` in the arm region — bounded by the `;;` **window**, so the
next
  clause's own pattern parens are never in scope — is judged** by the shared
machine
  ("One clause rule, three scorers"), in this order: a predecessor word in a
  **word-list place** (`Place::Pattern` behind `in`, `Place::Words`) is the
arm's own
  pattern paren and passes; a command-position predecessor that is not an
operator
  token is the clause pattern paren of the missing `;;`
(`case x in a) b) ;; esac`
  answers `case: missing ';;' between clauses` — task #300's arm, no caret);
  **everything else at depth 0** — behind an **argument** (`a) echo hi) ;;`),
behind
  an **operator token** (`| )`, `& )`; the `;& )` row is **gone** — task
**#420** made
  the `;&` behind the arm's `)` the terminator, so the paren is past the
window and
  the verdict comes from the next clause's empty pattern list) or with
**no word before it at all**
  (`a) ) ;;`) — is a paren the command list cannot take (bash rc 2): fdshell
rc 1,
  `case arm: unexpected ')' — a command list cannot take a paren` — task
#419's arm,
  pinned by **text**, riding with a caret at the judged token's span start
(the
  mechanism `report_unbalanced_quote` uses; the layer that detects owns the
message;
  the sibling keeps no caret). The `i > 0` guard belongs to task #300's arm
only.

Five facts carry the gates. (1) The **place gate**: `opens_groups` — the arm's
own paren depth (definer `f(`, subshell `(cat`, the mid-word **array literal**
`m=(1`: every group-opening `(` byte, read through the token's **quote mask**,
so a quoted `(` is word text and an **escape pair** is one literal byte) — is
asked only in command position, where bash's grammar recognises `(` as an
operator; an argument-position word contributes no openers (the paren behind
`echo (b` is a depth-0 candidate), while `a) (echo sub) ;;` (bash rc 0, task
#316's shape) closes the group the arm opened itself. The gate is the call
site's; the counter's byte contract, its hand-written-mask tests and the
unconditional decrement stay its own. (2) The **`((` region owns two closers**
(bash's arithmetic command is `(( … ))`): `a) ((1)) ;; esac` is rc 0, each
closer consumed in order, every other token inside the region data. A `((`
word **outside** the region — the clause's stripped first pattern — seeds the
walk with the closer the production did not spend, so
`case abc in ((a*)) echo m` stays accepted while `case abc in (a*) ) echo m`
is refused. A region that never closes swallows later parens (a closer can sit
glued inside a word): pin as measured, do not chase. `((` is **not** an
`opens_groups` paren at a word's edge (`m=$((1))` is one word; counting its
parens would hold the depth above 0 and swallow the clause paren of
`a) m=$((1)); b) ;; esac`, bash rc 2, like `a) ((1)); b) ;; esac`). The old
operator-rescue of the region's second `)` died with the two-closer count. (3)
The operator-predecessor test stands for task #300's arm: a `)` behind
`;`/`|`/`&` closes that operator, never a pattern list — those rows answer
with the new variant now. (4) The span gate `keyword_word`, the same one the
keyword scorers open with, for a quoted `")"` (an escaped `\)` keeps its pair
in the word text). (5) **The neighbouring word is not enough** (a byte test on
one token sees the tokenizer, not the command — `a) g() ( : ) ;; esac` is bash
rc 0) and **the word's two edges are not enough either** (the array literal's
`(` is mid-word): the scan counts the arm's own opens and closes over every
byte and its mask. Two cheaper rules were measured and rejected: a whole-arm
`((` exemption loses `case x in a) ((1)); b) ;; esac` (bash rc 2), and
"any `)` in an arm is an error" rejects `case x in a) (echo sub) ;; esac`
(bash rc 0) — it survives only with the place gate. One shape the tokenizer
**cannot** show: a quoted backslash enters the word as a *pair* of quoted
bytes (`'\'(x)` and `"\\"(x)` are both the word `\\(x`), and skipping the pair
one byte at a time lands on the same byte as one jump of two — the kill is a
direct call on the counter with a hand-written mask (`[Quoted,
Unquoted, Unquoted]` — `MaskBit::from_quoted`): a quoted `\` consumes nothing
behind it, an unquoted escape pair consumes its second byte. Running an array
assignment was task **#422**'s word-model half and **landed** there (the
region is assembled at the token level in `parse/array_literal.rs`, the
elements live in `state/shell_arrays.rs`, the reads are
`substitute/array_fields.rs` — the arm's `m=(1)` is an assignment, nothing
dispatches the literal's `)`); the **parse** gate is this rule's.

Two layer facts. **A heredoc body is never in the region**:
`parse/token/statement/mod.rs::tokenize_statement` blanks it, so
`case x in x) cat <<T` newline `x)` newline `T` newline `esac` prints `x)`
verbatim at rc 0. **The scan layer is a separate traversal**, so a shape is
answered by the layer whose word unit holds it: the tokenizer splits `b` `)`
`esac`, so the clause walk reads the spaced spelling, while the byte run gets
`b)esac` whole and reads the closer from the word's **interior** — the
inside-word payload of `keywords/position/paren.rs`, consumed by
`comment/depth_delta/word_step.rs::word_step` beside the cond pair's, scored
at the word's own place so the place, kind and stray-closer gates keep firing,
one score per word with the word-start row winning, and the arithmetic
region's `)` still region bytes (task #396). Bash parity follows for every
glued-closer spelling, and the word-list half keeps its own rows: a
closer-shaped **pattern** stays word data (`case x in done) echo p;; esac`
matches the word `done`) and `case x in esac)esac` keeps its measured rc — the
two granularities of
LESSONS: "A word-list rule lives at **two granularities**". The lenient
brace-protection walk of `case_block/literal.rs` already accepted the shape
and stays lenient (pinned there, so the two traversals of one `case` line
cannot drift apart; its `echo ";" b)` row pins the *literal walk's* indices,
not the rc). Pins: `parse/case_clause/tests.rs` (the `esac`-closed clause's
shape, the missing-paren/empty-pattern verdicts that stayed, the `((`
production word), `parse/case_clause/stray/tests.rs` (every gate, called on a
token region directly) plus `stray/verdict/tests.rs` (the classification arms,
the place gate, the seed), `keywords/position/paren/tests.rs` and
`comment/tests.rs` (the closer payload, its gates, the one-score guard),
`parse/tests.rs::case_*`, `parse/case_block/tests.rs`,
`parse/case_block/literal/tests.rs` and `tests/case.rs` (the bash-parity
table; runnable rows byte for byte; the accepted leniencies —
`case x in a) ; esac`, the `&` closer, the closer-shaped word in an arm, the
quoted-backslash arms; the refused family is
`a_paren_the_arm_command_list_cannot_take_is_refused`, the glued closer is
`a_closer_glued_behind_a_pattern_paren_closes_the_block`). The `;&` closer and
the `;& )` rows are not here any more: the clause-terminator family finished
in task **#420** and they are pinned there
(`tests/case.rs::the_semi_and_ampersand_clause_terminators_run_the_next_clause`,
`tests/case.rs::the_glued_only_boundary_stays_as_measured`,
`parse/case_clause/terminator/tests.rs`). The subshell half of the family
**landed** in task **#316**: `( … )` is a real compound, and a `case` clause's
`)` inside one is read by the subshell closer scan's place gate (the #418
arm-level rule and #422's word-model half stay as pinned there — the arm's
`m=(1)` is an assignment, pinned in `tests/arrays.rs`). **Follow-up (task
#750) — landed, and the prescription changed:** `(` became the operator token
at a **word start** only, so a subshell's `(` inside an arm is a token whose
word is `(` — which `opens_groups`'s `b'('` arm already counts — and
`(w`/`f(`/`m=(1`/`a(1` keep their word shape by design, so `stray.rs`'s two
**byte readers** (the `((` region rule and the `opens_groups` depth counter)
stay exactly as they are. What moved is the word *behind* a word-start `(`:
its place is now command position, so a `)` written behind `echo (b)` is
judged there and the classification's command-position row bails
(`Stray::ClausePattern`), pinned in
`parse/case_clause/stray/tests.rs`.

## A definer word makes its body brace a group opener for the cond layer
`f() { echo a && echo b; }; f` split at the body's `&&` because the cond-list
group counter (`cond/boundary.rs`) judged the brace by the *run* rule alone:
`group_at_run` accepts an empty run, a run ending with `&&` / `||`, and a
`time [-p]` prefix made transparent in both — and a definer word (`f() `,
`function f `) in front of the `{` is none of those, so the brace was word
data, the depth stayed 0, and the body's operator cut the definition in half
(`function definition is missing a closing brace` rc 1). The fix is the `time`
transparency's twin (`segment/group/prefix.rs::definer_at_run`, consumed by
`cond/boundary.rs` through `segment/group/depth.rs`): a `{` is a group opener
when the run before it is exactly the definer words (`definer_len` in
`keywords/function.rs` — one implementation with `function_def_name`) plus
`(`/`)`/whitespace filler.

Three decisions the rule carries:

1. **The layers need *different* answers, so `group_at_run` stays untouched.**
   The segment layer asks "may I flush what precedes the brace as a
   statement?" — with a definer: **no** (flushing `f()` as a command means the
   definition is never claimed). The cond layer asks "is this brace's text
   opaque?" — **yes**. Folding the definer into `group_at_run`'s `Some(true)`
   answers the first question wrongly; the asymmetry is the rule, and the doc
   comments must say so.
2. **The run rule is strict: word filler never joins a definer run.**
   `f() echo { a && b; }` and `f() x( ) { … }` are bash syntax errors (rc 2);
   a loose "definer prefix" rule would turn fdshell's visible rc 1 parse
   error into *silent* acceptance (the no-`&&` twins already run rc 0). The
   `(`/`)` filler allowance is byte-permissive exactly as far as the parse
   layer goes (`function f ( ) {`, `f() ( ) {` are accepted there, LESSONS
   "Byte-level definer words must be the tokenizer's tokens"); `f ( ) {`
   (POSIX split parens) stays rejected and its operators stay visible.
3. **The definer's brace scores 0 in `block::word_delta` — count it in the
   group arm only.** Routing the definer through `block_depth` would score
   `+1` for the definer *and* `+1` for the body's `{` against a single `}`,
   the counter never returns to 0, and `f() { echo a; } && echo b` (a green
   pin) stops splitting. The `{`/`}` pair is naturally balanced in
   `group_depth`; keep its `+= 1` unclamped and the closer's
   `saturating_sub().max(0)` (LESSONS "A `max(0)` clamp on the closer does
   NOT make `+=`→`-=` on the opener equivalent").

Mutation kills (unit, `cond/tests.rs`): the counted-open / counted-open /
closer / operator row kills the opener's `+=`→`-=` (the inner `{` is counted
only after the `;` run reset, so the true depth at the body `&&` is 1, the
mutated depth 0); the word-filler row kills the filler test's `all`→`any`.
Pins: `keywords/function/tests.rs::definer_len_*`,
`segment/group/prefix/tests.rs::definer_*`, `cond/tests.rs::definer_*` and
`operators_around_a_definition_split_the_list`,
`tests/cond_blocks.rs::definer_body_operators_keep_the_definition_one_part`
and `definer_with_cond_operators_around_it_splits_the_list`,
`tests/group.rs::definer_body_keeps_the_nested_group_depth`.

## A block's closing keyword has a rule of its own: `;` before it, except after a compound command

POSIX #2.9 puts a command-list terminator in front of a block's closing
keyword and bash enforces it (rc 2), while the terminator
**after a compound command** is optional: `while :; do if :; then :; fi done`,
`if true; then { echo a; } fi`, `while false; do case x in a) echo c ;; esac
done`, `for i in a; do if :; then echo f; fi done` are bash rc 0 (5.3.9) and
every one was an rc 1 *missing closer* in fdshell. The fix's **shape** is the
lesson: one predicate, read at the scan and at the builders, that knows both
halves.

- **Scan side** (`keywords/position.rs::after`): a closer
**in command position**
  restarts command position, gated on `Place::Command` so a closer-shaped
  *argument* (`echo fi`) leaves the place alone. `after` is read by four
scorers
  ("One clause rule, three scorers"), so the block-span scan
  (`parse/semi/closing`), the cond-boundary counter (`cond/boundary/block`),
  `comment/depth_delta` and `parse/case_clause/stray` gained the mid-run and
  pipeline-stage parity **in the same commit**: a builder-side fix alone
cannot
  reach `true && while false; do if :; then echo y; fi done`, whose *span* the
  byte scans own, and a scan-side fix alone rejects every bash-accepted form
  (`for`'s `;`-only ensure already mis-rejected `… fi done` once the closer
was
  found).
- **Builder side** (`parse/semi/preceded.rs::is_closer_predecessor` +
  `ensure_before_closer`, called at the `if`/`while`/`for`/`for ((…))` and
  function-definition sites (task #424): a
  terminator (`;`, the newline token, the plain `&`) **or** a closer keyword.
  `keyword_word`'s raw-span gate keeps a quoted `"fi"` out, and the glued
  `}>f`/`esac>f` words out — bash rejects `while false; do { :; }>f done` rc 2
and
  the token test says no, so that row stays rc 1. The **group** arm reads the
same
  predicate since task #425, through its comment-extended one
  (`group_block/comment.rs::terminates_closer`) — the shared set is its base,
and
  the comment-closed line is the group's extra half (LESSONS: "A
comment-terminated
  line ends a brace group's body, and no keyword block's").
- **The clause keywords carry the same gate**, read from the transition side:
  `if`/`while`/`until` and `then`/`do`/`else`/`elif` restart command position
only
  where they are not an argument, so the `else` of
`if true; then echo a else fi`
  is `echo`'s word and the `fi` behind it stays data (bash rc 2, fdshell rc 1,
its
  own missing-closer message). The guard is `!Place::Data`, **not**
  `== Place::Command`: the `case` word list (`Pattern`) keeps the old row,
because
  the glued pair-payload rows of `after` read the place the pair set and a
list
  ends at its own `)`; narrowing the guard to `Command` breaks those pins.
`in`
  stays ungated — the closer-shaped word of a `case`/`for` list is the
word-list
  rule's, not this one's.
- **Message ownership**: the check runs **after** the condition (so
  `if ; then; fi` keeps `missing condition`) and **before** the bodies, so a
  closer glued straight behind a clause keyword reports the missing `;` and
not an
  empty body. Four forms moved message, none moved rc: `if true; then fi`,
  `if a; then b; elif c; then fi`, `if a; then b; else fi`,
`while true; do done`
  — `for`'s `expected ';' before 'done'` pin was the precedent. Every form
with a
  real `;`/newline in front of the closer keeps the empty-body/condition
message:
  a real `;` is the whole difference between the two rules.
- **The `;;` rows are *not* this rule's.** An empty *token range* is rejected
and
  a `;;` token is not empty, so `if true; then echo a ;; fi` stays rc 0 (bash
rc
  2); `tests/block_closers.rs` pins the split so it is visible.
- **A body that never runs is never parsed — the rule's own side effect.** A
block
  body is parsed only when it runs, so an unparseable nested block inside a
body
  that never runs is closed by the compound exception and its inner parse
error
  never surfaces: `while false; do for i in a do :; done done` and
  `while false; do if true; then fi done` are rc 0 here, **bash rc 2**. They
are
  exactly the false rejections this rule exists to remove, so no code fix
here;
  the pin `tests/block_closers.rs::a_never_run_body_is_never_parsed` names the
  owners of each half (the word lists, the opener/closer pairing, and the
  lazy-body-parse family for the message). Lesson for the rc-identity audit of
a
  *closer* rule: count the `(bash≠0, old≠0, new=0)` rows as their own category
—
  the parity-gain and regression categories leave this class invisible, and a
"0
  regressions" claim then reads as more than it measured.
- **A gate change moves the pins that imitate the old shape.** The
  `cond/boundary/block/tests.rs` pins recording the *transition* — "an
  `if`-shaped argument puts the *next* word in command position" — flipped
with
  the closer gate (`while :; do echo in done; …` went from a hang to rc 1). A
  scorer pin of the ungated shape is not a parity pin: gate the rule once and
the
  pins imitating the old shape must follow.
  `tests/group.rs::literal_brace_argument_in_a_block_body` moved its stdout
and
  message (rc stays 1, `expected ';' before 'fi'`) with the brace gate
untouched
  (a `}` behind `echo` is still data, `echo {` still prints `{`) — the closer
rule
  simply answers first, and the divergence from bash (rc 0, prints `}`) is the
  same accepted one.

- **A dangling operator at a body's end is invisible to this gate:** behind a
  `||` at a line end the closer's predecessor is the newline's `;` token
  (LESSONS: "A `;` token is a newline in disguise"), and the leniency sits one
  layer below, in the empty part `cond/part.rs::run_part` answers `Ok(None)`.
  Bash **accepts** an operator at a line end, and the continuation is decided
one
  step earlier, in the scan: the newline behind a top-level `&&`/`||` is part
of
  the operator token (POSIX #2.9, task #492), so this leniency never sees a
  line-ending operator — it answers only for an operator with nothing behind
it in
  the statement text it is given, and `echo a &&` + newline + `echo b` still
prints
  `a` and `b` (parity).
- **A rule that *restores* an rc a sibling task flipped is audited as a triple**
—
  owner, flipper, restorer, in the pin comment (#301 restored the rc 1 #354's
  body slice turned to 0): a two-column audit reads it as a reverted fix.

Pins: `keywords/position/tests.rs` (the closer arm, the clause gate),
`parse/semi/preceded/tests.rs` (the predecessor set, index 0, off the list),
`parse/semi/closing/tests.rs` (the walk closes behind `fi`/`}`/`esac`/`)`),
`parse/tests.rs`
(`glued_closer_reports_the_missing_semicolon_not_an_empty_body`),
`tests/block_closers.rs` (every row measured against bash; the loop forms
under a bounded child, because a mis-paired closer is a hang),
`tests/block_bodies.rs`, `tests/cond_blocks.rs`, `tests/group.rs`; task #358's
accepted side, owner named per row,
`tests/cond_blocks.rs::a_dangling_cond_operator_in_an_if_body_…` and
`tests/block_bodies.rs::a_dangling_cond_operator_before_a_block_closer_…`.

## One clause rule, three scorers: closers and openers do not share one gate

One shared state machine (`keywords/position.rs`) is consumed verbatim by
every scorer that walks block text: the cond-boundary block counter
(`cond/boundary.rs` + `cond/boundary/block.rs`, with a `Place` flag), the
block-span scan (`comment/depth_delta`), the parse closing-keyword search
(`parse/semi/closing.rs`), the `case` arm's stray-paren walk
(`parse/case_clause/stray.rs`), and the `case` clause's `;;` window walk
(`parse/case_clause/extract.rs`, calling the closing search's loop as
`parse/semi/closing/walk.rs` — point 10). Two gates: the word's *place* and
the closer's *kind*. All measured against bash.

1. **The gate is place-based, and the closer's gate is wider than the
   opener's.** Openers score in `Command` only; closers score in
   `Command | Pattern` — the `Pattern` place (after `in`) is a `case` word
   list, whose `esac` is the list's terminator (`case x in esac` is complete;
   `case x in if) …` is a pattern, not a block). "Closers and openers share
   one gate" is the mutation: it kills `case x in esac`. Pins
   `tests/cond_blocks.rs::case_list_position_scores_closers_not_openers` +
   `keywords/position/tests.rs::closers_score_in_command_and_pattern_positions`.
   A `max(0)`-clamped depth hides the imbalance until the split lands *inside*
   the block: the gate symmetry, not the clamp, is the invariant. 2. **Flag
   transitions apply to *every* word, scored or not, and read the same gate as
   the score.** A keyword-shaped argument (`echo if`) is data and keeps the
   next word data, so it can never hand command position to a keyword behind
   it: an unscored `if`-shaped argument moves the place to Command **only from
   a non-argument place** (guard `!Place::Data`; a `case` word list keeps the
   row, its `)` ends the list). Other transitions: a **closer** in command
   position restarts command position (the `;` bash makes optional after a
   compound command); a glued `x)` moves the place to Command via the word's
   *last* byte; `in` moves it to `Pattern` (ungated — the word-list rule's); a
   whole `time [-p]` word is transparent (`keyword_delta` already strips the
   prefix for the score, so the double transparency is deliberate); `#` moves
   it to Data, making a `# done` comment line inert (no comment rule of its
   own). 3. **Braces are gated by the same place rule** (task #189): `scores`
   counts `{`/`}` only where the grammar allows a clause start — an opener in
   command position, a closer in command position or a `case` pattern list —
   with a definition's body brace as the one carve-out (`definer_body_brace`).
   The asymmetry (`echo done` is data, `echo }` is not) is gone, and
   `tests/group.rs::literal_brace_argument_in_a_block_body` was rewritten to
   the gated shape. The **byte-level** counters reach the same rule too (task
   #193, `segment/group/depth.rs`), so an argument brace is word data at every
   granularity. 4. **The closer's kind is the second gate.** The `i32` depth
   each scorer kept is now a typed stack of the open blocks
   (`keywords::Closer`, `keywords::Pairing`); every scorer **seeds** it with
   the closer of the block it enters, and a closer mismatching the innermost
   block scores `0` *and* leaves the place at `Data`, so a closer written
   *behind* it stops scoring — `while :; do echo if; fi done` never closes its
   `while` (the unclosed report), which is the point, not a regression.
   `after`'s closer row is a *pairing* row firing only for the innermost
   block's own closer, so the decision lives in one predicate
   (`keywords/position/score.rs::closer_matches`) and no scorer copies it. The
   stray-paren walk owns no block stack, so it passes `None` and keeps the
   unpaired row (arm-level pairing is the case builder's); the same
   `open: None` behaviour is the pinned stray-closer **clamp**
   (`cond/tests.rs::line_start_words_keep_the_closer_and_argument_gates`) — do
   not "fix" it. **Stacks are per-scorer by construction**: the block-span
   scan pairs braces (`{ echo if; }` in a loop body — `}` pops `Brace`, `done`
   pops the loop), the cond-boundary scan never pushes `Brace` because its
   group arm's `group_depth` owns braces. Seeding with the block's own closer
   makes a `done` of a `case` **pattern** list a list word, so the word-list
   rule lands for free at *both* granularities
   (LESSONS: "A word-list rule lives at **two granularities**"); the
   `esac`-shaped list word stays the list gate's own job. 5. **The gate moves
   *accepted* forms into the unclosed-construct class**, where the run-level
   message is the bare unmatched-keyword EINVAL: `while true; do echo x done`,
   `if a; then b fi`, `if test fi`, `case … *) echo no esac` report
   `parse error` rc 1 (bash rc 2). The detailed frames (`expected 'done'`,
   `missing 'fi'`) survive at the parse layer, pinned in `parse::tests`; the
   README's "unclosed mid-run construct" bullet carries the framing. Add no
   new error variants for the degraded run-level text. 6. **The short-circuit
   gate's scope is the statement.** A short-circuited `||` chain gates bash's
   *AND-list*, and the first `;` at group/block depth 0 ends it; the scan must
   resume *ungated* behind that `;` (`cond/boundary/gate.rs::gate_end`). Two
   traps, each a hang: the gate scan inherits the boundary scan's word state,
   so `state.word_active` must be reset at the gate start; the gate's block
   depth must *close* — score with the full `word_delta` (the `;`/newline
   restarts the run at *every* `;`, inside blocks included) — so a block the
   gated text opens ends at its own closer and the `;` behind it ends the
   gate. A block opened by a glued pair's payload that never closes swallows
   the rest of the line. The two short-circuit scopes are **deliberately
   asymmetric** (parity today — do not "fix" one side): a short-circuited `||`
   ends its gate at the `;` (`gate_end`), the `&&`-failure path keeps skipping
   to the next `||` (`parts::skip_to_or`). 7. **A cond pair opens two word
   starts; the payload is a word.** The byte scans carry this as `Glue`
   (head/tail strip in `keywords/position/payload.rs`); the token- and
   run-layer scorers see the glued word whole (`a||if` is ONE token) and must
   score the payload behind the pair themselves — `keywords::pair_payload` +
   payload arms in `parse/semi/closing.rs` and `comment/depth_delta.rs`. Both
   take the word's **quote mask** since task #530 (`pair_payload(word, mask)`,
   `payload(…, op_quoted)`), gated on the operator's own bytes; the byte-level
   callers pass the neutral `&[]` and stay byte-identical. Never put the pair
   rule inside `keyword_delta` itself: it is also the *run-open* test
   (`segment.rs`, `midrun::skip`), and scoring a payload there makes
   `echo a && if …` open a block from the whole run, collapsing the midrun
   cond-part semantics. The run-open test is leading-word-only by design. 8.
   **There is no profile split on these shapes — do not invent one.** A probe
   claimed a "rustc codegen anomaly" at `opt-level = 0` in the payload/glue
   arms of `keywords/position/payload.rs`, making glued forms "unpinable".
   Measured on glued shapes (`echo x&&if …`, `echo x||if …`, glued closers,
   in-block clause rows): `target/debug/fdshell` and `target/release/fdshell`
   print **identical stdout with identical rc**, and the arms pass as plain
   `cfg(test)` unit pins. The only profile difference is error-stack's
   source-location frames (debug only), so stdout+rc pins are
   profile-independent; `package.nix` sets **no** `opt-level`. The
   "miscompile" *is* the rule: a pair payload behind data is deliberately
   `Place::Data` (`after` scores the payload of a pair glued behind an
   argument word as an argument; the pipeline `|` twin sits on the command
   side — the place is a rule, not a fixed answer), so expecting `Command`
   behind `Place::Data` asserts the divergence away: a test bug. Pin the place
   the rule sets; never exempt a shape from unit pins on a toolchain excuse.
   9. **A closer of a foreign kind written in a body is word data, so the body
   keeps its tail** — point 4's typed pairing, which closed the type-blind
   pairing class where one `block_depth` let any closer close any block (worst
   row
   `while :; do echo a | case x in a) echo y;; esac; break; done; echo after`
   ran forever, rc 124, where bash exits 0 printing `after`). Such rows run at
   rc 0 printing their body — and the word stays an argument only while it
   *is* one (`echo fi`, a `case`/`for` word-list word,
   `failed to resolve command path: "fi"`, rc 127 in the body) where bash
   refuses the line at rc 2. Task **#436** closed the other half: a closing
   keyword word in **command position** with an **empty** pairing — the scan's
   own top level — closes no block, bash's grammar has no command that is a
   lone `fi`/`done`/`esac`, it refuses the line at rc 2 and runs nothing, and
   fdshell answers at its house rc 1 with the closer named
   (`stray '"'"'fi'"'"' — it closes no open block`, plus a `Suggestion`) and
   nothing run. The decision reads **this** stack and the **one** keyword
   table, never a second rule, and moves no score: `Pairing::decision` answers
   `Paired`/`Stray`, `Pairing::apply` keeps the arithmetic exactly as before,
   so the mismatch arm (a block of another kind open) stays word data — it
   only says the scanner did not pair the word, and those rows are bash rc 0.
   Task **#467** implemented bash's rule for a lone `}` (bash 5.3.9 rc 2,
   nothing run; house rc 1): the decision answers the brace like the other
   closers, and the boundary moved from `decision` to the **two ask-sites** —
   the run path's mark (`segment/marks.rs`) asks it directly, while the
   `comment` walk's recorder `Pairing::observe` keeps not recording braces
   (its pairing counts exact brace words only, so a glued definer's `{` keeps
   no depth and a glued body's legitimate closer would read as stray). The
   score is untouched. With no closer of the block's own kind left the line is
   the "unclosed mid-run construct" report. Two shapes stay divergent **by
   rule**, both pinned: a body whose **own** closer ends it above the `break`
   runs forever — **bash parity** where the line has no second closer
   (`while :; do echo while; done; echo after` hangs in bash too) — and the
   rows that keep a second closer of the block's kind now report (they ran
   forever before; bash rc 2 both ways). Pins
   `tests/cond_blocks.rs::a_stray_closer_in_command_position_reports`,
   `mismatched_closers_in_a_loop_body_are_word_data`,
   `a_mismatched_closer_that_leaves_no_closer_is_a_parse_error`,
   `a_closer_shaped_case_pattern_list_word_is_a_word`,
   `a_loop_body_that_never_returns_is_bash_parity` (the hang **is** the
   parity: terminating these rows is a regression),
   `a_loop_body_that_never_returns_reports_where_bash_refuses_the_line`,
   `keywords/pairing/tests.rs::the_decision_reads_the_same_stack`,
   `comment/tests.rs::the_scan_records_a_top_level_closer`; the README's
   "Conditionals and loops" pairing paragraph carries the disclosure. Disclose
   the family by rule and pin a sample — the sample is never the extent (a
   sweep's count is a lower bound). `Place::Pattern` pays the same
   type-blindness for `case x in esac`: a `done` in a `case`/`for` *list* is a
   pattern word, not a closer, and the seed carries the
   `case`-**pattern**-list half for free (`case x in done) echo p;; esac`
   reaches its real `esac`, rc 0 = bash parity); the rest of the list rule is
   the word-list entry's. 10. **A `;;` window is the arm's only *at the arm's
   level*** (task #418): the `case` clause walk's separator search reads this
   very state machine — seed + `List::Case` + `Place`/`after` + `Pairing` —
   and the only difference between it and the closing-keyword walk is the
   **stop predicate**, so the walk is one function
   (`parse/semi/closing/walk.rs`), not two copies: the closing search stops
   where the pairing empties, the clause walk at a `;;` window where the
   pairing is back at its **seed** (its own level). A `;;` inside a nested
   `case`/`for`/`while`/`if`/`{ …; }` belongs to that block and ends *its*
   arm, so the outer arm takes the whole nested clause. The pairing counts
   keyword openers and exact brace words only; definers, array literals, `((`
   and subshell parens are word bytes and keep no depth, which is why a `;;`
   inside a *subshell* in an arm stays unfixed by this rule. The predicate is
   asked at the payload's apply **and** at the end of every token, because one
   word can score and carry a payload at once (`{&&fi`: opener + closer) and
   the window sits on separator words, which score nothing. The stray walk's
   bound is the same window, so a nested block's own pattern parens are in its
   scope: the nested clause right behind `in` is word-list data (unchanged), a
   **second** nested clause is not — its pattern sits in command position and
   the stray rule answers where bash runs both clauses (measured, pinned as a
   divergence). Pins:
   `parse/case_clause/tests.rs::the_window_search_skips_a_nested_block_s_own_window`,
   `keywords/pairing/tests.rs::depth_is_the_level_the_walk_reads`,
   `parse/case_clause/stray/tests.rs::the_window_test_reads_the_region_it_now_spans`,
   `tests/case.rs::a_nested_block_in_an_arm_keeps_its_semi_semi`,
   `parse/semi/closing/tests.rs::closing_index_walks_the_block_depth`. 11. **A
   clause keyword is the builder's own *at the builder's level*** (chore #544,
   kills #556/#558): the "what may precede a clause keyword" search
   (`parse/semi/preceded.rs::find_preceded_by`) is a consumer of that same
   walk, with the `;;` walk's stop test — `depth == seed` — and the seed pair
   each caller already feeds its own `up_to_closing` (`for` keeps
   `List::Words`, the others `List::Plain`). A needle keyword written *inside*
   a nested block belongs to that block, so the builder takes the outer one:
   `if if true; then :; fi; then echo y; fi` answers the **outer** `then`,
   `while for x in 1; do false; done; do :; break; done` the loop's own `do`.
   The cross-table has one broken cell per parent and it is the cell where the
   nested child **carries the parent's needle** — a nested `if` inside an
   `if`/`elif` condition (`then`), a nested `for` inside a loop condition
   (`do`); every other pair was parity, which is why the flat scan it replaces
   looked right. Past the caller's closer the walk is back at the top level,
   so the **seed** half is what refuses a needle written there, and
   `for_block` — which searches the raw list *before* its `up_to_closing` — is
   the caller that reads it. Pins
   `parse/semi/preceded/tests.rs::a_needle_inside_a_nested_block_belongs_to_that_block`
   (both kills, their flat controls and the seed pair on one input),
   `tests/block_conditions.rs::a_block_written_in_a_condition_slot_is_the_test`
   (the killed rows at bash's values) and
   `tests/block_conditions.rs::a_nested_block_that_does_not_carry_the_needle_stays_at_parity`
   (the parity cells). 12. **The opener count lives in the closer gate's
   accept domain** (task #751): the subshell's closer search
   (`parse/subshell_block/closing.rs`) counts `(`-opening words against `)`
   words, and the closer gate is gated on the walk's **block depth** — a `)`
   written while a keyword block is open is that block's word data (the `case`
   arm's `)`). The opener gate counted every `(`-opening word outside a
   pattern list, including one written **inside** an open keyword block — the
   `do`/`then` body's subshell, the `case` arm's — but their `)` is refused by
   the block-depth gate, so the counted level could never be paid back:
   `( for j in 1; do ( echo x ); done )` stranded the seed's `)` one level
   high and reported `subshell is missing a closing ')'` where bash runs the
   body. **The byte layer carried the same asymmetry** (task #811):
   `segment/subshell/pair.rs`'s opener row never read `block_open`, so a `(`
   at an **accepted run inside** the body — after another command, after `;`,
   behind `&&`/`||`, at a pipeline stage — was counted while its `)` was still
   refused at the block depth, and
   `( for j in 1; do echo c; ( echo a ); done )` named the **outer** `(`
   unclosed. #751's own rows passed by accident of position: a `(` right
   behind `do`/`then` reads a run the opener gate declines. Both layers now
   state the one rule. Rule: **count exactly the tokens the gate can pay
   back** — an opener written inside an open keyword block is not counted, its
   text travels in the body and is re-parsed there; the top-level nested pair
   still deepens (the task #316 row). Pins:
   `parse/subshell_block/tests.rs::an_opener_inside_a_keyword_block_is_not_counted`,
   `tests/subshell.rs::a_subshell_behind_a_keyword_block_opener_spans_the_outer_paren`,
   `segment/subshell/tests.rs::an_opener_at_an_accepted_run_inside_an_open_block_nests`,
   `tests/subshell.rs::a_subshell_at_a_command_run_inside_a_keyword_block_spans_the_outer_paren`.

Pins: `cond/boundary/block/tests.rs::in_block_words_follow_the_clause_rule`,
`keywords/position/tests.rs`, `tests/cond_blocks.rs` (the in-block section,
the `echo done` row bounded like `tests/loops.rs`),
`tests/heredoc.rs::comment_block_closer_in_a_block_body_line_is_inert`.

## A hand-written score derived from a recognition table moves its `Some(0)` to `None` — audit `is_some` consumers first (task #309)

`keyword_delta` answered **three**-valued: `Some(±1)` for a block keyword,
`Some(0)` for the POSIX builtin `wait` (recognized, scores nothing), `None`
for a word that is no keyword. Task #309 put the recognition in one table
(`keywords/kind.rs`, `keyword_kind → Opens(Closer) | Closes(Closer)`) and made
the score a *projection* of it, which cannot express `Some(0)`: the builtin
`wait` becomes `None`. Every production consumer reads the two identically —
`keywords::position::scores`'s `_` arm, the `.unwrap_or(0)` sums, the
`is_some_and(|d| d < 0)` closer test, `segment::block::midrun`'s `== Some(1)`
gate — so the projection moved exactly one pin
(`keywords/tests.rs::keyword_delta_wait_block_vs_builtin`). Two rules came out
of it. (1) When a hand-written scorer becomes a derivation,
**the three-valued answers of the old version are the surface to audit**, not
the ±1 ones: a consumer asking `is_some()`/`is_none()` reads the collapse as a
behavior change, and the cheap audit is to grep for `is_some`/`unwrap_or`/`==
Some(` at the call sites before shipping the derivation. (2) Keep the
derivation **one line** (`Opens → 1`, `Closes → -1`) — the moment the
projection grows an arm it is a second table again, and the whole point of
`keyword_kind` is that the block *kind* and the *score* cannot drift apart.
The same derivation fixed a report message for free:
`script/unclosed.rs::closer` now reads the opener's `Opens(…)` answer, so an
unclosed event-`wait` block names `'done'` where the hand-written list said
`'}'` (pinned in `script/tests.rs::OPENERS`).

## `getdents64` entry order is a filesystem property, not a kernel guarantee

`tests/getdents64.rs` had two tests that asserted the **first** record of a
fresh scratch directory is `.` (`assert_eq!(first.name, b".")`), and both
failed on this box: the first record returned was `sub`. `getdents64` returns
entries in the directory's own internal order, and the kernel guarantees only
that each entry appears exactly once per `readdir` pass and that records are
walked by `d_reclen` — nothing orders `.` and `..` first. Measured on this box
(`/tmp` is ext4, scratch dir created as `a`, `b`, `c`, then `sub`): the batch
came back `sub`, `b`, `a`, `c`, `..`, `.`, i.e. `.` last.

Fix: assert **membership**, not position.
`reports_type_and_reclen_for_a_record` now walks records by `d_reclen` from
each record's own offset (a record's header read at a fixed `buf[16..18]` is
only valid when that record is first), finds `.`, and checks its
`d_type == DT_DIR` and `d_reclen >= 24`.
`dir_batch_iter_yields_dot_with_dir_type` scans the batch for `.` instead of
taking `next()`. General rule: any test over a directory listing is a set
assertion; only the *set* and the per-record header layout are portable, never
the order.

## The cond-list gate window starts behind the pair; its 2-byte back-step is equivalent until it underflows (task #326)

The cond-list gate window starts behind the pair: `gate_end` scans for the
first depth-0 `;`/`\n` from `after`, and for every shape with a **multi-byte**
left operand the 2 bytes a `+`→`-` back-step adds to the window's front are
the pair's own bytes plus the whitespace before them — a statement's text has
no top-level `;` or newline there (the segment split consumed them) and the
pair bytes score nothing (`|` is no keyword, opens no group) — so the scan
returns the same gate end and takes the same bodies: equivalent at that
offset. It is killable at exactly one offset: a **one-byte** left operand
glued to the pair (`:||echo b`) puts the operator at `i == 1`, where `i - 2`
underflows — in the dev profile (what nextest and `cargo mutants` build) the
shell dies with rc 101 where bash and fdshell print nothing at rc 0; in
release the wrapped index finds no separator and the mutant is equivalent
there. Pinned by
`tests/glued_pair.rs::one_byte_operand_glued_to_the_pair_keeps_the_gate_behind_the_pair`
(`:||echo b`, `:||echo b; echo after`, the `&&` twin and the spaced twins, all
measured against bash 5.3.9): the row pins the shape, the dev profile does the
killing — the pin fails on the applied mutant (task #577).

`cond.rs::run_cond_list` names the gate start once (`let after = i + 2;`) and
hands it to `gate_end` and `take_bodies`. The back-stepped start is harmless
because the gate's run rules normalize it: `strip_at` classifies a `|`/`&`
word as a pair head/tail and leaves `Place::Command`, and `group_at_run`
treats a run ending in `&&`/`||` as command position (re-derived by task
#477). Further pin:
`safe/fdshell/src/tests/run.rs::the_or_gate_skips_from_behind_the_operator_not_the_left_word`
(rule 28, measured). The `+`→`*` twin (`2i`) is killed by
`cond/tests.rs::gate_end_skips_the_gated_and_list_to_its_separator` and
`tests/run.rs::short_circuit_gate_consumes_the_gated_list_bodies`.

## The block-opener gate is a separator rule, so every arm that flushes a run must consult it (task #354)

A plain `&` inside a block's text (`for i in 1; do echo hi & done`,
`{ echo hi & }`, `case x in x) echo a & ;; esac`, `f(){ echo hi & }`) was the
statement split's async marker: the run behind the `&` was flushed as a
backgrounded statement and the block's closer never arrived, so the whole line
died as a parse error. The gate that decides "does this run open a block"
lived in the scanner's *separator* arm only; the `Async` arm duplicated the
flush and skipped the predicate. Rule: a predicate that classifies the text
being flushed has **one owner** (`segment/block/opener.rs::opens_run`), and
*every* arm that flushes a run — separator, `&&`/`||`, and the `&` — has to
call it; two copies of the gate drift apart the moment one gains a case.
`open_at_amp` is the same story one layer deeper: the block opener must be
opened with `word_active` cleared, exactly as the separator arm does, or the
opener word is scanned a second time.

At the parse layer the fix is a **terminator set**, not a flag. A word-start
`&` is a command-list terminator (`parse/semi/preceded.rs`, `Term::Semi` /
`Term::SemiAmp`) at every closer position, and the body slice **keeps** the
`&`: the body's own `run_script` scan marks the background flag, so no
`background` parameter threads through `run*`. Do not "propagate" the flag
from the outer parse — the outer parse does not know the body's shape, and a
flag threaded through three layers of `run*` signatures is a second source of
truth for a fact the text already carries.

Keep the leniency in the layer that needs it. Relaxing the statement-level
`peek` guard (`segment/bg/split.rs`, a `;` behind the `&` is bash's
"syntax error, nothing runs") would have been the one-line fix for the
`case x in x) echo a & ;; esac` shape, and it leaks: `echo a & ;; echo b` at
statement level is bash's rc 2 and fdshell's parse error, and it stays so
because a case arm's `;;` behind a `&` never reaches that guard — the block
scan owns the run. Measure each shape against bash before choosing the layer;
the two shapes look identical and are not.

The suite's own artifact is worth remembering: `tests/async.rs`'s
`scratch(tag)` was a **cwd-relative** name (`async-<tag>-<pid>`, removed by
`contents()`), and `glob::tests::relative_pattern_walks_from_the_base_fd`
asserts that `a*` matches **nothing** in the crate directory. A leaked
`async-*` file — trivially produced by a per-iteration redirect target, see
above — fails an unrelated test with a message that names neither. After a
suite run, check `git status --porcelain` for `??` in the crate directory, and
never name a scratch file with something the shell is supposed to expand.

Task #465 made that rule mechanical, in both directions:
**no test may create a file in the package directory** — the package dir is
the CWD of the unit tests and of the integration binaries, so a killed row
poisons an unrelated CWD-relative assertion (and the mutation baseline)
instead of just itself. Every file-creating row runs inside its own guarded
pid+counter scratch dir (`tests/async.rs`: `scratch(tag)` returns a path
inside one, its `Drop` owns the files, `contents()` is read-only; the dir is
allocated exclusively per
LESSONS: "pid + counter is collision-free only if the dir dies with its process"),
and a pin that depends on the process CWD pins its own scratch CWD
(`glob/tests.rs::relative_pattern_walks_from_the_base_fd` chdirs into its own
**empty** guarded dir — the two arms must keep answering differently; the
process-global `chdir` is safe exactly because nextest runs each test in its
own process, which is why the workspace forbids `cargo test`). A SIGKILL (a
nextest slow-timeout) runs no `Drop` at all, so the fix is *where* the file is
created, never a smarter teardown.

## A `;` token is a newline in disguise: the body-slice rule must read the token's byte (task #355)

`for i in 1; do echo a & ; done` ran `a` with rc 0 where bash stops with rc 2:
`trim_semi` cut the trailing `;` **token** off the body slice, the body text
ended at the `&`, and `segment/bg/split.rs::peek` saw end-of-input behind it —
a valid split. The fix is one rule, in the layer that cuts the slice: a `;`
token glued right behind a plain `&` is kept **in the body text**
(`parse/semi/trim.rs::trim_body` / `body_end` / `trim_condition`, predicate
`preceded::amp_semi`), and the body's own `run_script` scan marks the split
invalid and runs nothing — no new error path, no flag threading, exactly the
#354 rule "the body's own scan is what marks the flag" read one byte further.

The tokenizer emits a `;` **token** for a `;` byte, a newline **and** `)`
(`parse/token/step.rs`), with the token's byte range pointing at the real
byte. So every body-slice rule that wants bash's *same-line* semantics must
test `line[token.start] == b';'` — `do echo a & ; done` is bash's rc 2 while
`do echo a &\ndone` is bash's rc 0, and the two differ **only** in a byte the
token list spells identically. A "newline in the gap" test cannot fire (a
newline emits its own `;` token, so no newline can sit between the `&` and the
glued `;`), and the body's own scan stays inert to a trailing `;`/newline byte
in body text — so rc/output pins cannot see a kept `;` and
**body-text unit pins** measure the predicate's arms
(`parse/semi/trim/tests.rs` asserts the slice's text, never the rc). Both maps
(`preceded.rs`, `trim/background.rs`) run with no miss, and the equivalence
record this entry used to carry is gone.

`;;` is a **glued** pair (`head.end == tail.start`), `; ;` is not, and the
glue is what distinguishes a `case` clause separator from a statement
terminator: `x) echo a & ;; esac` keeps the accepted `echo a &` body (the pair
head is the separator), `x) echo a & ; ;; esac` keeps the `& ;` in the arm
(the head is a terminator, the leftover tail is absorbed by `parse_clauses`'
leading-`;` skip). Read the glue from the pair's byte ranges, never from the
token words.

Keep the leniency in the layer that needs it (the #354 entry): relaxing
`split.rs::peek` fixes nothing (`echo a & ; echo b` at statement level is
already bash's rc-2 shape fdshell reports rc 1) and relaxing the **token**
check rejects `… &\ndone`, which bash accepts — the token's byte is the only
shape that separates the two. And the body-slice rule is a **statement-text**
rule: `case` patterns, the `case` word and the `for` word list keep the plain
`trim_semi`, because there the `&` is no slice boundary at all. In the `for`
word list a plain `&` **is** bash's async operator, and the rule at that
granularity is a **token gate at the builder** (task #360, it flipped the
pin-as-measured): `for_block/words.rs::rejects_operator_word` reads the list's
tokens through the ONE predicate of task #524, and
`for_block.rs::tokens_to_for` bails with the `do` expectation, so the slice
`trim_semi` owns never carries a plain `&`. Three facts of that gate: bash
reports the **earliest** offending token, so the gate precedes the closer and
empty-body validators (`for i in 1 & ; do; done` says `expected 'do'`, not
`'do' body is empty`); the gate reads the **untrimmed** slice, because
`for i in 1 ;&; do` tokenizes as `1`, `;`, `&` and `trim_semi` leaves the `&`;
and the rule is **parse-time**, so a `&` that expansion produces (`for
i in $(echo '&')`) stays a word, as in bash. Quoting is the span gate's, not a
byte compare — `"&"`, `'&'`, `\&` (the pair stays in the word text), `x&` and
`x&&` stay words; the **standalone** `&&`, `||` and `|` are operator words and
the whole set is read through ONE predicate now (task #524) —
LESSONS: "A separator-shaped word needs the span gate" The rule has
**one granularity** and no scan-side twin: the run layer never re-derives a
word list, unlike the closer/opener scoring of task #306, whose rule lives at
the scans' place **and** seed.

The same layering decides the newline **behind** a top-level `&&`/`||` (task
#492): POSIX #2.9 makes that newline part of the AND-IF/OR-IF terminator, so
the join is decided in the scan — the one granularity that sees physical lines
(`segment/join.rs`) — and every granularity that never re-scans keeps its own
answer: the body-slice trim above, the REPL's own completeness rule (its pins
are in `repl/complete/tests.rs`). One shape cannot travel through the scan: a
physical line that claims a body region — its `<<` in the joining run's own
text **or** in a `;`-separated run ahead of it — cannot hand the scan its
region text and keep the body attached, so the scanner leaves per-line
segments, each with its own bodies, the runner's mark rides on the run whose
own text ends on the terminator (never on a `;`-separated run flushed beside
it), and the concatenation of the physical lines the operator continues onto
happens in the runner (`script/merge.rs`) **as the same-line spelling**: the
links share one line, separated by spaces, because the parse layer reads a
newline as a `;` token — an operator left at the end of a synthesized line is
no operator token for it, so a newline separator splits a chain of two
operators back into statements and loses every operator but the first (pinned
in `tests/heredoc.rs`). A link that is itself a scan-joined run carries the
newlines the scan stepped over **inside its own text**, so the scan leaves
their offsets on the segment (`Segment::Statement::joins`, claimed per run by
`segment/line/flush.rs::run_joins`) and the chain writes each of those as a
space too. A newline that is **data** stays a newline: a quoted word's, and
the one that ends a `#` comment (the parse layer reads comment text only up to
it, and a space would let the comment swallow the links behind it). The
exception has a visible cost, pinned as measured in `tests/heredoc.rs`: a
chain with a comment on one of its middle links still splits at the comment's
newline, so that one shape does not produce what bash does; closing it means
discarding comment text, a rule the parse layer owns and the runner must not
re-derive. The condition granularity closed its own half there (task #498) and
closed the other half through the **same** scanner (task #557): the slice
**inherits** the scan's join verbatim — the cond walk splits on operators
only, so the join rows sit at bash's value — and the run layer now splits a
condition at a real **separator** too, asking `scan_segments` rather than
re-deriving it, so a condition runs every command and gates on the last, at
bash's value; both are pinned at
`tests/cond_blocks.rs::the_condition_runs_every_command_and_gates_on_the_last`,
and the splitter's own answer is pinned in `cond/units/tests.rs`.

The byte is read at a second place now (task #415): the `case` clause list,
whose POSIX #2.9.1 production is a `newline_list`. An empty slot there is
legal when a newline spells it (`case x in` + newline `esac`, bash rc 0) while
a **real** `;` in it is the violation (`case x in; esac`, bash rc 2) — the
same split the tokenizer cannot see, so the guard asks the one owner the byte
rule already has, `parse/semi/preceded.rs::semi_byte`. It reads only the slot
the walk left **empty**: the leading-`;`-before-a-clause leniency (task #300)
is a different question, and making the byte rule general there would flip
those pins. Pins: `parse/case_block/tests.rs`
(`a_semicolon_byte_in_an_empty_clause_list_is_the_clause_error`), whose two
accepted rows kill the byte test from both sides, and `tests/case.rs`
(`a_semicolon_byte_in_an_empty_clause_list_is_a_parse_error`).

The byte is read at a third place now (task #423), from the other side: the
stray-`;;` predicate is **one rule at two granularities** — the byte reader
answers at a real pair's head byte (gap spaces/tabs only), and the token
reader answers inside body slices with the `case` clause walk's own stop test
— and because that walk asks its stop at the end of **every** token, the
newline's `;` word pairs with the real `;` before it and the token reader
would fire on `echo a || ;\ndone` (#367's row) and `;\n;` shapes (#487's
family), both pinned must-not-fire. So the token-level stop re-reads bytes:
the tail token's start byte must be a real `;` and the gap spaces/tabs only
(`parse/semi/semisemi.rs::real_pair_gap`) — the byte reader's rule restated,
never the token words. Pins: `parse/semi/semisemi/tests.rs` (one test per arm)
and `tests/semi_semi.rs` (the two readers' families, each row commented to its
owning rule).

## A condition slice **cuts** the `&`: the job fact travels as a parsed-block field (task #356)

`if true & then echo x; fi` parsed and ran (task #354) with **no** job: the
condition text goes to `run_cond_list` (`if_exec.rs`, `loop_.rs`) with its `&`
already **cut** by `trim_condition`, so nothing marked a part background, the
arm gated on the condition's own status, and `cd`/`exit` in a condition
reached the parent. bash records one background job per condition run.

Body and condition are **different carriers** of the same fact, and the #354
rule
("the body slice keeps the `&`, its own scan marks the flag — a flag threaded through the `run*` layers is a second source of truth")
has its boundary there. A body is **re-scanned** (`run_script` →
`segment::scan_segments`, the single validator), so its text carries the `&`.
A condition is never scanned **by the parse layer** (task #557 added a
run-layer scan of a multi-unit condition, through the one shared scanner —
this rule is the parse layer's and survives): `run_part` → `run_one` →
`parse`, and the parse layer rejects a bare `&` (`parse/command_args.rs`
`UnexpectedChar { ch: b'&' }`), so keeping the `&` there turns every accepted
`&`-terminated condition into rc 1. Making the text carry it would need a
**second** split-time validator in the run layer (`segment/bg::mark`'s
glued-byte rules, `cond/part.rs::reconstruct`'s heredoc rebuild), on every
statement of every script, where a statement's text never ends in a bare `&`.
The cut is load-bearing (it feeds the condition's `cond_bodies` heredoc
indexing and the `& ;` scan of #355), so the fact lives nowhere in the text:
the parse layer computes it once (`parse/semi/trim.rs::condition_background` →
`IfBlock`/`ElifArm`/`LoopBlock::cond_background`) and hands it to
`run_cond_list`'s **existing** `background` argument. No `run*` signature
grew; the flag has one owner — and since task #716 that owner is the entry's
wrap (the whole list is one job), so the per-part plumbing shrank the
signatures instead of growing them.

The predicate reads the `;` **token's byte** (#355's rule reused): a newline
byte steps the walk back — `if true &` newline `then` is a job, measured like
`& then` — while a real `;` byte stops it, so `if true & ; then` stays #355's
rc-1 parse error with no job. The two arms are killable
**only as a pair of slice-level unit pins** (`parse/semi/trim/tests.rs`
asserts the bool on the very slice `trim_condition` receives); rc pins cannot
tell them apart, and the flag's effect is invisible to rc where the
cond-list's last part is empty: `if true && & then` sets the flag and records
**no** job (`cond/part.rs` returns early on an empty part; measured rc 0, no
job, bash rc 2) — a mutant on the predicate's `&` arm that flips only that
shape is an equivalence class, and that pin is the proof. The `for` word list
never calls the predicate (its `do` search stays `Term::Semi`), so the
acceptance's "must not leak" half holds by construction.

Job pins for a condition: the **record** is the observable, one per condition
**run** — a `&`-terminated loop condition records one job per iteration (the
count is the iteration pin), every pin ends with `wait`, loop rows go through
`run_bounded` (a dropped control signal makes such a loop re-test forever; a
background child must be killed on the bound), and in `tests/cond_blocks.rs`
the pid comes from a **file** in the scratch dir
(`run_in` + `builtin echo $! >pid`), never stdout (10 contaminations in 300
runs, that file's own comment).

Two shapes the measurements named as their own tasks, both the same arm list:
a compound condition (`{ … } &`, `for … done &`) and a short-circuited last
part (`if false && true &`) stayed foreground (**#352**) — the compound is a
job since **#705**, and the short-circuited last part plus the group's last
part are whole-list parity since **#716**; a loop-control
**keyword** with the `&` (`while break & do echo x; break; done`) is a **job**
too (**#362**, closed) — the arm list in `run.rs::run_parsed` is the flag's
single owner, so it gained the three keywords: the child runs the keyword in
its own copy of the state (`loop_depth`, the function frame) and its signal
dies there, while the parent records the job and continues with the async 0
(`exit &` was parity, `exit` being a builtin). Pins:
`src/tests/run.rs::a_loop_control_keyword_with_the_ampersand_records_a_job`
(one row per keyword),
`run/async_job/tests.rs::loop_control_dies_with_the_child` (the `spawn`
level), `tests/async.rs::a_loop_control_keyword_with_the_ampersand_is_a_job`
(stdout+rc parity only; bash's stderr wording of a top-level keyword differs).

## A parse-level keyword inherits an operand grammar — check the grammar you inherit (task #290)

`unset` is a parse-level keyword (`parse/detect_keyword.rs`), and it was
written as the fd-variable keyword's twin: its operand list reused the
`%`-prefix grammar, so `unset v` — bash's spelling, advertised by fdshell's
own `help` ("Remove variable") and listed in the README — was a **hard parse
error** (`variable must start with '%'`). The failure mode is worse than the
missing feature: a parse error is a statement-level loss, so
`unset v; echo hi` printed **nothing** and exited 1, and no shell variable
could ever be unassigned. The check to apply before reusing another keyword's
operand grammar is to write down what that grammar **rejects**; every
rejection at parse level is a whole statement, not one word.

Measurement set the scope, and it says **accept everything**: bash 5.3.9
validates no operand of `unset` at all — `unset 1abc`, `unset a-b`,
`unset ""`, `unset 1`, `unset '$#'`, `unset -v v` are all rc 0, the ones
naming no variable silent. So the parity fix is "each word is a name, an
unbound name is a run-time no-op" and the detector becomes **infallible**;
adding `not a valid identifier` validation (the shape task **#166** proposed)
would be a parity loss, and retires `unset` from that task's list (**#387**
records the measurement; `export`/`read`/`for` keep bash's check). The one
measured divergence was option *validation*: `unset -x` is bash's rc-2
`invalid option`, fdshell's rc 0. Deleting the two now-unreachable
`ParseError` variants (`ExpectedVariableNameAfterUnset`,
`VariableMustStartWithPercent`, STYLE §4.16 / §4.17) is the signal that the
parse layer has no decision left to make — future option surfaces must
reintroduce errors deliberately. Task **#510** did exactly that, and the
deliberate reintroduction is the lesson's proof: the surface scans at parse
level and **reports at run level**, so the detector stays infallible and the
statement survives
(LESSONS: "The option-word grammar is said once; the spec is data and each surface keeps its meanings, status and wording").

One fact, one owner: a shell variable lives in **four** places — `strings`,
`exports`, the inherited `environ` row, and `ifs` when the name is `IFS` — so
the removal is one `ShellState::unset_var` sitting next to `set_var`, which
owns the write side and the `IFS` sync. Missing the `environ` half breaks the
real ones: `substitute/resolve.rs::var_value` answers `$HOME` / `${HOME:-x}`
from the inherited snapshot, and `exec/environ.rs::get_environ` keeps
exporting the name, which is exactly the row task #287 had to record as **"not
expressible"** in `tests/cd_expand.rs` (`unset HOME` could not be written at
all). With the `environ` half, `unset HOME; cd` is bash's `HOME not set` at rc
1, and the fallback lookup has a test that reaches it.

`$_` and namespaces stayed: `%name` is the fd namespace (STYLE §5) — it closes
the descriptor, drops the fd array and detaches a **named** task only (a
plain-`&` job is unnamed and stays `wait`'s, task #326) — and a plain name
touches no fd, so `unset x` and `unset %x` are different statements, both
pinned. `$_` is the **last operand's** stored name (the word as written for a
shell variable, `%`-stripped for an fd one, the array name for `%arr[%src]`),
and for a keyword with **no** operands bash's fallback is the command word
itself (`unset; echo $_` → `unset`), the same shape fdshell already had for
`true`. A quoted operand needs no extra code: a `Token`'s text is already the
unquoted word, so `unset "v w"` names `v w`.

Two divergences stay open on purpose and are pinned as measured, not fixed
here: `unset NAME` leaves a **function** of that name defined (**#386**, bash
removes it → `command not found`), and `unset` reached through `builtin`
(`builtin unset %x`) is still `"unset" is not a shell builtin`, owned by
**#335** with the rest of the quoted-keyword gate.

## A keyword block behind a `|` is a command: the command-position rule has a fourth arm, and every reader of that rule must carry it

`echo a | while :; do echo b; break; done` printed the loop's text as data,
because the classification the scan applies to every word — run start, cond
part behind `&&`/`||`, argument — had no arm for the word behind a pipeline
byte, and the parse model could not represent the answer anyway:
`Pipeline.commands: Vec<CommandLine>` typed **every** stage as a command line.
Task #292 added the arm and the type (`Stage::{Command, Block}`), and the
lesson is that this is one rule with many readers, all of which move together:
`segment/block/stage.rs` (skip the block's span inside the run, so the block's
own `;` never splits the statement), `segment/group/stage.rs` (the arm's gate,
asked by the cond layer too), `keywords/position/payload.rs` (the tail behind
a `|` is `Place::Command`, so the block's keywords nest; the rule moved out of
`position.rs::after` on task #439), `cond/boundary/block.rs` (the in-block
depth walk scores the same word), `parse/pipeline/stage.rs` (a stage parses as
a block), `pipeline/child/block.rs` (the fork runs it through
`run::run_parsed`, the background-job shape). A subset of those six is a
half-state, not a partial fix: the span skipped while the parser types stages
as commands cannot be represented, and a block stage handed to the parser
while the scanner split at the block's `;` never arrives.

The gate's byte test is `parse::pipeline_pipe` — the tokenizer's own pipe rule
— never a byte compare, so a quoted `"|"`, an escaped `\|` and a `|` absorbed
into `>|` / `&>|` / `%>|` stay word data, exactly as the token layer reads
them (the standing rule that the byte- and token-level scans must agree). The
`||` pair is not this arm's (its payload belongs to the cond arm, task #236).
A `{ …; }` at the stage position **joined** the arm with task #186, and it
joined at the reader that owns the brace: `segment/group/stage.rs`'s arm is
now the classification's `Some(false)` answer inside `group_at_run`, so
`echo a | { echo b; }` runs the group in the stage's fork exactly as bash does
— the fold this entry's "one rule, many readers" lesson asked for, not a
second gate. Its pins: `tests/group.rs::the_group_runs_as_a_pipeline_stage`,
the byte rule's direct pin `segment/group/prefix/tests.rs`, and the splitter's
`parse/pipeline/tests.rs` (a pipe *inside* the braces is the body's own).

Two consequences came from measuring, not from the design. `time` behind the
`|` is seeded past by the *shared* span rule, so the span covers the loop
while the parse layer keeps `time` as the stage's word 0 (rc 127, where bash
rejects the line with rc 2). And a stage is a **fork**, so the fork's known
gaps show through the new shape: a stage's `cd`/`wait` (**#381**, since closed
— the stage's fork answers the intercepted table, so these rows moved to bash
parity), a redirection written after the block's closer (**#298**, since
closed by the block tail), and `while read` (`read`'s own divergence) all
behave as they already did for a command stage. Pin the family, not the
headline row: `tests/loops.rs` (every loop keyword, `break`/`exit` scope, the
builtin-`wait` gate), `tests/pipeline.rs` (a middle block stage, the stage's
own redirect, captures, `time`, heredoc, function definition),
`tests/cond_blocks.rs` (the seven rows that left the "body that never returns"
list) and `segment/block/stage/tests.rs` (span ends, glue, quotes, comments,
the builtin gate).

## A construct opened mid-run is invisible to the REPL unless the scan records its closedness (task #294)

`repl/complete.rs` keeps the prompt reading on a
`Segment::Block { closed: false }`, and a construct opened **mid-run** —
`true && { …`, `true && while :; do …`, `echo a | while :; do …`,
`true && f() {` — is never a block: the mid-run scanners skip its span *inside
the run*, so it flushes as a plain `Segment::Statement` and the REPL answered
the first line with the parse error. The closedness existed in all three arms
and was dropped at each of them; the fix carries it as one flag
(`Book::midrun_open` → `flush_line` → `Statement::midrun_open`). Four edges
the measuring cost:

1. **Three arms, one flag.** `group/opener.rs::scan` (the `{ …; }` cond part),
   `block/midrun.rs::skip` (a keyword block after `&&`/`||`) and
   `block/stage.rs::skip` (a keyword block behind `|`) each set it; a flag set
   by only one of them reproduces the bug for the others, so each arm gets its
   own unit row, never one shared row. The flag is inert for `run_script`: the
   parse layer owns the missing-closer message and its pinned rc (decided in
   #232/#236, both closed), the REPL owns the buffering. Do not "unify" them
   by bailing in `run_script`. 2. **The end-of-input resume is what makes
   stamping the whole flush sound.** Both span rules resume at `line.len()`
   when unclosed, so the flag is set exactly once, at the very end of the
   scan, and no boundary or later flush follows it. Hence
   `echo a; true && { echo g` stamps **both** statements (the physical line as
   a whole is unfinished), and `bg::mark`'s `&`-flush can never see the flag
   set. A per-run stamp would be a `Run`-level field and change no observable
   REPL decision. 3. **bash runs nothing of a line with a broken construct;
   fdshell executes the buffered prefix at EOF.** `echo a; true && { echo g`
   prints `a` and reports `group is missing a closing brace` (rc 1 in a
   script), where bash parses the whole line first, prints its
   `unexpected end of file`, and exits 2 — the REPL's rc-1-vs-2 family. Pin it
   (`tests/repl.rs::statements_before_an_unclosed_midrun_run_at_eof`), never
   "fix" it silently. 4. **A heredoc body is never scanned for mid-run
   openers** (the flush's resume skips the body regions), so `cat <<T` +
   `true && {` + `T` stays complete: the flag inherits the region skipping,
   and adding a body scan would break it
   (`segment/tests.rs::a_heredoc_body_hides_a_midrun_opener_from_the_stamp`).
   The same skipping is why the body's opener text is never a statement. 5.
   **A construct's `closed` measures only its own closer**, so a span that
   swallows a statement tail has to report the tail's unclosedness separately
   — a run-start span has no flush for this flag to land on. Hence
   `Segment::Block::midrun_open`, set by the group builder alone; the keyword
   and definer arms already report a tail through their own `closed`. Pins:
   `segment/group/tests.rs`, `repl/complete/tests.rs`,
   `tests/repl.rs::a_closed_group_with_an_unclosed_tail_group_buffers`.

Do **not** model the fact as a fourth `Segment` variant: every exhaustive
`Segment` match in the suite enumerates all three variants (~35 arms), so a
new variant forces an arm at each; the `Statement` field cost 7 sites, and
`background` (task #326) is the precedent for a scan-level flag travelling on
the statement. One shape stayed out of reach, and was pinned as complete: a
brace whose next byte is not an opener boundary is a **word** (the
`group/word.rs` rule, task #141), so `true && {` at the end of input recorded
no span at all — the twin of the run-start `{` gap, an opener-word limitation,
not a mid-run one. Task #402 closed it: the **byte** predicate now counts end
of input as a boundary (both title shapes buffer, pins flipped in
`repl/complete/tests.rs` and `tests/repl.rs`), while the **word** predicate
deliberately does not — it is reached in argument position too, where bash
keeps `echo {` a word, so the byte form's callers each apply the
command-position rule (`group_at_run`) that keeps the argument brace a word.

## A block's tail is parsed **at** its closer, by one module every builder shares (task #298)

A redirection written after a keyword block's closing keyword belongs to the
whole block (bash: `while :; do echo a; break; done > f` files the loop's
output). It is invisible to every builder: the closer's own separator (`;`,
newline) ends the block span, so the tail rides in the block's text and
`semi::up_to_closing` truncates it away. The fix is not a per-builder patch:
`parse/block_tail.rs` parses the tail **at** the closer — the closer index,
the glue split, the operator family (`>`, `>>`, `<`, io-number, `>&N`, `>&-`)
— and each of the six owners (`while`/`until`, `if`, `for`, arithmetic `for`,
`case`, event-`wait`) stores a `redirects` list the executor opens with
`redirect::Scope::run`. `{ …; }` had its own `split_close` for years; the
lesson is that a rule shared by six parsers needs one module, not six copies.

**The closer is one rule read by two scans.** The byte scan
(`keywords::keyword_delta`, `boundary(word, len, extra)`) decides where a
statement ends; the token scan (`block_tail::is_closer`) decides which token a
builder truncates at and where the tail starts. `done`/`fi`/`esac` already
accepted `&`/`|` as a boundary byte (`done&`, `done| cat` — the tokenizer
splits those); adding `<`/`>` to the same set made the glued `done>f` a closer
for the byte scan, and the token-side set had to gain the pair to match. The
two sets are documented as a pair in both files. A glued closer costs the
word-list leniency: `for x in done>f; do echo A; done > f2` used to parse, now
it is a parse error — bash rejects the line outright, so this is parity
gained.

Three measurement facts that changed the design:

* The scope opens **before** the block's own word list / condition runs, so a
  failing open stops the block before anything expands (`for x in $(touch m;
  echo a); do :; done > /nope/x` leaves no `m`); the restore at the block's
end
  also undoes an `exec > z` written in the body. Bash's ordering, pinned.
* The closer index is the **last** match, not the first: `while :; do echo
  done; break; done>f` has a `done`-shaped body word. Word data wins; the
  pattern `case x in done) … esac>f` is the same rule at the arm position.
* A chained glued redirection (`done>f>g`) opens the single file `f>g`,
because
  fdshell never splits a word at an operator byte — the documented rule of
  `POSIX_COMPATIBILITY.md` ("Operators are recognized at word starts"),
identical
  for `echo a>f>g` on `master`. Do not fix it inside a block-tail task.

Re-measure on `master` before calling a shape a regression of this change:
`for x in done; do echo $x; done > f` was already `expected 'do'` rc 1 there
(the closer-shaped word-list word of the byte-level scans, tasks **#306**
and **#310**, is closed since), and the file-creating `echo a>x` family is
the documented no-split-at-an-operator word rule of
`POSIX_COMPATIBILITY.md`. Pin both as
pre-existing, name their owners, and let the block tail ship.

**A glued closer inherits the operand's whole grammar, quote spans included.**
Splitting `>f` off the closer word makes the tail word a *slice* of it: its
mask starts at `kw.len()` and its zero-byte quote spans — a `""` pair that
adds no byte is recorded at the index it opens at, in the **word's own** text
(task #321) — must shift by that same `kw.len()`. `envassign::value_spans`
looks alike and is off by one, it steps past the `=` as well. A text assertion
cannot see the shift: the target text is driven by the mask, so an emptied,
unshifted, or divided span list prints the same text. The statement level runs
the shape now that the gate reads a glued keyword's own bytes (**#413**) —
pinned end to end in
`tests/block_redirect.rs::a_glued_closer_takes_its_redirection` — but it can
only assert the file's contents, so the module's own test has to compare the
whole `RedirectDef` with the spaced spelling's **and** name the exact span
values, or the shift ships untested.

The same module lost a `||` to the same lens: stopping the walk at a
`<<`-shaped token needs the token test alone (`<<T`, `<<<hi`), because
`parse_redirect` never reads a `<<` as a path redirect, so the io-number form
`3<<T` stops there anyway. The extra raw-span `span_operator` disjunct (the
group's shape test) never carried the rule alone — an equivalence's source,
removed, not documented away.

## A function-definition body is a block body for the region rule too: claim at the branch, re-attach at the builder (task #305)

`f() { cat <<E; }; f` + body + `E` reports
`here-doc: missing terminating delimiter line 'E'` (rc 1) where bash prints
`body` at rc 0. The multi-line form was green — its delimiter lines sit
**inside** its span — while a `;`-terminated operator's regions start **past**
the closing brace, and nothing claimed them. Two halves, one owner each, and
neither is new:

- `segment/block/claim.rs` — the append/extension claim the keyword branch
  inlined is now one function both block branches call (`claimed_bodies`: the
  window-blind `k`, `claimed_line_bodies`, the `first.start >= end`
  discriminator, the forward-only extension). The definer branch's
  `resume`/`floor` bookkeeping **already** treated those regions as claimed
  (task #240's fix), so the claim adds only the delivery — pin the five
  `scan_*function*` pins unchanged, plus the extension-mode pin
  `scan_multi_line_function_body_claims_no_bodies`: that set is what proves
  the claim never moves the scan's cursor arithmetic. -
  `parse/function_block.rs` — the stored body is built with `parse/part_text`,
  the arm-granularity rule every block arm already uses (#238/#273): append
  mode slices the body text and appends `\n` + the claimed bytes, extension
  mode stays verbatim. The definer builder was the last body using `verbatim`;
  the group (`parse/group_block.rs`) is the third block branch, same rule,
  `segment/block/claim.rs` as reuse point (task #315).

**The stored body is a script, so the append is what makes the capture
re-usable per call**: the body text `cat <<E\nbody\nE\n` re-runs on every call
(a called-in-a-loop function prints the body every iteration). `block_body`
trims the body line's `;`, so the stored text is `cat <<E` + the region and
**not** `cat <<E;` + the region: pin the bytes, not the shape you expected.

**Body regions are blanked, terminator lines are not — that asymmetry decides
the closer search.** `tokenize_statement` blanks a **body** region's words
(task #266), so a `}`/`{`/`done` line written inside a body is data. A
**terminator** line's words stay tokens by the same rule, and so do an
operator's **delimiter words** — the tokenizer keeps every word of the
structure, so the gate belongs on the closer search's **score**, not on
tokenizing — and that is where it lives now: the def builder reads the shared
walk of `parse/semi/closing`, its private `rposition` gone (task **#432**),
which is only sound because a structure word scores nothing there. The rule,
its two granularities and its pins:
LESSONS: "A brace-shaped here-doc delimiter word is structure".

**The group adds one consumer the definer never had: its tail.**
`parse/group_block.rs` parses the words written **after** `}`, so the appended
region's heredoc structure lands right where the tail analysis looks: a
**body** region's words are blanked and a **terminator** line's words stay
(#266's asymmetry), so the delimiter word and the newlines around the region
are tokens and `tail::redirects` bails `GroupTrailingWord` on them. The cut is
the newline the append inserts **before** the first claimed region that has
**bytes** — every token at/after it is heredoc structure, and every pinned
tail message (`GroupTrailingWord`, `UnexpectedPipe`, the `&`, `} > out`)
survives because its word starts **before** that newline. The bytes test is
what keeps an **empty** claim uncut: task **#364**'s accept-and-warn rule
hands a delimiter-less operator the empty claim it covers, so its region
appended no line, and the tail's own operator word has to stay in the walk to
be judged
(`parse/group_block/tail/tests.rs::an_eof_starved_operator_is_accepted_with_an_empty_body`).
Since task **#187** the tail is no longer only a *victim* of the append: it
takes the two here-family arms the keyword block's tail drives — one dispatch
order, here-doc → here-string → `&>` → path, four readers — and reads its
claim from the **reconstructed** text the builder is handed, because
`cond/part.rs::reconstruct` appends the regions the run's operators claimed,
so a tail operator's region sits in that text exactly like a body one. That is
why the cut's `regions` list is the whole **text**'s, not the body slice's:
the two lists coincide whenever the body has the operator, and only the tail's
is left when it does not — and a delimiter word the group's own text wrote
after `}` is a tail word, never heredoc structure (the glued `{ echo a; }<<T`
counts no operator at all and stays the group's trailing-word report, where
bash prints `a` at rc 0). The `block_body` terminator trim follows the same
discriminator: trim only when the mode is **not** extension, because in
extension mode the slice's **last token** is what makes `verbatim` cover the
region, and trimming the bracketing `;` truncates the body text at the
operator.

**A claimed region is re-scannable text only for the scan that owns it.** A
keyword block written **behind** the definition on the same line ended its
line with `floor = 0` and a resume of its own, dropping the definer's floor,
and the body lines came back as commands (`f() { cat <<E; }; if :; then f; fi`
printed `body` as a command, rc 1). `Book::rewind` now takes a `line_ends`
flag: a block that ends its line floors its resume with the floor the line
already carries, a block with trailing content on its line keeps its own
resume (that text is commands, never a region), and the floor a block leaves
is the deeper of the two. Put the rule where the cursor moves, not in the
branch that computes the resume — the block and the group callers share it.
**Each caller must state its own mode, not the friendliest one:** the group's
span ends the **statement** it opens, so a group behind a region-claiming
block (`if :; then cat <<E; fi; { :; }; echo t`) has a statement after its own
`;`, and passing the flag as always-true dropped that statement (bash prints
`t`; the group caller derives the flag from its own span end and the physical
line). The statement-level twin `cat <<E; { :; }; echo t` — a here-doc
statement in front of the group, no region-claiming block behind it — dropped
that statement too, and task **#332** closed it by stating the same rule at
the group's own resume in `segment/group/block.rs`: a group with trailing
content on its physical line resumes at its **own** statement end, and
`pre_resume` — a body-region end, hence at/past the physical line's end —
floors the **floor** only. Flooring the *resume* with it jumps over the line's
trailing commands and re-opens the region, so the body lines are scanned as
statements (script mode silently drops the trailing statement). The
`#`-terminated twin `cat <<X; { echo a; }; cat <<B # note` is the same rule at
the comment arm of `Book::resume_past`: it jumped past the comment's newline
and reset `line_start` there, landing **inside** the line's body region (its
lines came back as commands), and left the line's runs buffered, so a later
line's flush emitted them **body-less** (the
`missing terminating delimiter line` half). #333 closed both halves: **a `#`
is an end of the physical line**, so `segment/line.rs::end_comment` gives the
line the newline arm's bookkeeping — flush with **that line's** region stream
in operator order, keep the line-opening `&` deferral **only for lines that
claim no region** (the gate **#468** landed, at both deferral decisions: the
decision asks the **one** definition of an opaque body — `scan::heredoc::skip`
for the physical line — and the deferral survives only when its answer is
`None`), jump past every region the line claimed, with `line_start` and the
floor travelling to the resume so the regions are gone for every later flush.
bash reads a here-doc body after the **logical** line, comment included, so a
`#`-terminated line owns a body stream: `cat <<X # note` + body + `X` is the
same end of line as a plain newline, and `# note; echo after` is comment data.
Pins:
`segment/tests.rs::a_comment_terminated_line_flushes_its_runs_and_jumps_its_regions`,
`tests/heredoc.rs::a_comment_terminated_line_owns_its_body_stream`; and the
`&`-deferred members reached parity when the gate landed: the title shape
`cat <<X\n& echo b\nbody\nX` and its `#`-terminated twin print `& echo b` and
`body` at rc 0, silent (bash's values). Task #347's delimiter-word members of
the same deferral — `cat <<"&x"` + `&x`, `<<'&x'`, `<<\&x`, `<< "&x"`,
`<<-"&x"`, `<<"&&"`, `<<"& x"` — and the `&`-body rows (`cat <<EOF` + `&x` +
`EOF`, `wc -c <<EOF` + `&x` + `EOF`) are pinned at bash's values in
`tests/heredoc.rs::a_heredoc_delimiter_word_below_a_line_opening_ampersand_keeps_its_owner_468`.
The deferral still owns the rows whose line claims nothing: `echo a # note` +
a line-opening `&` stays the accepted divergence, and the gate's two answers
are pinned at segment granularity in
`segment/bg/tests.rs::a_line_opening_with_ampersand_defers_the_flush_above_it`.

**In a shared module, record the arm one caller cannot reach instead of
padding a test for it** (#311's rule): the extension arm of `claimed_bodies`
never moves the **function** branch's `end`, because `scan_brace_block` skips
a heredoc region whole and so the definer's closer is always past the region's
end. The keyword-branch pins cover the arm; the function branch's pin asserts
the mode (no bodies, span unchanged).

**Measure the neighbours of the shape you fix — a plan's expectation column is
a hypothesis.** Neighbours a plan expected to reach parity did not, each with
its owner: a command-not-found is rc 1 here and 127 in bash, `{ cat <<E; }`
and the nested `f() { { cat <<E; }; }` were **#315**'s (both closed),
`f() { …; }; f | cat` is **#182**'s, the starved first operator
(`f() { cat <<E; }; f` + body, no delimiter line) was **#429**'s — closed by
**#364**'s accept-and-warn rule, pinned in
`tests/heredoc.rs::function_body_heredoc_of_an_incomplete_line_stream_is_a_divergence`
— and a def-prefix redirection (`f() <<E { cat <<G; }`) printed the def body
at rc 0 where bash rejects the syntax at rc 2 — task **#433**, **closed**: the
parse dispatch now reports the operator word at rc 1 and makes no definition,
pinned in
`tests/function_keyword.rs::a_redirection_before_the_opening_brace_is_a_parse_error`
(**#180** is the accepted *trailing* form, `f(){ …; } > a`). Pin each as a
measured divergence with the bash value beside it; the def-prefix row reads as
a fix and is a widening. The **loop row** of that heredoc test is the one
member that has since closed — it is bash parity through
LESSONS: "A loop's own status is the body's last command".

**Add the body rule at the call site, never re-derive the trim (task #302).**
`f() { }` defined a function at rc 0 where bash stops at rc 2. The predicate
the fix needed already had one owner: `parse/semi/trim.rs::block_body` trims
the bracketing `;`s (`trim_body`, with the `&`/`& ;` carve-out of #354/#355)
and `ensure!`s the slice non-empty with a caller-chosen variant; every block
arm calls it, and the group (`parse/group_block.rs`) writes the same predicate
as an inline `ensure!`. So the whole fix is
`block_body(body_tokens, line, ParseError::FunctionEmptyBody)` in
`function_block.rs::tokens_to_function` — both definer forms (`name() {`,
`function name [()] {`) and the pipeline-stage path go through it.

**The def site is the only body whose slice is judged at definition time while
its text is judged at call time.** The statement layer stores the body as
`ScriptText`, so a definition written *inside* a body is text: `f() { & }` and
`f() { f() { }; }` define at rc 0 and their **calls** are the parse errors
(`f() { & }; f` is the `&` split's message, not the empty body;
`f() { f() { }; }; f` is the empty body), where bash parses the whole input
and rejects the definition outright, rc 2. Pin the pair (`def`, `def; call`)
in both `tests/block_bodies.rs` and `POSIX_COMPATIBILITY.md`, and keep the
`&`-family rows asserting `!err.contains("body is empty")` — that is what
stops a future `trim_body` change from silently swallowing them.

**Check order is a message contract.** The group's order is closer search →
empty-body → terminator rule, and the def follows it, so `f() { }` reports
`function definition body is empty` today and kept that message when **#424**
inserted `ensure_before_closer` after it. A rule inserted between the closer
search and the empty check flips pins the moment its neighbour lands.

**Grep for the script shape, not the message, when looking for pins of the old
behaviour.** `grep -rn '() *{ *}'` finds `f() { }` and misses
`function f { }; f`, which is exactly where the repo's other
accepted-empty-body pin lived
(`safe/fdshell/tests/function_keyword.rs::definer_extra_words_and_trailing_run_are_dropped`,
which used the empty body as a convenient no-output body). Rewrite such a row
in place, keep the row's own point (there: the definer-word leniency), and
point at the rule's integration home from the comment.

## A word-list rule lives at **two granularities**: the builder's `List`, and the byte scans' place **plus seed** (task #306)

`for i in done; do echo x; break; done; echo after` was `expected 'do'` (rc 1)
where bash prints `x` / `after` (rc 0). The rule — *no keyword scores in a
`for` word list* — already existed at the token/builder level
(`parse/semi/closing::List::Words`, task **#273**); the byte-level scans run
**first**, so the builder never saw the text: `segment/block/keyword.rs` seeds
`comment::scan_block` just past the `for`, the first run ` i in done` maps
`in` to `Place::Pattern` (where a closer **does** score, as `case x in esac`
needs), `done` scores `-1`, and the span ends at the list word. The same place
machine drives `cond/boundary/block::word_delta` (the run split) and
`parse/semi/closing` (a nested list word closes an **enclosing** block).
**A rule fixed at one granularity is a divergence at the other**; put it in
the shared place machine, not in one scan.

**The list kind is the opener's fact, never `in`'s.** `in` is shared by the
`case` pattern list (`esac` terminates it) and the `for` word list (nothing
scores), and it cannot see which block it belongs to — so re-gating `in` is
impossible. The row is `for` in **command** position → `Place::Words`, one of
four places of the machine, and the place is **sticky**: only a separator word
(`;`, `&&`, `||`, `&`, a paren) or the list's own `do` leaves it.
`Command`-only matters: a `for` in a `case` list stays a pattern word, and the
arith `for ((…))` reaches the row as the single glued word `for((…))` and
never matches.

**The block's own list needs a seed; a nested one needs the row — measure both halves.**
The scan starts *after* the opener, so no opener word is in the scanned text:
`segment/block/keyword.rs` and `segment/block/midrun.rs` seed `Place::Words`
for a `for` opener, using the `FOR_LEN` the opener scan already measured
(derived from `b"for".len()`, no second keyword table). Seeding alone left the
nested rows broken (`while :; do for i in done; …`), the row alone left the
top-level rows broken. The seed is read by the **first run only** — a word
list never crosses a separator, so the block's body runs start at command
position again. That boundary is also the blast-radius bound:
`if done; then echo T; fi` and `while done; do echo W; break; done` keep their
messages, which is exactly the pair that kills the `kw_len == FOR_LEN` `!=`
mutant (it would seed every block as a list).

**The seed is the opener's own `after` transition — read it, do not guess a
place per opener (task #310).** A block's first scanned word sits where the
opener's own `after` row would put it, so the seed is that place and nothing
else: `for` → `Place::Words` (the `list_opener` row), `case` → `Place::Data`
(`case` has no row in `after`, it falls through to the argument row, and at
`Data` **nothing scores** — openers need `Command`, closers need
`Command|Pattern`). That one place closes the whole `case` **match-word**
family at the byte level: `case esac in x) echo p;; esac`, `case if in …`,
`case { in …` are all words in bash, and an opener-shaped match word used to
*push an extra pairing frame*, so the span never closed at the real `esac`.
Two rules keep it from leaking: the seed must not be a **new** `Place` variant
(`Data` is the honest "every word here is data" place, and a variant would
touch every `match` on `Place` for one seed site), and `Place::Words` is not
reusable for `case` (`list::step` leaves the `for` list only at a separator or
`do`, never at `in`). `case` and `wait` share `kw_len == 4`, so the seed takes
the **closer the caller already computed**: `Closer::Esac` is `case`'s alone in
the one recognition table, and the event-`wait` block keeps the `Command` seed
— its first run is an arm pattern, not a match word. The `in` row of `after`
is **place-ungated**, so the trajectory from `in` onward is provably unchanged.
The token half is the same rule at the other granularity: the `case` closing
walk starts **at** the `in` token, not at token 1 and not at `in + 1` (the
first pattern would then be read at `Command`, where an `esac`-shaped pattern
scores), and the seed place stays `List::Case`'s `Command` — shared with the
clause-body walk that starts after `in`.

**Gate the list on places, not on words, and keep the two lists asymmetric on purpose:**
at `Place::Words` nothing scores — no opener, no closer, **no brace** (bash
reads `for i in { 1 2` and `for i in }` as words). The brace gate is
list-only; the body divergence of
`tests/group.rs::literal_brace_argument_in_a_block_body` is gated by the place
rule since **#189**, and by the byte-level counters since **#193**.
`Place::Pattern` keeps scoring `esac`, so `case x in esac` stays a complete
`case`; the `case` **match word**'s seed (`Place::Data`, task **#310**) is the
entry's seed rule above. Write the pins that *name* the
divergence (`…_until_310`,
`tests/block_redirect.rs::closer_shaped_words_stay_word_data`) so they
**flip**: the flip is how the parity rows were recognised as real. The family
grows accepted-divergent in the same direction: a closer-shaped list word
glued to an operator (`for x in done>f; do echo A; done>f2`) is word data, so
fdshell runs at rc 0 what bash rejects at rc 2 — measured and pinned beside
`tests/cond_blocks.rs::for_list_with_and_is_a_parse_error` (task #524 flipped
that row to parity); rejecting them instead would have kept every parity row
broken.

**Mechanics notes.** Budget the 90 LoC of a shared machine **before** writing
rows into it: with the new rows `keywords/position.rs` measured 95, so the
gate moved to `keywords/position/score.rs` (importers unchanged) — run
`python3 tools/complexity.py` on the draft, not after the commit. When a split
moves an item into a child module, **spell its reach**: `pub(super)` in the
new file is `pub(in <parent>)`, one level narrower than the same token in the
parent, so the tokenizer `State` that moved to `parse/token/state.rs` (task
#439) had to be spelled `pub(in crate::parse)` — its `impl State` blocks live
in the `crate::parse` *siblings* of `parse/token.rs` — and `parse/token.rs`
then re-exports it (`pub(super) use state::State;`) so every importer path,
`parse/token/*` and `parse/*` alike, stays unchanged. Rust rejects the
re-export of the narrower item (`E0365`), which is the check that catches the
mistake; a plan that assumes "`pub(super)` means the same thing in the child"
does not compile. And in a byte-level pin, index the word's **first byte**:
`keywords::first_word_end` breaks at whitespace **and** `;`, so an index
landing on the separator scores the **empty** word, which every place machine
maps to a command start — an assertion that passes for that reason kills no
mutant (this task's own `for i in done; do` rows had two).

**Pinned as measured (task #488):** the list-word row of the here-doc family —
`for x in <<EOF` + body + `EOF` + `do echo "[$x]"; done` — is bash rc 2 and
fdshell rc 1 `expected 'do'` (fresh measurement; the row's first filing read
rc 0 with the list printed). The two granularities answer the same word
differently: the byte scan treats `<<EOF` as an operator site at a word start
and claims the body lines, while the builder keeps the word in the list, so
the parse layer's `do` lands where a body line was — and the same shape with
**no** body (`for x in <<EOF` + `do …; done`) answers
`'for' is missing its closing 'done'`. Pin:
`tests/heredoc.rs::a_heredoc_word_in_another_owner_family_keeps_its_reading`.

## A comment-terminated line ends a brace group's body, and no keyword block's

The tokenizer drops comment text — at a word start only,
LESSONS: "A word-start `#` ends at its newline: the cond scan must land *on* it, not past it"
— and the newline that **ends** the comment goes away with it, so no `;` token
ever stands for it. That is right for the **keyword** closers, where bash
stops at rc 2 (`if true; then # c` + newline + `fi`, pinned in
`tests/block_bodies.rs::empty_then_body_is_a_parse_error` and
`empty_do_body_is_a_parse_error`), so the predecessor set of
`parse/semi/preceded.rs` stays the set those blocks share. Bash's
**brace-group** grammar decides that one case differently — `{ echo a # c` +
newline + `}` runs, rc 0 — so the extra predecessor (a word whose line is
closed by a comment) lives in the group arm alone, in
`parse/group_block/comment.rs`, and reads the **raw bytes of the gap** the
tokenizer left between the word and the closer, because comment bytes reach
nowhere else. Those gap bytes sit outside every quote — what is quoted,
escaped or substituted is inside a token — so the shared
`boundary`/`ScanState` walk starts fresh there and its word-start rule is the
tokenizer's own; a byte compare would be a second rule. The body slice stays
the tokens' own span, so the comment's words are excluded and never run.

Task **#189** does emit a separator token for a comment's newline, and the
guard that keeps the keyword rows above answering is that it is emitted
**only where the text already holds a token**.
LESSONS: "A comment swallows the newline that ends its line: emit the separator it earned"
owns the mechanism, the measurement and the unchanged predecessor set of
`parse/semi/preceded.rs`.

The **function-definition body's** `}` is the other brace closer, and bash
reads a comment line in front of it the same way (rc 0). Task #189 brings that
row to parity: the def site runs too, so `f() { echo a # c` + newline + `}`
and `f() { echo a # c` + newline + `}; f` are rc 0 in both shells, and the
measured divergence task #424 pinned is closed.

Pins: `tests/group.rs::a_comment_line_inside_the_body_terminates_the_group`
(every row measured against bash 5.3.9; the `{ false # c` row's rc 1 is
**earned by running**, so its pin asserts the parse message is **gone** — the
only shape that tells "runs and fails" from "always errors") and
`parse/group_block/comment/tests.rs` — the arm from both sides of the gap: a
comment-terminated line, and `{ echo a }` without one. The def site:
`tests/block_bodies.rs::the_def_site_needs_a_terminator_before_its_closing_brace`,
whose comment rows are now rc 0 in both shells.

## The closer tail's stop is load-bearing: only an ordinary word bails

The walk in `parse/block_tail.rs` takes the operators written after a keyword
block's closing keyword **in source order** — path, here-doc, here-string —
and since task #405 its stop **decides**: an ordinary word of the block's own
text is a report (bash: rc 2, the house parse-error convention is rc 1,
nothing of the block runs), while everything the stop covers stays accepted.
Task #408 turned the two here-doc/here-string stops into arms
(`parse/block_tail/heredoc.rs`): each is gated on its own raw-span shape rule,
the here-doc one additionally on the **byte scan's** list of the operator's
physical line — the count-agreement rule, and the reason a `<<` glued inside a
word is declined rather than claimed. The stop is still the load-bearing half,
because the block span ends at the closer's **run** end
(LESSONS: "A keyword block is opaque to the cond-list split"), so the tail
walk sees the run's leftovers: the tokenizer's separator and word-break
tokens, comment text, and — since `tokenize_statement` blanks a body region's
words but keeps a **delimiter line's** words — an appended heredoc's delimiter
word. Keying the rule on "not a redirection" would report that delimiter word
— the closer-position heredoc's own delimiter word since #408, and the
word-behind-a-heredoc report with it; the group's tail solves the same shape
by *cutting* the appended region (`group_block::tail::command_tail`), which it
can key on its body-token range and its append/extension pair. The cut's
region list is the **line's** layout (`cond_bodies::all_regions`, task #710):
a pipeline stage's operator may be written before the stage's own slice — a
head heredoc before a stage group — and its structure still lands behind the
closer. A keyword builder has no body-token range at the tail, so the keyword
side reads the delimiter's own span
(`scan/heredoc/regions.rs::terminator_spans`) — one rule per granularity,
never a second list
(LESSONS: "A `|` preceded by `>` is the `>|` operator byte").

The shapes that reach the report are the bare word, a quoted one, a `$( … )`
word, an assignment word, and a `#` **inside** a word — all word data, so the
raw span's first byte decides, and a quote or escape byte means data (task
#336's reading, shared with the group so a quoted `";"` / `"|"` / `">"` cannot
drift between the two). The shapes that stay stops: the separator and
word-break set read through `bytes::word_break` (#316/#396 — so `done (x)`
stays accepted, and so is the `<<` glued inside the closer's word `done<<T`,
which the byte scan never counts and the here-doc arm therefore declines: bash
feeds the body, that row keeps its measured value), the tokenizer's pipe
token, and a word-start `#` comment (#296 — the tokenizer swallows its text
today, so that arm is the pinned boundary, not a reachable one). The `&>`
family left that stop list when task #409 made it an arm of the walk (see the
rule below: the closer position splits the family's arms). A closer **glued**
to a word (`done#c`) is no closer at all and answers as the unclosed block;
that row keeps its measured value. And a body that never runs never reports,
so `while false; do if :; then :; fi x; done` runs the statement after the
block where bash prints nothing.

The stop gained a **second reader** (task #490): the tokenizer's pipe token is
the one stop that is not silent. `parse/block_tail/pipe.rs` asks the same arms
in the same order and answers for the stop alone, so `for … done | cat` is
read as the pipeline bash reads it, with the block as stage 0, while the
keyword arm keeps every line whose tail is not a pipe. The judge still decides
words alone — the report above is its answer, unchanged — and the arm is only
ever asked after a successful parse, so a word behind the closer stays the
report. It answers only for the closers this family walks: the group, the
definer and the arithmetic `for` (whose body decides its own closer) keep
their pinned readings, and a comment word stays a stop. Nothing here gates
`set -e`: the stage's fork is the exemption, the flag rides the state copy.

Pins: `parse/block_tail/tests.rs` (one row per exemption arm, and the report
for each closer `done`/`fi`/`esac`, plus the fdshell-only `wait` twin whose
landing is a decision, not bash parity), `parse/block_tail/heredoc/tests.rs`
(one row per arm spelling — attached, bare, `<<-`, io-number, quoted delimiter
— the global-order pair, the end-of-file and no-delimiter-word arms, and the
glued row),
`tests/block_redirect.rs::a_here_doc_or_here_string_on_a_closer_feeds_the_block`
and
`tests/block_redirect.rs::the_here_doc_tail_rows_that_keep_their_measured_values`
(every value measured against bash 5.3.9; each non-parity row names its owner:
the glued closer, the `&&`-run granularity of the body allocation, the
rc-1-vs-2 pair and the `wait` round; its loop-status row is bash parity (see
LESSONS: "A loop's own status is the body's last command"),
`tests/block_redirect.rs::the_pinned_divergences_behind_a_closer`,
`tests/cond_blocks.rs::a_comment_at_a_block_edge_keeps_the_filed_divergences`,
`tests/loops.rs::a_word_after_the_closing_keyword_is_a_parse_error`,
`tests/block_closers.rs::a_closer_shaped_word_directly_behind_a_closer_reports`
(a word that looks like a keyword: the `}` row keeps this walk's message, the
stray closer rows answer with task #436's report — the preflight rides ahead
of this walk — and
`tests/block_closers.rs::a_stray_closer_reports_at_preflight` pins the order
against the async-`&` and stray-`;;` arms; bash rc 2 on every row),
`parse/block_tail/bg/tests.rs` and
`parse/group_block/tail/tests.rs::the_family_at_the_closer_names_its_extra_to`
(the `&>` family's arms — the rule below),
`tests/block_redirect.rs::the_combined_redirect_family_on_a_closer` and
`tests/group.rs::the_combined_redirect_family_on_the_group_closer` (task #409,
measured against bash 5.3.9; the `%var`, pidvar and rc-1-vs-2 rows name their
owners), and the group twin `parse/group_block/tail.rs` with
`GroupTrailingWord`, and task #710's parity rows
`tests/group.rs::a_head_heredoc_before_a_stage_group_reaches_bash_parity`
(measured against bash 5.3.20).

## The closer position splits the `&>` family: its redirect arms land, its pidvar arm reports

Task #409 taught the two closer tails (`parse/block_tail.rs` with
`parse/block_tail/bg.rs`, `parse/group_block/tail.rs`) the `&>` family, and
the rule is **position-split**, not operator-split: the redirect arms — bare
`&>` / `&>>` taking the next token, the attached spellings, the mask-gated
`%var` target — belong to the whole compound command and land at a closer
exactly as they do on a simple command, while the **pidvar** arms (`&>&name`,
`&>|&name`) stay a simple-command position: bash rejects the family's pidvar
spelling behind a closer (rc 2), so the house answer is fdshell's rc-1 parse
error — the same `UnexpectedChar { ch: b'&' }` the group's tail already gave
every `&` shape — and not a backgrounded block. The `&&` shape at the same
position stays #352's (the async list); the **bare** `&` at the group's closer
became the group's background flag in task #188, so the sentence's
"every `&` shape" is the pidvar family's, not the bare operator's. The `%var`
target is not a gap either: it is POSIX_COMPATIBILITY's documented fd-variable
divergence of the whole family, pinned with its owner at the closer and not
"fixed" there.

**One parser, three readers, and a dispatch order that is not load-bearing.**
All three tail walkers — `parse/command/collect_tail.rs`,
`parse/block_tail.rs` and `parse/group_block/tail.rs` — call the one
`parse/bg_redirect`, in one order (here-doc/here-string → `&>` → path-redirect
→ their own word/report arms). The order is provably non-contending:
`parse_redirect` declines a `&`-prefixed token (its prefix is not all digits)
and the `&>` arm fires only on a `&>`-prefixed one, so reordering the two is
an equivalence — say so in the doc, and do not buy a test for it. The same
reasoning keeps `block_tail/word.rs::stops()` the byte-level list it was: the
arm decides the pidvar refusal itself, so no `&`-family carve-out enters the
stop list (a guard that only re-states its caller is the mutant source this
repo refuses).

**The mutation traps are the two counters.** The pidvar discriminator must be
pinned on both sides (`done &> f` taken, `done &>&p` reported), and the
operand consumption — the `extra` the family reports for a bare operator — is
only visible through a tail that reads a second def after it (`done &> f 2> g`
vs `done 2> g &> f`), because a combined def is indistinguishable from a plain
`>` def unless the assertion names `extra_to`. So the family's unit rows
(`parse/block_tail/bg/tests.rs`,
`parse/group_block/tail/tests.rs::the_family_at_the_closer_names_its_extra_to`)
spell their own shape helper: the existing three-tuple `shape()` cannot see
the field the family exists for. those unit rows are the arm's mutation pins, and the integration matrices
(`tests/block_redirect.rs::the_combined_redirect_family_on_a_closer`,
`tests/group.rs::the_combined_redirect_family_on_the_group_closer`) are the
behavioral proof: a body writing to **both** streams files `a\ne\n` in one
file, in bash's order.

Pins: the two unit files above (one row per arm spelling, glued closer,
`%var`, pidvar, `&>|f`, no operand, both orders), the two integration matrices
above, the simple-command rows in `tests/redirect.rs` that keep the pidvar
extension working, and
`tests/times.rs::times_children_total_time_increases_after_wait` — its script
used `done &>&j`, so the pidvar moved to the documented simple-command
spelling (`builtin true &>&j; waitpid &j`) and the per-profile CPU ranges in
its doc are the measurements of the new spelling.

## An operator that opens a physical line reports; the join needs a command on the other side

Bash's AND-IF/OR-IF grammar is `command (TERMINATOR command) …`, so an
operator needs a command on **both** sides. Task #367 owned the empty-*right*
half (`cond/parts.rs::dangling_operator`, reading the shared `last_op::walk`
of task #492); task #406 landed the mirror, `cond/parts.rs::empty_left_side`:
an operator that **opens a physical line** (or opens a **part** of a text that
is one) — `echo a` + newline + `&& echo y`, or an operator written as the
first line of an `if`/loop body, a `case` arm, a function body or a `{ …; }`
group — reports `expected command before '&&'` / `'||'` at the house rc 1
where bash stops at rc 2, and the report fires **before** any part of the list
runs, in the pre-pass that already carries #367's arm. The order of the two
arms is load-bearing: `echo a || &&` violates both and is pinned on the
right-side message. Two facts bound the layer:

**The rule is the shared walk, over a text that *is* a physical line.** The
first operator whose left part `is_empty_part` calls blank, with a command
behind it, reports — so the mid-text spellings (`echo a && && echo b`,
`false || && builtin true`, `echo a &&` + newline + `&& echo b`) report too
(bash rc 2).
`tests::run::an_operator_opening_a_part_reports_before_anything_runs` is the
same shape at unit level (report, and nothing ran); the loop's `is_empty_part`
guard answers these rows, and if that loop is ever split, re-derive
`cond.rs`'s equivalence list.

**A text that begins mid-line is the tail of a line whose head another layer
claimed**, so the operator *does* have its command in front of it:
`f() { echo hi; } && echo done` arrives as ` && echo done` (the definer
claimed the definition, task #235) and a here-doc's delimiter/body line
arrives as its own text (tasks #326/#403) — both are bash parity at rc 0,
pinned in
`tests/function_keyword.rs::definition_at_run_start_keeps_the_cond_parts`,
`tests/cond_blocks.rs::definer_with_cond_operators_around_it_splits_the_list`
and
`tests/heredoc.rs::a_heredoc_delimiter_word_below_a_line_opening_ampersand_keeps_its_owner_468`.
That is why the rule keys on the text's own position (`text.start.column == 1`
in `cond.rs`): the position is the only carrier of "this text *is* a physical
line", and `unsafe/sys/src/importedstr/text.rs::subslice` computes it per
segment. A text that is **only** an operator has a blank side on both ends,
and each rule declines it — the shape stays the deferral's; the two halves are
pinned at this granularity in
`cond/tests.rs::an_operator_that_opens_the_text_is_the_report_s` and
`cond/tests.rs::a_command_behind_the_operator_keeps_the_rule_off`.

The comment boundary **moved**: a `#` line inside a block body no longer keeps
the answer the #296 scan rule gave it, because the parse layer reads comment
text only up to its newline, so the body the cond layer is handed opens with
the operator — `if :; then` + `#c` + `&& echo y` + `fi` reports now, on bash's
side (rc 2). Flip list, each renamed to the rule that owns it: the
line-initial row of `midrun_adjacent_shapes_stay_measured_divergences` and the
#406 row of `a_comment_at_a_block_edge_keeps_the_filed_divergences`. The
family lives in
`tests/cond_blocks.rs::an_operator_that_opens_a_physical_line_reports` with
its boundaries in `the_operator_that_opens_a_line_keeps_its_boundaries`; the
pipe neighbours (the pipe rule owns those reports, this rule never reaches
them) are in `tests/pipeline.rs`, the interactive shape — the report fires on
the line-initial line and the session reads on to the REPL's own end-of-input
answer — in `tests/repl.rs`, and README "Pipelines and lists" plus
POSIX_COMPATIBILITY's newline paragraph state the rule.

## An optional grammar slot is not the empty one (task #416)

POSIX #2.9.1 writes the `for` clause as
`for name [in compound-list] [newline_list] do …`, and bash implements the
brackets: a clause with no `in` iterates the **positional parameters** — one
word per parameter, verbatim, the words `"$@"` expands to, and
**no word at all** when none are set (measured against bash 5.3.9). The empty
list written right next to it, `for name in; do`, iterates **zero** times —
that neighbour is what makes the rule: both rows reach the run layer with an
empty `words`, so the distinction cannot live in the word list. The parse
carries it as a field of the block
(`parse/for_block/types.rs::words_default_to_positional`, read by
`for_run.rs::positional_words`), per
LESSONS: "A condition slice **cuts** the `&`: the job fact travels as a parsed-block field (task #356)".

Synthesizing a `"$@"` word into the parse tree was rejected: it invents a word
with an invented per-byte mask and span list — the invention #269/#321/#336
keep honest for words that *are* in the source text — for a word no script
wrote, every word-form pin would then assert data nobody typed. The run arm is
one clause: clone the deque **out** of the cell, so no borrow is held across
the body run
(LESSONS: "Never hold a ForkCell borrow across a recursive call that re-borrows").

The clause shape belongs to `parse/for_block/head.rs`, which owns the head and
its three errors and answers **before** the closer/body validators (task
#360's gate-order doctrine): a clause with no `in` is `for name` only when the
slot behind the name holds the clause terminator — the same span-gated `;`
test `parse/semi/preceded.rs`'s `Term::Semi` arm makes — so the newline
spelling before `do` is the same clause, and every **word** there (`for i 1
2`, `for i "in"`, `for i &`, a quoted `";"`, a quoted `"do"`) stays
`ExpectedIn`. Task #521's half: POSIX's `newline_list` behind a wordless
clause's name is **optional** and bash accepts it **empty** (`for i do …` runs
at rc 0), so the head's gate accepts the clause keyword `do` there and the
caller searches with `Term::SemiOrEmpty`, which admits the needle **only** in
the first slot behind the clause word. Each half keeps its own span/keyword
gate; the arm is variant-gated, so the `if`/`while`/`until`/`case` rows of the
shared search are untouched. A **second** `do` behind the empty slot is body
data: the row parses and the run layer runs the `do` word (bash rc 2).

The keyword-name family rides the scan's existing rule that nothing behind
`for` scores (task #306): `for in;`, `for fi;`, `for do;`, `for then;` name
the variable and iterate the parameters at bash parity — and task **#522**
completed the family: the block's **own** closer written as the name is the
name too, because the closing-keyword walk starts in the word list's seed, so
`for done;`, `for done do` and `for done in a;` all run at bash parity (the
rule is the #273 entry).

Pins:
`parse/for_block/tests.rs::a_clause_without_in_has_no_words_and_the_default_flag`,
`parse/for_block/tests.rs::a_word_where_the_optional_in_belongs_stays_the_heads_error`,
`parse/for_block/tests.rs::the_in_form_still_distinguishes_an_empty_list`,
`parse/for_block/tests.rs::a_closer_shaped_name_of_a_for_clause_is_the_name`,
`parse/for_block/tests.rs::a_second_do_behind_the_empty_newline_list_is_body_data`,
`parse/semi/preceded/tests.rs::semi_or_empty_admits_the_first_slot_behind_the_clause_word`,
`parse/for_block/tests.rs::an_operator_shaped_name_of_a_wordless_clause_stays_the_name`,
`for_run/tests.rs::a_for_clause_without_in_takes_the_positional_parameters`
and its four neighbours
(`for_run/tests.rs::an_empty_in_list_still_iterates_zero_times` is the flag's
`false` side and the kill for a flipped flag), and
`tests/loops.rs::for_clause_without_in_iterates_the_positional_parameters`
with `tests/loops.rs::the_default_for_list_is_quoted_dollar_at`. README
"Conditionals and loops" states the rule.

## A clause keyword's optional terminator is the closer rule's predecessor set, gated by the keyword's place (task #711)

POSIX #2.9.1 puts a command-list terminator in front of `then`/`elif`/`else`
and `while`/`until`'s `do`, and bash makes that `;` optional
**after a compound command** — the same exception it makes in front of a
block's closing keyword
(LESSONS: "A block's closing keyword has a rule of its own"). `} else` was the
row the closer half never reached: the top-level block scan already found the
whole `if … fi` span, but `parse/semi/preceded.rs::find_preceded_by` looked
for `else`/`elif` behind a `;` or a plain `&` only, so the `then` body came
back as `{ echo a; } else …`, was re-run as a nested script, and reported a
stray `}`.

The rule is two halves read from data that already exists, never a third rule:

- **The predecessor set is task #301's.** `behind_a_compound`
  (`safe/fdshell/src/parse/semi/preceded.rs`) admits exactly
  `is_closer_predecessor` — a `;` byte, the newline token, the plain `&`, or a
  compound command's closer (`fi`, `done`, `esac`, `}`, `)`) — so `} else`,
  `} elif` and a `case`/subshell/definer body behind the clause keyword run at
  bash parity. Sharing the predicate is the point: what counts as a compound
  closer moves the clause row and the closer row together.
- **The gate is the place the clause keyword sits in**, `!Place::Data` — the
  guard `keywords/position.rs::after`'s clause rows already read (LESSONS: "One clause rule, three scorers").
  The predecessor byte alone mis-slices the
  one row that decides the design: `if :; then echo a } else echo b; fi` is bash
  rc 0 printing `} else echo b`, because there the `}` is `echo`'s *word* and the
  `else` behind it is data too. The place is not re-derived:
  `safe/fdshell/src/parse/semi/closing/walk.rs::walk_until` hands its `stop`
  predicate the place **before** the current token is applied — the place the
  token's own word sits in, exactly what `after` reads — captured at the same
  spot the loop already captures the pairing depth for task #309's gate, so
  every caller's predicate keeps its own answer and only the one that reads the
  new argument changes.

Scope limits, each measured: `Term::SemiAmp` only —
`Term::Semi`/`Term::SemiOrEmpty` keep the `;`-only rule, because a `for` word
list is not a compound list and nothing but a terminator may precede its `do`.
`} then` / `} do` stay the accepted rc-1-vs-bash-2 family (those words are not
valid continuations there), and a subshell as a condition (`if (true) then`,
`while (true) do`) is task #316's gap, so those rows are unchanged by this
rule. A body that never runs is never parsed, so
`while false; do { echo a; } do echo b; done` is rc 0 before and after; the
discriminating row is `while true`.

Pins:
`safe/fdshell/src/parse/semi/preceded/tests.rs::a_clause_keyword_behind_a_compound_closer_is_found_in_clause_position`
(the clause row at token 9 and the place-gate `None` — the `None` row is what
holds the gate, so dropping it mis-slices the body instead of failing),
`safe/fdshell/tests/block_closers.rs::a_clause_keyword_behind_a_compound_closer_is_accepted`
(the four task rows at rc 0, the `echo a } else echo b` row printing its
words, and the `} then`/`} do` rows kept as rc-1 parse errors, the loop row
under a bounded child).

## The subshell pair is one rule at two granularities: the `(` operator token and the byte pair rule

Task **#316** landed `( … )` as a real compound following `{ …; }` shape for
shape, and task **#750** finished the migration: a `(` at a **word start** that
is not the `((` pair **is** the control operator — the tokenizer ends the word
and emits `(` as a separator token (`parse/token/step.rs`'s guard, the `)`
twin), so the glued `(echo hi)` and the half-glued `( echo a)` are the compound
at bash's answer. A `(` glued **inside** a word stays a word byte, and that is
the rule's other half, not a gap: it is what keeps the definer's `f()`, the
array literal's `m=(1 2)`, the argument `echo a(1)` and the arithmetic
`(( … ))` their own shapes. The subshell-as-pipeline-stage shape is **#749**.

The pair is then **one rule at two granularities** (LESSONS: "A word-list rule
lives at **two granularities**"). At the **token** level
`parse/subshell_block/closing.rs` counts `opens_with_open_paren` words **or**
the array arm's `open_word` word against `)` words, gated on the walk's block
depth being 0, on the `case`-pattern place and on the definer-pair exclusion.
At the **byte** level `segment/subshell/pair.rs` is the one implementation the
three scorers read — `brace/paren.rs`'s closer scan and the two depth counters
of `cond/boundary.rs` / `cond/boundary/gate.rs`: a bare `(` in command position
opens, **every other bare `(` counts as nesting of the walk** and the `)` that
owes it is data, and a `)` closes only at nesting 0, outside an open keyword
block and not behind a definer pair. The nesting count is what replaces the
closer's old word-start test: the glued closer must close, so the word-model
shapes are told apart by the nesting they owe, not by where their `)` sits.
The `((` pair nests once and its **tail** `)` pays it back — `ScanState`
consumes the region whole, so only the tail comes back to the walk in bare
territory.

Two decisions the split carries: (1) a `((`-prefixed word skips its own `))`
pair at the token level — the arith counter — and nests once at the byte level;
(2) the brace scan's here-doc operator-word jump has **no paren twin**: the
operand walk stops at `)` (`token_word_end`), so the bytes an operator word
covers never contain a paren and the jump cannot move the depth — the site is
deleted rather than allowlisted (CATCHING_MUTANTS rule 24, the same fold as
`segment/subshell/block.rs`'s `statement_end` start). Pins:
`brace/paren/tests.rs`, `segment/subshell/tests.rs`,
`parse/token/tests.rs`, `parse/subshell_block/tests.rs`,
`run/subshell/tests.rs`, `tests/subshell.rs` and `cond/tests.rs` (the body's
operators are not boundaries — the counter's own operators die on the nested
rows, and the glued rows pin the closer that has no word-start test).

## A trailing `&` makes the whole cond list one job: the wrap is the entry's (task #716)

`echo a && echo b &` was two jobs where bash makes one: `cond/units.rs` rode the
plain-`&` flag on the list's **last** part (task #326's design), and every
non-final part ran foreground in the parent — so `x=1 && x=2 &` left the parent
with `x=1`, `if false && true & then …` gated on the short-circuited part's
status and recorded no job, and a group condition's record was the part's text
where bash shows the list. Bash forks the whole list and `$!` is that job's pid;
the residual #705 left open was the family's last piece.

The fix is one wrap at the cond-list entry, the same shape #705 gave the
statement level: `run_cond_list` runs the two parse-error pre-passes in the
parent (bash parses before it forks; #367/#406's reports are parent-side), then
`spawn_list` forks the entry's text and the child re-enters `run_units` with
every part foreground. The per-part `background` plumbing is retired —
`run_units`, `run_list` and `run_part` lost their parameter; `run_one` keeps its
own (the closer-flag join and the parse-level owners for texts that still carry
a `&` byte). The recorded `cmd` text is the whole list's — the scanner strips
the `&`, as every backgrounded statement's record already does.

The blast radius #705 feared (#356's pinned rows) measures **zero** observable
change: every single-part condition is a job where "whole list" and "last part"
are the same job. What moves is measured against bash first: the list's side
effects die with the child (`x=1 && x=2 &` leaves the parent's `x` unset), a
multi-part condition's loop control dies with the child (`while break && true &
do` runs the body to its bound), errexit never touches the parent
(`set -e; true && false & echo after` continues at rc 0), and a malformed
backgrounded list reports from the child — the wrap forks before the parts
parse, so the job is recorded and the parent continues where bash stops at rc 2.
An unterminated quote swallows the `&` as data (the quote region runs to the
line end), so such a list stays foreground and reports in the parent unchanged.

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
`run/async_job/tests.rs` (the `spawn_list` record and child-status pins).

## A word list's opening keyword is found behind the word slot (task #748)

`case in in x) echo p;; esac` measured rc 1 `case: empty word`: searching the
list-opening `in` from the keyword itself reads the **first** `in` — which is
the match word — as the opener, so the word slot comes back empty and the
empty-word guard fires on a slot that holds a word. The opener sits **behind**
the slot: the first keyword match at index ≥ 2, with an index-1 fallback that
keeps the empty-slot family (`case in esac`) as an empty word, not a missing
keyword — an `in` with nothing behind it opens no list. `for`'s head already
encoded the rule (`.skip(2)` after the name slot); `case` now shares it through
one helper (`parse/case_block/literal.rs::opening_in`) that takes the per-site
gate as data, so the #455/#273 mirror property holds structurally, not by a
duplicated search. Pins:
`safe/fdshell/src/parse/case_block/tests.rs`
(`an_in_spelled_match_word_is_the_word_and_the_second_in_opens`),
`safe/fdshell/src/parse/case_block/literal/tests.rs`
(`an_in_spelled_match_word_protects_the_slot_and_the_pattern`),
`safe/fdshell/tests/case.rs` (the `case in in …` rows).

## A definer's body opener is the first `{` or non-filler `(` past the definer words — one search, two granularities (task #802)

bash accepts a **compound command** as the definer body (POSIX's `compound_list`
behind the name), and fdshell's definer gate claimed the body only as a
`{ …; }` brace span: `f() ( echo x ); f` answered
`'f()' is missing its closing '}'` at rc 1 where bash prints `x`. The fix is
**one rule stated twice**, at the two granularities the definer is read at
(LESSONS: "Byte-level definer words must be the tokenizer's tokens"): the body
opener is the first `{` or non-filler `(` past the definer words, the span is
that opener's **own pair machinery** (`brace/block.rs::scan_brace_block` /
`brace/paren.rs::scan_paren_block`), and the redirect-only tail claim behind the
closer is shared by both (`brace.rs::span_end`). The byte-level owner is
`brace/definer_body.rs::span`, the token-level one
`parse/function_block/body_opener.rs::opener` — and the token one has **three**
readers that must not drift (the builder's dispatch, the prefix gate's window,
the name slot's production test), so all three ask the one search
(LESSONS: "One clause rule, three scorers").

Two `(` shapes are **not** openers, and both are measured against the pinned
rows they protect. The `((` arithmetic pair is the arithmetic command's word —
`ScanState::advance` consumes its region whole, so the walk never sees the
pair's second byte, and `f() (( echo x ))` keeps today's unclosed claim. The
`( )` pair is the definer's own **parameter-list filler**
(`keywords/function.rs::filler_paren`): `function f ( ) { … }` is accepted
today, so the search must skip the filler and find the real opener behind it,
and the pair rule's Opener arm must not count it either — a filler `(` counted
as an opener leaves the walk's depth open when the filler's own `)` reads as the
definer pair's (`function f () { … }`), and every later `&&` on the line stops
splitting. The **segment** layer keeps asking `segment/subshell.rs::at_run`
while the **pair rule** counts the definer: folding the definer into `at_run`
would flush `f() ` as a statement and the definition would never be claimed
(task #235's asymmetry, repeated at the paren granularity).

The **stored body's asymmetry is the semantics, not a drift**. The brace arm
stores the text *between* the braces and the call runs it in the current shell;
the paren arm stores the whole `( … )` compound
(`parse/function_block/build_def.rs::paren_arm`) so every call re-runs it
through the subshell arm and **forks**. bash measures it:
`f() ( v=leak; echo $v ); v=outer; f; echo $v` prints `leak` then `outer`,
while the brace twin prints `leak` twice. A future reader must not "normalize"
the two together.

The unclosed fallback splits into **two entries on purpose**.
`brace.rs::scan_function_block` keeps the run-start arm's unclosed claim — that
is what makes `f()` alone answer `'f()' is missing its closing '}'` — while
`brace.rs::scan_definer_body` answers `None` for a bodyless definer word, which
is what the mid-run arm reads: `x && f()` claims no span there, keeps the run's
`;` split and leaves the REPL's continuation flag off, exactly as it did before
the owner existed. One owner, two answers, each pinned.

Pins: `safe/fdshell/src/brace/definer_body/tests.rs` (the span rows, the filler,
the `((` exclusion, the comment arm, the tail claim, the unclosed fallback),
`safe/fdshell/src/parse/function_block/body_opener/tests.rs` (the token search
and its three readers' shapes),
`safe/fdshell/src/segment/subshell/tests.rs::a_definers_body_paren_opens`,
`safe/fdshell/src/cond/tests.rs::a_paren_body_definer_keeps_one_part`,
`safe/fdshell/src/segment/block/midrun/tests.rs::a_pair_led_midrun_definer_skips_its_body_span`
(the pair-led seed), `safe/fdshell/tests/function_keyword.rs` (the acceptance
family, the fork row, the heredoc row, the rejection rows) and
`safe/fdshell/tests/subshell.rs::a_group_body_keeps_its_inner_definer`.

## A run-start definer's span extends to its statement only behind a cond operator

A closed definer whose redirect-claimed tail (LESSONS: "Byte-level definer words must be the tokenizer's tokens") is followed, past a whitespace or `\<newline>` gap, by a bare `&&`/`||` takes its span from `segment/group/span.rs::statement_end` — the group's own statement walk — instead of ending at the closer (task #856). The operator then rides one `Segment::Block` text, and the cond layer gates on the definer's status (0), so `f() { echo a; } || echo no` defines `f` and prints nothing. The gate is the whole rule: with no such operator the span stays closer-plus-redirect-tail byte-for-byte, which is what keeps the define-and-call idiom, the glued-byte resume pin, and the arith-`for` twin (whose span stays redirect-only) intact. A plain `statement_end` call without the gate would swallow the word behind the brace (`f() { :; } echo hi`) and break the idiom; a `cond/units` gate on the previous unit's status would need separator information the unit split discards. Mid-run definers never needed this: their run text already carries the operator tail for the cond layer to re-split. Pins: `brace/statement_end/tests.rs::the_span_extends_over_a_cond_operator_tail` (operator, redirect-then-operator, nested group/subshell, bare `&` and newline declines, `\<newline>` gap), `segment/tests.rs::the_definer_span_claims_its_redirect_tail`, `tests/cond_blocks.rs::definer_with_cond_operators_around_it_splits_the_list` and `tests/cond_blocks.rs::a_paren_body_definer_mirrors_the_brace_form_at_a_pipe_or` (brace and `( … )` spellings).
