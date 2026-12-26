// mutants: -C --lib -- -E 'test(/^scan::/) | test(/^parse::/)'

//! Heredoc (`<<`) detection shared by the multi-line byte scanners (segment,
//! cond-list, comment, brace), so every call site agrees on which runs carry
//! heredoc bodies and where those bodies end. A body is opaque: it is skipped
//! whole, without folding its bytes into quote or substitution state.

mod body;
mod cont;
mod full;
mod io;
mod line;
mod lines;
mod op;
mod opaque;
mod ops;
mod regions;

pub(crate) use body::{Span, body_spans};
pub(crate) use cont::{delimiter_resume, unterminated};
pub(crate) use full::{body_regions_full, contents as body_contents};
pub(crate) use io::{io_fd, span_operator, string_span};
pub(crate) use line::{
    claimed_line_bodies, line_bodies_for_line, line_body_contents, line_end_after, line_start,
    run_line_bodies,
};
pub(crate) use lines::first_unquoted_newline;
pub(crate) use op::operator_word;
pub(crate) use op::{Operator, attached, invalid_delimiter, operator_delim, word_with_operand_end};
pub(crate) use opaque::operator_count_opaque;
pub(crate) use ops::{operator_count, operator_delims, operator_sites};
pub(crate) use regions::{body_regions, terminator_end, terminator_spans};

/// If `line[run_start..run_end]` is a heredoc command line, return the index
/// of the newline terminating the last delimiter line (or `line.len()` when
/// that line is last). The body is opaque: the caller resumes just past the
/// returned newline. `None` when the run has no `<<` operator or when a bare
/// `<<` has no delimiter word. A delimiter line that never arrived is the
/// end-of-file shape (task #364): the run resolves and the resume is the text
/// end, so what is left of the text stays body data.
pub(crate) fn skip(line: &[u8], run_start: usize, run_end: usize) -> Option<usize> {
    skip_region(line, run_start, run_end).map(|(_, resume, _)| resume)
}

/// `skip`, plus the opaque body span (first body byte, start of the last
/// delimiter line) and the statement span end: `Some((region, resume,
/// span_end))`. `span_end` is `resume`, except when the last delimiter is
/// empty — the blank line that terminates it is part of the statement, so
/// the span includes its terminating newline and the parser can see the
/// zero-length line.
pub(crate) fn skip_region(
    line: &[u8],
    run_start: usize,
    run_end: usize,
) -> Option<((usize, usize), usize, usize)> {
    let delims = operator_delims(line, run_start, run_end)?;
    if delims.is_empty() || !matches!(line.get(run_end), Some(&b'\n') | None) {
        return None;
    }
    let (spans, resume) = body_spans(line, run_end + 1, &delims);
    // Non-empty by construction: `delims` is checked above and `spans` has
    // one entry per delimiter, the end-of-file one included.
    let first = spans.first()?.region.0;
    let last = spans.last()?;
    // An empty final delimiter extends the span through the blank line's
    // newline; the blank line always has one (a zero-byte final line never
    // matches), so `span_end` stays in bounds. An end-of-file delimiter has no
    // line of its own to extend through, so the span ends at the text end.
    let blank = last.found && delims.last().is_some_and(|o| o.delim.is_empty());
    let span_end = resume + usize::from(blank);
    Some(((first, last.region.1), resume, span_end))
}

#[cfg(test)]
mod tests;
