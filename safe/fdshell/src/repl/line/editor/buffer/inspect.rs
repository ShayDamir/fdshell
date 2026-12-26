// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The buffer's answers, kept apart from the operations that change them: the
//! display width, the first unit that differs from the state as displayed, and
//! the bytes of a tail or a region. The redraw asks the first pair — the width
//! and the column to reprint from — and the completion provider asks for the
//! word's bytes; the inserts and removals that move those answers live in the
//! parent module, the cursor's own moves in `cursor`.

use alloc::vec::Vec;

use crate::repl::prompt::width::unit_width;

use super::Buffer;
use super::unit;
use super::unit::Unit;

impl Buffer {
    /// The line's display width: the sum of the width module's answer per unit.
    pub(crate) fn display_width(&self) -> usize {
        self.units.iter().map(|unit| unit_width(unit.bytes())).sum()
    }

    /// The cursor unit index of the first unit that differs from `shown` — the
    /// column the redraw starts reprinting from, and the end of the line when the
    /// buffer did not change (a move, then, is only a move).
    pub(crate) fn first_changed(&self, shown: &[Unit]) -> usize {
        let shared = self.units.len().min(shown.len());
        match (0..shared).find(|i| self.units.get(*i) != shown.get(*i)) {
            Some(i) => i,
            None => shared,
        }
    }

    /// The bytes of the units from `index` on — the tail the redraw prints from
    /// the first changed column.
    pub(crate) fn bytes_from(&self, index: usize) -> Vec<u8> {
        let Some(rest) = self.units.get(index..) else {
            return Vec::new();
        };
        unit::units_bytes(rest)
    }

    /// Append the bytes of the units from `index` on to `out` — the tail the
    /// redraw prints from the first changed column, without allocating one.
    pub(crate) fn append_bytes_from(&self, index: usize, out: &mut Vec<u8>) {
        if let Some(rest) = self.units.get(index..) {
            unit::append_bytes(rest, out);
        }
    }

    /// The bytes of the units in `from..to` — the word the provider is asked about.
    pub(crate) fn bytes_in(&self, from: usize, to: usize) -> Vec<u8> {
        let Some(region) = self.units.get(from..to) else {
            return Vec::new();
        };
        unit::units_bytes(region)
    }

    /// The line's bytes on the way out.
    pub(crate) fn bytes_out(&self) -> Vec<u8> {
        self.bytes_from(0)
    }
}
