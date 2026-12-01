//! `-v`: the only primary that reads the variable store, and it goes through
//! `ShellState::var_value` — the one place every plain-name read meets the
//! store — so `-v` and `$NAME` can never disagree. The operand is an ordinary
//! expanded word, and a set-but-empty name counts as set (bash).

// mutants: -C --lib -C --test -C test -- -E 'test(/^child::test::/) | binary(test)'

use crate::state::ShellState;
use builtins::error::BuiltinError;
use core::ffi::CStr;
use error_stack::Report;
use sys::ShortCStr;

/// The registry mechanism for `-v`: true iff the operand names a set name;
/// the uniform signature leaves `op` and `orig` unused.
pub(super) fn var_test(
    _op: &[u8],
    arg: &CStr,
    _orig: Option<&ShortCStr>,
    state: &ShellState,
) -> Result<bool, Report<BuiltinError>> {
    let mut key = ShortCStr::new();
    key.push(arg);
    Ok(state.var_value(&key).is_some())
}
