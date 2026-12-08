// mutants: -C --lib -C --test -C function_keyword -- -E 'test(/^keywords::function::/) | test(/^segment::/) | binary(function_keyword)'

//! The redirect words a definition claims **behind** its closing brace (task
//! #180): the byte-level half of the rule, stated over the tokenizer's word split
//! exactly like [`super::name_len`] is, so the segment scan's span and the parse
//! layer's collectors accept the same words and cannot drift (LESSONS
//! "Byte-level definer words must be the tokenizer's tokens").
//!
//! The claim is **redirect-only**: the first word that is not one ends the
//! definition, so the plain-word tail stays the documented define-and-call idiom
//! (`f() { echo hi; } f`) and a glued `}echo hi` stays the resume-gap pin.

use crate::scan::{Quotes, ScanState};

/// The operator shapes the parse layer's collectors take — `parse_redirect`'s
/// path family (bare and attached, the `>|` clobber, the `>&1` dup), the here-doc
/// `<<`/`<<-`, the here-string `<<<` — longest first, so the first match is the
/// operator. The io-number prefix (`2>`, `3<<`) is the digit run this rule strips
/// first, so a digit-led word is an operator word only with an operator behind
/// the digits.
const OPS: &[&[u8]] = &[
    b"<<<", b"<<-", b">>|", b">>", b">|", b">&", b"<&", b"<<", b">", b"<",
];

/// The byte length of the redirect tail of `tail` — the text right behind the
/// definition's closing brace, in the quote state the block scan carries
/// ([`Quotes`]). `0` = the definition ends at its brace.
///
/// Words are the runs between the tokenizer's word-split bytes (whitespace, `;`,
/// a newline) outside quotes, walks driven by [`ScanState`] so a quote, an escape
/// pair or a `$( … )` region stays one unit. A word whose first byte is a quote
/// byte is word data (task #247's rule for the definer words), so a quoted `">"`
/// declines and the definition ends at its brace.
///
/// A word claimed as an operator also claims its operand — the next word, which
/// is what a bare operator takes (`> "$v"` is one redirection, and task #180 pins
/// that the target is expanded **at call time**).
pub(crate) fn claimed_tail_len(tail: &[u8], quotes: Quotes) -> usize {
    let mut state = quotes.scan_state();
    let mut claimed = 0;
    let mut operand = false;
    let mut i = 0;
    // The loop's own exit is the end-of-text/comment guard below: the walk can
    // stand at the end of the text after a gap, and that is the answer.
    loop {
        i = skip_gap(tail, i, &mut state);
        if i >= tail.len() || is_comment(tail, i, &state) {
            break;
        }
        let end = word_end(tail, i, &mut state);
        let word = tail.get(i..end).unwrap_or(b"");
        let op = operator(word);
        if op.is_none() && !operand {
            break;
        }
        // A bare operator (`>`, `&>`, `2>`) takes the next word as its operand;
        // every attached form is complete on its own.
        operand = op.is_some_and(|op_len| op_len >= word.len());
        claimed = end;
        i = end;
    }
    claimed
}

/// The bytes between two words — the word-split bytes of [`is_split`], walked so
/// the state is settled before the next word's shape is read.
fn skip_gap(tail: &[u8], mut i: usize, state: &mut ScanState) -> usize {
    while is_split(tail, i, state) {
        i = state.advance(tail, i);
    }
    i
}

/// The end of the word starting at `i`: the walk stops at the next word-split
/// byte reached with the state outside quotes, and consumes escapes, quotes and
/// regions whole (they are word content, so they never split the word).
fn word_end(tail: &[u8], from: usize, state: &mut ScanState) -> usize {
    let mut i = from;
    while i < tail.len() && !is_split(tail, i, state) {
        i = state.advance(tail, i);
    }
    i
}

/// The tokenizer's word-split bytes at a bare position: whitespace (the newline
/// included) and `;`. Bytes like `|`, `&`, `<`, `>` and `(` are word content —
/// the clobber `>|f`, the `&>` family and the dup `>&1` are single words — so
/// they split nothing here; the shape test [`operator`] is what declines a word
/// that merely *starts* at the pipeline `|` or the background `&`.
fn is_split(tail: &[u8], i: usize, state: &ScanState) -> bool {
    bare(state)
        && tail
            .get(i)
            .is_some_and(|&b| b.is_ascii_whitespace() || b == b';')
}

/// A `#` comment at `i`, on the tokenizer's own terms: only at a word start,
/// outside quotes and regions (the walk's comment rule, `scan::boundary`).
fn is_comment(tail: &[u8], i: usize, state: &ScanState) -> bool {
    bare(state) && tail.get(i) == Some(&b'#')
}

/// Whether the walk stands outside every quote, escape span and region, so the
/// byte there is syntax and not word data.
fn bare(state: &ScanState) -> bool {
    !state.in_quote && !state.in_single && !state.in_backtick && state.paren_depth == 0
}

/// The operator bytes at the start of a redirect word, so `len == word.len()`
/// says the word is **bare** and its operand is the next word. `None` = the word
/// is not a redirect word, and the definition ends there.
fn operator(word: &[u8]) -> Option<usize> {
    let digits = word.iter().take_while(|b| b.is_ascii_digit()).count();
    let rest = word.get(digits..)?;
    // `&>` family, minus its pidvar arms (`&>&job`, `&>|&job`) and the `&>|`
    // clobber, which the block tail's `&>` arm reports at a closer: those words
    // are not claimed here, so no collector is ever asked to judge them.
    if rest.starts_with(b"&>") && !rest.starts_with(b"&>&") && !rest.starts_with(b"&>|") {
        return Some(word.len());
    }
    let op = OPS.iter().find(|op| rest.starts_with(op))?;
    Some(digits + op.len())
}

#[cfg(test)]
mod tests;
