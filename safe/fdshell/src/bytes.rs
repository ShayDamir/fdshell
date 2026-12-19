// mutants: -C --lib -- -E 'test(/^bytes::/)'

//! Shared ASCII byte constants for the byte-level scanners.

pub(crate) mod continuation;
pub(crate) mod fold;

/// The `"` byte, shared by the quote-state scanners (see LESSONS.md on why
/// this is a constant rather than a `b'"'` literal at each use site).
pub(crate) const QUOTE: u8 = b'"';

/// The `\` byte, shared for the same tokei reason as [`QUOTE`].
pub(crate) const ESCAPE: u8 = b'\\';

/// The byte that ends a physical line: the one byte that makes a `\` a
/// **line continuation** rather than an escape of its own, so the `\`+newline
/// pair is the one bash removes before tokenizing (task #765).
pub(crate) const LINE_BREAK: u8 = b'\n';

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
