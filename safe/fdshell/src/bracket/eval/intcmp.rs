// mutants: -C --lib -- -E 'test(/^bracket::/) | test(/^tests::bracket::/)'

//! The six integer comparisons of `[[ … ]]`. bash evaluates both operands
//! **arithmetically** on this surface — `[[ 0x3 -eq 3 ]]` holds, `[[ x -eq y ]]`
//! is 0 -eq 0, `[[ x++ -eq 0 ]]` writes back — while `test`/`[` parses strictly
//! decimal, so the leniency is this surface's alone and the shared registry
//! keeps its strict rows. Each operand is the word `binary` already expanded,
//! re-run through the workspace's arithmetic evaluator, so nothing is expanded
//! twice and an operand whose value is not an expression is bash's arithmetic
//! syntax error here too (`x='$(echo 3)'; [[ $x -eq 3 ]]).

use error_stack::{Report, ResultExt, bail};
use sys::fork_cell::ForkCell;

use crate::arith::eval_body;
use crate::error::cmd::CmdError;
use crate::state::ShellState;

use super::expand::Operand;

/// The six integer rows, spelled as the registry spells them. `bracket/parse.rs`
/// keeps its own list for the pattern family, so an op list owned by the
/// `bracket` module is the established shape.
const INT: &[&[u8]] = &[b"-eq", b"-ne", b"-lt", b"-le", b"-gt", b"-ge"];

/// Whether `op` is one of the six, so `binary` routes it here instead of the
/// registry's strict row.
pub(super) fn is_int_op(op: &[u8]) -> bool {
    INT.contains(&op)
}

/// Evaluate both operands arithmetically and compare them. An operand that
/// fails arithmetic evaluation reports through the `Resolve` frame the registry
/// mechanism call uses, as `((expr))` and `let` do; bash instead warns, reads
/// the conditional as false and continues (`POSIX_COMPATIBILITY.md` records the
/// divergence). An unset or word-valued operand is **not** an error: the
/// evaluator resolves it to 0, exactly as bash.
pub(super) fn compare(
    l: &Operand,
    op: &[u8],
    r: &Operand,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    let (l, r) = (
        eval_body(l.value.as_ref().to_bytes(), cell, 0).change_context(CmdError::Resolve)?,
        eval_body(r.value.as_ref().to_bytes(), cell, 0).change_context(CmdError::Resolve)?,
    );
    Ok(match op {
        b"-eq" => l == r,
        b"-ne" => l != r,
        b"-lt" => l < r,
        b"-le" => l <= r,
        b"-gt" => l > r,
        b"-ge" => l >= r,
        // Unreachable: `is_int_op` gated the call (STYLE.md 4.10).
        _ => bail!(CmdError::Never),
    })
}
