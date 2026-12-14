// mutants: -C --lib -C --test -C arrays -- -E 'test(/^substitute::/) | binary(arrays)'
//! The substring arm of the array operator gate (task #532's split, to keep
//! `op.rs` under the 90-LoC cap): `${name[@]:o:l}` slices the **element list**,
//! `${name[idx]:o:l}` slices that element's **bytes** — two shapes, one range
//! rule, `param_op/substring.rs::byte_range`.

use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use crate::substitute::borrow_state;
use crate::substitute::origin::Origin;
use crate::substitute::param_op::substring;
use crate::substitute::param_op::word::Word;

use crate::substitute::array_fields::braced_arm::push_elements;
use crate::substitute::array_fields::{Shape, element_value, list};

/// The substring arm: `[@]`/`[*]` slice the element list, `[idx]` the element's
/// bytes. An unresolved element is bash's `set -u` bail naming the whole
/// subscript (`a[5]: unbound variable`, measured) or nothing at all; the list
/// shapes never bail (task #422's rule).
pub(super) fn apply(
    content: &ShortCStr,
    shaped: &Shape,
    word: &Word,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
    origin: &mut Origin,
    quoted: bool,
) -> Result<(), Report<ResolveError>> {
    let (offset, length) = operands(word, cell)?;
    let state = borrow_state(cell)?;
    match shaped {
        Shape::All { name, star } => {
            let elements = list(name, &state);
            let count = i64::try_from(elements.len()).change_context(ResolveError::Never)?;
            let Some(range) = substring::byte_range(count, offset, length)? else {
                return Ok(());
            };
            let part = elements
                .get(range.start..range.end)
                .ok_or(ResolveError::Never)?;
            push_elements(*star, quoted, part, state.ifs.first_byte(), out, origin)?;
        }
        Shape::Element { name, subscript } => {
            let value = match element_value(name, *subscript, &state) {
                Some(value) => value,
                None if state.option_on(crate::options::NOUNSET) => {
                    bail!(ResolveError::UnboundVariable {
                        var: content.clone()
                    });
                }
                None => return Ok(()),
            };
            let len = i64::try_from(value.len()).change_context(ResolveError::Never)?;
            if let Some(range) = substring::byte_range(len, offset, length)? {
                out.push(&value.get(range).ok_or(ResolveError::Never)?);
            }
        }
    }
    Ok(())
}

/// The slice operands, run **before** the state is borrowed: arithmetic splices
/// `$( )`, which borrows the cell itself (LESSONS: "Never hold a ForkCell borrow
/// across a recursive call that re-borrows").
fn operands(
    word: &Word,
    cell: &ForkCell<ShellState>,
) -> Result<(i64, Option<i64>), Report<ResolveError>> {
    let (offset_text, length_text) = substring::split_body(word.literal);
    let offset = substring::operand(&offset_text, cell)?;
    let length = match &length_text {
        Some(text) => Some(substring::operand(text, cell)?),
        None => None,
    };
    Ok((offset, length))
}
