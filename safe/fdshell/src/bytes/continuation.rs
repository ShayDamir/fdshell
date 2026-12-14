// mutants: -C --lib -- -E 'test(/^bytes::/)'

//! The `\<newline>` pair bash removes **before tokenizing**, read at the edges of
//! a keyword word (task #573). Such a pair can never be word bytes, so the
//! recognition surfaces fold it away before they match a row — see LESSONS:
//! "A `\`+newline pair is joined before tokenization".

/// The pair itself.
const CONTINUATION: &[u8] = b"\\\n";

/// The pair's `\` alone — all that is left of it when the newline that closes the
/// pair is not part of the word (see [`continuation_free`]'s `after`).
const CONTINUATION_HEAD: &[u8] = b"\\";

/// The byte that ends a physical line: the one byte that makes a `\` a
/// continuation rather than an escape of its own.
const LINE_BREAK: u8 = b'\n';

/// The word as bash reads it at a **keyword** boundary: every `\<newline>` pair at
/// its edges removed, because bash removed every pair before tokenizing. `after`
/// is the byte that follows the word, which the two readers of the rule each hold:
///
/// - the **scan** reader's word is a trimmed run, so a trailing pair's newline has
///   been eaten by the trim and the word ends in the pair's `\` alone — `after ==
///   Some(LINE_BREAK)` says the line break is right there, and that `\` goes too
///   (`done\` + line break is `done`, while `done\` at end of input is not: bash
///   reports a syntax error there);
/// - the **token** reader's word carries the pair verbatim, so the pair strips are
///   all it needs; a `\` at the end of the **span** it holds is the pair's head,
///   with the line break just outside ([`continuation_free_span`]).
///
/// Idempotent and invisible to a clean word: every row without a pair is untouched.
pub(crate) fn continuation_free(word: &[u8], after: Option<u8>) -> &[u8] {
    let mut word = word;
    while let Some(rest) = word.strip_prefix(CONTINUATION) {
        word = rest;
    }
    while let Some(rest) = word.strip_suffix(CONTINUATION) {
        word = rest;
    }
    if after == Some(LINE_BREAK) {
        word = word.strip_suffix(CONTINUATION_HEAD).unwrap_or(word);
    }
    word
}

/// The **token** reader's fold: a word whose text ends in `\` holds the pair's
/// head, the line break that closes the pair sitting outside the span the reader
/// was handed. Where the script has no such break — a `\` at end of input — the
/// scan, which reads the whole script, has refused the block already, so no
/// builder reaches this.
pub(crate) fn continuation_free_span(word: &[u8]) -> &[u8] {
    continuation_free(word, Some(LINE_BREAK))
}

#[cfg(test)]
mod tests;
