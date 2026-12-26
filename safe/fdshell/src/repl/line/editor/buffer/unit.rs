// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! One key-unit: the bytes exactly one decoded key stands for, in a fixed-size slot
//! (a codepoint's UTF-8 is at most four bytes). The buffer is a list of these, which
//! is what makes the cursor a **unit index** — the buffer never re-derives the UTF-8
//! rule (epic decision 2, and the reason it stores the decoder's units rather than
//! raw bytes: a fourth copy of the rule is the two-scanners-diverge trap).
//!
//! A unit holding the ESC byte — an unknown sequence the decoder passed through as
//! literal bytes — is therefore zero-width here, and the row that pins it is the
//! agreement between the two layers. The display width of a run of units is
//! [`crate::repl::prompt::width`]'s own per-unit answer, so the cursor geometry and
//! the prompt width provably agree.

use alloc::vec::Vec;

use crate::repl::line::keys::Key;

/// The bytes one key-unit can hold: a codepoint's UTF-8 is at most four.
const MAX_UNIT_BYTES: usize = 4;

/// One key-unit: the bytes of exactly one decoded key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unit {
    bytes: [u8; MAX_UNIT_BYTES],
    len: u8,
}

impl Unit {
    /// The unit for the bytes one key stands for; longer than a codepoint is no
    /// unit at all.
    fn new(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MAX_UNIT_BYTES {
            return None;
        }
        let mut slot = [0; MAX_UNIT_BYTES];
        for (i, byte) in slot.iter_mut().enumerate().take(bytes.len()) {
            *byte = *bytes.get(i)?;
        }
        Some(Self {
            bytes: slot,
            len: bytes.len() as u8,
        })
    }

    /// The unit a key stands for: a codepoint's UTF-8, a byte-fallback byte, or a
    /// byte the decoder names by its value (the C0 band, DEL, and the lone ESC the
    /// pass-through rule answers). A named key — an arrow, a Home — has no bytes of
    /// its own, and inserts nothing here.
    pub(crate) fn from_key(key: Key) -> Option<Self> {
        match key {
            Key::Char(c) => Self::new(c.encode_utf8(&mut [0; MAX_UNIT_BYTES]).as_bytes()),
            Key::Byte(b) | Key::Control(b) => Self::new(&[b]),
            _ => None,
        }
    }

    /// The unit's bytes.
    pub(crate) fn bytes(&self) -> &[u8] {
        self.bytes.get(..usize::from(self.len)).unwrap_or(&[])
    }
}

/// The bytes of `units`, in order.
pub(crate) fn units_bytes(units: &[Unit]) -> Vec<u8> {
    let mut out = Vec::new();
    append_bytes(units, &mut out);
    out
}

/// Append the bytes of `units`, in order, to `out` — the redraw's tail, so a
/// reprint reuses the caller's buffer instead of allocating one per key.
pub(crate) fn append_bytes(units: &[Unit], out: &mut Vec<u8>) {
    for unit in units {
        out.extend_from_slice(unit.bytes());
    }
}
