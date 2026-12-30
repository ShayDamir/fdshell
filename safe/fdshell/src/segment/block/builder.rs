//! The block builder the definer and the arithmetic-`for` head share: both are
//! head words whose `{ …; }` body the span swallows, so both land here with the
//! `(sep, resume, tail_closed, closed)` span already decided by their own
//! scanners.

// mutants: --include-test fdshell --include-test function_keyword --include-test block_bodies --include-test block_closers --include-test block_conditions

use super::Segment;
use super::claim;
use crate::scan::heredoc;

/// The `name() { … }` branch. Its span is the definition's text, and it claims
/// the regions of the `<<` operators written **in the definer's own text**, the
/// same rule the keyword branch applies ([`super::claim::claimed_bodies`]): a
/// multi-line body's heredocs belong to the statements inside it (**extension
/// mode** — the span keeps the block text, the body is re-scanned), while a
/// `;`-terminated operator's regions start past the closing brace (**append
/// mode**) and travel as the block's `bodies` to `run_cond_list` (task #234), so
/// the definer's own heredoc reaches the parse layer and the stored body carries
/// it (task #305).
/// The resume and the floor follow [`super::keyword::keyword_block`]'s rule so the scan
/// never resumes inside a body region: with trailing content on the line the
/// floor keeps the line's final flush from re-entering the regions claimed on
/// this line (the pre-block statements' and the body operators'), and when the
/// definition ends the line the resume is pushed past all of them. That
/// bookkeeping already treats the definer's regions as claimed, so the claim
/// never moves the cursor math.
pub(super) fn function_block(
    line: &[u8],
    start: usize,
    (sep, resume, tail_closed, closed): (usize, usize, bool, bool),
    pre_resume: usize,
    line_start: usize,
) -> (Segment<'_>, usize, usize, Option<usize>) {
    let line_end = heredoc::line_end_after(line, start);
    // `line_resume` is the end of the line's last body region past the block
    // (the line end when the bodies are missing) — the same anchor the keyword
    // branch uses. The resume/floor rule is the group's: a resume inside the
    // line keeps its own statement end (trailing content is commands, never a
    // region), and a resume at/past the line end is pushed past every region.
    let (_, line_resume) = heredoc::line_bodies_for_line(line, start, line_end);
    let (resume, floor) = if resume < line_end {
        (resume, line_resume.max(pre_resume))
    } else {
        (resume.max(line_resume).max(pre_resume), 0)
    };
    // The definer's own operators claim regions of the line's stream: append
    // mode for a `;`-terminated operator (its regions sit past the closing
    // brace), extension mode for the multi-line form, whose delimiter lines are
    // inside the span.
    let (bodies, end) =
        claim::claimed_bodies(line, line_start, start, sep, line_end, line_resume, closed);
    (
        Segment::Block {
            block_start: start,
            end_pos: end,
            // The builders run before the scanner's `&` split can mark this
            // segment; `Split::mark` lands the flag here afterwards (task #705).
            background: false,
            closed,
            // A nested group/subshell behind a cond operator in the tail
            // carries its own closedness here, exactly as the group branch
            // does (task #401); a definer with no operator tail is closed.
            midrun_open: !tail_closed,
            bodies,
        },
        resume,
        floor,
        // The definer's own scanner owns the brace count, so it never reads the
        // pairing's decision (task #436): nothing to report here.
        None,
    )
}
