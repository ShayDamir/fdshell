// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

use crate::scan::heredoc;

use super::Pending;

impl Pending {
    /// Scan `buf[scan_from..]` for the head delimiter, popping every
    /// delimiter the buffer now contains, in queue order. `true` when the
    /// queue has emptied — the caller then confirms with one full
    /// `is_complete` check before executing.
    pub(crate) fn advance(&mut self, buf: &[u8]) -> bool {
        if self.scan_from == self.initial_len && matches!(buf.get(self.scan_from), Some(b'\n')) {
            self.scan_from = self.scan_from.saturating_add(1);
        }
        while let Some(op) = self.queue.front() {
            match heredoc::delimiter_resume(buf, self.scan_from, op) {
                Some(resume) => {
                    self.queue.pop_front();
                    self.scan_from = resume;
                }
                None => {
                    self.scan_from = final_line_start(buf, self.scan_from);
                    break;
                }
            }
        }
        self.queue.is_empty()
    }
}

/// The start of the final (unterminated) line of `buf[from..]`: just past
/// its last newline, or `from` when there is none. Every terminated line
/// before it has been checked against the head delimiter and cannot match
/// later, so the next scan may start here.
fn final_line_start(buf: &[u8], from: usize) -> usize {
    buf.get(from..)
        .and_then(|tail| tail.iter().rposition(|&b| matches!(b, b'\n')))
        .map(|p| from.saturating_add(p).saturating_add(1))
        .unwrap_or(from)
}
