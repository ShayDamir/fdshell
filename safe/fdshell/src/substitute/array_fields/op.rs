// mutants: -C --lib -C --test -C arrays -- -E 'test(/^substitute::/) | binary(arrays)'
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

use alloc::vec;

use error_stack::{Report, bail};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use crate::substitute::borrow_state;
use crate::substitute::origin::Origin;
use crate::substitute::param_op::ParamOp;
use crate::substitute::param_op::word::{Word, push};

mod assign;
mod slice;

use super::braced_arm::push_elements;
use super::{Shape, element_value, join, list, shape};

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
            word_arm(content, &shaped, op, word, cell, out, origin, quoted)?
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// The word-carrying arms over a shape, with the **same** arm policy the scalar
/// arms use (`param_op/colon.rs::arm_value`): the shape's value is its element
/// list — `None` when the list is empty, so a bare spelling still sees a value
/// where a colon one does not (`a=()` answers `z` to `-z` and nothing to `+z`,
/// `a=("")` answers nothing to `-z` and `z` to `+z`) — and each arm takes the
/// word, the value or the report per that bit. `:=`/`=` takes the word **and**
/// writes it (`assign::arm`); the has-value path is `:-`'s own.
#[allow(clippy::too_many_arguments)]
fn word_arm(
    content: &ShortCStr,
    shaped: &Shape,
    op: ParamOp,
    word: &Word,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
    origin: &mut Origin,
    quoted: bool,
) -> Result<(), Report<ResolveError>> {
    let star = matches!(shaped, Shape::All { star: true, .. });
    let (elements, sep, value) = {
        let state = borrow_state(cell)?;
        let elements = match shaped {
            Shape::All { name, .. } => list(name, &state),
            Shape::Element { name, subscript } => element_value(name, *subscript, &state)
                .map(|value| vec![value])
                .unwrap_or_default(),
        };
        let sep = state.ifs.first_byte();
        let value = (!elements.is_empty())
            .then(|| join(&elements, sep))
            .transpose()?;
        (elements, sep, value)
    };
    // `arm_value`: a null value counts as unset for the colon spellings only.
    let has_value = value
        .as_ref()
        .is_some_and(|v| !v.is_empty() || !op.null_counts_as_unset());
    if has_value && !matches!(op, ParamOp::Alternate(_)) {
        return push_elements(star, quoted, &elements, sep, out, origin);
    }
    match op {
        ParamOp::Alternate(_) if !has_value => Ok(()),
        ParamOp::Assign(_) => assign::arm(shaped, word, cell, out, origin),
        ParamOp::Default(_) | ParamOp::Alternate(_) => {
            push(&word.expand()?, out, origin);
            Ok(())
        }
        _ => {
            let msg = if word.is_absent() {
                op.default_message().into()
            } else {
                word.expand()?.text
            };
            bail!(ResolveError::ParamNullOrNotSet {
                var: content.clone(),
                word: msg
            });
        }
    }
}

#[cfg(test)]
mod tests;
