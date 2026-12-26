// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use crate::scan::heredoc::{self, Operator};

/// The operators of the unterminated window `buf[start..end]`, in order,
/// skipping sites already collected (`seen`): a window runs to the line's
/// end, so an `&`-split neighbour's operator sits in both windows and the
/// queue must carry it once. `first` records the first collected window's
/// start: the body stream starts at its line's newline, whatever segment
/// owns it.
pub(super) fn collect(
    buf: &[u8],
    start: usize,
    end: usize,
    queue: &mut VecDeque<Operator>,
    first: &mut Option<usize>,
    seen: &mut Vec<usize>,
) {
    let Some(delims) = heredoc::operator_delims(buf, start, end) else {
        return;
    };
    for (site, delim) in heredoc::operator_sites(buf, start, end)
        .into_iter()
        .zip(delims)
    {
        if seen.contains(&site) {
            continue;
        }
        seen.push(site);
        if first.is_none() {
            *first = Some(start);
        }
        queue.push_back(delim);
    }
}
