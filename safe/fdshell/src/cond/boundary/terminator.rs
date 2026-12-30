//! The clause-terminator re-seed of [`super::next_boundary`]: a glued
//! `case` clause terminator (`;;`, `;&`, `;;&`) arms a [`Place::Pattern`]
//! seed for the next word, the cond-boundary twin of the byte scan's
//! terminator re-seed ([`crate::comment::scan_block`]) — an opener-shaped
//! pattern (`if)`) behind it must not open a block and swallow the
//! `&&`/`||` behind the block's `esac`. It arms only when the innermost
//! open block is `Esac` and persists across the `;`/newline resets until
//! the next word reads it.

use crate::keywords::{Closer, Place};

/// The armed re-seed: set by a terminator tail, taken by the next
/// word-bearing word start.
pub(super) struct Seed {
    armed: bool,
}

impl Seed {
    pub(super) fn new() -> Self {
        Seed { armed: false }
    }

    /// Consume the pending seed for the word at `i`: [`Some(Place::Pattern)`]
    /// when armed and `i` is a word-bearing byte (not whitespace — the scan
    /// meets the space behind a `;;` first, and the seed must survive it
    /// until the pattern word); `None` otherwise, leaving the seed armed.
    pub(super) fn take(&mut self, line: &[u8], i: usize) -> Option<Place> {
        if self.armed && !matches!(line.get(i), Some(b' ' | b'\t')) {
            self.armed = false;
            Some(Place::Pattern)
        } else {
            None
        }
    }

    /// Arm the seed when `i` is a terminator tail inside a `case` block:
    /// the second `;` of a glued `;;`, or the `&` of a glued `;&`/`;;&`.
    pub(super) fn arm(&mut self, line: &[u8], i: usize, top: Option<Closer>) {
        if top == Some(Closer::Esac) && (second_semi(line, i) || amp_tail(line, i)) {
            self.armed = true;
        }
    }
}

/// The second `;` of a glued `;;` terminator: a `;` whose previous byte is
/// also a `;` (no whitespace between them — a spaced `; ;` ends no clause).
fn second_semi(line: &[u8], i: usize) -> bool {
    line.get(i) == Some(&b';') && i.checked_sub(1).is_some_and(|j| line.get(j) == Some(&b';'))
}

/// A word start glued behind a `;`: the `&` of a `;&`/`;;&` terminator (the
/// tokenizer glues it to the pattern word behind it, so `&if)` starts here).
fn amp_tail(line: &[u8], i: usize) -> bool {
    line.get(i) == Some(&b'&') && i.checked_sub(1).is_some_and(|j| line.get(j) == Some(&b';'))
}
