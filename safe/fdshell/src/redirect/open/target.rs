//! The redirect *target* word: expand it when it carries a substitution
//! trigger, fold its escape pairs, apply the strict absolute ban, glob it at
//! the target's own base with the shared no-match policy ([`glob`]), and
//! demand the one name bash's `ambiguous redirect` rule leaves. The final
//! name is also what the magic-path reading runs on (task #479): the name the
//! open pass produces is the word bash's tokenizer hands its redirection step.

// mutants: -C --lib -C --test -C strict -- -E 'test(/^redirect::open::/) | binary(strict)'

mod expand;
mod fd_path;
mod glob;

pub(super) use fd_path::magic;

use crate::bytes::fold::fold_word;
use crate::error::redirect::OpenRedirectError;
use crate::mask::MaskBit;
use crate::state::ShellState;
use crate::substitute::PercentArm;
use error_stack::{Report, ResultExt, bail};
use hashbrown::HashMap;
use sys::ExportedFd;
use sys::LocalFd;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use super::RedirectSource;

/// The opened-target name for one redirect path source. A word with an
/// expansion trigger goes through the **word pipeline** (task #278):
/// `$( … )`, `` ` … ` ``, `$(( … ))`, `$name`, `%fd` and `~` expand, the
/// result is split on IFS, and every field is globbed at the redirect's own
/// base. A word without one keeps the fold-and-glob path below.
///
/// Then bash's rule, once for both paths ([`one_name`]): exactly one name
/// opens, anything else is `ambiguous redirect`. A `base` is strict mode's
/// pinned `%CWD` fd: the walk is rooted there and an absolute target is banned
/// **before** the walk — on the word (no trigger) or on every *expanded* field
/// (trigger), so `> $(echo /etc/x)` never reaches the filesystem root under
/// strict mode. `None` is the non-strict process-CWD route, unchanged.
pub(super) fn resolve(
    source: &RedirectSource,
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    base: Option<&LocalFd>,
    cell: &ForkCell<ShellState>,
) -> Result<ShortCStr, Report<OpenRedirectError>> {
    let RedirectSource::Path {
        path,
        mask,
        spans,
        quoted,
    } = source
    else {
        return Err(Report::new(OpenRedirectError::Never));
    };
    let bytes = path.as_bytes().change_context(OpenRedirectError::Never)?;
    if !crate::substitute::surface::has_trigger(bytes, PercentArm::Off) {
        return literal(path, mask, base, cell);
    }
    expand::target(path, mask, spans, *quoted, base, cache, cell)
}

/// The no-trigger fast path, byte-for-byte what a target was before word
/// substitution existed (POSIX #4.1): bash folds every unquoted escape pair at
/// tokenization, so `> a\*b` opens the file named `a*b`; then glob at the
/// target's own base with the shared no-match policy (`glob::names`, task
/// #369): `nullglob` deletes the word — 0 names is `ambiguous redirect` —
/// `failglob` errors, and otherwise a pattern with **no** match opens the
/// pattern word itself (`zzz*` is a file name).
fn literal(
    path: &ShortCStr,
    mask: &[MaskBit],
    base: Option<&LocalFd>,
    cell: &ForkCell<ShellState>,
) -> Result<ShortCStr, Report<OpenRedirectError>> {
    let (target, target_mask) = fold_word(path, mask).change_context(OpenRedirectError::Never)?;
    ban_absolute(&target, base)?;
    let names = glob::names(&target, &target_mask, cell, base)?;
    one_name(&names, path)
}

/// Strict mode's ban on filesystem-root resolution, evaluated on the target
/// word (the fast path) or on every **expanded** field (the substitution
/// path), always before the glob walk.
pub(super) fn ban_absolute(
    target: &ShortCStr,
    base: Option<&LocalFd>,
) -> Result<(), Report<OpenRedirectError>> {
    if base.is_some() && target.starts_with(b"/") {
        bail!(OpenRedirectError::StrictAbsoluteTarget {
            name: target.clone(),
        });
    }
    Ok(())
}

/// bash's redirect rule, shared by both paths: **one** name opens; 0 names
/// (`> $(true)`, a `nullglob`-deleted pattern) and many (`n="a b"; > $n`, a
/// two-match glob) are `ambiguous redirect`, reported with the word as written.
pub(super) fn one_name(
    names: &[ShortCStr],
    word: &ShortCStr,
) -> Result<ShortCStr, Report<OpenRedirectError>> {
    match names.len() {
        1 => names
            .first()
            .cloned()
            .ok_or(Report::new(OpenRedirectError::Never)),
        _ => Err(Report::new(OpenRedirectError::AmbiguousRedirect {
            name: word.clone(),
        })),
    }
}

#[cfg(test)]
mod tests;
