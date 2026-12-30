use super::Token;
use super::walk_until;
use super::word::{HeredocStructure, List};
use crate::keywords::{Closer, Keyword, keyword_kind};

/// The index of the block's closing keyword: the token at which the block's
/// pairing (seeded with `open`, the closer the block requires) first empties.
/// Tokens
/// after it are heredoc body data (a condition-position heredoc's bodies sit
/// in the block text after the closing keyword), not block structure.
///
/// `open` is the **kind** half (task #309): the walk seeds its pairing with the
/// closer this block requires, so a closer of another kind written in the body
/// is a word and the walk reaches the block's real closer (`while …; fi` never
/// ends a `while` body, `case x in done) …` never ends a `case`).
///
/// The scan carries bash's command-position rule over the token list
/// ([`crate::keywords::after`]/[`crate::keywords::scores`], task #236): a block
/// keyword written as an argument
/// (`echo done` in a `do` body) never closes the block — the `;` before a
/// real closer is what restarts the flag, and [`crate::parse::Token::separator_data`]
/// keeps a quoted
/// `";"` from being that restart (task #336): bash reads
/// `while :; do echo a ";" done` with `done` an **argument**, so the block stays
/// open and the byte-level scan's unclosed-block report is the verdict both
/// levels agree on. Braces are gated by the **same** place rule (task #189), so
/// a literal `{`/`}` argument is word data here too, and the byte-level counters
/// reach the same rule (task #193, `segment/group/depth.rs`):
/// `tests/group.rs::literal_brace_argument_in_a_block_body` pins the gated shape.
pub(crate) fn closing_keyword_index(
    tokens: &[Token],
    line: &[u8],
    structure: &HeredocStructure,
) -> Option<usize> {
    let open = opened_closer(tokens, line);
    closing_index(tokens, line, open, List::Plain, structure)
}

/// The closer the block starting at token 0 requires (task #309): the opener
/// word's own kind, read from the one recognition table. A token list that
/// opens with no block keyword (the group's `{`, whose `Opens(Brace)` this
/// reads, and the arith tail a caller seeds by hand) pairs with `}`.
fn opened_closer(tokens: &[Token], line: &[u8]) -> Closer {
    tokens
        .first()
        .and_then(|Token { word: t, end, .. }| {
            t.as_bytes()
                .ok()
                .and_then(|word| keyword_kind(word, line, *end))
        })
        .map_or(Closer::Brace, |k| match k {
            Keyword::Opens(closer) | Keyword::Closes(closer) => closer,
        })
}

/// [`closing_keyword_index`] for a block that owns a word list, with the list
/// read as bash reads it ([`List`]): the `case` clause patterns and the `for`
/// words are word data, so their closer-shaped words never close the block.
/// `open` is that block's own closer (task #309), and the walk reads from token
/// 1 — the block's own opener word.
pub(crate) fn list_closing_keyword_index(
    tokens: &[Token],
    line: &[u8],
    open: Closer,
    list: List,
    structure: &HeredocStructure,
) -> Option<usize> {
    list_closing_keyword_index_from(tokens, line, open, list, 1, structure)
}

/// [`list_closing_keyword_index`] with the walk's first token supplied: a `case`
/// whose **match word** slot (the word between `case` and `in`) must not be read
/// as an opener or a closer walks from its `in` token (task #310), the slot
/// being word data. Every other caller keeps token 1.
pub(crate) fn list_closing_keyword_index_from(
    tokens: &[Token],
    line: &[u8],
    open: Closer,
    list: List,
    start: usize,
    structure: &HeredocStructure,
) -> Option<usize> {
    closing_index_from(tokens, line, open, list, start, structure)
}

/// The walk of [`walk`], stopped where this search stops: the moment the
/// pairing seeded with `open` empties (the walk's seed depth is then 1, so the
/// predicate is `depth == 0`), reading from `start` — the block's own opener
/// word is never a candidate closer, so that is token 1 unless the caller owns
/// words behind it ([`list_closing_keyword_index_from`]).
pub(super) fn closing_index_from(
    tokens: &[Token],
    line: &[u8],
    open: Closer,
    list: List,
    start: usize,
    structure: &HeredocStructure,
) -> Option<usize> {
    // `structure` was built for `tokens` itself at every call site, so base 0.
    walk_until(
        tokens,
        line,
        Some(open),
        list,
        start,
        &|_, depth, _, _| depth == 0,
        structure,
        0,
    )
}

pub(super) fn closing_index(
    tokens: &[Token],
    line: &[u8],
    open: Closer,
    list: List,
    structure: &HeredocStructure,
) -> Option<usize> {
    closing_index_from(tokens, line, open, list, 1, structure)
}
