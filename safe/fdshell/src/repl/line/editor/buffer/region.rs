// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The region operations: the decoder-backed inserts (`insert_bytes`, the
//! yank and the completion) and the two replacements that trade a range of
//! units for new bytes — `replace_region`, and `take_region`, the kill. A
//! region is inherently region-sized, so these scan the range they trade;
//! the dirty hint they leave is the first unit the new line differs from the
//! shown one, found by walking the new and shown sequences in step.

use alloc::vec::Vec;

use crate::repl::line::keys::Decoder;

use super::{Buffer, Unit};

impl Buffer {
    /// Put the kill ring's bytes back at the cursor through the decoder, so the
    /// units a yank inserts are the units the decoder answers for those bytes: a
    /// well-formed codepoint is one unit, a stray byte is its own.
    pub(crate) fn insert_bytes(&mut self, bytes: &[u8]) {
        self.decode_into_keys(bytes);
        let mut i = 0;
        while let Some(&key) = self.keys.get(i) {
            i += 1;
            self.insert_key(key);
        }
    }

    fn decode_into_keys(&mut self, bytes: &[u8]) {
        let mut decoder = Decoder::new();
        self.keys.clear();
        decoder.push(bytes, &mut self.keys);
        decoder.finish(&mut self.keys);
    }

    /// Replace the units from `from` to the cursor with `bytes` — the completion's
    /// answer, put back through the decoder exactly as a yank's are — and leave the
    /// cursor at the end of what was inserted (measured). The kill ring is not
    /// consulted: nothing here was killed.
    pub(crate) fn replace_region(&mut self, from: usize, bytes: &[u8]) {
        let old = self.cursor();
        self.move_to(from);
        let mut removed = Vec::new();
        if from <= old {
            for _ in from..old {
                if let Some(unit) = self.pop_right() {
                    removed.push(unit);
                }
            }
        }
        self.decode_into_keys(bytes);
        let mut inserted = Vec::new();
        for &key in &self.keys {
            if let Some(unit) = Unit::from_key(key) {
                inserted.push(unit);
            }
        }
        let new_seq = inserted.iter().chain(self.right.iter().rev());
        let shown_seq = removed.iter().chain(self.right.iter().rev());
        for (offset, (new_unit, shown_unit)) in new_seq.zip(shown_seq).enumerate() {
            if new_unit != shown_unit {
                self.mark_dirty(from + offset);
                break;
            }
        }
        for unit in inserted {
            self.push_left(unit);
        }
    }

    /// Remove the units in `from..to` and return their bytes — killed text as the
    /// bytes it had. The cursor lands at `from`, which is where it already was for
    /// a forward kill. An out-of-range region changes nothing.
    pub(crate) fn take_region(&mut self, from: usize, to: usize) -> Vec<u8> {
        if from > to || to > self.len() {
            return Vec::new();
        }
        self.move_to(from);
        let mut out = Vec::new();
        let mut removed = false;
        for _ in from..to {
            let Some(unit) = self.pop_right() else {
                break;
            };
            removed = true;
            out.extend_from_slice(unit.bytes());
        }
        if removed {
            self.mark_dirty(from);
        }
        out
    }
}
