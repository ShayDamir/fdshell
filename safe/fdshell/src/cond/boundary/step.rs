//! The one-byte step predicates of [`super::next_boundary`]: the comment
//! skip and the brace-depth step, each a pure function of the byte at `i`
//! and the run it sits in.

use crate::scan::comment_end;
use crate::segment::group::{depth, opens_at};
use crate::segment::subshell::{self, Step};
/// A `#` at a word start comments out the rest of its physical line: its
/// text carries no operator, no keyword, no group brace and no separator
/// (bash). A block's span carries the comment written behind its closing
/// keyword (`while :; do :; done # c && echo y`), so the comment must be
/// skipped here. The resume is the newline that ends the comment, never
/// past it. `None` when the byte is not `#`.
pub(super) fn comment_at(line: &[u8], i: usize) -> Option<usize> {
    // gamma-equivalent: expr.increment on `i` -> `(i) + 1`; invariant: comment_end scans forward to the next newline from anywhere inside the comment
    // #[gamma::skip(expr.increment, reason = "comment_end scans forward to the next newline from anywhere inside the comment", tag = "equivalent")]
    (line.get(i) == Some(&b'#')).then(|| comment_end(line, i))
}

/// The brace and subshell depth steps of [`super::next_boundary`]: only a
/// brace in **command position** moves the group depth (task #193,
/// [`depth`]) — at a cond-list part start (the run is empty, or the run
/// ends with `&&` / `||` / a pipe), as a function definition's body
/// opener, behind a clause keyword, or — for a `}` — behind a closer. A
/// brace in an argument position (`echo x{`, `echo {`, `echo }`) is word
/// data, exactly as the segment scanner's run rule requires. The subshell
/// pair is the shared rule ([`subshell::step`], task #750): a bare `(`
/// in command position opens, every other bare `(` is the walk's
/// nesting, and a `)` closes only at nesting 0 outside an open keyword
/// block. Returns the two depth deltas and the run start a counted
/// opener restarts (a nested group or subshell at the body start is a
/// run start and counts too); a stray closer clamps at 0 in the caller,
/// like the brace's does.
pub(super) fn depth_step(
    line: &[u8],
    i: usize,
    run_start: usize,
    opened: &mut usize,
    is_open: bool,
) -> (i32, i32, usize) {
    let (group_delta, group_run_start) = if opens_at(line, i)
        && depth::opens(
            line,
            // gamma-equivalent: expr.increment on `run_start` -> `(run_start) + 1`; invariant: opens only fires on an empty run or a keyword tail, where the pairing or group depth already masks the opener
            // #[gamma::skip(expr.increment, reason = "opens only fires on an empty run or a keyword tail, where the pairing or group depth already masks the opener", tag = "equivalent")]
            run_start, i,
        ) {
        // gamma-equivalent: literal.int_increment on `1` -> `2`; invariant: the shifted run_start feeds only window-trimming helpers, and a +1 shift past the opener drops at most one whitespace byte or leaves an empty run
        // #[gamma::skip(literal.int_increment, reason = "the shifted run_start feeds only window-trimming helpers, and a +1 shift past the opener drops at most one whitespace byte or leaves an empty run", tag = "equivalent")]
        (1, i + 1)
    } else if line.get(i) == Some(&b'}') && depth::closes(line, run_start, i) {
        (-1, run_start)
    } else {
        (0, run_start)
    };
    let (subshell_delta, subshell_run_start) = match subshell::step(
        line, i,
        // gamma-equivalent: expr.increment on `run_start` -> `(run_start) + 1`; invariant: at_run reads the run's trimmed text; a shift matters only when run_start sits on a word's first byte, where the pairing or group depth already masks the opener
        // #[gamma::skip(expr.increment, reason = "at_run reads the run's trimmed text; a shift matters only when run_start sits on a word's first byte, where the pairing or group depth already masks the opener", tag = "equivalent")]
        run_start, opened, is_open, false,
    ) {
        Step::Opener => (1, i + 1),
        Step::Closer => (-1, run_start),
        Step::Data => (0, run_start),
    };
    // A counted opener of either kind restarts the run at `i + 1`; a close
    // or data byte leaves the caller's run start alone, which the caller
    // reads from the delta pair (it rebinds `run_start` only on an opener).
    let run_start = if group_delta > 0 || subshell_delta > 0 {
        i + 1
    } else {
        run_start
    };
    let _ = (group_run_start, subshell_run_start);
    (group_delta, subshell_delta, run_start)
}
