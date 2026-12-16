//! The `@a`/`@A` attribute rows: flags read from the stores, never from the
//! value lookup — `a` for the array store, `x` for the export attribute or the
//! inherited `environ`, `i` for the registered `RANDOM` (bash's only other
//! integer here; `SECONDS` is not a variable in fdshell, pinned divergence).
//! Flags join alphabetically; `@A` answers `name=value` (the value quoted by
//! [`super::quote`]), `declare -flags name=value` with the flags, an array's
//! element 0 as its value and no value part for an empty array. Parameter
//! names are bound and attribute-less — empty on both rows — except `RANDOM`,
//! which carries `i` and its drawn value. An unbound name is empty, and under
//! `set -u` bails naming the name; `!name` resolves its target first (an
//! unresolvable one bails the indirect report, as the family does).

// mutants: -C --lib -C --test -C transform -- -E 'test(/^substitute::/) | binary(transform)'

use alloc::vec::Vec;

use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;

use super::quote;

pub(super) fn push(
    state: &ShellState,
    name: &ShortCStr,
    assign: bool,
    out: &mut ShortCStr,
) -> Result<(), Report<ResolveError>> {
    let Some(target) = attr_target(state, name)? else {
        return Ok(());
    };
    if state.is_param_name(&target) && !state.random_claimed(&target) {
        return Ok(());
    }
    let arr = state.str_arrays.contains_key(&target);
    let int = state.random_claimed(&target);
    let exp = state.exports.contains_key(&target) || in_environ(state, &target);
    if !arr && !int && !exp && !state.strings.contains_key(&target) {
        if state.option_on(crate::options::NOUNSET) {
            bail!(ResolveError::UnboundVariable { var: target });
        }
        return Ok(());
    }
    let mut flags = Vec::new();
    if arr {
        flags.push(b'a');
    }
    if int {
        flags.push(b'i');
    }
    if exp {
        flags.push(b'x');
    }
    if !assign {
        out.push(&ShortCStr::from_vec(flags).change_context(ResolveError::Never)?);
        return Ok(());
    }
    let mut line = Vec::new();
    if !flags.is_empty() {
        line.extend_from_slice(b"declare -");
        line.extend_from_slice(&flags);
        line.push(b' ');
    }
    line.extend_from_slice(target.as_bytes().change_context(ResolveError::Never)?);
    if assign {
        let value = state.var_value(&target);
        if let Some(value) = value {
            let bytes = value.as_bytes().change_context(ResolveError::Never)?;
            line.push(b'=');
            line.extend_from_slice(&quote::quote(bytes));
        }
    }
    out.push(&ShortCStr::from_vec(line).change_context(ResolveError::Never)?);
    Ok(())
}

/// The name the attribute rows consult: `!name` resolves its target through the
/// parameter layer (an out-of-range positional target is no target — empty, as
/// bash answers), and the empty indirect name is no target (the colon family's
/// rule). A plain name is itself.
fn attr_target(
    state: &ShellState,
    name: &ShortCStr,
) -> Result<Option<ShortCStr>, Report<ResolveError>> {
    match name.strip_prefix(b"!") {
        Some(target) if !target.is_empty() => state.indirect_target(&target),
        Some(_) => Ok(None),
        None => Ok(Some(name.clone())),
    }
}

fn in_environ(state: &ShellState, name: &ShortCStr) -> bool {
    state.environ.iter().any(|(k, _)| k == name)
}
