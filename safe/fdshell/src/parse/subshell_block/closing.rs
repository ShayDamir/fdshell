// mutants: -C --lib -C --test -C subshell -- -E 'test(/^parse::subshell_block::/) | binary(subshell)'

//! The subshell's **closer scan** (task #316): the token index of the `)` that
//! closes the opener at token 0, on the shared walk — the same command-position
//! state machine every closing search reads (LESSONS: "One clause rule, three
//! scorers"), so a `case` pattern's leading `(` and its clause `)` are read
//! where the walk reads them.

use super::Token;
use crate::keywords::Place;
use crate::mask::quoted_at;
use crate::parse::semi::{List, walk_until};
use core::cell::Cell;

/// The index of the `)` that closes the opener at token 0, `None` when the
/// list never closes. The opener is any unquoted-`(`-opening word
/// ([`Token::opens_with_open_paren`]'s two signals — the glued `(cat` is one
/// of them: the tokenizer keeps `(` a word byte) written **outside a `case`
/// pattern list**; a `((`-prefixed word is the arithmetic command's, which
/// skips its own `))` pair instead. The closer is a `)` word
/// ([`Token::span_word`]'s gate — a quoted `")"` is word data) at a word
/// boundary and outside a pattern list, so the `)` of a `case` clause (`x)`),
/// of a definer (`f()`) and of an array literal (`m=(1)`) — every one glued
/// behind a word byte — is the inner construct's, not the subshell's. The
/// glued-closer spelling (`( echo a)`) is the word model's gap (task #750):
/// it stays a missing-closer report where bash closes.
pub(super) fn closing_paren(tokens: &[Token], line: &[u8]) -> Option<usize> {
    let depth = Cell::new(1usize);
    // The `))` pair a `((`-prefixed word owes, skipped as the arithmetic
    // command's own (its `(` bytes are word bytes, so the pair is not the
    // subshell's to count).
    let arith = Cell::new(0usize);
    // The walk asks the predicate twice at a glued pair's word (the payload
    // and the word's own apply); the count happens once per token.
    let last = Cell::new(usize::MAX);
    walk_until(tokens, line, None, List::Plain, 1, &|i, _, _, place| {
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
        if tok.opens_with_open_paren() {
            if is_arith_word(tok) {
                arith.set(2);
            } else if !matches!(place, Place::Pattern) {
                depth.set(depth.get() + 1);
            }
            return false;
        }
        if tok.span_word(b")") && !matches!(place, Place::Pattern) && closes_at(line, tok.start) {
            let d = depth.get().saturating_sub(1);
            depth.set(d);
            return d == 0;
        }
        false
    })
}

/// The arithmetic command's opener word: it starts with an unquoted `((` (the
/// second byte's mask bit is the second signal — `"(("1` keeps its first).
fn is_arith_word(tok: &Token) -> bool {
    tok.word.as_bytes().is_ok_and(|w| w.starts_with(b"((")) && !quoted_at(&tok.mask, 1)
}

/// The `)` token at `start` is written at a word boundary: the byte before it
/// is whitespace, `;`, `|`, `&`, `<` or `>`. `(` is deliberately **not** one —
/// the definer's `f()` pair is the definer's, and the arithmetic `))`'s tail
/// rides the pair skip above.
fn closes_at(line: &[u8], start: usize) -> bool {
    start == 0
        || line.get(start - 1).is_some_and(|b| {
            b.is_ascii_whitespace() || matches!(b, b';' | b'|' | b'&' | b'<' | b'>')
        })
}
