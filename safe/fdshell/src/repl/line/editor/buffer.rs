// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The edit buffer: the list of [`Unit`]s and the cursor as a **unit index**, so
//! movement never re-derives the UTF-8 rule (see [`unit`]). The cursor's own moves
//! and the word-rubout region are in [`cursor`]; the answers the redraw and the
//! completion provider ask are in [`inspect`]. The inserts and the removals are
//! here.
//!
//! The operations do nothing at the ends of the line (measured, and pinned in
//! `editor/tests.rs`). The line's bytes on the way out are the units' bytes in
//! order — a NUL byte survives, because the buffer is units of bytes and the line is
//! bytes.

use alloc::vec::Vec;

use crate::repl::line::keys::{Decoder, Key};

pub(crate) mod cursor;
pub(crate) mod inspect;
pub(crate) mod unit;

pub(crate) use unit::Unit;

/// The buffer, and the cursor as an index into it.
#[derive(Debug, Default)]
pub(crate) struct Buffer {
    units: Vec<Unit>,
    cursor: usize,
    /// Scratch for `insert_bytes`: the decoder's keys, reused across inserts
    /// (yank and completion) instead of a fresh allocation per insert.
    keys: Vec<Key>,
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
        self.keys.clear();
        decoder.push(bytes, &mut self.keys);
        decoder.finish(&mut self.keys);
        let mut i = 0;
        while let Some(&key) = self.keys.get(i) {
            i += 1;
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
}
