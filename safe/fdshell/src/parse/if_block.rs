// mutants: --test-lib

mod condition;
mod types;

pub(crate) use types::{ElifArm, IfBlock};

use super::Token;
use super::part_text::part_text;
use super::semi::HeredocStructure;
use super::semi::List;
use super::semi::Term;
use super::semi::block_body;
use super::semi::body_end;
use super::semi::ensure_before_closer;
use super::semi::find_preceded_by;
use super::semi::up_to_closing;
use crate::error::parse::ParseError;
use crate::keywords::Closer;
use alloc::vec::Vec;
use condition::condition;
use error_stack::{Report, ResultExt, ensure};
use sys::ScriptText;

pub(crate) fn tokens_to_if(
    tokens: &[Token],
    text: &ScriptText,
) -> Result<IfBlock, Report<ParseError>> {
    ensure!(
        tokens
            .first()
            .is_some_and(|Token { word: t, .. }| t.eq_bytes(b"if")),
        ParseError::MalformedIfBlock
    );

    // A condition-position heredoc's bodies sit in the block text after the
    // closing `fi`: the tokens after it are body data, not block structure.
    let line = text.as_bytes().change_context(ParseError::Never)?;
    // One structure for the whole block (task #837): every walk and
    // `part_text` below reuses it; `closed` is a prefix, so its indices
    // are the structure's indices.
    let structure = HeredocStructure::for_tokens(line, tokens);
    let closed = up_to_closing(
        tokens,
        line,
        Closer::Fi,
        List::Plain,
        ParseError::MissingFi,
        &structure,
    )?;
    // The closing `fi` is the truncated slice's last token.
    let fi_idx = closed.len() - 1;
    let redirects =
        crate::parse::block_tail::redirects(b"fi", tokens.get(fi_idx..).unwrap_or(&[]), text)?;

    // The seed pair of the shared clause walk (tasks #556/#558): the closer of
    // the block this builder is inside, and its word-list rule. A clause keyword
    // written inside a nested block belongs to that block, so all four searches
    // below answer only the keyword at the builder's own level.
    let seed = Some(Closer::Fi);
    let list = List::Plain;
    let s = &structure;
    // Every clause search below is the same walk with different needles.
    let find = |start: usize, needle: &[u8]| {
        find_preceded_by(closed, start, needle, line, Term::SemiAmp, seed, list, s)
    };

    // An `if`/`elif` condition is a compound list: `then` may sit behind the
    // plain `&` as behind a `;` (task #354), and that `&` is the condition's
    // background-job flag, computed by `condition::condition` (task #356).
    let first_then = find(1, b"then").ok_or(ParseError::MissingThen)?;

    let cond = condition(closed, text, first_then, line, &structure)?;

    // POSIX #2.9: the closing `fi` stands behind a command-list terminator, or
    // behind the closer of a compound command that is the body's last statement
    // (`if true; then { echo a; } fi`, task #301). It is checked **after** the
    // condition, so `if ; then; fi` keeps `missing condition`, and **before**
    // the bodies, so a closer glued straight behind `then`/`elif`/`else`
    // (`if true; then fi`) reports the missing `;`, not an empty body.
    ensure_before_closer(closed, line, fi_idx, ParseError::ExpectedSemicolonBeforeFi)?;

    let mut elif_pairs: Vec<(usize, usize)> = Vec::new();
    let mut pos = first_then;
    while let Some(elif_idx) = find(pos, b"elif") {
        let then_idx = find(elif_idx, b"then").ok_or(ParseError::MissingThenAfterElif)?;
        elif_pairs.push((elif_idx, then_idx));
        pos = then_idx;
    }
    let else_idx = find(pos, b"else");

    let first_end = match elif_pairs.first() {
        Some(&(ei, _)) => ei,
        None => else_idx.unwrap_or(fi_idx),
    };
    // The token before the closer is POSIX's `;` and drops out of the body, a
    // plain `&` stays (it backgrounds the body's last statement, task #354),
    // so does a `;` glued right behind that `&` (the body's own scan rejects
    // the split, task #355), and so does any other word the closer is glued to.
    let raw = closed
        .get(first_then + 1..body_end(closed, line, first_end))
        .unwrap_or(&[]);
    let trimmed = block_body(raw, line, ParseError::EmptyThenBody, s, first_then + 1)?;
    let then_body = part_text(text, trimmed, s)?;

    let elifs = super::elif::parse_elifs(closed, &elif_pairs, else_idx, fi_idx, text, &structure)?;
    let else_body = else_idx
        .map(|ei| super::elif::parse_else_body(closed, ei, fi_idx, text, &structure))
        .transpose()?;
    Ok(IfBlock {
        condition: cond.span,
        then_body,
        elifs,
        else_body,
        cond_bodies: cond.bodies,
        cond_background: cond.background,
        redirects,
    })
}
