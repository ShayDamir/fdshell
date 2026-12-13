//! The redirect target word **with** an expansion trigger: the word pipeline,
//! then the shared no-match glob policy at the target's own base, then bash's
//! one-name rule (tasks #278, #369).

// mutants: -C --lib -C --test -C strict -- -E 'test(/^redirect::open::/) | binary(strict)'

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use hashbrown::HashMap;
use sys::ExportedFd;
use sys::LocalFd;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::redirect::OpenRedirectError;
use crate::mask::MaskBit;
use crate::state::ShellState;
use crate::substitute::PercentArm;

use super::{ban_absolute, glob, one_name};

/// Expand the target word to its fields and glob every field at the
/// redirect's own `base`, then apply the one-name rule.
///
/// The word arrives here only with a trigger byte of a **live** arm (the gate
/// in `target.rs` keeps `%` out: bash expands no `%` form in a redirection
/// word, task #278), and it is the one caller entering the shared pipeline
/// with the `%` arm **off** (task #371): a `%` byte in a path word is
/// file-name data, so `> a%log$(echo x)` writes the literal `a%logx` as bash
/// does. The one delta from an argument word's pipeline — and the reason the
/// target calls [`word_fields`] instead of `substitute_args` — is the glob
/// base: the strict resolution base (`glob::matches(…, base)`, the base
/// `target.rs` is handed — the user's pin or the pinned `%CWD` fd), not the
/// process CWD. The no-match policy is the shared one (task #369, measured
/// against bash): **per field**, `nullglob` deletes a no-match field,
/// `failglob` errors with the field's name, otherwise the literal word. So
/// `> $(true)` yields 0 names and `n="a b"; > $n` yields 2, both `ambiguous
/// redirect` as bash reports, `> $(echo "zzz* w")` under `nullglob` opens
/// `w`, and `> zzz*` still creates `zzz*`.
pub(super) fn target(
    path: &ShortCStr,
    mask: &[MaskBit],
    spans: &[usize],
    quoted: bool,
    base: Option<&LocalFd>,
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    cell: &ForkCell<ShellState>,
) -> Result<ShortCStr, Report<OpenRedirectError>> {
    let fields =
        crate::substitute::word_fields(path, mask, spans, quoted, PercentArm::Off, cache, cell)
            .change_context(OpenRedirectError::TargetExpand)?;
    let mut names: Vec<ShortCStr> = Vec::new();
    for (field, field_mask) in &fields {
        // The ban is evaluated on the **expansion**, before the walk: strict
        // mode exists to close `> $(echo /etc/x)`, not just `> /etc/x`.
        ban_absolute(field, base)?;
        names.extend(glob::names(field, field_mask, cell, base)?);
    }
    one_name(&names, path)
}
