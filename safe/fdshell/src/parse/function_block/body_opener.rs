// mutants: -C --lib -C --test -C function_keyword -- -E 'test(/^parse::function_block::/) | binary(function_keyword)'

//! The definer's **body opener** search at token granularity (task #802): the
//! opener is the first unquoted `{` token or non-filler `(` token past the
//! definer pair, and one owner answers it for **every** reader — the builder's
//! dispatch ([`super::build_def`]), the prefix gate's window
//! ([`super::definer_prefix`]) and the name slot's production test
//! ([`super::definer_region`]) — so the three cannot drift (LESSONS: "One clause
//! rule, three scorers").
//!
//! The search mirrors `brace/definer_body.rs` at token granularity: from token 2
//! (the definer pair is tokens 0-1 in both spellings), a `( )` filler token pair
//! is skipped and every other word is walked over (the task #247 leniency), so
//! `function f ( ) {` and `f() echo { a; }` keep their readings. A quoted `{`/`(`
//! is word data through [`keyword_word`]'s own gate, and a `((`-prefixed
//! arithmetic word never matches (the tokenizer emits no bare `(` token for it,
//! task #750).

use super::Token;
use crate::parse::word_quoted::keyword_word;

/// The definer's body opener: the brace pair or the paren pair.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Opener {
    Brace,
    Paren,
}

impl Opener {
    /// The closer byte the definition's **tail** is read at: the block tail's one
    /// owner takes it, so `}` for a brace body and `)` for a paren body ride the
    /// same walk (`parse/block_tail.rs`).
    pub(super) fn closer(self) -> &'static [u8] {
        match self {
            Opener::Brace => b"}",
            Opener::Paren => b")",
        }
    }
}

/// The index and kind of the definer's body opener, `None` when the statement
/// holds none.
pub(super) fn opener(tokens: &[Token], line: &[u8]) -> Option<(Opener, usize)> {
    let mut i = 2;
    while let Some(tok) = tokens.get(i) {
        if keyword_word(tok, line, b"{") {
            return Some((Opener::Brace, i));
        }
        if keyword_word(tok, line, b"(")
            // A `(` whose next token is the `)` of a `( )` pair is the definer's
            // parameter-list filler, not a body opener (`function f ( ) {`,
            // `f() ( ) ( echo x )`) — the token twin of `keywords::filler_paren`.
            && !tokens.get(i + 1).is_some_and(|next| next.span_word(b")"))
        {
            return Some((Opener::Paren, i));
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests;
