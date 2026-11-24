// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The kill ring: kill-forward (Ctrl+K), kill-backward (Ctrl+U) and word-kill
//! (Ctrl+W's text) push, [`KillRing::yank`] (Ctrl+Y) answers what to insert at
//! the cursor. Everything here is measured against bash 5.3.9 on a real pty
//! (2026-11-24), and each rule has its row in `editor/tests.rs`.
//!
//! Consecutive kills **accumulate into one slot**, and each new kill's text goes
//! in *front* of what the slot already held — bash answers `ccbbaa` to a yank
//! after killing `aa`, `bb`, `cc` in a row, typing in between included. What ends
//! the chain is a cursor movement: kill, move, kill, yank answers only the last
//! kill. And the yank answers the **newest** slot (the front), while an empty ring
//! answers nothing and nothing happens.
//!
//! The ring stores **bytes**, killed text as it had them; the yank hands them to
//! the buffer, which runs them through the decoder (see `buffer.rs`), so what
//! lands in the buffer is the units the decoder answers for those bytes.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

/// The ring's capacity, measured on this box: 66 kills each in its own slot, then
/// one yank and 65 `M-y` walks, cycle over exactly ten entries — bash's build
/// default. The readline manual documents 64 and bash's own `bind -v` prints no
/// `kill-ring-max` line here, so the number is what the box answers, and the row
/// pins the number rather than the number pinning the row.
const RING_MAX: usize = 10;

/// The ring: slots, newest at the front.
pub(crate) struct KillRing {
    slots: VecDeque<Vec<u8>>,
    chain: bool,
}

impl KillRing {
    pub(crate) fn new() -> Self {
        Self {
            slots: VecDeque::new(),
            chain: false,
        }
    }

    /// A kill puts `text` in the ring: it joins the front slot while the chain
    /// holds, and starts a new front slot when the chain is broken. An empty kill —
    /// Ctrl+K at the end of a line, Ctrl+U at the start of one — is no slot at all,
    /// and leaves the chain as it was.
    pub(crate) fn push(&mut self, text: Vec<u8>) {
        if text.is_empty() {
            return;
        }
        if self.chain
            && let Some(slot) = self.slots.front_mut()
        {
            let mut merged = text;
            merged.extend(slot.iter().copied());
            *slot = merged;
            return;
        }
        self.slots.push_front(text);
        while self.slots.len() > RING_MAX {
            self.slots.pop_back();
        }
        self.chain = true;
    }

    /// What a yank inserts: the newest slot, the front. An empty ring answers
    /// `None`, and the yank does nothing.
    pub(crate) fn yank(&self) -> Option<&[u8]> {
        self.slots.front().map(Vec::as_slice)
    }

    /// A cursor movement ends the accumulation (measured); an insertion does not
    /// (measured).
    pub(crate) fn note_movement(&mut self) {
        self.chain = false;
    }

    /// The ring's slot count, for the capacity's row.
    pub(crate) fn len(&self) -> usize {
        self.slots.len()
    }

    /// The `index`-th slot from the newest, for the capacity's row.
    pub(crate) fn slot(&self, index: usize) -> Option<&[u8]> {
        self.slots.get(index).map(Vec::as_slice)
    }
}
