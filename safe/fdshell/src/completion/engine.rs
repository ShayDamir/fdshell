//! The completion engine: one [`Provider`] dispatching on word position
//! over the providers `completion/` already built, the composition point
//! the session hands the editor.
//!
//! Command position answers from `Command` (builtins and `PATH`) then
//! `History`; argument position answers from `SpecProvider` alone — its
//! own file fallback covers unknown commands and flags, so `History`'s
//! argument-position answers are shadowed here by design, not merged.
//! The position is read with the same `history::position` extraction the
//! sub-providers use, so the engine can never disagree with them about
//! which command a line is for.
//!
//! Sub-providers already rank, append their append character and cap
//! their own answers, so `merge` only de-duplicates (first occurrence
//! wins, in priority order) and applies the shared cap once — re-ranking
//! rendered answers would destroy the append byte and `History`'s
//! frequency/recency signals. `extra` providers answer last, in both
//! positions, as final rendered answers, always consulted and never
//! short-circuited on an in-shell answer — captured answers before the
//! companion when both are present — so an external source failing
//! (no capture, companion down or unlaunched, malformed input) yields
//! its no-candidates answer and never suppresses or replaces an
//! in-shell one. The extension point an external candidate source
//! composes through with no redesign. The shell is single-threaded —
//! no background threads or worker, no per-keystroke spawning; the
//! one exception is the long-lived companion over an already-open
//! socketpair, launched once lazily and read synchronously with
//! bounded frames. External sources stay fd-safe: pinned dirfd
//! handles (`LocalFd`/`AtFd`), `openat`/`getdents64` in `unsafe/sys`
//! only, and never a `/proc/self/fd/N` string round-trip — a
//! `PinnedFd` is identity as data, never re-resolved.

use alloc::boxed::Box;
use alloc::vec::Vec;

use sys::{LocalFd, ShortCStr};

use super::Provider;
use super::budget::{MAX_CANDIDATES, truncate_to};
use super::command::Command;
use super::history::{self, History};
use super::spec::SpecProvider;

/// The composed provider: command, history and spec providers, plus any
/// external providers appended through `extra`.
pub(crate) struct Engine {
    command: Command,
    history: History,
    spec: SpecProvider,
    extra: Vec<Box<dyn Provider>>,
}

impl Engine {
    /// Compose the providers from this prompt's `PATH` snapshot, pinned
    /// cwd and history snapshot. `cwd` is borrowed and cloned per
    /// sub-provider (`try_clone`, failure degrading to `None` — the
    /// infallible seam's "no candidates" answer), so the caller keeps
    /// ownership of the state's fd.
    pub(crate) fn new(
        path: &[u8],
        cwd: Option<&LocalFd>,
        history_entries: Vec<ShortCStr>,
        spec_input: &[u8],
        extra: Vec<Box<dyn Provider>>,
    ) -> Self {
        Self {
            command: Command::new(path, cwd.and_then(|fd| fd.try_clone().ok())),
            history: History::new(history_entries),
            spec: SpecProvider::with_external(cwd.and_then(|fd| fd.try_clone().ok()), spec_input),
            extra,
        }
    }
}

impl Provider for Engine {
    fn candidates(&self, buffer: &[u8], cursor: usize, word: &[u8]) -> Vec<Vec<u8>> {
        let mut parts: Vec<Vec<Vec<u8>>> = Vec::new();
        if history::position::command(history::position::preceding(buffer, cursor)).is_none() {
            parts.push(self.command.candidates(buffer, cursor, word));
            parts.push(self.history.candidates(buffer, cursor, word));
        } else {
            parts.push(self.spec.candidates(buffer, cursor, word));
        }
        for extra in &self.extra {
            parts.push(extra.candidates(buffer, cursor, word));
        }
        merge(&parts)
    }
}

/// De-duplicate the parts in order — first occurrence wins, byte
/// identical — then apply the shared cap once.
fn merge(parts: &[Vec<Vec<u8>>]) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    for part in parts {
        for candidate in part {
            if !out.contains(candidate) {
                out.push(candidate.clone());
            }
        }
    }
    truncate_to(&mut out, MAX_CANDIDATES);
    out
}

#[cfg(test)]
mod tests;
