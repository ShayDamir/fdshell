//! The builder half of a function definition: the definer has already been
//! recognised by [`super`] (`is_function_def`), and this half walks the body the
//! definer's opener introduces and hands back the [`FunctionDef`] the dispatch
//! stores. The recognition half stays there; the shared walk/gate owners the
//! builder calls are the same ones every other block arm uses.

// mutants: --include-test fdshell --include-test function_keyword

use super::body_opener::{Opener, opener};
use super::{FunctionDef, definer};
use crate::error::parse::ParseError;
use crate::keywords::name_len;
use crate::parse::Token;
use crate::parse::block_tail;
use crate::parse::part_text::part_text;
use crate::parse::semi::{HeredocStructure, block_body};
use crate::parse::subshell_block::closing_paren;
use error_stack::{Report, ResultExt};
use sys::{ScriptText, ShortCStr};

mod brace;

pub(crate) fn tokens_to_function(
    tokens: &[Token],
    text: &ScriptText,
) -> Result<FunctionDef, Report<ParseError>> {
    let line = text.as_bytes().change_context(ParseError::Never)?;
    let name = function_name(tokens)?;
    // `is_function_def` guarantees a body opener token exists, so the search and
    // both arms' closer walks cannot fail on a well-formed definition.
    let (kind, open) = opener(tokens, line).ok_or(ParseError::Never)?;
    let (close, body) = match kind {
        Opener::Brace => brace::brace_arm(tokens, line, text, open)?,
        Opener::Paren => paren_arm(tokens, line, text, open)?,
    };
    // The definition's **tail**: the redirections written behind the body's closer
    // belong to the definition (POSIX #2.4), so they are parsed here, at the
    // closer, by the block tail's one owner — the same call the keyword-block arms
    // make, with the opener's own closer byte. The definer's claim is
    // redirect-only (`keywords/function/tail.rs`), so the tail holds nothing the
    // walks' arms do not take.
    let at_closer = tokens.get(close..).ok_or(ParseError::Never)?;
    let redirects = block_tail::redirects(kind.closer(), at_closer, text)?;
    Ok(FunctionDef {
        name,
        body,
        redirects,
    })
}

/// The `( … )` body arm (task #802): bash accepts a compound command as the
/// definer body, and the subshell is the shape it means here — the closer is the
/// subshell family's depth walk seeded at **this** opener
/// (`subshell_block::closing_paren`), the body's emptiness is the definer family's
/// [`ParseError::FunctionEmptyBody`], and — unlike the brace arm — the closer needs
/// **no** terminator in front of it, because `( echo a )` is bash's own spelling.
///
/// The stored body **keeps its parens** (`part_text` over `open..=close`), and that
/// is the fork semantics, not a drift: bash-measured, `f() ( cd /tmp; pwd ); f; pwd`
/// prints the caller's directory, so the body runs in a **forked child** and every
/// call must re-run the whole compound through the subshell arm. The brace arm
/// stores the text *between* the braces and runs in the current shell. A future
/// reader must not "normalize" the two together.
fn paren_arm(
    tokens: &[Token],
    line: &[u8],
    text: &ScriptText,
    open: usize,
) -> Result<(usize, ScriptText), Report<ParseError>> {
    let close = closing_paren(tokens, line, open).ok_or(ParseError::Never)?;
    // One structure for the body validation and `part_text` (task #837);
    // `closing_paren` builds its own for its single walk.
    let structure = HeredocStructure::for_tokens(line, tokens);
    let body_tokens = tokens.get(open + 1..close).ok_or(ParseError::Never)?;
    block_body(
        body_tokens,
        line,
        ParseError::FunctionEmptyBody,
        &structure,
        open + 1,
    )?;
    let body = tokens.get(open..=close).ok_or(ParseError::Never)?;
    Ok((close, part_text(text, body, &structure)?))
}

/// The definer word with its trailing POSIX `(` stripped.
fn function_name(tokens: &[Token]) -> Result<ShortCStr, Report<ParseError>> {
    let word = definer(tokens).ok_or(ParseError::FunctionEmptyName)?;
    let bytes = word.as_bytes().ok().ok_or(ParseError::FunctionEmptyName)?;
    let len = name_len(bytes).ok_or(ParseError::FunctionEmptyName)?;
    Ok(word.get(..len).ok_or(ParseError::FunctionEmptyName)?)
}
