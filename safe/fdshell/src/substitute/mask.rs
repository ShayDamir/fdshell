// mutants: -C --lib -C --test -C cmd_subst -- -E 'test(/^substitute::/) | binary(cmd_subst)'
//! Quote-mask helpers for the substitution pass: the output side. The input
//! side — the counting byte stream every helper walks — is `counting.rs`.

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

// Re-exported, not just imported: the whole pass names the stream as
// `mask::Counting`, and moving it must not rewrite two dozen `use` lines.
pub(super) use super::counting::Counting;
use crate::error::resolve::ResolveError;
use crate::mask::MaskBit;

pub(super) fn push_byte(
    out: &mut ShortCStr,
    mask: &mut Vec<MaskBit>,
    b: u8,
    quoted: bool,
) -> Result<(), Report<ResolveError>> {
    out.push_byte(b).change_context(ResolveError::NulByte)?;
    mask.push(MaskBit::from_quoted(quoted));
    Ok(())
}

/// Append `text` to `out`, marking every byte with `quoted` in `mask`. `nul` is
/// the frame a NUL byte in `text` answers: the caller is the only one who knows
/// where those bytes came from, and only it can name them (LESSONS: "A NUL byte
/// is reachable only at the entry points that ingest outside bytes").
fn append(
    out: &mut ShortCStr,
    mask: &mut Vec<MaskBit>,
    text: &[u8],
    quoted: bool,
    nul: ResolveError,
) -> Result<(), Report<ResolveError>> {
    let before = out.len();
    out.push_checked(text).change_context(nul)?;
    pad_mask(mask, before, out.len(), quoted);
    Ok(())
}

/// Append bytes the **shell rendered itself** — a tilde's `$HOME`, a `$((…))`
/// number, a `/dev/fd/N` path. Those are NUL-free by construction, so a NUL is
/// an invariant violation and answers `NulByte`.
pub(super) fn push_expanded(
    out: &mut ShortCStr,
    mask: &mut Vec<MaskBit>,
    text: &[u8],
    quoted: bool,
) -> Result<(), Report<ResolveError>> {
    append(out, mask, text, quoted, ResolveError::NulByte)
}

/// Append a **child's captured stdout**. The producer wrote those bytes, so the
/// frame names the substitution the user wrote, never a variable name.
pub(super) fn push_captured(
    out: &mut ShortCStr,
    mask: &mut Vec<MaskBit>,
    text: &[u8],
    quoted: bool,
) -> Result<(), Report<ResolveError>> {
    append(out, mask, text, quoted, ResolveError::SubstNul)
}

/// Extend `mask` with `quoted` bits until it is as long as `len`. Expansion
/// output has no quote regions of its own, so every bit is a plain
/// quoted/unquoted one: a derived mask never claims a region start.
fn pad_mask(mask: &mut Vec<MaskBit>, before: usize, len: usize, quoted: bool) {
    for _ in before..len {
        mask.push(MaskBit::from_quoted(quoted));
    }
}

/// After a helper consumed input from the shared peekable, sync `idx` to the
/// consumption count and pad `mask` to the output's new length.
pub(super) fn realign(
    idx: &mut usize,
    peek: &Counting<'_>,
    mask: &mut Vec<MaskBit>,
    before: usize,
    out: &ShortCStr,
    quoted: bool,
) {
    *idx = peek.consumed();
    pad_mask(mask, before, out.len(), quoted);
}
