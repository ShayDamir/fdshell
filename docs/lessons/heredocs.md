# Heredocs

## A heredoc body is an opaque span — every multi-line byte scanner must skip it

A heredoc body (`cmd <<EOF … EOF`) can contain any bytes, including `;`, `&&`,
`|`, `#`, quotes, `<<`, and keyword-shaped lines (`fi`, `done`, `}`, `;;`).
Every layer that scans multi-line bytes must jump from the heredoc command
line past its last delimiter line, or the body corrupts statement splitting
(`segment.rs`), cond-list splitting (`cond/boundary.rs::next_boundary`), block
keyword depth (`comment.rs::scan_block`), and brace depth
(`brace/block.rs::scan_brace_block`) — four call sites, all fed by the one
shared helper `scan::heredoc::skip`/`skip_region`. A body's bytes never fold
into the caller's quote/substitution state — a body legitimately carries
unbalanced `'`, `"`, backticks and `$( … )`. The same helper feeds the
tokenizer: `token::tokenize_statement` blanks the `body_regions` spans in a
copy before tokenizing, so an *unbalanced* quote in the body cannot raise
`UnbalancedQuote` (the body tokens are discarded anyway — `finish_command`
breaks at the first `;` token, pipeline stages trim at `;` — but the tokenizer
must not *fail* on them).

**One whole-text scan decides what every pre-parse/tokenize pass may see.**
`scan::heredoc::regions.rs` (`body_regions`) is the single place that defines
"opaque body", so widening it fixes every consumer at once and forbids a
second definition of the term. It answers at two granularities, and both must
carry the same rule: the segment layer's `scan::heredoc::line_bodies_for_line`
(regions, not only the span) and the whole-text `body_regions` that the
pre-parse passes and the tokenizer consume. A `;`-terminated command line
claims its body from its **physical line's** end
(`regions.rs::semi_terminated_regions`), one region per `<<` the line writes
in global per-line operator order: a single-line keyword block's arm ends its
command line at `;`, so a newline-gated scan finds no region, the body bytes
tokenize as ordinary words, and in append mode the body travels *inside* the
arm text that `brace_expand`, `alias_expand` and the tokenizer rewrite (`for
x in a; do cat <<T; done` + `{a,b}` + `T` → the measured ` a b` against bash's
`{a,b}`). A rule fixed at one granularity is a divergence at the other
(LESSONS: "A word-list rule lives at **two granularities**" is that lesson at
the word-list layer), which is why `body_regions`' consumers
(`tokenize_statement`, `brace_expand/protect`) inherit the rule rather than
re-implementing it. A `;`-terminated run with no `<<` and a comment-terminated
line keep the "no region" outcome. A missing delimiter line no longer does
(task **#364**): the operator claims the rest of the stream as its region, the
parse layer **accepts** the shape and prints its end-of-file warning, and the
`here-doc: missing terminating delimiter line` error is gone.

The granularity split matters at the cond layer, which must know the
**regions**: a run window that ends on a `;`-terminated operator line (`if
cat <<X; then`) has its bodies on the following lines, which `skip`'s window
rule cannot see. A statement's regions are skipped whole (they never travel
inside its text), while a keyword block's own regions are walked and scanned
for a top-level `&&`/`||` in a **fresh** `ScanState`
(`cond/boundary/body.rs`), because a block's bodies travel inside its text and
the pinned body-operator split
(`tests/heredoc.rs::block_heredoc_cond_run_and_and_in_body_splits_part`) is a
region-internal split. One physical-line anchor: `scan::heredoc::line_start` —
every window+skip pair keys on it, and a second copy of it is where a window
drifts.

The byte-level operator rule (`scan/heredoc::operator_delims`: word-break
before `<<`, not `<<<`, not after `|`, bare form takes the next word) and the
token-level rule (`parse/heredoc::operator.rs::is_operator`) must agree — if
they diverge, the scanned spans and the spec allocation per command/pipeline
stage silently diverge. Opacity runs **both** ways in a region: its operators
split only in block context, and its keyword-shaped *and* comment lines never
reach the block counter, so a `# done` / `# esac` inside a heredoc body region
is inert and the block closes on its real closer
(`tests/heredoc.rs::comment_block_closer_in_a_heredoc_body_region_is_inert`,
bash parity); the same comment in the block's **own** body line is inert too,
because the words behind `#` are argument position, so `# done` never drops
the counter
(`tests/heredoc.rs::comment_block_closer_in_a_block_body_line_is_inert`).

Two measurements worth repeating. (1) A rule that makes one shape opaque makes
its **neighbours** bash parity in the same commit — measure and pin them, do
not report them as scope creep (at task #311 the brace delimiter
`if true; then cat <<{a,b}; fi`, an unbalanced `'` in a body and the
`<<'Q'`-with-unbalanced-body rows flipped to parity, while the
**terminator**-line rows `cat <<'a <<b'`, `cat <<a\"b` stayed rc 1 — the
terminator entry's own scope). (2) A whole-text scan feeds the parse
tokenizer, so the token list of any text with a `;`-terminated `<<` loses the
body's words: verify that consumers truncating at the closing keyword
(`semi::closing::up_to_closing`) *drop* those tokens rather than reinterpret
them, and run the full suite — the body-shaped `fi`/`done`/`esac`/`;;` rows
are exactly the pins that catch a mis-truncation.

## A heredoc terminator line is structure, not command bytes: blank its syntax, keep its words (task #266)

The delimiter word is a word (task #207), so it may **contain** a `<<`, a `|`,
a substitution, an unbalanced quote — and the terminator line that carries it
travels **inside the statement text** (`cond/part.rs::reconstruct` = the
part's bytes + `\n` + its bodies), so the statement layers used to read it as
command bytes: its own `<<` counted as an operator at both levels
(`scan::heredoc::operator_count` over a part window,
`parse::heredoc::operator_count` over its tokens), the global per-line body
allocation shifted, and its quote byte reached the tokenizer's quote check
(`cat <<a\"b` + body + `a"b` → `unmatched quote`). Rule: a terminator line's
**structure bytes** (POSIX metacharacters, quotes, expansion/escape triggers,
fdshell's `%`, space/tab) are inert for the tokenizer, and its operators are
invisible to a **multi-line** window count — while its **words** and its
**newline** must survive, because every text slice of the block machinery
measures its extent by tokens (`parse/semi.rs::verbatim`, `token_range`) and
the `;` token of the newline is what keeps the statement behind a terminator a
separate statement. Blanking the **whole** line (the obvious design) is
falsified cheaply, and the real regressions are the verbatim-ness families —
`part_text_is_verbatim_in_extension_mode`,
`*_of_a_multi_line_block_stays_verbatim`, `heredoc_in_function_body`,
`heredoc_in_timed_statement_keeps_its_body`,
`a_heredoc_behind_an_ampersand_inside_a_block_prints_both_bodies`,
`comment_block_closer_in_a_heredoc_body_region_is_inert` plus 7
`scan::heredoc::tests::body_regions_*` coordinate pins; the "fix" of
`token_range`/`token_extent` to extend over the terminator is **unsound**,
because it inlines append-mode regions into a condition's text and changes
what bash-parity text the block prints.

The token-level half of the same rule: `tokenize_statement` blanks the heredoc
**body** (`body_regions` spans) but not the **terminating delimiter line**, so
a `cat <<{a,b} … {a,b}` leaves the final `{a,b}` as an ordinary word token
(after the `;` separator the preceding `\n` emits). A pre-parse rewrite that
rebuilds the line from tokens (brace expansion) brace-expands that terminator
into `a b`, so the heredoc's delimiter no longer matches its terminator and
parsing fails with `UnterminatedHeredoc` — even though the *operator*
delimiter `<<{a,b}` was correctly protected. A line-rebuilding pass must
protect every token that is heredoc structure, identified as the token whose
start offset equals a `body_regions` end (the terminator line), not just the
`<<` operator word (`brace_expand/protect::terminator_word`). More generally,
"opaque body" does not imply "opaque structure": anything the scanner leaves
unblanked (the terminator line, separators) still tokenizes and must be
treated as non-word by downstream rewrites.

Three mechanics keep it one rule. (1) **One scan**:
`regions::terminator_spans` is derived from `body_regions` (a region's
`(start, term_start)` → the terminator line is `term_start..terminator_end`),
so the body and its delimiter line cannot drift — the whole-text-scan rule in
the entry above, extended to the delimiter half. The derivation has a
mutant-shaped consequence: the two lists are **not** equivalent, because an
*empty* delimiter line yields a region and **no** span, so
`tokenize_statement`'s `regions.is_empty() && terminators.is_empty()` mask
decision must key on the body regions, and the empty-delimiter shape must stay
pinned (`cat <<''` + `'` + the blank line prints `'`, bash parity —
`parse/token/tests.rs::the_body_of_an_empty_delimiter_line_is_blank_too`,
`tests/heredoc.rs::the_body_of_an_empty_delimiter_line_is_data`; these pins
fail on the `&&`→`||` mutant, verified on the mutated tree in task #577). (2)
**Tokenizer**: `tokenize_statement` blanks the structure bytes
(`is_structural`) of those spans in the copy it tokenizes;
`brace_expand/protect::terminator_word` stays as it was — the two mechanisms
are complementary (`{`/`}` are deliberately *not* in the byte set, because
brace expansion runs on the original text, and blanking a brace would change
the token text that protection matches). (3) **Byte count**:
`scan/heredoc::operator_count_opaque` skips the regions claimed **inside** the
window, and is used by exactly the two call sites whose windows span multiple
lines (`cond/parts.rs::take_bodies`, an arm/cond text;
`segment/block/keyword.rs`'s `k`, a pre-block heredoc's regions precede the
block). The window-subset invariant of `regions.rs` (every counting window is
a sub-window of the physical line's window) is what keeps `segment/line.rs`,
`parse/cond_bodies.rs` and `segment/block/keyword.rs:125` on the plain
`operator_count`: a physical-line-bounded window cannot straddle a claimed
region. The region filter `line_start(line, start.saturating_sub(1)) >= from`
is load-bearing, not a detail: a region claimed by an operator written
**before** the window starts on the window's own line, and its body *covers*
the window's bytes, so subtracting it blinds the count to the block's closer
(`segment/block/keyword/tests.rs::skip_is_bounded_to_the_blocks_physical_line`
is the probe; dropping the filter makes the block skip its closer). The
byte/token agreement rule (the #207/#234 entries) names the pair explicitly:
`operator_count_opaque` ↔ `tokenize_statement`'s terminator blanking — one of
them alone leaves the counts disagreeing, which is why a token-level-only
design is not a fix.

Two build facts. `sites` was widened to `pub(crate)` and reused **unchanged**
by the new count rather than refactoring `ops.rs`, because LESSONS used to
record four accepted-equivalent mutants of `scan/heredoc/ops.rs` (and three of
`lines.rs`) with their proofs, and named the gate that kept them honest (a
focused `--iterate` run reporting **only recorded equivalents** as misses);
task #513 resolved all seven by writing their sites operator-free, and the
gate now reports exactly one accepted equivalent — the comment-skip arm
re-derived on the rewritten body (resolved by task #525, item 3). And the new
count lives in its own module `scan/heredoc/opaque.rs`: the same 31 lines
inside `ops.rs` measured **98 tokei LoC**, over the 90-line cap, so the module
split is the complexity fix, not a stylistic choice. The walk's
`if end <= pos { continue }` guard is **unreachable by construction** and
stays uncovered (`nix build .#coverage`): `body_regions` yields regions with
strictly increasing starts *and* strictly increasing terminator-line ends (the
scan resumes past each region, and a `;`-terminated line's own regions step
past the previous region's terminator line), so `pos` — a previous span's end
— is always below the next span's end. It is kept as the never-moves-backwards
guard (its mutant `<=`→`>` **is** caught: inverting it skips every span, which
the region-blindness pins see), and recorded so the coverage gap is not chased
(LESSONS: "A guard the window invariant makes unreachable is recorded, not chased").

## The attached-vs-bare delimiter rule is a raw-byte rule, and a pre-parse protection match must allow the line's optional leading bytes
`<<-` (tab stripping) broke two assumptions that both keyed on the *word* the
tokenizer saw, not the raw bytes. (1) `parse/heredoc::operator::attached`
decided attached-vs-bare from the *unquoted* token text
(`t.len() > 2 || end - start > t.len()`), which cannot see the `-` marker
buried in the raw span: a bare `<<-` token read its delimiter as `-` (the
marker byte) instead of taking the next word, so `<<- WORD` and `<<- -`
mis-parsed. The rule must read the raw operator bytes —
`scan::heredoc::op::operator_delim` now returns `(strip, delim)` and feeds
**both** the byte scanner and the token parser through one `Operator`, so the
two levels cannot diverge (the LESSONS.md
"byte-level and token-level rule must agree" trap, made un-recreatable). (2)
`brace_expand::protect::heredoc_terminator_indices` matched the terminator as
the token whose start *equals* a `body_regions` end. A `<<-` terminator line
is tab-indented, so its word starts *after* the tabs and the equality match
failed — the "protect the terminator line" failure in reverse (the terminator
was brace-expanded and the heredoc looked unterminated). The fix relaxes the
match to
"the first token that follows the region end across leading tabs only"
(`terminator_word`); a plain `>=` is wrong, because it would protect a real
statement that follows a *blank* terminator line, which must match nothing —
so the gap must be tabs-only. General rules: a token-text predicate that
decides raw-byte structure (attached vs. bare) must read the raw bytes, not
the unquoted word; and an offset-equality match against a line start must be
widened to exactly the region the structure permits — here, leading tabs only.

## The heredoc "unterminated" search must start at the logical line end, not the run end
The REPL's "is this `<<` run unterminated?" check
(`scan::heredoc::unterminated`) takes a `(run_start, run_end)` and asks
whether the delimiter line has arrived. The tempting `run_end` is
`off + stmt.len()` (the end of the statement from `scan_segments`), but for a
**complete** heredoc the segment's span is the command line *plus* body *plus*
the delimiter line, so `off + stmt.len()` lands past the delimiter and the
search (starting at the run end) finds nothing, reporting a *complete* heredoc
as unterminated (the REPL would read a spurious continuation line). The
run-end must be the command line's **own** terminator — the first `;`/`\n` at
or after `off` (`repl/complete::cmd_line_end`) — which bounds the *operator*
scan only. The delimiter search itself starts at the **logical line** end (the
first unquoted newline at or after the run start, `line_end_after`; the buffer
end when the line is unfinished): since Task #79 a `;`/`&&`/`||` after the
operator does not end the body search — `cat <<EOF ;` is a continuation, not a
hard error, because the body is read after the whole logical line — so keying
the search on the run end (the `;`) would miss the body and report a complete
`cat <<EOF ;\nbody\nEOF` as unterminated.

## A heredoc body is a property of the logical line, not of a contiguous span — split the layers and re-attach

A here-doc's body is not part of the command line's bytes: it sits **after the
whole logical line** (the first unquoted newline), in the order of the line's
`<<` operators, so `cat <<A && cat <<B` reads `A`'s body then `B`'s — and a
body may contain the *other* here-doc's delimiter (the delimiter match is
byte-exact per line, in operator order). No contiguous span contains command
and body in parser order, so no in-span skipping works; the pre-#79 rejection
(`here-doc: missing terminating delimiter line`) was the honest failure of
that assumption. The fix splits the layers: the scanner keeps the bodies as
**separate regions** attached to the statement
(`Segment::Statement { cmd, off, bodies }`, from
`scan::heredoc::line_bodies_for_line` — each region spans the body lines
*plus* the delimiter line and its terminating newline, so a reconstructed
command parses as a contiguous heredoc). The execution layer **re-attaches**
them: `run_cond_list` takes `bodies: &[Vec<u8>]` in global per-line operator
order, each part gets its share (`take_bodies`, count = the part's byte-level
`<<` operator count), and `run_part` reconstructs `cmd bytes + \n + bodies`
before `run_one` — the parse layer never changes. Block conditions travel
through the block text instead: the block span extends past `fi`/`done` **only
when the first body region starts at or after the closing keyword** (a
condition-position heredoc); a body-position heredoc inside the block keeps
the old span. `parse::cond_bodies::condition_bodies` extracts the condition's
bodies from the block text — token offsets are relative to the *full* block
text, so the token-level operator scan must run over the full line, not a
condition subslice. Invariant: bodies are allocated in **global per-line
operator order** — the byte-level count (`operator_count`) and the token-level
layout (`parse::heredoc::operators`) must agree per part, or the allocation
silently shifts (the "byte-level and token-level rule must agree" trap,
extended from one operator word to whole regions). The block's trailing body
data is kept out of block-structure scanning by truncating the token slice at
the closing keyword (`closing_keyword_index`, depth-based).

**Every consumer of a line's body stream first subtracts the operators that
already claimed *that physical line*.** Statements in
`segment/line/flush.rs::flush_line` (`assigned` = the operator count before
the first run), a keyword block in `segment/block/keyword.rs` (claims come
from `parse/cond_bodies.rs::claimed_regions`: the block claims regions
`p..p+k`, `p` = the `<<` written on the block's line *before* the block, `k` =
the count in its command text), a condition in `parse/cond_bodies.rs` (`skip`
= the operators on the condition's own physical line before it), an arm
exactly like a condition (`parse/cond_bodies::claimed_regions` is the
extracted arithmetic, `condition_bodies` its `ShortCStr` view), and
`parse/part_text::part_text` re-attaches them to the arm's text at the four
arm-body sites (`if`'s `then`, an `elif` arm, `parse_else_body`, the
`while`/`until` body). The scanner computes `p` where it is knowable (it has
the physical line, `line_start`, `start`); claimed regions travel as the
segment's `bodies`, so in **append mode** the span stops at the closing
keyword's separator and never swallows a neighbouring statement's text; the
block arm hands the claimed regions to `run_cond_list` as **bodies** and keeps
only its command bytes as the text, i.e. exactly what the statement arm does
(`cond/parts.rs::take_bodies` gives the part that owns the `<<` its own body,
`cond/part.rs::reconstruct` re-attaches it). Inlining the regions into the
block text instead re-splits the appended body on its own `&&` and leaves a
split-off heredoc part bodyless. **Extension mode** (bodies interleaved with
the block's own lines) keeps the forward-only span and carries no regions,
which is why every multi-line shape stays byte-identical. A trailing statement
on the block's physical line continues from the line's start, with
resume/floor following the keyword branch's rule (one shared `new_start` in
`segment/block.rs::open_block`), so it skips the regions the pre-block
statements and the block's operators already claimed — `resume = end + 1` as
the trailing line start is the defect (`cat <<X; f() { echo hi; }; f; cat <<B`
fed `f`/the tail the pre-block statement's whole body region). The `{ …; }`
**group** branch carries its **own** `new_start`/resume pair
(`segment/group.rs::open` with `segment/group/block.rs`), not the shared one,
and it must state the same rule: the resume keeps only the group's own
statement end, and a pre-block region belongs to the **floor** alone (its end
is at/past the physical line's end, so flooring a trailing resume with it
jumps over the line's trailing commands and re-opens the region — task #332,
where `cat <<E; { :; }; echo t` lost `echo t`). A function definition claims
**no** regions of the line's stream because its body is re-scanned from the
span's own bytes (a `;`-terminated heredoc *inside* a single-line body was
task #305), and `flush_line`'s `assigned` counts the span's operators — which
is exactly why the trailing statement's region skips them. Skip counts are
bounded to the physical line that owns the stream: a pre-block statement on an
*earlier* line claims nothing here (`line_start` is always a physical-line
start), which is what keeps the `&`-deferred flush case inert (a
`#`-terminated line defers nothing: #333 made it flush on its own line).

Threading the skip count into the condition as a parameter — the literal
reading of the task — adds a parameter to five shared signatures (`run_one`,
`parse`, `dispatch_keyword`, `tokens_to_if`/`tokens_to_loop`/`parse_elifs`)
and ~40 call sites for a number meaningful to exactly one kind of text;
slicing the region list where it is computed is the same arithmetic with none
of it. The append/extension discriminator is
`regions.first().0 >= token_range(slice).end` — **the same predicate the block
scanner applies at block granularity** (`segment/block/keyword.rs:82`), so it
must stay one rule at both granularities: a copy per call site is where it
starts to drift (LESSONS: "A word-list rule lives at **two granularities**").

Consequences measured against bash 5.3.9, all pinned: an arm's rebuilt text is
self-contained, so a body line that is exactly `fi`/`done`/`else`/`elif` is
body data at arm granularity too; an unrun loop body never parses, so
`while false; do cat <<T; done` + bodies stays silent (rc 0, bash parity); an
arm slice on a line carrying an *earlier* arm's here-doc claims only its own
region (`elif cat <<C; then cat <<T; fi`); and an `&&` written in the
**appended body text** does not re-split the arm's text
(`if true; then cat <<T; fi` + `body && x` + `T` prints `body && x`, rc 0 —
`tests/heredoc.rs::single_line_block_body_heredoc_with_and_in_body_runs_the_body`),
because the block segment delivers its regions as `run_cond_list` bodies
exactly like the arm bodies do. The **#364** closed the former "incomplete
body stream yields no regions" divergence: no first-operator exception — the
operator whose delimiter line never arrived claims the rest of the stream
**and** the parse layer accepts the claim, printing its end-of-file warning —
so `if true; then cat <<T; elif cat <<E; then echo b; fi` + `bodyT` + `T`
prints `bodyT`/`T` at rc 0. The warning **count** stays measured-and-pinned:
bash warns twice, fdshell once (the unrun `elif` arm stays silent), and the
condition-position rule
`condition_bodies_of_an_incomplete_line_stream_take_the_empty_tail` is the
same claim rule at the other granularity. Refactoring `cond_bodies.rs` must
keep its window+skip pair (physical-line anchor;
LESSONS: "A region window and the skip derived from it are one pair")
byte-identical — mutants and killers refer to that pair, not the extraction's
callers. The rule holds at the **nested** granularity too — a block body that
is itself a block has its subslice sliced by the same allocator
(`tests/heredoc.rs::nested_block_body_heredocs_before_condition_and_after_run_in_order`)
and its trace stays the command text
(`tests/xtrace.rs::a_block_heredoc_trace_stays_the_command_text`).

**The split, in one sentence: the allocator claims, the parse layer accepts.**
Claiming is the allocation's whole job — one entry per operator (found region,
end-of-file claim, empty tail), so the window/skip/count arithmetic stays
exact and the claimed body lines never run as commands. Accepting is the parse
layer's: an operator whose delimiter line never arrived **is accepted** — its
body is whatever the claim covers (empty when the stream left nothing) — and
the parse layer prints the end-of-file warning once per operator it decides
for (`warn.rs`, through `crate::io::Stderr`, fdshell's wording, no line
number; a warning never rides the `Report<ParseError>` return channel). The
synthesis of a missing delimiter line retired with the decision, because its
only reason was a parse layer that rejected the shape; `contents()` now
returns each region's own text, and the `found == 0` exception arm retired
with it. Consequences to keep: the diagnostic owner prints only on the
**execution** path (`line_body_contents`, `claimed_line_bodies`,
`parse/cond_bodies` callers) — the tokenizer's `body_regions` and
`brace_expand/protect` must never print — parse-time warnings repeat per loop
iteration (pin single-iteration loops), and a branch that never runs stays
silent where bash, which parses the whole script, warns.

**A run whose own bytes span several physical lines applies the same rule at
the run's granularity** (task #403): each physical line inside the run owns
exactly one body stream and hands its regions out in global per-line operator
order, so a rule fixed at the single-physical-line granularity is a divergence
at the other. The allocation point is
`scan/heredoc/line/span.rs::stream_start` — a window that stops on the line
carrying its operator keeps its own end (byte-identical for every single-line
window, which is what keeps `segment/line/flush.rs::flush_line`'s
`single_line` rule and the window+skip pair of task #138 byte-identical), a
window running past it starts the stream after that line. What the run
attaches is the same append/extension split: regions **past** its end are
re-attached (`scan/heredoc/line/span.rs::run_line_bodies` via
`segment/line/flush.rs::spans_lines`), a region **inside** its bytes is
extension mode — already in the run's text, so nothing is attached and the
parse layer re-derives the allocation from the text; one rule with
`segment/block/claim.rs`, so the branches cannot drift. Consequences measured
against bash 5.3.9, all pinned: the closer search of a multi-line construct
already skips the claimed regions (the same single definition), so a construct
whose closer sits on a region line reports its own shape (rc 1 vs bash rc 2 —
the family in `tests/cond_blocks.rs`), and two operators on two physical lines
of one run get their bodies in global per-line order, swapping output when the
delimiter lines swap (a single-region accident cannot fake that pair). Where a
run's bytes stop being chopped at its opening line, the line behind the closer
is a command again (bash-equal (`false && while :; do cat <<T` + body + `T` +
`done` + `echo tail` prints `tail` at rc 0), and a `&`-deferred flush that
used to swallow region data now matches bash's output
(`tests/heredoc.rs::a_heredoc_delimiter_word_below_a_line_opening_ampersand_keeps_its_owner_468`).

## The `scan/heredoc/ops.rs` walker, its `pipe.rs` arm and the `lines.rs` neighbour: seven families resolved, one accepted equivalent re-derived (task #513)

The `<<` operator scan walks the run with `advance`-driven bounds. Task #513
resolved the seven mutants this entry used to accept as equivalent: each site
is now written with no operator to mutate (rules 18/22/24), so the families
are gone from `--list`, and the focus run
`cargo mutants -f safe/fdshell/src/scan/heredoc/ops.rs -f safe/fdshell/src/scan/heredoc/ops/pipe.rs -f safe/fdshell/src/scan/heredoc/lines.rs`
reports no miss at all since task #525 resolved item 3 — every family on the
list is operator-free or killed, nothing else. Verify with a **focused** run —
this file's build takes ~40 s per mutant, so a big `-j6` sweep over all
changed files scores them as *caught* (the per-mutant timeout expires before
the mutant is tested) — the sweep's count is not the truth for this file.
**The file list is part of the record:** the walker was split, so
`-f …/ops.rs` alone mutates only one of its files, and a gate omitting the
file holding a site reports a clean sweep, not a truthful one (task #318). A
suite that times out under the sweep's own load reports *caught* for
everything, which is why killing the load-flaky tests comes before chasing any
of this.

1. `ops.rs::sites`'s word walk — the old `while i < next` bound was the shield
   (the extra step processed one word-break byte that `advance` classifies
   identically, so no answer could see it; measured green by hand twice, task
   #318). Resolved by task #513: the walk ends through the range's own
   `is_empty` — no operator site (rules 18/24). Its outer twin `while i < to`
   → `i <= to` is **killed**, not equivalent (re-proved by hand): at `i == to`
   the read is `line.get(to)` of the **whole** line — `None` only when the
   window ends the line — and a token byte there (`\n` is one, task #261) sets
   `seen_token`, which is exactly what `ops/tests.rs::window_end_is_exclusive`
   pins (**task #345 rewrote this body** — the `seen_token` flag is gone: the
   site test is `ops.rs::opens_word`, whose run-start arm `run == from` is
   what a window-end `\n` now feeds — the pin kills on the current body too).
   Coordinates drift as the file gains helpers, so re-derive them from the
   loop, not line numbers. The `sites` list is `pub(crate)` and is reused
   **unchanged** for the window-blind count in `scan/heredoc/opaque.rs`. 2.
   `ops/pipe.rs::precedes_pipe`'s `while k > 0` → `k >= 0` (the walk back to
   the `|`) — the equivalence had been unproven since task #345 deleted the
   guard that made the extra `line.get(0)` step unreachable; re-proved by hand
   on the current body (green, task #513). Resolved by writing the walk over
   the exact range `(0..i).rev()` — the byte tests terminate it, the read at
   index 0 answers, and the range carries no operators (rule 18). 3. Resolved
   by task #525 — the comment-skip arm's `i + p + 1` → `i + p * 1` (the site's
   second description is item 3 of the task #276 entry, and its rule-24 shape
   is what resolved it): **the recorded mutant is now the source** — the
   entry's own proof licensed it (the extra iteration touches only the index,
   which converges, `advance` consuming the newline being state-neutral) — and
   the jump is written as a method call
   (`Some(p) => i = i.saturating_add(p),`) so no operator is left at the site
   (rules 22/24): the family — `+`→`*` and its `-` twins at both operands,
   which the focus runs kept scoring as caught — has no site to land on. The
   focused `-j1` run over the five rewritten files reports **no miss** from
   any of the seven resolved sites; its four misses were the pre-existing
   `segment/bg.rs::line_continues` family (drift from task #313's sweep, not a
   registry record). Task #534 closed that family with a pin at the
   predicate's own answer
   (`segment/bg/tests.rs::the_three_cursor_rows_are_pinned_at_their_own_answer`:
   comment behind the `&`, command behind it, the line ending at it — each row
   carries a `<<`): all seven `line_continues` mutants fail a row (two
   function-head, the `amp + 1` pair, `&&`→`||`, both `delete !`). The segment
   face alone cannot see the split (every row keeps its segments under
   `line_continues → true`), so the answer itself is what is pinned (rules
   2/9). What stays from the old entry is its rule: an equivalence argument
   must cover every variable the extra iteration can reach — a flag is as
   load-bearing as the index — and a recorded equivalent on a rewritten body
   is a **new** finding to re-prove by hand. 4. Resolved by task #513 — the
   **three** `scan/heredoc/lines.rs` loop bounds this entry accepted (each
   proven equivalent by applying it and running the whole suite green, twice,
   task #318): `word_span`'s `while k < to` — the extra step reads
   `line.get(k)` past `to`, which is `None`, and `k.saturating_add(1).min(to)`
   clamps to `to`, so a span that runs to the run end ends at the same index;
   `delimiter_span`'s whitespace skip — at `j == to` the body condition reads
   `line.get(to) == None`, which is not a space/tab, so the extra bound is
   never entered; `first_unquoted_newline`'s `while i < line.len()` — at
   `i == line.len()` the newline test fails and `advance` returns `i + 1` with
   the local state left unread (the function returns `None` either way). All
   three now end through the range's own `is_empty` (rules 18/24), bodies and
   clamps unchanged — and the file's one remaining mutant,
   `substitution_span`'s guard `||`→`&&`, was re-pinned at the helper's exact
   value by
   `tests.rs::the_substitution_guard_demands_the_full_dollar_paren_pair` (a
   non-`$` word byte before a `(` with a matching `)` inside the window: the
   guard must fall through, and under the mutant the paren scan jumps the walk
   past the `;`). Item 1's lesson sharpens the *why* the old bounds were safe:
   each body **tests its own condition** at the extra index (`matches!(…)`,
   `!= Some(&q)`) and `word_span` clamps with `.min(to)` — not because
   `line.get(to)` is `None`, since a window's `to` is a real byte of the
   physical line.

## A delimiter word is a word: quote removal strips every quote byte, not one surrounding pair

`<<a'b'c` must delimit `abc`, as bash does (task #207). The delimiter text is
built from **raw line bytes**, so it is the one word the shell does not take
from the tokenizer — and it had its own private quoting rules: `Operator::new`
folded escape pairs with `bytes/fold.rs::fold` (which keeps the quote bytes)
and then a private strip in `scan/heredoc/lines.rs` removed
**one surrounding pair**, so `<<'x'y'z'`, `<<ab'c'`, `<<""Q"x"`, `<<a"b c"d`
kept quote bytes, their terminator lines never matched, and the delimiter's
quoting never reached the body's expand/literal flag. All three rules are now
decided in `Operator::new` (shared by the byte scanner and the token parser,
so the two levels cannot diverge):

1. Quote removal strips **every** `"`/`'` marker byte, in the **same pass**
that folds the escape pairs: an escaped quote is data, and a pass that strips
first cannot tell `<<a\"b`'s escaped quote from a marker (`<<a\"b` delimits
the literal `a"b`, and the pair that produced it is what quotes the word — see
item 2). The machine is one private `fold_impl(raw, keep_quotes)`; `fold`
keeps the bytes, `fold_quotes` applies quote removal and reports `quoted` = a
POSIX **quote operator** was seen.
2. `quoted` is *any* POSIX quote operator in the word, in any position: a
`"`/`'` marker byte (`<<a'b'c` is literal exactly like `<<'abc'`)
**or a folded unquoted `\X` pair** — POSIX XCU 2.3 counts `\` a quote
operator, so `<<E\OF`, `<<\E\O\F` and `<<\$HOME` make the body literal just
like `<<"EOF"` (task #263, which re-pins
`parse/heredoc/tests.rs::layout_escaped_delimiter_folds` to
`expand == false`). The flag is decided in `fold_impl`'s escape arm, on the
pair the pass consumed, **never** by a second scan of the raw word:
`raw.contains(&b'\\')` is a byte-identical private copy of the quoting rule
(the drift trap this file names for tasks #323 and #247) *and* it cannot tell
a `\` inside a `'…'` span from an escape pair (POSIX §2.2.3: a single-quoted
span has no escape pair). A trailing lone `\` escapes nothing, so it is no
pair and quotes nothing (`E\` → `quoted == false`, pinned in
`scan/heredoc/op/tests.rs`). The exception landed with task **#555**: a
`\<newline>` pair the pass **drops** sets no flag — XCU 2.3 counts the pair
that *folds* into a byte, and a dropped pair produces none (measured:
`X=zzz; cat <<a\` + `b` + `$X` + `ab` prints `zzz` and is silent — the joined
word is unquoted, so the body expands; pinned in
`bytes/fold/tests.rs::fold_quotes_drops_a_newline_pair_without_the_flag`). A
quoted body is also verbatim w.r.t. `\<newline>`: `parse/heredoc.rs` gates
`strip_continuations` on the same flag, so flipping it changes the body's
**bytes** as well as its expansion — measure both.
3. The byte-level word span must consume **both** quote kinds:
`scan/heredoc/lines/word.rs::word_span` consumed a `'…'` span whole (added by
#141) and a "…" span byte-by-byte, so `<<'a <<b'` and `<<"a <<b"` cut the word
at the quoted space and counted the inner `<<b` as a **second** operator — the
"byte-level and token-level rules must agree" trap in its pure form. A word
rule written at the byte level is only valid for both quote kinds.

Standing rule, measured today against bash 5.3.9 (this entry shipped it as an
open residual; the superseded task #266 owned it, and task #446 owns it
today): the delimiter word **may contain** a `<<`, and the heredoc
**terminator line is not command bytes** — the pre-parse passes blank the
terminator line's structure bytes, so its own `<<` is heredoc data (the
per-line body allocation stays aligned with the token count:
`operator_count_opaque` counts 2 where the plain `operator_count` sees 3 on
`cat <<'a <<b' <<EOF` + two bodies + `a <<b` + `EOF`), an unbalanced quote
byte on it never reaches the tokenizer's quote check, and its `|` never splits
a pipeline. Both shapes print their body at rc 0, bash parity: `cat <<'a <<b'`
+ body + `a <<b`, and `cat <<a\"b` + body + `a"b` (the escaped-quote delimiter
of rule 1). Pins: `tests/heredoc.rs::a_terminator_line_with_a_chevron_is_data`
(quote, trailing-statement, pipeline and block twins),
`a_terminator_line_with_an_unbalanced_quote_is_data`,
`scan/heredoc/tests.rs::terminator_spans_of_an_unbalanced_quote_delimiter_line`,
`scan/heredoc/opaque/tests.rs::a_window_spanning_a_body_and_its_terminator_blinds_the_terminator_chevron`.
The mechanism is the entry
LESSONS: "A heredoc terminator line is structure, not command bytes"; the
body-line half of the class is #311's, pinned by
`tests/heredoc.rs::single_line_block_body_heredoc_of_a_quoted_delimiter_and_unbalanced_body_is_verbatim`.

Measured boundary of the same entry: the delimiter word's *flag* rule is now
bash-parity, its *word-span* rule is not, and the two must not be conflated.
An escaped whitespace byte inside the word (`<<a\ b`, `<<\ b`, `<<a\<TAB>b`)
and a `\` at the end of the word before the newline (`<<E\`) still diverge —
bash joins the word across the pair (delimiter `a b`, ` b`, `a<TAB>b`, and
`<<E\` joins the next line into `Ezzz` with its EOF warning, rc 0) where
fdshell splits the word at the whitespace byte and reports a parse error at rc
1. `bytes/fold.rs` is not the fix for those rows: the span is built by
`scan/heredoc/lines/word.rs::word_span`/`lines.rs::delimiter_span`, which step
one byte at a time. The owner was task #349 (the flag flip then left every one
of those rows rc 1, unchanged).

**Closed by task #347 for the pair half, and the boundary is narrower now**
(measured against bash 5.3.9): `word_span` consumes an unquoted `\X` pair
whole, so the escaped-whitespace rows are bash parity — `cat <<a\ b`, `<<\ b`,
`<<a\<TAB>b`, `<<a\;b`, `<<a\|b`, `<<a\)`, `<<\;`, `<<\|`, their `<<-` and
io-number twins, and `X=v; cat <<a\ b` + `$X` (the pair quotes the body) all
print their body at rc 0. The **`\` at the end of the word** member is
narrowed but not closed: the tokenizer's continuation join (`<<E\` + `zzz` →
the word `Ezzz`, `<<a\` + `a\` → `aa\` — the pinned script's last line has no
final newline, so bash's trailing lone `\` keeps its backslash; give that line
a newline and the pair joins and the word is `aa`) is decided by task **#489**
and landed with task **#555**, in
`tests/heredoc.rs::an_escaped_delimiter_word_at_the_line_end_keeps_its_owners`
— since task **#364** both shells run these rows at rc 0 with an end-of-file
warning, so only the word text (and the warning count it produces) stays with
#489. #349's remaining scope was that join (its pair half landed in #347); the
pins are `scan/heredoc/tests.rs::skip_escaped_delimiter_word_is_one_word` and
`parse/heredoc/tests.rs::escaped_delimiter_words_fold_the_same_at_both_levels`.

**The join's owner, decided on #489's measurements (the arm landed in #555)**:
it belongs to the folding machine the delimiter word already shares —
`bytes/fold/raw.rs::fold_impl`'s escape-pair arm — not to a pre-region-scan
text pass and not to `parse/heredoc/strip.rs`. The arm landed as planned (task
#555): a new branch after the two quote-toggle arms, gated on `!single` (POSIX
§2.2.3 — a `'…'` span has no escape pair), dropping **both** bytes of a
`\`+newline pair inside double quotes as well as outside, the same arm
`parse/quotes.rs` runs, and setting no quote flag (the measured exception is
in rule 2 above). The word text decides both the warning *and* the
delimiter-line match, and both come from `Operator::new` → `fold_quotes` →
`fold_impl`, the machine this entry names as shared by the byte scanner and
the token parser; the rule decided anywhere else is a private copy of the
folding rule (the #323/#247 drift trap). The word **walk** is already right at
both levels (`scan/advance.rs` consumes a `\X` pair whole,
`parse/token/escape.rs::read_escape` keeps the pair in the word text), only
the pair's **fold** is the odd one out — and it must agree with the house's
own substitution pass for the same word (`substitute/arg/escape.rs::unquoted`
drops a `\<newline>` pair). A join *before* the region scan is not available
at the byte level: the windows end at the newline by construction and
`word_span` clips a pair to `to` (pinned by
`scan/heredoc/tests.rs::delimiter_span_clips_a_trailing_escape_pair_to_the_window`,
load-bearing for the window/subset invariant of `scan/heredoc/regions.rs`), so
the byte level's raw word stays clipped and the text rule is where the join
can live. The body side already implements the rule and is at parity
(`strip_continuations`, pinned by
`tests/heredoc.rs::heredoc_body_line_continuation_joins_the_lines` and
`heredoc_body_pairs_backslashes_left_to_right`), so the word side was the
missing half; the control row proves the rule is about the pair and not the
newline — POSIX gives a `'…'` span no escape pair, and `cat <<'a\` + newline +
`b'` is parity today. `bytes/fold.rs::fold_mask` (the `>a\` + `b` redirect
target — bash writes `ab`, fdshell a file named `a` + newline + `b` — the
`command`/`builtin` name fold, the replacer) **took the arm** (#555, decided
once): it is mask-blind, because a single-quoted span's literal backslash
reaches the word text as the encoded `\\` pair, so a `\`+newline pair reaching
this arm is the tokenizer's own escape pair — the same reasoning as
`substitute/arg/escape.rs::unquoted`, which drops the pair regardless of the
mask state. The five surfaces it feeds move to bash parity, pinned by
`tests/backslash.rs::escaped_newline_joins_the_word_on_the_mask_surfaces`
(word 0, `builtin`, `command`, `exec`, the redirect target, and the
single-quote control that must stay parity).

## "Closed" is the block text's completeness, not its body stream's — the REPL check applies the unterminated rule to closed blocks too (task #322)
`repl/complete.rs::blocks_or_heredoc_open` decided "keep reading" from open
blocks (`Segment::Block { closed: false }`) and unterminated **statement**
runs only, so a single-line keyword block that closed on its own line
(`for x in a; do cat <<T; done`) reported complete and ran before any body
line existed: the delimiter error plus the body lines executed as ordinary
statements, where bash attaches the body and prints it. The fix is one arm:
`closed: true` +
`heredoc::unterminated(line, block_start, cmd_line_end(line, end_pos))` keeps
the prompt reading. Three boundaries make the arm correct rather than merely
more conservative. (1)
*Window vs search split, the #319 rule at block granularity*: the window
bounds the **operator scan** to the block's own span extended to its command
line's terminator (`cmd_line_end(line, end_pos)` — the first `;`/`\n` at/after
the closer, so a trailing `; cat <<A` is claimed by its own Statement arm, not
by the block), while the delimiter search starts at
`line_end_after(block_start)` — the physical line's end — exactly like the
statement arm. (2)
*A bare `<<` in a closed block is a hard error, not a continuation*:
`unterminated` answers `false` when `operator_delims` finds no delimiter word,
so `if true; then cat <<; fi` reports at once, mirroring the pinned statement
rule. (3) *A closed block whose bodies arrived stays complete*: the regions
resolve, the arm does not fire, and `{ cat <<EOF\nhi\nEOF\n; }`, the
quoted-delimiter pins and the function/group open-and-close pins stay green —
any flip there is a bug in the arm. Over-approximation
("ask for one more line") is the safe direction: it is exactly bash's PS2 for
these shapes, and EOF always breaks the loop and executes the buffer
(`eof_mid_heredoc_executes_buffer`), so over-prompting cannot hang. Uniformity
is free: every `Segment::Block` gets the arm — all six keyword arm sites,
groups, and function bodies; groups **buffer** at the prompt now
(`{ cat <<T; }` reads its body lines) and runs the buffer with the body
attached — `{ cat <<T; }` + `{a,b}` + `T` prints `{a,b}` at the prompt, pinned
in the parity family `tests/repl.rs::single_line_block_heredoc_spans_lines`
(task #315 closed the script-layer group gap, so the prompt and the parse
layer agree). The elif-at-EOF row is the same rule as
`condition_bodies_of_an_incomplete_line_stream_take_the_empty_tail` seen from the
prompt: an incomplete body stream yields regions (whose claims cover the body
lines), the buffer executes and prints `{a,b}`/`T` with the end-of-file
warning at rc 0 — **parity** with bash, pinned by
`tests/repl.rs::closed_block_heredoc_prompt_reaches_parity`.
`repl/trailing.rs` needs nothing: it walks `skip_region` for
quote/substitution state and is not a `body_regions` consumer — #311's opacity
inheritance reaches it through the shared scanners, not through this arm. Rule
(the #311 one-opacity-rule at prompt granularity): a construct is complete
only when its **body stream** is complete; a closer closes the block's text,
never its bodies, so every completeness check that knows a block is closed
must also ask `unterminated` about the block's own runs.

## The delimiter word is structure for the byte walk too: its region is one unit, and the pair that differs only in quote bytes is the detector (task #372)

`cat <<$(x)` + `body` + `$(x)` + `echo after` prints `body` and `after` at rc
0 (bash 5.3.9), so a `$( … )` / `$(( … ))` region opened
**on the delimiter word** is one word for the byte walk:
`safe/fdshell/src/scan/heredoc/lines/word.rs::word_span` consumes it whole
through the shared paren scan, exactly as it consumes a quoted region
(LESSONS: "A quoted region is a unit for *every* byte scanner"). Before that,
the walk stepped byte at a time and stopped at the `)` closing the region, so
the word read as `$(x`, its own terminator line could never match, and
everything from the terminator's newline onward was dropped — the tail after
the terminator never ran (`set -x` shows the here-doc command run and the
script end). An unbalanced region is not a region: the walk falls back to byte
at a time, so `cat <<$` delimits a lone `$`. The arm where the scan finds no
closer inside the window is a **guard** no input reaches — a here-doc word
whose `$( ` is never closed is a parse error in both shells (bash
`unexpected EOF while looking for matching ')'`, fdshell `unexpected end of
input`) — so it is unpinned on purpose.

The block half of the same shape: extension mode must own the **whole**
terminator line. `safe/fdshell/src/parse/part_text.rs::owned_span` widens the
verbatim span to the end of every terminator line it reaches, because a
terminator whose word sits mid-line leaves its tail bytes behind every token —
on `master` the arm text stopped at the surviving word `x`, the block never
saw its closer, and the group / definer / `if` / `case` rows reported a
missing closer where bash prints the body. The newline behind the terminator
stays out of the slice exactly as it does on a plain-word terminator (the `;`
it tokenizes as drops out of the body), so the `end.max(reach)` guard is
load-bearing, not a clamp.

The detector is the pair differing **only in the quote bytes** of the
delimiter word — the quoted `cat <<'$(x)'` (the quote rule already consumed
the word whole: parity) beside the unquoted `cat <<$(x)` (the divergence). Pin
both operator counts on the shape whose word blanks to nothing for the
tokenizer (`cat <<$`): the byte walk still counts the operator there, so a
design that blanks a word for the tokenizer changes every rule reading the
word text/mask and the counts part company (the byte/token agreement rule,
LESSONS: "A heredoc terminator line is structure, not command bytes").

Pins:
`scan/heredoc/tests.rs::a_substitution_region_on_the_delimiter_word_is_one_word`,
`parse/token/tests.rs::the_substitution_delimiter_word_pair_differs_only_in_its_quotes`,
`parse/part_text/tests.rs::extension_mode_owns_a_terminator_line_whose_word_sits_mid_line`,
`parse/heredoc/tests.rs::operator_count_byte_and_token_levels_agree`,
`tests/heredoc.rs::a_delimiter_word_with_a_substitution_region_keeps_the_tail`,
`tests/heredoc.rs::the_substitution_word_family_keeps_its_parity_controls`.

## A brace-shaped here-doc delimiter word is structure at the brace rules (task #432)

A word that is **here-doc structure** — an operator's operand word (attached
`<<}` / `<<{`, bare `<< }` / `<< {`) and a word whose span starts inside a
terminator line — is never brace syntax. It stays a **token** (task #266: the
verbatim families measure their text slices by tokens), so the rule is a gate
on **scoring**, never on tokenizing, and never on the place transitions —
those apply to every word, scored or not
(LESSONS: "One clause rule, three scorers").

The rule lives at both granularities the brace machinery has, once each:

- **Byte scan** (`brace/block.rs`, shared by the definer and group spans): a
here-doc
  operator's word — the operator bytes **plus** its operand word — is one
unit,
  so no brace byte inside it moves the depth. The helper is
  `scan/heredoc/op/word.rs::word_with_operand_end` and it asks the owners
  (`span_operator`, `operator_delim`, `attached`, `lines::word_span`) instead
of
  re-deriving their quote/escape/`$( … )` decisions (LESSONS task #324). A
  **quoted** operand is handed back: the helper answers `None` and the scan's
own
  quote state owns it, because a quoted brace word is word data.
- **Token walk** (`parse/semi/closing`): a word at a here-doc-structure index
—
  the operator's delimiter word, or a word inside a `terminator_spans` span
(tabs
  included, so the `<<-` form is covered) — never scores. The set is built
once
  per walk from the two owners,
`parse/heredoc/operator.rs::delimiter_token_indices`
  and `scan::heredoc::terminator_spans` — exactly what `brace_expand/protect`
  protects, for the same reason.

Braces are gated by the place rule for ordinary words (**#189**), and the
detector of that rule is a **pair that differs only in the operand's shape**:
a `}`-shaped operand must not close the block, a `{`-shaped operand must not
open it, at both spellings. The definer and the group are the only builders
whose closer is a brace word, so they are the only builders the rule can reach
— which is why the definer **moved onto the shared walk** (its private
`rposition` search is gone; the walk is seeded with `Closer::Brace` and starts
just after the `{` word) instead of gating its own search.

The **keyword blocks need nothing**: their closers are gated keyword words, so
a brace-shaped delimiter word is an argument there —
`if cat <<}; then echo t; fi` + `}`, the `while` and `case` twins, and the
bare `if cat << }; …` twin are parity.

Pins:
`tests/heredoc.rs::a_brace_shaped_delimiter_word_of_a_function_body_is_structure`
and
`tests/heredoc.rs::a_brace_shaped_delimiter_word_of_a_group_body_is_structure`
(the matrices, every row bash parity; the `;`-terminated rows print through
the end-of-file claim in fdshell's wording);
`brace/tests.rs::a_glued_operator_word_moves_no_brace_depth`,
`brace/tests.rs::a_bare_operator_word_moves_no_brace_depth`,
`brace/tests.rs::a_quoted_operand_stays_with_the_quote_state`,
`parse/semi/closing/tests.rs::a_heredoc_structure_word_never_scores`. Two
existing pins moved here from the divergence lists they carried:
`tests/heredoc.rs::function_body_heredoc_shapes_that_stay_divergent` and
`tests/heredoc.rs::group_body_heredoc_divergences_keep_their_owners`.
