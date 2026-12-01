//! `<` / `>` — byte-wise lexicographic order of the two substituted operands
//! (POSIX/bash compares with `strcmp`: byte order, no collation, and no
//! numeric coercion — `=` and `!=` keep their own rules).

// mutants: -C --lib -C --test -C test -- -E 'test(/^child::test::/) | binary(test)'

use crate::state::ShellState;
use builtins::error::BuiltinError;
use core::ffi::CStr;
use error_stack::Report;
use sys::ShortCStr;

/// The registry mechanism for `<` and `>`: `core`'s slice `Ord` on the
/// operand bytes; the uniform signature leaves the `orig` views unused.
pub(super) fn lexicographic(
    lhs: &CStr,
    _lorig: Option<&ShortCStr>,
    op: &[u8],
    rhs: &CStr,
    _rorig: Option<&ShortCStr>,
    _state: &ShellState,
) -> Result<bool, Report<BuiltinError>> {
    let order = lhs.to_bytes().cmp(rhs.to_bytes());
    Ok(if op == b"<" {
        order.is_lt()
    } else {
        order.is_gt()
    })
}
