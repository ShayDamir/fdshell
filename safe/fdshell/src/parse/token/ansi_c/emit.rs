// mutants: -C --lib -C --test -C quotes -- -E 'test(/^parse::token::ansi_c::/) | binary(quotes)'

//! Writing decoded `$'…'` bytes into the word: the span's own encoding, so a
//! decoded `\`, `$` or `` ` `` arrives at both readers as the pair they fold back
//! (task #156). The UTF-8 assembly sums a masked fraction and a lead/continuation
//! prefix — the two never overlap, so it is written `+`, the shape whose mutants
//! are killable (CATCHING_MUTANTS rule 8); the exact-codepoint rows in `tests.rs`
//! sit on every width threshold and on a zero group.

use crate::bytes::ESCAPE;
use crate::error::parse::ParseError;
use crate::parse::token::State;
use error_stack::Report;

/// The lead byte and lead mask of each UTF-8 width (index = width − 1). Bash
/// encodes the codepoint it gathered with this rule, surrogates included
/// (`\uD800` is the three bytes `355 240 200`, measured).
const UTF8: [(u8, u8); 4] = [(0x00, 0x7F), (0xC0, 0x1F), (0xE0, 0x0F), (0xF0, 0x07)];

/// The UTF-8 width of a codepoint.
fn utf8_len(cp: u32) -> usize {
    if cp < 0x80 {
        1
    } else if cp < 0x800 {
        2
    } else if cp < 0x10000 {
        3
    } else {
        4
    }
}

impl State {
    /// A decoded byte, and each byte of a decoded codepoint: the span's own
    /// encoding, so a decoded `\`, `$` or `` ` `` reaches both readers as the pair
    /// they fold back. A decoded NUL is the span's `ShortCStr` error — bash's C
    /// strings drop it silently (documented divergence, pinned).
    pub(super) fn push_span_byte(&mut self, b: u8) -> Result<(), Report<ParseError>> {
        if matches!(b, b'\\' | b'$' | b'`') {
            self.push_masked(ESCAPE, true)?;
        }
        self.push_masked(b, true)
    }

    /// The value of a finished run, as one byte (octal and hex are read mod 256)
    /// or as the UTF-8 of a codepoint (`\u`, `\U`).
    pub(super) fn emit_value(&mut self, value: u32, utf8: bool) -> Result<(), Report<ParseError>> {
        if utf8 {
            return self.push_utf8(value);
        }
        self.push_span_byte(value as u8)
    }

    fn push_utf8(&mut self, cp: u32) -> Result<(), Report<ParseError>> {
        let n = utf8_len(cp);
        let Some(&(lead, mask)) = UTF8.get(n - 1) else {
            return Ok(());
        };
        self.push_span_byte((((cp >> (6 * (n - 1))) as u8) & mask) + lead)?;
        for k in (0..n - 1).rev() {
            self.push_span_byte(0x80 + ((cp >> (6 * k)) & 0x3F) as u8)?;
        }
        Ok(())
    }
}
