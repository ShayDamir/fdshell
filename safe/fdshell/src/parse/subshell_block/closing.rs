// mutants: --include-test fdshell --include-test subshell

//! The subshell's **closer scan** (task #316): the token index of the `)` that
//! closes the opener seeded at `open`, on the shared walk — the same
//! command-position state machine every closing search reads (LESSONS: "One clause
//! rule, three scorers"), so a `case` pattern's leading `(` and its clause `)` are
//! read where the walk reads them. The seed is token 0 for the subshell command
//! itself and a definer's body opener for the definer's `( … )` body (task #802) —
//! one walk, two seeds.

use super::Token;
use crate::keywords::Place;
use crate::mask::quoted_at;
use crate::parse::semi::{HeredocStructure, List, walk_until};
use core::cell::Cell;

/// The index of the `)` that closes the opener at token `open`, `None` when the
/// list never closes. The opener is any unquoted-`(`-opening word
/// ([`Token::opens_with_open_paren`]'s two signals) **or** the array arm's
/// `name=(` word ([`Token::open_word`], the same predicate the array arm
/// reads), written **outside a `case` pattern list** and **outside an open
/// keyword block** (task #751: a `(` behind `do`/`then`/`in` is the body's own
/// subshell — its `)` is gated at the block depth below, so counting the opener
/// would inflate the depth the seed's closer has to pay back); a `((`-prefixed
/// word is the arithmetic command's, which skips its own `))` pair instead.
/// The closer is a `)` word ([`Token::span_word`]'s gate — a quoted `")"` is
/// word data) at the walk's **block depth 0** and outside a pattern list, so
/// the `)` of a `case` clause (`x)`), of a definer (`f()`) and of an array
/// literal (`m=(1)`) — every one the inner construct owns — is not the
/// subshell's. A glued closer closes: `( echo a)` is bash's spelling and the
/// report is the subshell's (task #750).
pub(crate) fn closing_paren(tokens: &[Token], line: &[u8], open: usize) -> Option<usize> {
    // One walk, so the structure is built locally for `tokens` (task #837).
    let structure = HeredocStructure::for_tokens(line, tokens);
    let depth = Cell::new(1usize);
    // The `))` pair a `((`-prefixed word owes, skipped as the arithmetic
    // command's own (its `(` bytes are word bytes, so the pair is not the
    // subshell's to count).
    let arith = Cell::new(0usize);
    // The walk asks the predicate twice at a glued pair's word (the payload
    // and the word's own apply); the count happens once per token.
    let last = Cell::new(usize::MAX);
    walk_until(
        tokens,
        line,
        None,
        List::Plain,
        open + 1,
        &|i, open_depth, _, place| {
            if last.get() == i {
                return false;
            }
            last.set(i);
            let Some(tok) = tokens.get(i) else {
                return false;
            };
            if arith.get() > 0 {
                arith.set(arith.get().saturating_sub(usize::from(tok.span_word(b")"))));
                return false;
            }
            if tok.opens_with_open_paren() || tok.open_word().is_some() {
                if is_arith_word(tok) {
                    arith.set(2);
                } else if open_depth == 0 && !matches!(place, Place::Pattern) {
                    // The opener is counted only where its `)` can be paid
                    // back: the closer row gates on the block depth, so an
                    // opener written inside an open keyword block (a subshell
                    // in a `do`/`then` body, a `case` arm's) would inflate the
                    // depth the seed's closer has to pay back — its own `)` is
                    // the block's gate's word data (task #751; LESSONS: "One
                    // clause rule, three scorers").
                    depth.set(depth.get() + 1);
                }
                return false;
            }
            if tok.span_word(b")")
                && open_depth == 0
                && !matches!(place, Place::Pattern)
                && closes_at(line, tok.start)
            {
                let d = depth.get().saturating_sub(1);
                depth.set(d);
                return d == 0;
            }
            false
        },
        &structure,
        0,
    )
}

/// The arithmetic command's opener word: it starts with an unquoted `((` (the
/// second byte's mask bit is the second signal — `"(("1` keeps its first).
fn is_arith_word(tok: &Token) -> bool {
    tok.word.as_bytes().is_ok_and(|w| w.starts_with(b"((")) && !quoted_at(&tok.mask, 1)
}

/// The `)` token at `start` is **not** the definer's pair: the byte before it
/// is the name word's `(` and the byte before that `(` is a word byte, so
/// `f()` is the definer's. Every other `)` closes — the byte-level boundary
/// rule this replaces refused the glued closer (`( echo a)`), which task #750
/// made the subshell's own; the arithmetic `))`'s tail rides the pair skip
/// above.
fn closes_at(line: &[u8], start: usize) -> bool {
    let open = start.checked_sub(1).and_then(|p| line.get(p));
    let name = start.checked_sub(2).and_then(|p| line.get(p));
    !(open == Some(&b'(') && name.is_some_and(|b| !b.is_ascii_whitespace()))
}
