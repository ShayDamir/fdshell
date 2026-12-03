// mutants: -C --lib -- -E 'test(/^paren_scan::/)'

use alloc::vec::Vec;

use nest::Nest;

mod nest;

/// Scan the body of a parenthesized expression from a byte stream positioned
/// just after an opening `(`, tracking quote state: an escape pair `\X` shields
/// the next byte (inside double quotes too), so an escaped `)`, `(`, `"` never
/// counts, and the pair is kept in the body for the recursive parse. Quotes and
/// parens inside double quotes are data. A `'…'` span is opaque (task #141):
/// its bytes never count and its backslash shields nothing. `depth` counts the
/// parens the caller already consumed, so the body ends at the first `)`
/// bringing the count back to `depth`. Returns the body without that final `)`,
/// or `None` if the input ends first.
pub(crate) fn scan_paren_body(bytes: &mut impl Iterator<Item = u8>, depth: u32) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    let mut nest = Nest::new(depth);
    while let Some(c) = bytes.next() {
        if nest.escape_applies(c) {
            let escaped = bytes.next()?;
            nest.consume(&mut body, c, false);
            nest.consume(&mut body, escaped, true);
            continue;
        }
        if nest.closes(c) {
            return Some(body);
        }
        nest.consume(&mut body, c, false);
    }
    None
}

/// Scan the body of a `$(…)` expression: one `(` consumed by the caller.
pub(crate) fn scan_dollar_paren_body(bytes: &mut impl Iterator<Item = u8>) -> Option<Vec<u8>> {
    scan_paren_body(bytes, 1)
}

/// Scan a parenthesized body from `start` (just past the opening paren(s) the
/// caller consumed) in a slice, tracking quote state like
/// `scan_paren_body`. `depth` is how many parens the caller already consumed;
/// the body ends at the first `)` bringing the count back to `depth`. Returns
/// the body without that final `)` and the index just past it, or `None` if
/// the input ends first.
pub(crate) fn scan_at(body: &[u8], start: usize, depth: u32) -> Option<(Vec<u8>, usize)> {
    let mut out = Vec::new();
    let mut nest = Nest::new(depth);
    let mut i = start;
    while let Some(&c) = body.get(i) {
        i += 1;
        if nest.escape_applies(c) {
            // The escape pair is kept in the body (the recursive parse sees
            // it), so an escaped `)`/`(`/`"` never counts.
            let escaped = *body.get(i)?;
            i += 1;
            nest.consume(&mut out, c, false);
            nest.consume(&mut out, escaped, true);
            continue;
        }
        if nest.closes(c) {
            return Some((out, i));
        }
        nest.consume(&mut out, c, false);
    }
    None
}

#[cfg(test)]
mod tests;
