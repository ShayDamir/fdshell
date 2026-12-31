// mutants: --include-test fdshell --include-test arrays --include-test unset

//! The **read** arms of the one-element shell string array store (task #532
//! split, to keep [`super`] under the 90-LoC cap): the single-element read, the
//! element count and the index list. They answer what `${name[0]}`, a negative
//! subscript and `${!name[@]}` read; the writers stay in [`super`] so the
//! element read and the element write cannot drift.
//!
//! Keys are signed since task #872 (arithmetic subscripts are keys): a braced
//! negative subscript still counts elements from the end, but only over the
//! **non-negative** keys — a negative key is reachable only by an arithmetic
//! subscript, never by a braced one.

use alloc::vec;
use alloc::vec::Vec;

use sys::ShortCStr;

use super::ShellState;
use super::pipestatus;

impl ShellState {
    /// One element **of the store**, no bridge: `None` is the caller's
    /// out-of-range reading, decided against `set -u` in `substitute`.
    pub(crate) fn str_element(&self, name: &ShortCStr, index: i64) -> Option<&ShortCStr> {
        self.str_arrays
            .get(name)
            .and_then(|store| store.get(&index))
            .map(|element| &element.value)
    }

    /// The non-negative keys of `name`, ascending, with the scalar bridge at
    /// key `0` first when the store holds no `0`. `None` when the name has no
    /// store entry — a scalar has no elements to count (task #532's gate).
    pub(crate) fn non_negative_keys(&self, name: &ShortCStr) -> Option<Vec<i64>> {
        let store = self.str_arrays.get(name)?;
        let mut keys: Vec<i64> = store.keys().copied().filter(|key| *key >= 0).collect();
        if !store.contains_key(&0i64) && self.scalar_value(name).is_some() {
            keys.insert(0, 0i64);
        }
        Some(keys)
    }

    /// The key a braced `[-n]` names: `n` back from the end of the
    /// non-negative keys, `None` when `n` runs past the start or the name
    /// has no store entry.
    pub(crate) fn non_negative_key_from_end(&self, name: &ShortCStr, n: usize) -> Option<i64> {
        let keys = self.non_negative_keys(name)?;
        keys.get(keys.len().checked_sub(n)?).copied()
    }

    /// The non-negative key count, `None` when the name holds no store entry.
    /// This is the count a braced negative subscript runs against: negative
    /// keys (arithmetic subscripts) never count toward it.
    pub(crate) fn str_element_count(&self, name: &ShortCStr) -> Option<usize> {
        self.non_negative_keys(name).map(|keys| keys.len())
    }

    /// The indices [`ShellState::elements_of`] answers `name` with, in the same
    /// order: the store's keys, signed, with `0` for the scalar bridge at its
    /// key position. That is what `${!name[@]}` prints (task #532).
    pub(crate) fn indices_of(&self, name: &ShortCStr) -> Vec<i64> {
        if pipestatus::claims(name) {
            return (0..self.elements_of(name).len())
                .map(|i| i as i64)
                .collect();
        }
        let Some(store) = self.str_arrays.get(name) else {
            return self
                .scalar_value(name)
                .map(|_| vec![0i64])
                .unwrap_or_default();
        };
        let mut out: Vec<i64> = store.keys().copied().filter(|key| *key < 0).collect();
        if !store.contains_key(&0i64) && self.scalar_value(name).is_some() {
            out.push(0i64);
        }
        out.extend(store.keys().copied().filter(|key| *key >= 0));
        out
    }

    /// The indices [`ShellState::indices_of`] answers, rendered the way bash
    /// renders them — what `${!name[@]}` prints (task #532).
    pub(crate) fn index_values_of(&self, name: &ShortCStr) -> Vec<ShortCStr> {
        self.indices_of(name)
            .iter()
            .map(|i| sys::format!("{i}").unwrap_or_default())
            .collect()
    }
}
