// mutants: -C --lib -C --test -C loops -C --test -C backslash -C --test -C cond_blocks -- -E 'test(/^parse::/) | binary(loops) | binary(backslash) | binary(cond_blocks)'

//! The heredoc masking of one statement text, shared by the tokenizer
//! iterator and the helpers that re-read `line` behind its back.

use alloc::vec::Vec;

use super::is_structural;

/// The opaque body regions and the delimiter-line spans derived from
/// them in **one** scan ([`body_regions`], with [`terminator_end`] for
/// the line ends). The tokenizer feeds the masked bytes through its
/// iterator instead of copying the line into a `Vec` first; [`Self::byte`]
/// answers the masked byte at any index for the helpers that still
/// re-read `line`.
pub(crate) struct HeredocMask {
    regions: Vec<(usize, usize)>,
    terminators: Vec<(usize, usize)>,
}

impl HeredocMask {
    /// The mask for `line`, or `None` when it carries no heredoc body.
    pub(crate) fn build(line: &[u8]) -> Option<Self> {
        let regions = crate::scan::heredoc::body_regions(line);
        if regions.is_empty() {
            return None;
        }
        let terminators = regions
            .iter()
            .map(|&(_, term_start)| {
                (
                    term_start,
                    crate::scan::heredoc::terminator_end(line, term_start),
                )
            })
            .filter(|(start, stop)| stop != start)
            .collect();
        Some(Self {
            regions,
            terminators,
        })
    }

    /// The masked byte at `idx`: a space for every body byte, a space
    /// for a structural byte inside a terminator span, the original
    /// byte otherwise. `None` past the end of `line`.
    pub(crate) fn byte(&self, line: &[u8], idx: usize) -> Option<u8> {
        let b = *line.get(idx)?;
        if self
            .regions
            .iter()
            .any(|&(start, end)| (start..end).contains(&idx))
        {
            return Some(b' ');
        }
        if self
            .terminators
            .iter()
            .any(|&(start, end)| (start..end).contains(&idx))
            && is_structural(b)
        {
            return Some(b' ');
        }
        Some(b)
    }

    /// The first index at or past `from` where the masked byte differs
    /// from the original: a raw `line` scan that stops before it reads
    /// the same bytes the masked iterator yields.
    pub(crate) fn next_masked(&self, line: &[u8], from: usize) -> Option<usize> {
        // A plain index walk: the spans are few and the line is a
        // statement, and the first differing byte is the first one
        // whatever span it falls in (regions and terminators interleave).
        for i in from..line.len() {
            if let Some(b) = line.get(i).copied()
                && self.byte(line, i) != Some(b)
            {
                return Some(i);
            }
        }
        None
    }

    /// A masked copy of `line[from..]`: only the helpers that scan the
    /// raw slice ahead of a quoted region need one, and only when
    /// their scan would reach a masked byte.
    pub(crate) fn masked_suffix(&self, line: &[u8], from: usize) -> Vec<u8> {
        line.get(from..)
            .unwrap_or(&[])
            .iter()
            .zip(from..)
            .map(|(&b, idx)| self.byte(line, idx).unwrap_or(b))
            .collect()
    }
}

#[cfg(test)]
mod tests;
