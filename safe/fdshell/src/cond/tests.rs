//! Tests for the cond-list body assignment, the group-depth boundary scan, and the
//! operator that ends a text with no command behind it.

use super::boundary::next_boundary;
use super::parts::{dangling_operator, empty_left_side, skip_to_or, take_bodies};
use crate::scan::ScanState;
use alloc::vec;
use sys::ShortCStr;

/// `next_boundary` from the start of `line`.
fn boundary_of(line: &[u8]) -> (usize, bool) {
    next_boundary(line, 0, &mut ScanState::new())
}

/// `next_boundary` from `i` — the resume point `run_cond_list` uses after it
/// takes the part that ends at the previous boundary.
fn boundary_from(line: &[u8], i: usize) -> (usize, bool) {
    next_boundary(line, i, &mut ScanState::new())
}

/// A `{ …; }` group is opaque: an `&&` inside the body belongs to the body, and
/// the split is the `&&` **after** the closing brace.
#[test]
fn operator_inside_a_group_body_is_not_a_boundary() {
    // `{ echo a && echo b; } && echo c` — the first `&&` (9) is inside the body,
    // the split is the operator at 22.
    assert_eq!(boundary_of(b"{ echo a && echo b; } && echo c"), (22, false));
    // A body `&&` with no operator after the group: no split.
    assert_eq!(boundary_of(b"{ echo a && echo b; }"), (21, false));
    // After `;` the run restarts, so the group after it is counted.
    assert_eq!(boundary_of(b"echo a; { echo b; } && echo c"), (20, false));
    // Two groups as cond-list parts: the split is the `&&` between them.
    assert_eq!(boundary_of(b"{ echo a; } && { echo b; }"), (12, false));
    // Task #402: the second part's group is a brace at the very end of input —
    // bash buffers the shape and running it with `echo b` on the next line
    // prints `a`, `b`; the split is the `&&` at 7 as on every other row.
    assert_eq!(boundary_of(b"echo a && {"), (7, false));
    // A group inside `$( … )` is the substitution's own text: the top-level
    // `&&` after the closing `)` (22) splits.
    assert_eq!(boundary_of(b"echo $( { echo a; } ) && echo c"), (22, false));
}

/// A `( … )` subshell is opaque the same way (task #316): the parens are
/// counted with the segment scan's command-position rule, and the split is the
/// operator **after** the closing paren. The nested rows kill the counter's
/// own operators: a mutated `+=`/`run_start`/closer-conjunct moves the inner
/// `&&` to a split point the correct depth hides.
#[test]
fn operator_inside_a_subshell_body_is_not_a_boundary() {
    // `( echo a && echo b ) && echo c` — the first `&&` (9) is inside the
    // body, the split is the operator at 21.
    assert_eq!(boundary_of(b"( echo a && echo b ) && echo c"), (21, false));
    // A nested subshell: the inner `)` closes the inner pair, so the body's
    // `&&` stays hidden and the split is the last operator (25).
    assert_eq!(
        boundary_of(b"( ( echo a ) && echo b ) && echo c"),
        (25, false)
    );
    // A body `&&` with no operator after the subshell: no split.
    assert_eq!(boundary_of(b"( echo a && echo b )"), (20, false));
    // After `;` the run restarts, so the subshell after it is counted.
    assert_eq!(boundary_of(b"echo a; ( echo b ) && echo c"), (19, false));
    // The `)` glued behind a word is the inner construct's (a `case` clause's,
    // an array's): the pair rule's nesting count keeps the depth up and the
    // split stays at the last operator.
    assert_eq!(boundary_of(b"( m=(1) && echo b ) && echo c"), (20, false));
    // The glued spelling (task #750): the `(` is the operator and the `)`
    // closes it with no word-start test, so the body's `&&` stays hidden and
    // the split is the operator behind the closer.
    assert_eq!(boundary_of(b"(echo a) && echo b"), (9, false));
    assert_eq!(boundary_of(b"(echo a && echo b) && echo c"), (19, false));
    assert_eq!(boundary_of(b"(echo a || echo b) && echo c"), (19, false));
    // A `case` written inside the subshell is what keeps the closer a data
    // byte: the arm's `)` is the block's, so the subshell's depth stays up
    // until its own `)`, and the `&&` inside the arm is never a split point.
    // The run restart the opener writes is load-bearing here — read from the
    // `(` itself instead of just past it, the `case` never scores, the pairing
    // stays empty, the arm's `)` closes the subshell and the arm's own `&&`
    // splits (bash runs `a`, `b`, `c` here).
    assert_eq!(
        boundary_of(b"( case x in x) echo a && echo b;; esac ) && echo c"),
        (41, false)
    );
}

/// A `}` that closes nothing must clamp the depth at 0: a negative depth would
/// disable the split test for every later `&&` / `||` in the line, swallowing
/// the operator into the command's arguments.
#[test]
fn stray_closer_clamps_the_depth_at_zero() {
    // `echo x} && echo y` — the `}` at 6 closes nothing; the split is the `&&` at 8.
    assert_eq!(boundary_of(b"echo x} && echo y"), (8, false));
    assert_eq!(boundary_of(b"echo -n x} && echo y"), (11, false));
    // A brace-expansion word ends with `}`: the split stays at the `&&`.
    assert_eq!(boundary_of(b"echo {a,b} && echo ok"), (11, false));
    assert_eq!(boundary_of(b"echo {1..3} && echo ok"), (12, false));
    // Several stray closers keep the depth at 0.
    assert_eq!(boundary_of(b"echo }}} && echo y"), (9, false));
}

/// A `{` in an argument position is word data, not a group opener: the depth
/// stays 0 and the `&&` / `||` splits as it does in bash. The same clause-position
/// rule the segment scanner uses (`group_at_run`) governs the counter.
#[test]
fn brace_in_argument_position_is_not_a_group() {
    // `echo { && echo b` — the brace at 5 is an argument; split at the `&&` (7).
    assert_eq!(boundary_of(b"echo { && echo b"), (7, false));
    assert_eq!(boundary_of(b"echo x{ && echo y"), (8, false));
    assert_eq!(boundary_of(b"echo {{ && echo b"), (8, false));
    assert_eq!(boundary_of(b"echo { || echo b"), (7, true));
    // After `;` the run restarts, and the brace is still an argument.
    assert_eq!(boundary_of(b"x=1; echo { && echo $x"), (12, false));
    // A brace glued to a word (brace expansion) is not an opener.
    assert_eq!(boundary_of(b"echo a{b && echo c"), (9, false));
    // Task #402: the byte rule now counts end of input as a boundary, so an
    // **argument** brace written last must still be word data — the `&&` at 7
    // splits and bash prints `a` and `{` (measured); the caller's run rule is
    // what keeps this brace a word (`group_at_run` answers `None` on it).
    assert_eq!(boundary_of(b"echo a && echo {"), (7, false));
}

/// `take_bodies` assigns the next `n` body bytes to a part with `n` operators.
#[test]
fn take_bodies_assigns_by_operator_count() {
    let line = b"cat <<A && cat <<B";
    let bodies = vec![vec![b'a'], vec![b'b']];
    let mut idx = 0;
    // First part: `cat <<A ` (0..8, the `&&` is at 8..10).
    let first = take_bodies(line, 0, 8, &bodies, &mut idx);
    assert_eq!(first, vec![vec![b'a']]);
    assert_eq!(idx, 1);
    // Second part: ` cat <<B` (10..18, end of line).
    let second = take_bodies(line, 10, 18, &bodies, &mut idx);
    assert_eq!(second, vec![vec![b'b']]);
    assert_eq!(idx, 2);
}

/// A part with no operators gets no body bytes.
#[test]
fn take_bodies_no_operators_gets_none() {
    let line = b"echo hello";
    let bodies = vec![vec![b'a']];
    let mut idx = 0;
    let out = take_bodies(line, 0, 10, &bodies, &mut idx);
    assert!(out.is_empty());
    assert_eq!(idx, 0);
}

// Task #130: `&&` / `||` inside a quoted `$( … )` / `${ … }` / backtick region
// is region content, not a cond-list operator: the split is the operator
// written outside the quotes.
#[test]
fn operator_inside_a_quoted_region_is_not_a_boundary() {
    // `echo "$(printf "a && b")" && echo ok` — inner `&&` at 18, split at 26.
    assert_eq!(
        boundary_of(b"echo \"$(printf \"a && b\")\" && echo ok"),
        (26, false)
    );
    // No operator outside the quotes: the whole line is one cond-list part.
    assert_eq!(boundary_of(b"echo \"$(printf \"a && b\")\""), (25, false));
    // `${ … }` region: `||` at 14 is data, the split is the `||` at 22.
    assert_eq!(
        boundary_of(b"echo \"${u:-\"a || b\"}\" || echo ok"),
        (22, true)
    );
    // Backtick region: `&&` at 17 is data, the split is the `&&` at 25.
    assert_eq!(
        boundary_of(b"echo \"`printf \"a && b\"`\" && echo ok"),
        (25, false)
    );
    // A nested region keeps the same rule: the split is the outer `&&` at 36.
    assert_eq!(
        boundary_of(b"echo \"$(echo \"$(printf \"x && y\")\")\" && echo ok"),
        (36, false)
    );
    // A `;` inside a quoted region does not end the run either: the split after
    // it is the unquoted `&&` at 32.
    assert_eq!(
        boundary_of(b"echo \"$(printf \"a; b\")\"; echo x && echo y"),
        (32, false)
    );
}

// Task #137: keyword-block texts. Inside a block the operator is the block's
// own cond list, so the outer scan finds no boundary; the group rule, the quoted
// regions and the heredoc window keep working around it (the block arm's own
// shapes are pinned in `cond/boundary/block/tests.rs`).
#[test]
fn block_texts_leave_the_outer_scan_no_boundary() {
    // A block inside a group: the split is the group's own trailing `&&` (35).
    assert_eq!(
        boundary_of(b"{ while c && c; do b && c; done; } && echo d"),
        (35, false)
    );
    // A group inside a block condition: the block rule covers the whole text.
    let block = b"while { true; } && { true; }; do echo hi; done";
    assert_eq!(boundary_of(&block[..]), (block.len(), false));
    // A quoted region inside a block body, with an operator written after the
    // block: the split is the trailing `&&` (44) — never the one inside the
    // quotes, and never one inside the block text.
    assert_eq!(
        boundary_of(b"if true; then echo \"$(printf \"a && b\")\"; fi && echo c"),
        (44, false)
    );
    // A multi-line block body: the `&&` on the body's line is inside the block.
    let multi = b"while true; do\n  false && echo a\n  break\ndone";
    assert_eq!(boundary_of(&multi[..]), (multi.len(), false));
}

/// A `'…'` span is opaque (task #141): `echo 'a && b'` is one cond-list part,
/// and the split is the operator written outside the quotes. Bash's split of
/// `echo 'a && b' && echo ok` is the `&&` at 14.
#[test]
fn operator_inside_a_single_quote_is_not_a_boundary() {
    assert_eq!(boundary_of(b"echo 'a && b'"), (13, false), "one part");
    assert_eq!(boundary_of(b"echo 'a && b' && echo ok"), (14, false));
    assert_eq!(boundary_of(b"echo 'a || b' || echo ok"), (14, true));
    // The run resets at a `;`/newline, and a `;` inside a span is not one:
    // `echo 'a; b' && echo c` splits at the `&&` (12), not at the `;`.
    assert_eq!(boundary_of(b"echo 'a; b' && echo c"), (12, false));
}

/// A keyword written inside a `'…'` span opens no block, so the cond-list
/// operators written after it stay top-level (`echo 'a if b' && echo c`).
#[test]
fn keyword_inside_a_single_quote_opens_no_block() {
    assert_eq!(boundary_of(b"echo 'a if b' && echo c"), (14, false));
    assert_eq!(boundary_of(b"echo 'if' fi && echo c"), (13, false));
}

/// Task #232: a run reset (`;` / newline) is also a word reset, so a closing
/// keyword written at the start of a physical line is scored: the block depth
/// returns to 0 and the operator written after the block splits the list,
/// gated by the block's status (bash's rule). The indented variant (the
/// closer's word start was already visible) keeps working.
#[test]
fn line_start_closer_scores_the_blocks_trailing_operator() {
    // `… done && echo x` at a line start: the split is the `&&` (30).
    assert_eq!(
        boundary_of(b"while :; do\necho a\nbreak\ndone && echo x"),
        (30, false)
    );
    // The same block indented: the split is the `&&` (33).
    assert_eq!(
        boundary_of(b"while :; do\n echo a\n break\n done && echo x"),
        (33, false)
    );
    // The `if` twin: `… fi && echo y` at a line start — the split is (24).
    assert_eq!(
        boundary_of(b"if true; then\necho b\nfi && echo y"),
        (24, false)
    );
    // A nested multi-line block in a body (a heredoc-free text): the nested
    // `fi` scores inside the block, its trailing `&&` is the body's own
    // operator, and the whole text stays one part (LESSONS #137 gate 3).
    let multi = b"while :; do\nif true; then echo t; fi && echo x\nbreak\ndone";
    assert_eq!(boundary_of(&multi[..]), (multi.len(), false));
}

/// The word-start bookkeeping after a run reset keeps the gates: a stray
/// closer at a line start clamps the depth at 0 (never hides the operator),
/// and a keyword-shaped word in an argument position is still word data —
/// the command-position rule of `block::word_delta` applies at line starts
/// exactly as it does mid-line.
#[test]
fn line_start_words_keep_the_closer_and_argument_gates() {
    // A stray `done` at a line start clamps at 0: the `&&` (10) splits.
    assert_eq!(boundary_of(b"echo done\n&& echo b"), (10, false));
    // A stray closer at a line start is scored and clamped (11 splits).
    assert_eq!(boundary_of(b"echo if\nfi && echo b"), (11, false));
    // A keyword-shaped argument on the first line stays word data; the second
    // line starts a fresh run and its `&&` (13) splits.
    assert_eq!(boundary_of(b"echo if\ntrue && echo b"), (13, false));
    // A mid-run `<<` with a body: the split is the operator written before
    // the body (8). From the resume (10) the run window is anchored at the
    // physical line start (task #234), so the region is recognized and
    // skipped whole — on this text, which carries its body bytes inline, the
    // body's `&&` no longer splits (one part). Real statement runs hand
    // `run_cond_list` the command bytes only (the regions travel as
    // `bodies`), so their split at 8 is unchanged — pinned by
    // `tests/cond_blocks.rs::mid_run_heredoc_keeps_the_body_inside_the_part`.
    assert_eq!(boundary_of(b"cat <<X && echo b\nq && r\nX"), (8, false));
    assert_eq!(
        boundary_from(b"cat <<X && echo b\nq && r\nX", 10),
        (26, false)
    );
    // The same shape in **block context** (task #234): a block carries its
    // condition bodies inside its own text, the run window is anchored at the
    // physical line start (the `;` reset does not hide the `<<`), and the
    // region walk scans the body region: its `&&` (22) stays the split
    // (`tests/heredoc.rs::block_heredoc_cond_run_and_and_in_body_splits_part`).
    assert_eq!(
        boundary_of(b"if cat <<X; then\nbody && x\nX\nfi"),
        (22, false)
    );
    // The body-skip arm: the delimiter line never arrives (`X && echo y` is
    // not `X`), so the region is the end-of-file claim over the remaining lines
    // (task #364) and their `&&` is region data — one part. bash prints the
    // lines as the body, warns, and runs at rc 0 (measured 2026-10-29).
    assert_eq!(
        boundary_of(b"echo p; cat <<X\nbody\nX && echo y"),
        (32, false)
    );
}

// Task #235: a function definition's body is one cond-list part. The definer
// word keeps the body's `{` off the run start, so the group arm needs the
// definer rule (`segment/group/depth.rs`) to count it; the body's `&&` is body
// data.
#[test]
fn definer_body_operators_stay_inside_the_definition() {
    // One part for every definer spelling, glued brace and multi-line form.
    let one_part: &[&[u8]] = &[
        b"f() { echo a && echo b; }; f",
        b"f() { echo a && echo b; }",
        b"f(){ echo a && echo b; }; f",
        b"function f { echo a && echo b; }; f",
        b"function f ( ) { echo a && echo b; }; f",
        b"f() {\necho a && echo b\n}; f",
        // The counted-open / counted-open / closer / operator sequence: the
        // true depth at the body `&&` is 1 (the definer's brace), at the body
        // `&&` of the mutated `+=`→`-=` it is 0 and the line splits (LESSONS
        // "A `max(0)` clamp on the closer does NOT make `+=`→`-=` equivalent").
        b"f() { echo a; { echo b && echo c; } && echo d; }; f",
    ];
    for line in one_part {
        assert_eq!(boundary_of(line), (line.len(), false), "{line:?}");
    }
}

/// The operators written *around* a definition split the list at them, never
/// inside its body; a glued brace and a word filler keep the braces word data.
#[test]
fn operators_around_a_definition_split_the_list() {
    // The `&&` after the closing brace (26) is the boundary, not the body's (13).
    assert_eq!(
        boundary_of(b"f() { echo a && echo b; } && echo c"),
        (26, false)
    );
    // Mid-run definer: the list first splits at the `&&` before the definer (5)
    // — the definer joins the next part exactly like a keyword block does
    // (`every_opener_joins_the_run_mid_cond`); from that part's resume the
    // definer rule counts the body brace, so the body's `&&` (21) is data and
    // the split is the `&&` after the closing brace (34).
    assert_eq!(
        boundary_of(b"true && f() { echo a && echo b; } && f"),
        (5, false)
    );
    assert_eq!(
        boundary_from(b"true && f() { echo a && echo b; } && f", 7),
        (34, false)
    );
    // A word filler never joins a definer run: the body's `&&` (13) splits.
    assert_eq!(boundary_of(b"f() echo { a && b; } && echo c"), (13, false));
    // A glued brace is no opener (`opens_at` stays load-bearing): the `&&` (11)
    // splits and the definition never lands, as today.
    assert_eq!(boundary_of(b"f(){echo a && echo b;}; f"), (11, false));
}

/// Task #236's S2: the short-circuit gate scan in process. A short-circuited
/// `||` gates bash's *AND-list*, and the gate ends at the first `;`/newline at
/// group *and* block depth 0, so `run_cond_list` resumes ungated behind it.
/// Every arm of `cond/boundary/gate.rs::gate_end` is pinned here: the depth-0
/// separator (the success path), the block arms (a block the gated text opens
/// ends at its own closer, its inner `;`s only reset the run), the group arms
/// (a `{ …; }` body is opaque, a stray `}` clamps), the quote states (a `;`
/// inside a quote never ends the gate), the heredoc region arm (a body region
/// is skipped whole, its `&&` is region data; a block-context region `&&`
/// falls through to the plain run reset), and the word-state reset at the gate
/// start (the state comes back from the boundary scan with `word_active` set
/// by the operator bytes, and the gated list's first word must still be
/// scored). End-to-end parity of these shapes is pinned in
/// `tests/glued_pair.rs`; the gate's *scope* rule is LESSONS' task #236 entry.
#[test]
fn gate_end_skips_the_gated_and_list_to_its_separator() {
    // The gated list's own `;` ends the gate: `echo a || :; echo b` — the
    // `;` at 11, and the scan resumes at 12 (`echo b` runs ungated).
    assert_eq!(gate_of(b"echo a || :; echo b", 10, false), 12);
    // A newline ends it too.
    assert_eq!(gate_of(b"echo a || echo b\necho c", 10, false), 17);
    // A block the gated text opens keeps its `;`s: only the `;` behind its
    // closer ends the gate (the S2 hang: scoring only at top level ended the
    // gate inside the block and the loop never saw its `break`).
    assert_eq!(
        gate_of(b"echo a || if :; then :; fi; echo tail", 10, false),
        27
    );
    assert_eq!(gate_of(b"echo a||if :; then :; fi; break", 8, true), 25);
    assert_eq!(
        gate_of(
            b"echo a || if :; then if :; then :; fi; fi; echo tail",
            10,
            false
        ),
        42
    );
    // A `{ …; }` group is opaque to the gate: its body `;` is group data, and
    // with no separator behind the `}` the gate runs to the text end.
    assert_eq!(gate_of(b"echo a || { echo b; } && echo c", 10, false), 31);
    // Nested groups: the gate's group depth is a *count* (its `+=` counts the
    // unmatched `{` openers of the run rule), so with an inner group left open
    // the `;` behind the outer `}` is still group data and the gate runs to the
    // text end.
    assert_eq!(
        gate_of(b"echo a || { :; { echo b; } ; echo c", 10, false),
        35
    );
    // A counted opener restarts the gate's run (task #193), so a nested group
    // written at the body start is a run start and counts too: with the restart
    // gone the inner `{` is not counted, its `}` drives the depth to 0, and the
    // `;` behind it ends the gate (the scan would return 23, not the text end).
    assert_eq!(gate_of(b"true || { { echo a; } ; echo b; }", 7, false), 33);
    // A stray `}` clamps the group depth at 0, never below it.
    assert_eq!(gate_of(b"echo a || echo x} && echo c", 10, false), 27);
    // A brace in *argument* position opens no group (`segment/group/depth.rs` is
    // load-bearing, so the gate's `&&` arm is too): the `;` right after it ends
    // the gate, exactly as a `;` with no brace at all.
    assert_eq!(gate_of(b"echo a || echo {; echo b", 9, false), 17);
    // Quote states: a `;` inside a quoted word never ends the gate.
    assert_eq!(gate_of(b"echo a || echo \"x; y\"; echo b", 10, false), 22);
    assert_eq!(gate_of(b"echo a || echo 'x; y'; echo b", 10, false), 22);
    // Heredoc regions in the gated text are skipped whole (the region arm):
    // the gate ends at the newline terminating the last delimiter line, so the
    // statements behind the body run ungated, and a `&&` written *inside* the
    // body is region data, not a gate end.
    assert_eq!(
        gate_of(b"echo a || cat <<E\nbody\nE\necho b", 10, false),
        25
    );
    assert_eq!(
        gate_of(b"echo a || cat <<E\nbody\nE\n:; echo b", 10, false),
        25
    );
    assert_eq!(
        gate_of(b"echo a || cat <<E\nbody && z\nE\n:; echo b", 10, false),
        30
    );
    // Block context: the region's `&&` sits in the end-of-file claim (the
    // delimiter line never arrives — `Q; fi; echo tail` is not `Q`), so it is
    // region data (task #364): the claim swallows the block's closer, the gate
    // runs to the text end, and bash's whole-script parse ends at a syntax
    // error rc 2 (measured 2026-10-29).
    assert_eq!(
        gate_of(
            b"echo a || if :; then cat <<Q\nq && y\nQ; fi; echo tail",
            10,
            false
        ),
        52
    );
    assert_eq!(
        gate_of(
            b"echo a || if :; then cat <<Q\nq\nQ; fi; echo tail",
            10,
            false
        ),
        47,
        "the end-of-file claim swallows the closer here too (task #364)"
    );
    // A `( … )` subshell is opaque to the gate the same way (task #316): the
    // body `;` is subshell data, and the gate ends at the `;` behind the
    // closing paren (29). The nested row kills the counter's own operators: a
    // mutated `+=`/`run_start`/closer-conjunct ends the gate at the inner `;`
    // (24) instead.
    assert_eq!(
        gate_of(b"echo a || ( echo b; echo c ); echo d", 10, false),
        29
    );
    assert_eq!(
        gate_of(b"echo a || ( ( echo b ) ; echo c ); echo d", 10, false),
        34
    );
    // The glued spelling (task #750) reads the same way: the body `;` is
    // subshell data and the gate ends at the `;` behind the closer (27).
    assert_eq!(
        gate_of(b"echo a || (echo b; echo c); echo d", 10, false),
        27
    );
    // A `case` inside the subshell keeps the gate open past the arm's `;`s:
    // the arm's `)` is the block's, the `esac` closes the block, and the gate
    // ends past the subshell's own closer — the run restart the opener writes
    // is what lets the `case` score at all (read from the `(` itself and the
    // pairing stays empty, the arm's `)` closes the subshell and the gate ends
    // at the arm's first `;`).
    assert_eq!(
        gate_of(b"( case x in x) echo y;; esac ) && echo z", 0, false),
        40
    );
}

/// Boundary probes for `cond/boundary/gate.rs::gate_end` mutants the
/// headline pin above does not kill: a `#` glued into a word is data, not a
/// comment (the `at_word_start` guard); a comment's `;` is comment text and
/// a quote inside it must not leak into the scan (the `comment_end`
/// landing); the group depth is a count of exactly one per opener, so a
/// single group closes at its own `;`, and an argument-position `}` inside
/// a group moves nothing; the `;` behind an operator still ends the gate
/// (only a *newline* behind an operator is a terminator); the scan starts
/// at `from`, not at the line start; glued `;then`/`;fi` clauses score
/// after a separator reset; and a block behind a heredoc region is still
/// opaque once the region is skipped.
#[test]
fn gate_end_boundary_edges() {
    // A `#` mid-word is data: the `;` at 17 ends the gate.
    assert_eq!(gate_of(b"echo a || echo x#; echo b", 10, false), 18);
    // A comment runs to its newline, `;` inside it notwithstanding.
    assert_eq!(
        gate_of(b"echo a || echo b # c; d\necho e; echo f", 10, false),
        24
    );
    // A quote inside the comment must not flip the scan's quote state.
    assert_eq!(gate_of(b"echo a || echo b # c'; d\necho e", 10, false), 25);
    // One opener, one closer: the `;` behind the `}` ends the gate.
    assert_eq!(gate_of(b"echo a || { echo b; }; echo c", 10, false), 22);
    // An argument-position `}` inside a group moves no depth: the `;`
    // behind it is group data, and the gate ends at the `;` behind the
    // group's own closer.
    assert_eq!(
        gate_of(b"echo a || { echo x}; echo b; }; echo c", 10, false),
        31
    );
    // The scan starts at `from`: the `;` before it is not a gate end.
    assert_eq!(gate_of(b"echo a; echo b || :; echo c", 18, false), 20);
    // Glued clauses after separators still score as block words.
    assert_eq!(gate_of(b"echo a || if :;then :;fi; echo b", 10, false), 25);
    // A `;` behind an operator is a gate end; only `\n` is a terminator.
    assert_eq!(gate_of(b"echo a || echo b&&; echo c", 10, false), 19);
    // A heredoc region inside a block, then the block's closer.
    assert_eq!(
        gate_of(b"echo a || if :; then cat <<Q\nq\nQ\nfi; echo b", 10, false),
        36
    );
}

/// Second batch of `gate_end` probes, for the run-window mutants the first
/// batch does not discriminate: `run_tail` trims whitespace, so a `+1` on
/// `run_start` only bites when the run starts exactly on a clause keyword's
/// first byte (the glued `do{` / `do(` / `||if` spellings), and the `}`
/// behind a compound closer is scored off the run's last word.
#[test]
fn gate_end_run_window_edges() {
    // A comment at the very start of the scan: the gate ends at its newline.
    assert_eq!(gate_of(b"# c; d\necho e", 0, false), 7);
    // An argument-position `{` opens no group: the `;` behind it ends the gate.
    assert_eq!(gate_of(b"echo a || echo { ; echo b", 10, false), 18);
    // Glued `do{`: the run is exactly `do`, so the brace opens the group and
    // the gate ends at the `;` behind `done`.
    assert_eq!(
        gate_of(b"echo a || while :;do{ echo b; }; done; echo c", 10, false),
        38
    );
    // A `}` glued behind a subshell's `)` closes the group on the run's last
    // word, so the `;` behind it ends the gate.
    assert_eq!(gate_of(b"echo a || { ( echo A )}; echo c", 10, false), 24);
    // A closer-shaped argument (`echo fi`) is word data: only the outer `fi`
    // closes the block, and its `;` ends the gate.
    assert_eq!(
        gate_of(b"echo a || if :; then echo fi; fi; echo b", 10, false),
        33
    );
    // Glued `||if`: the scan starts on the `if` itself, so the opener scores
    // and the gate ends at the `fi`'s `;`.
    assert_eq!(gate_of(b"echo a ||if :; then :; fi; echo b", 9, false), 26);
    // Glued `do(`: the run is exactly `do`, so the paren opens the subshell
    // and the gate ends at the `;` behind `done`.
    assert_eq!(
        gate_of(b"echo a || while :;do( echo b; ); done; echo c", 10, false),
        38
    );
    // A definer head before the brace opens the group on the run's text, so
    // the gate ends at the `;` behind the group's own closer.
    assert_eq!(gate_of(b"echo a || f() { echo b; }; echo c", 10, false), 26);
    // A `}` behind a clause keyword closes the group on the run's whole
    // tail, so the `;` behind it ends the gate.
    assert_eq!(gate_of(b"echo a || { echo b; then}; echo c", 10, false), 26);
    // A `(` glued to its first word still opens the subshell, and the `;`
    // behind the `}` / `)` pair ends the gate.
    assert_eq!(gate_of(b"echo a || ({echo b;}); echo c", 10, false), 22);
    // A definer head glued to the brace opens the group on the run's text:
    // dropping one byte of the head (or of the run) loses the definer.
    assert_eq!(gate_of(b"echo a || f(){ echo b; }; echo c", 10, false), 25);
    // A `}` glued behind a clause keyword closes the group on the run's
    // whole tail, starting exactly on the keyword's first byte.
    assert_eq!(gate_of(b"echo a || { echo b;then}; echo c", 10, false), 25);
    // A `function` definer head opens the group on the run's text: dropping
    // the run's first or last byte loses the definer words.
    assert_eq!(
        gate_of(b"echo a || function f { echo b; }; echo c", 10, false),
        33
    );
    assert_eq!(
        gate_of(b"echo a || function f{ echo b; }; echo c", 10, false),
        32
    );
    // A heredoc in the block's body is skipped whole, even when its body
    // carries a closer-shaped word: the mode the `then` word records keeps
    // the `<<` site a body site, not a clause site.
    assert_eq!(
        gate_of(
            b"echo a || if :; then cat <<Q\nfi; x\nQ\nfi; echo b",
            10,
            false
        ),
        40
    );
    // The same body shape with an operator in the region: a clause-mode
    // misread would split on it and score the body's `fi` as the closer.
    assert_eq!(
        gate_of(
            b"echo a || if :; then cat <<Q\nfi; && x\nQ\nfi; echo b",
            10,
            false
        ),
        43
    );
    // The `while` twin: the body's `done` closes only if the body is scanned.
    assert_eq!(
        gate_of(
            b"echo a || while :; do cat <<Q\ndone; && x\nQ\ndone; echo b",
            10,
            false
        ),
        48
    );
}

/// `gate_end` from `from`, with the word state the boundary scan hands over
/// (`active` is `word_active`: the glued pair's bytes leave it set).
fn gate_of(line: &[u8], from: usize, active: bool) -> usize {
    use super::boundary::gate::gate_end;
    let mut state = ScanState::new();
    state.word_active = active;
    gate_end(line, from, &mut state)
}

// Task #296: a `#` at a word start comments out the rest of its physical line,
// so an `&&` / `||` written inside comment text is never a cond-list split
// point. The case that reaches the scan is a keyword block's span, which carries
// the closing keyword's whole run, comment included (the plain-statement twin is
// already inert because the segment scanner ends the statement at the comment).
#[test]
fn a_word_start_comment_hides_the_line_operators() {
    // R1: the headline shape — the comment hides the `&&`, so the block is one
    // part and the scan finds no boundary (today the `&&` inside the comment at
    // 36 splits and `echo y` runs next to the block, which bash never does).
    assert_eq!(
        boundary_of(b"while :; do echo a; break; done # c && echo y"),
        (45, false)
    );
    let one_part: &[&[u8]] = &[
        b"if :; then echo t; fi # c && echo y",
        b"for i in 1; do echo $i; done # c && echo y",
        b"case x in x) echo c;; esac # c && echo y",
        b"until :; do echo u; break; done # c && echo y",
        b"time while :; do echo a; break; done # c && echo y",
        // The multi-line block: the comment sits on the closer's own line.
        b"while :; do\necho a\nbreak\ndone # c && echo x",
        // A `;` behind the comment never resumes the list (`echo after` stays
        // comment text), and the block's trailing operator is the split.
        b"while :; do echo a; break; done # c && echo y; echo after",
    ];
    for line in one_part {
        assert_eq!(boundary_of(line), (line.len(), false), "{line:?}");
    }
    // The mid-run twins (task #232's span has the same run-end semantics).
    for line in [
        b"true && while :; do echo a; break; done # c && echo y" as &[u8],
        b"true && if :; then echo t; fi # c && echo y",
    ] {
        assert_eq!(
            boundary_from(line, 7),
            (line.len(), false),
            "mid-run {line:?}"
        );
    }
    // R2: several operators in a comment that runs to the end of input.
    assert_eq!(
        boundary_of(b"if :; then echo t; fi # c && echo y || echo z"),
        (45, false)
    );
    // R3: the land-**on**-the-newline pin. The `;`-terminated operator line
    // `if cat <<X; then # c` keeps its heredoc bodies on the following lines,
    // and the block's own body region carries the split (the `&&` at 26) — the
    // region arm is keyed on the comment's newline, so landing *past* it turns
    // this into "no split" (35). The comment-free twin is
    // `line_start_words_keep_the_closer_and_argument_gates` (22).
    assert_eq!(
        boundary_of(b"if cat <<X; then # c\nbody && x\nX\nfi"),
        (26, false)
    );
    // R4: the comment's newline keeps the run reset (the task #232 bookkeeping):
    // the operator on the **next** line still splits, at 36.
    assert_eq!(
        boundary_of(b"while :; do echo a; break; done # c\n&& echo x"),
        (36, false)
    );
    // R5: the word-start half of the rule — a `#` inside a word is data.
    assert_eq!(boundary_of(b"echo a x#y && echo b"), (11, false));
    // The glued closer never closes (owner task #405): pinned as-is, one part.
    let glued = b"while :; do echo a; break; done#c && echo y";
    assert_eq!(boundary_of(glued), (glued.len(), false));
    // R6: a comment naming a closer / a brace inside a block body stays inert
    // **and** the block's own trailing operator still splits (both rows are
    // parity today through the command-position rule; after the fix the text is
    // skipped, so they pin the equivalence, not a change).
    assert_eq!(
        boundary_of(b"while :; do # done\ndone && echo x"),
        (24, false)
    );
    assert_eq!(
        boundary_of(b"while :; do\necho a # } && echo z\nbreak\ndone && echo x"),
        (44, false)
    );
    // R7: a comment inside a `{ …; }` body hides its brace: the group's own
    // trailing `&&` (15) is the split, and skipping the comment cannot change
    // the group depth (the comment's `{` never joined a run).
    assert_eq!(boundary_of(b"{ echo a # {\n} && echo b"), (15, false));
    // R8: non-regression — the comment's tail text is inert, and the body-skip
    // resume walks to the end of the text: the delimiter line never arrives
    // (`X && echo y` is not `X`), so the region is the end-of-file claim and
    // its `&&` is region data — one part (task #364; bash prints the lines as
    // the body, warns, and runs at rc 0, measured 2026-10-29).
    assert_eq!(
        boundary_of(b"while :; do echo a; break; done # c\necho tail"),
        (45, false)
    );
    assert_eq!(
        boundary_of(b"echo p; cat <<X\nbody\nX && echo y"),
        (32, false)
    );
}

// Task #296: the short-circuit gate shares the comment rule. A `;` written
// inside the comment is comment text, so the gated AND-list runs to the
// newline that ends the comment (or to the text end) — `run_cond_list` never
// resumes ungated *inside* comment text, which is what ran `echo tail` next to
// a short-circuited block in bash.
#[test]
fn a_comment_ends_the_gate_at_its_newline() {
    // `from` is the gate's production start: the byte just past the operator
    // pair (`cond.rs`'s `after = i + 2`).
    assert_eq!(
        gate_of(b"true || if :; then :; fi # c ; echo tail", 8, false),
        40,
        "the comment's `;` is comment text: the gate runs to the text end"
    );
    assert_eq!(
        gate_of(b"true || while :; do :; done # c ; echo y", 8, false),
        40
    );
    // A closer written inside the comment never closes a block, and the gate's
    // end is the text end.
    assert_eq!(
        gate_of(b"echo a || if :; then :; fi # done ; echo tail", 9, false),
        45
    );
    // The comment's newline ends the gate: the statement on the next line runs
    // ungated, exactly as a plain newline ends it.
    assert_eq!(
        gate_of(b"echo a || if :; then :; fi # c\necho tail", 9, false),
        31
    );
}

/// The empty-*right*-side rule of task #367, from the report's side: the
/// `&&` / `||` that is the text's **last token** — nothing behind it but whitespace,
/// comment text and here-doc regions — is the one this rule reports, and its name is
/// the report's parameter. The `;` and newline rows are the units this layer is
/// handed: `script.rs` splits a `;` or a newline before a run reaches
/// `run_cond_list`, and a physical-line end that **continues** the list (task #492's
/// join) arrives complete, so its operator is no longer the last token.
#[test]
fn an_operator_with_nothing_behind_it_is_the_report_s() {
    assert_eq!(
        dangling_operator(b"echo a &&"),
        Some(ShortCStr::from(c"&&"))
    );
    assert_eq!(
        dangling_operator(b"echo a ||"),
        Some(ShortCStr::from(c"||"))
    );
    // Trailing whitespace keeps the operator the text's last token.
    assert_eq!(
        dangling_operator(b"echo a && "),
        Some(ShortCStr::from(c"&&"))
    );
    // A word-start `#` is comment text — bash's lexer discards it — so the operator
    // stays the last token.
    assert_eq!(
        dangling_operator(b"echo a && #c"),
        Some(ShortCStr::from(c"&&"))
    );
    // A newline that ends the text ends the list the same way.
    assert_eq!(
        dangling_operator(b"echo a ||\n"),
        Some(ShortCStr::from(c"||"))
    );
    // The glued pair is one operator token (task #496) with a command in front.
    assert_eq!(dangling_operator(b"false&&"), Some(ShortCStr::from(c"&&")));
}

/// The shapes the rule must **not** report, restated from the report's side as the
/// existing boundary rules. Each row names the rule that owns it.
#[test]
fn a_command_behind_the_operator_keeps_the_rule_off() {
    // A word, a quoted word, a here-doc operator, a group body, `$( )`: the walk's
    // last token is a word, so the operator has its command.
    assert_eq!(dangling_operator(b"echo a && echo b"), None);
    assert_eq!(dangling_operator(b"echo a && \"b\""), None);
    assert_eq!(dangling_operator(b"echo a && cat <<X"), None);
    assert_eq!(dangling_operator(b"echo a && <<X"), None);
    assert_eq!(dangling_operator(b"echo a && { echo b; }"), None);
    assert_eq!(dangling_operator(b"echo a && $( : )"), None);
    // An operator written inside a quote is word data.
    assert_eq!(dangling_operator(b"echo \"a && b\""), None);
    // The comment whose text a join keeps: the command behind it is the last token
    // (`tests/cond_blocks.rs` and `tests/heredoc.rs` pin the shapes end to end).
    assert_eq!(dangling_operator(b"echo a && #c\necho b"), None);
    assert_eq!(dangling_operator(b"cat <<\"&&\"\n&&"), None);
    // The empty-*left* family, now owned by [`empty_left_side`] (task #406): these rows
    // stay green as pins of *this* fn — an operator whose left side is blank is not the
    // empty-*right* rule's, and the row that belongs to both (a blank side on each end)
    // is declined by both.
    assert_eq!(dangling_operator(b"&&"), None);
    assert_eq!(dangling_operator(b"&& echo b"), None);
    assert_eq!(dangling_operator(b"false || && builtin true"), None);
    // A `;` inside the text: the walk answers for the whole text, and the `;`-split
    // unit is what this layer is handed — the end-to-end pin is
    // `tests/cond_blocks.rs::a_dangling_cond_operator_in_an_if_body_is_measured`.
    assert_eq!(dangling_operator(b"echo a && ; echo b"), None);
    // The lone `|` behind the operator is a word — the pipe rule's family, pinned by
    // the `expected command after pipe` rows.
    assert_eq!(dangling_operator(b"echo a || |"), None);
}

/// Task #406's half of the both-sides rule, from the report's side: the operator that
/// **opens** a text which begins at a physical line start (`at_line_start`), with a
/// command behind it. The glued pair is one operator token (task #496) and the scan
/// reads quotes, escapes, comments, regions and `$( )` by the existing rules, so the
/// rows below are the same rules restated at this granularity. A text that begins
/// **mid-line** is the tail of a line whose head another layer claimed (a definition's
/// body, a here-doc region), and a text that is **only** an operator has a blank side on
/// both — each rule declines it, and those shapes keep their pinned answers
/// (`tests/cond_blocks.rs::the_operator_that_opens_a_line_keeps_its_boundaries`,
/// `tests/heredoc.rs::a_heredoc_delimiter_word_below_a_line_opening_ampersand_keeps_its_owner_468`).
#[test]
fn an_operator_that_opens_the_text_is_the_report_s() {
    assert_eq!(
        empty_left_side(b"&& echo y", true),
        Some(ShortCStr::from(c"&&"))
    );
    assert_eq!(
        empty_left_side(b"&& echo b", true),
        Some(ShortCStr::from(c"&&"))
    );
    assert_eq!(
        empty_left_side(b"|| echo b", true),
        Some(ShortCStr::from(c"||"))
    );
    // The operator opens the text's first line and something sits behind it — comment
    // text is data to the scan, so it counts as "behind" here, and bash rejects the
    // spelling either way (the family is pinned end to end in `tests/cond_blocks.rs`).
    assert_eq!(
        empty_left_side(b"&& #c", true),
        Some(ShortCStr::from(c"&&"))
    );
    assert_eq!(
        empty_left_side(b"&&\n&& echo b", true),
        Some(ShortCStr::from(c"&&"))
    );
    // Mid-text operators of a text that begins at a line start: the second operator
    // opens a *part* with nothing in front of it, and bash refuses those lines too.
    assert_eq!(
        empty_left_side(b"echo a && && echo b", true),
        Some(ShortCStr::from(c"&&"))
    );
    assert_eq!(
        empty_left_side(b"false || && builtin true", true),
        Some(ShortCStr::from(c"&&"))
    );
    assert_eq!(
        empty_left_side(b"echo a || && echo b", true),
        Some(ShortCStr::from(c"&&"))
    );
    // A quoted word, a region's data, a comment tail a join keeps, a `;`-split unit,
    // a lone `|`: the existing rules own them (the pins named in the doc comment).
    assert_eq!(empty_left_side(b"echo \"a && b\"", true), None);
    assert_eq!(empty_left_side(b"cat <<\"&&\"\n&&", true), None);
    assert_eq!(empty_left_side(b"echo a && #c\necho b", true), None);
    assert_eq!(empty_left_side(b"echo a && ; echo b", true), None);
    assert_eq!(empty_left_side(b"echo a || |", true), None);
    assert_eq!(empty_left_side(b"echo a &&", true), None);
    // Both sides blank: the operator alone on a line is the deferral's shape, and the
    // empty-*right* rule above declines a blank left.
    assert_eq!(empty_left_side(b"&&", true), None);
    // Mid-line: the head of the line was claimed by another layer, so the operator has
    // its command — a definition's body (`f() { echo hi; } && echo done`) is the pin.
    assert_eq!(empty_left_side(b" && echo done", false), None);
    assert_eq!(empty_left_side(b"&& echo done", false), None);
}

/// The `&&`-failure skip resumes past each `&&` to the next `||` (or the line
/// end): the resume is the operator's own tail, `p + 2`. A `p * 2` resume jumps
/// past the `||` and answers with the line end (16 here); a `p - 2` resume
/// re-reads the same `&&` and livelocks. The row pins the skip's own answer at
/// the helper (rule 9) — the cursor the end-to-end `false && … || …` row
/// (`tests/run.rs::and_fail_chain_with_or_fallback`) normalizes away, and the
/// only row in the `cond::` scope that sees the step (task #698).
#[test]
fn skip_to_or_resumes_past_the_operator_to_the_next_or() {
    let line = b"a && b && c || d";
    let mut state = ScanState::new();
    assert_eq!(skip_to_or(line, 4, &mut state, &[], &mut 0), 12);
}

/// Second batch of `skip_to_or` / `take_bodies` / `empty_left_side` probes,
/// for the window-edge mutants: the skip consumes only the part it scans,
/// the body window is exactly `[start, end)`, and a one-byte right side
/// still counts as a command.
#[test]
fn parts_window_edges() {
    // The skip from the second part consumes only that part's body.
    let line = b"cat <<A && cat <<B || d";
    let bodies = vec![vec![b'a'], vec![b'b']];
    let mut idx = 0;
    assert_eq!(
        skip_to_or(line, 10, &mut ScanState::new(), &bodies, &mut idx),
        19
    );
    assert_eq!(idx, 1);
    // A scan starting on the `<<` itself still counts the operator.
    let mut idx = 0;
    assert_eq!(
        skip_to_or(line, 15, &mut ScanState::new(), &bodies, &mut idx),
        19
    );
    assert_eq!(idx, 1);
    // A scan starting at the line's first operator byte answers it.
    let mut idx = 0;
    assert_eq!(
        skip_to_or(b"&& b || c", 0, &mut ScanState::new(), &[], &mut idx),
        5
    );
    // A scan starting on the first byte of `||` answers that operator.
    assert_eq!(
        skip_to_or(b"a && b || c", 7, &mut ScanState::new(), &[], &mut 0),
        7
    );
    // The body window is `[start, end)`: a `<<` starting at `start` counts,
    // one ending past `end` does not.
    let line = b"cat <<A && cat <<B";
    let bodies = vec![vec![b'a'], vec![b'b']];
    let mut idx = 0;
    assert_eq!(take_bodies(line, 4, 8, &bodies, &mut idx), vec![vec![b'a']]);
    assert_eq!(idx, 1);
    let mut idx = 0;
    assert!(take_bodies(line, 10, 15, &bodies, &mut idx).is_empty());
    assert_eq!(idx, 0);
    // A one-byte right side is a command: `&&x` has a command behind it.
    assert_eq!(empty_left_side(b"&&x", true), Some(ShortCStr::from(c"&&")));
}

/// Task #802: a definer's `( … )` body is opaque to the cond scan exactly as its
/// `{ …; }` body is — the pair rule counts the body `(` as an opener (its run is
/// the definer head plus filler), so the body's `&&` is body data and the split is
/// the operator **after** the closing paren. The definer's own pair and its
/// `( )` filler stay nesting, and a word filler's `(` is word data (the brace
/// arm's `operators_around_a_definition_split_the_list` rows are the controls).
#[test]
fn a_paren_body_definer_keeps_one_part() {
    for line in [
        &b"f() ( echo a && echo b ); f"[..],
        &b"f() (echo a && echo b)"[..],
        &b"function f ( echo a && echo b ); f"[..],
        &b"function f ( ) ( echo a && echo b ); f"[..],
    ] {
        assert_eq!(boundary_of(line), (line.len(), false), "{line:?}");
    }
    // The operator after the closing paren is the boundary (25), not the body's.
    assert_eq!(
        boundary_of(b"f() ( echo a && echo b ) && echo c"),
        (25, false)
    );
    // A mid-run definer: the list splits at the `&&` before it (5), and from that
    // part's resume the body's `&&` is data (33 is the operator after the paren).
    assert_eq!(
        boundary_of(b"true && f() ( echo a && echo b ) && f"),
        (5, false)
    );
    assert_eq!(
        boundary_from(b"true && f() ( echo a && echo b ) && f", 7),
        (33, false)
    );
    // A word filler never joins a definer run, so the body's `&&` (13) splits —
    // the brace arm's pinned divergence, mirrored.
    assert_eq!(boundary_of(b"f() echo ( a && b ) && echo c"), (13, false));
}
