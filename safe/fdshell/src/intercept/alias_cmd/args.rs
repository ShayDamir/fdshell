// mutants: --include-test fdshell --include-test alias --include-test xtrace
use crate::error::cmd::CmdError;
use crate::intercept::quoting;
use crate::state::ShellState;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

/// Process one `alias` argument: `name=value` defines an alias, a bare name
/// appends its definition to `out`.
pub(super) fn apply_alias_arg(
    state: &mut ShellState,
    arg: &ShortCStr,
    out: &mut Vec<u8>,
) -> Result<(), Report<CmdError>> {
    match arg.find_byte(b'=') {
        Some(i) => {
            let name = arg.get(..i).ok_or(CmdError::Never)?;
            let value = arg.get(i + 1..).ok_or(CmdError::Never)?;
            state.aliases.insert(name.clone(), value.clone());
        }
        None => display_alias(state, arg, out)?,
    }
    Ok(())
}

/// Append the definition of `name` to `out`, erroring when it is unset.
pub(super) fn display_alias(
    state: &ShellState,
    name: &ShortCStr,
    out: &mut Vec<u8>,
) -> Result<(), Report<CmdError>> {
    let value = state
        .aliases
        .get(name)
        .ok_or(CmdError::AliasNotFound { name: name.clone() })?;
    push_definition(name, value, out);
    Ok(())
}

impl ShellState {
    pub(super) fn list_aliases(&self) -> Result<(), Report<CmdError>> {
        let mut names: Vec<&ShortCStr> = self.aliases.keys().collect();
        names.sort_unstable_by(|a, b| a.as_bytes().unwrap_or(&[]).cmp(b.as_bytes().unwrap_or(&[])));
        let mut out = Vec::new();
        for name in names {
            if let Some(value) = self.aliases.get(name) {
                push_definition(name, value, &mut out);
            }
        }
        sys::OUT
            .write_all(&out)
            .change_context(CmdError::ListingWriteFailed("alias"))?;
        Ok(())
    }
}

pub(super) fn push_definition(name: &ShortCStr, value: &ShortCStr, out: &mut Vec<u8>) {
    out.extend_from_slice(b"alias ");
    out.extend_from_slice(name.as_bytes().unwrap_or(&[]));
    out.extend_from_slice(b"=");
    quoting::push_quoted(value.as_bytes().unwrap_or(&[]), out);
    out.push(b'\n');
}
