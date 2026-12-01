//! String/integer operators of `test` and the operator predicates. File-system
//! operators live in `filetest.rs`.

// mutants: -C --lib -C --test -C test -- -E 'test(/^child::test::/) | binary(test)'

use crate::state::ShellState;
use builtins::error::BuiltinError;
use core::ffi::CStr;
use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;

use super::{filetest, registry};

/// Every unary operator: file-system kinds, size, mode bits, owner/group
/// credentials, tty, permissions, and the string tests. Reads the registry.
pub(super) fn is_unary(op: &[u8]) -> bool {
    registry::lookup_unary(op).is_some()
}

/// Two-operand file comparisons: the registry rows whose mechanism is the
/// file-compare one (string and integer rows answer false here). The pointer
/// comparison is the registry's own encoding of family membership; every
/// mechanism has a distinct body, so nothing folds to the same address, and
/// the pins assert both answers if a codegen shuffle ever says otherwise.
#[allow(unpredictable_function_pointer_comparisons)]
pub(super) fn is_file_binary(op: &[u8]) -> bool {
    registry::lookup_binary(op).is_some_and(|row| row.mechanism == filetest::file_binary_row)
}

/// Every binary operator: string, integer, and file comparisons. Reads the
/// registry.
pub(super) fn is_binary(op: &[u8]) -> bool {
    registry::lookup_binary(op).is_some()
}

/// The registry mechanism wrapper for `string_test`, which reports statuses.
pub(super) fn string_row(
    op: &[u8],
    arg: &CStr,
    _orig: Option<&ShortCStr>,
    _state: &ShellState,
) -> Result<bool, Report<BuiltinError>> {
    Ok(string_test(op, arg)? == 0)
}

/// The registry mechanism wrapper for the string-equality and integer
/// comparisons, which report statuses.
pub(super) fn string_or_int_row(
    lhs: &CStr,
    _lorig: Option<&ShortCStr>,
    op: &[u8],
    rhs: &CStr,
    _rorig: Option<&ShortCStr>,
    _state: &ShellState,
) -> Result<bool, Report<BuiltinError>> {
    Ok(string_or_int_test(lhs, op, rhs)? == 0)
}

/// String tests `-z` (empty) and `-n` (non-empty) on the substituted value.
pub(super) fn string_test(op: &[u8], arg: &CStr) -> Result<i32, Report<BuiltinError>> {
    let empty = arg.to_bytes().is_empty();
    let ok = match op {
        b"-z" => empty,
        b"-n" => !empty,
        // `is_unary` restricts `op`; `-z`/`-n` are the only string tests.
        _ => bail!(BuiltinError::Never),
    };
    Ok(usize::from(!ok) as i32)
}

pub(super) fn string_or_int_test(
    lhs: &CStr,
    op: &[u8],
    rhs: &CStr,
) -> Result<i32, Report<BuiltinError>> {
    let result = if op == b"=" || op == b"!=" {
        let eq = lhs.to_bytes() == rhs.to_bytes();
        if op == b"=" { eq } else { !eq }
    } else if is_int_op(op) {
        compare(integer(lhs)?, op, integer(rhs)?)
    } else {
        bail!(BuiltinError::TestUsage);
    };
    Ok(usize::from(!result) as i32)
}

fn is_int_op(op: &[u8]) -> bool {
    matches!(op, b"-eq" | b"-ne" | b"-lt" | b"-le" | b"-gt" | b"-ge")
}

fn integer(v: &CStr) -> Result<i64, Report<BuiltinError>> {
    let mut s = ShortCStr::new();
    s.push(v);
    s.parse::<i64>()
        .change_context(BuiltinError::TestNonInteger)
}

fn compare(l: i64, op: &[u8], r: i64) -> bool {
    match op {
        b"-eq" => l == r,
        b"-ne" => l != r,
        b"-lt" => l < r,
        b"-le" => l <= r,
        b"-gt" => l > r,
        b"-ge" => l >= r,
        _ => false,
    }
}
