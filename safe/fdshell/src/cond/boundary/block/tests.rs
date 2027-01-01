//! Unit pins for keyword-block opacity in the cond-list boundary scan: a
//! `&&` / `||` written inside a keyword block's text is never a boundary of
//! the outer cond list, and the shapes that must *not* take the jump
//! (closers, quoted keywords, substitution bodies, keyword-shaped words,
//! keyword-shaped *arguments*, group openers, heredoc-carrying spans) keep
//! splitting exactly as before.

use crate::cond::boundary::block::word_delta;
use crate::cond::boundary::next_boundary;
use crate::keywords::{Closer, Pairing, Place};
use crate::scan::ScanState;

/// The pairing of a scan sitting **inside** an open block — the `1` of the old
/// depth argument, now typed (task #309): seeded with the closer *that* block
/// requires, so a closer of its own kind pops it and a closer of another kind
/// written in the body is a word that scores `0`. A fresh pairing per call,
/// because the scorer *mutates* it: each pin reads one word.
fn in_block(closer: Closer) -> Pairing {
    let mut pairing = Pairing::new();
    pairing.open(closer);
    pairing
}

/// `next_boundary` from the start of `line`; `line.len()` means "no split —
/// the text is one cond-list part".
fn boundary_of(line: &[u8]) -> (usize, bool) {
    next_boundary(line, 0, &mut ScanState::new())
}

/// `next_boundary` from `i` — the resume point `run_cond_list` uses after it
/// takes the part that ends at the previous boundary.
fn boundary_from(line: &[u8], i: usize) -> (usize, bool) {
    next_boundary(line, i, &mut ScanState::new())
}

/// A `case` pattern word shaped like a block opener behind a clause
/// terminator is word data (bash rc 0), so the `&&` behind the block's
/// `esac` splits as a cond-list boundary: the terminator re-seeds the
/// next word [`Place::Pattern`] (task #859), in every terminator
/// spelling (`;;`, `;&`, `;;&`, glued and spaced).
#[test]
fn a_clause_terminator_re_seeds_the_pattern_word_in_the_boundary_scan() {
    for line in [
        b"case x in a) echo p;; if) echo q;; esac && echo tail".as_slice(),
        b"case x in a) echo p;& if) echo q;; esac && echo tail".as_slice(),
        b"case x in a) echo p;&if) echo q;; esac && echo tail".as_slice(),
        b"case x in a) echo p;;&if) echo q;; esac && echo tail".as_slice(),
        b"case x in a) echo p;;& if) echo q;; esac && echo tail".as_slice(),
        // A multi-word pattern keeps [`Place::Pattern`] through its
        // second word (task #917), so the `&&` behind `esac` still splits.
        b"case x in a) echo p;; if while) echo q;; esac && echo tail".as_slice(),
        b"case x in if while) echo p;; esac && echo tail".as_slice(),
    ] {
        let want = line
            .windows(2)
            .position(|w| w == b"&&")
            .unwrap_or_else(|| panic!("{line:?} has no `&&`"));
        assert_eq!(
            boundary_of(line),
            (want, false),
            "{line:?}: the `&&` behind `esac` splits"
        );
    }
}

/// The shapes of the reported bug: the whole block is one part, so the
/// `&&` / `||` reaches the block's own cond list (bash runs it there).
#[test]
fn operator_in_a_block_condition_is_not_a_boundary() {
    for line in [
        b"while [ 1 ] && [ 1 ]; do a; done".as_slice(),
        b"until [ 1 ] || [ 1 ]; do a; done".as_slice(),
        b"if [ 1 ] && [ 0 ]; then t; else f; fi".as_slice(),
        b"for i in a; do a && b; done".as_slice(),
        b"case x in a) false && echo b;; esac".as_slice(),
        b"while if true; then false; fi && true; do a; done".as_slice(),
        b"time while [ 1 ] && [ 1 ]; do a; done".as_slice(),
    ] {
        assert_eq!(boundary_of(line), (line.len(), false), "{:?}", line);
    }
}

/// The scan resumes just past the block's closing keyword, so a *trailing*
/// operator is still found, and a group wrapped around a block keeps its
/// split after the group's own `}` (the group rule and the jump coexist).
#[test]
fn scan_resumes_past_the_closing_keyword() {
    // `… done && echo b` — the jump lands at the space after `done` (22).
    assert_eq!(
        boundary_of(b"while true; do a; done && echo b"),
        (23, false)
    );
    // `… } && echo d` — the split is the group's operator, at 35.
    assert_eq!(
        boundary_of(b"{ while c && c; do b && c; done; } && echo d"),
        (35, false)
    );
}

/// `wait` opens an event-case block only with a pattern keyword behind it;
/// the POSIX builtin keeps its `&&` as a cond-list operator.
#[test]
fn wait_block_is_opaque_and_posix_wait_splits() {
    let block = b"wait\nreadable %rd) false && echo b;;\ndone";
    assert_eq!(boundary_of(block.as_slice()), (block.len(), false));
    // `wait $! && echo x` — the builtin: split at the `&&` (8).
    assert_eq!(boundary_of(b"wait $! && echo x"), (8, false));
    // A same-line `;` is the builtin too: the `&&` splits (after `done`, at 30).
    assert_eq!(
        boundary_of(b"wait; readable) echo r;; done && echo x"),
        (30, false)
    );
}

/// An unclosed opener yields the whole rest of the text as one part: the
/// parse layer reports the missing closer, as it does today.
#[test]
fn unclosed_opener_is_one_part() {
    let line = b"while [ 1 ] && [ 1 ]";
    assert_eq!(boundary_of(line.as_slice()), (line.len(), false));
    let line = b"if [ 1 ] && [ 0 ]; then t";
    assert_eq!(boundary_of(line.as_slice()), (line.len(), false));
}

/// A span that carries a `<<` operator keeps the block rule (task #234): its
/// command text is opaque, and only the `&&` written inside a **body** region
/// splits the part (see `tests/heredoc.rs`).
#[test]
fn heredoc_carrying_span_scans_only_its_body_regions() {
    // `while cat <<X; do a && b; X` + newline + `done`: the `&&` is in the
    // block's command text, the body region carries none, so the whole text
    // is one part — the block's own cond list runs it (bash's rule).
    let line = b"while cat <<X; do a && b; X\ndone";
    assert_eq!(boundary_of(line), (line.len(), false), "{:?}", line);
    // `if cat <<X; then` + body with `&&` + delimiter + `fi` — the body `&&`
    // (22) stays a split point: the pinned rc 1 `missing 'fi'` shape.
    assert_eq!(
        boundary_of(b"if cat <<X; then\nbody && x\nX\nfi"),
        (22, false)
    );
    // An operator in a multi-line block's *body* line that carries a heredoc:
    // the text is the block's own (extension mode, bodies inline), and the
    // region rule applies — the `&&` written on the **delimiter line** (26)
    // is inside the body region, so the region is skipped and the whole text
    // stays one part.
    let line = b"while :; do\ncat <<Q\nbody\nQ && echo x\nbreak\ndone";
    assert_eq!(boundary_of(line), (line.len(), false), "{:?}", line);
    // A `case` arm's operator in a heredoc-carrying block (append mode: the
    // bodies travel outside the text): the command text is opaque, one part.
    let line = b"case q in q) cat <<Q; echo a && echo b;; esac\nbody\nQ";
    assert_eq!(boundary_of(line), (line.len(), false), "{:?}", line);
}

/// Kill-shapes for the gate: only an *opening* keyword word at a word start
/// takes the jump. Closers, quoted and substituted keywords, keyword-shaped
/// words and group openers must keep splitting.
#[test]
fn gate_fires_only_for_an_opening_keyword_word() {
    // Closers score -1.
    assert_eq!(boundary_of(b"done && echo x"), (5, false));
    assert_eq!(boundary_of(b"fi && echo x"), (3, false));
    assert_eq!(boundary_of(b"esac && echo x"), (5, false));
    assert_eq!(boundary_of(b"} && echo b"), (2, false));
    // A quoted keyword word, and a keyword inside a `$( … )` body.
    assert_eq!(boundary_of(b"\"while\" && echo x"), (8, false));
    assert_eq!(
        boundary_of(b"echo \"$(while true; do a; done)\" && echo b"),
        (33, false)
    );
    assert_eq!(
        boundary_of(b"$( while true; do a; done ) && echo b"),
        (28, false)
    );
    // Keyword prefixes are words, not keywords.
    assert_eq!(boundary_of(b"whileish && echo x"), (9, false));
    assert_eq!(boundary_of(b"iffy && echo x"), (5, false));
    // A group opener is a cond-list part: its own rule splits after the brace.
    assert_eq!(boundary_of(b"echo { && echo b"), (7, false));
    assert_eq!(boundary_of(b"{ echo a; } && { echo b; }"), (12, false));
}

/// Task #137 regression: a keyword-shaped word in an **argument** position is
/// word data, exactly as bash, the segment scanner and the group arm above all
/// require. Without the command-position gate the word scored `+1`, the depth
/// left 0 and every later `&&` / `||` of the part disappeared — including the
/// data-corrupting `echo x > if && echo b`.
#[test]
fn keyword_shaped_argument_words_keep_the_split() {
    for (line, index, is_or) in [
        (b"echo if && echo b".as_slice(), 8, false),
        (b"echo while && echo b".as_slice(), 11, false),
        (b"echo for && echo b".as_slice(), 9, false),
        (b"echo case && echo b".as_slice(), 10, false),
        (b"echo until && echo b".as_slice(), 11, false),
        (b"echo wait && echo b".as_slice(), 10, false),
        (b"echo if || echo b".as_slice(), 8, true),
        // A pipeline stage's arguments, and a redirect target, are arguments.
        (b"echo x | echo if && echo b".as_slice(), 17, false),
        (b"echo x > if && echo b".as_slice(), 12, false),
        (b"> if && echo b".as_slice(), 5, false),
        // A keyword-shaped *closer* in an argument position stays data too.
        (b"echo done && echo b".as_slice(), 10, false),
        (b"echo fi && echo b".as_slice(), 8, false),
    ] {
        assert_eq!(
            boundary_of(line),
            (index, is_or),
            "expected the split at {index} in {line:?}"
        );
    }
    // A cond part of the run is command position, and the argument rule applies
    // to the word behind its command word: `run_cond_list` resumes just past
    // the outer `&&` (5), and there the second `&&` (16) is the split.
    assert_eq!(boundary_from(b"true && echo if && echo b", 7), (16, false));
}

/// The gate must not swallow a real block opener: a keyword in command
/// position keeps opening the block at the start of a run, behind `&&` / `||`
/// (with a `time` prefix), and inside a block body — where a nested block's own
/// closer is what brings the depth back down, so the operators written between
/// the pair stay inside the block.
#[test]
fn command_position_keywords_still_open_the_block() {
    // A block statement after `;`: its body's `&&` is the body's own.
    let line = b"echo a; if true; then false && echo x; fi";
    assert_eq!(boundary_of(&line[..]), (line.len(), false));
    // `true && if …` — the split is the outer `&&` (5): the segment scanner
    // splits the run at the block's own `;` (task #232's gap).
    assert_eq!(boundary_of(b"true && if true; then echo t; fi"), (5, false));
    // `time` is transparent in the run's rule too.
    assert_eq!(
        boundary_of(b"true && time while [ 1 ] && [ 1 ]; do a; done"),
        (5, false)
    );
    // A nested block in a body: its `fi` is scored, so the `&&` written after it
    // belongs to the outer body — the whole text stays one part.
    let line = b"while true; do if true; then false; fi && echo x; break; done; echo tail";
    assert_eq!(boundary_of(&line[..]), (line.len(), false));
}

/// Task #236: the in-block clause rule, word by word. `word_delta` scores a
/// block keyword in command position only (at top level the run's own
/// [`group_at_run`] answer, inside a block the scan's [`Place`] flag), so an
/// opener written as an argument (`echo if &&`) never opens a nested depth,
/// a clause keyword (`then`/`do`/`else`/`elif`) puts the word behind it back
/// in command position, a closer behind a command word (`echo done`) is
/// data, a glued `case` clause `)` starts the arm body in command position,
/// and a `case` list scores a closer (`esac`) but no opener (`if)` is a
/// pattern word, killing "closers and openers share one gate"). A `for` word
/// list is the third place ([`Place::Words`], task #306): its opener scores,
/// and nothing behind it does. Braces follow the same clause rule as every
/// keyword (task #189, POSIX #1.2), so an argument brace (`echo {`, `echo }`)
/// is word data and `echo { && echo b` keeps splitting.
#[test]
fn in_block_words_follow_the_clause_rule() {
    // `do echo if &&`: the `if` behind `echo` is an argument → the body's
    // `&&` stays a boundary. The gate is the *transition*'s rule too (task
    // #301): an `if`-shaped argument is data and keeps the next word data, so
    // it can never hand command position to a keyword behind it.
    let l = b"do echo if &&";
    assert_eq!(
        word_delta(l, 0, &mut in_block(Closer::Done), 0, Place::Command),
        (0, Place::Command)
    );
    assert_eq!(
        word_delta(l, 3, &mut in_block(Closer::Done), 0, Place::Command),
        (0, Place::Data)
    );
    assert_eq!(
        word_delta(l, 8, &mut in_block(Closer::Done), 0, Place::Data),
        (0, Place::Data)
    );
    // `do if :`: a nested block in a clause position scores.
    let l = b"do if :";
    assert_eq!(
        word_delta(l, 3, &mut in_block(Closer::Done), 0, Place::Command),
        (1, Place::Command)
    );
    // `then echo while`: the `while` behind `echo` is data, and stays data for
    // the word behind it (the same gated transition as the `if` above).
    let l = b"then echo while";
    assert_eq!(
        word_delta(l, 0, &mut in_block(Closer::Done), 0, Place::Command),
        (0, Place::Command)
    );
    assert_eq!(
        word_delta(l, 5, &mut in_block(Closer::Done), 0, Place::Command),
        (0, Place::Data)
    );
    assert_eq!(
        word_delta(l, 10, &mut in_block(Closer::Done), 0, Place::Data),
        (0, Place::Data)
    );
    // `echo done &&`: the argument-`done` is data, never a closer.
    let l = b"echo done &&";
    assert_eq!(
        word_delta(l, 0, &mut in_block(Closer::Done), 0, Place::Command),
        (0, Place::Data)
    );
    assert_eq!(
        word_delta(l, 5, &mut in_block(Closer::Done), 0, Place::Data),
        (0, Place::Data)
    );
    // `in esac`: a closer scores in the `case` list (`case x in esac`). The
    // scan sits inside a `case` block, so its pairing is seeded with the
    // `case`'s own closer `esac` (task #309) — that is what pops here, and
    // the closer restarts command position from a pattern place (task
    // #859), so the word behind the `esac` is a command again.
    let l = b"in esac";
    assert_eq!(
        word_delta(l, 0, &mut in_block(Closer::Esac), 0, Place::Command),
        (0, Place::Pattern)
    );
    assert_eq!(
        word_delta(l, 3, &mut in_block(Closer::Esac), 0, Place::Pattern),
        (-1, Place::Command)
    );
    // `in if)`: the glued form is a pattern word, not an opener.
    let l = b"in if)";
    assert_eq!(
        word_delta(l, 3, &mut in_block(Closer::Done), 0, Place::Pattern),
        (0, Place::Command)
    );
    // A `for` **word list** (task #306): the opener scores and puts every word
    // behind it at [`Place::Words`], where nothing scores — not the
    // closer-shaped `done`, not the `in` (which opens the `case` list's
    // [`Place::Pattern`] one row above, the asymmetry of the two list kinds),
    // not a brace word. The place is sticky; only the list's `do` leaves it.
    let l = b"for i in done; do";
    assert_eq!(
        word_delta(l, 0, &mut in_block(Closer::Done), 0, Place::Command),
        (1, Place::Words)
    );
    assert_eq!(
        word_delta(l, 4, &mut in_block(Closer::Done), 0, Place::Words),
        (0, Place::Words)
    );
    assert_eq!(
        word_delta(l, 6, &mut in_block(Closer::Done), 0, Place::Words),
        (0, Place::Words)
    );
    assert_eq!(
        word_delta(l, 9, &mut in_block(Closer::Done), 0, Place::Words),
        (0, Place::Words),
        "a closer-shaped word of the list is word data"
    );
    assert_eq!(
        word_delta(l, 15, &mut in_block(Closer::Done), 0, Place::Words),
        (0, Place::Command)
    );
    // The brace rule is unchanged by the list: this scan scores braces at
    // **no** place (the group arm counts them), and the list place keeps the
    // place sticky.
    let l = b"for i in {";
    assert_eq!(
        word_delta(l, 9, &mut in_block(Closer::Done), 0, Place::Words),
        (0, Place::Words)
    );
    // `x) echo`: the glued clause `)` starts the arm body in command position.
    let l = b"x) echo";
    assert_eq!(
        word_delta(l, 0, &mut in_block(Closer::Done), 0, Place::Data),
        (0, Place::Command)
    );
    // `in time if`: the `time` prefix is transparent (keeps the list's place),
    // and the `if` behind it is a pattern-list word, so it scores 0 and
    // keeps the sticky list (task #917).
    let l = b"in time if";
    assert_eq!(
        word_delta(l, 3, &mut in_block(Closer::Done), 0, Place::Pattern),
        (0, Place::Pattern)
    );
    assert_eq!(
        word_delta(l, 8, &mut in_block(Closer::Done), 0, Place::Pattern),
        (0, Place::Pattern)
    );
    // Braces follow the clause rule like every other keyword (task #189): an
    // argument brace scores 0 and leaves the argument place, a command-position
    // opener opens a command, and the keyword behind it scores as in-block
    // nesting.
    let l = b"echo }";
    assert_eq!(
        word_delta(l, 5, &mut in_block(Closer::Done), 0, Place::Data),
        (0, Place::Data)
    );
    let l = b"echo { if";
    assert_eq!(
        word_delta(l, 5, &mut in_block(Closer::Done), 0, Place::Data),
        (0, Place::Data)
    );
    assert_eq!(
        word_delta(l, 7, &mut in_block(Closer::Done), 0, Place::Command),
        (1, Place::Command)
    );
    let l = b"{ if";
    assert_eq!(
        word_delta(l, 0, &mut in_block(Closer::Done), 0, Place::Command),
        (0, Place::Command)
    );
    assert_eq!(
        word_delta(l, 2, &mut in_block(Closer::Done), 0, Place::Command),
        (1, Place::Command)
    );
}

/// Task #309: the pairing is by **kind**, not by depth. A closer pops only the
/// block of its own kind, so in a loop body (seeded `Closer::Done`) a `fi` and
/// an `esac` score `0` and the block stays open; in a `case` block (seeded
/// `Esac`) the loop closers are the words. With **nothing** open (top level) a
/// closer has no block to mismatch, so it keeps the pinned stray-closer score
/// (`-1`, popped by no stack) and the place transition of a real closer. Braces
/// score `0` at every place in this scan (its group arm owns them), so its
/// stack never holds a `Closer::Brace`.
#[test]
fn a_closer_pops_only_its_own_kind_of_block() {
    // A loop body: `do fi` / `do esac` are words, `do done` closes; an opener
    // pushes its kind (and `case` hands its word list to the next word, so the
    // place rows stay `after`'s own).
    for (line, at, want, place) in [
        (b"do fi".as_slice(), 3, 0, Place::Data),
        (b"do esac".as_slice(), 3, 0, Place::Data),
        (b"do done".as_slice(), 3, -1, Place::Command),
        (b"do if".as_slice(), 3, 1, Place::Command),
        (b"do case".as_slice(), 3, 1, Place::Data),
    ] {
        assert_eq!(
            word_delta(line, at, &mut in_block(Closer::Done), 0, Place::Command),
            (want, place),
            "{line:?}"
        );
    }
    // A `case` block: `esac` pops, the loop closers and `fi` are words — and a
    // word is an *argument*, so the place they hand to the next word is
    // `Data`: task #309's closer row is a **pairing** row (step 5), and gating
    // it is what keeps a closer written behind a mismatched one unscored.
    for (line, at, want, place) in [
        (b"do esac".as_slice(), 3, -1, Place::Command),
        (b"do done".as_slice(), 3, 0, Place::Data),
        (b"do fi".as_slice(), 3, 0, Place::Data),
    ] {
        assert_eq!(
            word_delta(line, at, &mut in_block(Closer::Esac), 0, Place::Command),
            (want, place),
            "{line:?}"
        );
    }
    // An `if` block: `fi` pops, `done` and `esac` are words (and data).
    for (line, at, want, place) in [
        (b"then fi".as_slice(), 5, -1, Place::Command),
        (b"then done".as_slice(), 5, 0, Place::Data),
        (b"then esac".as_slice(), 5, 0, Place::Data),
    ] {
        assert_eq!(
            word_delta(line, at, &mut in_block(Closer::Fi), 0, Place::Command),
            (want, place),
            "{line:?}"
        );
    }
    // The top level: nothing open, so a closer of any kind keeps the score the
    // callers clamp at 0 (the stray-closer clamp, pinned in `cond/tests.rs`).
    for line in [b"fi".as_slice(), b"done".as_slice(), b"esac".as_slice()] {
        assert_eq!(
            word_delta(line, 0, &mut Pairing::new(), 0, Place::Command),
            (-1, Place::Command),
            "{line:?}"
        );
    }
    // A brace word is scored by neither gate here: the group arm of
    // `next_boundary` owns it, so this scan's stack never sees a `Brace` —
    // `}` against an open `while` pairs with nothing and scores `0`.
    for (line, at) in [(b"do {".as_slice(), 3), (b"do }".as_slice(), 3)] {
        assert_eq!(
            word_delta(line, at, &mut in_block(Closer::Done), 0, Place::Command),
            (0, Place::Data),
            "{line:?}"
        );
    }
}

/// The scan-level half of the same rule: a `while` body's `fi` leaves the block
/// **open**, so an operator written behind it stays the block's own cond-list
/// operator and the outer split lands on the `&&` past the block's *own*
/// `done`. With a type-blind depth the `fi` closed the loop and the split was
/// found at the body's `&&` (index 23) — the row that makes the pairing
/// mutation visible at this granularity, where a word-level pin cannot see it.
#[test]
fn a_mismatched_closer_keeps_the_block_open_for_the_scan() {
    let line = b"while :; do echo a; fi && echo b; done && echo c";
    assert_eq!(boundary_of(line.as_slice()), (39, false));
    // The top-level twin: with nothing open the stray `fi` keeps the split it
    // always had, so the `&&` behind it is the boundary (index 11).
    assert_eq!(boundary_of(b"echo a; fi && echo b"), (11, false));
    // A `case` list is the same rule at the other kind: the loop's `done` in a
    // pattern list never ends the `case`, so its `&&` stays clause data and the
    // split is the one behind `esac`.
    let line = b"case x in done) echo p;; esac && echo c";
    assert_eq!(boundary_of(line.as_slice()), (30, false));
}

/// Task #236's S2: a glued cond pair is *two* word starts for the byte scan
/// (`is_word_break` cuts words at operator bytes): its head word (`||if`)
/// starts at the pair's first byte and its tail word (`|if`) at the last.
/// `word_delta` is therefore called on the head, the tail and the payload
/// word behind them, and the payload must be scored exactly once: the two
/// pair words carry no keyword of their own and only set the command position
/// the payload word scores in. A background `&` is a single-byte run (no pair)
/// whose tail word is an argument; the pipeline `|` is one too, and task #292
/// made its word **set command position** — the stage behind a pipe is a
/// command, so the keyword behind it scores.
#[test]
fn glued_pair_words_score_their_payload_once() {
    // `a||if :` in a body: head at 1, tail byte at 2, payload word at 3.
    let l = b"a||if :".as_slice();
    assert_eq!(
        word_delta(l, 1, &mut in_block(Closer::Done), 0, Place::Command),
        (0, Place::Command)
    );
    assert_eq!(
        word_delta(l, 2, &mut in_block(Closer::Done), 0, Place::Command),
        (0, Place::Command)
    );
    assert_eq!(
        word_delta(l, 3, &mut in_block(Closer::Done), 0, Place::Command),
        (1, Place::Command)
    );
    // The `&&` spelling, and the tail byte `&if`.
    let l = b"a&&if :".as_slice();
    assert_eq!(
        word_delta(l, 1, &mut in_block(Closer::Done), 0, Place::Command),
        (0, Place::Command)
    );
    assert_eq!(
        word_delta(l, 2, &mut in_block(Closer::Done), 0, Place::Command),
        (0, Place::Command)
    );
    assert_eq!(
        word_delta(l, 3, &mut in_block(Closer::Done), 0, Place::Command),
        (1, Place::Command)
    );
    // Behind data the same three words carry no keyword: the in-block glued
    // divergence (`echo a&&if`), measured in `tests/glued_pair.rs`. The
    // machine's transition follows the same gate (task #301): behind data an
    // `if`-shaped payload keeps the next word data, so a keyword written as an
    // argument never reaches command position (see
    // [`in_block_words_follow_the_clause_rule`]).
    let l = b"a||if :".as_slice();
    for i in [1, 2] {
        assert_eq!(
            word_delta(l, i, &mut in_block(Closer::Done), 0, Place::Data),
            (0, Place::Data),
            "the pair word at {i} is data behind data"
        );
    }
    assert_eq!(
        word_delta(l, 3, &mut in_block(Closer::Done), 0, Place::Data),
        (0, Place::Data)
    );
    // A background `&` is a single-byte run: its tail word `&if` is an
    // argument, and the `if` behind it is scored in the place that leaves.
    let l = b"&if :".as_slice();
    assert_eq!(
        word_delta(l, 0, &mut in_block(Closer::Done), 0, Place::Command),
        (0, Place::Data)
    );
    assert_eq!(
        word_delta(l, 1, &mut in_block(Closer::Done), 0, Place::Data),
        (0, Place::Data)
    );
    // The pipeline `|` (#292): the byte word sets command position, and the
    // `if` behind it opens its block — the in-block and the top-level halves
    // agree (the scan's flag and the run rule answer the same question).
    let l = b"a | if :".as_slice();
    assert_eq!(
        word_delta(l, 2, &mut in_block(Closer::Done), 0, Place::Command),
        (0, Place::Command)
    );
    assert_eq!(
        word_delta(l, 4, &mut in_block(Closer::Done), 0, Place::Command),
        (1, Place::Command)
    );
    let l = b"a | if :; then :; fi".as_slice();
    assert_eq!(
        word_delta(l, 2, &mut Pairing::new(), 0, Place::Command),
        (0, Place::Command)
    );
    assert_eq!(
        word_delta(l, 4, &mut Pairing::new(), 0, Place::Command),
        (1, Place::Command)
    );
    // The same pair at top level is judged by the run's own rule, not the
    // flag: an empty run at `run_start` is command position, so the payload
    // `if` opens its block exactly as in-block.
    let l = b"a||if :; then :; fi".as_slice();
    assert_eq!(
        word_delta(l, 1, &mut Pairing::new(), 1, Place::Command),
        (0, Place::Command)
    );
    assert_eq!(
        word_delta(l, 3, &mut Pairing::new(), 1, Place::Command),
        (1, Place::Command)
    );
}

/// Task #296, the in-block half of the comment rule: a word-start `#` inside a
/// block's text comments out the rest of its physical line, so a closer written
/// in the comment never closes the block and the comment's own operator never
/// splits — while the block's **trailing** operator stays the boundary. Both
/// rows are parity today through the command-position rule of [`word_delta`]
/// (the comment word leaves `Place::Data`, so the `fi` / `esac` behind the
/// comment is scored at its own command position); after the fix the text is
/// skipped instead. They pin that equivalence, so the place rule cannot be
/// deleted on the grounds that the comment skip covers it.
#[test]
fn a_comment_in_a_block_body_is_inert_and_keeps_the_trailing_operator() {
    // The comment's `fi` at 13 closes nothing; the real `fi` (23) closes the
    // block and its `&&` (26) splits.
    assert_eq!(
        boundary_of(b"if :; then # fi\necho t\nfi && echo y"),
        (26, false)
    );
    // The `case` word-list twin: the comment on the word-list line is inert, the
    // arm's `;;` and the real `esac` (26) keep their depth, and the `&&` (31)
    // splits.
    assert_eq!(
        boundary_of(b"case x in # c\nx) echo c;; esac && echo y"),
        (31, false)
    );
    // The comment hides the closer on its own line **and** the operator written
    // behind it, so the whole text is one part.
    for line in [
        b"if :; then # fi && echo y\necho t\nfi".as_slice(),
        b"while :; do # done && echo x\n:; break\ndone".as_slice(),
    ] {
        assert_eq!(boundary_of(line), (line.len(), false), "{:?}", line);
    }
}
