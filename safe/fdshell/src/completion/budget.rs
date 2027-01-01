//! The completion budgets: the single home for every cap a provider or the
//! directory cache enforces. No provider re-states a number — it imports
//! the constant here, and a value change is one edit plus its pinning tests.

use alloc::vec::Vec;

/// Final answer bound: the most candidates a completion returns.
pub(crate) const MAX_CANDIDATES: usize = 100;

/// Scan bound per directory listing: the most entries one `lookup` collects.
pub(crate) const MAX_DIR_ENTRIES: usize = 1024;

/// Scan bound for history completion: the most entries one scan reads.
pub(crate) const MAX_HISTORY_ENTRIES: usize = 1000;

/// Cache capacity: the most directory listings `DirCache` holds at once.
pub(crate) const MAX_CACHED_DIRS: usize = 16;

/// Wire bound: the most bytes one companion frame (prefix + payload)
/// may hold, request or response.
pub(crate) const MAX_FRAME_BYTES: usize = 64 * 1024;

/// Cut `items` to `cap` entries, keeping the first ones. The one enforcement
/// point for every budget cap, so the mechanism is pinned once.
pub(crate) fn truncate_to<T>(items: &mut Vec<T>, cap: usize) {
    items.truncate(cap);
}

#[cfg(test)]
mod tests;
