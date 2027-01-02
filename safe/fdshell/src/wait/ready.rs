// mutants: --include-test fdshell --include-test wait

use alloc::vec::Vec;

use super::round::PollEntry;

/// Mark the first ready entry for each descriptor (task #49's round and
/// its predecessor): a later ready entry on the same descriptor does not
/// dispatch or finalize. Sorting the ready `(raw, index)` pairs marks
/// exactly those first occurrences, in entry order, without a linear
/// scan per entry.
pub(super) fn first_ready(entries: &[PollEntry]) -> Vec<bool> {
    let mut order: Vec<(i32, usize)> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.revents & e.ready_mask != 0)
        .map(|(idx, e)| (e.raw, idx))
        .collect();
    order.sort_unstable();
    let mut first: Vec<bool> = (0..entries.len()).map(|_| false).collect();
    let mut prev: Option<i32> = None;
    for (raw, idx) in order {
        if prev != Some(raw) {
            if let Some(slot) = first.get_mut(idx) {
                *slot = true;
            }
            prev = Some(raw);
        }
    }
    first
}
