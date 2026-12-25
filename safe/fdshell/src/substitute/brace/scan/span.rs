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
    /// (`scan/tests.rs` aligns it with the given bytes). An enclosing region
    /// resuming after an inner pair closed is marked `QuotedResume`
    /// (`parse/token/mask/body.rs`, task #796): it reads unquoted, and so do
    /// the `Quoted` bytes that follow it until the next region start.
    pub(in crate::substitute) fn quoted(&self, i: usize) -> bool {
        // The nearest boundary at or before `i` decides: a region start
        // opened inside the braces shields, a resume or a run with no
        // in-mask start reads raw.
        (0..=i).rev().find_map(|j| match self.mask.get(j).copied() {
            Some(MaskBit::QuotedResume) | Some(MaskBit::Unquoted) | None => Some(false),
            Some(MaskBit::QuotedStart) => Some(j >= self.body_start),
            Some(MaskBit::Quoted) => None,
        }) == Some(true)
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
