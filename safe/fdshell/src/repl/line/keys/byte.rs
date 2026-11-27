// mutants: -C --lib -C --test -C repl -C --test -C read -- -E 'test(/^repl::/) | binary(repl) | binary(read)'

//! The single-byte step of the decoder: the C0 band and DEL name the byte itself,
//! printable ASCII is one codepoint, and any byte no sequence starts is its own byte
//! key (the byte-fallback rule — never a lossy decode, STYLE §6.7). It also owns the
//! UTF-8 length/decode step: the same byte table `repl/prompt/width.rs` documents
//! (leads `0xC2–0xDF` / `0xE0–0xEF` / `0xF0–0xF4`, tails `0x80–0xBF`, nothing else is
//! a sequence), so the two layers never disagree about where a character ends — plus
//! the two answers the width math does not need: the **incomplete** one (the feed
//! ended inside a sequence, so nothing is decided yet) and the **decoded surrogate**
//! (`ED A0 80` is a well-formed sequence that is not a `char`, so the byte rule
//! answers it). The rules are [`super`]'s; this file is one step of them.

use alloc::vec::Vec;

use crate::repl::line::keys::{Key, Step};

/// DEL: the one byte above the printable band named by its value (Backspace on most
/// terminals, Ctrl+H on others — the bytes cannot tell, so policy binds the value).
const DEL: u8 = 0x7f;

/// The single-byte rules: the C0 band and DEL name the byte itself (Tab is Ctrl+I,
/// Enter is Ctrl+M, Backspace is DEL or Ctrl+H, ESC is Ctrl+`[` — the aliases, reported
/// as values because the bytes cannot tell them apart), printable ASCII is one
/// codepoint, and any other byte is its own byte key. The bands' edges are pairs, so
/// every comparison here has a row: the C0 band and the printable band meet at
/// `0x1F`/`0x20`, and the printable band and DEL meet at `0x7E`/`0x7F`. `escape.rs`
/// calls this for every byte of a sequence it passes through, so an unknown sequence
/// answers one key per byte.
pub(crate) fn single_key(byte: u8) -> Key {
    match byte {
        0x00..=0x1F | DEL => Key::Control(byte),
        0x20..=0x7E => Key::Char(char::from(byte)),
        _ => Key::Byte(byte),
    }
}

/// Decide one position of `pending` that the dispatch did not send to `escape.rs`:
/// the single-byte rules answer a byte the lead table does not list, a multi-byte lead
/// answers one codepoint for its whole sequence, and a sequence the feed cut short
/// answers nothing until the feed ends.
pub(crate) fn byte_step(bytes: &[u8], pos: usize, at_end: bool, out: &mut Vec<Key>) -> Step {
    let lead = *bytes.get(pos)?;
    let Some(len) = lead_len(lead) else {
        out.push(single_key(lead));
        return Some(1);
    };
    let Some(seq) = bytes.get(pos..pos + len) else {
        if at_end {
            out.push(single_key(lead));
            return Some(1);
        }
        return None;
    };
    match decode(lead, len, seq) {
        Some(cp) => {
            out.push(Key::Char(cp));
            Some(len)
        }
        None => {
            out.push(single_key(lead));
            Some(1)
        }
    }
}

/// The length of the multi-byte sequence a lead byte starts; `None` is the single-byte
/// case. The bands are the width math's exactly, so the overlong leads `0xC0`/`0xC1`
/// and everything from `0xF5` up start nothing and are answered byte by byte.
fn lead_len(lead: u8) -> Option<usize> {
    match lead {
        0xC2..=0xDF => Some(2),
        0xE0..=0xEF => Some(3),
        0xF0..=0xF4 => Some(4),
        _ => None,
    }
}

/// The codepoint of a whole sequence (`seq` is exactly `len` bytes, `lead` its first),
/// `None` when a tail is not one or when the value is not a `char`. The mask is the
/// lead's own payload width; each tail contributes six bits. The accumulate step sums
/// the two with `+`: the operands' bit ranges are disjoint (the left side's six lowest
/// bits are zero, the right side lives in exactly those six), so the sum is the
/// composition — and a sum has mutants that move the value, which `|` on disjoint bits
/// does not (CATCHING_MUTANTS rule 8). The exact-codepoint rows in
/// `repl/line/keys/tests.rs` are the ones that read the value.
fn decode(lead: u8, len: usize, seq: &[u8]) -> Option<char> {
    let mask = match len {
        2 => 0x1F,
        3 => 0x0F,
        _ => 0x07,
    };
    let mut cp = u32::from(lead) & mask;
    for &tail in seq.get(1..)? {
        if !(0x80..=0xBF).contains(&tail) {
            return None;
        }
        cp = (cp << 6) + u32::from(tail & 0x3F);
    }
    char::from_u32(cp)
}
