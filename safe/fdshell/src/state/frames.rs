//! Per-function-call variable frames: the names shadowed by `local` and the
//! values to restore when the call returns. The shape is `run_env::EnvSave`
//! (LESSONS: scoped assignments save `strings`, `exports` and `IFS` together) —
//! and, since task #532, the **array store** too: a `local` scopes the store the
//! way it scopes the string, so `a=(1 2); f() { local a; echo "[$a]"; }; f`
//! answers `[]` inside and `1 2` outside.

// mutants: -C --lib -- -E 'test(/^state::frames::/)'

pub(crate) mod cell;
pub(crate) mod restore;

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use hashbrown::HashMap;
use sys::{ImportedStr, ShortCStr};

use super::ShellState;

/// The first-touch `strings`/`exports` values of every name shadowed in one
/// call, plus the old `IFS` and the old `OPTIND` counter when a shadow touches
/// them: `set_var` syncs `state.ifs` and `state.optind`, and both are **fields**
/// — the per-name entry restore cannot reach them (the entry itself now holds
/// the startup seed, so it restores too). Rule: `restore()` writes the stores
/// directly and never goes through `set_var`, so **every** mirror field must be
/// carried by the frame, not just `IFS` (LESSONS: "A save/restore frame must
/// carry").
/// `(old strings row, old export row, old environ row)` — the exports half is
/// the store's own optional row (task #768), so `Some(None)` restores an
/// attribute-only name; the environ half is the first inherited row for the
/// name, `None` when there was none (task #792).
type SavedEntry = (
    Option<ImportedStr>,
    Option<Option<ImportedStr>>,
    Option<ShortCStr>,
);

pub(crate) struct VarFrame {
    entries: HashMap<ShortCStr, SavedEntry>,
    arrays: HashMap<ShortCStr, Option<BTreeMap<usize, ImportedStr>>>,
    old_ifs: Option<ShortCStr>,
    old_optind: Option<u64>,
}

impl ShellState {
    /// Enter a function-call frame; `local` records its shadows here.
    pub fn begin_frame(&mut self) {
        self.frames.push(VarFrame {
            entries: HashMap::new(),
            arrays: HashMap::new(),
            old_ifs: None,
            old_optind: None,
        });
    }

    /// True inside a function call: `local` is legal only there.
    pub fn in_frame(&self) -> bool {
        !self.frames.is_empty()
    }

    /// The innermost frame's shadowed names, unsorted (the `local` list form
    /// sorts them with `intercept::set_list::sort_by_bytes`).
    pub fn local_names(&self) -> Vec<&ShortCStr> {
        self.frames
            .last()
            .map(|frame| frame.entries.keys().collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
