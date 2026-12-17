// mutants: -C --lib -C --test -C arrays -C --test -C unset -- -E 'test(/^state::/) | binary(arrays) | binary(unset)'

//! The **read** arms of the one-element shell string array store (task #532
//! split, to keep [`super`] under the 90-LoC cap): the single-element read, the
//! element count and the index list. They answer what `${name[0]}`, a negative
//! subscript and `${!name[@]}` read; the writers stay in [`super`] so the
//! element read and the element write cannot drift.

use alloc::vec;
use alloc::vec::Vec;

use sys::ShortCStr;

use super::ShellState;
use super::pipestatus;

impl ShellState {
    /// One element **of the store**, no bridge: `None` is the caller's
    /// out-of-range reading, decided against `set -u` in `substitute`.
    pub(crate) fn str_element(&self, name: &ShortCStr, index: usize) -> Option<&ShortCStr> {
        self.str_arrays
            .get(name)
            .and_then(|store| store.get(&index))
            .map(|element| &element.value)
    }

    /// The store's element count, `None` when it holds no entry for `name` — the
    /// count a negative subscript runs against (a scalar has no elements).
    pub(crate) fn str_element_count(&self, name: &ShortCStr) -> Option<usize> {
        self.str_arrays.get(name).map(|store| store.len())
    }

    /// The indices [`ShellState::elements_of`] answers `name` with, in the same
    /// order: the store's keys, plus `0` for the scalar bridge. That is what
    /// `${!name[@]}` prints (task #532).
    pub(crate) fn indices_of(&self, name: &ShortCStr) -> Vec<usize> {
        if pipestatus::claims(name) {
            return (0..self.elements_of(name).len()).collect();
        }
        let mut out = Vec::new();
        let Some(store) = self.str_arrays.get(name) else {
            return self.scalar_value(name).map(|_| vec![0]).unwrap_or_default();
        };
        if !store.contains_key(&0) && self.scalar_value(name).is_some() {
            out.push(0);
        }
        out.extend(store.keys().copied());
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
