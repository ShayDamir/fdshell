//! The attached redirect form: the operator's target sits inside the same
//! token (`>file`, `2>&1`, `>|file`, `3<%var`).

// mutants: -C --lib -C --test -C redirect -C --test -C procsub -- -E 'test(/^parse::/) | binary(redirect) | binary(procsub)'

mod path_redirect;

use crate::error::parse::ParseError;
use crate::mask::MaskBit;
use crate::parse::Token;
use crate::parse::fd_dup::parse_fd_dup_redirect;
use crate::parse::redirect::path_word;
use crate::redirect::{RedirectDef, RedirectDirection};
use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;

/// The attached form: the operator byte is followed by its target inside the
/// same token (`>file`, `2>&1`, `>|file`, `3<%var`). A token whose first
/// `>`/`<` is its last byte is bare and is handled before this. A **quoted**
/// first operator byte ends the operator (POSIX XCU 2.9.1 reads only
/// unquoted bytes): the token is an ordinary argument, as bash prints it.
/// The `%var` fd-variable target obeys the same rule on its own `%` byte
/// (`redirect::fd_var_operand`): a quoted `%` is an ordinary file-name word
/// (task #329).
impl Token {
    pub(super) fn attached(&self) -> Result<Option<RedirectDef>, Report<ParseError>> {
        let Token { word: s, mask, .. } = self;
        let bytes = s.as_bytes().change_context(ParseError::Never)?;
        let op_pos = match bytes.iter().position(|&b| b == b'>' || b == b'<') {
            Some(p) => p,
            None => return Ok(None),
        };
        // The gate: a quoted first operator byte is word data, not an operator.
        if crate::parse::redirect::quoted_bytes(mask, op_pos, op_pos + 1) {
            return Ok(None);
        }
        let Some(dir) = bytes.get(op_pos).copied() else {
            return Ok(None);
        };
        let Some(after_op) = s.get(op_pos + 1..) else {
            return Ok(None);
        };
        let Some(prefix) = s.get(..op_pos) else {
            return Ok(None);
        };
        // The process-substitution gate: an operator byte followed by an
        // **unquoted** `(` is not an operator at all — the region is one
        // ordinary word, and the substitution pass renders its path (task #19).
        // A *quoted* `(` ends the operator the way every other quoted byte
        // does, so `>"(cat)"` still opens the file `(cat)`.
        if bytes.get(op_pos + 1) == Some(&b'(') && !crate::mask::quoted_at(mask, op_pos + 1) {
            return Ok(None);
        }
        // A `<` whose next byte is another `<` is the here-doc/here-string
        // operator, never a path redirect: the path operand of `3<<T` is not `<T`
        // (the operator's own second byte). A `<<`-shaped token the here-doc
        // machinery does not claim (its rule: `scan::heredoc::io::span_operator`)
        // is word data, like every other unsplit word.
        if dir == b'<' && after_op.starts_with(b"<") {
            return Ok(None);
        }
        // The dup arm needs the `&` unquoted too: a quoted `&` ends the operator,
        // so `2> "&" 1` falls through to the path arm and opens the file `&1`
        // (bash parity, R1's continuation clause). Read the **one** bit with
        // `mask::quoted_at`, not the 2-byte `quoted_bytes` window: the window's
        // `op_pos + 1` → `op_pos * 1` mutant only widened the range by the
        // operator byte the gate above has already proven unquoted, so it changed
        // nothing; as a single-byte read it answers "unquoted" and the dup arm
        // fires on `2> "&" 1`, which the R1-continuation rows pin.
        if after_op.starts_with(b"&") && !crate::mask::quoted_at(mask, op_pos + 1) {
            let Some(def) = parse_fd_dup_redirect(&after_op, &prefix, mask, dir)? else {
                return dup_word(self, &after_op, &prefix, mask, dir, op_pos);
            };
            return Ok(Some(def));
        }
        path_redirect::parse_path_redirect(self, op_pos, dir, &prefix)
    }
}

/// The dup arm's word, which its own three shapes did not claim: the operand
/// is a **word on the target surface** (task #370), carried with its own mask
/// and quoting for the open pass, which resolves the name once and classifies
/// it into dup / close / file (`redirect/open/dupword.rs`). Nothing is decided
/// here beyond the one fact the def cannot answer — did the operator carry an
/// io-number. An empty word is not a word at all: `cmd 2>&|f` stays word data.
fn dup_word(
    token: &Token,
    after_op: &ShortCStr,
    prefix: &ShortCStr,
    mask: &[MaskBit],
    dir: u8,
    op_pos: usize,
) -> Result<Option<RedirectDef>, Report<ParseError>> {
    let Some(word) = after_op.get(1..) else {
        return Ok(None);
    };
    if word.is_empty() {
        return Ok(None);
    }
    // The paren gate (task #687): `>&(cat)` / `<&(cat)` — an unquoted `(` glued
    // to the `&` operator is bash's syntax error, not a dup word; a quoted `(`
    // (`>&"(cat)"`) stays the word. The word starts two bytes in, at
    // `op_pos + 2` — the offset `dup_suffix` slices at, one owner (LESSONS).
    if super::paren_operand(&word, mask, op_pos + 2) {
        bail!(ParseError::InvalidRedirect);
    }
    // The io-number is already proven — `parse_fd_dup_redirect` returned `None`
    // only after `token_fd` answered `Some` — so this arm reads it twice: once
    // for the def's target, once to tag the source with it.
    let Some(export_to) = super::token_fd(prefix, mask, dir) else {
        return Ok(None);
    };
    let direction = if dir == b'<' {
        RedirectDirection::Read
    } else {
        RedirectDirection::Write
    };
    // The operator is `>`/`<` plus its `&` byte, so the word starts two bytes
    // in — the `path_offset` `operand_offset` reports for this shape.
    let source = path_word::dup_suffix(token, op_pos + 2, super::has_io_number(prefix, mask))?;
    Ok(Some(RedirectDef::dup_word(export_to, direction, source)))
}

#[cfg(test)]
mod tests;
