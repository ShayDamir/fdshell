// mutants: -C --lib -C --test -C repl -C --test -C read -- -E 'test(/^repl::/) | binary(repl) | binary(read)'

//! The decoder half of the line editor: tty input bytes in, `Key`s out. It is a
//! **pure state machine over bytes** — no syscall inside, so its rows need no tty
//! (task #641; the read loop that feeds it and the poll/timeout policy that
//! decides when "nothing more is coming" is a fact are #642's and #643's, and the
//! machine exposes [`Decoder::finish`] for exactly that moment).
//!
//! Two byte rules split the input, and both are the rules the prompt width math of
//! task #640 documents, so the two layers segment the same bytes the same way:
//!
//! - a **well-formed UTF-8** sequence is one key, its codepoint: the cursor unit
//!   is the codepoint (epic decision 2 — the same unit
//!   [`crate::repl::prompt::width`] counts, which is the whole point of decoding
//!   here rather than passing bytes). Leads `0x00–0x7F` / `0xC2–0xDF` /
//!   `0xE0–0xEF` / `0xF0–0xF4`, tails `0x80–0xBF`, nothing else is a sequence;
//!   plus the two answers the width math does not need — a sequence the feed cut
//!   short **stays pending** for the next feed, and a decoded surrogate
//!   (`ED A0 80`) is not a `char`, so the byte rule answers it;
//! - a byte that is not part of a well-formed sequence is **its own byte key** —
//!   the byte-fallback rule, never a lossy decode (STYLE §6.7).
//!
//! The C0 band (`0x00–0x1F`) and DEL (`0x7F`) name the byte itself
//! ([`Key::Control`]), because those bytes cannot name a key: Tab is Ctrl+I
//! (`0x09`), Enter is Ctrl+M (`0x0D`), Backspace is DEL on most terminals and
//! Ctrl+H (`0x08`) on others, and ESC is Ctrl+`[`. The policy layer (#645) binds
//! byte values, exactly as readline builds its keymap on `C-I`, `C-M`, `C-?`,
//! `C-@`. Only the multi-byte keys get names, and only for the exact spellings the
//! task lists — arrows `ESC [ A`–`D`, Home `ESC [ H` and `ESC [ 1~`, End `ESC [ F`
//! and `ESC [ 4~`, Delete `ESC [ 3~`, PageUp `ESC [ 5~`, PageDown `ESC [ 6~`, and
//! the lone `ESC` (the table is in `escape.rs`; matching whole sequences is what
//! keeps a modifier like `ESC [ 1;5D` from being swallowed as a bare final byte).
//!
//! **Everything else the escape grammar recognizes is unknown, and an unknown
//! sequence passes through as literal bytes**, one key per byte, each decoded by
//! the single-byte rules. That is readline's documented default for a sequence
//! nothing is bound to (the manual: `skip-csi-sequence` "is unbound by default",
//! and an unbound CSI inserts "stray characters into the editing buffer"). bash
//! 5.3.9 binds the CSI prefix itself and so *drops* an unlisted sequence —
//! measured on 2026-11-24, `echo a<ESC>[Eb` runs as `echo ab` — and nothing is
//! bound here yet, so the rows pin fdshell's own rule, not bash's bindings.
//!
//! The grammar is the one #640 documented (ECMA-48: ESC, one introducer byte
//! `0x40–0x5F`, parameter/intermediate bytes `0x20–0x3F`, final byte `0x40–0x7E`; a
//! second ESC always starts a **new** sequence, cutting the incomplete one short).
//! The two layers never see the same bytes — prompt bytes against input bytes — so
//! the grammars are not merged (LESSONS: "The two escape decoders have different
//! grammars, and the record keeps the boundary (task #616)"), and one row pins that
//! they agree on that shared shape.
//!
//! **Out of scope** (epic decision 9): bracketed paste (`ESC [ 200~` / `ESC [ 201~`),
//! mouse reporting (`ESC [ M` plus its payload), and the string sequences OSC/DCS/
//! SOS/PM/APC — all need a *terminator or payload state* the v1 grammar does not
//! have, and the pass-through rule already gives an honest answer for them today
//! (bash 5.3.9 binds the paste markers and consumes a mouse report's `ESC [ M`
//! while inserting its payload as characters — both measured on 2026-11-24, both
//! pinned here as the pass-through answer, not as support).
//!
//! Partial state: an escape sequence can be split across two reads, so the machine
//! keeps pending bytes between feeds. At every yield point nothing rests in the
//! decoder: [`Decoder::take_pending`] is what rule two of task #630 hands back to
//! the shared stdin buffer, and rule one — the buffer answers before any syscall —
//! is why the bytes fed here may be the buffer's answer. The buffer's own hooks are
//! `reader::shared::take_shared` and `reader::shared::put_back_shared`; the syscall
//! stays with whoever owns the loop.

mod byte;
mod escape;

use alloc::vec::Vec;

use crate::repl::line::keys::byte::byte_step;
use crate::repl::line::keys::escape::escape_step;

/// The one byte that starts an escape sequence: the dispatch hands such a byte to
/// `escape`, and every other byte to `byte`.
const ESC: u8 = 0x1b;

/// What one step of the machine answers: the number of bytes it took (its keys are
/// already in `out`), or `None` when the bytes at that position are not decided
/// yet — the feed ended inside a sequence and the next feed may complete it.
pub(crate) type Step = Option<usize>;

/// One decision of the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Key {
    /// A decoded codepoint — the cursor unit (decision 1).
    Char(char),
    /// A single byte of the C0 band or DEL, named by its value, because the bytes
    /// cannot name the key (the aliases: Ctrl+I is Tab, Ctrl+M is Enter, DEL and
    /// Ctrl+H are both Backspace).
    Control(u8),
    /// A byte the byte-fallback rule answers on its own.
    Byte(u8),
    /// A lone ESC, decided when the source says nothing more is coming.
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    Delete,
    PageUp,
    PageDown,
}

/// The machine's whole state: the bytes it took and has not decided yet.
pub(crate) struct Decoder {
    pending: Vec<u8>,
}

impl Decoder {
    pub(crate) fn new() -> Self {
        Self {
            pending: Vec::new(),
        }
    }

    /// Keys the bytes fed decide, appended to `out` in order; a trailing incomplete
    /// sequence stays in the state until the next feed.
    pub(crate) fn push(&mut self, bytes: &[u8], out: &mut Vec<Key>) {
        self.pending.extend_from_slice(bytes);
        self.walk(false, out);
    }

    /// The source says nothing more is coming: decide what is pending. A truncated
    /// UTF-8 sequence answers the byte rule and a lone ESC answers [`Key::Escape`];
    /// bytes inside an unterminated escape sequence answer nothing — they stay
    /// pending for [`Decoder::take_pending`].
    pub(crate) fn finish(&mut self, out: &mut Vec<Key>) {
        self.walk(true, out);
    }

    /// Bytes taken but not decided — what rule two hands back to the buffer.
    pub(crate) fn take_pending(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.pending)
    }

    /// Ask `byte` or `escape` for each byte from the head of `pending`, until a step
    /// answers "not yet decided". What the steps took leaves the state; the rest
    /// stays pending. `at_end` is `finish`'s difference: the only moment at which no
    /// more bytes can arrive.
    fn walk(&mut self, at_end: bool, out: &mut Vec<Key>) {
        let mut taken = 0;
        while let Some(&byte) = self.pending.get(taken) {
            let step = if byte == ESC {
                escape_step(&self.pending, taken, at_end, out)
            } else {
                byte_step(&self.pending, taken, at_end, out)
            };
            match step {
                Some(n) => taken += n,
                None => break,
            }
        }
        self.pending = self.pending.split_off(taken);
    }
}

#[cfg(test)]
mod tests;
