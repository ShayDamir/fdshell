//! The `!` negation prefix (POSIX #1.1): a run of standalone `!` words in
//! front of a statement wraps it in [`ParsedLine::Negated`], whose run arm
//! inverts the inner statement's recorded status.
//!
//! Detection is on raw bytes, before the `[[ ]]`/`(( ))` pre-tokenize arms
//! in `parse_statement` (which own their own raw-byte gates), so `! [[ … ]]`
//! and `! ((…))` reach the wrapper instead of those arms. A `!`
//! is standalone only when the next byte is ASCII whitespace, one of
//! `;&|<>`, or the end of the input: that single gate keeps `!true`,
//! `"!"`, `\!` and `![[` as word data and catches the `!;` / `! | true`
//! shapes a token gate would special-case.

use crate::error::parse::ParseError;
use crate::parse::line::ParsedLine;
use alloc::boxed::Box;
use error_stack::Report;
use sys::ScriptText;

/// `Some(Negated)` when `line` opens with a run of standalone `!` words;
/// `None` otherwise. The run is collapsed in one pass — `count % 2` is the
/// negation flag — and the remainder is parsed once through the normal
/// path, so `!` before any statement form (pipeline, keyword block,
/// `[[ ]]`/`(( ))`, `time`, assignment) is the same wrapper.
pub(super) fn detect(
    text: &ScriptText,
    line: &[u8],
) -> Result<Option<ParsedLine>, Report<ParseError>> {
    let Some((count, rest)) = bang_prefix(line) else {
        return Ok(None);
    };
    let rest_text = text
        .subslice(rest, line.len().saturating_sub(rest))
        .ok_or(ParseError::Never)?;
    // A bare `!` has no inner statement: its status is 0 (bash `!;` → 1),
    // which the run arm records and negates like any other inner status.
    let inner = if rest_is_blank(line, rest) {
        None
    } else {
        Some(Box::new(super::parse(&rest_text)?))
    };
    Ok(Some(ParsedLine::Negated {
        inner,
        inner_text: rest_text,
        negated: count % 2 == 1,
    }))
}

/// The run of standalone `!` words at the start of `line`: `(count, rest
/// offset)`, or `None` when the first word is not a standalone `!`.
fn bang_prefix(line: &[u8]) -> Option<(usize, usize)> {
    let mut i = 0;
    let mut count = 0;
    loop {
        i = skip_whitespace(line, i);
        if line.get(i) != Some(&b'!') || !standalone(line, i) {
            break;
        }
        count += 1;
        i += 1;
    }
    (count > 0).then_some((count, i))
}

/// A `!` is standalone when what follows it is whitespace, a separator
/// byte, or nothing — anything else (`!true`, `!x=1`, `!((…))`, a second
/// `!` glued on) makes it word data.
fn standalone(line: &[u8], i: usize) -> bool {
    match line.get(i + 1) {
        None => true,
        Some(b) => b.is_ascii_whitespace() || matches!(b, b';' | b'&' | b'|' | b'<' | b'>'),
    }
}

/// The first byte past the ASCII whitespace at `i`.
fn skip_whitespace(line: &[u8], mut i: usize) -> usize {
    while line.get(i).is_some_and(|b| b.is_ascii_whitespace()) {
        i += 1;
    }
    i
}

/// Whether everything from `rest` on is whitespace (a bare `!`).
fn rest_is_blank(line: &[u8], rest: usize) -> bool {
    line.get(rest..)
        .is_none_or(|tail| tail.iter().all(|b| b.is_ascii_whitespace()))
}

#[cfg(test)]
mod tests;
