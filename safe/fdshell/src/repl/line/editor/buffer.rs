// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The edit buffer: the list of [`Unit`]s and the cursor as a **unit index**, so
//! movement never re-derives the UTF-8 rule (see [`unit`]). The cursor's own moves
//! and the word-rubout region are in [`cursor`]; the insert and the removals are
//! here, and so is the answer the redraw asks: the first unit that differs from the
//! state as displayed, and the bytes of the tail from any index.
//!
//! The operations do nothing at the ends of the line (measured, and pinned in
//! `editor/tests.rs`). The line's bytes on the way out are the units' bytes in
//! order — a NUL byte survives, because the buffer is units of bytes and the line is
//! bytes.

use alloc::vec::Vec;

use crate::repl::line::keys::{Decoder, Key};
use crate::repl::prompt::width::unit_width;

pub(crate) mod cursor;
pub(crate) mod unit;

pub(crate) use unit::Unit;

/// The buffer, and the cursor as an index into it.
#[derive(Debug, Default)]
pub(crate) struct Buffer {
    units: Vec<Unit>,
    cursor: usize,
}

impl Buffer {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn units(&self) -> &[Unit] {
        &self.units
    }

    pub(crate) fn cursor(&self) -> usize {
        self.cursor
    }

    pub(crate) fn len(&self) -> usize {
        self.units.len()
    }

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

    /// Insert the key's unit at the cursor (the printable insert, and the bytes
    /// the decoder passes through).
    pub(crate) fn insert_key(&mut self, key: Key) {
        if let Some(unit) = Unit::from_key(key) {
            self.units.insert(self.cursor, unit);
            self.cursor += 1;
        }
    }

    /// Put the kill ring's bytes back at the cursor through the decoder, so the
    /// units a yank inserts are the units the decoder answers for those bytes: a
    /// well-formed codepoint is one unit, a stray byte is its own.
    pub(crate) fn insert_bytes(&mut self, bytes: &[u8]) {
        let mut decoder = Decoder::new();
        let mut keys = Vec::new();
        decoder.push(bytes, &mut keys);
        decoder.finish(&mut keys);
        for key in keys {
            self.insert_key(key);
        }
    }

    /// Replace the units from `from` to the cursor with `bytes` — the completion's
    /// answer, put back through the decoder exactly as a yank's are — and leave the
    /// cursor at the end of what was inserted (measured). The kill ring is not
    /// consulted: nothing here was killed.
    pub(crate) fn replace_region(&mut self, from: usize, bytes: &[u8]) {
        self.units.drain(from..self.cursor);
        self.cursor = from;
        self.insert_bytes(bytes);
    }

    /// Backspace — DEL and Ctrl+H are the two spellings of one action: rub out the
    /// unit before the cursor.
    pub(crate) fn rubout(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            self.units.remove(self.cursor);
        }
    }

    /// Delete (`ESC[3~`): rub out the unit at the cursor; at the end of the line
    /// there is nothing to delete.
    pub(crate) fn delete_char(&mut self) {
        if self.cursor < self.units.len() {
            self.units.remove(self.cursor);
        }
    }

    /// Remove the units in `from..to` and return their bytes — killed text as the
    /// bytes it had. The cursor lands at `from`, which is where it already was for
    /// a forward kill.
    pub(crate) fn take_region(&mut self, from: usize, to: usize) -> Vec<u8> {
        let Some(region) = self.units.get(from..to) else {
            return Vec::new();
        };
        let bytes = unit::units_bytes(region);
        self.units.drain(from..to);
        self.cursor = from;
        bytes
    }

    /// The bytes of the units from `index` on — the tail the redraw prints from
    /// the first changed column.
    pub(crate) fn bytes_from(&self, index: usize) -> Vec<u8> {
        let Some(rest) = self.units.get(index..) else {
            return Vec::new();
        };
        unit::units_bytes(rest)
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
