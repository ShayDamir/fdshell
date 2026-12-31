// mutants: --include-test fdshell --include-test arrays --include-test pipestatus
//! `ShellState::elements_of` (task #532 split, to keep [`super`] under the
//! 90-LoC cap): the one-namespace rule's read, in signed-key order since
//! task #872.

use alloc::vec;
use alloc::vec::Vec;

use sys::ShortCStr;

use super::ShellState;
use super::pipestatus;

impl ShellState {
    /// The one-namespace rule: the store's elements in index order, plus the
    /// **scalar at index 0** when the store holds no index 0. That single rule
    /// is the whole scalar/array bridge — `a=hello; echo "${a[0]}"` → `hello`,
    /// `a=hello; echo "${#a[@]}"` → `1`, `a=hello; a+=(x); echo "${a[@]}"` →
    /// `hello x`, `a[1]=x; echo "${a[@]}"` → `x`. Values, not `ImportedStr`s:
    /// the reads of task #422 own no tracing of their own.
    pub(crate) fn elements_of(&self, name: &ShortCStr) -> Vec<ShortCStr> {
        if pipestatus::claims(name) {
            return pipestatus::elements(self);
        }
        let Some(store) = self.str_arrays.get(name) else {
            return self
                .scalar_value(name)
                .map(|v| vec![v.clone()])
                .unwrap_or_default();
        };
        // Keys are signed (arithmetic subscripts are keys, task #872): the
        // negative elements sort first, the scalar bridge sits at key 0, and
        // the non-negative elements follow — never a plain `values()` walk
        // with the bridge pushed first.
        let bridge = if store.contains_key(&0i64) {
            None
        } else {
            self.scalar_value(name).cloned()
        };
        let mut out: Vec<ShortCStr> = store
            .iter()
            .filter(|(key, _)| **key < 0)
            .map(|(_, element)| element.value.clone())
            .collect();
        out.extend(bridge);
        out.extend(
            store
                .iter()
                .filter(|(key, _)| **key >= 0)
                .map(|(_, element)| element.value.clone()),
        );
        out
    }
}
