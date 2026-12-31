// mutants: --include-test fdshell --include-test subshell

//! The `( … )` **block builder** of the subshell branch: the `Segment::Block`
//! with its span, resume and floor. Mirrors `segment/group/block.rs` shape for
//! shape (task #316) — the group is the template at every layer, with the paren
//! pair in place of the brace pair.
//!
//! A subshell written behind a keyword-block opener (`do (`, `then (`, `in (`)
//! is the walk's **nesting** at the byte layer (the run before its `(` is the
//! block's, so the opener gate answers word data): the `)` that owes it pays
//! the level back and the block still spans at the outer paren. The same shape
//! at the **token** layer is the closer scan's rule (task #751): an opener
//! written inside an open keyword block is not counted, so the block-depth
//! closer gate never leaves the seed's `)` a level it cannot pay back. The
//! `time [-p]` **statement prefix** stays the group's stage arm's shape
//! (task #749) — `time ( … )` rides #749's path, not this one.

use crate::scan::Quotes;
use crate::scan::heredoc;
use crate::segment::Segment;
use crate::segment::block::claim;
use crate::segment::group::statement_end;
use alloc::vec::Vec;

/// Build the `Segment::Block` for a `( … )` subshell whose `(` is at `start`.
/// `block_start` is the span's start: the `(`, or a statement prefix written
/// before it (`! ( … )`, see `prefix_start` in the parent). The span runs from
/// the `(` to the end of the statement it opens, so the
/// subshell owns everything written after its closing paren (`) > out`,
/// `) && echo b`): the cond layer splits the statement, and the parse layer's
/// tail rule decides what the trailing operators mean. Returns the segment, the
/// scan resume index, and the resume floor for the rest of the physical line.
/// The region claim, the resume/floor pair and the unclosed arm are the group
/// builder's, task #305's rule: a `;`-terminated operator in the subshell's
/// **body** claims regions written past the closing paren, and they travel as
/// the segment's `bodies` to `run_cond_list` (task #234).
pub(super) fn subshell_block<'a>(
    line: &'a [u8],
    start: usize,
    block_start: usize,
    quotes: Quotes,
    pre_resume: usize,
    line_start: usize,
) -> (Segment<'a>, usize, usize) {
    let mut quotes = quotes;
    let (close, closed) = quotes.scan_paren_block(line, start + 1);
    // An unclosed subshell: `scan_paren_block`'s walk ran to the end of the
    // text, so `close` **is** the line length and the span is the rest of the
    // input — the group builder's rule, task #401.
    let open_end = close;
    let (end, resume, floor, bodies, midrun_open) = if closed {
        // The tail walk starts **at** the closer's own byte: `)` has no arm in
        // `statement_end` (Char → the plain advance), so starting at it or one
        // past it is the same walk — the `+ 1` would only add a mutant site
        // (CATCHING_MUTANTS rule 24: the operand's proof leaves it nothing to do).
        let (sep, r, tail_closed) = statement_end(line, close, quotes, block_start);
        let line_end = heredoc::line_end_after(line, start);
        let (_, line_resume) = heredoc::line_bodies_for_line(line, line_start, line_end);
        let (bodies, end) = claim::claimed_bodies(
            line,
            line_start,
            block_start,
            sep,
            line_end,
            line_resume,
            true,
        );
        let (resume, floor) = if r < line_end {
            // Trailing content on the subshell's line: the resume is the
            // subshell's **own** statement end; `pre_resume` belongs to the
            // floor only (task #332's rule, the group builder's).
            (r, line_resume.max(pre_resume))
        } else {
            (r.max(line_resume).max(pre_resume), 0)
        };
        (end, resume, floor, bodies, !tail_closed)
    } else {
        (open_end, open_end + 1, 0, Vec::new(), false)
    };
    (
        Segment::Block {
            block_start,
            end_pos: end,
            // The builder runs before the scanner's `&` split can mark this
            // segment; `Split::mark` lands the flag here afterwards (task #705).
            background: false,
            closed,
            midrun_open,
            bodies,
        },
        resume,
        floor,
    )
}
