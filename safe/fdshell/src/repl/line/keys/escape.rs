// mutants: -C --lib -C --test -C repl -C --test -C read -- -E 'test(/^repl::/) | binary(repl) | binary(read)'

//! The escape step of the decoder: the grammar, the named-sequence table, and the
//! pass-through answer. The grammar is the one task #640 documented for the prompt
//! layer (ECMA-48: ESC, one introducer byte `0x40–0x5F`, parameter/intermediate bytes
//! `0x20–0x3F`, a final byte `0x40–0x7E` ends the sequence). A second ESC is never
//! consumed: it starts a **new** sequence, so the scan for the incomplete one stops
//! where that ESC sits — the shape the two layers agree on, in
//! `keys/tests.rs::a_second_escape_starts_a_new_sequence` and in #640's
//! `repl/prompt/width/tests.rs::an_incomplete_csi_cut_short_by_an_esc_is_measured_first`
//! (LESSONS: "The two escape decoders have different grammars, and the record keeps
//! the boundary (task #616)": the answers differ at purpose, the boundary is the rule).
//!
//! The table matches **whole sequences**, exactly the spellings in it, so a modifier
//! (`ESC [ 1;5D`) or an unnamed number (`ESC [ 2~`, Insert) is unknown and lands on the
//! pass-through rule; matching the final byte alone would swallow both, and each
//! spelling in the table is pinned by its own row. **An unknown sequence answers its
//! own bytes, one key per byte**, each decoded by the single-byte rules in `byte.rs` —
//! the documented rule, and readline's documented default for a sequence nothing is
//! bound to (the module doc of [`super`] cites both). Bracketed paste, mouse reporting
//! and the string sequences are out of v1 for want of a terminator/payload state, and
//! their rows pin that answer rather than claiming support.
//!
//! A run that reaches the end of the buffer decides nothing on its own: the feed may
//! yet complete it. At the end of the feed only a run of nothing but the ESC has an
//! answer — the bare `ESC` key. Any longer open run stays pending, which is what the
//! shared stdin buffer takes back.

use alloc::vec::Vec;

use crate::repl::line::keys::byte::single_key;
use crate::repl::line::keys::{Key, Step};

/// The spellings the decoder names, exactly the ones the task lists — each is its own
/// entry, so each has its own row. Home and End have both spellings because both are
/// what the keys send.
const NAMED: &[(&[u8], Key)] = &[
    (b"\x1b[A", Key::Up),
    (b"\x1b[B", Key::Down),
    (b"\x1b[C", Key::Right),
    (b"\x1b[D", Key::Left),
    (b"\x1b[H", Key::Home),
    (b"\x1b[1~", Key::Home),
    (b"\x1b[F", Key::End),
    (b"\x1b[4~", Key::End),
    (b"\x1b[3~", Key::Delete),
    (b"\x1b[5~", Key::PageUp),
    (b"\x1b[6~", Key::PageDown),
];

/// Decide the escape run at `pos`, whose byte is ESC (that is why the dispatch brought
/// it here): a run the grammar completes is its named key, or its own bytes when
/// nothing is named; a run cut short mid-buffer is unknown, so it passes through; a
/// run that reaches the end of the buffer decides nothing unless the feed has ended,
/// and then only a run of nothing but the ESC answers — `Escape`.
pub(crate) fn escape_step(bytes: &[u8], pos: usize, at_end: bool, out: &mut Vec<Key>) -> Step {
    let (run, closed) = scan(bytes, pos);
    if closed {
        let seq = bytes.get(pos..pos + run)?;
        match lookup(seq) {
            Some(key) => {
                out.push(key);
                Some(run)
            }
            None => {
                pass_through(seq, out);
                Some(run)
            }
        }
    } else if pos + run < bytes.len() {
        // Cut short by a byte the grammar does not accept — a second ESC, a C0 byte —
        // so the run is decided, and as unknown.
        pass_through(bytes.get(pos..pos + run)?, out);
        Some(run)
    } else if at_end && run == 1 {
        out.push(Key::Escape);
        Some(1)
    } else {
        None
    }
}

/// How many bytes the grammar's run from `pos` takes, and whether a final byte ended
/// it. `false` means the run stopped at a byte the grammar does not accept, or ran to
/// the end of the buffer — the caller tells those two apart.
fn scan(bytes: &[u8], pos: usize) -> (usize, bool) {
    let mut run = 1;
    if bytes
        .get(pos + run)
        .is_some_and(|&b| (0x40..=0x5F).contains(&b))
    {
        run += 1;
    }
    while bytes
        .get(pos + run)
        .is_some_and(|&b| (0x20..=0x3F).contains(&b))
    {
        run += 1;
    }
    if bytes
        .get(pos + run)
        .is_some_and(|&b| (0x40..=0x7E).contains(&b))
    {
        return (run + 1, true);
    }
    (run, false)
}

/// The named key of a whole sequence; `None` is the pass-through rule's case.
fn lookup(seq: &[u8]) -> Option<Key> {
    NAMED
        .iter()
        .find(|&&(named, _)| named == seq)
        .map(|&(_, key)| key)
}

/// The pass-through answer: the sequence's own bytes, each decoded by the single-byte
/// rules.
fn pass_through(seq: &[u8], out: &mut Vec<Key>) {
    for &byte in seq {
        out.push(single_key(byte));
    }
}
