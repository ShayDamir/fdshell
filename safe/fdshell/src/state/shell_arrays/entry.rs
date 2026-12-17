// mutants: -C --lib -C --test -C arrays -C --test -C unset -- -E 'test(/^state::/) | binary(arrays) | binary(unset)'
//! The **one-element** arms of the shell string array store (task #532 split, to
//! keep [`super`] under the 90-LoC cap): `name[idx]=value`, `unset name[idx]`,
//! the single-element read, the element count and the index list. Everything
//! that reaches for one subscript of one name lives here, so the writers and the
//! readers of an element cannot drift; the whole-list arms stay in [`super`].

use alloc::vec;
use alloc::vec::Vec;

use sys::ImportedStr;
use sys::ShortCStr;

use super::ShellState;
use super::pipestatus;
use crate::parse::array_ref::Subscript;

impl ShellState {
    /// `name[idx]=value`: one element write; `parse/array_ref.rs::split_index_ref`
    /// owns the index syntax. The first write to a scalar-named name materializes
    /// it first. The return is whether the write landed — a readonly name is
    /// refused on every spelling (task #732), and the caller reports.
    pub(crate) fn set_str_element(
        &mut self,
        name: &ShortCStr,
        index: usize,
        value: ImportedStr,
    ) -> bool {
        if self.readonly.contains_key(name) {
            return false;
        }
        if pipestatus::claims(name) {
            return true;
        }
        self.materialize_scalar(name);
        self.str_arrays
            .entry(name.clone())
            .or_default()
            .insert(index, value);
        true
    }

    /// Rule 1 (task #532): a scalar **is** index 0 of the name, so an element
    /// write to a scalar-named name copies it into the store and retires it from
    /// `strings` — `a=hello; a[1]=x` answers `hello x`, and the store then owns
    /// index 0 like any other element.
    fn materialize_scalar(&mut self, name: &ShortCStr) {
        if self
            .str_arrays
            .get(name)
            .is_some_and(|store| store.contains_key(&0))
        {
            return;
        }
        let Some(scalar) = self.strings.remove(name) else {
            return;
        };
        self.str_arrays
            .entry(name.clone())
            .or_default()
            .insert(0, scalar);
    }

    /// One element **of the store**, no bridge: `None` is the caller's
    /// out-of-range reading, decided against `set -u` in `substitute`.
    pub(crate) fn str_element(&self, name: &ShortCStr, index: usize) -> Option<&ShortCStr> {
        self.str_arrays
            .get(name)
            .and_then(|store| store.get(&index))
            .map(|element| &element.value)
    }

    /// `unset name[idx]` (task #532): one element out, the array left in place —
    /// `a=(1 2); unset "a[1]"` answers `[1] 1`. A negative subscript counts the
    /// store's elements, and a name with no store entry has none to count — there
    /// index 0 **is** the scalar, and taking it away leaves the name unset, export
    /// attribute included (bash measures `[] [] 0`).
    pub(crate) fn remove_str_element(&mut self, name: &ShortCStr, sub: Subscript) {
        let Some(len) = self.str_element_count(name) else {
            if sub == Subscript::Pos(0) {
                self.strings.remove(name);
                let _ = self.exports.remove(name);
            }
            return;
        };
        let Some(index) = sub.resolve(len) else {
            return;
        };
        if let Some(store) = self.str_arrays.get_mut(name) {
            store.remove(&index);
        }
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

#[cfg(test)]
mod tests;
