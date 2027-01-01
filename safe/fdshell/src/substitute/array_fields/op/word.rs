// mutants: --include-test fdshell --include-test arrays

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

use crate::substitute::array_fields::braced_arm::push_elements;
use crate::substitute::array_fields::{Shape, element_value, join, list};

/// The word-carrying arms over a shape, with the **same** arm policy the scalar
/// arms use (`param_op/colon.rs::arm_value`): the shape's value is its element
/// list — `None` when the list is empty, so a bare spelling still sees a value
/// where a colon one does not (`a=()` answers `z` to `-z` and nothing to `+z`,
/// `a=("")` answers nothing to `-z` and `z` to `+z`) — and each arm takes the
/// word, the value or the report per that bit. `:=`/`=` takes the word **and**
/// writes it (`assign::arm`); the has-value path is `:-`'s own.
#[allow(clippy::too_many_arguments)]
pub(super) fn word_arm(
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
        ParamOp::Assign(_) => super::assign::arm(shaped, word, cell, out, origin),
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
