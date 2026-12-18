#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use super::*;
use crate::scan::Quotes;
use crate::segment::Segment;
use crate::segment::scan_segments;

/// The opener gate: a `(` whose next byte is whitespace, `&`, `|` or end of
/// input opens; the arithmetic `((`, the glued `(cat` and an argument `(` do
/// not (task #316).
#[test]
fn opener_gate_reads_the_boundary_byte() {
    for (line, at, want) in [
        (b"( echo a )".as_slice(), 0, true),
        (b"(& echo a )", 0, true),
        (b"(| echo a )", 0, true),
        (b"(", 0, true),
        (b"((echo a))", 0, false),
        (b"(( echo a ))", 0, false),
        (b"(cat)", 0, false),
        (b"echo (a)", 5, false),
        (b"m=(1)", 2, false),
        (b"x", 0, false),
    ] {
        assert_eq!(opens_at(line, at), want, "{line:?} at {at}");
    }
}

/// The run-position rule: an empty run is a block, a run behind `&&`/`||` is a
/// cond part, a run behind the tokenizer's lone `|` is a **pipeline stage**
/// (task #749 — `Some(false)`, the span skipped whole), and every other run —
/// an argument position — is word data.
#[test]
fn run_rule_reads_command_position() {
    for (line, start, paren, want) in [
        (b"( echo a )".as_slice(), 0, 0, Some(true)),
        (b"true && ( echo a )", 0, 8, Some(false)),
        (b"false || ( echo a )", 0, 9, Some(false)),
        (b"echo a | ( cat )", 0, 9, Some(false)),
        (b"echo a || ( cat )", 0, 10, Some(false)),
        (b"echo (a)", 0, 5, None),
        (b"m=(1)", 0, 2, None),
        (b"x=1 ( echo a )", 0, 4, None),
    ] {
        assert_eq!(at_run(line, start, paren), want, "{line:?}");
    }
}

/// The span builder: the subshell's span covers the statement it opens — the
/// `(` to the next separator, comment, or end of input — so trailing content
/// belongs to the statement, exactly like the group's (task #305's rule).
#[test]
fn span_covers_the_statement_after_the_closing_paren() {
    for (line, end, resume, floor) in [
        (b"( echo a )".as_slice(), 10, 10, 0),
        (b"( echo a ) > out", 16, 16, 0),
        (b"( echo a ) && echo b", 20, 20, 0),
        (b"( echo a ) ; echo b", 11, 12, 19),
        (b"( echo a ) # note", 11, 17, 0),
        (b"( ( echo n ) )", 14, 14, 0),
    ] {
        let (segment, got_resume, got_floor) = subshell_block(line, 0, Quotes::new(), 0, 0);
        match segment {
            Segment::Block {
                block_start,
                end_pos,
                closed,
                ..
            } => {
                assert_eq!(block_start, 0, "{line:?}");
                assert_eq!(end_pos, end, "span end of {line:?}");
                assert!(closed, "{line:?} must be a closed subshell");
            }
            Segment::Statement { .. }
            | Segment::AsyncInvalid
            | Segment::UnexpectedSemiSemi
            | Segment::LeadingSeparator
            | Segment::StrayCloser { .. } => panic!("{line:?} must be a block"),
        }
        assert_eq!(got_resume, resume, "resume of {line:?}");
        assert_eq!(got_floor, floor, "floor of {line:?}");
    }
}

/// An unclosed subshell keeps the span open to the end of the input and
/// reports `closed = false` — the runner's missing-closer report and the REPL's
/// continuation both ride it (the group's rule, task #401).
#[test]
fn unclosed_subshell_is_open() {
    let (segment, resume, _) = subshell_block(b"( echo a", 0, Quotes::new(), 0, 0);
    match segment {
        Segment::Block {
            end_pos, closed, ..
        } => {
            assert_eq!(end_pos, 8, "( echo a");
            assert!(!closed, "( echo a");
        }
        _ => panic!("must be a block"),
    }
    assert_eq!(resume, 9, "( echo a");
}

/// A nested subshell in the tail that never closes rides the span's
/// `midrun_open` flag (task #401's rule, the group builder's twin): the
/// statement-end walk skips the nested pair whole, and its unclosedness
/// accumulates — the `&=` that accumulates it is killed by this row (a `|=`
/// would keep the flag false).
#[test]
fn unclosed_nested_subshell_in_the_tail_flags_the_span() {
    let (segment, _, _) = subshell_block(b"( echo a ) && ( echo b", 0, Quotes::new(), 0, 0);
    match segment {
        Segment::Block {
            closed,
            midrun_open,
            ..
        } => {
            assert!(closed, "( echo a ) && ( echo b");
            assert!(midrun_open, "( echo a ) && ( echo b");
        }
        _ => panic!("must be a block"),
    }
}

/// The scanner's branch: a subshell at the run start is one block segment
/// spanning the whole statement; the statements behind a `;` stay separate.
#[test]
fn scan_pushes_one_block_per_subshell_statement() {
    let segments = scan_segments(b"( echo a ); echo b", false);
    assert_eq!(segments.len(), 2);
    match segments.first() {
        Some(Segment::Block {
            block_start,
            end_pos,
            closed: true,
            ..
        }) => {
            assert_eq!(*block_start, 0);
            assert_eq!(*end_pos, 10);
        }
        _ => panic!("first segment must be the subshell's block"),
    }
    match segments.get(1) {
        Some(Segment::Statement { cmd, .. }) => assert_eq!(*cmd, b"echo b"),
        _ => panic!("second segment must be the trailing statement"),
    }
}

/// A subshell mid-run (behind `&&`) is skipped whole: the run keeps its text
/// and the cond layer splits the operator, so the scan emits one statement
/// segment, never two.
#[test]
fn midrun_subshell_stays_inside_its_run() {
    let segments = scan_segments(b"true && ( echo a; echo b )", false);
    assert_eq!(segments.len(), 1);
    match segments.first() {
        Some(Segment::Statement { cmd, .. }) => {
            assert_eq!(*cmd, b"true && ( echo a; echo b )");
        }
        _ => panic!("the run must stay one statement"),
    }
}

/// The stage fold's scanner twin (task #749): a subshell at a pipeline stage is
/// skipped whole, so a body `;` never splits the run — `echo b | ( echo a; echo
/// c )` is one Statement segment keeping the whole text, mirroring
/// `midrun_subshell_stays_inside_its_run`.
#[test]
fn stage_subshell_stays_inside_its_run() {
    let segments = scan_segments(b"echo b | ( echo a; echo c )", false);
    assert_eq!(segments.len(), 1);
    match segments.first() {
        Some(Segment::Statement { cmd, .. }) => {
            assert_eq!(*cmd, b"echo b | ( echo a; echo c )");
        }
        _ => panic!("the run must stay one statement"),
    }
}

/// The argument-position twin: `echo (a)` is word data — the scan flushes it
/// as the plain statement it always was (task #316's gate declines it).
#[test]
fn argument_paren_stays_word_data() {
    let segments = scan_segments(b"echo (a)", false);
    assert_eq!(segments.len(), 1);
    match segments.first() {
        Some(Segment::Statement { cmd, .. }) => assert_eq!(*cmd, b"echo (a)"),
        _ => panic!("must be a plain statement"),
    }
}

/// `skip_paren` resumes just past the closing paren, and an unclosed subshell
/// resumes at the end of the input with `false` (the mid-run opener's REPL
/// signal, task #294).
#[test]
fn skip_paren_resumes_past_the_closer() {
    let mut state = crate::scan::ScanState::new();
    let (resume, closed) = skip_paren(b"( echo a ) | cat", 0, &mut state);
    assert_eq!((resume, closed), (10, true));
    let (resume, closed) = skip_paren(b"( echo a", 0, &mut state);
    assert_eq!((resume, closed), (8, false));
}

/// The mid-run arm's flag (opener.rs): a cond-part subshell that never closes
/// sets the book's `midrun_open` — the flushed statement's REPL continuation
/// signal — and a closed one leaves it off. The `|=`/`!` conjuncts' only reader
/// (task #316).
#[test]
fn an_unclosed_midrun_subshell_sets_the_flushed_statements_flag() {
    let stamp = |line: &[u8]| {
        scan_segments(line, false).iter().any(|seg| {
            matches!(
                seg,
                Segment::Statement {
                    midrun_open: true,
                    ..
                }
            )
        })
    };
    assert!(stamp(b"x && ( echo a"), "the unclosed span opens the flag");
    assert!(
        !stamp(b"x && ( echo a ) && echo b"),
        "a closed span does not"
    );
}

/// A statement before the subshell claims the line's heredoc body, and the
/// subshell ending its line lifts the resume past that region (`Book::rewind`'s
/// `line_ends` flag — the group's rule, task #305): the scan lands past the
/// delimiter line, so the body and the delimiter are **not** rescanned (task
/// #316's twin of the group's floor pin).
#[test]
fn a_preceding_claim_lifts_the_resume_past_the_body() {
    let segments = scan_segments(b"cat <<T; ( echo a )\nbody\nT\n", false);
    assert_eq!(
        segments.len(),
        2,
        "the flush plus the subshell — the body region is claimed, not rescanned"
    );
    match &segments[1] {
        Segment::Block { closed, .. } => assert!(*closed, "the subshell closed"),
        _ => panic!("expected the subshell's Block"),
    }
}

/// A block **before** the subshell whose own rewind floored the line past a
/// claimed heredoc region, and trailing content on the subshell's line: the
/// subshell keeps **its own** resume at its statement end — the floor belongs to
/// the line's final flush (task #332's rule, the group's
/// `scan_group_behind_a_block_heredoc_keeps_its_own_resume` twin) — so
/// `echo t` is scanned. The inverted `line_ends` flag would land the resume
/// inside the claimed region and drop the trailing statement (task #316).
#[test]
fn a_block_floor_does_not_swallow_the_subshells_trailing_statement() {
    let segments = scan_segments(b"f() { cat <<E; }; ( :; ); echo t\nbody\nE\n", false);
    assert_eq!(
        segments.len(),
        3,
        "the definer, the subshell and the trailing statement all survive"
    );
    match &segments[1] {
        Segment::Block { closed, .. } => assert!(*closed, "the subshell closed"),
        _ => panic!("expected the subshell's Block"),
    }
    match &segments[2] {
        Segment::Statement { cmd, .. } => assert_eq!(*cmd, b"echo t"),
        _ => panic!("the trailing statement must survive the floor"),
    }
}
