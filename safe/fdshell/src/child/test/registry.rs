//! The single op registry for `test`/`[` primaries: one row per operator,
//! naming its arity and its mechanism. The parser's arity gate
//! (`ops::is_unary` / `ops::is_binary`) and the evaluator's dispatch
//! (`expr/eval.rs`) read this one table, so the two cannot drift and an op
//! cannot exist on one side only. `-fdsize±N` stays outside the table: it is
//! a prefix family, and its gate and dispatch already share `fdsize::parse`.
//! Each mechanism lives in its own module with a thin uniform-signature
//! adapter.

// mutants: -C --lib -C --test -C test -- -E 'test(/^child::test::/) | binary(test)'

use crate::state::ShellState;
use builtins::error::BuiltinError;
use core::ffi::CStr;
use error_stack::Report;
use sys::ShortCStr;

use super::{filetest, lexcmp, ops, perm, vartest};

type UnaryMechanism =
    fn(&[u8], &CStr, Option<&ShortCStr>, &ShellState) -> Result<bool, Report<BuiltinError>>;

type BinaryMechanism = fn(
    &CStr,
    Option<&ShortCStr>,
    &[u8],
    &CStr,
    Option<&ShortCStr>,
    &ShellState,
) -> Result<bool, Report<BuiltinError>>;

pub(super) struct UnaryRow {
    pub(super) op: &'static [u8],
    pub(super) mechanism: UnaryMechanism,
}

pub(super) struct BinaryRow {
    pub(super) op: &'static [u8],
    pub(super) mechanism: BinaryMechanism,
}

// The const builders keep every table row on one line (rustfmt splits a
// struct literal wider than 18 columns).
const fn unary_row(op: &'static [u8], mechanism: UnaryMechanism) -> UnaryRow {
    UnaryRow { op, mechanism }
}

const fn binary_row(op: &'static [u8], mechanism: BinaryMechanism) -> BinaryRow {
    BinaryRow { op, mechanism }
}

/// Every unary operator: row = gate = dispatch.
pub(super) static UNARY: &[UnaryRow] = &[
    unary_row(b"-e", filetest::stat_row),
    unary_row(b"-f", filetest::stat_row),
    unary_row(b"-d", filetest::stat_row),
    unary_row(b"-b", filetest::stat_row),
    unary_row(b"-c", filetest::stat_row),
    unary_row(b"-p", filetest::stat_row),
    unary_row(b"-S", filetest::stat_row),
    unary_row(b"-L", filetest::stat_row),
    unary_row(b"-s", filetest::stat_row),
    unary_row(b"-u", filetest::stat_row),
    unary_row(b"-g", filetest::stat_row),
    unary_row(b"-k", filetest::stat_row),
    unary_row(b"-O", filetest::stat_row),
    unary_row(b"-G", filetest::stat_row),
    unary_row(b"-N", filetest::stat_row),
    unary_row(b"-t", filetest::tty_test),
    unary_row(b"-r", perm::access_test),
    unary_row(b"-w", perm::access_test),
    unary_row(b"-x", perm::access_test),
    unary_row(b"-z", ops::string_row),
    unary_row(b"-n", ops::string_row),
    unary_row(b"-v", vartest::var_test),
];

/// Every binary operator: file comparisons, string equality, integer
/// comparisons.
pub(super) static BINARY: &[BinaryRow] = &[
    binary_row(b"-nt", filetest::file_binary_row),
    binary_row(b"-ot", filetest::file_binary_row),
    binary_row(b"-ef", filetest::file_binary_row),
    binary_row(b"-fdeq", filetest::file_binary_row),
    binary_row(b"-fdne", filetest::file_binary_row),
    binary_row(b"=", ops::string_or_int_row),
    binary_row(b"!=", ops::string_or_int_row),
    binary_row(b"-eq", ops::string_or_int_row),
    binary_row(b"-ne", ops::string_or_int_row),
    binary_row(b"-lt", ops::string_or_int_row),
    binary_row(b"-le", ops::string_or_int_row),
    binary_row(b"-gt", ops::string_or_int_row),
    binary_row(b"-ge", ops::string_or_int_row),
    binary_row(b"<", lexcmp::lexicographic),
    binary_row(b">", lexcmp::lexicographic),
];

pub(super) fn lookup_unary(op: &[u8]) -> Option<&'static UnaryRow> {
    UNARY.iter().find(|row| row.op == op)
}

pub(super) fn lookup_binary(op: &[u8]) -> Option<&'static BinaryRow> {
    BINARY.iter().find(|row| row.op == op)
}
