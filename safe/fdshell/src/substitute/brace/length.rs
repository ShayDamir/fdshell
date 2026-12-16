// mutants: -C --lib -C --test -C set_opts -C --test -C positional -- -E 'test(/^substitute::/) | binary(set_opts) | binary(positional)'

//! The `${#…}` arm of brace expansion: length of a variable, element count of
//! an array, or length of an element — task #422, moved out of `brace.rs`.

use core::fmt::Write;
use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::ident;
use crate::mask::MaskBit;
use crate::state::ShellState;

use crate::substitute::brace::read_until_close;
use crate::substitute::mask::Counting;
use crate::substitute::{array_fields, borrow_state};

pub(crate) fn length(
    peek: &mut Counting<'_>,
    mask: &[MaskBit],
    body_start: usize,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
) -> Result<(), Report<ResolveError>> {
    peek.next();
    let state = borrow_state(cell)?;
    let (name, closed) = read_until_close(peek, mask, body_start)?;
    // `${#}` is the positional count (bash's `$#`), rc 0 under `set -u` too, so
    // this case must not reach the nounset bail (an `UnboundVariable` with an
    // empty name names nothing, STYLE §4.7). With no positionals that count is
    // `0`, which keeps task #107's pin.
    if closed && name.is_empty() {
        core::write!(out, "{}", state.positional.len()).change_context(ResolveError::Never)?;
        return Ok(());
    }
    if closed {
        // The array arm of `#`: the element count (`${#name[@]}`) and the
        // element's length (`${#name[idx]}`) — task #422.
        if let Some(len) = array_fields::len(&name, cell)? {
            core::write!(out, "{len}").change_context(ResolveError::Never)?;
            return Ok(());
        }
        // The parameter layer (task #259): a positional and the special
        // parameters answer the parameter, not the store. `None` keeps every
        // other name here — `RANDOM` included, which `var_value` below answers
        // from the parameter layer (task #659) — and the invalid names.
        if let Some(len) = state.param_length(&name, state.option_on(crate::options::NOUNSET))? {
            core::write!(out, "{len}").change_context(ResolveError::Never)?;
            return Ok(());
        }
    }
    // bash rejects a closed name that is neither a parameter nor an identifier
    // (`bad substitution`, rc 1); the store keeps answering identifiers and
    // `RANDOM` only (LESSONS: "Every name the parameter gate claims inherits the
    // store-reading arms"), so this is the rule's rejection face (task #706).
    if closed && !ident::is_valid_identifier(name.as_bytes().unwrap_or(&[])) {
        bail!(ResolveError::InvalidVariableName { var: name });
    }
    match (closed, state.var_value(&name).map(|v| v.len())) {
        (true, Some(len)) => {
            core::write!(out, "{len}").change_context(ResolveError::Never)?;
        }
        // nounset bails on `${#name}` like bash's `x: unbound variable`.
        (true, None) if state.option_on(crate::options::NOUNSET) => {
            bail!(ResolveError::UnboundVariable { var: name });
        }
        // POSIX 2.7.1: an unset parameter has length 0.
        (true, None) => out.push(c"0"),
        (false, _) => {
            out.push(c"${#");
            out.push(&name);
        }
    }
    Ok(())
}
