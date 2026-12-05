// mutants: -C --lib -- -E 'test(/^history::expand::scan::/)'

//! The bounds a word designator is built from: a digit run, or the `$` that names the last
//! word — measured against bash 5.3.20 on this host (2026-12-05): `!1:1-9` and `!1:0-$` each
//! spell a range, and a digit run is read through the parser's own number rule
//! ([`crate::parse::numarg`]), the one `!n` already uses, so the two grammars cannot disagree
//! about what `12` means. A dash with nothing after it closes nothing, which is why `!1:1-`
//! answers its left side alone (measured).

use crate::history::expand::words::Pick;
use crate::parse::numarg::{LEGAL_NUMBER, decimal};

/// The byte that names the last word.
const DOLLAR: u8 = b'$';

/// The number a digit run spells, through the parser's own number rule; `None` when the bytes
/// are not a number.
pub(crate) fn value(text: &[u8]) -> Option<usize> {
    usize::try_from(decimal(text, &LEGAL_NUMBER)?).ok()
}

/// The digit run at `from`; `None` when the byte is not a digit. A run that runs to the end of
/// the line is a whole run (`echo !1:1` answers word 1, measured).
pub(crate) fn digits(line: &[u8], from: usize) -> Option<&[u8]> {
    let rest = line.get(from..)?;
    let stopped = rest
        .iter()
        .position(|b| !b.is_ascii_digit())
        .unwrap_or(rest.len());
    (stopped > 0).then(|| rest.get(..stopped)).flatten()
}

/// The byte a digit run ends at.
pub(crate) fn digits_end(line: &[u8], from: usize) -> Option<usize> {
    from.checked_add(len_of(line, from)?)
}

/// A range's right bound: a digit run or `$`; `None` is a dash that closes nothing.
pub(crate) fn closed_bound(line: &[u8], from: usize) -> Option<Pick> {
    let first = *line.get(from)?;
    if first.is_ascii_digit() {
        return Some(Pick::Index(value(digits(line, from)?)?));
    }
    (first == DOLLAR).then_some(Pick::Last)
}

/// The length of a bound: a digit run or the one byte `$`.
pub(crate) fn len_of(line: &[u8], from: usize) -> Option<usize> {
    let first = *line.get(from)?;
    if first.is_ascii_digit() {
        return digits(line, from).map(|run| run.len());
    }
    (first == DOLLAR).then_some(1)
}
