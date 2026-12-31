// mutants: --include-test fdshell --include-test arrays --include-test unset
//! The **one-element** arms of the shell string array store (task #532 split, to
//! keep [`super`] under the 90-LoC cap): `name[idx]=value`, `unset name[idx]`
//! and the scalar bridge that retires a scalar-named name. Everything that
//! reaches for one subscript of one name lives here or in [`read`], so the
//! writers and the readers of an element cannot drift; the whole-list arms stay
//! in [`super`].

use sys::ImportedStr;
use sys::ShortCStr;

use super::ShellState;
use super::pipestatus;
use crate::parse::array_ref::Subscript;

mod read;

impl ShellState {
    /// `name[idx]=value`: one element write; `parse/array_ref.rs::split_index_ref`
    /// owns the index syntax. The first write to a scalar-named name materializes
    /// it first. The return is whether the write landed — a readonly name is
    /// refused on every spelling (task #732), and the caller reports.
    pub(crate) fn set_str_element(
        &mut self,
        name: &ShortCStr,
        index: i64,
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
            .is_some_and(|store| store.contains_key(&0i64))
        {
            return;
        }
        let Some(scalar) = self.strings.remove(name) else {
            return;
        };
        self.str_arrays
            .entry(name.clone())
            .or_default()
            .insert(0i64, scalar);
    }

    /// `unset name[idx]` (task #532): one element out, the array left in place —
    /// `a=(1 2); unset "a[1]"` answers `[1] 1`. A negative subscript counts the
    /// store's elements, and a name with no store entry has none to count — there
    /// index 0 **is** the scalar, and taking it away leaves the name unset, export
    /// attribute included (bash measures `[] [] 0`).
    pub(crate) fn remove_str_element(&mut self, name: &ShortCStr, sub: Subscript) {
        if self.str_element_count(name).is_none() {
            if sub == Subscript::Pos(0) {
                self.strings.remove(name);
                let _ = self.exports.remove(name);
            }
            return;
        }
        // A negative subscript counts the non-negative keys from the end
        // (arithmetic subscripts are signed keys, task #872, so a negative
        // *key* is never the target of a braced negative).
        let index = match sub {
            Subscript::Pos(index) => index as i64,
            Subscript::Neg(n) => {
                let Some(key) = self.non_negative_key_from_end(name, n) else {
                    return;
                };
                key
            }
        };
        if let Some(store) = self.str_arrays.get_mut(name) {
            store.remove(&index);
        }
    }
}

#[cfg(test)]
mod tests;
