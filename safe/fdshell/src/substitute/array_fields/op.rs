// mutants: --include-test fdshell --include-test arrays
//! The array-aware operator arms (task #532): `${name[@]<op>word}` and
//! `${name[idx]<op>word}`. The ordinary arms of `param_op.rs` read the parameter
//! layer **by name**, and a subscript is not a name, so they answer nothing for
//! either shape; this module owns the operators that have a measured array rule
//! and lets every other one fall through to them.
//!
//! Four measured bash 5.3.20 rules drive it, each a row of `tests/arrays.rs`:
//!
//! * `[@]`/`[*]` slice the **element list**, `[idx]` slices the element's
//!   **bytes** — `a=(1 2 3); ${a[@]:1:1}` → `2` against `a=(b c); ${a[1]:1:1}`
//!   → ``, and both take their range from `param_op/substring.rs::byte_range`.
//! * The word-carrying arms' value for a shape is its **element list**: a
//!   `[@]`/`[*]` whose join is empty takes the word (`a=(); ${a[@]:-x}` → `x`,
//!   `a=(1 2); ${a[@]:+z}` → `z`), and a `[idx]` whose element is unresolved
//!   does the same (`a=(1 2); ${a[5]-z}` → `z`).
//! * `:=`/`=` is the family's only **writer**: its no-value branch hands the word
//!   to `assign::arm`, which stores it into the slot the shape denotes.
//! * The value's fields join the way the shape's spelling joins them —
//!   `braced_arm::push_elements`, the one owner the braced arms share.
//! * `:?` on an empty shape reports the whole braced content (`a[@]: e`,
//!   `a[5]: e`), which is `ResolveError::ParamNullOrNotSet`'s own line.
//!
//! The pattern, case, substitution and assignment-to-a-**scalar** families stay
//! on the ordinary arms: their array answers are a residual `tests/arrays.rs`
//! pins as measured.

use error_stack::Report;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use crate::substitute::origin::Origin;
use crate::substitute::param_op::ParamOp;
use crate::substitute::param_op::word::Word;

mod assign;
mod slice;
mod word;

use super::shape;

/// Apply the operators this module owns to a braced content of array shape.
/// `false` is an operator it does not own, which the caller's ordinary arms then
/// answer — the residual the module's doc names.
pub(crate) fn apply(
    content: &ShortCStr,
    op: ParamOp,
    word: &Word,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
    origin: &mut Origin,
    quoted: bool,
) -> Result<bool, Report<ResolveError>> {
    let Some(shaped) = shape(content) else {
        return Ok(false);
    };
    match op {
        ParamOp::Substring => slice::apply(content, &shaped, word, cell, out, origin, quoted)?,
        ParamOp::Default(_) | ParamOp::Alternate(_) | ParamOp::Error(_) | ParamOp::Assign(_) => {
            word::word_arm(content, &shaped, op, word, cell, out, origin, quoted)?
        }
        _ => return Ok(false),
    }
    Ok(true)
}

#[cfg(test)]
mod tests;
