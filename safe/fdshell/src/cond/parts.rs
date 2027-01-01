//! The cond list's *parts*: how a part gets its share of the heredoc bodies,
//! when a part is empty, how the rest of a failed `&&` chain is skipped up
//! to the next `||`, and when an operator has no command on one of its two
//! sides — behind it ([`operators::dangling_operator`]) or in front of it
//! ([`operators::empty_left_side`]). Body allocation follows the global per-line operator
//! order (LESSONS: "A heredoc body is a property of the logical line, not of
//! a contiguous span"); the boundary scanning itself is `boundary`.

// mutants: --include-test fdshell --include-test cond_blocks --include-test group --include-test loops --include-test errexit

use super::boundary;
use crate::scan::{ScanState, heredoc};
use alloc::vec::Vec;
mod operators;

pub(crate) use operators::{dangling_operator, empty_left_side};

/// How many `&&`/`||` parts the line splits into (task #919): the same
/// boundary walk `run_list` runs, counting only. One part is the shape in
/// which a bare pipeline keeps the shell's stdin.
pub(crate) fn part_count(line: &[u8]) -> usize {
    let mut state = ScanState::new();
    let mut start = 0;
    let mut count = 0;
    loop {
        let (i, _) = boundary::next_boundary(line, start, &mut state);
        count += 1;
        if i == line.len() {
            return count;
        }
        start = i + 2;
    }
}

/// After a failing `&&` part, the next `||` (or end of line): everything up
/// to it is skipped without running. The skipped parts' body bytes are still
/// consumed (the bodies are in global operator order).
pub(crate) fn skip_to_or(
    line: &[u8],
    from: usize,
    state: &mut ScanState,
    bodies: &[Vec<u8>],
    body_idx: &mut usize,
) -> usize {
    let mut pos = from;
    loop {
        let (p, is_or) = boundary::next_boundary(line, pos, state);
        // gamma-equivalent: call_result.default on `take_bodies(line, pos, p, bodies, body_idx)` -> `::gamma_rt::default_after(take_bodies(line, pos, p, bodies, body_idx))`; invariant: the call sits in statement position, so only its `body_idx` side effect is observable
        // #[gamma::skip(call_result.default, reason = "`default_after` still performs the call, so the `body_idx` advance is unchanged", tag = "equivalent")]
        take_bodies(line, pos, p, bodies, body_idx);
        if is_or || p == line.len() {
            return p;
        }
        // gamma-equivalent: literal.int_decrement on `2` -> `1`; invariant: the next boundary scan rescans forward from any byte of the operator run and lands on the same next operator
        // #[gamma::skip(literal.int_decrement, reason = "the next boundary scan rescans forward from any byte of the operator run and lands on the same next operator", tag = "equivalent")]
        // gamma-equivalent: literal.int_increment on `2` -> `3`; invariant: the next boundary scan rescans forward from any byte of the operator run and lands on the same next operator
        // #[gamma::skip(literal.int_increment, reason = "the next boundary scan rescans forward from any byte of the operator run and lands on the same next operator", tag = "equivalent")]
        pos = p + 2;
    }
}

/// The next `n` body bytes for the part `line[start..end]`, where `n` is the
/// part's byte-level `<<` operator count. The bodies are in global operator
/// order, so the part's share is the next `n` entries. The count is the
/// **window-blind** one: a part's text is a block/arm text (`cond/part.rs::reconstruct`)
/// and spans body and terminator lines, whose bytes are heredoc structure and
/// never the part's operators.
pub(crate) fn take_bodies(
    line: &[u8],
    start: usize,
    end: usize,
    bodies: &[Vec<u8>],
    body_idx: &mut usize,
) -> Vec<Vec<u8>> {
    let n = heredoc::operator_count_opaque(line, start, end);
    let mut out = Vec::new();
    for _ in 0..n {
        if let Some(body) = bodies.get(*body_idx) {
            out.push(body.clone());
            *body_idx += 1;
        }
    }
    out
}

pub(crate) fn is_empty_part(line: &[u8], start: usize, i: usize) -> bool {
    line.get(start..i).unwrap_or(b"").trim_ascii().is_empty()
}
