// mutants: -C --lib -C --test -C type_cmd -- -E 'test(/^child::type_cmd::/) | binary(type_cmd)'

//! `type NAME...` — how the shell resolves each name (bash compat).
//!
//! Order mirrors resolution: alias, function, keyword, builtin, fd variable,
//! then PATH. A name found nowhere reports `type: NAME: not found` and the
//! exit status is 1. The chain itself is the shared one (`lookup.rs`); this
//! file owns the arm set and the wording.

pub(crate) mod lookup;

use crate::state::ShellState;
use builtins::error::BuiltinError;
use core::ffi::CStr;
use error_stack::{Report, ResultExt, bail};

use super::Ctx;
use lookup::{Answer, Arm};

/// `type`'s full arm set, in resolution order.
const TYPE_ARMS: &[Arm] = &[
    Arm::Alias,
    Arm::Function,
    Arm::Keyword,
    Arm::Dispatch,
    Arm::FdVariable,
    Arm::Path,
];

pub(super) fn handle_type(ctx: &Ctx) -> Result<i32, Report<BuiltinError>> {
    if ctx.refs.is_empty() {
        bail!(BuiltinError::MissingArgument("name"));
    }
    let mut found = true;
    for name in ctx.refs {
        found = describe(name, ctx.state)? && found;
    }
    Ok((!found) as i32)
}

fn describe(name: &CStr, state: &ShellState) -> Result<bool, Report<BuiltinError>> {
    let Some(answer) = lookup::what_runs(name, state, TYPE_ARMS)? else {
        let _ = sys::ERR.write_all(b"type: ");
        let _ = sys::ERR.write_all(name.to_bytes());
        let _ = sys::ERR.write_all(b": not found\n");
        return Ok(false);
    };
    match answer {
        Answer::Alias(value) => {
            let vb = value.as_bytes().change_context(BuiltinError::Never)?;
            emit(&[name.to_bytes(), b" is aliased to '", vb, b"'"])
        }
        Answer::Function => emit(&[name.to_bytes(), b" is a shell function"]),
        Answer::Keyword => emit(&[name.to_bytes(), b" is a shell keyword"]),
        Answer::Builtin => emit(&[name.to_bytes(), b" is a shell builtin"]),
        Answer::FdVariable => emit(&[name.to_bytes(), b" is an fd variable"]),
        Answer::Path(path) => {
            let pb = path.as_bytes().change_context(BuiltinError::Never)?;
            emit(&[name.to_bytes(), b" is ", pb])
        }
    }?;
    Ok(true)
}

pub(super) fn emit(parts: &[&[u8]]) -> Result<(), Report<BuiltinError>> {
    for p in parts {
        sys::OUT.write_all(p).change_context(BuiltinError::Io)?;
    }
    sys::OUT.write_all(b"\n").change_context(BuiltinError::Io)?;
    Ok(())
}

#[cfg(test)]
mod tests;
