//! REPL continuation check for a `<<` run: its delimiter line is still
//! missing, so more input could complete it.

// mutants: -C --lib -- -E 'test(/^scan::heredoc::/)'

use super::body::next_delimiter;
use super::full::body_regions_full;
use super::line::line_end_after;
use super::op::Operator;
use super::operator_delims;

/// `true` when `line[run_start..run_end]` carries a `<<` operator whose
/// delimiter line has not arrived yet, so the REPL should keep reading.
///
/// The body is read after the run's whole logical line, so a `;`/`&&`/`||`
/// after the operator does not end the search: the delimiter line is looked
/// for after the line's newline (or after the buffer end when the line is
/// not finished). `false` for a run whose delimiter line is already present
/// and a bare `<<` with no delimiter word (no further input can fix it).
///
/// The operator list is empty when the run carries no readable `<<` — which is
/// also what a bare `<<` with no delimiter word answers — and an empty list
/// answers `false` through the allocation's own arithmetic (`0 < 0`, `full.rs`:
/// empty only when the line has no readable operator), so the check carries no
/// separate empty-run guard (CATCHING_MUTANTS rules 6/15). Pinned by
/// `scan/heredoc/tests.rs::unterminated_no_operator_is_false` (`Some([])`) and
/// `unterminated_bare_chevron_at_eol_is_false` (`None`).
pub(crate) fn unterminated(line: &[u8], run_start: usize, run_end: usize) -> bool {
    let ops = operator_delims(line, run_start, run_end).unwrap_or_default();
    let line_end = line_end_after(line, run_start);
    body_regions_full(line, line_end, &ops).found < ops.len()
}

/// The resume index just past `op`'s delimiter line starting at `from` (the
/// delimiter line's terminating newline, or `line.len()` when that line is
/// last) — [`next_delimiter`]'s hit, clamped to the text end. `None` when no
/// line from `from` matches. The REPL's heredoc fast path resumes its scan
/// here instead of re-walking the body stream.
pub(crate) fn delimiter_resume(line: &[u8], from: usize, op: &Operator) -> Option<usize> {
    next_delimiter(line, from, op).map(|(_, end)| (end + 1).min(line.len()))
}
