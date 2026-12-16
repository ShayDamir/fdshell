// mutants: -C --lib -C --test -C umask -- -E 'test(/^parse::detect_keyword::/) | binary(umask)'

//! The in-process control statements (task #708): `break`, `continue` and
//! `return` are simple commands, so POSIX #2.4 gives their redirections to the
//! statement — the count/status is read from the **data words** only, and a word
//! the redirect owners classify is a redirection, not an argument
//! (`parse::statement_redirect`, the #181 family).

use super::Token;
use crate::error::parse::ParseError;
use crate::parse::line::ParsedLine;
use crate::parse::statement_redirect;
use error_stack::{Report, ResultExt, ensure};
use sys::ShortCStr;

pub(crate) fn detect_control(
    tokens: &[Token],
    line: &[u8],
) -> Result<Option<ParsedLine>, Report<ParseError>> {
    let first = match tokens.first() {
        Some(Token { word: t, .. }) => t,
        None => return Ok(None),
    };

    if first.eq_bytes(b"break") {
        let (words, redirects) = statement_redirect::collect_data_words(tokens, line)?;
        ensure!(
            words.len() <= 1,
            ParseError::BreakContinueTakesAtMostOneArgument
        );
        return Ok(Some(ParsedLine::Break {
            count: loop_count(&words)?,
            redirects,
        }));
    }

    if first.eq_bytes(b"continue") {
        let (words, redirects) = statement_redirect::collect_data_words(tokens, line)?;
        ensure!(
            words.len() <= 1,
            ParseError::BreakContinueTakesAtMostOneArgument
        );
        return Ok(Some(ParsedLine::Continue {
            count: loop_count(&words)?,
            redirects,
        }));
    }

    if first.eq_bytes(b"return") {
        return detect_return(tokens, line);
    }

    Ok(None)
}

/// The optional `break`/`continue` count: 1 when absent. `u32::from_str` accepts
/// a leading `+` and leading zeros (bash's `atoi` agrees) and rejects `-1`,
/// `1.5`, `0x2` and overflow; `0` is rejected here (POSIX `break 0` means "exit
/// the shell execution environment", which this shell cannot express). The word
/// list is the statement's **data words**, so a redirect word never reaches it.
fn loop_count(words: &[ShortCStr]) -> Result<u32, Report<ParseError>> {
    match words.first() {
        None => Ok(1),
        Some(word) => {
            let n = word
                .parse::<u32>()
                .change_context(ParseError::LoopCountInvalid)?;
            ensure!(n > 0, ParseError::LoopCountInvalid);
            Ok(n)
        }
    }
}

/// `return` with an optional integer status, and the redirections written among
/// the statement's words (task #708).
pub(crate) fn detect_return(
    tokens: &[Token],
    line: &[u8],
) -> Result<Option<ParsedLine>, Report<ParseError>> {
    let (words, redirects) = statement_redirect::collect_data_words(tokens, line)?;
    ensure!(words.len() <= 1, ParseError::ReturnTakesAtMostOneArgument);
    let code = match words.first() {
        None => None,
        Some(word) => Some(parse_status(word)?),
    };
    Ok(Some(ParsedLine::Return { code, redirects }))
}

fn parse_status(t: &ShortCStr) -> Result<i32, Report<ParseError>> {
    t.parse::<i32>().change_context(ParseError::InvalidInt)
}

/// `umask`'s operand and option scan lives in its own module too: the operand has
/// two grammars, and the symbolic one is evaluated only when the statement runs.
pub(crate) mod umask;

/// `unset`'s operands live in their own module: the list is infallible, so the
/// detector returns the statement directly (`pub(crate)` for `parse::detect`).
pub(crate) mod unset;

#[cfg(test)]
mod tests;
