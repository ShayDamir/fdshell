// mutants: --include-test fdshell --include-test strict

//! One def's open (task #370): resolve the operand **word** once through the
//! shared target pipeline, classify a `&`-operator's word, and run the file
//! machinery — the noclobber flag, the strict branch, the magic reading, the
//! `noclobber` open and the re-home.

use super::dupword::{self, Class};
use super::{cwd, strict, target};
use crate::error::redirect::OpenRedirectError;
use crate::redirect::{OpenedTarget, RedirectDef, RedirectSource};
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use hashbrown::HashMap;
use sys::ExportedFd;
use sys::LocalFd;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// Open one def: its operand word resolves once, and a `&`-operator's word is
/// then classified — `Dup`/`Close` open nothing and hand the resolver the
/// answer, `File` runs the machinery below.
pub(super) fn open(
    def: &RedirectDef,
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    noclobber: bool,
    base: Option<&LocalFd>,
    min_fd: i32,
    cell: &ForkCell<ShellState>,
) -> Result<OpenedTarget, Report<OpenRedirectError>> {
    // The target word both word-carrying sources present to the pipeline (task
    // #370): a `Path` target and a `&`-operator's operand carry the same
    // quadruple.
    let (word, mask, spans, quoted) = match &def.source {
        RedirectSource::Path {
            path,
            mask,
            spans,
            quoted,
        } => (path, mask, spans, *quoted),
        RedirectSource::DupWord {
            word,
            mask,
            spans,
            quoted,
            ..
        } => (word, mask, spans, *quoted),
        _ => return Err(Report::new(OpenRedirectError::Never)),
    };
    let name = target::resolve(word, mask, spans, quoted, cache, base, cell)?;
    // Only a `&`-operator's operand word is classified: a `Path` target is
    // always a file, whatever its name reads as (`> 1` creates `1`).
    let class = match &def.source {
        RedirectSource::DupWord { .. } => Some(dupword::classify(def, &name, word)?),
        _ => None,
    };
    match class {
        Some(Class::Dup(from)) => Ok(OpenedTarget::dup(from)),
        Some(Class::Close) => Ok(OpenedTarget::close()),
        _ => file(def, name, noclobber, base, min_fd),
    }
}

/// The file machinery: the strict branch, the magic reading and the gate, the
/// plain open and the re-home above every redirect target of the command.
fn file(
    def: &RedirectDef,
    name: ShortCStr,
    noclobber: bool,
    base: Option<&LocalFd>,
    min_fd: i32,
) -> Result<OpenedTarget, Report<OpenRedirectError>> {
    let noclobber = noclobber && def.write_flag();
    // The strict arm needs no magic decision: the absolute ban runs on the
    // word (fast path) or every expanded field (substitution path) **before**
    // the walk, so a magic name — always absolute — can never exist here.
    if let Some(base) = base {
        // gamma-equivalent: expr.increment on `min_fd` -> `(min_fd) + 1`; invariant: the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(expr.increment, reason = "the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes", tag = "equivalent")]
        let opened = strict::target(def, &name, base, min_fd, noclobber)?;
        return Ok(OpenedTarget::file(Some(opened), None));
    }
    let magic = target::magic(&name);
    // A magic word's open belongs to the resolver, run at its own point in
    // the walk against the fd state the preceding defs leave
    // (`redirect/resolve/fd_path.rs`): the pass flags the entry and opens
    // nothing (task #482). Under `noclobber` the resolver runs the same
    // stripped-flag open and `fstat` classification, so the flag is the only
    // hand-off either way.
    if magic.is_some() {
        return Ok(OpenedTarget::file(None, magic));
    }
    let opened = if noclobber {
        cwd::open_noclobber(def, &name)
    } else {
        cwd::open(def, &name)
    }?;
    // Re-home the freshly opened fd above every redirect target of this
    // command (and above the floor): a `dup2` of another redirect must never
    // clobber the open fd and then have this descriptor's drop close the
    // target.
    let rehomed = opened
        // gamma-equivalent: expr.increment on `min_fd` -> `(min_fd) + 1`; invariant: the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(expr.increment, reason = "the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes", tag = "equivalent")]
        .try_clone_above(min_fd)
        .change_context(OpenRedirectError::Open)?;
    drop(opened);
    Ok(OpenedTarget::file(Some(rehomed), magic))
}
