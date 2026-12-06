// mutants: -C --lib -C --test -C type_cmd -- -E 'test(/^child::type_cmd::/) | binary(type_cmd)'

//! The one name-lookup chain (task #692): "what would the shell run for this
//! name". The arm set is data, so each surface asks the chain it owns: `type`
//! the full order — alias, function, keyword, builtin, fd variable, `PATH` —
//! and `command -v` the name-lookup subset without the alias arm (bash
//! measures no alias arm there) and without the fd-variable arm (a variable
//! is not a command). One implementation, no second scanner.

use crate::child::dispatch;
use crate::exec::resolve_path_str;
use crate::state::ShellState;
use builtins::error::BuiltinError;
use core::ffi::CStr;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

/// One arm of the chain; the caller passes the set it owns, in its order.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Arm {
    Alias,
    Function,
    Keyword,
    Dispatch,
    FdVariable,
    Path,
}

/// The class the chain answers; the payloads serve the full-set renderer
/// (`type`), the subset renderer needs only the class and the `PATH` path.
#[derive(Debug)]
pub(crate) enum Answer {
    Alias(ShortCStr),
    Function,
    Keyword,
    Builtin,
    FdVariable,
    Path(ShortCStr),
}

/// The keyword arm's set — the words answered as shell keywords (bash's list).
const KEYWORDS: &[&[u8]] = &[
    b"break",
    b"case",
    b"continue",
    b"do",
    b"done",
    b"else",
    b"elif",
    b"esac",
    b"fi",
    b"for",
    b"if",
    b"return",
    b"then",
    b"until",
    b"while",
];

/// The chain, run over `arms` in the caller's order; `None` answers a name
/// no arm claims.
pub(crate) fn what_runs(
    name: &CStr,
    state: &ShellState,
    arms: &[Arm],
) -> Result<Option<Answer>, Report<BuiltinError>> {
    let key = ShortCStr::from_vec(name.to_bytes().to_vec()).change_context(BuiltinError::Never)?;
    for arm in arms {
        match arm {
            Arm::Alias => {
                if let Some(value) = state.aliases.get(&key) {
                    return Ok(Some(Answer::Alias(value.clone())));
                }
            }
            Arm::Function => {
                if state.functions.contains_key(&key) {
                    return Ok(Some(Answer::Function));
                }
            }
            Arm::Keyword => {
                if KEYWORDS.iter().any(|kw| *kw == name.to_bytes()) {
                    return Ok(Some(Answer::Keyword));
                }
            }
            Arm::Dispatch => {
                if dispatch::is_dispatched(&key) {
                    return Ok(Some(Answer::Builtin));
                }
            }
            Arm::FdVariable => {
                if state.fds.contains_key(&key) || state.arrays.contains_key(&key) {
                    return Ok(Some(Answer::FdVariable));
                }
            }
            Arm::Path => {
                if let Ok(path) =
                    resolve_path_str(&key, &state.hash_table, state.strict(), state.cwd_fd())
                {
                    return Ok(Some(Answer::Path(path)));
                }
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
