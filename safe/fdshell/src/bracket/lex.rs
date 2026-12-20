// mutants: -C --lib -- -E 'test(/^bracket::/) | test(/^tests::bracket::/)'

//! The body lexer: one item per token of the body, classified as an operator
//! word or an operand word.
//!
//! The statement tokenizer already produces exactly the words the body needs —
//! quotes, escapes, `$( )`, `${ }`, backticks, the per-byte quote mask and the
//! zero-byte spans — so the body is tokenized with it; what the tokenizer does
//! *not* know is that a `[[ … ]]` body holds no statement separators, so `;`
//! and `|` arrive here as words and the grammar refuses them (bash's syntax
//! error). An operator word is recognized by its **raw span**, the one gate
//! that keeps a quoted `";"`/`"=="` word data (LESSONS: "A separator-shaped
//! word needs the span gate").
//!
//! The body is tokenized in **conditional mode** (`tokenize_conditional`), so a
//! `=~` right-hand side arrives as one word with its metacharacters intact —
//! `|`, `{`, `}` and a matched `( … )` pair included (task #756).

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::parse::Token;
use crate::parse::token::tokenize_conditional;

/// The operator words of the `[[ … ]]` grammar. The `test` primaries (`-e`,
/// `-eq`, `-fdsize±N`, …) are **not** here: they are ordinary words the parser
/// reads through the shared registry, so one table owns every one of them.
const OPS: &[&[u8]] = &[
    b"&&", b"||", b"!", b"(", b")", b"==", b"!=", b"=~", b"=", b"<", b">",
];

/// One item of a `[[ … ]]` body: an operator word, or an operand word.
pub(crate) enum Item {
    /// An operator word, spelled exactly as written (`==`, `&&`, `(`, …).
    Op(&'static [u8]),
    /// An operand word: its text, per-byte quote mask and zero-byte spans.
    Word(Token),
}

/// Split a `[[ … ]]` body into its items.
pub(crate) fn lex(body: &[u8]) -> Result<Vec<Item>, Report<CmdError>> {
    let tokens = tokenize_conditional(body).change_context(CmdError::Parse)?;
    let mut items: Vec<Item> = Vec::new();
    let mut i = 0;
    while let Some(token) = tokens.get(i) {
        // `||` reaches the tokenizer as **two** `|` separator tokens — `|` is a
        // separator byte there — so the pair is rejoined here, the one operator
        // the statement tokenizer cannot hand over whole.
        if is_pipe(token) && tokens.get(i + 1).is_some_and(is_pipe) {
            items.push(Item::Op(b"||"));
            i += 2;
            continue;
        }
        items.push(item(token));
        i += 1;
    }
    Ok(items)
}

/// A `|` separator token: the tokenizer's own, so its raw span is exactly that
/// byte and ungated (a quoted or escaped `|` is a word).
fn is_pipe(token: &Token) -> bool {
    token.span_word(b"|")
}

/// One token: the operator word it spells, or the token itself as an operand.
fn item(token: &Token) -> Item {
    op(token).map_or_else(|| Item::Word(token.clone()), Item::Op)
}

/// The operator word `token` spells, by its raw span — a quoted or escaped
/// spelling is a word, never an operator.
fn op(token: &Token) -> Option<&'static [u8]> {
    OPS.iter().copied().find(|op| token.span_word(op))
}
