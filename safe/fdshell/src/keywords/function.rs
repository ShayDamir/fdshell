//! The function-definition opener rule, shared by the byte-level segment
//! scanner (`brace::scan_function_block`) and the token-level parse dispatch
//! (`parse::function_block`), so the two layers accept the same shapes.

// mutants: --include-test fdshell --include-test function_keyword

mod tail;
mod walk;

use super::{quoted_word, time_prefix_len};
pub(crate) use tail::claimed_tail_len;
use walk::{region_end, skip_word};

/// The definer name length in a definer word: non-empty, no whitespace, `{`,
/// `}`, `=` or `)`, and no `(` except as the last byte (the POSIX opener's `(`,
/// whose `)` is the next word). `None` = not a definer word.
///
/// An `=` in the word makes it an assignment, never a definer: bash reads
/// `a=() …` as an array assignment and rejects `a=b() { … }` outright
/// (task #422), so `a=` and `a=b` name no function.
///
/// A word carrying a `$( … )` region is never a definer word: the region's own
/// `(` is never the word's last byte ([`walk::word_end`] hands such a word over whole,
/// task #277).
pub(crate) fn name_len(word: &[u8]) -> Option<usize> {
    let mut first_pair: Option<usize> = None;
    let mut clean_run = true;
    let mut i = 0;
    while let Some(&b) = word.get(i) {
        if b == b'\\' && word.get(i + 1) == Some(&b'\n') {
            // The first pair of a run: the name is the clean prefix
            // before it. A run of consecutive pairs before the `(` is
            // one joined word (task #816); the first offset is the one
            // that matters, not the last pair's.
            first_pair.get_or_insert(i);
            i += 2;
            continue;
        }
        if b == b'(' {
            // A pair run immediately before the `(` is no word byte:
            // the name is the clean prefix before it. Any byte between
            // a pair and the `(` breaks the run, so reject.
            return (i > 0 && word.get(i + 1).is_none() && (first_pair.is_none() || clean_run))
                .then_some(first_pair.unwrap_or(i));
        }
        if b.is_ascii_whitespace() || matches!(b, b'{' | b'}' | b')' | b'=') {
            return None;
        }
        if first_pair.is_some() {
            clean_run = false;
        }
        i += 1;
    }
    (first_pair.is_none() && i > 0).then_some(i)
}

/// `word` opens a function block: the POSIX `name() {` form, or the bash/ksh
/// `function name [()] {` form. Returns the definer name.
///
/// `word` is the definer text as the segment scanner sees it, and its word
/// split is the tokenizer's (`)` is the separator token), so the definer words
/// here are exactly the definer tokens of the same text.
///
/// `start` is the index in `line` of `word`'s **first byte**. Every caller
/// hands over the byte its own text starts at, never the run's untrimmed start:
/// the gate walks `line` from `word`'s leading whitespace, exactly as the
/// sibling keyword scan seeds itself with `start + leading_ws + kw_len`.
///
/// The quote gate (task #247, [`quoted_word`]): a definer word written with
/// quote bytes is word data — bash rejects `'function' f() { … }`,
/// `function 'f'() { … }` and `f'oo'() { … }` (`'f'`: not a valid identifier`)
/// and fdshell must not claim the block at the byte level either, or its
/// quote-removal rewrites the definer into a shape the parse layer accepts.
/// `quoted_word` breaks its scan at the POSIX `(`, so the gate reads the name's
/// own bytes: the head minus its `(` in the POSIX form, the name word's own end
/// in the keyword form.
pub(crate) fn function_def_name<'a>(word: &'a [u8], line: &[u8], start: usize) -> Option<&'a [u8]> {
    // A `time [-p]` prefix is a statement prefix, never a word of its own:
    // `time f() { … }` is the same definition `f() { … }` is (task #861),
    // exactly as `time { …; }` is the same group. Strip the prefix run
    // once here — the one implementation every definer consumer shares —
    // and the `start` walks on `line` from the definer word behind it.
    // `strip_time_prefix` answers `None` for a glued `time()`: the prefix
    // rule needs a word boundary after `time`, so that definer keeps its
    // name (and a quoted `'time'` strips nowhere, as every other scorer's
    // quote gate does). No prefix: the word stands (on a shift overflow
    // the checked arithmetic below answers `None` on its own).
    let (word, start, _) = strip_time_prefix(word, start).unwrap_or((word, start, 0));
    let (head, second) = def_words(word);
    let head_len = head?.len();
    let head_end = start.checked_add(leading_ws(word))?.checked_add(head_len)?;
    // The walk from the head to the name word, measured on `line`.
    let name_start = head_end.checked_add(gap(line.get(head_end..)?))?;
    let posix_end = head_end.checked_sub(1)?;
    if head == Some(b"function") {
        let name_word = name(second.filter(|w| name(w).is_some())?)?;
        let name_end = name_start.checked_add(name_word.len())?;
        return (!quoted_word(line, name_end)).then_some(name_word);
    }
    head.filter(|w| w.ends_with(b"("))
        .and_then(name)
        .filter(|_| !quoted_word(line, posix_end))
}

/// The byte length of the definer words at the start of `word`: the definer
/// text the parse layer consumes (`f(` + its `)` in the POSIX form,
/// `function` + the name word in the keyword form). Leading whitespace is
/// skipped, the text after the definer words is not counted. `None` = not a
/// definer. `segment/group/prefix.rs::definer_at_run` measures the filler
/// behind the returned length, so the run rule and this definer rule are one
/// implementation (task #235).
pub(crate) fn definer_len(word: &[u8], line: &[u8], start: usize) -> Option<usize> {
    function_def_name(word, line, start)?;
    // Prefix-inclusive: `start + definer_len` must land past the definer
    // words in `line` (the seed `brace/definer_body.rs::span` walks from,
    // and the filler test `segment/group/prefix.rs::opens_definer` reads
    // behind), so the `time [-p]` prefix and the leading whitespace it
    // rides on count, and the stripped word is measured on its own.
    let (word, _, prefix) = strip_time_prefix(word, start).unwrap_or((word, start, 0));
    let (head, rest) = skip_word(word);
    if head.is_some_and(|w| w == b"function") {
        return Some(word.len() - skip_word(rest).1.len() + prefix);
    }
    // POSIX: the `)` closing the name word's `(` is part of the definer text.
    Some(word.len() - rest.len() + usize::from(rest.first() == Some(&b')')) + prefix)
}

/// The definer word with its trailing POSIX `(` stripped.
fn name(word: &[u8]) -> Option<&[u8]> {
    word.get(..name_len(word)?)
}

/// The `(` at `i` is the definer's **`( )` filler** pair: the parameter list is
/// written with `(` `)` and whitespace around it (`function f ( ) {`, `f() ( ) {`,
/// the glued `f()`/`function f ()` pair itself), so it is never a body opener and
/// its `)` is filler too. Whitespace between the two bytes is filler — the byte
/// class [`segment::group::prefix`]'s filler rule reads, at the pair's granularity
/// (task #802): the definer's body opener is the first `{` or **non-filler** `(`
/// past the definer words, and both body-span owners read this one predicate
/// (`brace/definer_body.rs`, `segment/subshell/pair.rs`).
///
/// The caller has already matched `line[i] == b'('`.
pub(crate) fn filler_paren(line: &[u8], i: usize) -> bool {
    let mut j = i + 1;
    while line.get(j).is_some_and(|b| b.is_ascii_whitespace()) {
        j += 1;
    }
    line.get(j) == Some(&b')')
}

/// The whitespace run at the start of `word`: `word`'s first byte sits at
/// `start + leading_ws(word)` in the line the caller passed — the seed term
/// [`function_def_name`] and `keyword_block`'s scan both need (LESSONS).
pub(crate) fn leading_ws(word: &[u8]) -> usize {
    word.iter().take_while(|b| b.is_ascii_whitespace()).count()
}

/// The gap between two definer words: the whitespace `skip_word` leaves at the
/// first word's end, plus the `)` it stops at (the keyword form's `name)` split).
fn gap(rest: &[u8]) -> usize {
    leading_ws(rest) + usize::from(rest.first() == Some(&b')'))
}

/// Strip a leading `time [-p]` prefix run (after the word's leading
/// whitespace): the text behind the run, its byte offset in `line`, and
/// the bytes consumed (`leading_ws + prefix_len`). `None` when `word`
/// opens no prefix — a glued `time()` or a quoted `'time'` never strips,
/// by [`time_prefix_len`]'s word-boundary rule — or when the shift
/// overflows.
fn strip_time_prefix(word: &[u8], start: usize) -> Option<(&[u8], usize, usize)> {
    let ws = leading_ws(word);
    let after_ws = word.get(ws..)?;
    let prefix_len = time_prefix_len(after_ws)?;
    let stripped = after_ws.get(prefix_len..)?;
    let shifted = start.checked_add(ws)?.checked_add(prefix_len)?;
    Some((stripped, shifted, ws + prefix_len))
}

/// The first two definer words of `word`, split at whitespace and `)`.
fn def_words(word: &[u8]) -> (Option<&[u8]>, Option<&[u8]>) {
    let (first, rest) = skip_word(word);
    (first, skip_word(rest).0)
}

/// Whether `word` carries a **closed** `$( … )` region. Such a word is never a
/// definer name ([`name_len`]), and the parse dispatch reports the ones that land
/// in the production's name slot (task #368, [`walk::region_end`]'s question).
pub(crate) fn carries_region(word: &[u8]) -> bool {
    region_end(word).is_some()
}

#[cfg(test)]
mod tests;
