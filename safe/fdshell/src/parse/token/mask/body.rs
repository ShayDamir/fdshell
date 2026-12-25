// mutants: -C --lib -- -E 'test(/^parse::/)'

//! The segment-wise push of an enclosed `${ … }` body (`super`'s
//! `push_masked` family): the body scan reports the inner quote pairs'
//! stripped-body ranges, and the body is pushed with a fresh region per
//! pair and a resume marker where the enclosing region takes over again
//! (task #796).

use super::super::State;
use crate::error::parse::ParseError;
use crate::mask::MaskBit;
use error_stack::{Report, ResultExt};

impl State {
    /// One byte as the start of a fresh quote region, whatever `region_open`
    /// says: the inner pair of an enclosed `${ … }` body opens a region the
    /// enclosing tokenizer never saw (task #796).
    pub(in crate::parse) fn push_region_start(&mut self, b: u8) -> Result<(), Report<ParseError>> {
        self.region_open = true;
        self.cur
            .push_byte(b)
            .change_context(ParseError::InvalidChar { ch: 0 })?;
        self.mask.push(MaskBit::QuotedStart);
        Ok(())
    }

    /// One byte as the enclosing region resuming after an inner quote pair
    /// closed inside a `${ … }` body: quoted on the word surface, but the
    /// region it belongs to opened before the braces (task #796). Following
    /// bytes of the enclosing run continue as plain `Quoted`.
    pub(in crate::parse) fn push_resume(&mut self, b: u8) -> Result<(), Report<ParseError>> {
        self.region_open = true;
        self.cur
            .push_byte(b)
            .change_context(ParseError::InvalidChar { ch: 0 })?;
        self.mask.push(MaskBit::QuotedResume);
        Ok(())
    }

    /// A `${ … }` body pushed segment-wise over its inner quote pairs'
    /// `intervals` (stripped-body `(start, end)` ranges, in close order):
    /// bytes inside a pair open a fresh region, bytes between pairs resume
    /// the enclosing one. The first byte before any pair continues the
    /// enclosing region as `push_masked` would, so a body with no pair
    /// pushes exactly as `push_masked_run` did.
    pub(in crate::parse) fn push_masked_body(
        &mut self,
        bytes: &[u8],
        intervals: &[(usize, usize)],
    ) -> Result<(), Report<ParseError>> {
        let mut pos = 0usize;
        let mut resumed = false;
        for &(start, end) in intervals {
            let start = start.max(pos).min(bytes.len());
            let end = end.max(start).min(bytes.len());
            if let Some(run) = bytes.get(pos..start) {
                self.push_enclosing(run, resumed)?;
            }
            if let Some(pair) = bytes.get(start..end) {
                self.push_interval(pair)?;
            }
            pos = end;
            resumed = true;
        }
        if let Some(run) = bytes.get(pos..) {
            self.push_enclosing(run, resumed)?;
        }
        Ok(())
    }

    /// The bytes inside one inner quote pair: a fresh region start, then
    /// the rest continuing it. An empty pair pushes nothing.
    fn push_interval(&mut self, pair: &[u8]) -> Result<(), Report<ParseError>> {
        let Some((first, rest)) = pair.split_first() else {
            return Ok(());
        };
        self.push_region_start(*first)?;
        for &b in rest {
            self.push_masked(b, true)?;
        }
        Ok(())
    }

    /// An enclosing run of a `${ … }` body: after an inner pair closed, its
    /// first byte is the resume marker and the rest continue the region;
    /// before any pair, every byte continues the enclosing region.
    fn push_enclosing(&mut self, bytes: &[u8], resumed: bool) -> Result<(), Report<ParseError>> {
        let Some((first, rest)) = bytes.split_first() else {
            return Ok(());
        };
        if resumed {
            self.push_resume(*first)?;
        } else {
            self.push_masked(*first, true)?;
        }
        for &b in rest {
            self.push_masked(b, true)?;
        }
        Ok(())
    }
}
