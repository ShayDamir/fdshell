// mutants: -C --lib -C --test -C redirect -- -E 'test(/^parse::/) | binary(redirect)'

//! The parse layer's redirect-word gates. Task #545: the `&ShortCStr`
//! predicates here stay free functions — their data is `ShortCStr` (a `sys` type,
//! STYLE §6.4) or this crate's `&[MaskBit]` slices, so no type here can own
//! them: the orphan rule will not let a `sys` type take a parse-layer argument;
//! `parse_fd` is the descriptor-number rule they feed, so it stays with them
//! rather than splitting one family across two crates (task #550 re-check).

mod attached;
mod bare;
mod clobber;
mod operand;
pub(crate) mod path_word;
pub(crate) use clobber::{clobber_word, pipe_token_span, pipeline_pipe};
pub(crate) use operand::operand_offset;

use crate::error::parse::ParseError;
use crate::mask::MaskBit;
use crate::parse::Token;
use crate::redirect::RedirectDef;
use error_stack::Report;
use sys::ShortCStr;

/// The ONE descriptor-number rule: a `N>file`, `N<file` and a `N<<word`
/// prefix all parse here, so a heredoc and a path redirect can never read the
/// same digits as two different numbers. `None` for a run that does not fit
/// `i32`; `dir` only selects the default of an unprefixed operator.
pub(crate) fn parse_fd(prefix: &ShortCStr, dir: u8) -> Option<i32> {
    if prefix.is_empty() {
        Some(match dir {
            b'<' => 0,
            _ => 1,
        })
    } else {
        prefix.parse().ok()
    }
}

/// The operator-quoting gate: POSIX XCU 2.9.1 builds a redirection out of
/// **unquoted** bytes, so a quote byte ends the operator and begins the word.
/// `mask` is the token's per-byte quote mask (one bit per *text* byte, no bit
/// for a stripped quote byte — LESSONS `pos`/`cur`); a slice past its end
/// pads to *unquoted*, the house idiom (`scan::heredoc::op::operator_word`,
/// `substitute/tilde.rs::prefix_quoted`). The operand-side twin of this rule
/// is `operator_word`, the target-side twin is `fd_var_operand`; no site
/// re-derives any of them.
pub(crate) fn quoted_bytes(mask: &[MaskBit], from: usize, to: usize) -> bool {
    mask.get(from..to)
        .unwrap_or(&[])
        .iter()
        .copied()
        .any(MaskBit::quoted)
}

/// The fd-variable **target** rule: a `%` at the operand's start names a
/// descriptor only while that byte is **unquoted** (POSIX #4.1 removes quotes
/// after tokenization, so `>"%v"` is the file `%v`, bash parity — task #329).
/// `mask` is the token's quote mask and `at` the index of the operand's first
/// byte in it — the same `path_offset` `path_word::suffix` slices at, never a
/// re-derivation (LESSONS: slice the word, its mask and its spans with the
/// same offset). A missing bit pads to *unquoted* (`quoted_bytes`, the house
/// idiom), so a short mask degrades to today's text rule.
pub(crate) fn fd_var_operand(operand: &ShortCStr, mask: &[MaskBit], at: usize) -> bool {
    operand.starts_with(b"%") && !quoted_bytes(mask, at, at + 1)
}

/// The **unquoted** `(` operand rule (task #687): bash rejects a redirect
/// operator whose operand starts with an unquoted `(` — `>>(cat)`, `&>(cat)`,
/// `> (cat)` are syntax errors — while a quoted `(` is the ordinary file word.
/// `mask` is the token's quote mask and `at` the index of the operand's first
/// byte in it — the `fd_var_operand` shape; a missing bit pads to *unquoted*,
/// the house idiom. The bare `<(`/`>(` pair never reaches an operator arm: the
/// `attached` procsub gate answers word data before them (task #19).
pub(crate) fn paren_operand(operand: &ShortCStr, mask: &[MaskBit], at: usize) -> bool {
    operand.starts_with(b"(") && !quoted_bytes(mask, at, at + 1)
}

/// The ONE digit-run test behind the io-number rule (task #461): a non-empty run
/// of ASCII digits, the quote mask not consulted. `has_io_number` and
/// `token_fd`'s quote gate both read it, so the two answers cannot drift (LESSONS:
/// a byte-level and a token-level rule must call ONE predicate).
fn digit_run(prefix: &ShortCStr) -> bool {
    prefix
        .as_bytes()
        .is_ok_and(|d| !d.is_empty() && d.iter().all(u8::is_ascii_digit))
}

/// The io-number test: `digit_run` with **no** quoted byte. POSIX XCU 2.9.1 reads
/// an io-number only from unquoted bytes, so `'2'>f` has none and `>` takes its
/// default fd 1. The dup arm's caller asks this question directly: bash decides a
/// `>&word` file word only when the operator has no io-number (task #461).
pub(crate) fn has_io_number(prefix: &ShortCStr, mask: &[MaskBit]) -> bool {
    digit_run(prefix) && !quoted_bytes(mask, 0, prefix.len())
}

/// The descriptor a redirect *token* selects: `parse_fd`'s digit rule plus
/// POSIX's quote rule — an io-number is read only from **unquoted** digits,
/// so `'2'>f` has no io-number and `>` takes its default fd 1. A non-digit
/// prefix (letters, `%`, an escaped `\2`) stays "no redirect": fdshell never
/// splits a word at an operator byte (POSIX_COMPATIBILITY "Operators are
/// recognized at word starts").
pub(crate) fn token_fd(prefix: &ShortCStr, mask: &[MaskBit], dir: u8) -> Option<i32> {
    let prefix = if digit_run(prefix) && quoted_bytes(mask, 0, prefix.len()) {
        ShortCStr::new()
    } else {
        prefix.clone()
    };
    parse_fd(&prefix, dir)
}

/// A redirect token: a bare operator (`>`, `>>`, `<`, `<>`, `>|`, with an
/// optional numeric fd prefix) takes the next token as its path operand; an
/// attached operator is parsed in place. Returns the redirect and how many
/// following tokens the operator consumes (1 for the bare form). A quote
/// byte in the digits or the operator makes the token an ordinary argument:
/// every arm below runs through the `quoted_bytes` gate, which subsumes the
/// `fq` flag (a fully quoted word has every operator byte quoted).
pub fn parse_redirect(
    tokens: &[Token],
    i: usize,
) -> Result<Option<(RedirectDef, usize)>, Report<ParseError>> {
    let Some(token) = tokens.get(i) else {
        return Ok(None);
    };
    let Token { word: t, .. } = token;
    if bare::is_bare(t) {
        return bare::parse_bare(tokens, i).map(|def| def.map(|d| (d, 1)));
    }
    Ok(token.attached()?.map(|def| (def, 0)))
}

#[cfg(test)]
mod tests;
