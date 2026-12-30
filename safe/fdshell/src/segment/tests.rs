#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
// mutants: --test-lib
use super::marks::is_stray_closer;
use super::*;
use crate::keywords::{Closer, Place};
use crate::scan::Quotes;
use alloc::vec;

/// Task #817: a run whose fold is empty is not a word — a lone pair
/// whose tail is a comment or end of input yields no segment, so the
/// runner never dispatches a command named `\`.
#[test]
fn a_fold_empty_run_yields_no_segment() {
    for line in [
        b"\\\n".as_slice(),
        b"\\\n# c\n",
        b"\\\n  # c\n",
        b"\\\n# c\\\n# d\n",
    ] {
        assert!(
            scan_segments(line, false)
                .iter()
                .all(|seg| !matches!(seg, Segment::Statement { .. })),
            "{line:?}"
        );
    }
    // A pair glued to a real word still scans as that word.
    assert_eq!(scan_segments(b"\\\necho a\n", false).len(), 1);
}

/// A `time [-p]` prefix keeps a keyword block one segment, spanning the prefix
/// too, so the `time` parse hook sees the whole block (`time while … done`).
#[test]
fn scan_time_prefixed_keyword_block() {
    for line in [
        b"time while false; do echo x; done".as_slice(),
        b"time -p if true; then echo y; fi".as_slice(),
        b"time  -p for i in 1 2; do echo $i; done".as_slice(),
    ] {
        let segments = scan_segments(line, false);
        assert_eq!(segments.len(), 1, "{:?}", line);
        match &segments[0] {
            Segment::Block {
                block_start,
                end_pos,
                closed,
                ..
            } => {
                assert_eq!(*block_start, 0, "{:?}", line);
                assert_eq!(*end_pos, line.len(), "{:?}", line);
                assert!(*closed, "{:?}", line);
            }
            Segment::Statement { cmd, .. } => panic!("expected Block, got {:?}", cmd),
            Segment::AsyncInvalid => panic!("unexpected async marker"),
            Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
            Segment::LeadingSeparator => panic!("unexpected async marker"),
            Segment::StrayCloser { .. } => panic!("unexpected async marker"),
        }
    }
}

/// A `time` prefix written alone before a `{` joins the group's span; a `time`
/// word with arguments after it stays command data.
#[test]
fn scan_time_prefixed_group_span_starts_at_the_prefix() {
    let segments = scan_segments(b"time { echo a; } > out", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Block {
            block_start,
            end_pos,
            closed,
            ..
        } => {
            assert_eq!(*block_start, 0);
            assert_eq!(*end_pos, 22);
            assert!(*closed);
        }
        Segment::Statement { cmd, .. } => panic!("expected Block, got {:?}", cmd),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
    // `time echo { …` is a command whose argument is a brace: not a group.
    let segments = scan_segments(b"time echo { a; }", false);
    assert!(segments.len() > 1);
}

#[test]
fn scan_if_block_end_pos() {
    let segments = scan_segments(b"if x; then y; fi", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Block {
            block_start,
            end_pos,
            closed,
            ..
        } => {
            assert_eq!(*block_start, 0);
            assert_eq!(*end_pos, 16);
            assert!(*closed);
        }
        Segment::Statement { .. } => panic!("expected Block"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

#[test]
fn scan_for_block_end_pos() {
    let segments = scan_segments(b"for i in a b; do echo $i; done", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Block {
            block_start,
            end_pos,
            closed,
            ..
        } => {
            assert_eq!(*block_start, 0);
            assert_eq!(*end_pos, 30);
            assert!(*closed);
        }
        Segment::Statement { .. } => panic!("expected Block"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

#[test]
fn scan_case_block_end_pos() {
    let segments = scan_segments(b"case x in a) echo 1;; esac", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Block {
            block_start,
            end_pos,
            closed,
            ..
        } => {
            assert_eq!(*block_start, 0);
            assert_eq!(*end_pos, 26);
            assert!(*closed);
        }
        Segment::Statement { .. } => panic!("expected Block"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

#[test]
fn scan_statement_no_block() {
    let segments = scan_segments(b"echo hello", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Statement { cmd: s, .. } => assert_eq!(s, b"echo hello"),
        Segment::Block { .. } => panic!("expected Statement"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

#[test]
fn scan_if_and_for_produce_different_end_pos() {
    let if_segs = scan_segments(b"if x; then y; fi", false);
    let for_segs = scan_segments(b"for i in a b; do echo $i; done", false);
    match (&if_segs[0], &for_segs[0]) {
        (
            Segment::Block {
                end_pos: if_end, ..
            },
            Segment::Block {
                end_pos: for_end, ..
            },
        ) => {
            assert_ne!(
                *if_end, *for_end,
                "if and for must produce different end_pos"
            );
        }
        _ => panic!("expected Block segments"),
    }
}

#[test]
fn scan_case_and_for_produce_different_end_pos() {
    let case_segs = scan_segments(b"case x in a) echo 1;; esac", false);
    let for_segs = scan_segments(b"for i in a b; do echo $i; done", false);
    match (&case_segs[0], &for_segs[0]) {
        (
            Segment::Block {
                end_pos: case_end, ..
            },
            Segment::Block {
                end_pos: for_end, ..
            },
        ) => {
            assert_ne!(
                *case_end, *for_end,
                "case and for must produce different end_pos"
            );
        }
        _ => panic!("expected Block segments"),
    }
}

#[test]
fn scan_if_with_leading_whitespace() {
    let segments = scan_segments(b"  if x; then y; fi", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Block {
            block_start,
            end_pos,
            closed,
            ..
        } => {
            assert_eq!(*block_start, 0);
            assert_eq!(*end_pos, 18);
            assert!(*closed);
        }
        Segment::Statement { .. } => panic!("expected Block"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

#[test]
fn scan_for_with_leading_whitespace() {
    let segments = scan_segments(b"  for i in a b; do echo $i; done", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Block {
            block_start,
            end_pos,
            closed,
            ..
        } => {
            assert_eq!(*block_start, 0);
            assert_eq!(*end_pos, 32);
            assert!(*closed);
        }
        Segment::Statement { .. } => panic!("expected Block"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

#[test]
fn scan_in_block_false_keywords() {
    let segments = scan_segments(b"if x; then y; fi", true);
    assert_eq!(segments.len(), 3);
    match (&segments[0], &segments[1], &segments[2]) {
        (
            Segment::Statement { cmd: s1, .. },
            Segment::Statement { cmd: s2, .. },
            Segment::Statement { cmd: s3, .. },
        ) => {
            assert_eq!(s1, b"if x");
            assert_eq!(s2, b"then y");
            assert_eq!(s3, b"fi");
        }
        _ => panic!("expected Statement segments when in_block=true"),
    }
}

#[test]
fn scan_statement_carries_first_byte_offset() {
    let segments = scan_segments(b"  echo a; echo b", false);
    assert_eq!(segments.len(), 2);
    match (&segments[0], &segments[1]) {
        (
            Segment::Statement {
                cmd: s1, off: o1, ..
            },
            Segment::Statement {
                cmd: s2, off: o2, ..
            },
        ) => {
            assert_eq!(*s1, b"echo a");
            assert_eq!(*o1, 2);
            assert_eq!(*s2, b"echo b");
            assert_eq!(*o2, 10);
        }
        _ => panic!("expected two statements"),
    }
}

#[test]
fn scan_semicolon_separated_statements() {
    let segments = scan_segments(b"echo a; echo b", false);
    assert_eq!(segments.len(), 2);
    match (&segments[0], &segments[1]) {
        (Segment::Statement { cmd: s1, .. }, Segment::Statement { cmd: s2, .. }) => {
            assert_eq!(s1, b"echo a");
            assert_eq!(s2, b"echo b");
        }
        _ => panic!("expected Statement segments"),
    }
}

#[test]
fn scan_comment_skipped() {
    let segments = scan_segments(b"echo hello # comment", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Statement { cmd: s, .. } => assert_eq!(*s, b"echo hello"),
        _ => panic!("expected Statement"),
    }
}

#[test]
fn scan_hash_mid_word_kept() {
    // `#` inside a word is data, not a comment: the segment keeps it.
    let segments = scan_segments(b"echo a#b", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Statement { cmd: s, .. } => assert_eq!(*s, b"echo a#b"),
        _ => panic!("expected Statement"),
    }
}

#[test]
fn scan_hash_after_semicolon_is_comment() {
    // A `;` ends the word, so the following `#` begins a comment; only the
    // first statement survives, proving `word_active` is reset at separators.
    let segments = scan_segments(b"echo a;#x", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Statement { cmd: s, .. } => assert_eq!(*s, b"echo a"),
        _ => panic!("expected Statement"),
    }
}

#[test]
fn scan_comment_on_block_line() {
    // Comment after closing keyword should not prevent detection; the block
    // spans to the end of the line (the comment is part of the span; the
    // tokenizer skips it).
    let segments = scan_segments(b"if x; then y; fi # comment", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Block {
            block_start,
            end_pos,
            closed,
            ..
        } => {
            assert_eq!(*block_start, 0);
            assert_eq!(*end_pos, 26);
            assert!(*closed);
        }
        Segment::Statement { .. } => panic!("expected Block"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

#[test]
fn scan_empty_line() {
    let segments = scan_segments(b"", false);
    assert!(segments.is_empty());
}

#[test]
fn scan_only_whitespace() {
    let segments = scan_segments(b"   ", false);
    assert!(segments.is_empty());
}

#[test]
fn scan_newline_separated() {
    let segments = scan_segments(b"echo a\necho b", false);
    assert_eq!(segments.len(), 2);
    match (&segments[0], &segments[1]) {
        (Segment::Statement { cmd: s1, .. }, Segment::Statement { cmd: s2, .. }) => {
            assert_eq!(s1, b"echo a");
            assert_eq!(s2, b"echo b");
        }
        _ => panic!("expected Statement segments"),
    }
}

#[test]
fn scan_block_not_closed() {
    let segments = scan_segments(b"if x; then y;", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Block {
            block_start,
            end_pos: _,
            closed,
            ..
        } => {
            assert_eq!(*block_start, 0);
            assert!(!*closed);
        }
        Segment::Statement { .. } => panic!("expected Block"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

#[test]
fn scan_kw_len_arithmetic_with_whitespace() {
    // With leading whitespace, the position offset must be correct.
    // "  if" → block_start=0, leading_ws=2, kw_len=2, after_kw=4
    // "  for" → block_start=0, leading_ws=2, kw_len=3, after_kw=5
    // These different after_kw values must cause different end_pos values.
    let if_segs = scan_segments(b"  if x; then y; fi", false);
    let for_segs = scan_segments(b"  for i in a b; do echo $i; done", false);
    match (&if_segs[0], &for_segs[0]) {
        (
            Segment::Block {
                block_start: if_start,
                end_pos: if_end,
                ..
            },
            Segment::Block {
                block_start: for_start,
                end_pos: for_end,
                ..
            },
        ) => {
            assert_eq!(*if_start, 0, "block_start should be 0 (start of line)");
            assert_eq!(*for_start, 0, "block_start should be 0 (start of line)");
            assert_ne!(
                *if_end, *for_end,
                "different keywords must produce different end_pos"
            );
        }
        _ => panic!("expected Block segments"),
    }
}

#[test]
fn scan_block_detects_fi_after_comment_outside_quotes() {
    // Mutant MISSED 4: delete ! in scan_block line 31 affects quote toggling
    let mut quotes = Quotes::new();
    let mut start = 2usize; // start after "if"
    let (_end, closed, _) = super::super::comment::scan_block(
        b"if \"hello\" # comment\nfi",
        2,
        &mut quotes,
        &mut start,
        Closer::Fi,
        Place::Command,
    );
    assert!(closed); // fi IS detected after comment, block should be closed
    assert!(!quotes.double); // should end with quote state = false
}

#[test]
fn scan_statement_semicolon_inside_dollar_paren() {
    let segments = scan_segments(b"echo $(a; b)", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Statement { cmd: s, .. } => assert_eq!(s, b"echo $(a; b)"),
        Segment::Block { .. } => panic!("expected Statement"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

#[test]
fn scan_statement_semicolon_inside_nested_dollar_paren() {
    let segments = scan_segments(b"echo $(a $(b; c) d)", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Statement { cmd: s, .. } => assert_eq!(s, b"echo $(a $(b; c) d)"),
        Segment::Block { .. } => panic!("expected Statement"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

#[test]
fn scan_statement_semicolon_inside_backtick() {
    let segments = scan_segments(b"echo `a; b`", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Statement { cmd: s, .. } => assert_eq!(s, b"echo `a; b`"),
        Segment::Block { .. } => panic!("expected Statement"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

#[test]
fn scan_statement_semicolon_inside_dollar_paren_with_newline() {
    let segments = scan_segments(b"echo $(a\nb)", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Statement { cmd: s, .. } => assert_eq!(s, b"echo $(a\nb)"),
        Segment::Block { .. } => panic!("expected Statement"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

#[test]
fn scan_block_semicolon_inside_dollar_paren() {
    let mut quotes = Quotes::new();
    let mut start = 3usize;
    let (end, closed, _) = super::super::comment::scan_block(
        b"if $(a; b); then x; fi",
        3,
        &mut quotes,
        &mut start,
        Closer::Fi,
        Place::Command,
    );
    assert!(closed);
    assert_eq!(end, 23);
}

#[test]
fn scan_statement_plain_paren_inside_dollar_paren() {
    let segments = scan_segments(b"echo $(a (b; c) d)", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Statement { cmd: s, .. } => assert_eq!(s, b"echo $(a (b; c) d)"),
        Segment::Block { .. } => panic!("expected Statement"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

#[test]
fn scan_block_plain_paren_inside_dollar_paren() {
    let mut quotes = Quotes::new();
    let mut start = 3usize;
    let (end, closed, _) = super::super::comment::scan_block(
        b"if $(a (b; c) d); then x; fi",
        3,
        &mut quotes,
        &mut start,
        Closer::Fi,
        Place::Command,
    );
    assert!(closed);
    assert_eq!(end, 29);
}

#[test]
fn scan_statement_backtick_paren_isolated() {
    let segments = scan_segments(b"echo $(a `b) ; c` d)", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Statement { cmd: s, .. } => assert_eq!(s, b"echo $(a `b) ; c` d)"),
        Segment::Block { .. } => panic!("expected Statement"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

// A `(` inside double quotes (within `$( )`) does not open a plain-paren
// scope, so the trailing `;` still splits into a second statement.
#[test]
fn scan_statement_paren_inside_quote_within_dollar_paren() {
    let segments = scan_segments(b"echo $(x \"a(b\"); echo c", false);
    assert_eq!(segments.len(), 2);
    match (&segments[0], &segments[1]) {
        (Segment::Statement { cmd: s1, .. }, Segment::Statement { cmd: s2, .. }) => {
            assert_eq!(s1, b"echo $(x \"a(b\")");
            assert_eq!(s2, b"echo c");
        }
        _ => panic!("expected two Statement segments"),
    }
}

// A `(` inside backticks (within `$( )`) does not open a plain-paren scope.
#[test]
fn scan_statement_paren_inside_backtick_within_dollar_paren() {
    let segments = scan_segments(b"echo $(x `a(b`); echo c", false);
    assert_eq!(segments.len(), 2);
    match (&segments[0], &segments[1]) {
        (Segment::Statement { cmd: s1, .. }, Segment::Statement { cmd: s2, .. }) => {
            assert_eq!(s1, b"echo $(x `a(b`)");
            assert_eq!(s2, b"echo c");
        }
        _ => panic!("expected two Statement segments"),
    }
}

// A top-level plain `(` is not a dollar-paren scope, so the `;` inside it is
// a top-level separator and splits the line.
#[test]
fn scan_statement_top_level_paren_splits_on_semicolon() {
    let segments = scan_segments(b"echo (a; b); echo c", false);
    assert_eq!(segments.len(), 3);
    match (&segments[0], &segments[1], &segments[2]) {
        (
            Segment::Statement { cmd: s1, .. },
            Segment::Statement { cmd: s2, .. },
            Segment::Statement { cmd: s3, .. },
        ) => {
            assert_eq!(s1, b"echo (a");
            assert_eq!(s2, b"b)");
            assert_eq!(s3, b"echo c");
        }
        _ => panic!("expected three Statement segments"),
    }
}

// A plain `(` inside `$( )` adds a dollar-paren depth level, so the `;` after
// the inner `)` is not a top-level separator.
#[test]
fn scan_statement_nested_paren_inside_dollar_paren_protects_semicolon() {
    let segments = scan_segments(b"echo $(a (b); c); echo d", false);
    assert_eq!(segments.len(), 2);
    match (&segments[0], &segments[1]) {
        (Segment::Statement { cmd: s1, .. }, Segment::Statement { cmd: s2, .. }) => {
            assert_eq!(s1, b"echo $(a (b); c)");
            assert_eq!(s2, b"echo d");
        }
        _ => panic!("expected two Statement segments"),
    }
}
// A heredoc statement carries its command line (body-less) plus the body
// region (body lines plus the delimiter line, including its newline).
#[test]
fn scan_statement_heredoc_spans_body() {
    let segments = scan_segments(b"cat <<EOF\nbody\nEOF\necho after", false);
    assert_eq!(segments.len(), 2);
    match (&segments[0], &segments[1]) {
        (
            Segment::Statement {
                cmd: s1,
                off: off1,
                bodies: b1,
                ..
            },
            Segment::Statement {
                cmd: s2, off: off2, ..
            },
        ) => {
            assert_eq!(s1, b"cat <<EOF");
            assert_eq!(*off1, 0);
            assert_eq!(b1, &vec![b"body\nEOF\n".to_vec()]);
            assert_eq!(s2, b"echo after");
            assert_eq!(*off2, 19);
        }
        _ => panic!("expected two Statement segments"),
    }
}
// The statement after a heredoc starts just past the body's terminating
// newline; the heredoc statement is body-less with its body region attached.
#[test]
fn scan_statement_after_heredoc() {
    let segments = scan_segments(b"a\ncat <<Q\nx\nQ\nb", false);
    assert_eq!(segments.len(), 3);
    match (&segments[1], &segments[2]) {
        (
            Segment::Statement {
                cmd: s1,
                off: off1,
                bodies: b1,
                ..
            },
            Segment::Statement {
                cmd: s2, off: off2, ..
            },
        ) => {
            assert_eq!(s1, b"cat <<Q");
            assert_eq!(*off1, 2);
            assert_eq!(b1, &vec![b"x\nQ\n".to_vec()]);
            assert_eq!(s2, b"b");
            assert_eq!(*off2, 14);
        }
        _ => panic!("expected Statement segments"),
    }
}

// A bare `<<` with no delimiter word does not extend the statement.
#[test]
fn scan_statement_bare_heredoc_at_eol_not_extended() {
    let segments = scan_segments(b"cat <<\necho after", false);
    assert_eq!(segments.len(), 2);
    match (&segments[0], &segments[1]) {
        (Segment::Statement { cmd: s1, .. }, Segment::Statement { cmd: s2, .. }) => {
            assert_eq!(s1, b"cat <<");
            assert_eq!(s2, b"echo after");
        }
        _ => panic!("expected two Statement segments"),
    }
}

// `;` after the operator: the run is one statement; with no newline there is
// no body region (the body would follow the whole line).
#[test]
fn scan_statement_heredoc_before_semicolon_not_extended() {
    let segments = scan_segments(b"cat <<EOF ; echo x", false);
    assert_eq!(segments.len(), 2);
    match (&segments[0], &segments[1]) {
        (Segment::Statement { cmd: s1, .. }, Segment::Statement { cmd: s2, .. }) => {
            assert_eq!(s1, b"cat <<EOF");
            assert_eq!(s2, b"echo x");
        }
        _ => panic!("expected two Statement segments"),
    }
}

// A keyword-shaped body line does not close a surrounding if block; only the
// real `fi` does.
#[test]
fn scan_block_heredoc_body_fi_does_not_close() {
    let segments = scan_segments(b"if true; then cat <<EOF\nfi\nEOF\nfi", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Block {
            block_start,
            end_pos,
            closed,
            ..
        } => {
            assert_eq!(*block_start, 0);
            assert_eq!(*end_pos, 33);
            assert!(*closed);
        }
        _ => panic!("expected Block segment"),
    }
}

/// The three adjacencies on one physical line allocate the line's body stream
/// in operator order: the pre-block statement takes region 0, the block its own
/// region (append mode: its span stops at `fi`, so the trailing statement's
/// text is not swallowed), and the trailing statement the region left over.
#[test]
fn scan_pre_block_block_and_trailing_share_one_body_stream() {
    let segments = scan_segments(
        b"cat <<X; if cat <<A; then echo y; fi; cat <<B\nbodyX\nX\nbodyA\nA\nbodyB\nB",
        false,
    );
    assert_eq!(segments.len(), 3);
    match (&segments[0], &segments[1], &segments[2]) {
        (
            Segment::Statement {
                cmd: pre,
                off: pre_off,
                bodies: pre_bodies,
                ..
            },
            Segment::Block {
                block_start,
                end_pos,
                closed,
                bodies,
                ..
            },
            Segment::Statement {
                cmd: tail,
                off: tail_off,
                bodies: tail_bodies,
                ..
            },
        ) => {
            assert_eq!(pre, b"cat <<X");
            assert_eq!(*pre_off, 0);
            assert_eq!(pre_bodies, &vec![b"bodyX\nX\n".to_vec()]);
            assert_eq!(*block_start, 8, "the run start, leading space included");
            assert_eq!(*end_pos, 36, "the span stops at the closing keyword");
            assert!(*closed);
            assert_eq!(
                bodies,
                &vec![b"bodyA\nA\n".to_vec()],
                "the block's own body"
            );
            assert_eq!(tail, b"cat <<B");
            assert_eq!(*tail_off, 38);
            assert_eq!(tail_bodies, &vec![b"bodyB\nB".to_vec()]);
        }
        _ => panic!("expected Statement, Block, Statement"),
    }
}

// A same-line pid after `wait` is the POSIX builtin: a statement segment,
// not a block.
#[test]
fn scan_wait_pid_is_statement() {
    let segments = scan_segments(b"wait 123", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Statement { cmd: s, .. } => assert_eq!(s, b"wait 123"),
        Segment::Block { .. } => panic!("expected Statement"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

// A bare `wait` at end of input is the POSIX builtin.
#[test]
fn scan_bare_wait_is_statement() {
    let segments = scan_segments(b"wait", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Statement { cmd: s, .. } => assert_eq!(s, b"wait"),
        Segment::Block { .. } => panic!("expected Statement"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

// A `wait` whose next word is on a subsequent line opens a block.
#[test]
fn scan_wait_block_opens_on_subsequent_line() {
    let segments = scan_segments(b"wait\n readable %rd) x ;;\ndone", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Block {
            block_start,
            end_pos,
            closed,
            ..
        } => {
            assert_eq!(*block_start, 0);
            assert_eq!(*end_pos, 29);
            assert!(*closed);
        }
        Segment::Statement { .. } => panic!("expected Block"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

// A same-line pattern keyword after `wait` opens a block too.
#[test]
fn scan_wait_block_opens_on_same_line_keyword() {
    let segments = scan_segments(b"wait readable %rd) x ;;\ndone", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Block {
            block_start,
            end_pos,
            closed,
            ..
        } => {
            assert_eq!(*block_start, 0);
            assert_eq!(*end_pos, 28);
            assert!(*closed);
        }
        Segment::Statement { .. } => panic!("expected Block"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

/// The `function name { … }` keyword form claims the same span as the POSIX
/// `name() { … }` form: the definer word starts the block, and the trailing
/// statement is scanned from just past the closing `}`.
#[test]
fn scan_function_block_keyword_form_span() {
    let segments = scan_segments(b"function f { echo hi; }; f", false);
    assert_eq!(segments.len(), 2);
    match (&segments[0], &segments[1]) {
        (
            Segment::Block {
                block_start,
                end_pos,
                closed,
                ..
            },
            Segment::Statement { cmd, off, .. },
        ) => {
            assert_eq!(*block_start, 0);
            assert_eq!(*end_pos, 23);
            assert!(*closed);
            assert_eq!(cmd, b"f");
            assert_eq!(*off, 25);
        }
        _ => panic!("expected Block + Statement"),
    }
}

// After a function-definition block the scan resumes just past the closing
// `}`; the trailing statement's offset is measured from there.
#[test]
fn scan_function_block_trailing_statement_offset() {
    let segments = scan_segments(b"f() { :; } echo hi", false);
    assert_eq!(segments.len(), 2);
    match (&segments[0], &segments[1]) {
        (
            Segment::Block {
                end_pos, closed, ..
            },
            Segment::Statement { cmd, off, .. },
        ) => {
            assert_eq!(*end_pos, 10);
            assert!(*closed);
            assert_eq!(cmd, b"echo hi");
            assert_eq!(*off, 11);
        }
        _ => panic!("expected Block + Statement"),
    }
}

/// The byte rule of task #180: a redirect tail written behind the closing brace is
/// **part of the definer's span**, so the scan claims the whole tail (bare, glued,
/// io-number, a second redirection) and the parse layer collects it as the
/// definition's own list. A tail that stops at a plain word stops the span there,
/// and the plain word becomes the next statement — the idiom's own rule
/// (`scan_function_block_trailing_statement_offset`) one byte-list earlier.
#[test]
fn the_definer_span_claims_its_redirect_tail() {
    check_block(b"f() { :; } > a", (0, 14, true));
    check_block(b"f() { :; } >a", (0, 13, true));
    check_block(b"f() { :; } 2>&1", (0, 15, true));
    check_block(b"f() { :; } > a > b", (0, 18, true));
    check_block(b"f() { :; } >>a", (0, 14, true));
    // A cond operator behind the closer rides the span (task #856), so the
    // whole statement is one Block and the cond layer gates on the definer's
    // status; a redirect tail claims first, then the operator.
    check_block(b"f() { :; } || echo no", (0, 21, true));
    check_block(b"f() { :; } && echo yes", (0, 22, true));
    check_block(b"f() { :; } > a || echo no", (0, 25, true));
    check_block(b"f() { :; } || { echo b; }", (0, 25, true));
    check_block(b"f() { :; } || ( echo b )", (0, 24, true));
    // Stopped mid-list: the redirection in front of the plain word is the
    // definition's, the plain word is the statement the scan resumes on.
    let segments = scan_segments(b"f() { :; } > a f", false);
    assert_eq!(segments.len(), 2);
    match (&segments[0], &segments[1]) {
        (
            Segment::Block {
                block_start,
                end_pos,
                closed,
                ..
            },
            Segment::Statement { cmd, off, .. },
        ) => {
            assert_eq!((*block_start, *end_pos, *closed), (0, 14, true));
            assert_eq!(cmd, b"f");
            assert_eq!(*off, 15);
        }
        _ => panic!("expected Block + Statement"),
    }
}

// The block's exclusive end is the byte after the `}` and the scan resumes
// one byte further: with no separating space, the first byte of the next
// word sits in the resume gap (`}echo` yields the statement `cho hi` — a
// degenerate input both fdshell and bash reject, pinned to pin the resume).
#[test]
fn scan_function_block_resume_gap_eats_glued_byte() {
    let segments = scan_segments(b"f() { :; }echo hi", false);
    assert_eq!(segments.len(), 2);
    match (&segments[0], &segments[1]) {
        (
            Segment::Block {
                end_pos, closed, ..
            },
            Segment::Statement { cmd, off, .. },
        ) => {
            assert_eq!(*end_pos, 10);
            assert!(*closed);
            assert_eq!(cmd, b"cho hi");
            assert_eq!(*off, 11);
        }
        _ => panic!("expected Block + Statement"),
    }
}

/// `open_block`'s `def_start` is the run start plus the run's **own** leading
/// whitespace, and the definer gate walks `line` from there. The ws=2 rows of
/// `scan_kw_len_arithmetic_with_whitespace` measure that sum only as a
/// subtraction (their runs start at 0, where a product still answers 0), so the
/// last row here is the neighbour that measures it as a multiplication: the run
/// starts inside the line and has whitespace of its own, a product moves
/// `def_start` past the `{`, the definer stops being a block, and the row goes
/// red (CATCHING_MUTANTS rule 3: pin the neighbour, not only the equality case).
#[test]
fn the_definer_gate_measures_the_run_offset_plus_its_whitespace() {
    check_block(b" f() { :; }", (0, 11, true));
    check_block(b"f() { :; }", (0, 10, true));
    check_segments(b"echo a;   f() { :; }", &[(7, 20, true)]);
}

/// A `;`-terminated heredoc statement before a function definition and a
/// heredoc statement after it: the line's body stream is allocated in operator
/// order, so the pre-block statement takes region 0, the definition claims
/// **its own** region (the mode rule of `segment/block/claim.rs`: here the
/// definer's text has no operator, so it claims none), and the trailing
/// statement takes the region left over.
/// (Task #240: on master the trailing statement was fed the pre-block
/// statement's region — `bodyX` plus its delimiter line as content.)
#[test]
fn scan_pre_block_function_and_trailing_share_one_body_stream() {
    check_shapes(
        b"cat <<X; f() { echo hi; }; f; cat <<B\nbodyX\nX\nbodyB\nB",
        &[
            ("S", 0, 0, false, vec![b"bodyX\nX\n".to_vec()]),
            ("B", 8, 25, true, vec![]),
            ("S", 27, 0, false, vec![]),
            ("S", 30, 0, false, vec![b"bodyB\nB".to_vec()]),
        ],
    );
}

// Two pre-block operators: the trailing statement takes region 2 of the line.
#[test]
fn scan_two_pre_block_heredocs_and_function_take_their_regions() {
    check_shapes(
        b"cat <<X; cat <<Y; f() { echo hi; }; f; cat <<B\nbodyX\nX\nbodyY\nY\nbodyB\nB",
        &[
            ("S", 0, 0, false, vec![b"bodyX\nX\n".to_vec()]),
            ("S", 9, 0, false, vec![b"bodyY\nY\n".to_vec()]),
            ("B", 17, 34, true, vec![]),
            ("S", 36, 0, false, vec![]),
            ("S", 39, 0, false, vec![b"bodyB\nB".to_vec()]),
        ],
    );
}

// The `function name { … }` keyword form shares the POSIX form's rule.
#[test]
fn scan_pre_block_function_keyword_form_shares_body_stream() {
    check_shapes(
        b"cat <<X; function f { echo hi; }; f; cat <<B\nbodyX\nX\nbodyB\nB",
        &[
            ("S", 0, 0, false, vec![b"bodyX\nX\n".to_vec()]),
            ("B", 8, 32, true, vec![]),
            ("S", 34, 0, false, vec![]),
            ("S", 37, 0, false, vec![b"bodyB\nB".to_vec()]),
        ],
    );
}

/// The definition ends the physical line: the resume is pushed past every body
/// region of the line, so the body lines are never emitted as statements (on
/// master `bodyX` ran as a command — rc 1).
#[test]
fn scan_function_block_ending_line_skips_body_regions() {
    check_shapes(
        b"cat <<X; f() { echo hi; }\nbodyX\nX",
        &[
            ("S", 0, 0, false, vec![b"bodyX\nX".to_vec()]),
            ("B", 8, 25, true, vec![]),
        ],
    );
}

// Heredoc statement between the definition and the call: same rule.
#[test]
fn scan_heredoc_between_function_block_and_call_shares_body_stream() {
    check_shapes(
        b"cat <<X; f() { echo hi; }; cat <<B; f\nbodyX\nX\nbodyB\nB",
        &[
            ("S", 0, 0, false, vec![b"bodyX\nX\n".to_vec()]),
            ("B", 8, 25, true, vec![]),
            ("S", 27, 0, false, vec![b"bodyB\nB".to_vec()]),
            ("S", 36, 0, false, vec![]),
        ],
    );
}

/// A `;`-terminated here-doc **inside** the definer's text: the region starts
/// past the closing brace, so the definition claims it (append mode, task #305)
/// and the trailing call is a plain body-less statement. The span end is
/// unchanged by the claim — the region bytes travel as `bodies`, never as span.
#[test]
fn scan_function_block_with_a_terminated_operator_appends_its_regions() {
    check_shapes(
        b"f() { cat <<E; }; f\nbody\nE",
        &[
            ("B", 0, 16, true, vec![b"body\nE".to_vec()]),
            ("S", 18, 0, false, vec![]),
        ],
    );
}

/// The same line with an operator **before** the definition: the stream is
/// global and per-line, so the pre-block statement owns region 0 and the
/// definer its own region 1 (the skip is anchored at the physical line start).
#[test]
fn scan_pre_block_operator_shifts_the_function_claim() {
    check_shapes(
        b"cat <<X; f() { cat <<E; }; f\nbodyX\nX\nbodyE\nE",
        &[
            ("S", 0, 0, false, vec![b"bodyX\nX\n".to_vec()]),
            ("B", 8, 25, true, vec![b"bodyE\nE".to_vec()]),
            ("S", 27, 0, false, vec![]),
        ],
    );
}

/// Two definers on one line, each with its own `;`-terminated here-doc: each
/// claims its own region of the line's stream, in operator order, and the calls
/// between and after them are body-less statements (task #305).
#[test]
fn scan_two_function_blocks_take_their_own_regions() {
    check_shapes(
        b"f() { cat <<E; }; f; g() { cat <<F; }; g\none\nE\ntwo\nF",
        &[
            ("B", 0, 16, true, vec![b"one\nE\n".to_vec()]),
            ("S", 18, 0, false, vec![]),
            ("B", 20, 37, true, vec![b"two\nF".to_vec()]),
            ("S", 39, 0, false, vec![]),
        ],
    );
}

/// The multi-line definer stays **extension** mode: its delimiter lines are
/// inside the span, the span carries the whole block text verbatim, and the
/// segment carries no bodies (the green `heredoc_in_function_body` pin).
#[test]
fn scan_multi_line_function_body_claims_no_bodies() {
    check_shapes(
        b"f() { cat <<EOF\nin-func\nEOF\n}; f",
        &[("B", 0, 29, true, vec![]), ("S", 31, 0, false, vec![])],
    );
}

/// A keyword block written **behind** the definition on the same line must not
/// re-scan the regions the definition claimed: the block ends the line, so the
/// floor the line already carries outranks its own resume (`Book::rewind`,
/// task #305). On master the trailing block reset the floor and the two body
/// lines were emitted as statements (`body` ran as a command).
#[test]
fn scan_trailing_block_after_a_function_heredoc_keeps_the_line_floor() {
    check_shapes(
        b"f() { cat <<E; }; if :; then :; fi\nbody\nE",
        &[
            ("B", 0, 16, true, vec![b"body\nE".to_vec()]),
            ("B", 17, 34, true, vec![]),
        ],
    );
}

/// A `{ …; }` group written **behind** a block that claimed a region of the
/// line, with a statement after the group's own `;`: the group's span ends its
/// **statement**, not the physical line, so it keeps its own resume and the
/// trailing statement is scanned; the floor the line carries
/// (`Book::rewind`'s `line_ends`, task #305) still keeps the line's final flush
/// out of the region. With the group's span taken as line-ending the trailing
/// statement fell into the region and was dropped.
#[test]
fn scan_group_behind_a_block_heredoc_keeps_its_own_resume() {
    check_shapes(
        b"f() { cat <<E; }; { :; }; echo t\nbody\nE",
        &[
            ("B", 0, 16, true, vec![b"body\nE".to_vec()]),
            ("B", 18, 24, true, vec![]),
            ("S", 26, 0, false, vec![]),
        ],
    );
    check_shapes(
        b"if :; then cat <<E; fi; { :; }; echo t\nbody\nE",
        &[
            ("B", 0, 22, true, vec![b"body\nE".to_vec()]),
            ("B", 24, 30, true, vec![]),
            ("S", 32, 0, false, vec![]),
        ],
    );
}

/// A `;`-terminated here-doc statement **before** a `{ …; }` group and a
/// statement after the group's own `;`: the line's body stream is allocated in
/// operator order, so the pre-block statement takes region 0 and the trailing
/// statement the region left over (the rule task #240 pins for a function
/// definition). The group keeps its **own** resume at its statement end, and the
/// pre-block region floors only the line's final flush (task #332). On master the
/// resume was floored with the pre-block region end, so the trailing statement
/// landed inside the region and was dropped.
#[test]
fn scan_pre_block_group_and_trailing_share_one_body_stream() {
    check_shapes(
        b"cat <<X; { echo a; }; cat <<B\nbodyX\nX\nbodyB\nB",
        &[
            ("S", 0, 0, false, vec![b"bodyX\nX\n".to_vec()]),
            ("B", 9, 20, true, vec![]),
            ("S", 22, 0, false, vec![b"bodyB\nB".to_vec()]),
        ],
    );
    check_shapes(
        b"cat <<E; { :; }; echo t\nbody\nE",
        &[
            ("S", 0, 0, false, vec![b"body\nE".to_vec()]),
            ("B", 9, 15, true, vec![]),
            ("S", 17, 0, false, vec![]),
        ],
    );
    // The recursion of the rule: a second group, then a here-doc statement.
    check_shapes(
        b"cat <<X; { echo a; }; { echo b; }; cat <<B\nbodyX\nX\nbodyB\nB",
        &[
            ("S", 0, 0, false, vec![b"bodyX\nX\n".to_vec()]),
            ("B", 9, 20, true, vec![]),
            ("B", 22, 33, true, vec![]),
            ("S", 35, 0, false, vec![b"bodyB\nB".to_vec()]),
        ],
    );
}

/// The `(kind, off-or-start, end_pos, closed, bodies)` face of every segment a
/// line produces, in scan order (`off` for statements, unused fields zeroed).
type Shape = (&'static str, usize, usize, bool, Vec<Vec<u8>>);

fn check_shapes(line: &[u8], want: &[Shape]) {
    let got: Vec<Shape> = scan_segments(line, false)
        .iter()
        .map(|seg| match seg {
            Segment::Statement { off, bodies, .. } => ("S", *off, 0, false, bodies.clone()),
            Segment::Block {
                block_start,
                end_pos,
                closed,
                bodies,
                ..
            } => ("B", *block_start, *end_pos, *closed, bodies.clone()),
            Segment::AsyncInvalid => ("A", 0, 0, false, Vec::new()),
            Segment::UnexpectedSemiSemi => ("A", 0, 0, false, Vec::new()),
            Segment::LeadingSeparator => ("A", 0, 0, false, Vec::new()),
            Segment::StrayCloser { .. } => ("A", 0, 0, false, Vec::new()),
        })
        .collect();
    assert_eq!(got, want, "{line:?}");
}

/// The `{ …; }` group span: the `{` to the end of the statement it opens, so
/// the trailing redirection, `&&`, and `#` comment are outside the block's own
/// text and the next statement starts after them.
#[test]
fn scan_group_statement_span() {
    check_block(b"{ echo a; }", (0, 11, true));
    check_block(b"{ echo a; } && echo b", (0, 21, true));
    check_block(b"{ { echo n; }; }", (0, 16, true));
    check_block(b"{ cat <<EOF\nhi\nEOF\n; }", (0, 22, true));
    check_block(b"{ echo a", (0, 8, false));
    check_segments(b"echo a; { echo b; }", &[(8, 19, true)]);
    check_segments(b"{ echo a; } > out; echo b", &[(0, 17, true)]);
    check_segments(b"{ echo a; } ; echo b", &[(0, 12, true)]);
    check_segments(b"{ echo a; } # note", &[(0, 12, true)]);
    check_segments(b"f() { { echo n; }; }", &[(0, 20, true)]);
}

/// A group at the start of the line, with the span end and closed flag.
fn check_block(line: &[u8], want: (usize, usize, bool)) {
    let segments = scan_segments(line, false);
    assert_eq!(segments.len(), 1, "{line:?}");
    match &segments[0] {
        Segment::Block {
            block_start,
            end_pos,
            closed,
            ..
        } => assert_eq!((*block_start, *end_pos, *closed), want, "{line:?}"),
        Segment::Statement { .. } => panic!("{line:?} must be a group block"),
        Segment::AsyncInvalid => panic!("{line:?} must be a group block"),
        Segment::UnexpectedSemiSemi => panic!("{line:?} must be a group block"),
        Segment::LeadingSeparator => panic!("{line:?} must be a group block"),
        Segment::StrayCloser { .. } => panic!("{line:?} must be a group block"),
    }
}

/// The block spans a line produces, in order (statements are not listed).
fn check_segments(line: &[u8], want: &[(usize, usize, bool)]) {
    let blocks: Vec<(usize, usize, bool)> = scan_segments(line, false)
        .iter()
        .filter_map(|s| match s {
            Segment::Block {
                block_start,
                end_pos,
                closed,
                ..
            } => Some((*block_start, *end_pos, *closed)),
            Segment::Statement { .. } => None,
            Segment::AsyncInvalid => None,
            Segment::UnexpectedSemiSemi => None,
            Segment::LeadingSeparator => None,
            Segment::StrayCloser { .. } => None,
        })
        .collect();
    assert_eq!(blocks, want, "{line:?}");
}

/// A brace-shaped **word** is a command word, never a group opener: brace
/// expansion, the glued command name, and the glued `{;` (a bash syntax error)
/// stay statements. A brace behind the tokenizer's pipe is the exception task #186
/// made: it is an opener, so the `;` inside the braces sits inside the claimed span
/// and the line stays a single run (its byte rule is
/// `segment/group/prefix/tests.rs::pipeline_pipe_before_the_brace_is_the_stage_arm`).
/// Task #467: on the glued rows the *word* stays a statement exactly as before,
/// but the lone `}` that closes no open group is now the stray-closer segment
/// of bash's rule (bash 5.3.9 rc 2, nothing run; house rc 1) — the rows whose
/// brace is an **argument** (`echo {`, `echo }`) gain no stray at all, the
/// place gate answers first there. The stage row's `}` closes the brace it opened,
/// so it carries no stray either.
#[test]
fn scan_brace_words_are_statements() {
    for line in [
        b"echo {".as_slice(),
        b"echo }",
        b"{a,b} echo x",
        b"{1..5} echo x",
        b"{}; echo hi",
    ] {
        let segments = scan_segments(line, false);
        assert!(
            segments
                .iter()
                .all(|s| matches!(s, Segment::Statement { .. })),
            "{line:?} must be statements"
        );
        assert!(!segments.is_empty(), "{line:?}");
    }
    for line in [
        b"{echo hi; }".as_slice(),
        b"{; echo a; }",
        b"echo a| { echo b; }",
    ] {
        let segments = scan_segments(line, false);
        assert!(
            segments
                .iter()
                .all(|s| matches!(s, Segment::Statement { .. } | Segment::StrayCloser { .. })),
            "{line:?} must be statements beside the stray closer"
        );
        assert!(
            segments
                .iter()
                .any(|s| matches!(s, Segment::Statement { .. })),
            "the glued word's own run stays a statement: {line:?}"
        );
    }
}

/// The run path is the ask-site of task #467: at the top level (nothing open),
/// a run whose **first word** is the brace closer yields
/// [`Segment::StrayCloser`] at the word's own offset — bash 5.3.9 refuses the
/// whole line (measured 2026-11-07: rc 2, nothing run; the house rc is 1). The
/// glued-definer sibling claims its closer inside the definer span, so no stray
/// segment appears there; the `comment` walk keeps its not-recording policy for
/// braces (`Pairing::observe`).
#[test]
fn a_run_first_word_brace_at_the_top_level_reports_stray() {
    let off: Vec<usize> = scan_segments(b"echo a; }", false)
        .iter()
        .filter_map(|s| match s {
            Segment::StrayCloser { off } => Some(*off),
            _ => None,
        })
        .collect();
    assert_eq!(off, vec![8], "the stray word's own offset in the line");

    assert!(
        !scan_segments(b"f(){ :; }; f", false)
            .iter()
            .any(|s| matches!(s, Segment::StrayCloser { .. })),
        "the definer span claims its closer"
    );
}

/// The quote gate measures the keyword's own bytes **where they lie in the
/// line**, so the offset the run path hands it — the run's start plus the run's
/// leading whitespace — must be the word's own offset. Both sides of it: a
/// quote-removed text (the token-level reading the gate's own doc names) whose
/// bytes sit inside a quote region is word data, and the same text read at an
/// offset where its bytes are the line's own bytes is the closer it reads as
/// (task #141's rule, at the run path's arithmetic).
#[test]
fn the_stray_decision_measures_the_word_where_its_bytes_lie() {
    // `echo x;   "fi"` — the word's bytes are at 11, inside the quotes.
    assert!(
        !is_stray_closer(b"echo x;   \"fi\"", b"fi", 11),
        "a word whose bytes lie in a quote region is word data"
    );
    // `echo x;   fi` — the run's own bytes: the bare closer of task #436.
    assert!(
        is_stray_closer(b"echo x;   fi", b"fi", 10),
        "the same text whose bytes are the line's is the closer"
    );
}

/// Inside a block body (`in_block = true`) the group braces are plain words:
/// the body's own statements run as written.
#[test]
fn scan_group_in_block_is_statements() {
    let segments = scan_segments(b"{ echo a; }", true);
    // The braces are words: the body's runs flush as the line's statements.
    assert_eq!(segments.len(), 2);
    assert!(matches!(segments[0], Segment::Statement { .. }));
}

// Task #130: a `;` (or a newline) written inside a quoted `$( … )`, `${ … }`
// or backtick region is region content, so the statement is not split there.
#[test]
fn separator_inside_a_quoted_region_does_not_split_a_statement() {
    let cases: &[(&[u8], &[&[u8]])] = &[
        (
            b"echo \"$(printf \"a; b\")\"",
            &[b"echo \"$(printf \"a; b\")\""],
        ),
        (
            b"echo \"`printf \"a; b\"`\"",
            &[b"echo \"`printf \"a; b\"`\""],
        ),
        (b"echo \"${u:-\"a; b\"}\"", &[b"echo \"${u:-\"a; b\"}\""]),
        (
            b"echo \"$(printf \"a; b\")\"; echo after",
            &[b"echo \"$(printf \"a; b\")\"", b"echo after"],
        ),
        (
            b"echo \"$(printf \"a; b\")\" && echo ok",
            &[b"echo \"$(printf \"a; b\")\" && echo ok"],
        ),
        (
            b"echo \"$(printf \"a\nb\")\"",
            &[b"echo \"$(printf \"a\nb\")\""],
        ),
    ];
    for (line, want) in cases {
        let got = statements(line);
        let want: Vec<Vec<u8>> = want.iter().map(|w| w.to_vec()).collect();
        assert_eq!(got, want, "{line:?}");
    }
}

/// Each segment's bytes: a statement's command text, a block's whole span.
fn statements(line: &[u8]) -> Vec<Vec<u8>> {
    scan_segments(line, false)
        .iter()
        .map(|segment| match segment {
            Segment::Statement { cmd, .. } => cmd.to_vec(),
            Segment::Block {
                block_start,
                end_pos,
                ..
            } => line.get(*block_start..*end_pos).unwrap_or(b"").to_vec(),
            Segment::AsyncInvalid => Vec::new(),
            Segment::UnexpectedSemiSemi => Vec::new(),
            Segment::LeadingSeparator => Vec::new(),
            Segment::StrayCloser { .. } => Vec::new(),
        })
        .collect()
}

/// A `'…'` span is one opaque literal word (task #141): the separator, pipe,
/// `&&` or newline written in it never splits a statement, and the span's
/// metacharacters are data.
#[test]
fn separators_inside_a_single_quote_span_are_data() {
    let cases: &[(&[u8], &[&[u8]])] = &[
        (b"echo 'a; b'", &[b"echo 'a; b'"]),
        (b"echo 'a\nb'", &[b"echo 'a\nb'"]),
        (b"echo 'a && b'", &[b"echo 'a && b'"]),
        (b"echo 'a | b'", &[b"echo 'a | b'"]),
        (b"echo 'a; b'; echo after", &[b"echo 'a; b'", b"echo after"]),
        (b"echo 'a' && echo ok", &[b"echo 'a' && echo ok"]),
        // An empty span is a word of its own, and it separates nothing.
        (b"echo '' ; echo after", &[b"echo ''", b"echo after"]),
        // The span and a `"` region nest independently: the `'` in `"` is data
        // and the `"` in `'` is data.
        (b"echo \"a'b;c\"; echo x", &[b"echo \"a'b;c\"", b"echo x"]),
        (b"echo 'a\"b;c'; echo x", &[b"echo 'a\"b;c'", b"echo x"]),
    ];
    for (line, want) in cases {
        let got = statements(line);
        let want: Vec<Vec<u8>> = want.iter().map(|w| w.to_vec()).collect();
        assert_eq!(got, want, "{line:?}");
    }
}

/// A block keyword written in a `'…'` span opens and closes nothing (task
/// #141): the block below is closed by the real `fi`, and the quoted `then`,
/// `done`, `fi` are command words.
#[test]
fn quoted_keywords_do_not_open_or_close_blocks() {
    // `'fi'` as an argument: the statement is one command, the block is intact.
    check_block(b"if true; then echo 'fi'; fi", (0, 27, true));
    // `'then'` is not the opener: the run is a plain command statement.
    assert_eq!(
        statements(b"if true; 'then' echo x; fi"),
        vec![b"if true; 'then' echo x; fi".to_vec()],
        "the quoted `then` opens nothing, so the whole line is one statement"
    );
    // A quoted `done` in a loop body does not close it.
    check_block(b"while true; do echo 'done'; done", (0, 32, true));
}

/// Task #232: a keyword block that opens after `&&` / `||` is a cond part
/// inside the run: the run stays **one statement** covering the whole block
/// text (the block's own `;` are not top-level separators), every opener
/// spelling joins the run, the `time` prefix rides inside it, and the trailing
/// `;` after the closing keyword ends the statement as usual.
#[test]
fn midrun_keyword_block_stays_one_statement_in_the_run() {
    for line in [
        b"true && while :; do echo hi; break; done".as_slice(),
        b"echo a && if true; then echo b; fi".as_slice(),
        b"true && for i in 1 2; do echo $i; done".as_slice(),
        b"true && until :; do echo u; break; done".as_slice(),
        b"true && case x in x) echo cx;; esac".as_slice(),
        b"true && f() { echo F; } && f".as_slice(),
        b"true && time while :; do :; break; done".as_slice(),
        b"x && time -p while :; do :; break; done".as_slice(),
        b"true && time { echo g; }".as_slice(),
        b"true && while :; do\necho hi\nbreak\ndone".as_slice(),
        b"true && while :; do echo hi; break; done && echo y".as_slice(),
    ] {
        assert_eq!(statements(line), vec![line.to_vec()], "{line:?}");
    }
    // The closer's `;` ends the statement: the tail is its own statement.
    assert_eq!(
        statements(b"true && while :; do echo hi; break; done; echo tail"),
        vec![
            b"true && while :; do echo hi; break; done".to_vec(),
            b"echo tail".to_vec(),
        ]
    );
    // Task #292, the **stage** arm: a keyword block that opens right behind a
    // `|` is skipped whole inside the run too, so the whole pipeline is one
    // statement and the pipeline parser splits the stages.
    for line in [
        b"echo a | while :; do echo b; break; done".as_slice(),
        b"echo a|while :; do echo b; break; done".as_slice(),
        b"echo a | if :; then echo y; fi".as_slice(),
        b"echo a | for x in 1 2; do echo $x; done".as_slice(),
        b"echo a | until :; do echo u; break; done".as_slice(),
        b"echo a | case x in x) echo cx;; esac".as_slice(),
        b"echo a | f() { echo F; }".as_slice(),
        b"echo a | while :; do\necho b\nbreak\ndone".as_slice(),
        b"echo a | time while :; do :; break; done".as_slice(),
        // A quote byte directly before the pipe is the pipe token's own boundary
        // (`echo x"|"| while …`): the quoted `|` is word content, the byte after
        // it is the pipeline pipe, and the scanner agrees with the tokenizer.
        b"echo x\"|\"| while :; do echo b; break; done".as_slice(),
    ] {
        assert_eq!(statements(line), vec![line.to_vec()], "{line:?}");
    }
    // The closer's `;` ends the statement, and a trailing operator written
    // before that separator stays with the run (the midrun span's rule).
    assert_eq!(
        statements(b"echo a | while :; do echo b; break; done; echo tail"),
        vec![
            b"echo a | while :; do echo b; break; done".to_vec(),
            b"echo tail".to_vec(),
        ]
    );
    assert_eq!(
        statements(b"echo a | while :; do echo b; break; done | cat"),
        vec![b"echo a | while :; do echo b; break; done | cat".to_vec()]
    );
    assert_eq!(
        statements(b"echo a | while :; do echo b; break; done && echo y"),
        vec![b"echo a | while :; do echo b; break; done && echo y".to_vec()]
    );
    // An unclosed stage block: the span resumes at the end of input, so the
    // statement is the whole run and the parse layer reports the missing closer.
    assert_eq!(
        statements(b"echo a | while :; do echo b; break"),
        vec![b"echo a | while :; do echo b; break".to_vec()]
    );
    // The pipe byte's own guards, the tokenizer's rule (LESSONS: the byte-level
    // and token-level rules must agree): a `|` absorbed into a `>`-terminated
    // operator word and an escaped `\|` are word content, so the run splits at
    // its `;` as a keyword-shaped argument's run does. A `||` pair is the
    // cond-part arm's, which owns the same span (task #232).
    // Task #436 adds the fifth segment on every row here: the run's `done` is a
    // closer word in command position with nothing open, which bash's grammar
    // refuses (measured rc 2 for all four rows), so the scan marks it.
    for line in [
        b"echo a>| while :; do echo b; break; done".as_slice(),
        b"echo a%>| while :; do echo b; break; done".as_slice(),
        b"echo a&>| while :; do echo b; break; done".as_slice(),
        b"echo a\\| while :; do echo b; break; done".as_slice(),
    ] {
        assert_eq!(
            statements(line).len(),
            5,
            "{line:?}: no pipeline pipe in the run, so its `;` splits it"
        );
    }
    assert_eq!(
        statements(b"echo a|| while :; do echo b; break; done"),
        vec![b"echo a|| while :; do echo b; break; done".to_vec()],
        "the cond-part arm owns the `||` pair's span (task #232)"
    );
    // A keyword-shaped *argument* of a stage stays word data: the run splits.
    // The `done` at the run's end is a closer word in command position with
    // nothing open, so task #436's marker leads the list (bash measures rc 2).
    assert_eq!(
        statements(b"echo a | echo while :; do echo b; done"),
        vec![
            Vec::new(),
            b"echo a | echo while :".to_vec(),
            b"do echo b".to_vec(),
            b"done".to_vec(),
        ]
    );
    // A keyword at a line start in an argument position is word data too.
    assert_eq!(
        statements(b"echo if\ntrue"),
        vec![b"echo if".to_vec(), b"true".to_vec()]
    );
}

/// Task #232 regression: the run-start block path is untouched by the mid-run
/// span — a run-start keyword is still a `Segment::Block` with its span, and a
/// block that stays unclosed mid-run is a plain statement (the parse layer
/// reports the missing closer).
#[test]
fn run_start_blocks_and_unclosed_midruns_keep_their_shapes() {
    check_block(b"while :; do echo hi; break; done", (0, 32, true));
    check_block(b"if true; then echo t; fi", (0, 24, true));
    // Unclosed mid-run: one statement, the parse reports the missing closer.
    assert_eq!(
        statements(b"true && while :; do echo hi"),
        vec![b"true && while :; do echo hi".to_vec()]
    );
    assert_eq!(statements(b"true && if"), vec![b"true && if".to_vec()]);
}

/// The plain `&` written **inside a block's text** is a separator inside the
/// span, not the statement split's async marker (task #354): the block-opener
/// gate owns the run, so every closer form — `& ;;`, `&;;`, `& ;;esac`,
/// `& esac`, the glued multi-line arm, the `& }` of a group, the `&` of a
/// function body, the `&`-terminated condition — yields one closed
/// `Segment::Block`, and the `&` stays in the span's text.
#[test]
fn scan_ampersand_inside_block_text_stays_in_the_span() {
    for line in [
        b"case x in x) echo a & ;; esac".as_slice(),
        b"case x in x) echo a &;; esac".as_slice(),
        b"case x in x) echo a & ;;esac".as_slice(),
        b"case x in x) echo a & esac".as_slice(),
        b"case x in x) echo a &\nesac".as_slice(),
        b"if true & then echo x; fi".as_slice(),
        b"if true; then echo x & fi".as_slice(),
        b"for i in 1; do echo hi & done".as_slice(),
        b"while :; do echo hi & break; done".as_slice(),
        b"{ echo hi & }".as_slice(),
        b"f(){ echo hi & }".as_slice(),
    ] {
        let segments = scan_segments(line, false);
        assert_eq!(
            segments.len(),
            1,
            "{:?} -> {} segments",
            line,
            segments.len()
        );
        match &segments[0] {
            Segment::Block {
                block_start,
                end_pos,
                closed,
                ..
            } => {
                assert_eq!(*block_start, 0, "{:?}", line);
                assert_eq!(*end_pos, line.len(), "{:?}", line);
                assert!(*closed, "span not closed: {:?}", line);
            }
            Segment::Statement { cmd, .. } => {
                panic!("expected one closed Block, got a statement split: {cmd:?}")
            }
            Segment::AsyncInvalid => panic!("unexpected async marker: {:?}", line),
            Segment::UnexpectedSemiSemi => panic!("unexpected async marker: {:?}", line),
            Segment::LeadingSeparator => panic!("unexpected async marker: {:?}", line),
            Segment::StrayCloser { .. } => panic!("unexpected async marker: {:?}", line),
        }
    }
    // A function block plus a tail command: the span ends at the `}`, the tail
    // is its own statement.
    let segments = scan_segments(b"f(){ echo hi & }; f", false);
    assert_eq!(segments.len(), 2);
    match &segments[0] {
        Segment::Block {
            block_start,
            end_pos,
            closed,
            ..
        } => {
            assert_eq!((*block_start, *end_pos, *closed), (0, 16, true));
        }
        Segment::Statement { .. } => panic!("expected the function block first"),
        Segment::AsyncInvalid => panic!("expected the function block first"),
        Segment::UnexpectedSemiSemi => panic!("expected the function block first"),
        Segment::LeadingSeparator => panic!("expected the function block first"),
        Segment::StrayCloser { .. } => panic!("expected the function block first"),
    }
    match &segments[1] {
        Segment::Statement { cmd, .. } => assert_eq!(*cmd, b"f".as_slice()),
        Segment::Block { .. } => panic!("expected the tail statement"),
        Segment::AsyncInvalid => panic!("expected the tail statement"),
        Segment::UnexpectedSemiSemi => panic!("expected the tail statement"),
        Segment::LeadingSeparator => panic!("expected the tail statement"),
        Segment::StrayCloser { .. } => panic!("expected the tail statement"),
    }
}

/// The gate does **not** widen the statement split: a plain `&` outside any
/// block is the async marker exactly as before (the span's text loses the `&`),
/// and a `;;` behind it is the invalid split the `peek` guard catches — the
/// guard is untouched, so `echo a & ;; echo b` is still `AsyncInvalid` at
/// statement level and inside a block body (`in_block = true`).
#[test]
fn scan_ampersand_outside_a_block_is_unchanged() {
    let segments = scan_segments(b"echo hi &", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Statement { cmd, .. } => assert_eq!(*cmd, b"echo hi".as_slice()),
        Segment::Block { .. } => panic!("expected the async statement"),
        Segment::AsyncInvalid => panic!("expected the async statement"),
        Segment::UnexpectedSemiSemi => panic!("expected the async statement"),
        Segment::LeadingSeparator => panic!("expected the async statement"),
        Segment::StrayCloser { .. } => panic!("expected the async statement"),
    }
    for in_block in [false, true] {
        for line in [
            b"echo a & ;; echo b".as_slice(),
            b"echo a &;;echo b".as_slice(),
        ] {
            let segments = scan_segments(line, in_block);
            assert_eq!(segments.len(), 3, "{:?} in_block={in_block}", line);
            assert!(
                matches!(segments[0], Segment::AsyncInvalid),
                "the peek guard must still fire: {:?} in_block={in_block}",
                line
            );
            assert!(
                matches!(segments[1], Segment::UnexpectedSemiSemi),
                "the pair answers at its head byte (task #423): {:?} in_block={in_block}",
                line
            );
        }
    }
    // A case arm whose `;;` is behind the `&` never reaches the guard: the arm's
    // scan owns the run, and with no `esac` the span simply stays open (the
    // script-level parse error, bash's rc 2).
    let segments = scan_segments(b"case x in x) echo a & ;; echo b", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Block { closed, .. } => assert!(!*closed, "the span must stay open"),
        Segment::Statement { .. } => panic!("expected the open case span"),
        Segment::AsyncInvalid => panic!("expected the open case span"),
        Segment::UnexpectedSemiSemi => panic!("expected the open case span"),
        Segment::LeadingSeparator => panic!("expected the open case span"),
        Segment::StrayCloser { .. } => panic!("expected the open case span"),
    }
}

/// The plain-`&` split (task #313) is the third adjacency on a physical line:
/// the backgrounded statement and the statement written **behind** the `&`
/// share the line's body stream in operator order, exactly as the pre-block
/// and trailing statements of
/// [`scan_pre_block_block_and_trailing_share_one_body_stream`] do. Before the
/// fix the `&` flush parked the cursor past the whole line's regions, so the
/// suffix's body lines were scanned as statements.
#[test]
fn scan_ampersand_separated_heredocs_share_one_body_stream() {
    let segments = scan_segments(b"cat <<A & cat <<B\nx\nA\ny\nB", false);
    assert_eq!(segments.len(), 2);
    match (&segments[0], &segments[1]) {
        (
            Segment::Statement {
                cmd: head,
                off: head_off,
                bodies: head_bodies,
                background: head_bg,
                midrun_open: head_mid,
                join_next: _,
                joins: _,
            },
            Segment::Statement {
                cmd: tail,
                off: tail_off,
                bodies: tail_bodies,
                background: tail_bg,
                midrun_open: tail_mid,
                join_next: _,
                joins: _,
            },
        ) => {
            assert_eq!(head, b"cat <<A");
            assert_eq!(*head_off, 0);
            assert_eq!(head_bodies, &vec![b"x\nA\n".to_vec()], "body 0: `x` + `A`");
            assert!(*head_bg, "the `&` backgrounds the run it terminates");
            assert_eq!(tail, b"cat <<B");
            assert_eq!(*tail_off, 10);
            assert_eq!(tail_bodies, &vec![b"y\nB".to_vec()], "body 1: `y` + `B`");
            assert!(!*tail_bg, "the suffix runs in the foreground");
            assert!(!*head_mid && !*tail_mid, "both heredoc runs are closed");
        }
        _ => panic!("expected two Statement segments"),
    }
}

/// Task #277 end-to-end: a run whose first word carries a `$( … )` region that
/// starts with a space is a **statement**, not an unclosed `name() {` block.
/// Ungated, the byte word split stopped inside the region, `name_len` read the
/// leading `$(` as the definer of the function `$`, and the scan claimed a block
/// that never closed (`parse error`, rc 1) where bash runs the substitution.
#[test]
fn scan_substitution_region_at_a_run_start_is_a_statement() {
    for (line, cmd, background) in [
        (
            b"$( echo true )".as_slice(),
            b"$( echo true )".as_slice(),
            false,
        ),
        (b"$( echo true)", b"$( echo true)", false),
        (b"$(  echo true )", b"$(  echo true )", false),
        (b"$( echo true ) zz", b"$( echo true ) zz", false),
        (b"x=$( echo a )", b"x=$( echo a )", false),
        (
            b"x=$( echo a )$( echo b )",
            b"x=$( echo a )$( echo b )",
            false,
        ),
        (b"$( echo true ) &", b"$( echo true )", true),
    ] {
        let segments = scan_segments(line, false);
        assert_eq!(segments.len(), 1, "{line:?} must be one segment");
        match &segments[0] {
            Segment::Statement {
                cmd: got,
                off,
                bodies,
                background: bg,
                midrun_open: mid,
                join_next: _,
                joins: _,
            } => {
                assert_eq!(*got, cmd, "{line:?} is one statement");
                assert_eq!(*off, 0, "{line:?}");
                assert!(bodies.is_empty(), "{line:?}");
                assert_eq!(*bg, background, "{line:?}");
                assert!(!*mid, "{line:?} closes nothing mid-run");
            }
            Segment::Block { closed, .. } => {
                panic!("{line:?} opened a block (closed {closed}), expected a statement")
            }
            Segment::AsyncInvalid => panic!("{line:?} is a valid split"),
            Segment::UnexpectedSemiSemi => panic!("{line:?} is a valid split"),
            Segment::LeadingSeparator => panic!("{line:?} is a valid split"),
            Segment::StrayCloser { .. } => panic!("{line:?} is a valid split"),
        }
    }
}

/// The `midrun_open` of every statement of the scan, in order.
fn midrun_stamps(line: &[u8]) -> Vec<bool> {
    scan_segments(line, false)
        .iter()
        .map(|segment| match segment {
            Segment::Statement { midrun_open, .. } => *midrun_open,
            Segment::Block { .. } => panic!("{line:?} must stay a statement"),
            Segment::AsyncInvalid => panic!("{line:?} is a valid split"),
            Segment::UnexpectedSemiSemi => panic!("{line:?} is a valid split"),
            Segment::LeadingSeparator => panic!("{line:?} is a valid split"),
            Segment::StrayCloser { .. } => panic!("{line:?} is a valid split"),
        })
        .collect()
}

/// Task #294: a construct opened **mid-run** whose closer never arrived is
/// stamped on the statement the scan flushes, so `repl/complete.rs` keeps the
/// prompt reading. Every mid-run arm is pinned on both sides — the closed twin
/// must stay unstamped, or the REPL would buffer a finished line.
#[test]
fn unclosed_midrun_stamps_the_flushed_statement() {
    for line in [
        b"true && { echo g".as_slice(),
        b"true && while :; do echo hi",
        b"echo a | while :; do echo hi",
        b"true && f() {",
        b"true || case x in x) echo c",
    ] {
        assert_eq!(midrun_stamps(line), vec![true], "{line:?}");
    }
    for line in [
        b"true && { echo g; }".as_slice(),
        b"true && while :; do echo hi; break; done",
        b"echo a | while :; do :; done",
        b"true && f() { echo hi; }",
        b"true || case x in x) echo c;; esac",
    ] {
        assert_eq!(midrun_stamps(line), vec![false], "{line:?}");
    }
}

/// The stamp is the **flush's**, not the run's: an unclosed mid-run span
/// resumes at the end of input, so every run of the flush is stamped — the
/// physical line as a whole is unfinished (the shape bash refuses to run at
/// all, and fdshell runs at EOF; README, task #294).
#[test]
fn every_statement_of_a_flush_with_an_unclosed_midrun_is_stamped() {
    assert_eq!(midrun_stamps(b"echo a; true && { echo g"), vec![true, true]);
    assert_eq!(
        midrun_stamps(b"echo a; true && { echo g; } ; echo b"),
        vec![false, false, false]
    );
}

/// The stamp inherits the scanner's region skipping: a heredoc **body** is
/// never scanned for mid-run openers, so the `true && {` line of a here-doc is
/// the body's text and the statement carrying it stays unstamped. Scanning the
/// body for openers would break this shape (LESSONS, task #294).
#[test]
fn a_heredoc_body_hides_a_midrun_opener_from_the_stamp() {
    let segments = scan_segments(b"cat <<T\ntrue && {\nT", false);
    assert_eq!(segments.len(), 1, "the body lines are not statements");
    match &segments[0] {
        Segment::Statement {
            cmd,
            midrun_open,
            bodies,
            ..
        } => {
            assert_eq!(*cmd, b"cat <<T");
            assert!(!*midrun_open, "the body's opener is body text");
            assert_eq!(bodies, &vec![b"true && {\nT".to_vec()], "the body");
        }
        Segment::Block { .. } => panic!("a here-doc statement"),
        Segment::AsyncInvalid => panic!("a valid split"),
        Segment::UnexpectedSemiSemi => panic!("a valid split"),
        Segment::LeadingSeparator => panic!("a valid split"),
        Segment::StrayCloser { .. } => panic!("a valid split"),
    }
}

/// The **word-list seed** of the run-start block span (task #306): a
/// closer-shaped word of a block's own `for` list is word data, so the span
/// covers the whole statement and the scan resumes past the block's real
/// `done`. `master` ended the span at the list word (`closed: true` at the
/// `;` after `done`), which is what made the statement unparseable. Unclosed,
/// the same seed leaves the block open (`closed: false`) — the REPL buffers the
/// line. The mid-run cond-part and pipeline-stage twins are pinned in
/// [`super::midrun`]'s tests.
#[test]
fn scan_for_block_with_a_closer_shaped_list_word() {
    let line = b"for i in done; do echo x; done";
    let segments = scan_segments(line, false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Block {
            block_start,
            end_pos,
            closed,
            ..
        } => {
            assert_eq!(*block_start, 0);
            assert_eq!(*end_pos, 30, "the whole statement is the span");
            assert!(*closed);
        }
        Segment::Statement { .. } => panic!("expected Block"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
    // Unclosed: the list word does not close the block, so the block stays open.
    let segments = scan_segments(b"for i in done", false);
    assert_eq!(segments.len(), 1);
    match &segments[0] {
        Segment::Block { closed, .. } => assert!(!*closed, "the REPL's continuation signal"),
        Segment::Statement { .. } => panic!("expected Block"),
        Segment::AsyncInvalid => panic!("unexpected async marker"),
        Segment::UnexpectedSemiSemi => panic!("unexpected async marker"),
        Segment::LeadingSeparator => panic!("unexpected async marker"),
        Segment::StrayCloser { .. } => panic!("unexpected async marker"),
    }
}

/// The `(cmd, bodies)` face of every segment a line produces: a statement's
/// command bytes with the body regions it claims (in operator order), a block's
/// span text with the regions attached to the block, the async marker `A`.
fn face(line: &[u8]) -> Vec<(Vec<u8>, Vec<Vec<u8>>)> {
    scan_segments(line, false)
        .iter()
        .map(|segment| match segment {
            Segment::Statement { cmd, bodies, .. } => (cmd.to_vec(), bodies.clone()),
            Segment::Block {
                block_start,
                end_pos,
                bodies,
                ..
            } => (
                line.get(*block_start..*end_pos).unwrap_or(b"").to_vec(),
                bodies.clone(),
            ),
            Segment::AsyncInvalid => (b"A".to_vec(), Vec::new()),
            Segment::UnexpectedSemiSemi => (b"A".to_vec(), Vec::new()),
            Segment::LeadingSeparator => (b"A".to_vec(), Vec::new()),
            Segment::StrayCloser { .. } => (b"A".to_vec(), Vec::new()),
        })
        .collect()
}

/// Task **#333**: a `#` **ends the physical line**, so the line keeps the
/// end-of-line bookkeeping a newline gets — its buffered runs are flushed with
/// **its own** body regions, and the cursor lands past every region the line
/// claimed, never inside one. At the scan level that is the whole fix: the
/// region lines are data, and a line that claims a region leaves no run behind
/// for a later line's flush.
#[test]
fn a_comment_terminated_line_flushes_its_runs_and_jumps_its_regions() {
    // The task's headline shape: the here-doc takes the region, the definer is a
    // block, and nothing of the region lines is a statement.
    assert_eq!(
        face(b"cat <<X; f() { echo hi; }; # c\nbody\nX"),
        vec![
            (b"cat <<X".to_vec(), vec![b"body\nX".to_vec()]),
            (b" f() { echo hi; }".to_vec(), Vec::new()),
        ],
    );
    // A `#`-terminated operator line owns its region: one statement, its body,
    // no `body` / `X` statements.
    assert_eq!(
        face(b"cat <<X # c\nbody\nX"),
        vec![(b"cat <<X".to_vec(), vec![b"body\nX".to_vec()])],
    );
    // A comment line that claims nothing: its own runs are flushed on its own
    // line (body-less, no operator), and the next line claims its own region.
    assert_eq!(
        face(b"echo a # c\ncat <<B\nbodyB\nB"),
        vec![
            (b"echo a".to_vec(), Vec::new()),
            (b"cat <<B".to_vec(), vec![b"bodyB\nB".to_vec()]),
        ],
    );
    // Two runs of one comment-terminated line: the line's one region goes to the
    // operator that owns it (operator order), the other run stays body-less.
    assert_eq!(
        face(b"cat <<X; echo t # c\nbody\nX"),
        vec![
            (b"cat <<X".to_vec(), vec![b"body\nX".to_vec()]),
            (b"echo t".to_vec(), Vec::new()),
        ],
    );
    // The scan resumes at the end of the claimed region, and `line_start`
    // travels with it: the text below the region is the next statement.
    assert_eq!(
        face(b"cat <<X # c\nbody\nX\necho tail"),
        vec![
            (b"cat <<X".to_vec(), vec![b"body\nX\n".to_vec()]),
            (b"echo tail".to_vec(), Vec::new()),
        ],
    );
    // A comment at the very end of input (no newline, no body line): the cursor
    // never parks on a byte it has already consumed, so the scan terminates, and
    // the starved stream claims nothing at all (the all-or-nothing line rule,
    // owner **#275**; the parse layer reports the missing delimiter).
    assert_eq!(
        face(b"cat <<X # c"),
        vec![(b"cat <<X".to_vec(), Vec::new())],
    );
}

/// A physical line that ends on a top-level `&&`/`||` is POSIX #2.9's
/// AND-IF-TERMINATOR: the run is not flushed there, so the joined list is one
/// statement whose bytes span the newline (task #492). A word-start `#` comment
/// reads the same rule with its own window (comment text is not a token), and a
/// run whose own command line wrote a `<<` is the exception: the region text
/// cannot be both inline and attached, so each physical line keeps its segment
/// (each with its own body) and `script/merge.rs` joins them in the runner.
#[test]
fn scan_a_line_ending_on_a_cond_operator_joins_the_next_line() {
    for line in [
        b"false &&\necho b".as_slice(),
        b"true ||\necho b".as_slice(),
        b"echo a && #c\necho b".as_slice(),
    ] {
        let segments = scan_segments(line, false);
        assert_eq!(segments.len(), 1, "{:?}", line);
        match &segments[0] {
            Segment::Statement {
                cmd, off, bodies, ..
            } => {
                assert_eq!(*off, 0, "{:?}", line);
                assert_eq!(*cmd, line, "{:?}", line);
                assert!(bodies.is_empty(), "{:?}", line);
            }
            _ => panic!("expected one statement, {:?}", line),
        }
    }
    // The `<<` exception: two statements, each owning its own line and body.
    let shape = b"echo a <<B &&\nbody\nB\necho b";
    let segments = scan_segments(shape, false);
    assert_eq!(segments.len(), 2, "the region line keeps its own segment");
    for segment in &segments {
        match segment {
            Segment::Statement { cmd, bodies, .. } => {
                assert!(bodies.is_empty() != cmd.ends_with(b"&&"), "{cmd:?}");
            }
            _ => panic!("expected statements, {:?}", shape),
        }
    }
}

/// The scan hands the runner the separator newlines it stepped over (task #492): the
/// region line keeps its own segment and its own body, and the run that the join carries
/// across **two** physical lines below it is one segment whose text spans them — with
/// the offsets of both join points on it, so the runner's chain writes each as a space
/// (`script/merge/chain.rs`) and the parse layer reads the chain as one line. A join
/// point of a line the scan joined is recorded; the region line's own terminator
/// newline is not, since that line is the merge's decision, not the join's.
#[test]
fn the_scan_records_the_join_points_of_the_run_that_spans_them() {
    //   c a t   < < B  && \n b o d y \n B \n e c h o   c 1  && \n e c h o   c 2  && \n e c h o   l a s t
    //   0123456789  10            15 16  17            28            39
    let shape = b"cat <<B &&\nbody\nB\necho c1 &&\necho c2 &&\necho last";
    let segments = scan_segments(shape, false);
    assert_eq!(segments.len(), 2, "the region line keeps its own segment");
    let want: [(&[u8], Vec<usize>); 2] = [
        (b"cat <<B &&", Vec::new()),
        (b"echo c1 &&\necho c2 &&\necho last", vec![10, 21]),
    ];
    for (segment, (cmd, joins)) in segments.iter().zip(want) {
        match segment {
            Segment::Statement {
                cmd: got,
                joins: got_joins,
                ..
            } => {
                assert_eq!(*got, cmd, "{shape:?}");
                assert_eq!(*got_joins, joins, "{shape:?}");
            }
            _ => panic!("expected statements, {shape:?}"),
        }
    }
}

/// Task #487: the line-leading mark fires at a **scan unit's head** (top-level
/// scan units are physical lines) and nowhere else. Fire side: `; x` and the
/// lone `;`. Silent side, every gate pinned: the byte gate (`\nx` — the
/// newline's `;`-sibling keeps its parity leniency, `x;` end-of-input), the
/// non-empty-run path (`x ; y`, `x;\ny`), the pair marks' own single-mark rule
/// (`;; x`, `x ;; y` — no double mark), and the `!in_block` gate (task #300's
/// parse trim leniency — the same input stays silent inside a block). The
/// multi-line spellings (`x\n; y` and friends) arrive as one ScriptText through
/// the top-level mechanism, so their `;` is mid-scan: measured divergences,
/// pinned at integration level like the `&` owners' deferral.
#[test]
fn the_line_leading_mark_fires_at_the_scan_unit_head_only() {
    let cases: &[(&[u8], bool, &[&str])] = &[
        (b"; x", false, &["LeadingSeparator", "Statement"]),
        (b";", false, &["LeadingSeparator"]),
        (b"\nx", false, &["Statement"]),
        (b"x;", false, &["Statement"]),
        (b"x;\ny", false, &["Statement", "Statement"]),
        (b"x ; y", false, &["Statement", "Statement"]),
        (b"; ; echo b", false, &["UnexpectedSemiSemi", "Statement"]),
        (
            b"x ;; y",
            false,
            &["UnexpectedSemiSemi", "Statement", "Statement"],
        ),
        (b"; x", true, &["Statement"]),
    ];
    for (line, in_block, want) in cases {
        assert_eq!(
            &names(line, *in_block),
            want,
            "{line:?} in_block={in_block}"
        );
    }
}

fn names(line: &[u8], in_block: bool) -> alloc::vec::Vec<&'static str> {
    super::scan_segments(line, in_block)
        .iter()
        .map(|s| match s {
            Segment::Statement { .. } => "Statement",
            Segment::Block { .. } => "Block",
            Segment::AsyncInvalid => "AsyncInvalid",
            Segment::UnexpectedSemiSemi => "UnexpectedSemiSemi",
            Segment::LeadingSeparator => "LeadingSeparator",
            Segment::StrayCloser { .. } => "StrayCloser",
        })
        .collect()
}

/// The `(background, closed)` pair of every `Segment::Block` in `segments`.
fn blocks(segments: &[Segment<'_>]) -> alloc::vec::Vec<(bool, bool)> {
    segments
        .iter()
        .filter_map(|seg| match seg {
            Segment::Block {
                background, closed, ..
            } => Some((*background, *closed)),
            _ => None,
        })
        .collect()
}

/// A bare `&` behind a closed block's closer marks the block: the `&` is the
/// statement's operator, not the block's text, so the span stops before it and
/// the scanner's split hands the block its background flag (task #705, #352's
/// family). One row per block kind, `time` included.
#[test]
fn a_trailing_ampersand_marks_the_closed_block() {
    for line in [
        b"for i in 1; do echo y; done &".as_slice(),
        b"while :; do echo y; break; done &".as_slice(),
        b"until :; do echo y; break; done &".as_slice(),
        b"if :; then echo x; fi &".as_slice(),
        b"case x in x) echo y;; esac &".as_slice(),
        b"f() { echo d; } &".as_slice(),
        b"time while :; do echo y; break; done &".as_slice(),
        b"{ echo g; } &".as_slice(),
        b"{ echo g; } & echo h".as_slice(),
    ] {
        let segments = scan_segments(line, false);
        assert_eq!(blocks(&segments), vec![(true, true)], "{line:?}");
    }
}

/// A statement written behind the block's `&` is a **separate** segment (task
/// #313's rule): the block keeps its flag, the trailing statement is scanned on
/// its own, and neither carries the `&`. The `{ …; }` group is the same carrier
/// as every other block since task #705 — its span stops at the `&` too, so the
/// tail behind it is no longer the parse layer's `GroupTrailingWord` refusal.
#[test]
fn the_statement_behind_a_blocks_ampersand_is_a_separate_segment() {
    let line = b"for i in 1; do echo y; done & echo z";
    let segments = scan_segments(line, false);
    assert_eq!(
        names(line, false),
        vec!["Block", "Statement"],
        "the `&` splits the line into two segments"
    );
    assert_eq!(
        blocks(&segments),
        vec![(true, true)],
        "the block is the job"
    );
    match &segments[1] {
        Segment::Statement {
            cmd, background, ..
        } => {
            assert_eq!(cmd, b"echo z");
            assert!(!background, "the trailing statement runs foreground");
        }
        _ => panic!("expected a statement"),
    }
}

/// Task #765: bash removed every `\<newline>` pair **before tokenizing**, so a run
/// whose head is a pair opens its block from the word the pair hides — and every
/// seed offset counts the pair's bytes. `master` read the pair's `\` as the first
/// word, so `opens_run`/`keyword_block`/`span_end`/`open_block` never saw the
/// keyword and the block stayed open. Each row is one scan arm.
#[test]
fn scan_a_pair_headed_run_opens_its_block() {
    for line in [
        // The keyword arm (`keyword_block`'s seed).
        b"\\\nif true; then echo a; fi".as_slice(),
        b"\\\nwhile false; do :; done".as_slice(),
        b"\\\nfor i in 1 2; do echo a; done".as_slice(),
        // Leading whitespace in front of the pair: the two terms of the seed sum.
        b"  \\\nif true; then echo a; fi".as_slice(),
        // The definer and the arithmetic-`for` head (`open_block`'s dispatch).
        b"\\\nf() { echo a; }".as_slice(),
        b"\\\nfor ((i=0; i<1; i=i+1)) { echo a; }".as_slice(),
        // The head's `;`-slot body (task #518's gap): the opener stands behind
        // the single `;`, so the separator arm's run gate reads the head and the
        // probe for the opener behind it starts at the seed — a seed that drops
        // the pair's bytes probes the region's own `))` and loses the block.
        b"\\\nfor ((i=0;i<2;i++)) ; { echo a; }".as_slice(),
    ] {
        let segments = scan_segments(line, false);
        assert_eq!(segments.len(), 1, "{:?}", line);
        assert!(
            matches!(&segments[0], Segment::Block { closed: true, .. }),
            "expected one closed Block for {:?}",
            line
        );
    }
}

/// The mid-run arm (`span_end`): a block opened behind a cond operator seeds past
/// the pair too, so `true && \<NL>if …` closes and the flushed statement carries no
/// mid-run stamp (the stamp is the REPL's signal for a closer that never arrived,
/// task #294).
#[test]
fn scan_a_pair_headed_block_mid_run_closes() {
    assert_eq!(
        midrun_stamps(b"true && \\\nif true; then echo a; fi"),
        vec![false],
        "the block closed, so nothing is stamped"
    );
    assert_eq!(
        midrun_stamps(b"true && \\\nif true; then echo a"),
        vec![true],
        "the unclosed twin stays stamped"
    );
}

/// Task #802's twin of `the_definer_span_claims_its_redirect_tail`: the `( … )`
/// body's span claims its redirect tail behind the closer exactly as the brace
/// body's does, and a plain word behind the `)` stops the span there.
#[test]
fn the_paren_body_span_claims_its_redirect_tail() {
    check_block(b"f() ( : ) > a", (0, 13, true));
    check_block(b"f() ( : ) >a", (0, 12, true));
    check_block(b"f() ( : ) 2>&1", (0, 14, true));
    check_block(b"f() ( : ) > a > b", (0, 17, true));
    check_block(b"f() ( : ) || echo no", (0, 20, true));
    check_block(b"f() ( : ) && echo yes", (0, 21, true));
    // Stopped mid-list: the redirection is the definition's, the plain word is the
    // statement the scan resumes on.
    let segments = scan_segments(b"f() ( : ) > a f", false);
    assert_eq!(segments.len(), 2);
    match (&segments[0], &segments[1]) {
        (
            Segment::Block {
                block_start,
                end_pos,
                closed,
                ..
            },
            Segment::Statement { cmd, off, .. },
        ) => {
            assert_eq!((*block_start, *end_pos, *closed), (0, 13, true));
            assert_eq!(cmd, b"f");
            assert_eq!(*off, 14);
        }
        _ => panic!("expected Block + Statement"),
    }
}

/// The bodyless spellings keep the run-start arm's unclosed claim, and the
/// `((`-shaped arithmetic body stays out of the opener shape (task #802).
#[test]
fn a_bodyless_definer_span_is_claimed_unclosed() {
    check_block(b"f()", (0, 3, false));
    check_block(b"f() (", (0, 5, false));
    check_block(b"f() ( )", (0, 7, false));
    check_block(b"f() (( echo x ))", (0, 16, false));
}
