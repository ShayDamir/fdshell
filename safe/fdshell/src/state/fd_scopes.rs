// mutants: --test-lib
//! Lexical scopes for `%name` fd variables (task #46): a binding created
//! inside a block dies at the block's end — `LocalFd`'s `Drop` closes it —
//! and a name rebound inside a block restores the outer binding on exit.
//! The shape is `frames`'s first-touch save, with one fd difference: a
//! saved descriptor cannot move, so the outer value is `dup`'d at save
//! time and the in-scope binding keeps its own fd. A name touched first
//! as a scalar and then as an array (or the reverse) restores both
//! stores, so the restore keeps the two exclusive.

pub(crate) mod cell;

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use hashbrown::HashMap;
use sys::ShortCStr;

use super::{FdArrayEntry, FdVar, ShellState};
use crate::error::cmd::CmdError;

/// The saved pre-block state of one name: its scalar and array rows, each
/// `None` when the name had no such row before the block.
struct SavedFd {
    fd: Option<FdVar>,
    array: Option<Vec<FdArrayEntry>>,
}

/// One open fd scope: the first-touch saved values of the names the
/// block rebound, in no order — the restore is per name, not sequential.
pub(crate) struct FdScope {
    saved: HashMap<ShortCStr, SavedFd>,
}

impl ShellState {
    /// Enter an fd scope: the block runners push one per block (or per
    /// iteration) and pop it on every exit path through `cell::scoped`.
    pub fn begin_fd_scope(&mut self) {
        self.fd_scopes.push(FdScope {
            saved: HashMap::new(),
        });
    }

    /// Leave the innermost fd scope, restoring every first-touched name:
    /// a saved `Some` row is re-inserted, a saved `None` removes the name
    /// (dropping — closing — the in-scope binding). Without a scope this
    /// is a no-op.
    pub fn end_fd_scope(&mut self) {
        let Some(scope) = self.fd_scopes.pop() else {
            return;
        };
        for (name, saved) in scope.saved {
            restore_one(&mut self.fds, &name, saved.fd);
            restore_one(&mut self.arrays, &name, saved.array);
        }
    }

    /// Record `name`'s current rows in the innermost scope, first touch
    /// only. A no-op with no scope on the stack (top level, a `$(…)`
    /// child), so top-level bindings keep their global behaviour. A dup
    /// failure propagates before any mutation: silently saving `None`
    /// would close the outer descriptor on exit.
    pub fn record_fd_touch(&mut self, name: &ShortCStr) -> Result<(), Report<CmdError>> {
        if self.fd_scopes.is_empty() || exempt(name) {
            return Ok(());
        }
        let Some(scope) = self.fd_scopes.last_mut() else {
            return Ok(());
        };
        if scope.saved.contains_key(name) {
            return Ok(());
        }
        let saved = SavedFd {
            fd: dup_var(self.fds.get(name))?,
            array: dup_array(self.arrays.get(name))?,
        };
        scope.saved.insert(name.clone(), saved);
        Ok(())
    }
}

/// Names whose binding is shell-maintained, never scoped: `%CWD` (the
/// prompt/strict base, re-bound by `cd` through its own door) and `%?`
/// (a `wait` arm's own descriptor, set per arm).
fn exempt(name: &ShortCStr) -> bool {
    name.eq_bytes(b"CWD") || name.eq_bytes(b"?")
}

fn dup_var(var: Option<&FdVar>) -> Result<Option<FdVar>, Report<CmdError>> {
    let Some(var) = var else {
        return Ok(None);
    };
    let fd = var.fd.try_clone().change_context(CmdError::Fd)?;
    Ok(Some(FdVar {
        fd,
        trace: var.trace.clone(),
    }))
}

fn dup_array(
    arr: Option<&Vec<FdArrayEntry>>,
) -> Result<Option<Vec<FdArrayEntry>>, Report<CmdError>> {
    let Some(arr) = arr else {
        return Ok(None);
    };
    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        let fd = entry.fd.try_clone().change_context(CmdError::Fd)?;
        out.push(FdArrayEntry {
            fd,
            source: entry.source.clone(),
            trace: entry.trace.clone(),
        });
    }
    Ok(Some(out))
}

/// Put one `name`'s saved row back in a store: `Some` writes it, `None`
/// removes the key (the in-scope binding drops with the removal).
fn restore_one<V>(store: &mut HashMap<ShortCStr, V>, name: &ShortCStr, saved: Option<V>) {
    match saved {
        Some(value) => {
            store.insert(name.clone(), value);
        }
        None => {
            let _ = store.remove(name);
        }
    }
}

#[cfg(test)]
mod tests;
