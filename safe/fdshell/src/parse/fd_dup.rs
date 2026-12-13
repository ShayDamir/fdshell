// mutants: -C --lib -C --test -C fddup -- -E 'test(/^parse::/) | binary(fddup)'

use crate::error::parse::ParseError;
use crate::mask::MaskBit;
use crate::redirect::RedirectDef;
use crate::redirect::fdnum;
use error_stack::Report;
use sys::ShortCStr;

use super::redirect::token_fd;

/// Parse `>&N` (dup), `>&-` (close), and `>&%var` (dup from an fd variable)
/// redirections; every other `&…` tail becomes a [`RedirectSource::DupWord`]
/// operand the open pass classifies (task #370). The io-number prefix
/// goes through `token_fd`: only **unquoted** digits select a descriptor,
/// so a quoted `'2'>&1` dups at the operator's default fd 1. The digit arm
/// reads through `fdnum::number`, the ONE predicate the classifier shares.
///
/// `None` for a word this module does not claim, and the **caller** decides it:
/// the empty word is not a word at all, and the process-substitution gate has
/// already run above. The `%` arm sits in front of the word arm, so `>&%v`
/// stays fdshell's fd lookup where bash creates the file `%v`
/// (POSIX_COMPATIBILITY "`%` is a file descriptor namespace").
pub fn parse_fd_dup_redirect(
    after_op: &ShortCStr,
    prefix: &ShortCStr,
    mask: &[MaskBit],
    dir: u8,
) -> Result<Option<RedirectDef>, Report<ParseError>> {
    let Some(export_to) = token_fd(prefix, mask, dir) else {
        return Ok(None);
    };
    let rest = after_op.get(1..).ok_or(ParseError::InvalidRedirect)?;
    if rest.eq_bytes(b"-") {
        return Ok(Some(RedirectDef::close(export_to)));
    }
    if let Some(from) = fdnum::number(&rest) {
        return Ok(Some(RedirectDef::dup(export_to, from)));
    }
    Ok(rest
        .strip_prefix(b"%")
        .map(|name| RedirectDef::dup_var(export_to, name)))
}
