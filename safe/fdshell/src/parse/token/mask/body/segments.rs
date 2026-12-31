// mutants: --test-lib

//! The segment-wise push of an enclosed `${ … }` body (`super`'s
//! `push_masked` family): the body scan reports the inner quote pairs'
//! stripped-body ranges, and the body is pushed with a fresh region per
//! pair and a resume marker where the enclosing region takes over again
//! (task #796), with `$'…'` pairs decoded at push time (task #878).

use super::super::super::State;
use crate::error::parse::ParseError;
use alloc::vec::Vec;
use error_stack::Report;

impl State {
    /// A `${ … }` body pushed segment-wise over its inner quote pairs'
    /// `intervals` (stripped-body `(start, end)` ranges, in close order),
    /// with the `$'…'` pairs among them in `ansi_intervals` (the same ranges,
    /// a close-ordered subset): bytes inside a plain pair open a fresh
    /// region, bytes inside a `$'…'` pair decode through the ANSI-C machinery
    /// (dropping the `$` one byte before the pair), and bytes between pairs
    /// resume the enclosing one. The first byte before any pair continues
    /// the enclosing region as `push_masked` would, so a body with no pair
    /// pushes exactly as `push_masked_run` did. Returns the caller's
    /// zero-byte `spans` (raw stripped-body offsets) rebased through each
    /// ANSI-C interval's length change (decoded bytes need not match raw
    /// bytes, and an empty pair after a decoded interval sits at a shifted
    /// offset).
    pub(in crate::parse) fn push_masked_body(
        &mut self,
        bytes: &[u8],
        intervals: &[(usize, usize)],
        ansi_intervals: &[(usize, usize)],
        spans: &[usize],
    ) -> Result<Vec<usize>, Report<ParseError>> {
        let mut pos = 0usize;
        let mut resumed = false;
        let mut ansi = 0usize;
        let mut shifts: Vec<(usize, isize)> = Vec::new();
        for &(start, end) in intervals {
            let is_ansi = ansi_intervals.get(ansi) == Some(&(start, end));
            if is_ansi {
                ansi += 1;
            }
            let start = start.max(pos).min(bytes.len());
            let end = end.max(start).min(bytes.len());
            if is_ansi {
                if let Some(run) = bytes.get(pos..start.saturating_sub(1).max(pos)) {
                    self.push_enclosing(run, resumed)?;
                }
                // Measured around the decode alone, so the enclosing run's
                // raw bytes do not leak into the interval's delta.
                let before = self.cur.len();
                if let Some(pair) = bytes.get(start..end) {
                    self.push_ansi_interval(pair)?;
                }
                let raw = end.saturating_sub(start.saturating_sub(1));
                let delta = shifts.last().map_or(0, |&(_, d)| d) + self.cur.len() as isize
                    - before as isize
                    - raw as isize;
                shifts.push((end, delta));
            } else {
                if let Some(run) = bytes.get(pos..start) {
                    self.push_enclosing(run, resumed)?;
                }
                if let Some(pair) = bytes.get(start..end) {
                    self.push_interval(pair)?;
                }
            }
            pos = end;
            resumed = true;
        }
        if let Some(run) = bytes.get(pos..) {
            self.push_enclosing(run, resumed)?;
        }
        Ok(Self::rebase_spans(spans, &shifts))
    }

    /// Raw-body zero-byte `spans` mapped through the ANSI-C intervals'
    /// length changes recorded as `(raw end, cumulative delta)`: a span
    /// after an interval moves by that interval's delta, a span before it
    /// stays. Both lists are in close order, so one pointer walk suffices.
    fn rebase_spans(spans: &[usize], shifts: &[(usize, isize)]) -> Vec<usize> {
        let mut out = Vec::with_capacity(spans.len());
        let mut shift = 0usize;
        for &s in spans {
            while let Some(&(raw_end, _)) = shifts.get(shift)
                && raw_end <= s
            {
                shift += 1;
            }
            let delta = shift
                .checked_sub(1)
                .and_then(|i| shifts.get(i))
                .map_or(0, |&(_, d)| d);
            out.push((s as isize + delta).max(0) as usize);
        }
        out
    }
}
