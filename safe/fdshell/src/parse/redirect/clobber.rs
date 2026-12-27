// mutants: --include-test fdshell --include-test redirect
//! The ONE `>`-terminated operator rule behind the `>|` clobber operator
//! (POSIX #2.2), shared by the tokenizer's `|` absorption
//! (`parse/token_pipe.rs`) and the byte-level heredoc word scan
//! (`scan/heredoc/ops.rs`): the two layers decide raw-byte structure from the
//! same predicate over the word's raw bytes + quote mask, so their `<<` counts
//! cannot diverge (LESSONS: byte-level and token-level rules must agree).

use crate::bytes::SQUOTE;
use crate::mask::MaskBit;
use crate::mask::quoted_at;
use alloc::vec::Vec;
use pipe::word_start;

mod pipe;

pub(crate) use pipe::{pipe_token_span, pipeline_pipe};

/// The shared rule: the word's last byte is `>`, unquoted and not the second
/// byte of an escape pair, and no unquoted `>`/`<` byte comes before it — so
/// `a>`, `2>|`, `&>` and the bare `>` are `>`-terminated, while `>>`, `>&`,
/// `<>`, `a>b` and `x\>` are not. A `%`-leading word (the capture operator)
/// keeps its own absorption, where earlier operator bytes do not disqualify it.
/// `quoted[i]` is true when byte `i` is inside quotes (double or single), so a
/// quoted `>` never terminates an operator word: the `quoted.get(last)` arm is
/// the same fact as the token-level quoting gate (`redirect::quoted_bytes`,
/// task #264) applied to the word-break question — `'1'>|f` absorbs the `|`
/// and clobbers fd 1 at **both** levels. The `bytes.first() == Some(&b'%')`
/// arm is the `%`-prefixed capture operator's own rule (`parse/capture.rs`),
/// exempt from that gate.
pub(crate) fn clobber_word(bytes: &[u8], quoted: &[MaskBit]) -> bool {
    let last = bytes.len().saturating_sub(1);
    if bytes.get(last) != Some(&b'>') || quoted_at(quoted, last) {
        return false;
    }
    let percent = bytes.first() == Some(&b'%');
    let mut i = 0;
    while i < last {
        let quoted_byte = quoted_at(quoted, i);
        if !quoted_byte && bytes.get(i) == Some(&b'\\') {
            // The escape pair shields the byte after the backslash.
            i += 2;
            continue;
        }
        if !quoted_byte && !percent && matches!(bytes.get(i), Some(b'>' | b'<')) {
            return false;
        }
        i += 1;
    }
    // Landing past `last` means the `>` was an escape pair's second byte.
    i == last
}

/// Per-byte quote mask of `line[0..e]`: a quoted bit for a byte inside `"…"` or
/// a `'…'` span. The scan knows only quoted-ness, so no bit of this derived mask
/// is a region start (`MaskBit::from_quoted`). The quote delimiters and the bytes of an unquoted escape pair
/// are `false`, and the mask is parallel to the bytes. It is scanned from the
/// line start, so a word's mask slice knows the quote state at its first byte
/// (a word that begins with the closing `"` of a quoted span is the case that
/// a word-local scan gets wrong).
pub(crate) fn quote_mask(line: &[u8], e: usize) -> Vec<MaskBit> {
    let mut mask = Vec::new();
    let mut in_quote = false;
    let mut in_single = false;
    let mut i = 0;
    while i < e {
        mask.push(MaskBit::from_quoted(in_quote || in_single));
        match line.get(i) {
            Some(b'"') if !in_single => {
                in_quote = !in_quote;
                i += 1;
            }
            Some(&SQUOTE) if !in_quote => {
                in_single = !in_single;
                i += 1;
            }
            Some(b'\\') if !in_quote && !in_single => {
                // The escape pair is two unquoted bytes.
                mask.push(MaskBit::Unquoted);
                i += 2;
            }
            _ => i += 1,
        }
    }
    mask
}

/// Whether the `|` at `k` is the byte of a `>|` clobber operator, so it is an
/// operator byte, not a pipeline pipe, and it does not break a word. Callers
/// pass a `k` they have already matched to a `|`; the word is the run that ends
/// at `k - 1`, back to a byte that ends a word ([`pipe::word_start`], the same
/// scan [`pipe::pipeline_pipe`] walks): whitespace, `;`, newline, or `)` —
/// `scan::advance::is_word_break` without `|`, `<` and `>`, because an absorbed
/// `|` is part of the operator word and operator bytes never break a word (as in
/// the tokenizer).
pub(crate) fn clobber_pipe(line: &[u8], k: usize) -> bool {
    let mask = quote_mask(line, k);
    let s = word_start(line, k);
    let word = line.get(s..k).unwrap_or(b"");
    clobber_word(word, mask.get(s..k).unwrap_or(&[]))
}

#[cfg(test)]
mod tests;
