//! The bounded parser for an already-captured decorator/daemon answer.
//!
//! One candidate per line: the trailing newline is optional, empty lines
//! are skipped, one trailing `\r` per line is stripped (CRLF, including a
//! final unterminated one), and interior bytes pass through verbatim — no
//! trimming, no dedup, no sort, no UTF-8 conversion anywhere (STYLE §6.7),
//! so NUL and non-UTF-8 bytes survive as bytes. Over the cap the answer
//! is empty, not a truncated prefix: the seam is infallible, and failure
//! *is* "no candidates".

use alloc::vec::Vec;

/// The most input bytes one captured answer may hold. A completion answer
/// is a bounded capture; 64 KiB is far above any realistic candidate list
/// and bounds the parse allocation.
pub(crate) const MAX_ANSWER_BYTES: usize = 64 * 1024;

/// The candidates in `input`, in capture order — `[]` when the input is
/// over the cap or holds no non-empty line.
pub(crate) fn parse(input: &[u8]) -> Vec<Vec<u8>> {
    if input.len() > MAX_ANSWER_BYTES {
        return Vec::new();
    }
    input
        .split(|&byte| byte == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        .filter(|line| !line.is_empty())
        .map(<[u8]>::to_vec)
        .collect()
}

#[cfg(test)]
mod tests;
