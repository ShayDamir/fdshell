#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;

use super::pending_heredocs;

/// Append one continuation line the way `read_continuation` does: a
/// separating newline, then the line's own bytes (no terminating newline).
fn append(buf: &mut Vec<u8>, line: &[u8]) {
    buf.push(b'\n');
    buf.extend_from_slice(line);
}

#[test]
fn entry_single_heredoc_is_pending() {
    assert!(pending_heredocs(b"cat <<T").is_some());
    assert!(pending_heredocs(b"cat <<\"\"").is_some());
}

#[test]
fn entry_closed_block_plus_trailing_heredoc_is_pending() {
    assert!(pending_heredocs(b"if true; then cat <<T; fi; cat <<A").is_some());
    assert!(pending_heredocs(b"if true; then cat <<T; fi").is_some());
}

#[test]
fn entry_open_or_trailing_incompleteness_is_not_pending() {
    // An open block, a mid-run construct, a trailing operator and an
    // unbalanced quote are the ordinary loop's incompleteness, heredoc or
    // not: the fast path must not claim them.
    assert!(pending_heredocs(b"if true; then cat <<T").is_none());
    assert!(pending_heredocs(b"true && { cat <<T").is_none());
    assert!(pending_heredocs(b"cat <<T &&").is_none());
    assert!(pending_heredocs(b"cat <<T \"unclosed").is_none());
}

#[test]
fn entry_complete_or_hard_error_is_not_pending() {
    assert!(pending_heredocs(b"cat <<T\nbody\nT").is_none());
    // A closed block whose body has arrived is complete too: the block arm
    // must not collect on a guard that merely fires for closed blocks.
    assert!(pending_heredocs(b"if true; then cat <<T; fi\nbody\nT").is_none());
    assert!(pending_heredocs(b"cat <<").is_none());
    assert!(pending_heredocs(b"echo hi").is_none());
}

#[test]
fn advance_single_delimiter() {
    let mut buf = b"cat <<T".to_vec();
    let mut pending = pending_heredocs(&buf).unwrap();
    assert!(!pending.advance(&buf), "no body line yet");
    append(&mut buf, b"body");
    assert!(!pending.advance(&buf));
    append(&mut buf, b"T");
    assert!(pending.advance(&buf));
    assert!(pending.advance(&buf), "an emptied queue stays complete");
}

#[test]
fn advance_second_delimiter_before_first_does_not_pop() {
    let mut buf = b"cat <<X; cat <<B".to_vec();
    let mut pending = pending_heredocs(&buf).unwrap();
    append(&mut buf, b"B");
    assert!(!pending.advance(&buf), "B is body data while X is pending");
    append(&mut buf, b"bodyX");
    assert!(!pending.advance(&buf));
    append(&mut buf, b"X");
    assert!(!pending.advance(&buf), "B still owes a line after X");
    append(&mut buf, b"bodyB");
    assert!(!pending.advance(&buf));
    append(&mut buf, b"B");
    assert!(pending.advance(&buf));
}

#[test]
fn advance_two_operators_on_one_statement_keep_order() {
    let mut buf = b"cat <<A <<B".to_vec();
    let mut pending = pending_heredocs(&buf).unwrap();
    append(&mut buf, b"B");
    assert!(!pending.advance(&buf));
    append(&mut buf, b"A");
    assert!(!pending.advance(&buf), "the earlier B line does not count");
    append(&mut buf, b"B");
    assert!(pending.advance(&buf));
}

#[test]
fn advance_dash_form_matches_tabs_not_spaces() {
    let mut buf = b"cat <<-T".to_vec();
    let mut pending = pending_heredocs(&buf).unwrap();
    append(&mut buf, b" T");
    assert!(!pending.advance(&buf), "spaces are never stripped");
    append(&mut buf, b"\tT");
    assert!(pending.advance(&buf));
}

#[test]
fn advance_quoted_delimiter_matches_its_literal_word() {
    let mut buf = b"cat <<'a b'".to_vec();
    let mut pending = pending_heredocs(&buf).unwrap();
    append(&mut buf, b"ab");
    assert!(!pending.advance(&buf));
    append(&mut buf, b"a b");
    assert!(pending.advance(&buf));
}

#[test]
fn advance_empty_delimiter_needs_a_real_blank_line() {
    let mut buf = b"cat <<\"\"".to_vec();
    let mut pending = pending_heredocs(&buf).unwrap();
    assert!(!pending.advance(&buf), "no line at buffer end yet");
    append(&mut buf, b"");
    assert!(
        !pending.advance(&buf),
        "a zero-byte final line never matches"
    );
    append(&mut buf, b"next");
    assert!(
        pending.advance(&buf),
        "the blank line gains its newline and matches"
    );
}

#[test]
fn advance_body_line_looking_like_an_operator_is_opaque() {
    let mut buf = b"cat <<T".to_vec();
    let mut pending = pending_heredocs(&buf).unwrap();
    append(&mut buf, b"cat <<Z");
    assert!(
        !pending.advance(&buf),
        "a body line is data, not an operator"
    );
    append(&mut buf, b"T");
    assert!(pending.advance(&buf));
}

#[test]
fn advance_closed_block_heredoc() {
    let mut buf = b"if true; then cat <<T; fi".to_vec();
    let mut pending = pending_heredocs(&buf).unwrap();
    append(&mut buf, b"{a,b}");
    assert!(!pending.advance(&buf));
    append(&mut buf, b"T");
    assert!(pending.advance(&buf));
}

#[test]
fn advance_ampersand_split_counts_each_operator_once() {
    // The first statement's window runs to the line's end, so `B` sits in
    // both statements' windows: the queue must carry it once, or the
    // second `B` line would be waited for forever and `wait`/`exit` would
    // be swallowed as body (the integration pin is
    // `tests/repl.rs::heredocs_on_both_sides_of_an_ampersand_span_their_lines`).
    let mut buf = b"cat <<A & cat <<B".to_vec();
    let mut pending = pending_heredocs(&buf).unwrap();
    append(&mut buf, b"x");
    assert!(!pending.advance(&buf));
    append(&mut buf, b"A");
    assert!(!pending.advance(&buf), "B still owes a line after A");
    append(&mut buf, b"y");
    assert!(!pending.advance(&buf));
    append(&mut buf, b"B");
    assert!(pending.advance(&buf));
}

#[test]
fn entry_after_first_body_arrived_scans_from_the_body_stream() {
    // The block's body has arrived and only the trailing statement's is
    // owed: entry still claims the trailing delimiter, scanning from the
    // shared body stream (its lines are re-checked once, then skipped).
    let mut buf = b"if true; then cat <<T; fi; cat <<A\nbodyT\nT".to_vec();
    let mut pending = pending_heredocs(&buf).unwrap();
    assert!(!pending.advance(&buf), "A has not arrived");
    append(&mut buf, b"bodyA");
    assert!(!pending.advance(&buf));
    append(&mut buf, b"A");
    assert!(pending.advance(&buf));
}
