//! The command provider: the first word of a line, from builtin names
//! and executable regular files in each `PATH` segment.
//!
//! Builtin names come from `child::dispatch::builtin_names`, derived
//! from the dispatch tables, so they cannot drift from dispatch. `PATH`
//! segments are probed by `path` through the shared `DirCache` and a
//! `statx` mode-bit test. Candidates run through `rank` — which
//! de-duplicates, keeping the first (builtin) occurrence — and every
//! survivor takes a provider-side trailing ` `, then the shared cap.

mod path;

use alloc::vec::Vec;
use core::cell::RefCell;

use sys::LocalFd;

use super::Provider;
use super::budget::{MAX_CANDIDATES, truncate_to};
use super::cache::DirCache;
use super::rank::{Candidate, Signals, rank};
use crate::child::dispatch::builtin_names;

/// Answers command words. The `PATH` snapshot is taken at construction
/// (the seam's signature cannot carry it per call); the caller
/// re-constructs per prompt so `PATH` and `cd` changes take effect.
/// An absent `PATH`'s default (`/usr/local/bin:/usr/bin:/bin`) is the
/// caller's choice, documented for #942's wiring. An empty snapshot
/// means the pinned cwd only.
pub(crate) struct Command {
    path: Vec<u8>,
    cwd: Option<LocalFd>,
    cache: RefCell<DirCache>,
}

impl Command {
    pub(crate) fn new(path: &[u8], cwd: Option<LocalFd>) -> Self {
        Self {
            path: path.to_vec(),
            cwd,
            cache: RefCell::new(DirCache::default()),
        }
    }
}

impl Provider for Command {
    fn candidates(&self, _buffer: &[u8], _cursor: usize, word: &[u8]) -> Vec<Vec<u8>> {
        let builtins = builtin_names();
        let found = path::collect(&self.path, &self.cwd, &self.cache);
        let mut candidates: Vec<Candidate<'_>> = Vec::new();
        for name in &builtins {
            candidates.push(Candidate {
                bytes: name,
                signals: Signals::default(),
            });
        }
        for name in &found {
            candidates.push(Candidate {
                bytes: name,
                signals: Signals::default(),
            });
        }
        let mut out: Vec<Vec<u8>> = rank(word, &candidates)
            .iter()
            .map(|name| {
                let mut rendered = name.to_vec();
                rendered.push(b' ');
                rendered
            })
            .collect();
        truncate_to(&mut out, MAX_CANDIDATES);
        out
    }
}

#[cfg(test)]
mod tests;
