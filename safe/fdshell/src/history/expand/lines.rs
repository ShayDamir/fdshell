// mutants: --include-test fdshell --include-test history

//! The line split the entry runs line by line, and the region test that keeps a heredoc body inert.
//! Measured against bash 5.3.9 on this host (2026-11-30).

use alloc::vec::Vec;
use core::ops::Range;

/// The physical lines of the assembled input, each without its own newline: the split the
/// expansion runs line by line on, because bash expands each line it reads (a command
/// continuation line is one of them — measured; a heredoc body line is inert).
pub(super) fn physical_lines(text: &[u8]) -> Vec<Range<usize>> {
    let mut lines: Vec<Range<usize>> = Vec::new();
    let mut start = 0;
    for at in 0..=text.len() {
        if text.get(at) == Some(&b'\n') {
            lines.push(start..at);
            start = at + 1;
        }
    }
    if start < text.len() {
        lines.push(start..text.len());
    }
    lines
}

/// Whether the line starting at `at` lies inside one of the opaque heredoc body `regions`.
///
/// `regions` come from `scan::heredoc::body_regions`: ascending and disjoint,
/// so the last region whose start is at or before `at` is the only one that
/// could contain it.
pub(super) fn in_region(regions: &[(usize, usize)], at: usize) -> bool {
    let idx = regions.partition_point(|(from, _)| *from <= at);
    idx.checked_sub(1)
        .and_then(|i| regions.get(i))
        .is_some_and(|(_, to)| at < *to)
}

#[cfg(test)]
mod tests;
