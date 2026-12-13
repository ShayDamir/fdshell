// mutants: -C --lib -C --test -C redirect -- -E 'test(/^parse::/) | binary(redirect)'

//! Bare redirect operator tokens: `>`, `>>`, `<`, `<>`, `>|` (with an optional
//! numeric fd prefix) as standalone words. Each takes the next token as its
//! path operand — the token-level counterpart of the bare `<<`/`<<<` forms.

use crate::error::parse::ParseError;
use crate::parse::Token;
use crate::redirect::{RedirectDef, RedirectDirection};
use crate::scan::heredoc::invalid_delimiter;
use error_stack::{Report, bail};
use sys::ShortCStr;

/// The suffix of `s` from its first `>`/`<` byte.
pub(super) fn operator_suffix(s: &ShortCStr) -> Option<ShortCStr> {
    let bytes = s.as_bytes().ok()?;
    let pos = bytes.iter().position(|&b| b == b'>' || b == b'<')?;
    s.get(pos..)
}

/// Whether the token is a bare operator: its suffix from the first `>`/`<`
/// byte is exactly `>`, `>>`, `<`, `<>`, `>|`, `>&` or `<&` (an optional
/// all-digit fd prefix precedes it). `>>` and `<>` are bare even though a byte
/// follows the first operator byte, so "bare" is a suffix test, not an
/// emptiness test. The two `&` arms carry a **word** operand the open pass
/// classifies (task #370); `&>`, `&>>` and `&>&name` have different suffixes
/// and are the background family's.
pub(super) fn is_bare(s: &ShortCStr) -> bool {
    let Some(op) = operator_suffix(s) else {
        return false;
    };
    op.eq_bytes(b">")
        || op.eq_bytes(b">>")
        || op.eq_bytes(b"<")
        || op.eq_bytes(b"<>")
        || op.eq_bytes(b">|")
        || op.eq_bytes(b">&")
        || op.eq_bytes(b"<&")
}

/// The bare operator at `i`: its operand is the next token. A non-numeric
/// fd prefix is not a redirect — the token stays an argument. A quote byte
/// anywhere in the operator is the gate (`quoted_bytes`): the token is an
/// ordinary argument, as bash prints it (POSIX XCU 2.9.1).
pub(super) fn parse_bare(
    tokens: &[Token],
    i: usize,
) -> Result<Option<RedirectDef>, Report<ParseError>> {
    let Some(Token { word: t, mask, .. }) = tokens.get(i) else {
        return Ok(None);
    };
    let Some(op) = operator_suffix(t) else {
        return Ok(None);
    };
    // A bare operator's bytes run from the suffix to the token end, so the
    // suffix start is the gate's `from`.
    if super::quoted_bytes(mask, t.len() - op.len(), t.len()) {
        return Ok(None);
    }
    let prefix = t.get(..t.len() - op.len()).ok_or(ParseError::Never)?;
    let dir = if op.eq_bytes(b"<") || op.eq_bytes(b"<>") || op.eq_bytes(b"<&") {
        b'<'
    } else {
        b'>'
    };
    let Some(export_to) = super::token_fd(&prefix, mask, dir) else {
        return Ok(None);
    };
    let Some(operand) = tokens.get(i + 1) else {
        bail!(ParseError::InvalidRedirect);
    };
    let Token {
        word, mask: omask, ..
    } = operand;
    // The operand must be a plain word: the shared bare-operand guard
    // (`scan::heredoc::op::invalid_delimiter`, gate = the operand's own quote
    // mask), also used by the bare `<<` delimiter and the bare
    // `&>` / `&>>` form. The raw-span flag is `false`: only the **empty** arm
    // reads it, and the path families keep it `false` (bash parses `> ""` and
    // fails at the open, fdshell's rc 1 is the parse).
    if invalid_delimiter(word, omask, false) {
        bail!(ParseError::InvalidRedirect);
    }
    // The `&`-operator family's operand is a word the open pass classifies
    // (task #370); every other bare operator's operand is the path word.
    let source = if op.eq_bytes(b">&") || op.eq_bytes(b"<&") {
        operand.dup_word(super::has_io_number(&prefix, mask))
    } else {
        operand.full()
    };
    Ok(Some(RedirectDef::opened(export_to, direction(&op), source)))
}

/// The direction of a bare operator suffix: `>` writes, `>>` appends, `<`
/// reads, `<>` reads and writes, `>|` clobbers (bypasses `noclobber`), `>&`
/// writes and `<&` reads (the file arm's flags; a dup and a close open nothing).
fn direction(op: &ShortCStr) -> RedirectDirection {
    if op.eq_bytes(b">>") {
        RedirectDirection::Append
    } else if op.eq_bytes(b">|") {
        RedirectDirection::Clobber
    } else if op.eq_bytes(b"<") || op.eq_bytes(b"<&") {
        RedirectDirection::Read
    } else if op.eq_bytes(b">") || op.eq_bytes(b">&") {
        RedirectDirection::Write
    } else {
        RedirectDirection::Rw
    }
}
