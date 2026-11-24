// mutants: -C --lib -C --test -C repl -- -E 'test(/^completion::/) | binary(repl)'

//! The word rule: the bytes a word scan stops on, and the answer for one unit's bytes.
//! The word itself is the run **ending at the cursor** — the cursor ends it, so bytes
//! behind the cursor are not part of it (measured against bash 5.3.9 on a real pty,
//! 2026-11-24: `f b␥eta` + Tab completes `b`, and the `eta` behind the cursor stays) —
//! and the run is walked by the buffer, which owns the units. This is tab-completion's
//! rule; [`crate::repl::complete`] is the other, different "complete" (it asks whether a
//! construct is closed), and the two never merge.
//!
//! [`BREAK`] is `rl_basic_word_break_characters` kept whole, because the engine will need
//! the whole of it, and it stays **data** rather than a per-byte arm: two of its members
//! have no producer in the buffer today — the decoder *names* those bytes (Tab is the
//! completion key, `\n` is accept-line), so no row can reach them. Every other member is
//! a typed, printable byte, and each is pinned by a row here.

/// The bytes the word scan stops on: readline's documented set, plus the space, which is
/// the shell's word separator.
const BREAK: &[u8] = b" \t\n\"'><=;|&(:";

/// The bytes one unit stands for: `true` when the word scan stops here. A multi-byte
/// codepoint never is (no break byte reaches it as a unit), and a run of no bytes ends
/// the word too.
pub(crate) fn is_break(bytes: &[u8]) -> bool {
    bytes.first().is_some_and(|byte| BREAK.contains(byte))
}
