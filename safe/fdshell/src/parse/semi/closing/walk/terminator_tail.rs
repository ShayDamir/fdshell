//! The clause-terminator tail test of [`super::walk_until`]: whether the
//! token at `i` is the tail of a glued `case` clause terminator (`;;`,
//! `;&`, `;;&`), re-seeding the pattern word behind it as a word list
//! (task #859).

use super::super::Token;

/// Whether token `i` is the **tail** of a glued clause terminator: a `;`
/// glued behind a `;` (the `;;` pair), or a word opening with an **unquoted**
/// `&` glued behind a `;` (the `;&`/`;;&` spellings — the tokenizer glues
/// the `&` to the pattern word behind it, so `&if)` is one token, and the
/// `;;&` pair's `&` tails a `;;` pair too). A spaced `; ;`/`; &` ends no
/// clause, so gluedness ([`Token::glued`]) is the test, exactly as
/// [`crate::parse::case_clause::terminator::kind_at`] reads it; a quoted
/// `"&if"` keeps its `&` word text and ends nothing (task #336).
pub(crate) fn terminator_tail(tokens: &[Token], i: usize, mask: &[crate::mask::MaskBit]) -> bool {
    let Some(tok) = tokens.get(i) else {
        return false;
    };
    let tail = tok.span_word(b";")
        || (tok.word.as_bytes().is_ok_and(|w| w.first() == Some(&b'&'))
            && !crate::mask::quoted_at(mask, 0));
    if !tail {
        return false;
    }
    let Some(prev_idx) = i.checked_sub(1) else {
        return false;
    };
    tokens
        .get(prev_idx)
        .is_some_and(|prev| prev.span_word(b";") && prev.glued(tok))
}
