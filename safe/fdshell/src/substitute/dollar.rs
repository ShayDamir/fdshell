// mutants: --include-test fdshell --include-test colon --include-test unset_expand --include-test positional --include-test arith --include-test quotes

pub(crate) mod at_star;
mod name;

use core::fmt::Write;
use error_stack::{Report, ResultExt};

use crate::error::resolve::ResolveError;
use crate::mask::MaskBit;
use crate::state::ShellState;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use super::Join;
use super::origin::Origin;

/// The `$` arm's quote-region context: the output mask, the word index of the
/// byte after `$` (the `${…}` arm reads the mask under its own content
/// bytes), the cap of the trigger byte's quote region, spent by
/// [`region_ends_at_dollar`] before any arm runs, and the word's zero-byte quote
/// spans (task #321), which an operator word of a `${…}` arm needs (task #561).
pub(crate) struct Region<'a> {
    pub mask: &'a [MaskBit],
    pub start: usize,
    pub limit: usize,
    pub spans: &'a [usize],
}

/// The region cap **every** arm of the `$` arm obeys, special parameters
/// included: when the trigger byte's quote region ends at the `$`, no reference
/// can start there, so the arm consumes nothing and the `$` is a literal byte
/// (`"$"v` is `$v`, `"$"?` is `$?` — bash prints both literally). `true` means
/// the literal byte is written and the arm is done.
fn region_ends_at_dollar(limit: usize, out: &mut ShortCStr) -> bool {
    if limit == 0 {
        out.push(c"$");
        return true;
    }
    false
}

pub(crate) fn dollar_subst(
    peek: &mut super::mask::Counting<'_>,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
    region: Region<'_>,
    quoted: bool,
    join: Join,
    origin: &mut Origin,
) -> Result<(), Report<ResolveError>> {
    let Region {
        mask,
        start,
        limit,
        spans,
    } = region;
    if region_ends_at_dollar(limit, out) {
        return Ok(());
    }
    match peek.peek().copied() {
        Some(b'$') => {
            peek.next();
            let state = super::borrow_state(cell)?;
            core::write!(out, "{}", state.shell_pid).change_context(ResolveError::Never)?;
        }
        Some(b'!') => {
            peek.next();
            let state = super::borrow_state(cell)?;
            // The parameter `$!` through `bang_value` (task #742, as `${!}`):
            // the pid with a job, empty with none, and the
            // `!: unbound variable` bail under `set -u` with no job (bash
            // reports `$!:` for the bare spelling — the same accepted
            // report divergence as `$10`'s `1:`, not a new error variant).
            if let Some(pid) = state.bang_value(state.option_on(crate::options::NOUNSET))? {
                out.push(&pid);
            }
        }
        Some(b'{') => {
            super::brace::handle_brace(peek, mask, start, cell, out, quoted, join, origin, spans)?
        }
        Some(b'#') => {
            peek.next();
            let state = super::borrow_state(cell)?;
            core::write!(out, "{}", state.positional.len()).change_context(ResolveError::Never)?;
        }
        // `$@`/`$*` inside a larger word: the arm lives in `dollar/at_star.rs`.
        Some(b'@') | Some(b'*') => at_star::expand(peek, cell, out, quoted, join, origin)?,
        // The two name-shaped arms — `$<digit>` (one digit, task #762) and
        // `$<name>` — live in `dollar/name.rs`; the region cap at the top of
        // this function has already let them through, so `variable`'s `limit`
        // is at least one byte and the digit arm needs no cap of its own.
        Some(c @ b'0'..=b'9') => name::positional(c, peek, cell, out)?,
        Some(c) if c.is_ascii_alphanumeric() || c == b'_' => {
            name::variable(peek, cell, out, limit)?
        }
        Some(b'?') => {
            peek.next();
            let state = super::borrow_state(cell)?;
            let code = state.last_status.exit_code();
            core::write!(out, "{code}").change_context(ResolveError::Never)?;
        }
        Some(b'-') => {
            // `$-`: the active shell options' short flags (bash compat).
            peek.next();
            let state = super::borrow_state(cell)?;
            out.push_checked(&crate::options::flags(state.options))
                .change_context(ResolveError::NulByte)?;
        }
        _ => out.push(c"$"),
    }
    Ok(())
}
