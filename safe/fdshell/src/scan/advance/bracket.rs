// mutants: -C --lib -C --test -C procsub -- -E 'test(/^scan::/) | test(/^tests::bracket::/) | binary(procsub)'

//! The `[[ … ]]` region arms of `ScanState::advance` (task #457): the
//! conditional command's body is opaque to every byte-level scanner, so the
//! region rides the **same** depth counter as `((` — `(`, `$(`, backtick and
//! the `((` opener all nest through it, so `[[ ( a ) == a ]]` and
//! `[[ $(f) == x ]]` balance for free.

use super::ScanState;

/// The `[[` opener and the `]]` closer, at `i`. `Some(next)` when either arm
/// fired, `None` when neither did (the caller's chain goes on).
pub(super) fn region(state: &mut ScanState, line: &[u8], i: usize, bare: bool) -> Option<usize> {
    let b = line.get(i).copied()?;
    if bare && b == b'[' && line.get(i + 1) == Some(&b'[') {
        return Some(open(state, i));
    }
    if bare && state.paren_depth > 0 && b == b']' && line.get(i + 1) == Some(&b']') {
        return Some(close(state, i));
    }
    None
}

/// Raise the region depth: a nested `((` inside an open `[[` keeps nesting
/// through the shared counter, so the two regions cannot close each other.
fn open(state: &mut ScanState, i: usize) -> usize {
    state.paren_depth = state.paren_depth.saturating_add(1);
    state.word_active = true;
    i + 2
}

/// Lower it. The saturating arm keeps a stray `]]` — and a `]]` written inside
/// some other open region — from underflowing the shared counter.
fn close(state: &mut ScanState, i: usize) -> usize {
    state.paren_depth = state.paren_depth.saturating_sub(1);
    state.word_active = true;
    i + 2
}
