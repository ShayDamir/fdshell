// mutants: --include-test fdshell --include-test async --include-test block_bodies --include-test block_closers --include-test block_conditions --include-test cond_blocks

//! The keyword block span (`if`/`for`/`select`/`while`/`until`/`case`/`wait`): the
//! closing-keyword scan and the heredoc-body region bookkeeping. The
//! append/extension claim itself is shared with the function-definition branch
//! ([`claim::claimed_bodies`]).

use super::Segment;
use super::claim;
use super::length::{list_seed, opener_closer, opener_len};
use crate::bytes::continuation::leading_gap;
use crate::comment::scan_block;
use crate::keywords::statement_prefix_len;
use crate::scan::ScanState;
use crate::scan::heredoc;
use alloc::vec::Vec;

/// Build the `Segment::Block` for a block-opening keyword at `start`.
/// Returns the segment, the scan resume index, the resume floor for the
/// rest of the physical line (past which no flush may resume), and the offset
/// of the first **stray closer** word the span walk saw (task #436, `None` when
/// it saw none) — this scan is the top level's, so it is the one that reports.
/// `pre_resume` is the end of the body regions of a statement that precedes
/// the block on the same line (the line end when there is none); `line_start`
/// is the start of the physical line whose body stream the block reads.
///
/// The block claims **its own** regions of that line's body stream
/// ([`claim::claimed_bodies`]), and the segment carries their bytes in
/// `bodies` when they sit entirely past the block's command text (**append
/// mode**): the span then stops at the closing keyword's separator, so a
/// trailing statement's text is outside the block, and `script.rs` hands the
/// body bytes to `run_cond_list` as the block's bodies — exactly like a
/// statement's (task #234), so the part that owns the `<<` operator is the one
/// that gets its body. The bodies are appended after the command line, in
/// operator order.
///
/// When the regions are interleaved with the block's own lines (a multi-line
/// block with a heredoc in its body), the segment carries no bodies and the
/// span's exclusive end (`end_pos`) is the closing keyword's separator
/// (`;`/`\n`) **extended forward** to the block's last claimed region: the span
/// must keep covering the whole block text. A trailing statement's bodies stay
/// outside the span, so a heredoc statement after the block on the same line is
/// not swallowed. The scan resumes just past the closing keyword (a trailing
/// statement on the same line is still scanned) and the floor keeps the line's
/// final flush from re-entering any body region; when the block ends the line
/// the resume is already past all of them.
pub(super) fn keyword_block<'a>(
    line: &'a [u8],
    raw: &[u8],
    part: &[u8],
    start: usize,
    line_start: usize,
    state: &ScanState,
    pre_resume: usize,
) -> (Segment<'a>, usize, usize, Option<usize>) {
    let leading_ws = raw.iter().take_while(|&&b| b.is_ascii_whitespace()).count();
    // The keyword is scored on the word behind the statement-prefix run
    // (`time [-p]` and/or `!`), so `kw_len` measures the keyword itself
    // (`time if …`, `! if …` must not measure the prefix). bash removed every
    // `\<newline>` pair **before tokenizing**, so the run's first word starts
    // behind them and the seed counts their bytes (task #765):
    // `\<newline>if …` seeds at `if`, never on the pair's `\`.
    let head = leading_gap(part);
    let prefix = statement_prefix_len(part.get(head..).unwrap_or(b"")).unwrap_or(0);
    let keyword = part.get(head + prefix..).unwrap_or(b"");
    let kw_len = opener_len(keyword).unwrap_or_default();
    let after_kw = start + leading_ws + head + prefix + kw_len;
    let mut quotes = state.quotes();
    let mut block_start_pos = after_kw;
    // The scan's pairing is seeded with the closer **this** opener requires
    // ([`opener_closer`], task #309), so a closer of another kind written in
    // the block's text is word data and never ends the span, and the scan's
    // **seed place** is the place that closer's own opener gives the word behind
    // it ([`list_seed`], tasks #306/#310): `for`'s list word and `case`'s match
    // word are read as words, because the scan starts past the opener and so has
    // no word for the scorer to read.
    let closer = opener_closer(keyword, line, after_kw);
    let (_end_pos, closed, stray) = scan_block(
        line,
        after_kw,
        &mut quotes,
        &mut block_start_pos,
        closer,
        list_seed(closer, kw_len),
    );
    // The block's closing run ended at a **bare `&`**: that `&` is the
    // statement's operator, not the block's text. `scan_block` leaves the
    // resume anchor one past it, so the span stops **at** the `&` and the scan
    // resumes there — the scanner's own `&` arm then marks this closed block as
    // the job ([`Segment::Block::background`], task #705; #352's family). The
    // byte predicate is [`crate::scan::bg::is_bg`]'s, the one owner of the rule.
    // gamma-equivalent: logical.and_remove_left on `closed && crate::scan::bg::is_bg(line, block_start_pos - 1)` -> `crate::scan::bg::is_bg(line, block_start_pos - 1)`; invariant: for an unclosed span the anchor sits at the `&` itself, so the bare test reads the preceding byte and answers false
    // #[gamma::skip(logical.and_remove_left, reason = "applying the bare `is_bg` test passes the full mapped oracle (fdshell, async, block_bodies, block_closers, block_conditions, cond_blocks)", tag = "equivalent")]
    let tail_async = closed && crate::scan::bg::is_bg(line, block_start_pos - 1);
    // The span's exclusive end: the byte the closing keyword's run ended at —
    // its separator (`;`/`\n`), or a trailing bare `&` — is excluded, or the
    // line end when the closing keyword is the last thing on the input (no
    // separator to step past). The `&` is never swallowed: it belongs to the
    // statement, so the block runs as the job it was marked to be.
    let mut end = if tail_async || block_start_pos < line.len() {
        block_start_pos - 1
    } else {
        line.len()
    };
    let (resume, floor, bodies) = match closed {
        true => {
            // gamma-equivalent: expr.increment on `start` -> `(start) + 1`; invariant: line_end_after scans forward to the next bare newline from anywhere in the keyword
            // #[gamma::skip(expr.increment, reason = "line_end_after scans forward to the next bare newline from anywhere in the keyword", tag = "equivalent")]
            let line_end = heredoc::line_end_after(line, start);
            // `line_resume` is the resume floor's anchor: the end of the line's
            // last body region (the line end when the bodies are missing).
            // gamma-equivalent: expr.increment on `start` -> `(start) + 1`; invariant: the stream start is a line-start bound, invariant under a +1 shift
            // #[gamma::skip(expr.increment, reason = "the stream start is a line-start bound, invariant under a +1 shift", tag = "equivalent")]
            let (_, line_resume) = heredoc::line_bodies_for_line(line, start, line_end);
            // The append/extension claim shared with the function-definition branch
            // ([`claim::claimed_bodies`]): the block's command text spans lines (a
            // multi-line block's condition body+terminator sit before its closer),
            // so the count is the window-blind one, and regions claimed by an
            // operator written **before** this window stay visible — a pre-block
            // heredoc's region covers the block's own line, and blinding it would
            // hide the closer
            // (`tests::skip_is_bounded_to_the_blocks_physical_line`).
            let (claimed, extended) = claim::claimed_bodies(
                line,
                // gamma-equivalent: expr.increment on `line_start` -> `(line_start) + 1`; invariant: claimed_bodies reads the stream from line_start only to bound the physical line; a +1 shift drops one byte of the line head, never an operator site
                // #[gamma::skip(expr.increment, reason = "claimed_bodies reads the stream from line_start only to bound the physical line; a +1 shift drops one byte of the line head, never an operator site", tag = "equivalent")]
                line_start,
                // gamma-equivalent: expr.increment on `start` -> `(start) + 1`; invariant: operator sites sit past the keyword, so a +1 shift of the block start drops one keyword byte, never a site
                // #[gamma::skip(expr.increment, reason = "operator sites sit past the keyword, so a +1 shift of the block start drops one keyword byte, never a site", tag = "equivalent")]
                start,
                end,
                line_end,
                line_resume,
                true,
            );
            end = extended;
            // The resume anchor: past the closing keyword — or, when a bare `&`
            // ended the block, **at** the `&`, which the scanner's `&` arm owns
            // (task #705). Both are "trailing content on the line", so the floor
            // keeps the line's final flush out of the body regions.
            let anchor = if tail_async {
                block_start_pos - 1
            } else {
                block_start_pos
            };
            if anchor < line_end {
                // Trailing content on the same line: scan it; the line's final
                // flush must not re-enter the body regions.
                (anchor, line_resume.max(pre_resume), claimed)
            } else {
                // The block ends the line (or continues on later lines): resume
                // just past the closing keyword, never inside a body region.
                (anchor.max(line_resume).max(pre_resume), 0, claimed)
            }
        }
        false => (end + 1, 0, Vec::new()),
    };
    (
        Segment::Block {
            block_start: start,
            end_pos: end,
            // The builders run before the scanner's `&` split can mark this
            // segment; `Split::mark` lands the flag here afterwards (task #705).
            background: false,
            closed,
            // The keyword block's own scan walks the statement tail, so an
            // unclosed group there keeps the depth up and `closed` already
            // reports it — the flag is the group branch's own (task #401).
            midrun_open: false,
            bodies,
        },
        resume,
        floor,
        // Task #436's decision, taken by this scan's own walk of the span: the
        // word's offset, so the report can draw the caret.
        stray,
    )
}

#[cfg(test)]
mod tests;
