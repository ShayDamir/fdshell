// mutants: --include-test fdshell --include-test arrays
//! The `:=` / `=` **write** of the array operator gate (task #532's review
//! round): the word-carrying arm's no-value branch is the family's only writer,
//! so the shape's *slot* takes the word.
//!
//! One rule, stated here and pinned in `tests/arrays.rs`: `[@]`/`[*]` denote the
//! **whole list**, so the word becomes the array (`name=(word)`, the
//! `parse/array_literal.rs` writer); `[idx]` denotes **one element**, so the word
//! goes to that index (`name[idx]=word`), a negative one counted against the
//! element list the read counts, so an out-of-range `-idx` has no slot and
//! writes nothing.
//!
//! bash's `[@]` spelling has **no** no-value path to copy: `a=(); ${a[@]:=q}`
//! reports `a[@]: bad array subscript` at rc 1 and stores nothing, so that cell
//! is an accepted divergence, pinned as measured. The name guard in `arm` is the
//! scalar writer's rule, not bash's: bash refuses every subscripted special or
//! digit name before the operator (`bad substitution`, rc 1), while this arm
//! keeps the read faces answering and refuses only the write slot (task #764).
//!
//! The write is not offered to task #153's report channel: that channel replays
//! a write in the parent through `set_var`, a **scalar** store, which would
//! write the wrong shape for an array. An array `:=` therefore stays with the
//! process that made it, as every other nested context's write does.

use alloc::vec;

use error_stack::{Report, ResultExt, bail};
use sys::ImportedStr;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::parse::array_ref::Subscript;
use crate::state::ShellState;
use crate::substitute::array_fields::Shape;
use crate::substitute::origin::Origin;
use crate::substitute::param_op::word::{Word, push};

/// `:=` / `=` over a shape that has no value for the arm's rule: expand the word
/// **once**, push it, and store it into the slot the shape denotes.
pub(super) fn arm(
    shaped: &Shape,
    word: &Word,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
    origin: &mut Origin,
) -> Result<(), Report<ResolveError>> {
    let expanded = word.expand()?;
    let text = expanded.text.clone();
    let name = match shaped {
        Shape::All { name, .. } => name,
        Shape::Element { name, .. } => name,
    };
    // The mutable borrow is this arm's own and the word above has already
    // expanded, so no shared borrow is alive here — `param_op/colon.rs::assign`'s
    // own ordering (a command substitution inside the word borrows the cell too).
    let mut state = cell
        .borrow_mut()
        .change_context(ResolveError::RefNotFound)?;
    // The scalar writer's name refusal, on the shape's own name for both shapes:
    // a positional or special has no slot, so the writer bails where the store
    // would take an element the scalar face can never write (LESSONS: "A
    // positional parameter is a parameter, not a variable name", task #764).
    // `RANDOM` stays out: bash's identifier rule accepts `${RANDOM[@]}`, and the
    // scalar guard never sees the draw. The push stays after the guard, so a
    // bail leaves no word behind; a no-slot `[idx]` still answers it.
    if state.is_param_name(name) && !state.random_claimed(name) {
        bail!(ResolveError::CannotAssign { var: name.clone() });
    }
    push(&expanded, out, origin);
    match shaped {
        Shape::All { name, .. } => {
            state.set_str_array(name, vec![stored(text)]);
        }
        Shape::Element { name, subscript } => {
            // A negative subscript names the last non-negative key, the read
            // counts (task #872): negative keys are arithmetic-only.
            let index = match subscript {
                Subscript::Pos(index) => *index as i64,
                Subscript::Neg(n) => {
                    let Some(key) = state.non_negative_key_from_end(name, *n) else {
                        return Ok(());
                    };
                    key
                }
            };
            state.set_str_element(name, index, stored(text));
        }
    }
    Ok(())
}

/// The expanded word as a store value, traced as a shell boundary the way
/// `param_op/colon.rs::assign` traces the write it makes.
fn stored(text: ShortCStr) -> ImportedStr {
    ImportedStr::new(text, sys::Trace::boundary(sys::Origin::Shell))
}
