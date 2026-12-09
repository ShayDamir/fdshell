#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use super::super::Segment;
use super::Split;
use crate::segment::book::Run;
use alloc::vec;
use alloc::vec::Vec;

fn split<'a, 'b>(
    line: &'a [u8],
    start: usize,
    i: usize,
    pending: &'a [u8],
    runs: &'b mut Vec<Run<'a>>,
    segments: &'b mut Vec<Segment<'a>>,
    sep_since_run: bool,
) -> Split<'a, 'b> {
    Split {
        line,
        start,
        i,
        pending,
        runs,
        segments,
        sep_since_run,
    }
}

#[test]
fn peek_skips_spaces_and_tabs_only() {
    let mut runs = Vec::new();
    let mut segs: Vec<Segment> = Vec::new();
    let cases: &[(&[u8], Option<u8>)] = &[
        (b"a & b", Some(b'b')),
        (b"a &\tb", Some(b'b')),
        (b"a &\nb", None),
        (b"a &", None),
    ];
    for (line, want) in cases {
        let split = split(line, 0, 2, b"", &mut runs, &mut segs, false);
        assert_eq!(split.peek(), *want, "{line:?}");
    }
}

#[test]
fn has_target_accepts_a_run_a_pending_word_a_flushed_statement_a_closed_block() {
    let mut runs = vec![Run {
        bytes: b"echo a".as_slice(),
        off: 0,
        background: false,
    }];
    let mut segs: Vec<Segment> = Vec::new();
    assert!(split(b"", 0, 0, b"", &mut runs, &mut segs, false).has_target());
    assert!(!split(b"", 0, 0, b"", &mut runs, &mut segs, true).has_target());

    let mut closed: Vec<Segment> = vec![Segment::Block {
        block_start: 0,
        end_pos: 4,
        background: false,
        closed: true,
        midrun_open: false,
        bodies: Vec::new(),
    }];
    let mut runs = Vec::new();
    assert!(split(b"", 0, 0, b"", &mut runs, &mut closed, false).has_target());
    let mut open: Vec<Segment> = vec![Segment::Block {
        block_start: 0,
        end_pos: 4,
        background: false,
        closed: false,
        midrun_open: false,
        bodies: Vec::new(),
    }];
    assert!(!split(b"", 0, 0, b"", &mut runs, &mut open, false).has_target());

    let mut stmts: Vec<Segment> = vec![Segment::Statement {
        cmd: b"echo a".as_slice(),
        off: 0,
        bodies: Vec::new(),
        background: false,
        midrun_open: false,
        join_next: false,
        joins: Vec::new(),
    }];
    // A statement flushed by the deferral above is a target while no `;`
    // closed it (`echo a ;\necho b &`); a flushed `;`-terminated one is not
    // (`echo a ; & b` — bash's syntax error).
    assert!(split(b"", 0, 0, b"", &mut runs, &mut stmts, false).has_target());
    assert!(!split(b"", 0, 0, b"", &mut runs, &mut stmts, true).has_target());
    // A word being scanned (not buffered yet) is a target: `echo hi &`
    // splits before its run is pushed.
    let mut empty: Vec<Segment> = Vec::new();
    assert!(
        split(
            b"",
            0,
            7,
            b"echo hi".as_slice(),
            &mut runs,
            &mut empty,
            true
        )
        .has_target()
    );
}

#[test]
fn mark_marks_the_run_the_pending_word_or_the_flushed_statement() {
    let mut runs = vec![Run {
        bytes: b"echo a".as_slice(),
        off: 0,
        background: false,
    }];
    let mut segs: Vec<Segment> = Vec::new();
    split(b"echo a", 0, 6, b"", &mut runs, &mut segs, false).mark();
    assert!(runs.first().is_some_and(|run| run.background));

    let mut runs = Vec::new();
    let mut segs: Vec<Segment> = Vec::new();
    split(
        b"echo hi &",
        0,
        8,
        b"echo hi".as_slice(),
        &mut runs,
        &mut segs,
        false,
    )
    .mark();
    let run = runs.first().unwrap();
    assert_eq!(run.bytes, b"echo hi".as_slice());
    assert_eq!(run.off, 0);
    assert!(run.background);

    let mut runs = Vec::new();
    let mut segs: Vec<Segment> = vec![Segment::Statement {
        cmd: b"echo a".as_slice(),
        off: 3,
        bodies: Vec::new(),
        background: false,
        midrun_open: false,
        join_next: false,
        joins: Vec::new(),
    }];
    split(b"x\necho a", 0, 2, b"", &mut runs, &mut segs, false).mark();
    match segs.first() {
        Some(Segment::Statement { background, .. }) => assert!(*background),
        _ => panic!("statement expected"),
    }
}

/// The `;`-behind-the-`&` guard is a **statement-level** rule, and task #354
/// does not widen it: with a run to terminate, a `;` behind the `&` (the `;;` of
/// a case clause, a stray `;`) is bash's "syntax error, nothing runs". A case
/// arm's `& ;;` never reaches this check — the block scan owns that run — so
/// these rows are the guard's own pins. A newline ends the peek (the accepted
/// multi-line divergence), so `&\n;` passes.
#[test]
fn valid_is_decided_by_the_byte_behind_the_ampersand() {
    let runs = || {
        vec![Run {
            bytes: b"echo a".as_slice(),
            off: 0,
            background: false,
        }]
    };
    for line in [
        b"echo a & ;; echo b".as_slice(),
        b"echo a &; echo b".as_slice(),
        b"echo a &|b".as_slice(),
        b"echo a && b".as_slice(),
    ] {
        let mut runs = runs();
        let mut segs: Vec<Segment> = Vec::new();
        let at = line.iter().position(|&b| b == b'&').unwrap();
        assert!(
            !split(line, 0, at, b"", &mut runs, &mut segs, false).valid(),
            "{line:?}: a `;`/`|`/`&` behind the `&` is invalid"
        );
    }
    for line in [
        b"echo a & echo b".as_slice(),
        b"echo a &\n; echo b".as_slice(),
        b"echo a &".as_slice(),
    ] {
        let mut runs = runs();
        let mut segs: Vec<Segment> = Vec::new();
        let at = line.iter().position(|&b| b == b'&').unwrap();
        assert!(
            split(line, 0, at, b"", &mut runs, &mut segs, false).valid(),
            "{line:?}: the guard passes (a word behind, a newline, or EOS)"
        );
    }
}

/// The tie between the buffered runs and the word being scanned is won by the
/// **pending word**: the word written between a `;` and the `&` is the run the
/// `&` faces — bash's `async_list` target (`echo a; echo b & echo c`
/// backgrounds `echo b` and runs the rest, measured bash 5.3.9, rc 0). Only a
/// `&` with **no word of its own** is left without a target by the `;` that
/// closed the buffered run (`echo a ; & b` — bash's syntax error), so both
/// sides of the gate are pinned here.
#[test]
fn the_pending_word_wins_the_tie_with_a_sep_closed_buffered_run() {
    let line = b"echo a; echo b & echo c";
    let mut runs = vec![Run {
        bytes: b"echo a".as_slice(),
        off: 0,
        background: false,
    }];
    let mut segs: Vec<Segment> = Vec::new();
    assert!(
        split(
            line,
            7,
            15,
            b"echo b".as_slice(),
            &mut runs,
            &mut segs,
            true
        )
        .has_target(),
        "the pending word is the run the `&` faces"
    );
    assert!(
        !split(line, 7, 15, b"", &mut runs, &mut segs, true).has_target(),
        "with no word of its own, the `&` has no target: the `;` closed the run"
    );
}

/// The same tie decided by [`Split::mark`], which must agree with
/// [`Split::has_target`]: it pushes the **pending** word as the marked run — at
/// the real offset the pending word starts on the line — and the buffered
/// `;`-closed run stays foreground. Marking the buffered run first would
/// background `echo a` and silently lose `echo b`.
#[test]
fn mark_pushes_the_pending_word_of_a_sep_closed_run() {
    let line = b"echo a; echo b & echo c";
    let mut runs = vec![Run {
        bytes: b"echo a".as_slice(),
        off: 0,
        background: false,
    }];
    let mut segs: Vec<Segment> = Vec::new();
    split(
        line,
        7,
        15,
        b"echo b".as_slice(),
        &mut runs,
        &mut segs,
        true,
    )
    .mark();
    assert_eq!(runs.len(), 2, "the pending word is pushed as a run");
    let buffered = runs.first().unwrap();
    assert_eq!(buffered.bytes, b"echo a".as_slice());
    assert!(!buffered.background, "the `;`-closed run runs foreground");
    let marked = runs.get(1).unwrap();
    assert_eq!(marked.bytes, b"echo b".as_slice());
    assert_eq!(
        marked.off, 8,
        "the pending word's own offset, not the run's"
    );
    assert!(marked.background);
}

/// The last mark arm: a **closed block** flushed as the line's last segment is
/// the `&`'s target and carries the flag (`for … done &`, `f() { … } &` — task
/// #352's family, the mechanism task #705 lands). The open block is not a
/// target ([`Split::has_target`]), so it is never marked either; the arm reads
/// no `closed` of its own because that match is the gate.
#[test]
fn mark_marks_a_flushed_closed_block() {
    let mut runs = Vec::new();
    let mut segs: Vec<Segment> = vec![Segment::Block {
        block_start: 0,
        end_pos: 20,
        background: false,
        closed: true,
        midrun_open: false,
        bodies: Vec::new(),
    }];
    split(
        b"for i in 1; do echo y; done &",
        23,
        24,
        b"",
        &mut runs,
        &mut segs,
        false,
    )
    .mark();
    match segs.first() {
        Some(Segment::Block { background, .. }) => assert!(*background),
        _ => panic!("block expected"),
    }
    assert!(runs.is_empty(), "the block is marked, not a run");
}
