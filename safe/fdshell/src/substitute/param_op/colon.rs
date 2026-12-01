//! The word-carrying operator family, one set of arms for both spellings: the
//! colon forms (`:-` `:=` `:+` `:?`) and the bare forms (`-` `+` `=` `?`). Every
//! arm carries its own word, which supplies the value, so the family is
//! nounset-exempt: `set -u` prints `x` for `${undef:-x}`, and for `${undef-x}`
//! too (measured) — the exemption follows from the arm carrying a word, not from
//! the spelling. It shares the pattern family's `!name` indirection rule through
//! the same lookup file, and keeps the family's own nounset policy
//! (`colon_value` / `colon_target`), so an unresolvable reference bails here too.
//!
//! What the spelling decides is the arm's "nothing to work with": for the colon
//! spellings a null value is unset (`v=; ${v:+x}` prints nothing), for the bare
//! ones it is set (`v=; ${v+x}` prints `x`). The arms read that one bit from the
//! operator (`op.rs`); writing each arm twice is what let one arm drift.
//!
//! The word is a **word**: it runs through the ordinary word pipeline before the
//! arm uses it, and only the arms that take it expand it — a `:+` word is not run
//! when the value wins, a `:-` word is not run when the value wins, and under
//! `set -u` an unbound name inside a word that is never run never bails. `:=`
//! stores the expanded scalar; `:?` expands its message **unquoted** even inside
//! a quoted reference. LESSONS: "An operator word is a word"

// mutants: -C --lib -C --test -C colon -C --test -C unset_expand -C --test -C positional -C --test -C arith -C --test -C quotes -- -E 'test(/^substitute::/) | binary(colon) | binary(unset_expand) | binary(positional) | binary(arith) | binary(quotes)'

use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use crate::substitute::borrow_state;
use crate::substitute::origin::Origin;

use super::ParamOp;
use super::word::{Word, push};

/// The arm's value when it has one to work with: a set parameter, and for the
/// spellings whose rule counts a null value as unset (`op.rs`) also a non-empty
/// one. `None` is the arm's "nothing": it takes its word, or reports it.
fn arm_value(op: ParamOp, val: &Option<ShortCStr>) -> Option<&ShortCStr> {
    let v = val.as_ref()?;
    (!v.is_empty() || !op.null_counts_as_unset()).then_some(v)
}

/// Applies `-`/`+`/`?` (both spellings each) to `name` with `word`, nounset-exempt
/// (`colon_value` resolves `!name` and reads the shell strings and the inherited
/// environment; unset is not an error, an unresolvable `!name` is). The value wins
/// over the word for `:-`/`-` and `:?`/`?`, the word wins for `:+`/`+`; each arm
/// expands only the branch it takes, so a word a branch never reaches is neither
/// run nor expanded (and never bails under `set -u`).
pub(super) fn apply(
    name: &ShortCStr,
    op: ParamOp,
    word: &Word,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
    origin: &mut Origin,
) -> Result<(), Report<ResolveError>> {
    // The shared borrow ends at the block: expanding the word can run a command
    // substitution, which borrows the cell itself (LESSONS).
    let val = {
        let state = borrow_state(cell)?;
        state.colon_value(name)?
    };
    match op {
        ParamOp::Default(_) => match arm_value(op, &val) {
            Some(v) => out.push(v),
            None => push(&word.expand()?, out, origin),
        },
        ParamOp::Alternate(_) => {
            if arm_value(op, &val).is_some() {
                push(&word.expand()?, out, origin);
            }
        }
        _ => {
            if let Some(v) = arm_value(op, &val) {
                out.push(v);
            } else {
                let msg = if word.is_absent() {
                    op.default_message().into()
                } else {
                    word.expand()?.text
                };
                bail!(ResolveError::ParamNullOrNotSet {
                    var: name.clone(),
                    word: msg
                });
            }
        }
    }
    Ok(())
}

/// `:=` / `=`: a parameter that has a value for this arm's rule keeps it (literal,
/// unexpanded); otherwise the word is expanded **once** and the expansion is stored
/// as a shell variable (traced as a shell boundary) and pushed. The write goes to
/// the parameter the name *points at* — `${!v:=q}` writes the target `v` names —
/// resolved through the shared lookup. A positional or special target has no slot
/// to write into, so it bails with bash's `cannot assign in this way` and leaves
/// no write. The mutable borrow is this arm's own, so it never overlaps a shared
/// borrow: the shared borrow ends at the block and the value and target cross it
/// as owned `ShortCStr`s. The word expands before the mutable borrow, because a
/// command substitution inside it borrows the cell too. The write is also offered
/// to the report recorder (task #153): armed only for the plain-launch child's own
/// expansion, it is how a write made inside the fork survives into the next
/// command, as it does in bash; unarmed it costs nothing and the write stays local.
pub(super) fn assign(
    name: &ShortCStr,
    op: ParamOp,
    word: &Word,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
    origin: &mut Origin,
) -> Result<(), Report<ResolveError>> {
    let (target, value) = {
        let state = borrow_state(cell)?;
        (state.colon_target(name)?, state.colon_value(name)?)
    };
    if let Some(val) = arm_value(op, &value) {
        out.push(val);
        return Ok(());
    }
    let expanded = word.expand()?;
    let mut state = cell
        .borrow_mut()
        .change_context(ResolveError::RefNotFound)?;
    if state.is_param_name(&target) {
        bail!(ResolveError::CannotAssign { var: target });
    }
    let text = expanded.text.clone();
    state.set_var(
        target.clone(),
        sys::ImportedStr::new(text.clone(), sys::Trace::boundary(sys::Origin::Shell)),
    );
    state.record_report(target, text);
    push(&expanded, out, origin);
    Ok(())
}
