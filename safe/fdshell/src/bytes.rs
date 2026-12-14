// mutants: -C --lib -- -E 'test(/^bytes::/)'

//! Shared ASCII byte constants for the byte-level scanners.

pub(crate) mod fold;

/// The `"` byte, shared by the quote-state scanners (see LESSONS.md on why
/// this is a constant rather than a `b'"'` literal at each use site).
pub(crate) const QUOTE: u8 = b'"';

/// The `\` byte, shared for the same tokei reason as [`QUOTE`].
pub(crate) const ESCAPE: u8 = b'\\';

/// The one escape-pair rule of every byte scanner: the pair `\X` is consumed
/// together — the backslash shields `X` from every byte-level rule — outside a
/// `'…'` span, and **inside** a `$'…'` span (bash decodes its escapes there).
/// A plain span has no escape pair (POSIX §2.2.3: a backslash in it is literal),
/// so it answers `false` and only its closing `'` ends it. One rule, four
/// mirrors: `scan::advance`, `paren_scan::nest`, `region_scan::{brace,
/// backtick}` (LESSONS: a quoted region is a unit for *every* byte scanner, not
/// just the tokenizer).
pub(crate) fn escape_applies(in_single: bool, ansi: bool, b: u8) -> bool {
    (!in_single || ansi) && b == ESCAPE
}

/// The `\<newline>` pair bash removes **before tokenizing**, so it is never a
/// word's text (LESSONS: "A `\`+newline pair is joined before tokenization",
/// tasks #570/#573). [`crate::keywords::keyword_kind`] reads a keyword word
/// without its **edge** pairs, so a pair glued to a block's closing keyword
/// (`\<newline>done`, `done\<newline>`, both) is the plain spelling; a
/// **mid-word** pair (`d\<newline>one`) stays word text and is task #765's.
const CONTINUATION: &[u8] = b"\\\n";

/// The pair's `\` alone — all that is left of it when the newline that closes
/// the pair is not part of the word (see [`continuation_free`]'s `after`).
const CONTINUATION_HEAD: &[u8] = b"\\";

/// The byte that ends a physical line: the one byte that makes a `\` a
/// continuation rather than an escape of its own.
const LINE_BREAK: u8 = b'\n';

/// The word as bash reads it at a **keyword** boundary: every `\<newline>` pair at
/// its edges removed (task #573), because bash removed every pair before
/// tokenizing. `after` is the byte that follows the word, which the two readers of
/// the rule each hold:
///
/// - the **scan** reader's word is a trimmed run, so a trailing pair's newline has
///   been eaten by the trim and the word ends in the pair's `\` alone — `after ==
///   Some(LINE_BREAK)` says the line break is right there, and that `\` goes too
///   (`done\` + line break is `done`, while `done\` at end of input is not: bash
///   reports a syntax error there);
/// - the **token** reader's word carries the pair verbatim, so the pair strips are
///   all it needs; a `\` at the end of the **span** it holds is the pair's head,
///   with the line break just outside the span ([`continuation_free_span`]).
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

/// The `'` byte, shared by the single-quote-state scanners. A named constant
/// for the same tokei reason as [`QUOTE`].
pub(crate) const SQUOTE: u8 = b'\'';

/// The byte that ends a bash word: whitespace and the metacharacters `;`,
/// `|`, `&`, `<`, `>`, `(`, `)` — the one definition of the reserved-word
/// boundary (task #396). A **keyword word** ends at it at both
/// granularities: the byte level through [`crate::keywords::quoted::quoted_word`]
/// (the scan-back stops at it) and the recognition boundary
/// ([`crate::keywords::kind::boundary`], measured by
/// [`crate::segment::block::length::opener_len`]); the tokenizer ends a word
/// at it when the bytes so far are exactly a reserved word
/// ([`crate::keywords::reserved`], `parse::token::step::keyword`). A
/// non-keyword word keeps fdshell's current segmentation — bash's general
/// break is the open work of tasks #316/#470/#422/#499.
pub(crate) fn word_break(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, b';' | b'|' | b'&' | b'<' | b'>' | b'(' | b')')
}

#[cfg(test)]
mod tests;
