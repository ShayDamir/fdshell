// mutants: -C --lib -C --test -C pattern -C --test -C unset_expand -- -E 'test(/^substitute::/) | binary(pattern) | binary(unset_expand)'

//! The quoting context and the span-skipping helpers of the body scanner (the
//! rule, with its pins, is the module doc of `scan.rs`; the region-start rule
//! of clause 1 is [`Quoter::quoted`]).

use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use crate::error::resolve::ResolveError;
use crate::mask::MaskBit;
use crate::substitute::mask::Counting;

/// The quoting context of one scan: the word's mask and `body_start`, the word
/// index of the first body byte.
pub(in crate::substitute) struct Quoter<'a> {
    mask: &'a [MaskBit],
    body_start: usize,
}

impl<'a> Quoter<'a> {
    pub(in crate::substitute) fn new(mask: &'a [MaskBit], body_start: usize) -> Self {
        Self { mask, body_start }
    }

    /// Clause 1: a byte the mask marks as quoted is data — **when the quote
    /// region containing it opened inside the braces** (at or after
    /// `body_start`). A word wrapped in quotes marks every byte, yet bash
    /// expands inside double quotes, so a region opened before the `${` must
    /// not shield the scanner's machinery — the pinned array-boundary splits
    /// of `substitute/array_fields/tests.rs` (`"x ${a[@]} y"` → `x b c` /
    /// `d y`) demand the raw reading there. Inside the braces the mask decides
    /// (`scan/tests.rs` aligns it with the given bytes).
    pub(in crate::substitute) fn quoted(&self, i: usize) -> bool {
        if self.mask.get(i).copied() == Some(MaskBit::Unquoted) {
            return false;
        }
        self.region_start(i).is_some_and(|s| s >= self.body_start)
    }

    /// The byte that opened the quote region containing word byte `i`: the
    /// tokenizer marks the first byte inside an open pair `QuotedStart` and
    /// closes any region at an unquoted byte (`parse/token/mask.rs`), so the
    /// start is the last `QuotedStart` of the run. A run whose start lies
    /// outside the mask (a mask shorter than the word pads unquoted, so this
    /// is the direct-call-pin shape) reports `None` and reads raw.
    fn region_start(&self, i: usize) -> Option<usize> {
        (0..=i)
            .rev()
            .find(|&j| self.mask.get(j).copied() == Some(MaskBit::QuotedStart))
    }

    /// Clause 3: copy the span until the `)` that brings the paren depth back
    /// to zero (the opener's own `(` counts as the first depth, so `$(( … ))`
    /// needs both closers); an input that ends first leaves the region
    /// unclosed.
    pub(super) fn paren_span(
        &self,
        peek: &mut Counting<'_>,
        body: &mut ShortCStr,
    ) -> Result<(), Report<ResolveError>> {
        let mut depth: usize = 1;
        loop {
            let Some(b) = peek.next() else { return Ok(()) };
            if !self.quoted(peek.consumed() - 1) {
                match b {
                    b'\\' => {
                        self.push(body, b)?;
                        let Some(c) = peek.next() else { return Ok(()) };
                        self.push(body, c)?;
                        continue;
                    }
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => {}
                }
            }
            self.push(body, b)?;
            if matches!(b, b')') && depth == 0 {
                return Ok(());
            }
        }
    }

    /// Clause 4: copy the span until the next unquoted backtick, escape pairs
    /// skipped whole — the `closed_tick` rule of
    /// `param_op/word/truncated.rs`.
    pub(super) fn tick_span(
        &self,
        peek: &mut Counting<'_>,
        body: &mut ShortCStr,
    ) -> Result<(), Report<ResolveError>> {
        loop {
            let Some(b) = peek.next() else { return Ok(()) };
            if self.quoted(peek.consumed() - 1) {
                self.push(body, b)?;
                continue;
            }
            self.push(body, b)?;
            if b == b'\\' {
                if let Some(c) = peek.next() {
                    self.push(body, c)?;
                }
                continue;
            }
            if b == b'`' {
                return Ok(());
            }
        }
    }

    /// One consumed byte, kept in the body (mask alignment: every consumed
    /// byte lands in the text, so every arm's mask slice still indexes the
    /// byte).
    pub(super) fn push(&self, body: &mut ShortCStr, b: u8) -> Result<(), Report<ResolveError>> {
        body.push_byte(b).change_context(ResolveError::NulByte)?;
        Ok(())
    }
}
